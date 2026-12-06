//! Private conversation history in the app's settings directory.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use craft_atomic::{NewFilePermissions, WriteOptions};
use serde::{Deserialize, Serialize};

use super::gates::InterviewProgress;
use super::protocol::{Answers, Decision, Item, QuestionStatus};

const ITEM_LIMIT: usize = 500;

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Conversation {
    pub session_id: Option<String>,
    pub items: VecDeque<Item>,
    #[serde(default)]
    pub dropped: usize,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub images: Vec<PathBuf>,
    /// When the last item was added, in seconds since the Unix epoch; absent in conversations saved before it was kept.
    #[serde(default)]
    pub updated: Option<i64>,
    /// Answers update their original card, and old items can be trimmed. Keep the interview's actual progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) interview: Option<InterviewProgress>,
    /// Goings back the person may still undo in the document's history, by the index of the request. They last as
    /// long as the app runs and their document stays open, so they are not saved.
    #[serde(skip)]
    pub restore_watches: std::collections::BTreeMap<usize, RestoreWatch>,
}

/// A going back whose step the person may undo in the document's history, to follow while the document stays open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreWatch {
    pub doc: u64,
    /// The history state the going back made.
    pub state: u64,
    /// Whether that state is still in the document's past or current, so the work stays undone.
    pub in_effect: bool,
    /// The request's title, kept so it survives the request's message leaving the transcript.
    pub request: String,
    /// The index of the first mark of going back: redoing it covers the same items again.
    pub until: usize,
}

#[derive(Default, Deserialize)]
pub(super) struct History {
    pub active: Conversation,
    pub previous: Vec<Conversation>,
}

#[derive(Serialize)]
struct HistorySnapshot<'a> {
    active: &'a Conversation,
    previous: Vec<&'a Conversation>,
}

impl History {
    pub(super) fn path(settings_dir: &Path) -> PathBuf {
        settings_dir.join("assistant").join("history.json")
    }

    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let mut history: Self = match File::open(path) {
            Ok(file) => serde_json::from_reader(BufReader::new(file))?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => Self::read_legacy(path)?,
            Err(err) => return Err(err),
        };
        history.active.restore();
        for conversation in &mut history.previous {
            conversation.restore();
        }
        Ok(history)
    }

    /// Conversations saved before `updated` was kept take the time Claude Code last wrote their session, found under
    /// its `projects` folder (one folder per working directory).
    pub(super) fn date_from_sessions(&mut self, projects: &Path) {
        let Ok(entries) = std::fs::read_dir(projects) else { return };
        let folders: Vec<PathBuf> = entries.filter_map(Result::ok).map(|entry| entry.path()).collect();
        for conversation in std::iter::once(&mut self.active).chain(&mut self.previous) {
            let Some(id) = conversation.session_id.as_deref().filter(|_| conversation.updated.is_none()) else { continue };
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                continue;
            }
            let file = format!("{id}.jsonl");
            conversation.updated = folders.iter().find_map(|folder| {
                let modified = std::fs::metadata(folder.join(&file)).and_then(|meta| meta.modified()).ok()?;
                i64::try_from(modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs()).ok()
            });
        }
    }

    fn read_legacy(path: &Path) -> io::Result<Self> {
        match File::open(path.with_file_name("conversation.json")) {
            Ok(file) => Ok(Self { active: serde_json::from_reader(BufReader::new(file))?, previous: Vec::new() }),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err),
        }
    }

    pub(super) fn write<'a>(path: &Path, active: &'a Conversation, previous: impl IntoIterator<Item = &'a Conversation>) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let snapshot = HistorySnapshot { active, previous: previous.into_iter().collect() };
        WriteOptions::default().with_new_file_permissions(NewFilePermissions::Private).atomic_write_with(path, |file| {
            let mut writer = BufWriter::new(file);
            serde_json::to_writer(&mut writer, &snapshot)?;
            writer.flush()
        })
    }
}

impl Conversation {
    fn restore(&mut self) {
        if self.title.is_none() {
            self.title = self.items.iter().find_map(title_from);
        }
        self.trim();
        for item in &mut self.items {
            dismiss(item);
        }
    }

    pub(super) fn has_history(&self) -> bool {
        self.session_id.is_some() || !self.items.is_empty()
    }

    pub fn push(&mut self, item: Item) -> usize {
        if self.title.is_none() {
            self.title = title_from(&item);
        }
        let index = self.dropped.saturating_add(self.items.len());
        self.items.push_back(item);
        self.updated = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().and_then(|since| i64::try_from(since.as_secs()).ok());
        self.trim();
        index
    }

    pub(super) fn decide(&mut self, index: usize, answer: Decision) {
        if let Some(Item::Permission { decision, .. }) = self.item_mut(index) {
            *decision = Some(answer);
        }
    }

    pub fn answer(&mut self, index: usize, answer: Option<Answers>) {
        if let Some(Item::Question { answers, status, .. }) = self.item_mut(index) {
            *answers = answer;
            *status = QuestionStatus::Responded;
        }
    }

    /// The first line of the request at `index`, shortened as a title.
    pub(super) fn request_title(&self, index: usize) -> Option<String> {
        index.checked_sub(self.dropped).and_then(|index| self.items.get(index)).and_then(title_from)
    }

    /// Whether the item at `index` belongs to work the person undid: it lies between a request and the mark of
    /// going back to before it.
    pub fn undone(&self, index: usize) -> bool {
        // Each going back covers the items from its request up to its mark, until the person undoes it.
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        for (offset, item) in self.items.iter().enumerate() {
            match item {
                Item::Restored { before, until, .. } => ranges.push((*before, until.unwrap_or(self.dropped.saturating_add(offset)))),
                Item::Reapplied { before, .. } => {
                    if let Some(at) = ranges.iter().rposition(|(start, _)| start == before) {
                        ranges.remove(at);
                    }
                }
                _ => {}
            }
        }
        ranges.iter().any(|&(start, end)| start <= index && index < end)
    }

    /// What changed on the canvas from outside Claude's work (going back before a request, or undoing that) that
    /// Claude has not heard: the difference between the canvas now and the canvas as of the last message Claude
    /// answered. A message counts only once Claude answers it, so a send that fails tells it again.
    pub fn canvas_news(&self) -> Vec<CanvasNote<'_>> {
        // Per request whose work went back: (request, title, undone now).
        let mut now: Vec<(usize, &str, bool)> = Vec::new();
        let mut heard: Vec<(usize, bool)> = Vec::new();
        let mut sent: Option<Vec<(usize, bool)>> = None;
        for item in &self.items {
            let (before, request, undone) = match item {
                Item::Restored { before, request, .. } => (*before, request.as_str(), true),
                Item::Reapplied { before, request } => (*before, request.as_str(), false),
                Item::User { .. } => {
                    sent = Some(now.iter().map(|&(before, _, undone)| (before, undone)).collect());
                    continue;
                }
                Item::Assistant { .. } | Item::Tool { .. } => {
                    if let Some(told) = sent.take() {
                        heard = told;
                    }
                    continue;
                }
                _ => continue,
            };
            match now.iter_mut().find(|(at, ..)| *at == before) {
                Some(entry) => *entry = (before, request, undone),
                None => now.push((before, request, undone)),
            }
        }
        now.into_iter()
            .filter(|&(before, _, undone)| heard.iter().find(|(at, _)| *at == before).is_some_and(|&(_, was)| was) != undone)
            .map(|(_, request, undone)| if undone { CanvasNote::WentBack(request) } else { CanvasNote::Reapplied(request) })
            .collect()
    }

    /// The latest request Claude has not answered yet: no reply or tool call follows it.
    pub(super) fn unanswered_request(&self) -> Option<usize> {
        let mut found = None;
        for (offset, item) in self.items.iter().enumerate() {
            match item {
                Item::User { .. } => found = Some(self.dropped.saturating_add(offset)),
                Item::Assistant { .. } | Item::Tool { .. } => found = None,
                _ => {}
            }
        }
        found
    }

    /// The index of the oldest item the transcript still holds.
    pub(super) fn first_index(&self) -> usize {
        self.dropped
    }

    pub(super) fn dismiss(&mut self, index: usize) {
        if let Some(item) = self.item_mut(index) {
            dismiss(item);
        }
    }

    fn item_mut(&mut self, index: usize) -> Option<&mut Item> {
        index.checked_sub(self.dropped).and_then(|index| self.items.get_mut(index))
    }

    fn trim(&mut self) {
        let count = self.items.len().saturating_sub(ITEM_LIMIT);
        self.items.drain(..count);
        self.dropped = self.dropped.saturating_add(count);
    }
}

/// What happened to the canvas that Claude has not heard of, with the title of the request it concerns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasNote<'a> {
    /// The canvas went back to before the request.
    WentBack(&'a str),
    /// The person undid going back: the request's work is on the canvas again.
    Reapplied(&'a str),
}

fn title_from(item: &Item) -> Option<String> {
    let Item::User { text } = item else { return None };
    title(text)
}

/// The first line of a request, shortened as a title.
pub(super) fn title(text: &str) -> Option<String> {
    const TITLE_LENGTH: usize = 40;
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    if let Some((end, _)) = line.char_indices().nth(TITLE_LENGTH) { Some(format!("{}…", &line[..end])) } else { Some(line.to_owned()) }
}

fn dismiss(item: &mut Item) {
    match item {
        Item::Permission { decision: decision @ None, .. } => *decision = Some(Decision::Dismissed),
        Item::Question { status: status @ QuestionStatus::Pending, .. } => *status = QuestionStatus::NotAnswered,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::protocol::Question;
    use super::{Answers, Conversation, Decision, History, ITEM_LIMIT, Item, QuestionStatus};

    #[test]
    fn legacy_transcript_is_used_until_a_history_is_saved() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = History::path(directory.path());
        let legacy = path.with_file_name("conversation.json");
        std::fs::create_dir_all(directory.path().join("assistant"))?;
        let legacy_data = br#"{"session_id":"prior-session","items":[{"kind":"user","text":"Legacy request"}]}"#;
        std::fs::write(&legacy, legacy_data)?;
        let restored = History::read(&path)?.active;
        assert_eq!(restored.session_id.as_deref(), Some("prior-session"));
        assert_eq!(restored.title.as_deref(), Some("Legacy request"));

        History::write(&path, &Conversation::default(), [&restored])?;
        let history = History::read(&path)?;
        assert!(history.active.session_id.is_none());
        assert_eq!(history.previous.first().and_then(|conversation| conversation.session_id.as_deref()), Some("prior-session"));
        assert_eq!(std::fs::read(legacy)?, legacy_data);
        Ok(())
    }

    #[test]
    fn transcript_round_trip_resumes_the_session_and_dismisses_unanswered_cards() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = History::path(directory.path());
        let mut conversation = Conversation { session_id: Some("prior-session".to_owned()), ..Conversation::default() };
        conversation.push(Item::Assistant { text: "The document is ready.".to_owned() });
        conversation.push(Item::Permission { name: "Bash".to_owned(), description: "List files".to_owned(), decision: None });
        History::write(&path, &conversation, [])?;
        let restored = History::read(&path)?.active;
        assert_eq!(restored.session_id, conversation.session_id);
        assert_eq!(restored.items.front(), conversation.items.front());
        assert!(matches!(restored.items.back(), Some(Item::Permission { decision: Some(Decision::Dismissed), .. })));
        Ok(())
    }

    #[test]
    fn conversations_saved_without_a_time_take_it_from_their_claude_session() -> Result<(), Box<dyn std::error::Error>> {
        let projects = tempfile::tempdir()?;
        std::fs::create_dir_all(projects.path().join("-Users-someone-Studio"))?;
        std::fs::write(projects.path().join("-Users-someone-Studio").join("kept-session.jsonl"), b"{}")?;
        let untimed = |id: &str| Conversation { session_id: Some(id.to_owned()), ..Conversation::default() };
        let mut history = History {
            active: untimed("kept-session"),
            previous: vec![untimed("missing-session"), untimed("../kept-session"), Conversation { updated: Some(1), ..untimed("kept-session") }],
        };
        history.date_from_sessions(projects.path());
        assert!(history.active.updated.is_some_and(|seconds| seconds > 1));
        assert!(history.previous[0].updated.is_none());
        assert!(history.previous[1].updated.is_none(), "a session id never reaches outside the projects folder");
        assert_eq!(history.previous[2].updated, Some(1), "a kept time stays");
        Ok(())
    }

    #[test]
    fn trimming_preserves_the_newest_items_and_pending_card_identity() {
        let mut conversation = Conversation::default();
        for index in 0..ITEM_LIMIT {
            conversation.push(Item::User { text: index.to_string() });
        }
        let card = conversation.push(Item::Permission { name: "Read".to_owned(), description: "Read a file".to_owned(), decision: None });
        conversation.push(Item::Assistant { text: "New message".to_owned() });
        conversation.decide(card, Decision::Deny);
        assert_eq!(conversation.items.len(), ITEM_LIMIT);
        assert_eq!(conversation.dropped, 2);
        assert!(matches!(conversation.items.front(), Some(Item::User { text }) if text == "2"));
        assert!(matches!(conversation.items.back(), Some(Item::Assistant { text }) if text == "New message"));
        assert!(matches!(conversation.items.get(ITEM_LIMIT - 2), Some(Item::Permission { decision: Some(Decision::Deny), .. })));
    }

    #[test]
    fn restored_questions_distinguish_unanswered_delegated_and_answered() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = History::path(directory.path());
        let questions =
            vec![Question { question: "Which color?".to_owned(), header: "Palette".to_owned(), options: Vec::new(), multi_select: false }];
        let mut conversation = Conversation::default();
        let new_question = || Item::Question { questions: questions.clone(), answers: None, status: QuestionStatus::Pending };
        conversation.push(new_question());
        let delegated = conversation.push(new_question());
        conversation.answer(delegated, None);
        let answered = conversation.push(new_question());
        let answers = Answers::from([("Which color?".to_owned(), "Blue".to_owned())]);
        conversation.answer(answered, Some(answers.clone()));
        History::write(&path, &conversation, [])?;

        let restored = History::read(&path)?.active;
        assert!(matches!(restored.items.front(), Some(Item::Question {
            questions: restored, answers: None, status: QuestionStatus::NotAnswered
        }) if *restored == questions));
        assert!(matches!(restored.items.get(1), Some(Item::Question { answers: None, status: QuestionStatus::Responded, .. })));
        assert!(matches!(restored.items.back(), Some(Item::Question { answers: Some(restored), status: QuestionStatus::Responded, .. })
            if *restored == answers));
        Ok(())
    }
}

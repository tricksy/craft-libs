//! The pane header, and the Conversations tab beside the Assistant: past conversations to read, keep with an image or
//! continue.

use std::path::{Path, PathBuf};

use craft_behavior::IconId;
use craft_ui::buttons::{Button, IconButton};
use craft_ui::contract::{Props as _, Show as _};
use craft_ui::layout::measure_slot;
use craft_ui::runtime::access::Politeness;
use egui::{Align, Label, Layout, Response, RichText, Ui};

use super::store::{Conversation, History};
use super::{App, Style};
use super::{AssistantState, Turn};

#[derive(Default)]
pub(super) struct HistoryPane {
    pub(super) document_open: bool,
    document: Option<String>,
    image: Option<PathBuf>,
    /// Only the conversations kept with the open image are listed.
    only_image: bool,
    /// The past conversation being read, by its place in `previous`; `None` lists them all.
    reading: Option<usize>,
    reading_active: bool,
    /// Focus goes to the first control of the tab's next view.
    focus_view: bool,
    pub(super) unreadable: bool,
    /// The Conversations tab should come to the front.
    pub(super) show_tab: bool,
    /// The Assistant tab should come to the front.
    pub(super) show_assistant: bool,
}

impl<A: App> AssistantState<A> {
    pub fn set_document(&mut self, open: bool, document: Option<&str>) {
        self.history.document_open = open;
        if self.history.document.as_deref() != document {
            self.history.document = document.map(str::to_owned);
            self.history.image = document.and_then(|path| std::fs::canonicalize(path).ok());
            if self.history.image.is_none() {
                self.history.only_image = false;
            }
        }
    }

    pub(super) fn header(&mut self, ui: &mut Ui, tokens: &Style) {
        let width = ui.available_width();
        let gap = ui.spacing().item_spacing.x;
        let actions = measure_slot(ui, width, |ui| {
            self.header_actions(ui);
        });
        let title_width = (width - actions.x - gap).max(0.0);
        let title = self.conversation.title.as_deref().unwrap_or((A::TEXT.translate)("New Conversation"));
        let (history, new, settings) = ui
            .horizontal(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(title_width, actions.y), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(title_width);
                    ui.add(Label::new(RichText::new(title).color(tokens.text)).truncate());
                });
                self.header_actions(ui)
            })
            .inner;
        if craft_ui::contract::clicked(&history) {
            self.history.show_tab = true;
            self.history.focus_view = true;
        }
        if new.clicked() {
            self.switch_conversation(ui.ctx(), None);
        }
        if settings.clicked() {
            self.setup.action = Some(super::setup::Action::Preferences);
        }
        super::ui::rule(ui, tokens);
    }

    fn header_actions(&self, ui: &mut Ui) -> (Response, Response, Response) {
        ui.horizontal(|ui| {
            let history = Button::new((A::TEXT.translate)("Conversations"))
                .variant(craft_theme::Variant::SECONDARY)
                .show(ui)
                .response
                .on_hover_text((A::TEXT.translate)("Past conversations open in the Conversations tab."));
            let new = header_icon(ui, "square_plus", (A::TEXT.translate)("New Conversation"), self.turn == Turn::Idle);
            let settings = header_icon(ui, "settings", (A::TEXT.translate)("Assistant Settings"), true);
            (history, new, settings)
        })
        .inner
    }

    pub fn knowledge_source<'a>(&self, source: &'a str) -> Option<(&'a str, &'a str)> {
        let (session, request) = source.rsplit_once(':')?;
        let owned = self.conversation.session_id.as_deref() == Some(session)
            || self.previous.iter().any(|conversation| conversation.session_id.as_deref() == Some(session));
        owned.then_some((session, request))
    }

    pub fn open_knowledge_source(&mut self, session: &str) {
        self.history.reading_active = self.conversation.session_id.as_deref() == Some(session);
        self.history.reading = self.previous.iter().position(|conversation| conversation.session_id.as_deref() == Some(session));
        self.history.focus_view = true;
        self.history.show_tab = true;
    }

    /// The Conversations tab: the list of past conversations, or one of them to read.
    pub fn conversations_tab(&mut self, ui: &mut Ui, tokens: &Style) {
        let reading = self.history.reading.filter(|index| *index < self.previous.len());
        self.history.reading = reading;
        match (self.history.reading_active, reading) {
            (true, _) => self.read_conversation(ui, tokens, None),
            (false, Some(index)) => self.read_conversation(ui, tokens, Some(index)),
            (false, None) => self.list_conversations(ui, tokens),
        }
    }

    fn list_conversations(&mut self, ui: &mut Ui, tokens: &Style) {
        let mut focus_first = std::mem::take(&mut self.history.focus_view);
        let idle = self.turn == Turn::Idle;
        let mut keep = false;
        if self.history.document_open && self.history.image.is_some() {
            ui.checkbox(&mut self.history.only_image, (A::TEXT.translate)("Only Conversations Kept with This Image"));
        }
        let image = self.history.image.as_deref().filter(|_| self.history.only_image);
        if let Some(image) = image {
            if is_with_image(&self.conversation, image) {
                ui.label((A::TEXT.translate)("Conversation Kept with This Image"));
            } else {
                let enabled = idle && self.path.is_some() && self.conversation.title.is_some();
                let response = ui.add_enabled(enabled, egui::Button::new((A::TEXT.translate)("Keep Current Conversation with This Image")));
                focus_first_entry(&response, &mut focus_first);
                keep = response.clicked();
            }
        }
        super::ui::rule(ui, tokens);
        let mut picked = None;
        egui::ScrollArea::vertical().id_salt("assistant-conversation-list").auto_shrink([false, false]).show(ui, |ui| {
            let mut any = false;
            for (index, conversation) in self.previous.iter().enumerate() {
                if !conversation.has_history() || image.is_some_and(|image| !is_with_image(conversation, image)) {
                    continue;
                }
                any = true;
                let title = conversation.title.as_deref().unwrap_or((A::TEXT.translate)("Untitled Conversation"));
                // Left-aligned across the tab's width, so titles read as a list and the whole row is the target; the
                // time on the right tells apart conversations that start with the same request.
                let when = conversation.updated.and_then(|seconds| A::conversation_date(seconds)).unwrap_or_default();
                let response = ui
                    .push_id(index, |ui| {
                        ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                            ui.add(egui::Button::selectable(false, title).truncate().right_text(RichText::new(&when).color(tokens.text_dim)))
                        })
                        .inner
                    })
                    .inner
                    .on_hover_text(title);
                focus_first_entry(&response, &mut focus_first);
                if response.clicked() {
                    picked = Some(index);
                }
            }
            if !any {
                super::ui::dim(
                    ui,
                    tokens,
                    if image.is_some() {
                        (A::TEXT.translate)("This image has no saved conversations.")
                    } else {
                        (A::TEXT.translate)("No saved conversations yet.")
                    },
                );
            }
        });
        if keep {
            self.keep_with_image(ui.ctx());
        }
        if picked.is_some() {
            self.history.reading = picked;
            self.history.focus_view = true;
        }
    }

    fn read_conversation(&mut self, ui: &mut Ui, tokens: &Style, index: Option<usize>) {
        let focus = std::mem::take(&mut self.history.focus_view);
        let idle = self.turn == Turn::Idle;
        let (back, resume) = ui
            .horizontal(|ui| {
                let back = ui.button((A::TEXT.translate)("All Conversations"));
                // Continuing replaces the conversation in the Assistant tab, which waits while a request runs.
                let resume = index.map(|_| ui.add_enabled(idle, egui::Button::new((A::TEXT.translate)("Continue This Conversation"))));
                (back, resume)
            })
            .inner;
        if focus {
            back.request_focus();
        }
        let conversation = index.map_or(&self.conversation, |index| &self.previous[index]);
        ui.add(
            Label::new(
                RichText::new(conversation.title.as_deref().unwrap_or((A::TEXT.translate)("Untitled Conversation"))).color(tokens.text).strong(),
            )
            .wrap(),
        );
        super::ui::rule(ui, tokens);
        super::ui::read_only_transcript(ui, tokens, conversation, index.unwrap_or(usize::MAX));
        if back.clicked() || ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.history.reading = None;
            self.history.reading_active = false;
            self.history.focus_view = true;
        } else if let Some(index) = index
            && resume.is_some_and(|button| button.clicked())
        {
            self.history.reading = None;
            self.switch_conversation(ui.ctx(), Some(index));
            self.history.show_assistant = true;
        }
    }

    fn keep_with_image(&mut self, ctx: &egui::Context) {
        let (Some(path), Some(image)) = (&self.path, &self.history.image) else { return };
        if self.turn != Turn::Idle || self.conversation.title.is_none() || is_with_image(&self.conversation, image) {
            return;
        }
        self.conversation.images.push(image.clone());
        if self.history.unreadable || History::write(path, &self.conversation, &self.previous).is_err() {
            self.conversation.images.pop();
            self.history_save_failed(ctx);
            return;
        }
        self.dirty = false;
        ctx.request_repaint();
        self.announcements.push(((A::TEXT.translate)("Conversation Kept with This Image").to_owned(), Politeness::Polite));
    }

    pub(super) fn switch_conversation(&mut self, ctx: &egui::Context, index: Option<usize>) {
        if self.turn != Turn::Idle {
            return;
        }
        let empty = Conversation::default();
        let next = match index {
            Some(index) => match self.previous.get(index) {
                Some(conversation) => conversation,
                None => return,
            },
            None => &empty,
        };
        if let Some(path) = &self.path {
            let previous = std::iter::once(&self.conversation)
                .filter(|conversation| conversation.has_history())
                .chain(self.previous.iter().enumerate().filter_map(|(candidate, conversation)| (Some(candidate) != index).then_some(conversation)));
            if self.history.unreadable || History::write(path, next, previous).is_err() {
                self.history_save_failed(ctx);
                return;
            }
        }
        let next = index.map_or(empty, |index| self.previous.remove(index));
        let previous = std::mem::replace(&mut self.conversation, next);
        if previous.has_history() {
            self.previous.insert(0, previous);
        }
        self.history.reading = None;
        self.history.reading_active = false;
        drop(self.process.take());
        self.end_turn();
        self.work_arrivals.clear();
        self.checkpoints.clear();
        self.checkpoint_due = None;
        self.restore_due = None;
        self.capture_due = None;
        // A canvas recorded for a submission that was never sent belongs to no request: its snapshot goes.
        self.discard_capture = self.captured.is_some();
        self.redactions = super::process::Redactions::new(A::TEXT.translate);
        self.announcements.clear();
        self.draft.clear();
        self.new_canvas = false;
        self.stderr.clear();
        self.initialized = false;
        self.resume_first_turn = false;
        self.restart_process = false;
        self.dirty = false;
        self.focus_message = true;
        self.generation = self.generation.wrapping_add(1);
        if index.is_some() {
            self.announcements.push(((A::TEXT.translate)("Opened conversation.").to_owned(), Politeness::Polite));
        }
    }

    pub(super) fn save(&mut self, ctx: &egui::Context) {
        if self.dirty
            && let Some(path) = &self.path
        {
            if self.history.unreadable || History::write(path, &self.conversation, &self.previous).is_err() {
                self.history_save_failed(ctx);
            } else {
                self.dirty = false;
            }
        }
    }

    fn history_save_failed(&mut self, ctx: &egui::Context) {
        self.error(ctx, (A::TEXT.translate)("Could not save the conversation.").to_owned());
    }
}

fn is_with_image(conversation: &Conversation, image: &Path) -> bool {
    conversation.images.iter().any(|linked| linked == image)
}

fn header_icon(ui: &mut Ui, icon: &'static str, label: &'static str, enabled: bool) -> Response {
    IconButton::new(IconId::new(icon)).label(label).enabled(enabled).show(ui).response.on_hover_text(label)
}

fn focus_first_entry(response: &egui::Response, focus_first: &mut bool) {
    if response.enabled() && std::mem::take(focus_first) {
        response.request_focus();
        response.scroll_to_me(None);
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::super::fixtures::{State as AssistantState, style};
    use super::super::protocol::Item;
    use super::{Conversation, History, is_with_image};

    fn user(text: &str) -> Item {
        Item::User { text: text.to_owned() }
    }

    #[test]
    fn image_recall_only_lists_kept_conversations_and_restores_the_session() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let photo = tempfile::NamedTempFile::new_in(directory.path())?;
        let image = photo.path().canonicalize()?;
        let ctx = egui::Context::default();
        let mut state = AssistantState::open(Some(directory.path()), None, None, None);
        state.set_document(true, photo.path().to_str());
        state.add(&ctx, user("Regular conversation"));
        state.switch_conversation(&ctx, None);
        state.add(&ctx, user("Kept conversation"));
        state.conversation.session_id = Some("kept-session".to_owned());
        state.keep_with_image(&ctx);
        state.switch_conversation(&ctx, None);

        let mut reopened = AssistantState::open(Some(directory.path()), None, None, None);
        reopened.set_document(true, photo.path().to_str());
        assert!(reopened.conversation.items.is_empty());
        assert_eq!(reopened.previous.len(), 2);
        let kept = reopened.previous.iter().position(|conversation| is_with_image(conversation, &image));
        assert!(kept.is_some());
        assert_eq!(reopened.previous.iter().filter(|conversation| is_with_image(conversation, &image)).count(), 1);
        reopened.switch_conversation(&ctx, kept);
        assert_eq!(reopened.conversation.title.as_deref(), Some("Kept conversation"));
        assert_eq!(reopened.conversation.session_id.as_deref(), Some("kept-session"));
        Ok(())
    }

    #[test]
    fn unreadable_history_is_preserved_when_starting_a_conversation() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = History::path(directory.path());
        std::fs::create_dir_all(directory.path().join("assistant"))?;
        let invalid = b"{";
        std::fs::write(&path, invalid)?;
        let ctx = egui::Context::default();
        let mut state = AssistantState::open(Some(directory.path()), None, None, None);
        state.add(&ctx, user("My current message"));
        state.switch_conversation(&ctx, None);
        assert_eq!(state.conversation.title.as_deref(), Some("My current message"));
        assert_eq!(std::fs::read(&path)?, invalid);
        Ok(())
    }

    #[test]
    fn a_new_launch_starts_a_new_conversation_and_lists_the_last_one_first() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let ctx = egui::Context::default();
        let mut state = AssistantState::open(Some(directory.path()), None, None, None);
        state.add(&ctx, user("Older request"));
        state.switch_conversation(&ctx, None);
        state.add(&ctx, user("Last request"));
        state.save(&ctx);

        let reopened = AssistantState::open(Some(directory.path()), None, None, None);
        assert!(!reopened.conversation.has_history());
        let titles: Vec<_> = reopened.previous.iter().map(|conversation| conversation.title.as_deref()).collect();
        assert_eq!(titles, [Some("Last request"), Some("Older request")]);
        Ok(())
    }

    #[test]
    fn a_past_conversation_reopened_without_a_new_message_keeps_its_place_by_time() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let at = |title: &str, updated: Option<i64>| Conversation {
            title: Some(title.to_owned()),
            session_id: Some(title.to_owned()),
            updated,
            ..Conversation::default()
        };
        let reopened = at("Reopened yesterday's request", Some(100));
        History::write(&History::path(directory.path()), &reopened, [&at("Untimed request", None), &at("Today's request", Some(200))])?;
        let state = AssistantState::open(Some(directory.path()), None, None, None);
        let titles: Vec<_> = state.previous.iter().map(|conversation| conversation.title.as_deref()).collect();
        assert_eq!(titles, [Some("Today's request"), Some("Reopened yesterday's request"), Some("Untimed request")]);
        Ok(())
    }

    /// A row is named by its title, then the time it was last used.
    fn starts_with(title: &str) -> impl Fn(&egui_kittest::kittest::AccessKitNode<'_>) -> bool + '_ {
        move |node| node.label().is_some_and(|label| label.starts_with(title))
    }

    #[test]
    fn the_conversations_tab_reads_a_past_conversation_and_continues_it_by_keyboard() {
        let mut state = AssistantState::default();
        let ctx = egui::Context::default();
        state.add(&ctx, user("First request"));
        state.switch_conversation(&ctx, None);
        state.add(&ctx, user("Second request"));
        let tokens = style();
        let mut harness = Harness::builder().build_ui_state(|ui, state| state.conversations_tab(ui, &tokens), state);
        harness.run_steps(1);
        assert!(harness.query_by(starts_with("Second request")).is_none(), "the current conversation stays in the Assistant tab");
        harness.get_by(starts_with("First request")).focus();
        harness.run_steps(1);
        harness.key_press(egui::Key::Enter);
        harness.run_steps(2);
        assert!(harness.get_by_label("All Conversations").is_focused());
        assert_eq!(harness.state().conversation.title.as_deref(), Some("Second request"), "reading does not switch");
        harness.key_press(egui::Key::Tab);
        harness.run_steps(1);
        assert!(harness.get_by_label("Continue This Conversation").is_focused());
        harness.key_press(egui::Key::Enter);
        harness.run_steps(2);
        assert_eq!(harness.state().conversation.title.as_deref(), Some("First request"));
        assert!(harness.state().history.show_assistant);
        assert_eq!(harness.state().previous.first().and_then(|conversation| conversation.title.as_deref()), Some("Second request"));
    }
}

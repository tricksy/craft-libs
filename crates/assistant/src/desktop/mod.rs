mod gates;
mod history;
mod host;
mod markdown;
mod plugin;
mod process;
mod protocol;
mod question;
mod routing;
mod settings;
pub mod setup;
mod store;
mod ui;

#[cfg(test)]
mod fixtures;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use host::{App, Canvas, EmbeddedPlugin, GatePolicy, Knowledge, LaunchPolicy, NoKnowledge, PaneText, Style, TurnEvidence};
pub use process::{ClaudeJob, JobEvent, McpServer, StartError, configured_stdio_server, find_claude, sibling_cli};
#[cfg(feature = "test-support")]
pub use process::{TestLaunch, test_launch_arguments};
pub use protocol::Permission;
pub use routing::{Change, Fence};
pub use settings::{AssistantSettings, ConfirmationPolicy, ModelChoice};
pub use ui::{dim, markdown_reply, rule, title};

use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use craft_ui::runtime::access::{Politeness, announce};

use self::history::HistoryPane;
use self::process::{Launch, Output, Process, Redactions};
use self::protocol::{Answers, Decision, Event, Item, Model, QuestionStatus};
use self::question::QuestionCard;
use self::routing::FenceOutcome;
use self::store::{Conversation, History};

/// The app's current agent bridge. Launch flags select the packaged launcher token.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Bridge {
    pub port: u16,
    pub launch_flags: bool,
}

/// Companion tabs a pane interaction asked the host to bring forward.
#[derive(Clone, Copy)]
pub struct RequestedTabs {
    pub conversations: bool,
    pub assistant: bool,
}

#[derive(Default, PartialEq, Eq)]
pub enum Turn {
    #[default]
    Idle,
    Classifying,
    Running,
    Stopping,
}

struct Classification {
    process: Process,
    bridge: Bridge,
    submission: Submission,
    started: Instant,
}

struct Submission {
    text: String,
    new_canvas: bool,
}

pub struct Pending {
    pub index: usize,
    pub request: PendingRequest,
    document_change_id: Option<String>,
}

pub enum PendingRequest {
    Permission(Permission),
    Question(QuestionCard),
}

impl PendingRequest {
    fn id(&self) -> String {
        match self {
            Self::Permission(request) => request.id.clone(),
            Self::Question(card) => card.request.id.clone(),
        }
    }
}

enum Reply {
    Permission(bool),
    Question(Option<Answers>),
}

struct WorkArrival {
    at: Instant,
    label: Option<String>,
}

pub struct AssistantState<A: App> {
    settings: AssistantSettings,
    confirmation: ConfirmationPolicy,
    classification: Option<Classification>,
    conversation: Conversation,
    previous: Vec<Conversation>,
    history: HistoryPane,
    knowledge: A::Knowledge,
    evidence: Option<TurnEvidence>,
    gates: gates::TurnGates,
    path: Option<PathBuf>,
    write_dir: Option<PathBuf>,
    link_token_file: Option<PathBuf>,
    launch_token_file: Option<PathBuf>,
    process: Option<Process>,
    redactions: Redactions,
    pending: VecDeque<Pending>,
    announcements: Vec<(String, Politeness)>,
    draft: String,
    new_canvas: bool,
    turn: Turn,
    turn_started: Option<Instant>,
    work_arrivals: BTreeMap<usize, WorkArrival>,
    stderr: String,
    resume_first_turn: bool,
    restart_process: bool,
    /// The turn started a helper agent, or was stopped: work of this child may outlive it, so the child is replaced
    /// when the turn ends and nothing it left running can act in a later turn.
    retire_child_after_turn: bool,
    initialized: bool,
    setup: setup::Setup,
    load_failed: bool,
    dirty: bool,
    interrupt_id: u64,
    generation: u64,
    focus_message: bool,
    focus_request: Option<usize>,
    /// The canvas as each request of this conversation found it, by the index of the request's message, while the
    /// document stays open.
    checkpoints: BTreeMap<usize, Checkpoint>,
    /// A request just sent whose canvas is still to be recorded.
    checkpoint_due: Option<usize>,
    /// The request the person asked to go back to before.
    restore_due: Option<usize>,
    /// A submission whose canvas is to be recorded, by its title.
    capture_due: Option<String>,
    /// The canvas recorded for the last submission, until its request is sent.
    captured: Option<Checkpoint>,
    /// The documents open now, by id.
    open_documents: Vec<u64>,
    /// The document in front now.
    active_document: Option<u64>,
    /// The last submission was not sent: the snapshot taken for it is to be removed.
    discard_capture: bool,
    /// Snapshots of submissions that were never sent, by document, to delete once their document is in front.
    stale_snapshots: Vec<(u64, u64)>,
}

/// What the canvas was when a request was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checkpoint {
    /// No document was open: there is nothing to go back to.
    NoDocument,
    /// A snapshot of document `doc` in its History panel.
    Snapshot { doc: u64, snapshot: u64 },
}

/// Whether a request's work can be undone from its work row, and if not, why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    Ready,
    Busy,
    NoDocument,
    /// The document is open but another one is in front.
    Hidden,
    Closed,
}

impl<A: App> Default for AssistantState<A> {
    fn default() -> Self {
        Self {
            settings: Default::default(),
            confirmation: Default::default(),
            classification: Default::default(),
            conversation: Default::default(),
            previous: Default::default(),
            history: Default::default(),
            knowledge: Default::default(),
            evidence: Default::default(),
            gates: Default::default(),
            path: Default::default(),
            write_dir: Default::default(),
            link_token_file: Default::default(),
            launch_token_file: Default::default(),
            process: Default::default(),
            redactions: Redactions::new(A::TEXT.translate),
            pending: Default::default(),
            announcements: Default::default(),
            draft: Default::default(),
            new_canvas: Default::default(),
            turn: Default::default(),
            turn_started: Default::default(),
            work_arrivals: Default::default(),
            stderr: Default::default(),
            resume_first_turn: Default::default(),
            restart_process: Default::default(),
            retire_child_after_turn: Default::default(),
            initialized: Default::default(),
            setup: setup::Setup::new(A::SETUP_CHECKS_CODEX),
            load_failed: Default::default(),
            dirty: Default::default(),
            interrupt_id: Default::default(),
            generation: Default::default(),
            focus_message: Default::default(),
            focus_request: Default::default(),
            checkpoints: Default::default(),
            checkpoint_due: Default::default(),
            restore_due: Default::default(),
            capture_due: Default::default(),
            captured: Default::default(),
            open_documents: Default::default(),
            active_document: Default::default(),
            discard_capture: Default::default(),
            stale_snapshots: Default::default(),
        }
    }
}

impl<A: App> AssistantState<A> {
    pub fn open(
        settings_dir: Option<&Path>,
        write_dir: Option<PathBuf>,
        link_token_file: Option<PathBuf>,
        launch_token_file: Option<PathBuf>,
    ) -> Self {
        let path = settings_dir.map(History::path);
        let knowledge = path.as_deref().map_or_else(A::Knowledge::default, A::Knowledge::open);
        let mut state = Self { knowledge, path, write_dir, link_token_file, launch_token_file, focus_message: true, ..Self::default() };
        if let Some(path) = &state.path {
            match History::read(path) {
                Ok(mut history) => {
                    let config = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from);
                    if let Some(config) = config.or_else(|| std::env::home_dir().map(|home| home.join(".claude"))) {
                        history.date_from_sessions(&config.join("projects"));
                    }
                    // Each launch starts a new conversation; the last one waits first in the Conversations tab.
                    state.previous = history.previous;
                    if history.active.has_history() {
                        state.previous.insert(0, history.active);
                    }
                    // Newest first; conversations with no known time keep their order at the end.
                    state.previous.sort_by_key(|conversation| std::cmp::Reverse(conversation.updated));
                }
                Err(_) => {
                    state.load_failed = true;
                    state.history.unreadable = true;
                }
            }
        }
        state
    }

    pub fn set_settings(&mut self, settings: AssistantSettings) {
        self.settings = settings;
    }

    pub fn start_new_canvas(&mut self, ctx: &egui::Context) {
        self.new_canvas = true;
        self.focus_on_open();
        self.announcements.push((A::new_canvas_hint().to_owned(), Politeness::Polite));
        ctx.request_repaint();
    }

    pub fn requested_tabs(&mut self) -> RequestedTabs {
        RequestedTabs { conversations: std::mem::take(&mut self.history.show_tab), assistant: std::mem::take(&mut self.history.show_assistant) }
    }

    pub fn knowledge(&self) -> &A::Knowledge {
        &self.knowledge
    }

    pub fn knowledge_mut(&mut self) -> &mut A::Knowledge {
        &mut self.knowledge
    }

    pub fn redact(&self, text: &mut String) {
        self.redactions.redact(text);
    }

    pub fn start_setup(&mut self, ctx: &egui::Context, integration: setup::Integration) {
        self.setup.integration = integration;
        self.setup.start(ctx);
    }

    pub fn take_setup_action(&mut self) -> Option<setup::Action> {
        self.setup.action.take()
    }

    pub fn login(&mut self, ctx: &egui::Context) {
        self.setup.login(ctx);
    }

    pub fn poll_setup(&mut self, ctx: &egui::Context, preferences_visible: bool) {
        let [claude, codex] = self.setup.poll(ctx, preferences_visible, A::TEXT.translate);
        if preferences_visible {
            for status in [claude, codex].into_iter().flatten() {
                announce(ctx, status, Politeness::Polite);
            }
        } else if let Some(status) = claude {
            self.announcements.push((status.to_owned(), Politeness::Polite));
        }
    }

    pub fn preferences(&self, integration: setup::Integration) -> setup::PreferencesSetup {
        self.setup.preferences(integration)
    }

    pub fn start_preferences(&mut self, ctx: &egui::Context) {
        self.setup.start_preferences(ctx);
    }

    pub fn refresh_preferences(&mut self, ctx: &egui::Context) {
        self.setup.refresh_preferences(ctx);
    }

    pub fn focus_on_open(&mut self) {
        if let Some(pending) = self.pending.front().filter(|_| self.turn == Turn::Running) {
            self.focus_request = Some(pending.index);
            self.focus_message = false;
        } else {
            self.focus_message = true;
        }
    }

    /// Update the validated write folder and retire children using the previous one.
    pub fn set_write_dir(&mut self, ctx: &egui::Context, directory: Option<PathBuf>) {
        if self.write_dir == directory {
            return;
        }
        self.write_dir = directory;
        let classified = self.classification.take().is_some();
        let connected = self.process.take().is_some();
        if classified || connected {
            self.restart_process = false;
            if classified {
                self.drop_capture();
            }
            self.preserve_incomplete_check(ctx);
            self.end_turn();
            self.error(ctx, (A::TEXT.translate)("The assistant disconnected because the agent connection changed.").to_string());
            self.save(ctx);
        }
    }

    /// Identifies the running child connected to this control bridge.
    pub fn connection_id(&self, bridge: Option<Bridge>) -> Option<u32> {
        let process = self.process.as_ref().filter(|process| bridge.is_some_and(|bridge| bridge.port == process.port))?;
        process.connection_id()
    }

    /// Checks the child again before releasing work held for this connection.
    pub fn refresh_connection_id(&mut self, bridge: Option<Bridge>) -> Option<u32> {
        let process = self.process.as_mut().filter(|process| bridge.is_some_and(|bridge| bridge.port == process.port))?;
        process.refresh_connection_id()
    }

    pub fn has_write_directory(&self) -> bool {
        self.write_dir.is_some()
    }

    fn token_file(&self, bridge: Bridge) -> Option<&Path> {
        if bridge.launch_flags { self.launch_token_file.as_deref() } else { self.link_token_file.as_deref() }
    }

    fn start(&mut self, ctx: &egui::Context, bridge: Bridge, model: Model, spawn: process::Spawn<A>) -> Result<(), StartError> {
        let token_file = self.token_file(bridge).ok_or(StartError::TokenFile)?;
        let launch =
            Launch { port: bridge.port, token_file, directory: self.write_dir.as_deref(), resume: self.conversation.session_id.as_deref(), model };
        let (process, redactions) = spawn(launch, &self.knowledge, ctx)?;
        self.resume_first_turn = self.conversation.session_id.is_some();
        self.initialized = false;
        self.stderr.clear();
        let has_design_skills = process.has_design_skills;
        self.process = Some(process);
        self.redactions = redactions;
        if !has_design_skills {
            self.add(ctx, Item::DesignSkillsMissing);
        }
        Ok(())
    }

    fn send(&mut self, ctx: &egui::Context, bridge: Bridge) {
        if self.turn != Turn::Idle || self.draft.trim().is_empty() {
            return;
        }
        let submission = Submission { text: self.draft.clone(), new_canvas: self.new_canvas };
        self.captured = None;
        self.capture_due = Some(store::title(&submission.text).unwrap_or_default());
        if let Some(model) = routing::manual_model(self.settings.model) {
            self.send_with_model(ctx, bridge, model, submission);
            return;
        }
        match Process::classify(self.write_dir.as_deref(), &submission.text, &A::LAUNCH, ctx) {
            Ok(process) => {
                self.turn = Turn::Classifying;
                self.classification = Some(Classification { process, bridge, submission, started: Instant::now() });
                self.announcements.push(((A::TEXT.translate)("Choosing a model…").to_owned(), Politeness::Polite));
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            Err(StartError::MissingClaude) => {
                self.setup.auth = setup::Auth::Missing;
                self.error(ctx, start_message::<A>(StartError::MissingClaude));
                self.drop_capture();
            }
            Err(_) => self.send_with_classification(ctx, bridge, submission, None),
        }
    }

    fn send_with_model(&mut self, ctx: &egui::Context, bridge: Bridge, model: Model, submission: Submission) {
        if self.process.as_ref().is_some_and(|process| process.model != model || process.port != bridge.port) {
            drop(self.process.take());
        }
        if self.process.is_none()
            && let Err(err) = self.start(ctx, bridge, model, Process::start::<A>)
        {
            if matches!(err, StartError::MissingClaude) {
                self.setup.auth = setup::Auth::Missing;
            }
            self.error(ctx, start_message::<A>(err));
            self.drop_capture();
            return;
        }
        let news = self.conversation.canvas_news();
        let request = if news.is_empty() {
            A::request_text(&submission.text, submission.new_canvas)
        } else {
            let notes = news
                .into_iter()
                .map(|note| match note {
                    store::CanvasNote::WentBack(request) => A::canvas_note(request, true),
                    store::CanvasNote::Reapplied(request) => A::canvas_note(request, false),
                })
                .collect::<Vec<_>>()
                .join("\n");
            Cow::Owned(format!("{notes}\n\n{}", A::request_text(&submission.text, submission.new_canvas)))
        };
        if self.process.as_ref().is_some_and(|process| process.submit(&request)) {
            self.turn = Turn::Running;
            self.turn_started = Some(Instant::now());
            self.confirmation = self.settings.confirmation;
            let Submission { text, new_canvas } = submission;
            if new_canvas {
                self.new_canvas = false;
            }
            if self.draft == text {
                self.draft.clear();
            }
            let mut evidence = text.clone();
            self.redactions.redact(&mut evidence);
            let index = self.add(ctx, Item::User { text });
            self.evidence = Some(TurnEvidence { index, messages: vec![serde_json::json!(evidence)] });
            self.checkpoint_due = Some(index);
            self.add(ctx, Item::Model { model });
        } else {
            self.send_failed(ctx);
            self.drop_capture();
        }
    }

    /// The latest request was written to Claude Code but the write failed: nothing of it reached the canvas.
    fn forget_unsent_request(&mut self) {
        if self.checkpoint_due.take().is_some() {
            self.discard_capture = true;
        } else if let Some(index) = self.conversation.unanswered_request()
            && let Some(checkpoint) = self.checkpoints.remove(&index)
            && let Checkpoint::Snapshot { doc, snapshot } = checkpoint
        {
            self.stale_snapshots.push((doc, snapshot));
        }
    }

    /// The last submission was not sent: no request owns the canvas recorded for it.
    fn drop_capture(&mut self) {
        if self.capture_due.take().is_none() {
            self.discard_capture = true;
        }
    }

    fn send_with_classification(&mut self, ctx: &egui::Context, bridge: Bridge, submission: Submission, model: Option<Model>) {
        let model = model.unwrap_or_else(|| {
            self.error(ctx, (A::TEXT.translate)("Could not choose a model automatically. Using Sonnet.").to_owned());
            Model::Sonnet
        });
        self.send_with_model(ctx, bridge, model, submission);
    }

    fn stop(&mut self, ctx: &egui::Context) {
        if self.turn == Turn::Classifying {
            drop(self.classification.take());
            self.drop_capture();
            self.end_turn();
            return;
        }
        if self.turn == Turn::Running {
            self.interrupt_id = self.interrupt_id.wrapping_add(1);
            if self.write(ctx, &protocol::interrupt(self.interrupt_id)) {
                self.turn = Turn::Stopping;
                self.focus_request = None;
                self.retire_child_after_turn = true;
                // What the person had not answered yet is refused now, so the interrupted work need not wait for it.
                for pending in std::mem::take(&mut self.pending) {
                    if let Some(process) = &self.process
                        && !process.send(&protocol::request_ended(pending.request.id(), A::LAUNCH.request_ended))
                    {
                        self.restart_process = true;
                    }
                    self.conversation.dismiss(pending.index);
                }
            }
        }
    }

    fn answer(&mut self, ctx: &egui::Context, reply: Reply) {
        if self.turn != Turn::Running {
            return;
        }
        let Some(Pending { index, request, document_change_id }) = self.pending.pop_front() else { return };
        match (request, reply) {
            (PendingRequest::Permission(request), Reply::Permission(allow)) => {
                if self.write(ctx, &protocol::permission_response(&request, allow, A::LAUNCH.permission_denied)) {
                    self.conversation.decide(index, if allow { Decision::Allow } else { Decision::Deny });
                    if allow {
                        self.track_document_change(document_change_id, request);
                    }
                } else {
                    self.conversation.dismiss(index);
                }
            }
            (PendingRequest::Question(card), Reply::Question(mut answers)) => {
                if self.write(ctx, &protocol::question_response(card.request, answers.as_ref(), A::LAUNCH.question_deferred)) {
                    if let Some(answers) = &mut answers {
                        if !answers.is_empty() {
                            self.record_interview_answer();
                        }
                        protocol::map_answers(answers, |text| self.redactions.redact(text));
                        if let Some(evidence) = &mut self.evidence {
                            evidence.messages.push(serde_json::json!({"interview_answers": answers}));
                        }
                    }
                    self.conversation.answer(index, answers);
                } else {
                    self.conversation.dismiss(index);
                }
            }
            (request, _) => self.pending.push_front(Pending { index, request, document_change_id }),
        }
        self.focus_request = self.pending.front().map(|pending| pending.index);
        self.focus_message = self.focus_request.is_none();
    }

    fn write(&mut self, ctx: &egui::Context, message: &serde_json::Value) -> bool {
        if self.process.as_ref().is_some_and(|process| process.send(message)) {
            true
        } else {
            self.send_failed(ctx);
            false
        }
    }

    fn send_failed(&mut self, ctx: &egui::Context) {
        self.error(ctx, (A::TEXT.translate)("Could not send a message to Claude Code.").to_string());
    }

    pub fn poll(&mut self, ctx: &egui::Context, bridge: Option<Bridge>) {
        if std::mem::take(&mut self.load_failed) {
            self.error(ctx, (A::TEXT.translate)("Could not read the saved conversation.").to_string());
            // Preserve the unreadable history so it can be restored outside the app.
            self.dirty = false;
        }
        self.knowledge.poll(ctx);
        self.poll_classification(ctx, bridge);
        self.poll_process(ctx, bridge, Process::start::<A>);
    }

    fn poll_process(&mut self, ctx: &egui::Context, bridge: Option<Bridge>, spawn: process::Spawn<A>) {
        let Some(mut process) = self.process.take() else { return };
        let mut outputs = Vec::new();
        process.drain(|output| outputs.push(output));
        let connected = bridge.is_some_and(|bridge| bridge.port == process.port);
        for output in outputs {
            self.receive(ctx, output, connected.then_some(&process));
        }
        if std::mem::take(&mut self.restart_process) {
            let model = process.model;
            drop(process);
            if std::mem::take(&mut self.gates.resume_check)
                && let Some(bridge) = bridge
            {
                self.resume_for_check(ctx, bridge, model, spawn);
            }
            return;
        }
        if !connected {
            self.preserve_incomplete_check(ctx);
            self.end_turn();
            self.error(ctx, (A::TEXT.translate)("The assistant disconnected because the agent connection changed.").to_string());
            self.save(ctx);
            return;
        }
        match process.exit(ctx) {
            Ok(None) => self.process = Some(process),
            Ok(Some(status)) => self.exited(ctx, status.to_string()),
            Err(err) => self.exited(ctx, err.to_string()),
        }
    }

    fn poll_classification(&mut self, ctx: &egui::Context, bridge: Option<Bridge>) {
        const CLASSIFICATION_TIMEOUT: Duration = Duration::from_secs(25);
        let Some(mut job) = self.classification.take() else { return };
        if bridge != Some(job.bridge) {
            self.end_turn();
            self.drop_capture();
            self.error(ctx, (A::TEXT.translate)("The assistant disconnected because the agent connection changed.").to_string());
            return;
        }
        let mut resolved = None;
        job.process.drain(|output| match output {
            Output::Stdout(line) if resolved.is_none() => resolved = routing::classifier_result(&line),
            Output::WriteFailed { .. } => resolved = Some(None),
            _ => {}
        });
        if resolved.is_none() && job.started.elapsed() < CLASSIFICATION_TIMEOUT && matches!(job.process.exit(ctx), Ok(None)) {
            self.classification = Some(job);
            return;
        }
        drop(job.process);
        self.end_turn();
        self.send_with_classification(ctx, job.bridge, job.submission, resolved.flatten());
    }

    fn receive(&mut self, ctx: &egui::Context, output: Output, process: Option<&Process>) {
        // Outputs after the result still belong to the retiring child, including late helper permission requests.
        if self.gates.resume_check {
            return;
        }
        match output {
            Output::Stdout(line) => {
                for event in protocol::parse(&line) {
                    self.event(ctx, event, process);
                }
            }
            Output::Stderr(mut line) if !line.trim().is_empty() => {
                self.redactions.redact(&mut line);
                self.stderr = line;
            }
            Output::WriteFailed { error: err, submission } => {
                // The person's message never reached Claude, so no work of its own is on the canvas to go back from:
                // the canvas recorded for it goes, whether it is still on its way to the request or already kept for
                // it. Lines are written in order and a turn takes one message, so it is the latest request.
                if submission {
                    self.forget_unsent_request();
                }
                // A child that cannot be written to is not used for another turn, even while it still runs.
                self.restart_process = true;
                self.preserve_incomplete_check(ctx);
                self.end_turn();
                self.error(ctx, format!("{} {err}", (A::TEXT.translate)("Could not write to Claude Code.")));
                self.save(ctx);
            }
            _ => {}
        }
    }

    fn event(&mut self, ctx: &egui::Context, event: Event, process: Option<&Process>) {
        match event {
            Event::Init(session) => {
                self.initialized = true;
                self.remember_session(Some(session));
            }
            Event::Item(item) => {
                self.observe_gate_skill(&item);
                if let Item::Tool { name, input } = &item
                    && leaves_work_running(name, input)
                {
                    self.retire_child_after_turn = true;
                }
                self.add(ctx, item);
            }
            Event::ToolResult { tool_use_id, error, text, from_helper } => {
                if let Some(id) = tool_use_id {
                    self.resolve_document_change(&id, error, &text);
                }
                if !from_helper {
                    self.add(ctx, Item::ToolResult { error, text: protocol::first_line(&text) });
                }
            }
            Event::Permission { mut request, tool_use_id } => {
                if let Some(reason) = A::deny(&request) {
                    if let Some(process) = process
                        && !process.send(&protocol::permission_denied(request, reason))
                    {
                        self.send_failed(ctx);
                    }
                    return;
                }
                let fence = if self.confirmation == ConfirmationPolicy::Never {
                    routing::check_fence(&request, self.write_dir.as_deref())
                } else {
                    FenceOutcome::Allow
                };
                if let FenceOutcome::Deny(fence) = fence {
                    // Shown as a refused step, so the person sees what was stopped and why.
                    let reason = A::fence_reason(fence);
                    let item = Item::Permission { name: request.name.clone(), description: reason.to_owned(), decision: Some(Decision::Deny) };
                    if let Some(process) = process
                        && !process.send(&protocol::permission_denied(request, reason))
                    {
                        self.error(ctx, (A::TEXT.translate)("Could not send a message to Claude Code.").to_string());
                    }
                    self.add(ctx, item);
                    return;
                }
                if self.turn != Turn::Running {
                    self.refuse_outside_turn(ctx, PendingRequest::Permission(request), process);
                    return;
                }
                let document_change_id = tool_use_id.filter(|_| Self::changes_document(&request));
                if let Some(process) = process
                    && fence == FenceOutcome::Allow
                    && routing::can_run_without_confirmation(self.confirmation, A::change(&request))
                {
                    if !process.send(&protocol::permission_response(&request, true, A::LAUNCH.permission_denied)) {
                        self.send_failed(ctx);
                    } else {
                        self.track_document_change(document_change_id, request);
                    }
                    return;
                }
                let full_input = A::show_full_input(&request);
                if full_input {
                    request.description = serde_json::to_string_pretty(&request.input).unwrap_or_default();
                }
                self.redactions.redact(&mut request.name);
                self.redactions.redact(&mut request.description);
                if !full_input {
                    shorten_line(&mut request.description);
                }
                let item = Item::Permission { name: request.name.clone(), description: request.description.clone(), decision: None };
                self.queue_request(ctx, item, PendingRequest::Permission(request), document_change_id);
            }
            Event::Question(request) => {
                if self.turn != Turn::Running {
                    self.refuse_outside_turn(ctx, PendingRequest::Question(QuestionCard::new(request, &self.redactions)), process);
                    return;
                }
                let card = QuestionCard::new(request, &self.redactions);
                let item = Item::Question { questions: card.prompts.clone(), answers: None, status: QuestionStatus::Pending };
                self.queue_request(ctx, item, PendingRequest::Question(card), None);
            }
            Event::Result { session_id, error, reply } => self.result(ctx, session_id, error, reply, process),
        }
    }

    fn queue_request(&mut self, ctx: &egui::Context, item: Item, request: PendingRequest, document_change_id: Option<String>) {
        let index = self.add(ctx, item);
        if self.pending.is_empty() {
            self.focus_request = Some(index);
            self.focus_message = false;
        }
        self.pending.push_back(Pending { index, request, document_change_id });
    }

    fn remember_session(&mut self, id: Option<String>) {
        // A resumed invocation can emit its own ID. The existing conversation owns the resume ID.
        if self.conversation.session_id.is_none()
            && let Some(id) = id.filter(|id| self.redactions.permits_session_id(id))
        {
            self.conversation.session_id = Some(id);
            self.dirty = true;
        }
    }

    fn result(&mut self, ctx: &egui::Context, session_id: Option<String>, error: Option<String>, reply: Option<String>, process: Option<&Process>) {
        let resume_failed =
            std::mem::take(&mut self.resume_first_turn) && self.turn != Turn::Stopping && error.as_deref().is_some_and(routing::missing_session);
        if error.is_none() {
            self.remember_session(session_id);
            if self.continue_for_check(ctx, process) {
                let mut original_reply = reply.unwrap_or_default();
                self.redactions.redact(&mut original_reply);
                self.gates.reply_before_check = Some(original_reply);
                self.save(ctx);
                return;
            }
        }
        // A turn the person stopped ends with Claude Code's own note about the interruption: not an error to show.
        let stopped = self.turn == Turn::Stopping;
        let evidence = (self.turn == Turn::Running && error.is_none()).then(|| self.evidence.take()).flatten();
        self.preserve_incomplete_check(ctx);
        self.end_turn_with(process);
        let succeeded = error.is_none();
        if let Some(error) = error.filter(|error| !(stopped && protocol::interruption_note(error))) {
            self.error(ctx, if error.is_empty() { (A::TEXT.translate)("Claude Code reported an error.").to_string() } else { error });
        }
        if stopped {
            self.add(ctx, protocol::Item::Notice { text: (A::TEXT.translate)("Stopped.").to_owned(), warning: false, sent_prompt: None });
        }
        if resume_failed {
            self.resume_failed(ctx);
            self.restart_process = true;
        } else if succeeded && let (Some(evidence), Some(session)) = (evidence, &self.conversation.session_id) {
            let mut reply = reply.unwrap_or_default();
            self.redactions.redact(&mut reply);
            self.knowledge.enqueue(session.clone(), evidence, reply);
            ctx.request_repaint();
        }
        self.save(ctx);
    }

    fn exited(&mut self, ctx: &egui::Context, status: String) {
        let resume_failed = std::mem::take(&mut self.resume_first_turn) && !self.initialized && routing::missing_session(&self.stderr);
        self.preserve_incomplete_check(ctx);
        self.end_turn();
        let label = (A::TEXT.translate)("Claude Code exited.");
        let detail = if self.stderr.is_empty() { format!("{label} {status}") } else { format!("{label} {status}\n{}", self.stderr) };
        self.error(ctx, detail);
        if resume_failed {
            self.resume_failed(ctx);
        }
        self.save(ctx);
    }

    fn resume_failed(&mut self, ctx: &egui::Context) {
        self.conversation.session_id = None;
        self.error(ctx, (A::TEXT.translate)("Could not resume the conversation. Your next message will start a new session.").to_string());
    }

    fn end_turn(&mut self) {
        // Every other caller has taken or dropped the process: an ended or dead child waits for nothing.
        self.end_turn_with(None);
    }

    /// Ends the turn. `process` is the live child that sent the turn's requests, when it keeps running.
    fn end_turn_with(&mut self, process: Option<&Process>) {
        self.turn = if self.classification.is_some() { Turn::Classifying } else { Turn::Idle };
        self.turn_started = None;
        self.evidence = None;
        self.gates = gates::TurnGates::default();
        self.dismiss_pending(process);
        self.retire_child_if_due(process);
    }

    fn retire_child_if_due(&mut self, process: Option<&Process>) -> bool {
        let retire = std::mem::take(&mut self.retire_child_after_turn) && process.is_some();
        self.restart_process |= retire;
        retire
    }

    fn dismiss_pending(&mut self, process: Option<&Process>) {
        self.focus_request = None;
        // Claude Code waits for every request it sent: one still open when the turn ends is refused, not left hanging.
        for pending in std::mem::take(&mut self.pending) {
            if let Some(process) = process
                && !process.send(&protocol::request_ended(pending.request.id(), A::LAUNCH.request_ended))
            {
                self.restart_process = true;
            }
            self.conversation.dismiss(pending.index);
        }
    }

    /// A request from a helper agent still working after its turn ended or was stopped is refused at once: nothing
    /// runs unasked outside a turn, and the helper is not left waiting for a reply.
    fn refuse_outside_turn(&mut self, ctx: &egui::Context, request: PendingRequest, process: Option<&Process>) {
        let mut name = match &request {
            PendingRequest::Permission(request) => request.name.clone(),
            PendingRequest::Question(_) => (A::TEXT.translate)("Question").to_owned(),
        };
        self.redactions.redact(&mut name);
        self.add(
            ctx,
            Item::Permission {
                name,
                description: (A::TEXT.translate)("Not run: this turn had ended or was stopped.").to_owned(),
                decision: Some(Decision::Deny),
            },
        );
        let Some(process) = process else { return };
        if !process.send(&protocol::request_ended(request.id(), A::LAUNCH.request_ended)) {
            self.error(ctx, (A::TEXT.translate)("Could not send a message to Claude Code.").to_string());
        }
        // Work in this child outlived its turn: the child is replaced before another turn can start on it.
        if self.turn == Turn::Stopping {
            self.retire_child_after_turn = true;
        } else {
            self.restart_process = true;
        }
    }

    pub fn quit(&mut self, ctx: &egui::Context) {
        self.evidence = None;
        self.knowledge.quit();
        drop(self.classification.take());
        if let Some(mut process) = self.process.take() {
            process.drain(|output| self.receive(ctx, output, None));
            drop(process);
        }
        self.end_turn();
        self.save(ctx);
    }

    /// Records the canvas for a request just sent, and puts it back when the person asks to undo a request's work.
    pub fn sync_canvas(&mut self, ctx: &egui::Context, canvas: &mut impl Canvas) {
        self.open_documents = canvas.document_ids();
        self.active_document = canvas.active_document();
        // The canvas is recorded in the pass that took the submission, before the person can switch documents or
        // edit while a model is still being chosen.
        if let Some(request) = self.capture_due.take() {
            self.captured = if canvas.supports_checkpoints() {
                match self.active_document {
                    None => Some(Checkpoint::NoDocument),
                    Some(doc) => canvas.capture_snapshot(&request).map(|snapshot| Checkpoint::Snapshot { doc, snapshot }),
                }
            } else {
                None
            };
        }
        if let Some(index) = self.checkpoint_due.take()
            && let Some(checkpoint) = self.captured.take()
        {
            self.checkpoints.insert(index, checkpoint);
        }
        if std::mem::take(&mut self.discard_capture)
            && let Some(Checkpoint::Snapshot { doc, snapshot }) = self.captured.take()
        {
            self.stale_snapshots.push((doc, snapshot));
        }
        // A snapshot is deleted from the document in front, so one for another document waits until it comes forward;
        // one whose document closed went with it.
        let open = &self.open_documents;
        self.stale_snapshots.retain(|(doc, _)| open.contains(doc));
        let active = self.active_document;
        for (_, snapshot) in self.stale_snapshots.extract_if(.., |(doc, _)| Some(*doc) == active).collect::<Vec<_>>() {
            // Best effort: a snapshot the person already deleted needs nothing more.
            canvas.delete_snapshot(snapshot);
        }
        self.follow_restores(ctx, canvas);
        let first = self.conversation.first_index();
        self.checkpoints.retain(|index, _| *index >= first);
        let Some(index) = self.restore_due.take() else { return };
        let (Some(Restore::Ready), Some(Checkpoint::Snapshot { snapshot, .. })) = (self.restore_state(index), self.checkpoints.get(&index).copied())
        else {
            return;
        };
        match canvas.restore_snapshot(snapshot) {
            Ok(row) => {
                let (until, request) = self.restored(ctx, index);
                if let Some((doc, state)) = row {
                    self.conversation.restore_watches.insert(index, store::RestoreWatch { doc, state, in_effect: true, request, until });
                }
            }
            Err(error) => self.error(ctx, format!("{} {error}", (A::TEXT.translate)("Could not go back."))),
        }
    }

    /// Follows each going back in its document's history: undoing its step brings the request's work back, and redoing
    /// it undoes the work again, so the conversation and Claude stay in step with the canvas.
    pub fn follow_restores(&mut self, ctx: &egui::Context, canvas: &impl Canvas) {
        // The conversation in front first, then the earlier ones: a going back keeps being followed in its own
        // conversation after the person switches to another, so resuming it tells Claude what the canvas did meanwhile.
        let mut changed = Vec::new();
        for (at, conversation) in std::iter::once(&mut self.conversation).chain(self.previous.iter_mut()).enumerate() {
            conversation.restore_watches.retain(|&index, watch| {
                // A row trimmed from history or dropped from redo can no longer change.
                let Some(in_effect) = canvas.history_row_in_effect(watch.doc, watch.state) else { return false };
                if in_effect != watch.in_effect {
                    watch.in_effect = in_effect;
                    changed.push((at, index, in_effect, watch.request.clone(), watch.until));
                }
                true
            });
        }
        for (at, index, in_effect, request, until) in changed {
            let item =
                if in_effect { Item::Restored { before: index, request, until: Some(until) } } else { Item::Reapplied { before: index, request } };
            match at.checked_sub(1) {
                None => {
                    self.add(ctx, item);
                }
                Some(previous) => {
                    if let Some(conversation) = self.previous.get_mut(previous) {
                        conversation.push(item);
                    }
                }
            }
            self.save(ctx);
        }
    }

    /// Whether the work of the request at `index` can be undone now; `None` when it has no button: its canvas was not
    /// recorded in this run of the app (a conversation from before), or its work is already undone.
    fn restore_state(&self, index: usize) -> Option<Restore> {
        let checkpoint = self.checkpoints.get(&index).filter(|_| !self.conversation.undone(index))?;
        Some(match checkpoint {
            _ if self.turn != Turn::Idle => Restore::Busy,
            Checkpoint::NoDocument => Restore::NoDocument,
            Checkpoint::Snapshot { doc, .. } if self.active_document == Some(*doc) => Restore::Ready,
            Checkpoint::Snapshot { doc, .. } if self.open_documents.contains(doc) => Restore::Hidden,
            Checkpoint::Snapshot { .. } => Restore::Closed,
        })
    }

    /// The canvas went back to before the request at `index`: the conversation marks the work undone and Claude
    /// hears of it with the next message.
    /// Returns where the mark went and the request's title.
    fn restored(&mut self, ctx: &egui::Context, index: usize) -> (usize, String) {
        let request = self.conversation.request_title(index).unwrap_or_default();
        let at = self.add(ctx, Item::Restored { before: index, request: request.clone(), until: None });
        self.save(ctx);
        (at, request)
    }

    fn error(&mut self, ctx: &egui::Context, text: String) {
        self.add(ctx, Item::Error { text });
    }

    fn add(&mut self, ctx: &egui::Context, mut item: Item) -> usize {
        item.map_text(|text| self.redactions.redact(text));
        let mut arrival = None;
        match &mut item {
            Item::Assistant { text } => self.announcements.push((text.clone(), Politeness::Polite)),
            Item::Model { model } => self.announcements.push((model.label(A::TEXT.translate).to_owned(), Politeness::Polite)),
            Item::Error { text } => self.announcements.push((text.clone(), Politeness::Assertive)),
            Item::Notice { text, warning, .. } => {
                self.announcements.push((text.clone(), if *warning { Politeness::Assertive } else { Politeness::Polite }));
            }
            Item::Permission { name, description, .. } => {
                self.announcements.push((format!("{} {name}. {description}", (A::TEXT.translate)("Permission requested.")), Politeness::Assertive));
            }
            Item::Question { questions, .. } => {
                let text = questions.iter().map(|question| question.question.as_str()).collect::<Vec<_>>().join(" ");
                self.announcements.push((format!("{} {text}", (A::TEXT.translate)("Answer requested.")), Politeness::Assertive));
            }
            Item::DesignSkillsMissing => self.announcements.push(((A::TEXT.translate)("Design skills not found").to_owned(), Politeness::Polite)),
            Item::Tool { name, input } => {
                // Keep the label even if the history preview cuts off the JSON parameters.
                let label = (input.chars().nth(SUMMARY_CHARS).is_some()).then(|| {
                    let mut label = (A::TEXT.step_label)(name, input);
                    shorten_line(&mut label);
                    label
                });
                shorten_line(input);
                arrival = Some(WorkArrival { at: Instant::now(), label });
            }
            Item::ToolResult { text, .. } => {
                shorten_line(text);
                arrival = Some(WorkArrival { at: Instant::now(), label: None });
            }
            Item::Restored { .. } => {
                self.announcements.push(((A::TEXT.translate)("Undone. The canvas is back to before that request.").to_owned(), Politeness::Polite))
            }
            Item::Reapplied { .. } => {
                self.announcements.push(((A::TEXT.translate)("The work is back on the canvas.").to_owned(), Politeness::Polite))
            }
            Item::User { .. } => {}
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        self.dirty = true;
        let index = self.conversation.push(item);
        if let Some(arrival) = arrival {
            self.work_arrivals.insert(index, arrival);
        }
        while self.work_arrivals.first_key_value().is_some_and(|(&index, _)| index < self.conversation.dropped) {
            self.work_arrivals.pop_first();
        }
        index
    }

    fn announce(&mut self, ctx: &egui::Context) {
        for (text, politeness) in self.announcements.drain(..) {
            announce(ctx, text, politeness);
        }
    }
}

const SUMMARY_CHARS: usize = 240;

/// Whether a tool call can leave work running past its turn: a helper agent, a background command or a watcher.
/// What it leaves behind reports back to the child later, outside any turn, so the child is replaced when the turn ends.
fn leaves_work_running(name: &str, input: &str) -> bool {
    match name {
        "Agent" | "Task" | "Monitor" => true,
        "Bash" | "PowerShell" => serde_json::from_str::<serde_json::Value>(input).is_ok_and(|input| input["run_in_background"] == true),
        _ => false,
    }
}

fn shorten_line(line: &mut String) {
    if let Some((end, _)) = line.char_indices().nth(SUMMARY_CHARS) {
        line.truncate(end);
        line.push('…');
    }
}

fn start_message<A: App>(err: StartError) -> String {
    match err {
        StartError::MissingClaude => (A::TEXT.translate)("Claude Code was not found. Install Claude Code to use the assistant.").to_string(),
        StartError::MissingBridge => (A::TEXT.translate)(A::LAUNCH.missing_cli).to_string(),
        StartError::TokenFile => (A::TEXT.translate)("The assistant could not open the control token file. Check the agent connection.").to_string(),
        StartError::WorkingDirectory => (A::TEXT.translate)("The assistant could not open the default agent folder.").to_string(),
        StartError::Launch(err) => format!("{} {err}", (A::TEXT.translate)("Could not start Claude Code.")),
    }
}

#[cfg(test)]
mod tests {

    use serde_json::json;

    use super::fixtures::State as AssistantState;
    use super::{Canvas, Pending, PendingRequest, Turn, process::Process, protocol};
    use protocol::{Event, Permission};

    struct EmptyCanvas;

    impl Canvas for EmptyCanvas {
        fn document_ids(&self) -> Vec<u64> {
            Vec::new()
        }

        fn active_document(&self) -> Option<u64> {
            None
        }

        fn capture_snapshot(&mut self, _: &str) -> Option<u64> {
            panic!("no document to capture");
        }

        fn delete_snapshot(&mut self, _: u64) {
            panic!("no snapshot to delete");
        }

        fn restore_snapshot(&mut self, _: u64) -> Result<Option<(u64, u64)>, String> {
            panic!("no snapshot to restore");
        }

        fn history_row_in_effect(&self, _: u64, _: u64) -> Option<bool> {
            None
        }
    }

    struct CanvasWithoutCheckpoints;

    impl Canvas for CanvasWithoutCheckpoints {
        fn document_ids(&self) -> Vec<u64> {
            EmptyCanvas.document_ids()
        }

        fn active_document(&self) -> Option<u64> {
            EmptyCanvas.active_document()
        }

        fn supports_checkpoints(&self) -> bool {
            false
        }

        fn capture_snapshot(&mut self, request: &str) -> Option<u64> {
            EmptyCanvas.capture_snapshot(request)
        }

        fn delete_snapshot(&mut self, snapshot: u64) {
            EmptyCanvas.delete_snapshot(snapshot);
        }

        fn restore_snapshot(&mut self, snapshot: u64) -> Result<Option<(u64, u64)>, String> {
            EmptyCanvas.restore_snapshot(snapshot)
        }

        fn history_row_in_effect(&self, doc: u64, row: u64) -> Option<bool> {
            EmptyCanvas.history_row_in_effect(doc, row)
        }
    }

    fn capture_before_a_request_without_a_document(canvas: &mut impl Canvas) -> Option<super::Restore> {
        let ctx = egui::Context::default();
        let mut state = AssistantState { capture_due: Some("Draw waves".into()), ..AssistantState::default() };
        state.sync_canvas(&ctx, canvas);
        let index = state.add(&ctx, protocol::Item::User { text: "Draw waves".into() });
        state.checkpoint_due = Some(index);
        state.sync_canvas(&ctx, canvas);
        state.restore_state(index)
    }

    #[test]
    fn a_canvas_without_checkpoint_support_offers_no_restore_for_a_request_without_a_document() {
        assert_eq!(capture_before_a_request_without_a_document(&mut CanvasWithoutCheckpoints), None);
        assert_eq!(capture_before_a_request_without_a_document(&mut EmptyCanvas), Some(super::Restore::NoDocument));
    }

    #[test]
    fn background_commands_and_helpers_retire_the_child_but_foreground_commands_do_not() {
        assert!(super::leaves_work_running("Bash", r#"{"command":"codex exec","run_in_background":true}"#));
        assert!(super::leaves_work_running("Agent", "{}"));
        assert!(super::leaves_work_running("Monitor", "{}"));
        assert!(!super::leaves_work_running("Bash", r#"{"command":"ls"}"#));
        assert!(!super::leaves_work_running("Read", r#"{"run_in_background":true}"#));
    }

    #[test]
    fn a_helper_agents_request_after_the_turn_ended_or_stopped_is_refused_not_left_waiting() {
        let ctx = egui::Context::default();
        let request = || Permission { id: "helper-1".into(), name: "Bash".into(), description: "List files".into(), input: json!({"command": "ls"}) };
        for turn in [Turn::Idle, Turn::Stopping] {
            let mut state = AssistantState { turn, confirmation: super::settings::ConfirmationPolicy::Never, ..AssistantState::default() };
            state.event(&ctx, Event::Permission { request: request(), tool_use_id: None }, None);
            assert!(state.pending.is_empty(), "no card waits outside a running turn");
            assert!(
                matches!(state.conversation.items.back(), Some(protocol::Item::Permission { decision: Some(protocol::Decision::Deny), .. })),
                "the person sees the step was refused"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn never_asks_for_opaque_commands_and_responds_immediately_to_clear_ones() {
        let ctx = egui::Context::default();
        let process = Process::echo(&ctx).unwrap();
        let mut state = AssistantState { turn: Turn::Running, confirmation: super::settings::ConfirmationPolicy::Never, ..AssistantState::default() };
        let request = |command: &str| Permission {
            id: command.into(),
            name: "Bash".into(),
            description: "Run a command".into(),
            input: json!({"command": command}),
        };
        let opaque = request("cmd=rm; $cmd -rf build");
        state.event(&ctx, Event::Permission { request: opaque, tool_use_id: None }, Some(&process));
        assert_eq!(state.pending.len(), 1);
        assert!(matches!(state.conversation.items.back(), Some(protocol::Item::Permission { decision: None, .. })));

        let denied = request(r"r\m -rf build");
        let expected = protocol::permission_denied(request(r"r\m -rf build"), "Fixture work-folder refusal.");
        state.event(&ctx, Event::Permission { request: denied, tool_use_id: None }, Some(&process));
        assert_eq!(process.echoed(), expected);
        assert!(matches!(state.conversation.items.back(), Some(protocol::Item::Permission { decision: Some(protocol::Decision::Deny), .. })));

        let allowed = request("ls -la");
        let expected = protocol::permission_response(&allowed, true, "");
        state.event(&ctx, Event::Permission { request: allowed, tool_use_id: None }, Some(&process));
        assert_eq!(process.echoed(), expected);
        assert_eq!(state.pending.len(), 1, "only the opaque request needs a person’s decision");
    }

    #[cfg(unix)]
    #[test]
    fn a_changed_write_directory_retires_the_child_and_classifier() {
        let ctx = egui::Context::default();
        let old = std::path::PathBuf::from("old");
        let next = std::path::PathBuf::from("next");
        let mut state = AssistantState {
            write_dir: Some(old.clone()),
            process: Some(Process::echo(&ctx).unwrap()),
            classification: Some(super::Classification {
                process: Process::echo(&ctx).unwrap(),
                bridge: super::Bridge { port: 0, launch_flags: false },
                submission: super::Submission { text: "new turn".into(), new_canvas: false },
                started: std::time::Instant::now(),
            }),
            turn: Turn::Classifying,
            ..AssistantState::default()
        };
        state.set_write_dir(&ctx, Some(old));
        assert!(state.process.is_some() && state.classification.is_some());
        state.set_write_dir(&ctx, Some(next.clone()));
        assert_eq!(state.write_dir, Some(next));
        assert!(state.process.is_none() && state.classification.is_none());
        assert!(state.turn == Turn::Idle);
    }

    #[cfg(unix)]
    #[test]
    fn stopped_or_helper_turns_refuse_waiting_cards_and_replace_the_child_so_no_old_helper_reaches_a_later_turn() {
        let ctx = egui::Context::default();
        let request = |id: &str| Permission { id: id.into(), name: "Bash".into(), description: "List files".into(), input: json!({"command": "ls"}) };
        let card = |state: &mut AssistantState, id: &str| {
            let index = state.conversation.items.len();
            state.pending.push_back(Pending { index, request: PendingRequest::Permission(request(id)), document_change_id: None });
        };

        // Stop: the waiting card is refused at once, and the child is replaced when the turn ends.
        let mut state = AssistantState { turn: Turn::Running, process: Some(Process::echo(&ctx).unwrap()), ..AssistantState::default() };
        card(&mut state, "waiting-1");
        state.stop(&ctx);
        assert!(state.pending.is_empty(), "Stop leaves no card waiting");
        let process = state.process.take().unwrap();
        state.end_turn_with(Some(&process));
        assert!(state.restart_process, "a stopped turn's child does not carry over to the next turn");

        // A turn that started a helper agent replaces its child when the turn ends.
        let mut state = AssistantState { turn: Turn::Running, ..AssistantState::default() };
        state.event(&ctx, Event::Item(protocol::Item::Tool { name: "Agent".into(), input: String::new() }), Some(&process));
        state.end_turn_with(Some(&process));
        assert!(state.restart_process, "helpers started in a turn end with its child");

        // A plain turn keeps its child.
        let mut state = AssistantState { turn: Turn::Running, ..AssistantState::default() };
        state.end_turn_with(Some(&process));
        assert!(!state.restart_process, "a turn without helpers keeps the child");

        // A stray request outside a turn is refused and its child replaced.
        let mut state = AssistantState::default();
        state.event(&ctx, Event::Permission { request: request("stray-1"), tool_use_id: None }, Some(&process));
        assert!(state.restart_process && state.pending.is_empty());
    }

    #[test]
    fn a_stopped_turn_ends_without_showing_claude_codes_interruption_note_as_an_error() {
        let ctx = egui::Context::default();
        let mut state = AssistantState { turn: Turn::Stopping, ..AssistantState::default() };
        state.event(&ctx, Event::Result { session_id: None, reply: None, error: Some("[ede_diagnostic] result_type=user".into()) }, None);
        assert!(state.turn != Turn::Stopping, "the turn ends");
        assert!(!state.conversation.items.iter().any(|item| matches!(item, protocol::Item::Error { .. })));
        let stopped =
            state.conversation.items.iter().filter(|item| matches!(item, protocol::Item::Notice { text, warning: false, .. } if text == "Stopped."));
        assert_eq!(stopped.count(), 1, "the person can see that the work was stopped");

        for turn in [Turn::Running, Turn::Stopping] {
            let mut state = AssistantState { turn, ..AssistantState::default() };
            state.event(&ctx, Event::Result { session_id: None, reply: None, error: Some("API error".into()) }, None);
            assert!(state.conversation.items.iter().any(|item| matches!(item, protocol::Item::Error { .. })), "a real error still shows");
        }
    }
}

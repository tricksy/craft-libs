//! Fixture access to private desktop pane state for downstream app tests.

use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

use super::{App, AssistantSettings, AssistantState, Style, TurnEvidence, setup, ui};

pub use super::store::{CanvasNote, Conversation};
pub use super::{Checkpoint, Pending, PendingRequest, Restore, Turn};

pub mod protocol {
    pub use super::super::protocol::{Event, Item, Model, Permission, Question, QuestionOption, QuestionRequest, QuestionStatus, parse, user};
}

pub fn can_run_without_confirmation(policy: super::ConfirmationPolicy, change: super::Change) -> bool {
    super::routing::can_run_without_confirmation(policy, change)
}

pub fn user_bubble_colors(style: &Style) -> (egui::Color32, egui::Color32) {
    ui::user_bubble_colors(style)
}
pub fn reply_color(style: &Style) -> egui::Color32 {
    ui::reply_color(style)
}

impl<A: App> AssistantState<A> {
    pub fn test_auth_mut(&mut self) -> &mut setup::Auth {
        &mut self.setup.auth
    }
    pub fn test_codex_mut(&mut self) -> &mut setup::Auth {
        &mut self.setup.codex
    }
    pub fn test_focused_mut(&mut self) -> &mut bool {
        &mut self.setup.focused
    }
    pub fn test_draft(&self) -> &str {
        &self.draft
    }
    pub fn test_draft_mut(&mut self) -> &mut String {
        &mut self.draft
    }
    pub fn test_turn_mut(&mut self) -> &mut Turn {
        &mut self.turn
    }
    pub fn test_turn_started_mut(&mut self) -> &mut Option<Instant> {
        &mut self.turn_started
    }
    pub fn test_settings_mut(&mut self) -> &mut AssistantSettings {
        &mut self.settings
    }
    pub fn test_conversation(&self) -> &Conversation {
        &self.conversation
    }
    pub fn test_conversation_mut(&mut self) -> &mut Conversation {
        &mut self.conversation
    }
    pub fn test_pending(&self) -> &VecDeque<Pending> {
        &self.pending
    }
    pub fn test_pending_mut(&mut self) -> &mut VecDeque<Pending> {
        &mut self.pending
    }
    pub fn test_new_canvas(&self) -> bool {
        self.new_canvas
    }
    pub fn test_connect(&mut self, ctx: &egui::Context, port: u16) -> std::io::Result<()> {
        #[cfg(not(windows))]
        let child = std::process::Command::new("cat");
        #[cfg(windows)]
        let child = {
            let mut command = std::process::Command::new("cmd");
            command.args(["/d", "/c", "pause"]);
            command
        };
        self.process = Some(super::Process::spawn(child, port, protocol::Model::Sonnet, Vec::new(), &[], ctx)?);
        Ok(())
    }
    pub fn test_terminate(&mut self) -> std::io::Result<()> {
        self.process.as_mut().expect("connected test process").test_terminate()
    }
    pub fn test_write_dir(&self) -> Option<&std::path::Path> {
        self.write_dir.as_deref()
    }
    pub fn test_has_process(&self) -> bool {
        self.process.is_some()
    }
    pub fn test_evidence_mut(&mut self) -> &mut Option<TurnEvidence> {
        &mut self.evidence
    }
    pub fn test_previous(&self) -> &[Conversation] {
        &self.previous
    }
    pub fn test_capture_due_mut(&mut self) -> &mut Option<String> {
        &mut self.capture_due
    }
    pub fn test_checkpoint_due_mut(&mut self) -> &mut Option<usize> {
        &mut self.checkpoint_due
    }
    pub fn test_restore_due_mut(&mut self) -> &mut Option<usize> {
        &mut self.restore_due
    }
    pub fn test_checkpoints(&self) -> &BTreeMap<usize, Checkpoint> {
        &self.checkpoints
    }
    pub fn test_checkpoints_mut(&mut self) -> &mut BTreeMap<usize, Checkpoint> {
        &mut self.checkpoints
    }

    pub fn test_add(&mut self, ctx: &egui::Context, item: protocol::Item) -> usize {
        self.add(ctx, item)
    }
    pub fn test_event(&mut self, ctx: &egui::Context, event: protocol::Event) {
        self.event(ctx, event, None);
    }
    pub fn test_submission_write_failed(&mut self, ctx: &egui::Context, error: std::io::Error) {
        self.receive(ctx, super::process::Output::WriteFailed { error, submission: true }, None);
    }
    pub fn test_end_turn(&mut self) {
        self.end_turn();
    }
    pub fn test_restore_state(&self, index: usize) -> Option<Restore> {
        self.restore_state(index)
    }
    pub fn test_drop_capture(&mut self) {
        self.drop_capture();
    }
    pub fn test_new_conversation(&mut self, ctx: &egui::Context) {
        self.switch_conversation(ctx, None);
    }
}

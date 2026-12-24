use std::borrow::Cow;
use std::path::{Path, PathBuf};

use egui::{Color32, FontId};
use serde_json::Value;

use super::{Change, Fence, McpServer, Permission, StartError};
use crate::Translate;

/// An app-specific plugin embedded in the binary and materialized into a private temporary directory for the assistant process.
#[derive(Clone, Copy)]
pub struct EmbeddedPlugin {
    pub prefix: &'static str,
    pub files: &'static [(&'static str, &'static str)],
}

/// Application policy and services used by the desktop conversation pane.
pub trait App {
    type Knowledge: Knowledge;

    const TEXT: PaneText;
    const LAUNCH: LaunchPolicy;
    /// Apps opt in to the interview and design check with their own document policy.
    const GATES: Option<GatePolicy> = None;
    const SETUP_CHECKS_CODEX: bool = true;

    /// App plugin folders, in load order after the shared and embedded app plugins.
    fn plugin_folders(_executable: &Path) -> Vec<PathBuf> {
        Vec::new()
    }
    /// Embedded app plugins, materialized in load order after the shared `studio-design` plugin and before `plugin_folders`.
    fn embedded_plugins() -> &'static [EmbeddedPlugin] {
        &[]
    }
    /// `plugin` is the first app plugin folder, if one is supplied.
    fn extra_servers(cli: &Path, plugin: Option<&Path>, knowledge: &Self::Knowledge) -> Result<Vec<McpServer>, StartError>;
    fn allowed_tools(knowledge: &Self::Knowledge) -> Cow<'static, str>;

    /// Return a refusal that applies regardless of the person's confirmation setting.
    fn deny(request: &Permission) -> Option<&'static str>;
    /// Classify a request after the app-specific denials and the shared no-confirmation fence.
    fn change(request: &Permission) -> Change;
    /// Resolve a permitted, potentially changing call from its tool result.
    /// An app can inspect batch step results to account for partial completion.
    fn tool_changed_document(_request: &Permission, error: bool, _text: &str) -> bool {
        !error
    }
    fn fence_reason(reason: Fence) -> &'static str;
    /// These tools display the full JSON input in the approval card.
    fn show_full_input(request: &Permission) -> bool;

    fn request_text(message: &str, new_canvas: bool) -> Cow<'_, str>;
    fn canvas_note(request: &str, went_back: bool) -> String;
    fn new_canvas_hint() -> &'static str;
    fn conversation_date(seconds: i64) -> Option<String>;
}

/// Optional design checks around tool permissions and successful turns.
pub struct GatePolicy {
    /// Whether this request can change a document.
    pub changes_document: fn(&Permission) -> bool,
    pub interview_skill: &'static str,
    pub check_skill: &'static str,
    pub interview_denial: &'static str,
    pub interview_notice: &'static str,
    pub check_prompt: &'static str,
    pub check_notice: &'static str,
    pub check_warning: &'static str,
}

/// Callbacks for the host's knowledge store. The host also draws its knowledge tab.
pub trait Knowledge: Default {
    fn open(history: &Path) -> Self;
    fn enqueue(&mut self, session: String, turn: TurnEvidence, reply: String);
    fn poll(&mut self, ctx: &egui::Context);
    fn quit(&mut self);
}

/// Knowledge callbacks for an app without a knowledge store.
#[derive(Default)]
pub struct NoKnowledge;

impl Knowledge for NoKnowledge {
    fn open(_history: &Path) -> Self {
        Self
    }

    fn enqueue(&mut self, _session: String, _turn: TurnEvidence, _reply: String) {}

    fn poll(&mut self, _ctx: &egui::Context) {}

    fn quit(&mut self) {}
}

/// Redacted evidence from a successfully completed turn.
pub struct TurnEvidence {
    pub index: usize,
    pub messages: Vec<Value>,
}

/// The app's endpoint names, environment and prompts.
pub struct LaunchPolicy {
    pub server_name: &'static str,
    pub cli_name: &'static str,
    pub removed_environment: &'static [&'static str],
    pub control_settings: &'static str,
    pub system_prompt: &'static str,
    pub classifier_prompt: &'static str,
    pub missing_cli: &'static str,
    pub permission_denied: &'static str,
    pub request_ended: &'static str,
    pub question_deferred: &'static str,
}

/// App-local labels and translations, evaluated in the current language.
pub struct PaneText {
    pub message_key: &'static str,
    pub translate: Translate,
    pub plural: fn(u64, &str, &str) -> String,
    pub step_label: fn(&str, &str) -> String,
    pub running_label: fn(&str, &str) -> Option<String>,
    pub request_label: fn(&str) -> String,
    pub tool_name: fn(&str) -> &str,
    pub undo_shortcut: fn() -> String,
}

/// Theme tokens used by the conversation pane and the host's companion tab.
pub struct Style {
    pub copy: &'static PaneText,
    pub medium: fn(f32) -> FontId,
    pub semibold: fn(f32) -> FontId,
    pub mono: fn(f32) -> FontId,
    pub card: Color32,
    pub card_border: Color32,
    pub field: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub icon: Color32,
    pub accent: Color32,
    pub accent_border: Color32,
    pub accent_text: Color32,
    pub primary_text: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub success: Color32,
    pub radius: f32,
    pub radius_lg: f32,
}

impl Style {
    pub(super) fn translate(&self, key: &'static str) -> &'static str {
        (self.copy.translate)(key)
    }
}

/// The app's document and history commands needed for checkpoints.
pub trait Canvas {
    fn document_ids(&self) -> Vec<u64>;
    fn active_document(&self) -> Option<u64>;
    /// Whether this app captures and restores canvas checkpoints.
    /// Override this to `false` when the app does not implement snapshot capture.
    fn supports_checkpoints(&self) -> bool {
        true
    }
    fn capture_snapshot(&mut self, request: &str) -> Option<u64>;
    fn delete_snapshot(&mut self, snapshot: u64);
    /// Restore the snapshot and return the active document and the new history row, if present.
    fn restore_snapshot(&mut self, snapshot: u64) -> Result<Option<(u64, u64)>, String>;
    /// Whether a retained history row is currently in effect. None if its document or row is gone.
    fn history_row_in_effect(&self, doc: u64, row: u64) -> Option<bool>;
}

pub(super) fn fmt(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (key, value) in args {
        out = out.replace(&format!("{{{key}}}"), value);
    }
    out
}

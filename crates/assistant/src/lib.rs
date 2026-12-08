//! An editor conversation pane backed by Claude Code on desktop.

/// Translate a UI key using the host application's current language.
pub type Translate = fn(&'static str) -> &'static str;

#[cfg(target_arch = "wasm32")]
pub fn unavailable(ui: &mut egui::Ui, translate: Translate) {
    ui.label(translate("The assistant is available in the desktop app."));
}

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
pub use desktop::{
    App, AssistantSettings, AssistantState, Bridge, Canvas, Change, ClaudeJob, ConfirmationPolicy, EmbeddedPlugin, Fence, GatePolicy, JobEvent,
    Knowledge, LaunchPolicy, McpServer, ModelChoice, NoKnowledge, PaneText, Permission, RequestedTabs, StartError, Style, TurnEvidence,
    configured_stdio_server, dim, find_claude, markdown_reply, rule, setup, sibling_cli, title,
};
#[cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]
pub use desktop::{TestLaunch, test_launch_arguments, test_support};

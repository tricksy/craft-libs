use std::borrow::Cow;
use std::path::{Path, PathBuf};

use super::{App, AssistantState, Change, Fence, Knowledge, LaunchPolicy, McpServer, PaneText, Permission, StartError, Style, TurnEvidence};

pub(super) struct Fixture;
pub(super) type State = AssistantState<Fixture>;

impl Knowledge for () {
    fn open(_: &Path) -> Self {}
    fn enqueue(&mut self, _: String, _: TurnEvidence, _: String) {}
    fn poll(&mut self, _: &egui::Context) {}
    fn quit(&mut self) {}
}

impl App for Fixture {
    type Knowledge = ();

    const TEXT: PaneText = PaneText {
        message_key: "fixture.assistant.message",
        translate: |key| key,
        plural: |n, one, many| if n == 1 { one } else { many }.replace("{n}", &n.to_string()),
        step_label: |name, _| name.to_owned(),
        request_label: str::to_owned,
        running_label: |_, _| None,
        tool_name: |name| name,
        undo_shortcut: || "Cmd+Z".to_owned(),
    };

    const LAUNCH: LaunchPolicy = LaunchPolicy {
        server_name: "fixture",
        cli_name: "fixture-cli",
        removed_environment: &[],
        control_settings: "{}",
        system_prompt: "Fixture conversation.",
        classifier_prompt: "Fixture classifier.",
        missing_cli: "Fixture CLI is missing.",
        permission_denied: "The user denied this.",
        request_ended: "This turn has ended or was stopped, so this step was not run. Do not retry it now; the person can ask again in a new message.",
        question_deferred: "The person left this to you. Choose the recommended option, continue, and say what you chose.",
    };

    fn plugin_folder(_: &Path) -> Option<PathBuf> {
        None
    }
    fn extra_servers(_: &Path, _: Option<&Path>, _: &()) -> Result<Vec<McpServer>, StartError> {
        Ok(Vec::new())
    }
    fn allowed_tools(_: &()) -> Cow<'static, str> {
        "Skill,Agent,Task".into()
    }
    fn deny(_: &Permission) -> Option<&'static str> {
        None
    }
    fn change(_: &Permission) -> Change {
        Change::Confirm
    }
    fn fence_reason(_: Fence) -> &'static str {
        "Fixture work-folder refusal."
    }
    fn show_full_input(_: &Permission) -> bool {
        false
    }
    fn request_text(message: &str, _: bool) -> Cow<'_, str> {
        message.into()
    }
    fn canvas_note(message: &str, _: bool) -> String {
        message.to_owned()
    }
    fn new_canvas_hint() -> &'static str {
        "Describe the new canvas you want to create."
    }
    fn conversation_date(_: i64) -> Option<String> {
        None
    }
}

pub(super) fn style() -> Style {
    Style {
        copy: &Fixture::TEXT,
        medium: egui::FontId::proportional,
        semibold: egui::FontId::proportional,
        mono: egui::FontId::monospace,
        accent: egui::Color32::GRAY,
        accent_border: egui::Color32::GRAY,
        accent_text: egui::Color32::GRAY,
        card: egui::Color32::GRAY,
        card_border: egui::Color32::GRAY,
        danger: egui::Color32::GRAY,
        field: egui::Color32::GRAY,
        icon: egui::Color32::GRAY,
        primary_text: egui::Color32::GRAY,
        success: egui::Color32::GRAY,
        text: egui::Color32::GRAY,
        text_dim: egui::Color32::GRAY,
        text_faint: egui::Color32::GRAY,
        warning: egui::Color32::GRAY,
        radius: 4.0,
        radius_lg: 8.0,
    }
}

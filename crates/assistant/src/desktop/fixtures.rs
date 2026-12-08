use std::borrow::Cow;
use std::path::{Path, PathBuf};

use super::{
    App, AssistantState, Change, EmbeddedPlugin, Fence, GatePolicy, Knowledge, LaunchPolicy, McpServer, PaneText, Permission, StartError, Style,
    TurnEvidence,
};

pub(super) struct FixtureApp<const GATED: bool, const WITH_PLUGINS: bool = false>;
pub(super) type Fixture = FixtureApp<false>;
pub(super) type State = AssistantState<Fixture>;

#[derive(Default)]
pub(super) struct FixtureKnowledge(pub(super) Vec<(String, TurnEvidence, String)>);

impl Knowledge for FixtureKnowledge {
    fn open(_: &Path) -> Self {
        Self::default()
    }
    fn enqueue(&mut self, session: String, evidence: TurnEvidence, reply: String) {
        self.0.push((session, evidence, reply));
    }
    fn poll(&mut self, _: &egui::Context) {}
    fn quit(&mut self) {}
}

impl<const GATED: bool, const WITH_PLUGINS: bool> App for FixtureApp<GATED, WITH_PLUGINS> {
    type Knowledge = FixtureKnowledge;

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

    const GATES: Option<GatePolicy> = if GATED {
        Some(GatePolicy {
            changes_document: |request| matches!(request.name.as_str(), "create" | "edit" | "batch"),
            interview_skill: "fixture:interview",
            check_skill: "fixture:check",
            interview_denial: "Hold creation until the brief is settled.",
            interview_notice: "First, a few questions.",
            check_prompt: "Check the design before finishing.",
            check_notice: "Checking the design.",
            check_warning: "Design check was skipped.",
        })
    } else {
        None
    };

    fn plugin_folders(executable: &Path) -> Vec<PathBuf> {
        if WITH_PLUGINS { vec![executable.with_file_name("filesystem-plugin")] } else { Vec::new() }
    }
    fn embedded_plugins() -> &'static [EmbeddedPlugin] {
        if WITH_PLUGINS {
            &[
                EmbeddedPlugin { prefix: "fixture-first-", files: &[("skill.md", "first embedded plugin")] },
                EmbeddedPlugin { prefix: "fixture-second-", files: &[("skill.md", "second embedded plugin")] },
            ]
        } else {
            &[]
        }
    }
    fn extra_servers(cli: &Path, plugin: Option<&Path>, _: &FixtureKnowledge) -> Result<Vec<McpServer>, StartError> {
        if !WITH_PLUGINS {
            return Ok(Vec::new());
        }
        let plugin = plugin.expect("app plugin folder");
        assert_eq!(std::fs::read_to_string(plugin.join("skill.md")).map_err(StartError::Launch)?, "first embedded plugin");
        Ok(vec![McpServer {
            name: "fixture-extra".into(),
            entry: serde_json::json!({"command": cli.to_string_lossy(), "args": [plugin.to_string_lossy()]}),
            private: false,
            redactions: Vec::new(),
        }])
    }
    fn allowed_tools(_: &FixtureKnowledge) -> Cow<'static, str> {
        "Skill,Agent,Task".into()
    }
    fn deny(_: &Permission) -> Option<&'static str> {
        None
    }
    fn change(request: &Permission) -> Change {
        if GATED && matches!(request.name.as_str(), "create" | "edit" | "batch") { Change::Major } else { Change::Confirm }
    }
    fn tool_changed_document(request: &Permission, error: bool, text: &str) -> bool {
        !error || (request.name == "batch" && text == "An edit succeeded before creation was refused.")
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

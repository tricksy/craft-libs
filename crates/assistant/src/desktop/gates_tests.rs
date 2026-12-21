use serde_json::{Value, json};

use super::super::fixtures::FixtureApp;
use super::super::process::{Output, Process, Redactions, StartError};
use super::super::protocol::{self, Answers, Item, Model};
use super::super::store::{Conversation, History};
use super::super::{App, AssistantState, Bridge, ConfirmationPolicy, Reply, Submission, Turn};

type AppWithGates = FixtureApp<true>;

struct ConversationTest<const GATED: bool> {
    ctx: egui::Context,
    state: AssistantState<FixtureApp<GATED>>,
}

impl<const GATED: bool> ConversationTest<GATED> {
    fn start() -> Self {
        let mut test = Self { ctx: egui::Context::default(), state: AssistantState::default() };
        test.submit();
        test
    }

    fn submit(&mut self) {
        if self.state.process.is_none() {
            self.state.process = Some(Process::echo(&self.ctx).unwrap());
        }
        let text = "Make a card";
        self.state.send_with_model(
            &self.ctx,
            Bridge { port: 0, launch_flags: false },
            Model::Sonnet,
            Submission { text: text.into(), new_canvas: false },
        );
        assert_eq!(self.echoed(), protocol::user(text));
    }

    fn receive(&mut self, message: Value) {
        let process = self.state.process.take().unwrap();
        self.state.receive(&self.ctx, Output::Stdout(message.to_string()), Some(&process));
        self.state.process = Some(process);
    }

    fn echoed(&self) -> Value {
        self.state.process.as_ref().unwrap().echoed()
    }

    fn permission(&mut self, tool: &str, parent: Option<&str>) {
        self.receive(json!({
            "type": "control_request", "request_id": "test-request", "parent_tool_use_id": parent,
            "request": {"subtype": "can_use_tool", "tool_use_id": tool, "tool_name": tool, "input": {}}
        }));
    }

    fn tool_result(&mut self, id: &str, error: bool, text: &str, parent: Option<&str>) {
        self.receive(json!({
            "type": "user", "parent_tool_use_id": parent,
            "message": {"content": [{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": text}]}
        }));
    }

    fn skill(&mut self, skill: &str) {
        self.receive(json!({
            "type": "assistant",
            "message": {"content": [{"type": "tool_use", "name": "Skill", "input": {"skill": skill}}]}
        }));
    }

    fn question(&mut self) {
        self.receive(json!({
            "type": "control_request", "request_id": "question",
            "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": {"questions":[{
                "question": "Which colour?", "header": "Colour", "multiSelect": false,
                "options": [{"label":"Blue", "description":"Cool"},{"label":"Orange", "description":"Warm"}]
            }]}}
        }));
    }

    fn answer(&mut self, answers: Option<Answers>) {
        self.state.answer(&self.ctx, Reply::Question(answers));
        assert_eq!(self.echoed()["response"]["request_id"], "question");
    }

    fn finish(&mut self, error: Option<&str>) {
        self.receive(json!({
            "type": "result", "subtype": if error.is_some() { "error_during_execution" } else { "success" },
            "session_id": "fixture-session", "result": error.unwrap_or("The card is ready.")
        }));
    }

    fn assert_no_more_messages(&self) {
        // The marker follows everything queued so far, proving there are no extra writes before it.
        let marker = json!({"type": "test-marker"});
        assert!(self.state.process.as_ref().unwrap().send(&marker));
        assert_eq!(self.echoed(), marker);
    }

    fn assert_create_denied(&mut self) {
        assert_eq!(self.state.document_creation_denial(), Some(AppWithGates::GATES.unwrap().interview_denial));
        self.state.note_document_creation_denied(&self.ctx);
        assert!(self.state.pending.is_empty());
    }

    fn notices(&self, text: &str) -> usize {
        self.state.conversation.items.iter().filter(|item| matches!(item, Item::Notice { text: actual, .. } if actual == text)).count()
    }
}

fn blue() -> Answers {
    [("Which colour?".into(), "Blue".into())].into()
}

#[test]
fn creation_denial_notifies_once_per_turn() {
    let mut test = ConversationTest::<true>::start();
    test.assert_create_denied();
    test.assert_create_denied();
    let notice = AppWithGates::GATES.unwrap().interview_notice;
    assert_eq!(test.notices(notice), 1);
    test.finish(None);
    test.assert_no_more_messages();
    test.submit();
    test.assert_create_denied();
    assert_eq!(test.notices(notice), 2);
}

#[test]
fn only_a_real_answer_after_loading_the_configured_skill_unlocks_normal_confirmation() {
    let mut test = ConversationTest::<true>::start();
    test.question();
    test.answer(Some(blue()));
    test.skill("fixture:interview-lookalike");
    test.assert_create_denied();
    test.skill(AppWithGates::GATES.unwrap().interview_skill);
    test.assert_create_denied();
    test.question();
    test.answer(None);
    test.assert_create_denied();
    test.question();
    test.finish(None);
    assert_eq!(test.echoed()["response"]["request_id"], "question");
    test.submit();
    test.assert_create_denied();

    test.question();
    test.answer(Some(blue()));
    assert_eq!(test.state.document_creation_denial(), None);
    test.state.confirmation = ConfirmationPolicy::Always;
    test.permission("create", None);
    assert_eq!(test.state.pending.len(), 1);
    test.state.answer(&test.ctx, Reply::Permission(true));
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
}

#[test]
fn a_new_conversation_relocks_creation_and_the_old_one_keeps_a_question_answered_after_the_skill() {
    let mut test = ConversationTest::<true>::start();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("history.json");
    test.state.path = Some(path.clone());
    test.question();
    test.skill(AppWithGates::GATES.unwrap().interview_skill);
    test.answer(Some(blue()));
    test.finish(None);
    let restored = History::read(&path).unwrap().active;
    assert!(restored.interview.is_some());
    test.state.conversation = restored;
    test.state.switch_conversation(&test.ctx, None);
    test.submit();
    test.assert_create_denied();
    test.finish(None);
    test.state.switch_conversation(&test.ctx, Some(0));
    test.submit();
    test.permission("create", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
}

#[test]
fn legacy_history_can_resume_when_it_contains_the_skill_and_an_answered_card_in_order() {
    let mut test = ConversationTest::<true>::start();
    let saved = json!({"session_id": "old", "items": [
        {"kind": "tool", "name": "Skill", "input": r#"{"skill":"fixture:interview"}"#},
        {"kind": "question", "questions": [], "status": "responded", "answers": blue()}
    ]});
    test.state.conversation = serde_json::from_value::<Conversation>(saved).unwrap();
    assert_eq!(test.state.document_creation_denial(), None);
    test.permission("create", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
}

#[test]
fn a_failed_allowed_edit_does_not_send_a_check() {
    let mut test = ConversationTest::<true>::start();
    test.permission("edit", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("read", false, "Read the document.", None);
    test.tool_result("edit", true, "The document is locked.", None);
    test.finish(None);
    assert!(test.state.turn == Turn::Idle);
    assert_eq!(test.notices(AppWithGates::GATES.unwrap().check_notice), 0);
    test.assert_no_more_messages();
}

#[test]
fn creation_refused_before_the_interview_only_shows_the_interview_notice() {
    let mut test = ConversationTest::<true>::start();
    let policy = AppWithGates::GATES.unwrap();
    test.permission("create", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.assert_create_denied();
    test.tool_result("create", true, policy.interview_denial, None);
    test.finish(None);
    assert!(test.state.turn == Turn::Idle);
    assert_eq!(test.notices(policy.interview_notice), 1);
    assert_eq!(test.notices(policy.check_notice), 0);
    assert_eq!(test.notices(policy.check_warning), 0);
    test.assert_no_more_messages();
}

#[test]
fn a_batch_error_with_a_confirmed_edit_still_sends_the_check() {
    let mut test = ConversationTest::<true>::start();
    let policy = AppWithGates::GATES.unwrap();
    test.permission("batch", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.assert_create_denied();
    test.tool_result("batch", true, "An edit succeeded before creation was refused.", None);
    test.finish(None);
    assert_eq!(test.echoed(), protocol::user(policy.check_prompt));
    test.skill(policy.check_skill);
    test.finish(None);
    assert!(test.state.turn == Turn::Idle);
    assert_eq!(test.notices(policy.check_notice), 1);
    assert_eq!(test.notices(policy.check_warning), 0);
    test.assert_no_more_messages();
}

#[test]
fn a_change_sends_the_check_once_and_keeps_the_original_request_and_evidence() {
    let mut test = ConversationTest::<true>::start();
    let policy = AppWithGates::GATES.unwrap();
    let request = test.state.checkpoint_due;
    test.permission("edit", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("edit", false, "Edited the document.", None);
    test.finish(None);
    assert_eq!(test.echoed(), protocol::user(policy.check_prompt));
    assert!(test.state.turn == Turn::Running);
    assert_eq!(test.state.checkpoint_due, request);
    assert_eq!(test.state.evidence.as_ref().unwrap().messages, [json!("Make a card"), json!({"design_check_request": policy.check_prompt})]);
    assert!(matches!(test.state.conversation.items.back(),
        Some(Item::Notice { text, warning: false, sent_prompt: Some(prompt) }) if text == policy.check_notice && prompt == policy.check_prompt));

    test.finish(None);
    assert!(test.state.turn == Turn::Idle);
    assert!(matches!(test.state.conversation.items.back(),
        Some(Item::Notice { text, warning: true, sent_prompt: None }) if text == policy.check_warning));
    test.assert_no_more_messages();
    test.submit();
    test.permission("edit", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("edit", false, "Edited the document.", None);
    test.finish(None);
    assert_eq!(test.echoed(), protocol::user(policy.check_prompt));
}

#[test]
fn a_helper_turn_sends_the_check_to_a_fresh_child_resuming_the_same_conversation() {
    let mut test = ConversationTest::<true>::start();
    let policy = AppWithGates::GATES.unwrap();
    let bridge = Bridge { port: 0, launch_flags: false };
    test.state.link_token_file = Some("fixture-token".into());
    test.skill(policy.interview_skill);
    test.question();
    test.answer(Some(blue()));
    test.receive(json!({
        "type": "assistant",
        "message": {"content": [{"type": "tool_use", "name": "Agent", "input": {}}]}
    }));
    test.permission("edit", Some("helper"));
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("edit", false, "Edited the document.", Some("helper"));
    assert!(!test.state.conversation.items.iter().any(|item| matches!(item, Item::ToolResult { .. })));
    let checkpoint = test.state.checkpoint_due;
    test.finish(None);
    test.permission("edit", Some("late-helper"));
    test.assert_no_more_messages();
    assert!(test.state.pending.is_empty());
    assert!(test.state.turn == Turn::Running);

    test.state.poll_process(&test.ctx, Some(bridge), |launch, _, ctx| {
        assert_eq!(launch.resume, Some("fixture-session"));
        assert_eq!(launch.model, Model::Sonnet);
        assert_eq!(launch.port, 0);
        Ok((Process::echo(ctx).map_err(StartError::Launch)?, Redactions::new(AppWithGates::TEXT.translate)))
    });
    assert_eq!(test.echoed(), protocol::user(policy.check_prompt));
    assert!(test.state.turn == Turn::Running);
    assert_eq!(test.state.checkpoint_due, checkpoint);
    assert_eq!(
        test.state.evidence.as_ref().unwrap().messages,
        [json!("Make a card"), json!({"interview_answers": blue()}), json!({"design_check_request": policy.check_prompt})]
    );
    assert_eq!(test.state.document_creation_denial(), None);
    test.finish(None);
    assert!(test.state.turn == Turn::Idle);
    assert_eq!(test.notices(policy.check_notice), 1);
    assert_eq!(test.notices(policy.check_warning), 1);
    test.assert_no_more_messages();
}

#[test]
fn a_check_accepted_by_the_fresh_child_stays_in_evidence_when_resume_fails() {
    let mut test = ConversationTest::<true>::start();
    let policy = AppWithGates::GATES.unwrap();
    let bridge = Bridge { port: 0, launch_flags: false };
    test.state.link_token_file = Some("fixture-token".into());
    test.permission("edit", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("edit", false, "Edited the document.", None);
    test.receive(json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Agent", "input": {}}]}}));
    test.finish(None);

    test.state.poll_process(&test.ctx, Some(bridge), |launch, _, ctx| {
        assert_eq!(launch.resume, Some("fixture-session"));
        Ok((Process::echo(ctx).map_err(StartError::Launch)?, Redactions::new(AppWithGates::TEXT.translate)))
    });
    assert_eq!(test.echoed(), protocol::user(policy.check_prompt));
    test.finish(Some("No conversation found with session ID: fixture-session"));

    assert!(test.state.turn == Turn::Idle);
    assert!(test.state.conversation.session_id.is_none());
    let [(session, evidence, reply)] = test.state.knowledge.0.as_slice() else { panic!("one evidence entry expected") };
    assert_eq!(session, "fixture-session");
    assert_eq!(reply, "The card is ready.");
    assert_eq!(evidence.messages, [json!("Make a card"), json!({"design_check_request": policy.check_prompt})]);
    assert_eq!(test.notices(policy.check_notice), 1);
}

#[test]
fn the_check_must_follow_the_last_successful_edit() {
    let mut test = ConversationTest::<true>::start();
    let policy = AppWithGates::GATES.unwrap();
    test.permission("edit", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("edit", false, "Edited the document.", None);
    test.skill(policy.check_skill);
    test.state.confirmation = ConfirmationPolicy::Always;
    test.permission("edit", None);
    test.state.answer(&test.ctx, Reply::Permission(true));
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("edit", false, "Edited the document again.", None);
    test.finish(None);
    assert_eq!(test.echoed(), protocol::user(policy.check_prompt));
    test.skill(policy.check_skill);
    test.finish(None);
    assert!(test.state.turn == Turn::Idle);
    assert_eq!(test.notices(policy.check_warning), 0);
    test.assert_no_more_messages();
}

#[test]
fn a_change_made_while_checking_does_not_report_the_check_as_not_run() {
    let mut test = ConversationTest::<true>::start();
    let policy = AppWithGates::GATES.unwrap();
    test.permission("edit", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("edit", false, "Edited the document.", None);
    test.finish(None);
    assert_eq!(test.echoed(), protocol::user(policy.check_prompt));

    // The check corrects what it finds, or only clears the selection to look at the result.
    test.skill(policy.check_skill);
    test.permission("edit", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("edit", false, "Edited the document again.", None);
    test.finish(None);
    assert!(test.state.turn == Turn::Idle);
    assert_eq!(test.notices(policy.check_notice), 1);
    assert_eq!(test.notices(policy.check_warning), 0);
    test.assert_no_more_messages();
}

#[test]
fn later_check_or_denied_edit_needs_no_automatic_message() {
    let mut test = ConversationTest::<true>::start();
    test.permission("edit", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.tool_result("edit", false, "Edited the document.", None);
    test.skill(AppWithGates::GATES.unwrap().check_skill);
    test.state.confirmation = ConfirmationPolicy::Always;
    test.permission("edit", None);
    test.state.answer(&test.ctx, Reply::Permission(false));
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "deny");
    test.finish(None);
    assert!(test.state.turn == Turn::Idle);
    test.assert_no_more_messages();
}

#[test]
fn a_stopped_interrupted_or_failed_turn_does_not_send_a_check() {
    for (stop, error) in [(true, None), (true, Some("[ede_diagnostic] result_type=user")), (false, Some("API error"))] {
        let mut test = ConversationTest::<true>::start();
        test.permission("edit", None);
        assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
        test.tool_result("edit", false, "Edited the document.", None);
        if stop {
            test.state.stop(&test.ctx);
            assert_eq!(test.echoed()["request"]["subtype"], "interrupt");
        }
        test.finish(error);
        assert!(test.state.turn == Turn::Idle);
        test.assert_no_more_messages();
    }
}

#[test]
fn an_app_with_no_gates_still_allows_its_tools_and_finishes_without_a_follow_up() {
    let mut test = ConversationTest::<false>::start();
    test.state.confirmation = ConfirmationPolicy::Never;
    test.permission("create", None);
    assert_eq!(test.echoed()["response"]["response"]["behavior"], "allow");
    test.finish(None);
    assert!(test.state.turn == Turn::Idle);
    test.assert_no_more_messages();
}

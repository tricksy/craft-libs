use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::process::{Process, Spawn, StartError};
use super::protocol::{self, Item, Model, Permission, QuestionStatus};
use super::{App, AssistantState, Bridge, Knowledge, Turn, setup, start_message};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum InterviewProgress {
    SkillLoaded,
    Complete,
}

#[derive(Default)]
pub(super) struct TurnGates {
    interview_notice_shown: bool,
    pending_changes: BTreeMap<String, Permission>,
    needs_check: bool,
    check_requested: bool,
    /// The requested check ran. Changes it made itself do not mean it was skipped.
    check_ran: bool,
    pub(super) resume_check: bool,
    pub(super) reply_before_check: Option<String>,
}

impl<A: App> AssistantState<A> {
    pub(super) fn observe_gate_skill(&mut self, item: &Item) {
        let Some(policy) = A::GATES.filter(|_| self.turn == Turn::Running) else { return };
        if names_skill(item, policy.interview_skill) {
            self.conversation.interview = Some(self.interview_progress(policy.interview_skill).unwrap_or(InterviewProgress::SkillLoaded));
        }
        if names_skill(item, policy.check_skill) {
            self.gates.needs_check = false;
            self.gates.check_ran = self.gates.check_requested;
        }
    }

    pub(super) fn record_interview_answer(&mut self) {
        if let Some(policy) = A::GATES
            && self.interview_progress(policy.interview_skill).is_some()
        {
            self.conversation.interview = Some(InterviewProgress::Complete);
            self.dirty = true;
        }
    }

    /// The app reads this when a request from its assistant bridge may add a document.
    pub fn document_creation_denial(&self) -> Option<&'static str> {
        let policy = A::GATES?;
        (!matches!(self.interview_progress(policy.interview_skill), Some(InterviewProgress::Complete)))
            .then(|| (A::TEXT.translate)(policy.interview_denial))
    }

    /// Report an actual refusal from the app once per turn.
    pub fn note_document_creation_denied(&mut self, ctx: &egui::Context) {
        if let Some(policy) = A::GATES
            && self.turn == Turn::Running
            && !std::mem::replace(&mut self.gates.interview_notice_shown, true)
        {
            self.gate_notice(ctx, policy.interview_notice, false, None);
        }
    }

    pub(super) fn changes_document(request: &Permission) -> bool {
        A::GATES.is_some_and(|policy| (policy.changes_document)(request))
    }

    pub(super) fn track_document_change(&mut self, tool_use_id: Option<String>, request: Permission) {
        if let Some(id) = tool_use_id {
            self.gates.pending_changes.insert(id, request);
        }
    }

    pub(super) fn resolve_document_change(&mut self, tool_use_id: &str, error: bool, text: &str) {
        if let Some(request) = self.gates.pending_changes.remove(tool_use_id)
            && self.turn == Turn::Running
            && A::tool_changed_document(&request, error, text)
        {
            self.gates.needs_check = true;
        }
    }

    /// Continue the same request, retiring its child first when earlier work may still be running.
    pub(super) fn continue_for_check(&mut self, ctx: &egui::Context, process: Option<&Process>) -> bool {
        // Unresolved calls cannot supply evidence for the follow-up, even if it reuses the child.
        self.gates.pending_changes.clear();
        let Some(policy) = A::GATES.filter(|_| self.turn == Turn::Running && self.gates.needs_check) else { return false };
        if self.gates.check_requested {
            if !self.gates.check_ran {
                self.gate_notice(ctx, policy.check_warning, true, None);
            }
            return false;
        }
        let Some(process) = process else { return false };
        self.dismiss_pending(Some(process));
        if self.restart_process {
            self.send_failed(ctx);
            return false;
        }
        if self.retire_child_after_turn && self.conversation.session_id.is_none() {
            self.gate_notice(ctx, policy.check_warning, true, None);
            return false;
        }
        if self.retire_child_if_due(Some(process)) {
            self.gates.resume_check = true;
            return true;
        }
        self.send_check(ctx, process)
    }

    pub(super) fn resume_for_check(&mut self, ctx: &egui::Context, bridge: Bridge, model: Model, spawn: Spawn<A>) {
        match self.start(ctx, bridge, model, spawn) {
            Ok(()) => {
                if let Some(process) = self.process.take()
                    && self.send_check(ctx, &process)
                {
                    self.process = Some(process);
                } else {
                    self.end_turn();
                }
            }
            Err(err) => {
                if matches!(err, StartError::MissingClaude) {
                    self.setup.auth = setup::Auth::Missing;
                }
                self.error(ctx, start_message::<A>(err));
                self.end_turn();
            }
        }
        self.save(ctx);
    }

    fn send_check(&mut self, ctx: &egui::Context, process: &Process) -> bool {
        let Some(policy) = A::GATES else { return false };
        let prompt = (A::TEXT.translate)(policy.check_prompt);
        if !process.send(&protocol::user(prompt)) {
            self.send_failed(ctx);
            return false;
        }
        self.gates.check_requested = true;
        let mut prompt = prompt.to_owned();
        self.redactions.redact(&mut prompt);
        if let Some(evidence) = &mut self.evidence {
            evidence.messages.push(json!({"design_check_request": &prompt}));
        }
        self.gate_notice(ctx, policy.check_notice, false, Some(prompt));
        true
    }

    /// Keep the successful first leg and an accepted check when the follow-up cannot finish.
    pub(super) fn preserve_incomplete_check(&mut self, ctx: &egui::Context) {
        if self.gates.check_requested
            && let (Some(evidence), Some(session), Some(reply)) =
                (self.evidence.take(), self.conversation.session_id.clone(), self.gates.reply_before_check.take())
        {
            self.knowledge.enqueue(session, evidence, reply);
            ctx.request_repaint();
        }
    }

    fn interview_progress(&self, skill: &str) -> Option<InterviewProgress> {
        self.conversation.interview.or_else(|| {
            // Older history has only the order of the skill and card rows as evidence.
            let mut progress = None;
            for item in &self.conversation.items {
                if names_skill(item, skill) {
                    progress = Some(InterviewProgress::SkillLoaded);
                } else if progress.is_some()
                    && matches!(item, Item::Question { status: QuestionStatus::Responded, answers: Some(answers), .. } if !answers.is_empty())
                {
                    return Some(InterviewProgress::Complete);
                }
            }
            progress
        })
    }

    fn gate_notice(&mut self, ctx: &egui::Context, key: &'static str, warning: bool, sent_prompt: Option<String>) {
        let text = (A::TEXT.translate)(key).to_owned();
        self.add(ctx, Item::Notice { text, warning, sent_prompt });
    }
}

fn names_skill(item: &Item, skill: &str) -> bool {
    matches!(item, Item::Tool { name, input } if name == "Skill"
        && serde_json::from_str::<Value>(input).is_ok_and(|input| input["skill"] == skill))
}

#[cfg(all(test, unix))]
#[path = "gates_tests.rs"]
mod tests;

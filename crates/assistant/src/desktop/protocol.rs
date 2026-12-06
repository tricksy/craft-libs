//! The stream-json subset specified in docs/ai-chat-pane.md.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Decision {
    Allow,
    Deny,
    Dismissed,
}

pub type Answers = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question: String,
    pub header: String,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct QuestionOption {
    pub label: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionStatus {
    Pending,
    Responded,
    NotAnswered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Model {
    Haiku,
    Sonnet,
    Opus,
}

impl Model {
    pub(super) fn alias(self) -> &'static str {
        match self {
            Self::Haiku => "haiku",
            Self::Sonnet => "sonnet",
            Self::Opus => "opus",
        }
    }

    pub(super) fn label(self, translate: crate::Translate) -> &'static str {
        match self {
            Self::Haiku => translate("Using Haiku"),
            Self::Sonnet => translate("Using Sonnet"),
            Self::Opus => translate("Using Opus"),
        }
    }

    pub(super) fn name(self, translate: crate::Translate) -> &'static str {
        match self {
            Self::Haiku => translate("Haiku"),
            Self::Sonnet => translate("Sonnet"),
            Self::Opus => translate("Opus"),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    User {
        text: String,
    },
    Model {
        model: Model,
    },
    Assistant {
        text: String,
    },
    Tool {
        name: String,
        input: String,
    },
    ToolResult {
        error: bool,
        text: String,
    },
    Permission {
        name: String,
        description: String,
        decision: Option<Decision>,
    },
    Question {
        questions: Vec<Question>,
        answers: Option<Answers>,
        status: QuestionStatus,
    },
    DesignSkillsMissing,
    Notice {
        text: String,
        warning: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sent_prompt: Option<String>,
    },
    Error {
        text: String,
    },
    /// The person put the canvas back to before request `before` (its message's index): the work from it on is undone.
    Restored {
        before: usize,
        request: String,
        /// Redoing an undone going back covers the items it first covered, up to this index, not the turns since.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<usize>,
    },
    /// The person undid going back to before request `before`: its work is on the canvas again.
    Reapplied {
        before: usize,
        request: String,
    },
}

impl Item {
    pub(super) fn map_text(&mut self, mut map: impl FnMut(&mut String)) {
        match self {
            Self::User { text }
            | Self::Assistant { text }
            | Self::ToolResult { text, .. }
            | Self::Error { text }
            | Self::Restored { request: text, .. }
            | Self::Reapplied { request: text, .. } => map(text),
            Self::Notice { text, sent_prompt, .. } => {
                map(text);
                if let Some(prompt) = sent_prompt {
                    map(prompt);
                }
            }
            Self::Tool { name, input } => {
                map(name);
                map(input);
            }
            Self::Permission { name, description, .. } => {
                map(name);
                map(description);
            }
            Self::Question { questions, answers, .. } => {
                for question in questions {
                    question.map_text(&mut map);
                }
                if let Some(answers) = answers {
                    map_answers(answers, map);
                }
            }
            Self::DesignSkillsMissing | Self::Model { .. } => {}
        }
    }
}

impl Question {
    pub(super) fn map_text(&mut self, map: &mut impl FnMut(&mut String)) {
        map(&mut self.question);
        map(&mut self.header);
        for option in &mut self.options {
            map(&mut option.label);
            map(&mut option.description);
        }
    }
}

pub(super) fn map_answers(answers: &mut Answers, mut map: impl FnMut(&mut String)) {
    *answers = std::mem::take(answers)
        .into_iter()
        .map(|(mut key, mut value)| {
            map(&mut key);
            map(&mut value);
            (key, value)
        })
        .collect();
}

#[derive(Debug, PartialEq)]
pub struct Permission {
    pub id: String,
    pub name: String,
    pub description: String,
    pub input: Value,
}

#[derive(Debug, PartialEq)]
pub struct QuestionRequest {
    pub id: String,
    pub input: Value,
    pub questions: Vec<Question>,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Init(String),
    Item(Item),
    ToolResult { tool_use_id: Option<String>, error: bool, text: String, from_helper: bool },
    Permission { request: Permission, tool_use_id: Option<String> },
    Question(QuestionRequest),
    Result { session_id: Option<String>, error: Option<String>, reply: Option<String> },
}

pub fn parse(line: &str) -> Vec<Event> {
    let Ok(message) = serde_json::from_str::<Value>(line) else { return Vec::new() };
    // A helper agent's messages are hidden from the conversation, but its tool results can confirm document changes.
    let from_helper = message["parent_tool_use_id"].as_str().is_some_and(|id| !id.is_empty());
    match message["type"].as_str() {
        Some("assistant") if from_helper => Vec::new(),
        Some("system") if message["subtype"] == "init" => {
            message["session_id"].as_str().filter(|id| !id.is_empty()).map(|id| Event::Init(id.to_owned())).into_iter().collect()
        }
        Some("assistant") => blocks(&message["message"]["content"]).filter_map(assistant_block).map(Event::Item).collect(),
        Some("user") => blocks(&message["message"]["content"]).filter_map(|block| tool_result(block, from_helper)).collect(),
        Some("control_request") if message["request"]["subtype"] == "can_use_tool" => tool_request(&message).into_iter().collect(),
        Some("result") if message["subtype"].is_string() => vec![Event::Result {
            session_id: message["session_id"].as_str().filter(|id| !id.is_empty()).map(str::to_owned),
            reply: message["result"].as_str().map(str::to_owned),
            error: (message["is_error"] == true || message["subtype"] != "success").then(|| result_error(&message)),
        }],
        _ => Vec::new(),
    }
}

fn tool_request(message: &Value) -> Option<Event> {
    let request = permission(message)?;
    let tool_use_id = || read_tool_use_id(&message["request"]);
    if request.name != "AskUserQuestion" {
        return Some(Event::Permission { request, tool_use_id: tool_use_id() });
    }
    let questions = request
        .input
        .get("questions")
        .and_then(|questions| Vec::<Question>::deserialize(questions).ok())
        .filter(|questions| (1..=4).contains(&questions.len()) && questions.iter().all(|question| (2..=4).contains(&question.options.len())));
    let Some(questions) = questions else { return Some(Event::Permission { request, tool_use_id: tool_use_id() }) };
    Some(Event::Question(QuestionRequest { id: request.id, input: request.input, questions }))
}

fn blocks(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn assistant_block(block: &Value) -> Option<Item> {
    match block["type"].as_str()? {
        "text" => Some(Item::Assistant { text: block["text"].as_str()?.to_owned() }),
        "tool_use" => Some(Item::Tool { name: block["name"].as_str()?.to_owned(), input: block.get("input")?.to_string() }),
        _ => None,
    }
}

fn tool_result(block: &Value, from_helper: bool) -> Option<Event> {
    if block["type"] != "tool_result" {
        return None;
    }
    let tool_use_id = read_tool_use_id(block);
    if from_helper && tool_use_id.is_none() {
        return None;
    }
    let content = &block["content"];
    let text = content.as_str().or_else(|| blocks(content).filter(|part| part["type"] == "text").find_map(|part| part["text"].as_str()));
    Some(Event::ToolResult { tool_use_id, error: block["is_error"] == true, text: text.unwrap_or_default().to_owned(), from_helper })
}

fn read_tool_use_id(value: &Value) -> Option<String> {
    value["tool_use_id"].as_str().filter(|id| !id.is_empty()).map(str::to_owned)
}

fn permission(message: &Value) -> Option<Permission> {
    let request = &message["request"];
    let input = request.get("input")?.clone();
    Some(Permission {
        id: message["request_id"].as_str()?.to_owned(),
        name: request["tool_name"].as_str()?.to_owned(),
        description: request["description"].as_str().filter(|text| !text.trim().is_empty()).map_or_else(|| summarize(&input), first_line),
        input,
    })
}

fn result_error(message: &Value) -> String {
    message["result"]
        .as_str()
        .filter(|text| !text.is_empty())
        .map_or_else(|| blocks(&message["errors"]).filter_map(Value::as_str).collect::<Vec<_>>().join("\n"), str::to_owned)
}

/// Whether a result error is Claude Code's own note on a turn it was told to interrupt, not a failure: the diagnostic it
/// reports when the interrupted turn ends, or nothing at all.
pub(super) fn interruption_note(error: &str) -> bool {
    error.is_empty() || error.starts_with("[ede_diagnostic]")
}

fn summarize(input: &Value) -> String {
    input["description"].as_str().filter(|text| !text.trim().is_empty()).map_or_else(|| input.to_string(), first_line)
}

pub(super) fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_owned()
}

pub fn user(text: &str) -> Value {
    json!({"type": "user", "message": {"role": "user", "content": text}})
}

pub(super) fn permission_response(request: &Permission, allow: bool, message: &str) -> Value {
    let response = if allow { json!({"behavior": "allow", "updatedInput": request.input}) } else { json!({"behavior": "deny", "message": message}) };
    control_response(&request.id, response)
}

pub(super) fn permission_denied(request: Permission, message: &str) -> Value {
    control_response(&request.id, json!({"behavior": "deny", "message": message}))
}

/// The answer to a request that arrives after its turn ended or was stopped: nothing runs unasked outside a turn, and
/// Claude Code, which waits for every request, gets its reply.
pub(super) fn request_ended(id: String, message: &str) -> Value {
    control_response(&id, json!({"behavior": "deny", "message": message}))
}

pub(super) fn question_response(mut request: QuestionRequest, answers: Option<&Answers>, message: &str) -> Value {
    let response = if let Some(answers) = answers {
        request.input["answers"] = json!(answers);
        json!({"behavior": "allow", "updatedInput": request.input})
    } else {
        json!({"behavior": "deny", "message": message})
    };
    control_response(&request.id, response)
}

fn control_response(id: &str, response: Value) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}})
}

pub(super) fn interrupt(id: u64) -> Value {
    json!({"type": "control_request", "request_id": format!("assistant-interrupt-{id}"), "request": {"subtype": "interrupt"}})
}

#[cfg(test)]
mod tests {
    use super::{Answers, Event, Item, parse, permission_response, question_response};
    use serde_json::json;

    #[test]
    fn assistant_text_and_calls_are_kept_and_thinking_is_skipped() {
        let events = parse(
            r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"private"},{"type":"text","text":"I can draw that."},{"type":"tool_use","name":"mcp__ai-cursor-studio__ui_pointer","input":{"x":40}}]}}"#,
        );
        assert!(matches!(events.as_slice(), [
            Event::Item(Item::Assistant { text }),
            Event::Item(Item::Tool { name, input })
        ] if text.contains("draw") && name.ends_with("ui_pointer") && input.contains('x')));
    }

    #[test]
    fn tool_results_keep_the_call_id_error_flag_and_full_text_of_both_content_shapes() {
        let events = parse(
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_ok","content":"Done\nextra"},{"type":"tool_result","tool_use_id":"toolu_err","is_error":true,"content":[{"type":"image"},{"type":"text","text":"File missing\nextra"}]}]}}"#,
        );
        assert!(matches!(events.as_slice(), [
            Event::ToolResult { tool_use_id: Some(ok_id), error: false, text: ok, from_helper: false },
            Event::ToolResult { tool_use_id: Some(err_id), error: true, text: err, from_helper: false }
        ] if ok_id == "toolu_ok" && err_id == "toolu_err" && ok == "Done\nextra" && err == "File missing\nextra"));
    }

    #[test]
    fn permission_decisions_correlate_to_the_request_and_allow_preserves_input() -> Result<(), &'static str> {
        let line = r#"{"type":"control_request","request_id":"permission-1","request":{"subtype":"can_use_tool","tool_use_id":"toolu_bash","tool_name":"Bash","description":"List project files","input":{"command":"ls","timeout":80}}}"#;
        for allow in [true, false] {
            let Some(Event::Permission { request, tool_use_id }) = parse(line).pop() else { return Err("expected a permission request") };
            assert_eq!(tool_use_id.as_deref(), Some("toolu_bash"));
            assert!(request.name == "Bash" && request.description.contains("List"));
            let response = permission_response(&request, allow, "The user denied this.");
            assert_eq!(response["response"]["request_id"], "permission-1");
            let answer = &response["response"]["response"];
            if allow {
                assert_eq!(answer["updatedInput"], json!({"command":"ls","timeout":80}));
                assert_eq!(answer["behavior"], "allow");
            } else {
                assert_eq!(answer["behavior"], "deny");
            }
        }
        Ok(())
    }

    #[test]
    fn failed_results_end_the_turn_with_the_error_detail() {
        for line in [
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Authentication failed"}"#,
            r#"{"type":"result","subtype":"error_during_execution","errors":["Authentication failed"]}"#,
        ] {
            assert!(matches!(parse(line).as_slice(), [Event::Result { error: Some(error), .. }] if error.contains("Authentication")));
        }
    }

    #[test]
    fn question_answers_preserve_the_request_id_and_original_input() -> Result<(), &'static str> {
        let input = json!({
            "questions": [{
                "header": "Palette", "question": "Which color?", "multiSelect": false, "futureField": 3,
                "options": [{"label": "Blue", "description": "Cool"}, {"label": "Orange", "description": "Warm"}]
            }],
            "metadata": {"source": "example"}
        });
        let line = json!({"type": "control_request", "request_id": "question-1",
            "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": input}});
        let Some(Event::Question(request)) = parse(&line.to_string()).pop() else { return Err("expected a question request") };
        let answers = Answers::from([("Which color?".to_owned(), "Blue".to_owned())]);
        let response = question_response(
            request,
            Some(&answers),
            "The person left this to you. Choose the recommended option, continue, and say what you chose.",
        );
        let response = &response["response"];
        assert_eq!(response["request_id"], "question-1");
        assert_eq!(response["response"]["behavior"], "allow");
        let mut expected = input;
        expected["answers"] = json!(answers);
        assert_eq!(response["response"]["updatedInput"], expected);
        Ok(())
    }

    #[test]
    fn unsupported_question_cards_can_be_allowed_or_denied_as_permissions() -> Result<(), &'static str> {
        let question = |options| json!({"header": "Palette", "question": "Which color?", "multiSelect": false, "options": options});
        let options = vec![json!({"label": "Blue", "description": "Cool"}); 2];
        for input in [
            json!({"metadata": {"source": "example"}}),
            json!({"questions": [{"options": options}]}),
            json!({"questions": []}),
            json!({"questions": vec![question(options.clone()); 5]}),
            json!({"questions": [question(vec![options[0].clone()])]}),
            json!({"questions": [question(vec![options[0].clone(); 5])]}),
        ] {
            let line = json!({"type": "control_request", "request_id": "question-fallback",
                "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": input}});
            for allow in [true, false] {
                let Some(Event::Permission { request, .. }) = parse(&line.to_string()).pop() else { return Err("expected a pending permission") };
                assert_eq!(request.name, "AskUserQuestion");
                let response = permission_response(&request, allow, "The user denied this.");
                assert_eq!(response["response"]["request_id"], "question-fallback");
                let answer = &response["response"]["response"];
                if allow {
                    assert_eq!(answer["behavior"], "allow");
                    assert_eq!(answer["updatedInput"], input);
                } else {
                    assert_eq!(answer["behavior"], "deny");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn leaving_the_decision_to_the_assistant_denies_the_original_request_with_instructions() {
        let request = super::QuestionRequest { id: "question-2".to_owned(), input: json!({}), questions: Vec::new() };
        let response =
            question_response(request, None, "The person left this to you. Choose the recommended option, continue, and say what you chose.");
        assert_eq!(response["response"]["request_id"], "question-2");
        assert_eq!(
            response["response"]["response"],
            json!({
                "behavior": "deny",
                "message": "The person left this to you. Choose the recommended option, continue, and say what you chose."
            })
        );
    }

    #[test]
    fn malformed_or_unrelated_lines_are_ignored() {
        assert!(parse(r#"{"type":"assistant""#).is_empty());
        let helper = r#"{"type":"assistant","parent_tool_use_id":"toolu_1","message":{"content":[{"type":"text","text":"Site report"}]}}"#;
        assert!(parse(helper).is_empty());
        let main = r#"{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"Reply"}]}}"#;
        assert_eq!(parse(main).len(), 1);
        assert!(parse(r#"{"type":"assistant","message":{"content":[{"type":"text"}]}}"#).is_empty());
        assert!(parse(r#"{"type":"control_response","response":{"subtype":"success"}}"#).is_empty());
    }
}

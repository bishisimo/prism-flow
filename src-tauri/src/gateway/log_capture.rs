use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde_json::Value;

use crate::gateway::rectifier::sse::{SseBuffer, SseDataLine};
use crate::models::{ConversationAnalysis, LogContentNode, RequestLogDetailPayload, ResolvedRoute};

const MAX_TEXT_LEN: usize = 8_000;

pub fn capture_request(path: &str, body: &[u8], route: &ResolvedRoute) -> RequestLogDetailPayload {
    let value = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
    let request_messages = match path {
        "/v1/responses" => parse_responses_input(&value),
        "/anthropic/v1/messages" => parse_message_list(value.get("messages")),
        _ => parse_message_list(value.get("messages")),
    };

    let analysis = analyze_conversation(&value, &request_messages, route);
    RequestLogDetailPayload {
        request_messages,
        response: None,
        analysis,
    }
}

pub fn capture_response(path: &str, body: &[u8]) -> Option<LogContentNode> {
    let value = serde_json::from_slice::<Value>(body).ok()?;
    match path {
        "/anthropic/v1/messages" => Some(parse_anthropic_message_response(&value)),
        "/v1/responses" => Some(parse_responses_output(&value)),
        _ => Some(parse_openai_chat_response(&value)),
    }
}

#[derive(Default)]
pub struct ResponseContentCapture {
    buffer: SseBuffer,
    text: String,
    path: String,
}

impl ResponseContentCapture {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            buffer: SseBuffer::default(),
            text: String::new(),
            path: path.into(),
        }
    }

    pub fn feed(&mut self, chunk: &[u8]) {
        for line in self.buffer.push(chunk) {
            self.ingest_line(line);
        }
    }

    pub fn finish(&mut self) {
        for line in self.buffer.finish() {
            self.ingest_line(line);
        }
    }

    pub fn node(&self) -> Option<LogContentNode> {
        if self.text.is_empty() {
            return None;
        }
        Some(LogContentNode {
            role: Some("assistant".into()),
            kind: if self.path.contains("responses") {
                "response".into()
            } else if self.path.contains("anthropic") {
                "message".into()
            } else {
                "message".into()
            },
            label: Some("流式回复".into()),
            text: Some(truncate(&self.text)),
            children: Vec::new(),
        })
    }

    fn ingest_line(&mut self, line: SseDataLine) {
        let SseDataLine::Json(payload) = line else {
            return;
        };
        let Ok(value) = serde_json::from_str::<Value>(&payload) else {
            return;
        };

        if let Some(delta) = value
            .pointer("/choices/0/delta/content")
            .and_then(|v| v.as_str())
        {
            self.text.push_str(delta);
        }

        if let Some(delta) = value
            .pointer("/delta/text")
            .and_then(|v| v.as_str())
        {
            self.text.push_str(delta);
        }

        if value.get("type").and_then(|v| v.as_str()) == Some("content_block_delta") {
            if let Some(text) = value
                .pointer("/delta/text")
                .and_then(|v| v.as_str())
            {
                self.text.push_str(text);
            }
        }

        if let Some(text) = value
            .pointer("/response/output_text/delta")
            .and_then(|v| v.as_str())
        {
            self.text.push_str(text);
        }
    }
}

fn analyze_conversation(
    body: &Value,
    messages: &[LogContentNode],
    route: &ResolvedRoute,
) -> ConversationAnalysis {
    let message_count = messages.len() as u32;
    let turn_number = messages
        .iter()
        .filter(|m| m.role.as_deref() == Some("user"))
        .count() as u32;
    let has_system = messages
        .iter()
        .any(|m| m.role.as_deref() == Some("system"));
    let has_tool_use = messages.iter().any(|m| node_has_kind(m, "tool_use"))
        || messages.iter().any(|m| node_has_kind(m, "tool_result"));
    let has_prior_assistant = messages
        .iter()
        .take(messages.len().saturating_sub(1))
        .any(|m| m.role.as_deref() == Some("assistant"));
    let user_assistant_count = messages
        .iter()
        .filter(|m| {
            matches!(m.role.as_deref(), Some("user") | Some("assistant"))
        })
        .count() as u32;
    let is_multi_turn =
        user_assistant_count > 1 || has_prior_assistant || turn_number > 1;

    let first_user = messages
        .iter()
        .find(|m| m.role.as_deref() == Some("user"))
        .and_then(|m| m.text.as_deref())
        .unwrap_or("");

    ConversationAnalysis {
        conversation_key: extract_conversation_key(body, route, first_user),
        message_count,
        turn_number: turn_number.max(1),
        is_multi_turn,
        has_system,
        has_tool_use,
        debug_client_session_id: route.client_session_id.clone(),
    }
}

fn extract_conversation_key(body: &Value, route: &ResolvedRoute, first_user: &str) -> Option<String> {
    for key in ["conversation_id", "session_id"] {
        if let Some(id) = body.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
            return Some(id.to_string());
        }
    }
    if let Some(meta) = body.get("metadata").and_then(|v| v.as_object()) {
        for key in ["conversation_id", "session_id", "thread_id"] {
            if let Some(id) = meta.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                return Some(id.to_string());
            }
        }
    }

    if let Some(id) = route
        .thread_id
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        return Some(id.to_string());
    }

    if let Some(id) = route
        .client_session_id
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        return Some(format!("sess:{id}"));
    }

    if first_user.is_empty() {
        return None;
    }

    let mut hasher = DefaultHasher::new();
    route.workspace.hash(&mut hasher);
    route.client.hash(&mut hasher);
    truncate(first_user).hash(&mut hasher);
    Some(format!("fp_{:016x}", hasher.finish()))
}

fn parse_message_list(messages: Option<&Value>) -> Vec<LogContentNode> {
    let Some(items) = messages.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    items.iter().map(parse_chat_message).collect()
}

fn parse_chat_message(message: &Value) -> LogContentNode {
    let role = message
        .get("role")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();

    if role == "tool" {
        return LogContentNode {
            role: Some(role),
            kind: "tool_result".into(),
            label: message
                .get("tool_call_id")
                .and_then(|v| v.as_str())
                .map(|id| format!("tool:{id}")),
            text: value_to_text(message.get("content")),
            children: Vec::new(),
        };
    }

    let content = message.get("content");
    let mut children = parse_content_blocks(content);
    let has_tool_calls = message
        .get("tool_calls")
        .and_then(|v| v.as_array())
        .is_some_and(|items| !items.is_empty());

    if has_tool_calls {
        if let Some(items) = message.get("tool_calls").and_then(|v| v.as_array()) {
            for tc in items {
                let name = tc
                    .pointer("/function/name")
                    .or_else(|| tc.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool");
                let args = tc
                    .pointer("/function/arguments")
                    .and_then(|v| v.as_str())
                    .unwrap_or("{}");
                children.push(LogContentNode {
                    role: Some("assistant".into()),
                    kind: "tool_use".into(),
                    label: Some(name.to_string()),
                    text: Some(truncate(args)),
                    children: Vec::new(),
                });
            }
        }
    }

    let kind = if children.len() > 1 {
        "mixed"
    } else if children.first().is_some_and(|c| c.kind == "tool_use") {
        "tool_use"
    } else {
        "message"
    };

    LogContentNode {
        role: Some(role),
        kind: kind.into(),
        label: None,
        text: if children.is_empty() {
            value_to_text(content)
        } else {
            None
        },
        children,
    }
}

fn parse_content_blocks(content: Option<&Value>) -> Vec<LogContentNode> {
    match content {
        Some(Value::String(text)) => vec![text_node("text", None, text)],
        Some(Value::Array(items)) => items
            .iter()
            .map(|block| match block.get("type").and_then(|v| v.as_str()) {
                Some("text") => text_node(
                    "text",
                    None,
                    block.get("text").and_then(|v| v.as_str()).unwrap_or(""),
                ),
                Some("tool_use") => LogContentNode {
                    role: None,
                    kind: "tool_use".into(),
                    label: block.get("name").and_then(|v| v.as_str()).map(str::to_string),
                    text: block
                        .get("input")
                        .map(|v| truncate(&v.to_string()))
                        .or_else(|| block.get("text").and_then(|v| v.as_str()).map(truncate)),
                    children: Vec::new(),
                },
                Some("tool_result") => LogContentNode {
                    role: None,
                    kind: "tool_result".into(),
                    label: block
                        .get("tool_use_id")
                        .and_then(|v| v.as_str())
                        .map(|id| format!("tool:{id}")),
                    text: value_to_text(block.get("content")),
                    children: Vec::new(),
                },
                Some("thinking") | Some("redacted_thinking") => LogContentNode {
                    role: None,
                    kind: "thinking".into(),
                    label: Some("思考过程".into()),
                    text: block
                        .get("thinking")
                        .or_else(|| block.get("text"))
                        .and_then(|v| v.as_str())
                        .map(truncate),
                    children: Vec::new(),
                },
                Some(other) => LogContentNode {
                    role: None,
                    kind: other.to_string(),
                    label: Some(other.to_string()),
                    text: value_to_text(block.get("text").or_else(|| block.get("content"))),
                    children: Vec::new(),
                },
                None => text_node("text", None, &block.to_string()),
            })
            .collect(),
        Some(other) => vec![text_node("text", None, &other.to_string())],
        None => Vec::new(),
    }
}

fn parse_responses_input(body: &Value) -> Vec<LogContentNode> {
    let mut nodes = Vec::new();
    if let Some(instructions) = body.get("instructions").and_then(|v| v.as_str()) {
        nodes.push(LogContentNode {
            role: Some("system".into()),
            kind: "message".into(),
            label: Some("instructions".into()),
            text: Some(truncate(instructions)),
            children: Vec::new(),
        });
    }

    match body.get("input") {
        Some(Value::String(text)) => nodes.push(LogContentNode {
            role: Some("user".into()),
            kind: "message".into(),
            label: None,
            text: Some(truncate(text)),
            children: Vec::new(),
        }),
        Some(Value::Array(items)) => {
            for item in items {
                let role = item
                    .get("role")
                    .and_then(|v| v.as_str())
                    .unwrap_or("user")
                    .to_string();
                if let Some(content) = item.get("content") {
                    if content.is_array() {
                        nodes.push(LogContentNode {
                            role: Some(role),
                            kind: "mixed".into(),
                            label: item.get("type").and_then(|v| v.as_str()).map(str::to_string),
                            text: None,
                            children: parse_content_blocks(Some(content)),
                        });
                    } else {
                        nodes.push(LogContentNode {
                            role: Some(role),
                            kind: "message".into(),
                            label: item.get("type").and_then(|v| v.as_str()).map(str::to_string),
                            text: value_to_text(Some(content)),
                            children: Vec::new(),
                        });
                    }
                }
            }
        }
        _ => {}
    }

    nodes
}

fn parse_openai_chat_response(body: &Value) -> LogContentNode {
    let message = body
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or(Value::Null);
    let mut node = parse_chat_message(&message);
    node.role = Some("assistant".into());
    node.label = Some("回复".into());
    node
}

fn parse_anthropic_message_response(body: &Value) -> LogContentNode {
    LogContentNode {
        role: Some("assistant".into()),
        kind: "message".into(),
        label: Some("回复".into()),
        text: None,
        children: parse_content_blocks(body.get("content")),
    }
}

fn parse_responses_output(body: &Value) -> LogContentNode {
    let output = body
        .pointer("/output")
        .or_else(|| body.get("response").and_then(|r| r.get("output")));
    let mut children = Vec::new();
    if let Some(items) = output.and_then(|v| v.as_array()) {
        for item in items {
            children.push(LogContentNode {
                role: item.get("role").and_then(|v| v.as_str()).map(str::to_string),
                kind: item
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("item")
                    .to_string(),
                label: item.get("id").and_then(|v| v.as_str()).map(str::to_string),
                text: item
                    .get("content")
                    .and_then(|v| v.as_array())
                    .map(|blocks| {
                        blocks
                            .iter()
                            .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .map(|t| truncate(&t))
                    .or_else(|| value_to_text(item.get("text"))),
                children: parse_content_blocks(item.get("content")),
            });
        }
    }
    LogContentNode {
        role: Some("assistant".into()),
        kind: "response".into(),
        label: Some("回复".into()),
        text: body
            .pointer("/output_text")
            .and_then(|v| v.as_str())
            .map(truncate),
        children,
    }
}

fn text_node(kind: &str, label: Option<&str>, text: &str) -> LogContentNode {
    LogContentNode {
        role: None,
        kind: kind.to_string(),
        label: label.map(str::to_string),
        text: Some(truncate(text)),
        children: Vec::new(),
    }
}

fn value_to_text(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(truncate(text)),
        Some(Value::Array(items)) => {
            let joined = items
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if joined.is_empty() {
                None
            } else {
                Some(truncate(&joined))
            }
        }
        Some(other) if !other.is_null() => Some(truncate(&other.to_string())),
        _ => None,
    }
}

fn truncate(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT_LEN {
        return text.to_string();
    }
    text.chars().take(MAX_TEXT_LEN).collect::<String>() + "…"
}

fn node_has_kind(node: &LogContentNode, kind: &str) -> bool {
    node.kind == kind || node.children.iter().any(|c| node_has_kind(c, kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn route() -> ResolvedRoute {
        ResolvedRoute {
            provider_id: "p1".into(),
            model: "gpt-4o".into(),
            profile_id: None,
            profile_name: None,
            workspace: Some("/tmp/project".into()),
            client: Some("codex".into()),
            client_session_id: None,
            thread_id: None,
        }
    }

    #[test]
    fn detects_multi_turn_chat_request() {
        let body = json!({
            "model": "gpt-4o",
            "messages": [
                {"role": "user", "content": "hello"},
                {"role": "assistant", "content": "hi"},
                {"role": "user", "content": "again"}
            ]
        });
        let detail = capture_request("/v1/chat/completions", &serde_json::to_vec(&body).unwrap(), &route());
        assert!(detail.analysis.is_multi_turn);
        assert_eq!(detail.analysis.message_count, 3);
        assert_eq!(detail.analysis.turn_number, 2);
        assert_eq!(detail.request_messages.len(), 3);
    }

    #[test]
    fn parses_anthropic_tool_blocks() {
        let body = json!({
            "model": "claude",
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "tool_use", "name": "read", "input": {"path": "a.rs"}}
                ]
            }]
        });
        let detail = capture_request("/anthropic/v1/messages", &serde_json::to_vec(&body).unwrap(), &route());
        assert!(detail.analysis.has_tool_use);
        assert!(node_has_kind(&detail.request_messages[0], "tool_use"));
    }

    #[test]
    fn conversation_key_stable_across_turns_without_session_id() {
        let turn_one = json!({
            "model": "gpt-4o",
            "messages": [{"role": "user", "content": "hello"}]
        });
        let turn_two = json!({
            "model": "gpt-4o",
            "previous_response_id": "resp_turn_1",
            "messages": [
                {"role": "user", "content": "hello"},
                {"role": "assistant", "content": "hi"},
                {"role": "user", "content": "again"}
            ]
        });
        let first = capture_request(
            "/v1/chat/completions",
            &serde_json::to_vec(&turn_one).unwrap(),
            &route(),
        );
        let second = capture_request(
            "/v1/chat/completions",
            &serde_json::to_vec(&turn_two).unwrap(),
            &route(),
        );
        assert_eq!(
            first.analysis.conversation_key,
            second.analysis.conversation_key
        );
    }

    #[test]
    fn conversation_key_uses_route_thread_id_for_incremental_codex_turns() {
        let turn_one = json!({
            "model": "gpt-4o",
            "input": "hello"
        });
        let turn_two = json!({
            "model": "gpt-4o",
            "input": "again"
        });
        let mut route = route();
        route.thread_id = Some("thread-stable".into());

        let first = capture_request(
            "/v1/responses",
            &serde_json::to_vec(&turn_one).unwrap(),
            &route,
        );
        let second = capture_request(
            "/v1/responses",
            &serde_json::to_vec(&turn_two).unwrap(),
            &route,
        );
        assert_eq!(
            first.analysis.conversation_key.as_deref(),
            Some("thread-stable")
        );
        assert_eq!(first.analysis.conversation_key, second.analysis.conversation_key);
    }

    #[test]
    fn conversation_key_uses_client_session_id_for_claude_code() {
        let turn_one = json!({
            "model": "claude-sonnet-4-20250514",
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "hello"}]}
            ]
        });
        let turn_two = json!({
            "model": "claude-sonnet-4-20250514",
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "hello"}]},
                {"role": "assistant", "content": [{"type": "text", "text": "hi"}]},
                {"role": "user", "content": [{"type": "text", "text": "do more"}]}
            ]
        });
        let turn_three = json!({
            "model": "claude-sonnet-4-20250514",
            "messages": [
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "tu1", "content": "file content"}
                ]},
                {"role": "assistant", "content": [{"type": "text", "text": "ok"}]},
                {"role": "user", "content": [{"type": "text", "text": "next"}]}
            ]
        });
        let mut r = route();
        r.client_session_id = Some("cc-sess-abc".into());

        let first = capture_request("/anthropic/v1/messages", &serde_json::to_vec(&turn_one).unwrap(), &r);
        let second = capture_request("/anthropic/v1/messages", &serde_json::to_vec(&turn_two).unwrap(), &r);
        let third = capture_request("/anthropic/v1/messages", &serde_json::to_vec(&turn_three).unwrap(), &r);

        assert_eq!(first.analysis.conversation_key.as_deref(), Some("sess:cc-sess-abc"));
        assert_eq!(first.analysis.conversation_key, second.analysis.conversation_key);
        assert_eq!(second.analysis.conversation_key, third.analysis.conversation_key);
    }

    #[test]
    fn captures_openai_response() {
        let body = json!({
            "choices": [{"message": {"role": "assistant", "content": "pong"}}]
        });
        let node = capture_response("/v1/chat/completions", &serde_json::to_vec(&body).unwrap()).unwrap();
        let text = node
            .text
            .or_else(|| node.children.first().and_then(|c| c.text.clone()));
        assert_eq!(text.as_deref(), Some("pong"));
    }
}

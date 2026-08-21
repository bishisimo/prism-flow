use serde_json::{json, Value};

use crate::error::AppResult;
use crate::gateway::adapter::inbound::anthropic::response_ir_from_anthropic;
use crate::gateway::adapter::ir::{RequestIr, ResponseIr, Role, UpstreamRequest};
use crate::gateway::adapter::stream::AnthropicStreamDecoder;
use crate::gateway::adapter::url::anthropic_messages_url;
use crate::gateway::adapter::{
    apply_upstream_extras, content_to_anthropic_value, OutboundAdapter, StreamDecoder,
};

pub struct AnthropicOutbound;

impl OutboundAdapter for AnthropicOutbound {
    fn encode_request(
        &self,
        req: &RequestIr,
        base_url: &str,
        api_key: &str,
    ) -> AppResult<UpstreamRequest> {
        let mut system_parts = Vec::new();
        let mut messages = Vec::new();

        for msg in &req.messages {
            match msg.role {
                // Anthropic：Instruction → 顶层 system，不进 messages
                Role::Instruction => {
                    let text = msg.content.as_text();
                    if !text.is_empty() {
                        system_parts.push(text);
                    }
                }
                Role::Tool => {
                    let tool_use_id = anthropic_tool_id(msg.tool_call_id.as_deref().unwrap_or(""));
                    let tool_result = json!({
                        "type": "tool_result",
                        "tool_use_id": tool_use_id,
                        "content": msg.content.as_text(),
                    });
                    push_or_merge_user_blocks(&mut messages, vec![tool_result]);
                }
                Role::Assistant => {
                    let mut blocks = Vec::new();
                    let text = msg.content.as_text();
                    if !text.is_empty() {
                        blocks.push(json!({"type": "text", "text": text}));
                    }
                    for tc in &msg.tool_calls {
                        let input: Value =
                            serde_json::from_str(&tc.arguments).unwrap_or(json!({}));
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": anthropic_tool_id(&tc.id),
                            "name": anthropic_tool_name(&tc.name),
                            "input": input,
                        }));
                    }
                    push_or_merge_assistant_blocks(&mut messages, blocks);
                }
                Role::User => {
                    let content = content_to_anthropic_value(&msg.content);
                    let blocks = match content {
                        Value::Array(arr) => arr,
                        Value::String(s) if !s.is_empty() => {
                            vec![json!({"type": "text", "text": s})]
                        }
                        Value::String(_) => Vec::new(),
                        other => vec![json!({"type": "text", "text": other.to_string()})],
                    };
                    push_or_merge_user_blocks(&mut messages, blocks);
                }
            }
        }

        ensure_anthropic_message_roles(&mut messages);

        let max_tokens = req.max_tokens.unwrap_or(4096);
        let mut body = json!({
            "model": req.model,
            "max_tokens": max_tokens,
            "messages": messages,
            "stream": req.stream,
        });

        if !system_parts.is_empty() {
            body["system"] = Value::String(system_parts.join("\n\n"));
        }

        if !req.tools.is_empty() {
            body["tools"] = Value::Array(
                req.tools
                    .iter()
                    .map(|t| {
                        json!({
                            "name": anthropic_tool_name(&t.name),
                            "description": t.description,
                            "input_schema": anthropic_input_schema(&t.parameters),
                        })
                    })
                    .collect(),
            );
        }

        apply_upstream_extras(
            &mut body,
            &req.extras,
            &[
                "model",
                "messages",
                "system",
                "tools",
                "stream",
                "max_tokens",
                "max_completion_tokens",
                "input",
                "instructions",
                "max_output_tokens",
                "stream_options",
                "tool_choice",
            ],
        );

        Ok(UpstreamRequest {
            url: anthropic_messages_url(base_url),
            headers: vec![
                ("x-api-key".into(), api_key.to_string()),
                ("anthropic-version".into(), "2023-06-01".into()),
                ("Content-Type".into(), "application/json".into()),
            ],
            body: serde_json::to_vec(&body)?,
        })
    }

    fn decode_response(&self, body: &[u8], model: &str) -> AppResult<ResponseIr> {
        response_ir_from_anthropic(body, model)
    }

    fn new_stream_decoder(&self, model: &str) -> Box<dyn StreamDecoder> {
        Box::new(AnthropicStreamDecoder::new(model.to_string()))
    }
}

/// Anthropic 要求 messages 角色交替；连续 user（含 tool_result）合并进同一条。
fn push_or_merge_user_blocks(messages: &mut Vec<Value>, mut blocks: Vec<Value>) {
    if blocks.is_empty() {
        return;
    }
    if let Some(last) = messages.last_mut() {
        if last.get("role").and_then(|v| v.as_str()) == Some("user") {
            match last.get_mut("content") {
                Some(Value::Array(existing)) => {
                    existing.append(&mut blocks);
                    return;
                }
                Some(Value::String(text)) => {
                    let mut merged = vec![json!({"type": "text", "text": text.clone()})];
                    merged.append(&mut blocks);
                    last["content"] = Value::Array(merged);
                    return;
                }
                _ => {}
            }
        }
    }
    messages.push(json!({"role": "user", "content": blocks}));
}

/// 连续 assistant（Codex 多个 function_call item）合并为一条，避免角色不交替。
fn push_or_merge_assistant_blocks(messages: &mut Vec<Value>, mut blocks: Vec<Value>) {
    blocks.retain(non_empty_anthropic_block);
    if blocks.is_empty() {
        return;
    }
    if let Some(last) = messages.last_mut() {
        if last.get("role").and_then(|v| v.as_str()) == Some("assistant") {
            if let Some(Value::Array(existing)) = last.get_mut("content") {
                existing.append(&mut blocks);
                return;
            }
        }
    }
    messages.push(json!({"role": "assistant", "content": blocks}));
}

fn non_empty_anthropic_block(block: &Value) -> bool {
    match block.get("type").and_then(|v| v.as_str()) {
        Some("text") => block
            .get("text")
            .and_then(|v| v.as_str())
            .map(|s| !s.is_empty())
            .unwrap_or(false),
        _ => true,
    }
}

fn ensure_anthropic_message_roles(messages: &mut Vec<Value>) {
    if messages.is_empty() {
        messages.push(json!({
            "role": "user",
            "content": [{"type": "text", "text": "Continue"}]
        }));
        return;
    }
    if messages
        .first()
        .and_then(|m| m.get("role").and_then(|v| v.as_str()))
        == Some("assistant")
    {
        messages.insert(
            0,
            json!({
                "role": "user",
                "content": [{"type": "text", "text": "Continue"}]
            }),
        );
    }
}

fn anthropic_tool_name(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if out.is_empty() {
        out = "tool".into();
    }
    out
}

fn anthropic_tool_id(id: &str) -> String {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return format!("toolu_{}", uuid::Uuid::new_v4().simple());
    }
    if trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && trimmed.len() <= 64
    {
        return trimmed.to_string();
    }
    let safe: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(56)
        .collect();
    format!("toolu_{safe}")
}

fn anthropic_input_schema(parameters: &Value) -> Value {
    match parameters {
        Value::Object(map) => {
            let mut schema = Value::Object(map.clone());
            if schema.get("type").and_then(|v| v.as_str()) != Some("object") {
                if let Some(obj) = schema.as_object_mut() {
                    obj.insert("type".into(), json!("object"));
                    obj.entry("properties".to_string())
                        .or_insert_with(|| json!({}));
                }
            }
            schema
        }
        _ => json!({"type": "object", "properties": {}}),
    }
}

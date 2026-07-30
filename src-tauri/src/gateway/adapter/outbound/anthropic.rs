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
                    let tool_result = json!({
                        "type": "tool_result",
                        "tool_use_id": msg.tool_call_id.clone().unwrap_or_default(),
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
                            "id": tc.id,
                            "name": tc.name,
                            "input": input,
                        }));
                    }
                    if blocks.is_empty() {
                        blocks.push(json!({"type": "text", "text": ""}));
                    }
                    messages.push(json!({"role": "assistant", "content": blocks}));
                }
                Role::User => {
                    let content = content_to_anthropic_value(&msg.content);
                    let blocks = match content {
                        Value::Array(arr) => arr,
                        Value::String(s) => vec![json!({"type": "text", "text": s})],
                        other => vec![json!({"type": "text", "text": other.to_string()})],
                    };
                    push_or_merge_user_blocks(&mut messages, blocks);
                }
            }
        }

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
                            "name": t.name,
                            "description": t.description,
                            "input_schema": t.parameters,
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

use serde_json::{json, Value};

use crate::error::AppResult;
use crate::gateway::adapter::ir::{
    ClientShape, ContentIr, MessageIr, RequestIr, ResponseIr, Role, ToolCallIr, ToolIr, UsageIr,
};
use crate::gateway::adapter::stream::AnthropicStreamEncoder;
use crate::gateway::adapter::{
    collect_extras, content_from_value, finish_from_anthropic, finish_to_anthropic, InboundAdapter,
    StreamEncoder,
};

pub struct AnthropicInbound;

impl InboundAdapter for AnthropicInbound {
    fn shape(&self) -> ClientShape {
        ClientShape::AnthropicMessages
    }

    fn decode_request(&self, body: &Value) -> AppResult<RequestIr> {
        let model = body
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let stream = body
            .get("stream")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let max_tokens = body.get("max_tokens").and_then(|v| v.as_u64());

        let mut messages = Vec::new();
        if let Some(system) = body.get("system") {
            let text = system_as_text(system);
            if !text.is_empty() {
                messages.push(MessageIr {
                    role: Role::Instruction,
                    content: ContentIr::Text(text),
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                });
            }
        }
        if let Some(items) = body.get("messages").and_then(|v| v.as_array()) {
            for item in items {
                decode_anthropic_message(item, &mut messages);
            }
        }

        let tools = decode_anthropic_tools(body.get("tools"));
        let extras = collect_extras(
            body,
            &[
                "model",
                "messages",
                "system",
                "tools",
                "stream",
                "max_tokens",
            ],
        );

        Ok(RequestIr {
            model,
            messages,
            tools,
            stream,
            max_tokens,
            extras,
        })
    }

    fn encode_response(&self, resp: &ResponseIr) -> AppResult<Vec<u8>> {
        let mut content_blocks = Vec::new();
        let text = resp.content.as_text();
        if !text.is_empty() {
            content_blocks.push(json!({"type": "text", "text": text}));
        }
        for tc in &resp.tool_calls {
            let input: Value = serde_json::from_str(&tc.arguments).unwrap_or(json!({}));
            content_blocks.push(json!({
                "type": "tool_use",
                "id": tc.id,
                "name": tc.name,
                "input": input,
            }));
        }
        if content_blocks.is_empty() {
            content_blocks.push(json!({"type": "text", "text": ""}));
        }

        let message_id = if resp.id.is_empty() {
            format!("msg_{}", uuid::Uuid::new_v4())
        } else if resp.id.starts_with("msg_") {
            resp.id.clone()
        } else {
            format!("msg_{}", resp.id.trim_start_matches("chatcmpl-"))
        };

        let body = json!({
            "id": message_id,
            "type": "message",
            "role": "assistant",
            "model": resp.model,
            "content": content_blocks,
            "stop_reason": finish_to_anthropic(&resp.finish_reason),
            "stop_sequence": null,
            "usage": {
                "input_tokens": resp.usage.input_tokens,
                "output_tokens": resp.usage.output_tokens,
            }
        });
        Ok(serde_json::to_vec(&body)?)
    }

    fn new_stream_encoder(&self, model: &str) -> Box<dyn StreamEncoder> {
        Box::new(AnthropicStreamEncoder::new(model.to_string()))
    }
}

fn decode_anthropic_message(item: &Value, out: &mut Vec<MessageIr>) {
    let role = item.get("role").and_then(|v| v.as_str()).unwrap_or("user");

    if role == "user" {
        if let Some(blocks) = item.get("content").and_then(|v| v.as_array()) {
            let has_tool_result = blocks
                .iter()
                .any(|b| b.get("type").and_then(|v| v.as_str()) == Some("tool_result"));
            if has_tool_result {
                for block in blocks {
                    if block.get("type").and_then(|v| v.as_str()) == Some("tool_result") {
                        out.push(MessageIr {
                            role: Role::Tool,
                            content: ContentIr::Text(
                                block
                                    .get("content")
                                    .map(content_to_string)
                                    .unwrap_or_default(),
                            ),
                            tool_calls: Vec::new(),
                            tool_call_id: block
                                .get("tool_use_id")
                                .and_then(|v| v.as_str())
                                .map(str::to_string),
                        });
                    }
                }
                return;
            }
        }
    }

    if role == "assistant" {
        if let Some(blocks) = item.get("content").and_then(|v| v.as_array()) {
            let mut text_parts = Vec::new();
            let mut tool_calls = Vec::new();
            for block in blocks {
                match block.get("type").and_then(|v| v.as_str()) {
                    Some("text") => {
                        if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                            text_parts.push(t);
                        }
                    }
                    Some("tool_use") => {
                        tool_calls.push(ToolCallIr {
                            id: block
                                .get("id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            name: block
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            arguments: serde_json::to_string(
                                &block.get("input").cloned().unwrap_or(json!({})),
                            )
                            .unwrap_or_else(|_| "{}".into()),
                        });
                    }
                    _ => {}
                }
            }
            out.push(MessageIr {
                role: Role::Assistant,
                content: if text_parts.is_empty() {
                    ContentIr::Null
                } else {
                    ContentIr::Text(text_parts.join(""))
                },
                tool_calls,
                tool_call_id: None,
            });
            return;
        }
    }

    out.push(MessageIr {
        role: if role == "assistant" {
            Role::Assistant
        } else {
            Role::User
        },
        content: content_from_value(item.get("content")),
        tool_calls: Vec::new(),
        tool_call_id: None,
    });
}

fn decode_anthropic_tools(tools: Option<&Value>) -> Vec<ToolIr> {
    let Some(arr) = tools.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|tool| {
            let name = tool.get("name")?.as_str()?.to_string();
            Some(ToolIr {
                name,
                description: tool
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                parameters: tool
                    .get("input_schema")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
            })
        })
        .collect()
}

fn system_as_text(system: &Value) -> String {
    match system {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| {
                if b.get("type").and_then(|v| v.as_str()) == Some("text") {
                    b.get("text").and_then(|v| v.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn content_to_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub fn response_ir_from_anthropic(body: &[u8], model: &str) -> AppResult<ResponseIr> {
    let parsed: Value = serde_json::from_slice(body)?;
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    if let Some(blocks) = parsed.get("content").and_then(|v| v.as_array()) {
        let mut thinking = String::new();
        for block in blocks {
            match block.get("type").and_then(|v| v.as_str()) {
                Some("text") => {
                    if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                        text.push_str(t);
                    }
                }
                Some("thinking") | Some("reasoning") => {
                    if let Some(t) = block
                        .get("thinking")
                        .or_else(|| block.get("text"))
                        .and_then(|v| v.as_str())
                    {
                        thinking.push_str(t);
                    }
                }
                Some("tool_use") => {
                    tool_calls.push(ToolCallIr {
                        id: block
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        name: block
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        arguments: serde_json::to_string(
                            &block.get("input").cloned().unwrap_or(json!({})),
                        )
                        .unwrap_or_else(|_| "{}".into()),
                    });
                }
                _ => {}
            }
        }
        if text.is_empty() && !thinking.is_empty() {
            text = thinking;
        }
    }
    let usage = parsed.get("usage").cloned().unwrap_or(json!({}));
    Ok(ResponseIr {
        id: parsed
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        model: model.to_string(),
        content: if text.is_empty() {
            ContentIr::Null
        } else {
            ContentIr::Text(text)
        },
        tool_calls,
        finish_reason: finish_from_anthropic(parsed.get("stop_reason").and_then(|v| v.as_str())),
        usage: UsageIr {
            input_tokens: usage
                .get("input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            output_tokens: usage
                .get("output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
        },
    })
}

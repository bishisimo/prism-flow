use serde_json::{json, Value};

use crate::error::AppResult;
use crate::gateway::adapter::ir::{
    ClientShape, ContentIr, MessageIr, RequestIr, ResponseIr, Role, ToolCallIr, ToolIr,
};
use crate::gateway::adapter::stream::ResponsesStreamEncoder;
use crate::gateway::adapter::{collect_extras, content_from_value, InboundAdapter, StreamEncoder};

pub struct ResponsesInbound;

impl InboundAdapter for ResponsesInbound {
    fn shape(&self) -> ClientShape {
        ClientShape::Responses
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
        let max_tokens = body
            .get("max_output_tokens")
            .or_else(|| body.get("max_tokens"))
            .and_then(|v| v.as_u64());

        let mut messages = Vec::new();
        if let Some(instructions) = body.get("instructions") {
            let text = value_as_text(instructions);
            if !text.is_empty() {
                messages.push(MessageIr {
                    role: Role::Instruction,
                    content: ContentIr::Text(text),
                    tool_calls: Vec::new(),
                    tool_call_id: None,
                });
            }
        }
        convert_responses_input(body.get("input"), &mut messages);

        let tools = decode_responses_tools(body.get("tools"));
        let extras = collect_extras(
            body,
            &[
                "model",
                "input",
                "instructions",
                "tools",
                "stream",
                "max_tokens",
                "max_output_tokens",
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
        let mut output = Vec::new();
        let text = resp.content.as_text();
        if !text.is_empty() || resp.tool_calls.is_empty() {
            output.push(json!({
                "type": "message",
                "id": format!("msg_{}", uuid::Uuid::new_v4()),
                "role": "assistant",
                "status": "completed",
                "content": [{"type": "output_text", "text": text}],
            }));
        }
        for tc in &resp.tool_calls {
            output.push(json!({
                "type": "function_call",
                "id": format!("fc_{}", tc.id),
                "call_id": tc.id,
                "name": tc.name,
                "arguments": tc.arguments,
                "status": "completed",
            }));
        }
        if output.is_empty() {
            output.push(json!({
                "type": "message",
                "id": format!("msg_{}", uuid::Uuid::new_v4()),
                "role": "assistant",
                "status": "completed",
                "content": [{"type": "output_text", "text": ""}],
            }));
        }

        let response_id = if resp.id.is_empty() {
            format!("resp_{}", uuid::Uuid::new_v4())
        } else if resp.id.starts_with("resp_") {
            resp.id.clone()
        } else {
            format!("resp_{}", resp.id.trim_start_matches("chatcmpl-"))
        };

        let body = json!({
            "id": response_id,
            "object": "response",
            "created_at": chrono::Utc::now().timestamp(),
            "status": "completed",
            "model": resp.model,
            "output": output,
            "usage": {
                "input_tokens": resp.usage.input_tokens,
                "output_tokens": resp.usage.output_tokens,
                "total_tokens": resp.usage.input_tokens + resp.usage.output_tokens,
            }
        });
        Ok(serde_json::to_vec(&body)?)
    }

    fn new_stream_encoder(&self, model: &str) -> Box<dyn StreamEncoder> {
        Box::new(ResponsesStreamEncoder::new(model.to_string()))
    }
}

fn convert_responses_input(input: Option<&Value>, messages: &mut Vec<MessageIr>) {
    match input {
        None => {}
        Some(Value::String(text)) => {
            messages.push(MessageIr {
                role: Role::User,
                content: ContentIr::Text(text.clone()),
                tool_calls: Vec::new(),
                tool_call_id: None,
            });
        }
        Some(Value::Array(items)) => {
            for item in items {
                let item_type = item
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("message");
                match item_type {
                    "message" => {
                        let role_str = item.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                        let role = match role_str {
                            "developer" | "system" => Role::Instruction,
                            "assistant" => Role::Assistant,
                            "tool" => Role::Tool,
                            _ => Role::User,
                        };
                        let content = content_from_value(item.get("content"));
                        if matches!(role, Role::Instruction) && content.is_empty() {
                            continue;
                        }
                        messages.push(MessageIr {
                            role,
                            content,
                            tool_calls: Vec::new(),
                            tool_call_id: None,
                        });
                    }
                    "function_call" => {
                        messages.push(MessageIr {
                            role: Role::Assistant,
                            content: ContentIr::Null,
                            tool_calls: vec![ToolCallIr {
                                id: item
                                    .get("call_id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                name: item
                                    .get("name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                arguments: item
                                    .get("arguments")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("{}")
                                    .to_string(),
                            }],
                            tool_call_id: None,
                        });
                    }
                    "function_call_output" => {
                        messages.push(MessageIr {
                            role: Role::Tool,
                            content: ContentIr::Text(
                                item.get("output").map(value_as_text).unwrap_or_default(),
                            ),
                            tool_calls: Vec::new(),
                            tool_call_id: item
                                .get("call_id")
                                .and_then(|v| v.as_str())
                                .map(str::to_string),
                        });
                    }
                    "reasoning" => {
                        // 上游 Anthropic/Chat 无独立 reasoning item；有摘要文本时并入 Instruction。
                        let summary = item
                            .get("summary")
                            .and_then(|v| v.as_array())
                            .map(|parts| {
                                parts
                                    .iter()
                                    .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .unwrap_or_default();
                        if !summary.is_empty() {
                            messages.push(MessageIr {
                                role: Role::Instruction,
                                content: ContentIr::Text(summary),
                                tool_calls: Vec::new(),
                                tool_call_id: None,
                            });
                        }
                    }
                    // item_reference / 未知类型：跳过，避免打断多轮
                    _ => {}
                }
            }
        }
        Some(other) => {
            messages.push(MessageIr {
                role: Role::User,
                content: ContentIr::Text(value_as_text(other)),
                tool_calls: Vec::new(),
                tool_call_id: None,
            });
        }
    }
}

fn decode_responses_tools(tools: Option<&Value>) -> Vec<ToolIr> {
    let Some(arr) = tools.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|tool| {
            let tool_type = tool
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("function");
            if tool_type != "function" {
                return None;
            }
            if let Some(func) = tool.get("function") {
                let name = func.get("name")?.as_str()?.to_string();
                return Some(ToolIr {
                    name,
                    description: func
                        .get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    parameters: func
                        .get("parameters")
                        .cloned()
                        .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                });
            }
            let name = tool.get("name")?.as_str()?.to_string();
            Some(ToolIr {
                name,
                description: tool
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                parameters: tool
                    .get("parameters")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}})),
            })
        })
        .collect()
}

fn value_as_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| match p.get("type").and_then(|v| v.as_str()) {
                Some("text") | Some("input_text") | Some("output_text") => {
                    p.get("text").and_then(|v| v.as_str())
                }
                _ => p
                    .get("text")
                    .and_then(|v| v.as_str())
                    .or_else(|| p.as_str()),
            })
            .collect::<Vec<_>>()
            .join(""),
        other => other.to_string(),
    }
}

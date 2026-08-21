use serde_json::{json, Value};

use crate::error::AppResult;
use crate::gateway::adapter::ir::{
    ClientShape, ContentIr, MessageIr, RequestIr, ResponseIr, Role, ToolIr, UsageIr,
};
use crate::gateway::adapter::stream::ChatStreamEncoder;
use crate::gateway::adapter::{
    collect_extras, content_from_value, finish_from_openai, finish_to_openai,
    openai_tool_calls_value, tool_calls_from_openai, InboundAdapter, StreamEncoder,
};

pub struct ChatInbound;

impl InboundAdapter for ChatInbound {
    fn shape(&self) -> ClientShape {
        ClientShape::ChatCompletions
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
            .get("max_tokens")
            .or_else(|| body.get("max_completion_tokens"))
            .and_then(|v| v.as_u64());

        let mut messages = Vec::new();
        if let Some(items) = body.get("messages").and_then(|v| v.as_array()) {
            for item in items {
                messages.push(decode_chat_message(item));
            }
        }

        let tools = decode_openai_tools(body.get("tools"));
        let extras = collect_extras(
            body,
            &[
                "model",
                "messages",
                "tools",
                "stream",
                "max_tokens",
                "max_completion_tokens",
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
        let mut message = json!({
            "role": "assistant",
            "content": match &resp.content {
                ContentIr::Null => Value::Null,
                other => Value::String(other.as_text()),
            },
        });
        if !resp.tool_calls.is_empty() {
            message["tool_calls"] = openai_tool_calls_value(&resp.tool_calls);
        }

        let body = json!({
            "id": if resp.id.is_empty() {
                format!("chatcmpl-{}", uuid::Uuid::new_v4())
            } else {
                resp.id.clone()
            },
            "object": "chat.completion",
            "created": chrono::Utc::now().timestamp(),
            "model": resp.model,
            "choices": [{
                "index": 0,
                "message": message,
                "finish_reason": finish_to_openai(&resp.finish_reason),
            }],
            "usage": {
                "prompt_tokens": resp.usage.input_tokens,
                "completion_tokens": resp.usage.output_tokens,
                "total_tokens": resp.usage.input_tokens + resp.usage.output_tokens,
            }
        });
        Ok(serde_json::to_vec(&body)?)
    }

    fn new_stream_encoder(&self, model: &str) -> Box<dyn StreamEncoder> {
        Box::new(ChatStreamEncoder::new(model.to_string()))
    }
}

fn decode_chat_message(item: &Value) -> MessageIr {
    let role_str = item.get("role").and_then(|v| v.as_str()).unwrap_or("user");
    let role = match role_str {
        "system" | "developer" => Role::Instruction,
        "assistant" => Role::Assistant,
        "tool" => Role::Tool,
        _ => Role::User,
    };

    let tool_calls = tool_calls_from_openai(item);
    let tool_call_id = item
        .get("tool_call_id")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    MessageIr {
        role,
        content: content_from_value(item.get("content")),
        tool_calls,
        tool_call_id,
    }
}

fn decode_openai_tools(tools: Option<&Value>) -> Vec<ToolIr> {
    let Some(arr) = tools.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|tool| {
            let func = tool.get("function").unwrap_or(tool);
            let name = func.get("name")?.as_str()?.to_string();
            Some(ToolIr {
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
            })
        })
        .collect()
}

/// 将 OpenAI Chat Completions JSON 解成 ResponseIr（出站解码复用）。
pub fn response_ir_from_openai(body: &[u8], model: &str) -> AppResult<ResponseIr> {
    let parsed: Value = serde_json::from_slice(body)?;
    let choice = parsed
        .get("choices")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first());
    let message = choice
        .and_then(|c| c.get("message"))
        .cloned()
        .unwrap_or(json!({}));
    let finish = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(|v| v.as_str());
    let usage = parsed.get("usage").cloned().unwrap_or(json!({}));

    Ok(ResponseIr {
        id: parsed
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        model: model.to_string(),
        content: content_from_value(message.get("content")),
        tool_calls: tool_calls_from_openai(&message),
        finish_reason: finish_from_openai(finish),
        usage: UsageIr {
            input_tokens: usage
                .get("prompt_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            output_tokens: usage
                .get("completion_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
        },
    })
}

use serde_json::{json, Value};

use crate::error::AppResult;
use crate::gateway::adapter::ir::{
    ContentIr, RequestIr, ResponseIr, Role, UpstreamRequest,
};
use crate::gateway::adapter::stream::ResponsesStreamDecoder;
use crate::gateway::adapter::url::openai_responses_url;
use crate::gateway::adapter::{
    apply_upstream_extras, OutboundAdapter, StreamDecoder,
};

/// OpenAI Responses 上游：`POST {base}/v1/responses`。
pub struct OpenAiResponsesOutbound;

impl OutboundAdapter for OpenAiResponsesOutbound {
    fn encode_request(
        &self,
        req: &RequestIr,
        base_url: &str,
        api_key: &str,
    ) -> AppResult<UpstreamRequest> {
        let mut instructions = Vec::new();
        let mut input = Vec::new();

        for msg in &req.messages {
            match msg.role {
                Role::Instruction => {
                    let text = msg.content.as_text();
                    if !text.is_empty() {
                        instructions.push(text);
                    }
                }
                Role::User => {
                    input.push(json!({
                        "type": "message",
                        "role": "user",
                        "content": content_to_responses_input(&msg.content),
                    }));
                }
                Role::Assistant => {
                    if !msg.tool_calls.is_empty() {
                        for tc in &msg.tool_calls {
                            input.push(json!({
                                "type": "function_call",
                                "call_id": tc.id,
                                "name": tc.name,
                                "arguments": tc.arguments,
                            }));
                        }
                    }
                    let text = msg.content.as_text();
                    if !text.is_empty() || msg.tool_calls.is_empty() {
                        input.push(json!({
                            "type": "message",
                            "role": "assistant",
                            "content": [{"type": "output_text", "text": text}],
                        }));
                    }
                }
                Role::Tool => {
                    input.push(json!({
                        "type": "function_call_output",
                        "call_id": msg.tool_call_id.clone().unwrap_or_default(),
                        "output": msg.content.as_text(),
                    }));
                }
            }
        }

        let mut body = json!({
            "model": req.model,
            "input": input,
            "stream": req.stream,
        });
        if let Some(max) = req.max_tokens {
            body["max_output_tokens"] = json!(max);
        }
        if !instructions.is_empty() {
            body["instructions"] = Value::String(instructions.join("\n\n"));
        }
        if !req.tools.is_empty() {
            body["tools"] = Value::Array(
                req.tools
                    .iter()
                    .map(|t| {
                        json!({
                            "type": "function",
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters,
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
                "input",
                "instructions",
                "tools",
                "stream",
                "max_tokens",
                "max_output_tokens",
                "messages",
                "system",
                "stream_options",
                "tool_choice",
            ],
        );

        Ok(UpstreamRequest {
            url: openai_responses_url(base_url),
            headers: vec![
                ("Authorization".into(), format!("Bearer {api_key}")),
                ("Content-Type".into(), "application/json".into()),
            ],
            body: serde_json::to_vec(&body)?,
        })
    }

    fn decode_response(&self, body: &[u8], model: &str) -> AppResult<ResponseIr> {
        // 非流式 Responses JSON → 先当“假 inbound 响应”不够；直接抽 output 文本/工具。
        let value: Value = serde_json::from_slice(body)?;
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        if let Some(output) = value.get("output").and_then(|v| v.as_array()) {
            for item in output {
                match item.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                    "message" => {
                        if let Some(content) = item.get("content").and_then(|v| v.as_array()) {
                            for part in content {
                                if part.get("type").and_then(|v| v.as_str()) == Some("output_text")
                                {
                                    if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                                        text.push_str(t);
                                    }
                                }
                            }
                        }
                    }
                    "function_call" => {
                        tool_calls.push(crate::gateway::adapter::ir::ToolCallIr {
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
                        });
                    }
                    _ => {}
                }
            }
        }
        let usage = value.get("usage");
        let finish_reason = if tool_calls.is_empty() {
            crate::gateway::adapter::ir::FinishReason::Stop
        } else {
            crate::gateway::adapter::ir::FinishReason::ToolCalls
        };
        Ok(ResponseIr {
            id: value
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
            finish_reason,
            usage: crate::gateway::adapter::ir::UsageIr {
                input_tokens: usage
                    .and_then(|u| u.get("input_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
                output_tokens: usage
                    .and_then(|u| u.get("output_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
            },
        })
    }

    fn new_stream_decoder(&self, model: &str) -> Box<dyn StreamDecoder> {
        Box::new(ResponsesStreamDecoder::new(model.to_string()))
    }
}

fn content_to_responses_input(content: &ContentIr) -> Value {
    match content {
        ContentIr::Null => Value::Array(vec![]),
        ContentIr::Text(s) => Value::Array(vec![json!({"type": "input_text", "text": s})]),
        ContentIr::Parts(parts) => Value::Array(
            parts
                .iter()
                .filter_map(|p| match p {
                    crate::gateway::adapter::ir::ContentPart::Text(t) => {
                        Some(json!({"type": "input_text", "text": t}))
                    }
                    crate::gateway::adapter::ir::ContentPart::ImageUrl(url) => Some(json!({
                        "type": "input_image",
                        "image_url": url,
                    })),
                })
                .collect(),
        ),
    }
}

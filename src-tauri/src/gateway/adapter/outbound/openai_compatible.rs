use serde_json::{json, Value};

use crate::error::AppResult;
use crate::gateway::adapter::inbound::chat::response_ir_from_openai;
use crate::gateway::adapter::ir::{
    ContentIr, RequestIr, ResponseIr, Role, UpstreamRequest,
};
use crate::gateway::adapter::stream::OpenAiStreamDecoder;
use crate::gateway::adapter::{
    apply_extras, content_to_openai_value, openai_tool_calls_value, OutboundAdapter, StreamDecoder,
};

pub struct OpenAiCompatibleOutbound;

impl OutboundAdapter for OpenAiCompatibleOutbound {
    fn encode_request(
        &self,
        req: &RequestIr,
        base_url: &str,
        api_key: &str,
    ) -> AppResult<UpstreamRequest> {
        let mut messages = Vec::new();
        for msg in &req.messages {
            match msg.role {
                // OpenAI 兼容上游：Instruction → messages[].role = system
                Role::Instruction => {
                    let text = msg.content.as_text();
                    if !text.is_empty() {
                        messages.push(json!({"role": "system", "content": text}));
                    }
                }
                Role::User => {
                    messages.push(json!({
                        "role": "user",
                        "content": content_to_openai_value(&msg.content),
                    }));
                }
                Role::Assistant => {
                    let mut m = json!({
                        "role": "assistant",
                        "content": match &msg.content {
                            ContentIr::Null => Value::Null,
                            other => content_to_openai_value(other),
                        },
                    });
                    if !msg.tool_calls.is_empty() {
                        m["tool_calls"] = openai_tool_calls_value(&msg.tool_calls);
                    }
                    messages.push(m);
                }
                Role::Tool => {
                    messages.push(json!({
                        "role": "tool",
                        "tool_call_id": msg.tool_call_id.clone().unwrap_or_default(),
                        "content": msg.content.as_text(),
                    }));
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

        if !req.tools.is_empty() {
            body["tools"] = Value::Array(
                req.tools
                    .iter()
                    .map(|t| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": t.name,
                                "description": t.description,
                                "parameters": t.parameters,
                            }
                        })
                    })
                    .collect(),
            );
            body["tool_choice"] = json!("auto");
        }

        if req.stream {
            body["stream_options"] = json!({ "include_usage": true });
        }

        apply_extras(
            &mut body,
            &req.extras,
            &[
                "model",
                "messages",
                "tools",
                "tool_choice",
                "stream",
                "max_tokens",
                "max_completion_tokens",
                "stream_options",
                "input",
                "instructions",
                "max_output_tokens",
                "system",
            ],
        );

        Ok(UpstreamRequest {
            url: format!("{}/chat/completions", normalize_base(base_url)),
            headers: vec![
                (
                    "Authorization".into(),
                    format!("Bearer {api_key}"),
                ),
                ("Content-Type".into(), "application/json".into()),
            ],
            body: serde_json::to_vec(&body)?,
        })
    }

    fn decode_response(&self, body: &[u8], model: &str) -> AppResult<ResponseIr> {
        response_ir_from_openai(body, model)
    }

    fn new_stream_decoder(&self, model: &str) -> Box<dyn StreamDecoder> {
        Box::new(OpenAiStreamDecoder::new(model.to_string()))
    }
}

fn normalize_base(base_url: &str) -> String {
    base_url.trim_end_matches('/').to_string()
}

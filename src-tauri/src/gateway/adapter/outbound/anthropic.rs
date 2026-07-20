use serde_json::{json, Value};

use crate::error::AppResult;
use crate::gateway::adapter::inbound::anthropic::response_ir_from_anthropic;
use crate::gateway::adapter::ir::{RequestIr, ResponseIr, Role, UpstreamRequest};
use crate::gateway::adapter::stream::AnthropicStreamDecoder;
use crate::gateway::adapter::{
    apply_extras, content_to_anthropic_value, OutboundAdapter, StreamDecoder,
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
                    messages.push(json!({
                        "role": "user",
                        "content": [{
                            "type": "tool_result",
                            "tool_use_id": msg.tool_call_id.clone().unwrap_or_default(),
                            "content": msg.content.as_text(),
                        }]
                    }));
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
                    messages.push(json!({
                        "role": "user",
                        "content": content_to_anthropic_value(&msg.content),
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

        apply_extras(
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
            url: format!("{}/messages", normalize_anthropic_base(base_url)),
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

fn normalize_anthropic_base(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1")
    }
}

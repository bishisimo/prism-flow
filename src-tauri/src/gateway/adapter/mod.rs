use serde_json::{json, Map, Value};

use crate::error::AppResult;
use crate::models::ProviderProtocol;

pub mod dsml;
pub mod inbound;
pub mod ir;
pub mod outbound;
pub mod pipeline;
pub mod sse;
pub mod stream;
pub mod url;

#[cfg(test)]
mod tests;

pub use ir::{
    ClientShape, ContentIr, ContentPart, FinishReason, RequestIr, ResponseIr, StreamEvent,
    ToolCallIr, UpstreamRequest,
};

pub trait InboundAdapter: Send + Sync {
    fn shape(&self) -> ClientShape;
    fn decode_request(&self, body: &Value) -> AppResult<RequestIr>;
    fn encode_response(&self, resp: &ResponseIr) -> AppResult<Vec<u8>>;
    fn new_stream_encoder(&self, model: &str) -> Box<dyn StreamEncoder>;
}

pub trait OutboundAdapter: Send + Sync {
    fn encode_request(
        &self,
        req: &RequestIr,
        base_url: &str,
        api_key: &str,
    ) -> AppResult<UpstreamRequest>;
    fn decode_response(&self, body: &[u8], model: &str) -> AppResult<ResponseIr>;
    fn new_stream_decoder(&self, model: &str) -> Box<dyn StreamDecoder>;
}

pub trait StreamDecoder: Send {
    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<StreamEvent>;
    fn drain_finish(&mut self) -> Vec<StreamEvent>;
}

pub trait StreamEncoder: Send {
    fn encode(&mut self, event: &StreamEvent) -> Vec<String>;
    fn drain_finish(&mut self) -> Vec<String>;
}

pub fn inbound_for_shape(shape: ClientShape) -> Box<dyn InboundAdapter> {
    match shape {
        ClientShape::ChatCompletions => Box::new(inbound::chat::ChatInbound),
        ClientShape::Responses => Box::new(inbound::responses::ResponsesInbound),
        ClientShape::AnthropicMessages => Box::new(inbound::anthropic::AnthropicInbound),
    }
}

pub fn outbound_for_protocol(protocol: &ProviderProtocol) -> Box<dyn OutboundAdapter> {
    match protocol {
        ProviderProtocol::OpenAiCompatible => {
            Box::new(outbound::openai_compatible::OpenAiCompatibleOutbound)
        }
        ProviderProtocol::OpenAiResponses => {
            Box::new(outbound::openai_responses::OpenAiResponsesOutbound)
        }
        ProviderProtocol::AnthropicCompatible => Box::new(outbound::anthropic::AnthropicOutbound),
    }
}

/// 同协议透传：入站形状与上游协议匹配时可跳过 IR 编解码，只改 model / stream / Chat developer 角色。
pub fn same_protocol_passthrough(shape: ClientShape, protocol: &ProviderProtocol) -> bool {
    matches!(
        (shape, protocol),
        (
            ClientShape::ChatCompletions,
            ProviderProtocol::OpenAiCompatible
        ) | (ClientShape::Responses, ProviderProtocol::OpenAiResponses)
            | (
                ClientShape::AnthropicMessages,
                ProviderProtocol::AnthropicCompatible
            )
    )
}

pub(crate) fn content_from_value(content: Option<&Value>) -> ContentIr {
    match content {
        None | Some(Value::Null) => ContentIr::Null,
        Some(Value::String(s)) => ContentIr::Text(s.clone()),
        Some(Value::Array(parts)) => {
            let mapped: Vec<ContentPart> = parts
                .iter()
                .filter_map(|p| {
                    let kind = p.get("type").and_then(|v| v.as_str()).unwrap_or("text");
                    match kind {
                        "text" | "input_text" | "output_text" => {
                            let text = p.get("text").and_then(|v| v.as_str()).unwrap_or("");
                            Some(ContentPart::Text(text.to_string()))
                        }
                        "image_url" => {
                            let url = p
                                .get("image_url")
                                .and_then(|v| v.get("url").or(Some(v)))
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            Some(ContentPart::ImageUrl(url.to_string()))
                        }
                        "input_image" => {
                            let url = p
                                .get("image_url")
                                .and_then(|v| {
                                    v.as_str().or_else(|| v.get("url").and_then(|u| u.as_str()))
                                })
                                .unwrap_or("");
                            Some(ContentPart::ImageUrl(url.to_string()))
                        }
                        "image" => {
                            let url = p
                                .pointer("/source/url")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            Some(ContentPart::ImageUrl(url.to_string()))
                        }
                        _ => p
                            .get("text")
                            .and_then(|v| v.as_str())
                            .map(|t| ContentPart::Text(t.to_string())),
                    }
                })
                .collect();
            if mapped.is_empty() {
                ContentIr::Text(String::new())
            } else if mapped.len() == 1 {
                match &mapped[0] {
                    ContentPart::Text(t) => ContentIr::Text(t.clone()),
                    ContentPart::ImageUrl(_) => ContentIr::Parts(mapped),
                }
            } else {
                ContentIr::Parts(mapped)
            }
        }
        Some(other) => ContentIr::Text(other.to_string()),
    }
}

pub(crate) fn content_to_openai_value(content: &ContentIr) -> Value {
    match content {
        ContentIr::Null => Value::Null,
        ContentIr::Text(s) => Value::String(s.clone()),
        ContentIr::Parts(parts) => {
            let blocks: Vec<Value> = parts
                .iter()
                .map(|p| match p {
                    ContentPart::Text(t) => json!({"type": "text", "text": t}),
                    ContentPart::ImageUrl(url) => {
                        json!({"type": "image_url", "image_url": {"url": url}})
                    }
                })
                .collect();
            Value::Array(blocks)
        }
    }
}

pub(crate) fn content_to_anthropic_value(content: &ContentIr) -> Value {
    match content {
        ContentIr::Null => Value::String(String::new()),
        ContentIr::Text(s) => Value::String(s.clone()),
        ContentIr::Parts(parts) => {
            let blocks: Vec<Value> = parts
                .iter()
                .map(|p| match p {
                    ContentPart::Text(t) => json!({"type": "text", "text": t}),
                    ContentPart::ImageUrl(url) => json!({
                        "type": "image",
                        "source": {"type": "url", "url": url}
                    }),
                })
                .collect();
            Value::Array(blocks)
        }
    }
}

pub(crate) fn collect_extras(body: &Value, skip: &[&str]) -> Map<String, Value> {
    let mut extras = Map::new();
    if let Some(obj) = body.as_object() {
        for (k, v) in obj {
            if !skip.contains(&k.as_str()) {
                extras.insert(k.clone(), v.clone());
            }
        }
    }
    extras
}

pub(crate) fn apply_extras(target: &mut Value, extras: &Map<String, Value>, skip: &[&str]) {
    if let Some(obj) = target.as_object_mut() {
        for (k, v) in extras {
            if !skip.contains(&k.as_str()) && !obj.contains_key(k) {
                obj.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Responses API 专用字段：转发到 Chat Completions / Anthropic Messages 前必须剥离。
const RESPONSES_ONLY_EXTRAS: &[&str] = &[
    "previous_response_id",
    "store",
    "reasoning",
    "text",
    "include",
    "prompt_cache_key",
    "truncation",
    "parallel_tool_calls",
    "max_tool_calls",
    "service_tier",
    "background",
    "prompt",
    "conversation",
    "safety_identifier",
    "top_logprobs",
    "metadata",
    "prompt_cache_retention",
    "reasoning_effort",
    "verbosity",
];

/// 将客户端 extras 合并进上游 body，并跳过协议无关或已显式处理的字段。
pub(crate) fn apply_upstream_extras(
    target: &mut Value,
    extras: &Map<String, Value>,
    protocol_skip: &[&str],
) {
    let mut skip = protocol_skip.to_vec();
    skip.extend_from_slice(RESPONSES_ONLY_EXTRAS);
    apply_extras(target, extras, &skip);
}

pub(crate) fn finish_to_openai(reason: &FinishReason) -> Value {
    match reason {
        FinishReason::Stop => Value::String("stop".into()),
        FinishReason::Length => Value::String("length".into()),
        FinishReason::ToolCalls => Value::String("tool_calls".into()),
        FinishReason::Other(s) => Value::String(s.clone()),
    }
}

pub(crate) fn finish_from_openai(reason: Option<&str>) -> FinishReason {
    match reason {
        Some("tool_calls") => FinishReason::ToolCalls,
        Some("length") => FinishReason::Length,
        Some("stop") | None => FinishReason::Stop,
        Some(other) => FinishReason::Other(other.to_string()),
    }
}

pub(crate) fn finish_to_anthropic(reason: &FinishReason) -> &'static str {
    match reason {
        FinishReason::ToolCalls => "tool_use",
        FinishReason::Length => "max_tokens",
        FinishReason::Stop | FinishReason::Other(_) => "end_turn",
    }
}

pub(crate) fn finish_from_anthropic(reason: Option<&str>) -> FinishReason {
    match reason {
        Some("tool_use") => FinishReason::ToolCalls,
        Some("max_tokens") => FinishReason::Length,
        Some("end_turn") | None => FinishReason::Stop,
        Some(other) => FinishReason::Other(other.to_string()),
    }
}

pub(crate) fn tool_calls_from_openai(message: &Value) -> Vec<ToolCallIr> {
    message
        .get("tool_calls")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|tc| {
                    let func = tc.get("function")?;
                    Some(ToolCallIr {
                        id: tc
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        name: func
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        arguments: func
                            .get("arguments")
                            .and_then(|v| v.as_str())
                            .unwrap_or("{}")
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn openai_tool_calls_value(tool_calls: &[ToolCallIr]) -> Value {
    Value::Array(
        tool_calls
            .iter()
            .map(|tc| {
                json!({
                    "id": tc.id,
                    "type": "function",
                    "function": {
                        "name": tc.name,
                        "arguments": tc.arguments,
                    }
                })
            })
            .collect(),
    )
}

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};

/// OpenAI Chat Completions JSON 响应 → Anthropic Messages JSON 响应。
pub fn openai_to_anthropic_response(body: &[u8], model: &str) -> AppResult<Vec<u8>> {
    let parsed: Value = serde_json::from_slice(body)?;
    let choice = parsed
        .get("choices")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| AppError::Message("OpenAI response missing choices".into()))?;

    let message = choice.get("message").cloned().unwrap_or(json!({}));
    let mut content_blocks = Vec::new();

    if let Some(text) = message.get("content").and_then(|v| v.as_str()) {
        if !text.is_empty() {
            content_blocks.push(json!({"type": "text", "text": text}));
        }
    }

    if let Some(tool_calls) = message.get("tool_calls").and_then(|v| v.as_array()) {
        for tc in tool_calls {
            if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                let func = tc.get("function").cloned().unwrap_or(json!({}));
                let name = func.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args_str = func.get("arguments").and_then(|v| v.as_str()).unwrap_or("{}");
                let input: Value = serde_json::from_str(args_str).unwrap_or(json!({}));
                content_blocks.push(json!({
                    "type": "tool_use",
                    "id": id,
                    "name": name,
                    "input": input,
                }));
            }
        }
    }

    if content_blocks.is_empty() {
        content_blocks.push(json!({"type": "text", "text": ""}));
    }

    let finish = choice.get("finish_reason").and_then(|v| v.as_str()).unwrap_or("end_turn");
    let stop_reason = map_openai_finish_to_anthropic(finish);

    let usage = parsed.get("usage").cloned().unwrap_or(json!({}));
    let input_tokens = usage.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
    let output_tokens = usage.get("completion_tokens").and_then(|v| v.as_u64()).unwrap_or(0);

    let message_id = parsed
        .get("id")
        .and_then(|v| v.as_str())
        .map(|id| format!("msg_{}", id.trim_start_matches("chatcmpl-")))
        .unwrap_or_else(|| format!("msg_{}", uuid::Uuid::new_v4()));

    let anthropic = json!({
        "id": message_id,
        "type": "message",
        "role": "assistant",
        "model": model,
        "content": content_blocks,
        "stop_reason": stop_reason,
        "stop_sequence": null,
        "usage": {
            "input_tokens": input_tokens,
            "output_tokens": output_tokens,
        }
    });

    Ok(serde_json::to_vec(&anthropic)?)
}

/// Anthropic Messages JSON 响应 → OpenAI Chat Completions JSON 响应。
pub fn anthropic_to_openai_response(body: &[u8], model: &str) -> AppResult<Vec<u8>> {
    let parsed: Value = serde_json::from_slice(body)?;

    let mut text = String::new();
    let mut tool_calls = Vec::new();

    if let Some(blocks) = parsed.get("content").and_then(|v| v.as_array()) {
        for block in blocks {
            match block.get("type").and_then(|v| v.as_str()) {
                Some("text") => {
                    if let Some(t) = block.get("text").and_then(|v| v.as_str()) {
                        text.push_str(t);
                    }
                }
                Some("tool_use") => {
                    tool_calls.push(json!({
                        "id": block.get("id").cloned().unwrap_or(Value::String("".into())),
                        "type": "function",
                        "function": {
                            "name": block.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                            "arguments": serde_json::to_string(
                                &block.get("input").cloned().unwrap_or(json!({}))
                            ).unwrap_or_else(|_| "{}".into()),
                        }
                    }));
                }
                _ => {}
            }
        }
    }

    let stop = parsed
        .get("stop_reason")
        .and_then(|v| v.as_str())
        .unwrap_or("end_turn");
    let finish_reason = map_anthropic_stop_to_openai(stop);

    let usage = parsed.get("usage").cloned().unwrap_or(json!({}));
    let mut message = json!({
        "role": "assistant",
        "content": if text.is_empty() { Value::Null } else { Value::String(text) },
    });
    if !tool_calls.is_empty() {
        message["tool_calls"] = Value::Array(tool_calls);
    }

    let openai = json!({
        "id": format!("chatcmpl-{}", uuid::Uuid::new_v4()),
        "object": "chat.completion",
        "created": chrono::Utc::now().timestamp(),
        "model": model,
        "choices": [{
            "index": 0,
            "message": message,
            "finish_reason": finish_reason,
        }],
        "usage": {
            "prompt_tokens": usage.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
            "completion_tokens": usage.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
            "total_tokens": usage.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0)
                + usage.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
        }
    });

    Ok(serde_json::to_vec(&openai)?)
}

pub fn json_response(status: StatusCode, body: Vec<u8>) -> Result<Response, AppError> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    Ok(Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .map_err(|e| AppError::Gateway(e.to_string()))?)
}

fn map_openai_finish_to_anthropic(reason: &str) -> &'static str {
    match reason {
        "tool_calls" => "tool_use",
        "length" => "max_tokens",
        "stop" => "end_turn",
        _ => "end_turn",
    }
}

fn map_anthropic_stop_to_openai(reason: &str) -> Value {
    match reason {
        "tool_use" => Value::String("tool_calls".into()),
        "max_tokens" => Value::String("length".into()),
        "end_turn" => Value::String("stop".into()),
        _ => Value::Null,
    }
}

use serde_json::{json, Value};

use crate::error::{AppError, AppResult};

/// OpenAI Chat Completions JSON → Responses API JSON。
pub fn chat_completions_to_responses(body: &[u8], model: &str) -> AppResult<Vec<u8>> {
    let parsed: Value = serde_json::from_slice(body)?;
    let choice = parsed
        .get("choices")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| AppError::Message("OpenAI response missing choices".into()))?;

    let message = choice.get("message").cloned().unwrap_or(json!({}));
    let mut output = Vec::new();

    if let Some(text) = message.get("content").and_then(|v| v.as_str()) {
        if !text.is_empty() {
            output.push(json!({
                "type": "message",
                "id": format!("msg_{}", uuid::Uuid::new_v4()),
                "role": "assistant",
                "status": "completed",
                "content": [{"type": "output_text", "text": text}],
            }));
        }
    }

    if let Some(tool_calls) = message.get("tool_calls").and_then(|v| v.as_array()) {
        for tc in tool_calls {
            let call_id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let func = tc.get("function").cloned().unwrap_or(json!({}));
            output.push(json!({
                "type": "function_call",
                "id": format!("fc_{call_id}"),
                "call_id": call_id,
                "name": func.get("name").cloned().unwrap_or(Value::String(String::new())),
                "arguments": func.get("arguments").cloned().unwrap_or(Value::String("{}".into())),
                "status": "completed",
            }));
        }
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

    let usage = parsed.get("usage").cloned().unwrap_or(json!({}));
    let response_id = format!(
        "resp_{}",
        parsed
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("prismflow")
            .trim_start_matches("chatcmpl-")
    );

    let responses = json!({
        "id": response_id,
        "object": "response",
        "created_at": chrono::Utc::now().timestamp(),
        "status": "completed",
        "model": model,
        "output": output,
        "usage": {
            "input_tokens": usage.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
            "output_tokens": usage.get("completion_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
            "total_tokens": usage.get("total_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
        }
    });

    Ok(serde_json::to_vec(&responses)?)
}

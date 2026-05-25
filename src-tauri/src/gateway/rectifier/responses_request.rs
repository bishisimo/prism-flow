use serde_json::{json, Value};

use crate::error::AppResult;

/// Responses API 请求 → OpenAI Chat Completions 请求体。
pub fn responses_to_chat_completions(body: &Value, model: &str, stream: bool) -> AppResult<Vec<u8>> {
    let max_tokens = body
        .get("max_output_tokens")
        .or_else(|| body.get("max_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(4096);

    let mut messages = Vec::new();

    if let Some(instructions) = body.get("instructions") {
        let text = value_as_text(instructions);
        if !text.is_empty() {
            messages.push(json!({"role": "system", "content": text}));
        }
    }

    convert_responses_input(body.get("input"), &mut messages)?;

    let mut request = json!({
        "model": model,
        "max_tokens": max_tokens,
        "messages": messages,
        "stream": stream,
    });

    if let Some(tools) = body.get("tools") {
        request["tools"] = convert_responses_tools(tools);
        request["tool_choice"] = json!("auto");
    }

    if stream {
        request["stream_options"] = json!({ "include_usage": true });
    }

    Ok(serde_json::to_vec(&request)?)
}

fn convert_responses_input(input: Option<&Value>, messages: &mut Vec<Value>) -> AppResult<()> {
    match input {
        None => {}
        Some(Value::String(text)) => {
            messages.push(json!({"role": "user", "content": text}));
        }
        Some(Value::Array(items)) => {
            for item in items {
                let item_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("message");
                match item_type {
                    "message" => {
                        let role = item.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                        let content = item.get("content").cloned().unwrap_or(Value::String(String::new()));
                        messages.push(json!({"role": role, "content": content}));
                    }
                    "function_call" => {
                        let call_id = item.get("call_id").and_then(|v| v.as_str()).unwrap_or("");
                        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                        let arguments = item
                            .get("arguments")
                            .and_then(|v| v.as_str())
                            .unwrap_or("{}");
                        messages.push(json!({
                            "role": "assistant",
                            "content": null,
                            "tool_calls": [{
                                "id": call_id,
                                "type": "function",
                                "function": {"name": name, "arguments": arguments}
                            }]
                        }));
                    }
                    "function_call_output" => {
                        let call_id = item.get("call_id").and_then(|v| v.as_str()).unwrap_or("");
                        let output = item
                            .get("output")
                            .map(value_as_text)
                            .unwrap_or_default();
                        messages.push(json!({
                            "role": "tool",
                            "tool_call_id": call_id,
                            "content": output,
                        }));
                    }
                    _ => {}
                }
            }
        }
        Some(other) => {
            messages.push(json!({"role": "user", "content": value_as_text(other)}));
        }
    }
    Ok(())
}

fn convert_responses_tools(tools: &Value) -> Value {
    if let Some(arr) = tools.as_array() {
        let converted: Vec<Value> = arr
            .iter()
            .filter_map(|tool| {
                let tool_type = tool.get("type").and_then(|v| v.as_str()).unwrap_or("function");
                if tool_type == "function" {
                    if let Some(func) = tool.get("function") {
                        return Some(json!({
                            "type": "function",
                            "function": func,
                        }));
                    }
                    let name = tool.get("name").and_then(|v| v.as_str())?;
                    return Some(json!({
                        "type": "function",
                        "function": {
                            "name": name,
                            "description": tool.get("description").cloned().unwrap_or(Value::String(String::new())),
                            "parameters": tool.get("parameters").cloned().unwrap_or(json!({"type": "object", "properties": {}})),
                        }
                    }));
                }
                None
            })
            .collect();
        return Value::Array(converted);
    }
    Value::Array(vec![])
}

fn value_as_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| {
                if p.get("type").and_then(|v| v.as_str()) == Some("text") {
                    p.get("text").and_then(|v| v.as_str())
                } else {
                    p.as_str()
                }
            })
            .collect::<Vec<_>>()
            .join(""),
        other => other.to_string(),
    }
}

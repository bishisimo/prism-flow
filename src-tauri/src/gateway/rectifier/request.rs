use serde_json::{json, Value};

use crate::error::AppResult;

/// Anthropic Messages 请求 → OpenAI Chat Completions 请求体。
pub fn anthropic_to_openai_request(body: &Value, model: &str, stream: bool) -> AppResult<Vec<u8>> {
    let max_tokens = body.get("max_tokens").and_then(|v| v.as_u64()).unwrap_or(4096);
    let mut messages = Vec::new();

    if let Some(system) = body.get("system") {
        let text = system_as_text(system);
        if !text.is_empty() {
            messages.push(json!({"role": "system", "content": text}));
        }
    }

    if let Some(items) = body.get("messages").and_then(|v| v.as_array()) {
        for item in items {
            convert_anthropic_message(item, &mut messages);
        }
    }

    let mut request = json!({
        "model": model,
        "max_tokens": max_tokens,
        "messages": messages,
        "stream": stream,
    });

    if let Some(tools) = body.get("tools") {
        request["tools"] = convert_anthropic_tools(tools);
        request["tool_choice"] = json!("auto");
    }

    if stream {
        request["stream_options"] = json!({ "include_usage": true });
    }

    Ok(serde_json::to_vec(&request)?)
}

/// OpenAI Chat Completions 请求 → Anthropic Messages 请求体。
pub fn openai_to_anthropic_request(body: &Value, model: &str, stream: bool) -> AppResult<Vec<u8>> {
    let max_tokens = body
        .get("max_tokens")
        .or_else(|| body.get("max_completion_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(4096);

    let mut system_parts = Vec::new();
    let mut messages = Vec::new();

    if let Some(items) = body.get("messages").and_then(|v| v.as_array()) {
        for item in items {
            let role = item.get("role").and_then(|v| v.as_str()).unwrap_or("user");
            match role {
                "system" => {
                    if let Some(text) = message_content_as_str(item.get("content")) {
                        if !text.is_empty() {
                            system_parts.push(text);
                        }
                    }
                }
                "tool" => {
                    let tool_call_id = item
                        .get("tool_call_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let content = message_content_as_str(item.get("content")).unwrap_or_default();
                    messages.push(json!({
                        "role": "user",
                        "content": [{
                            "type": "tool_result",
                            "tool_use_id": tool_call_id,
                            "content": content,
                        }]
                    }));
                }
                "assistant" => {
                    let mut blocks = Vec::new();
                    if let Some(text) = message_content_as_str(item.get("content")) {
                        if !text.is_empty() {
                            blocks.push(json!({"type": "text", "text": text}));
                        }
                    }
                    if let Some(tool_calls) = item.get("tool_calls").and_then(|v| v.as_array()) {
                        for tc in tool_calls {
                            if let Some(converted) = convert_openai_tool_call_to_anthropic(tc) {
                                blocks.push(converted);
                            }
                        }
                    }
                    if blocks.is_empty() {
                        blocks.push(json!({"type": "text", "text": ""}));
                    }
                    messages.push(json!({"role": "assistant", "content": blocks}));
                }
                _ => {
                    let content = openai_user_content_to_anthropic(item.get("content"));
                    messages.push(json!({"role": role, "content": content}));
                }
            }
        }
    }

    let mut request = json!({
        "model": model,
        "max_tokens": max_tokens,
        "messages": messages,
        "stream": stream,
    });

    if !system_parts.is_empty() {
        request["system"] = Value::String(system_parts.join("\n\n"));
    }

    if let Some(tools) = body.get("tools") {
        request["tools"] = convert_openai_tools(tools);
    }

    Ok(serde_json::to_vec(&request)?)
}

fn convert_anthropic_message(item: &Value, out: &mut Vec<Value>) {
    let role = item.get("role").and_then(|v| v.as_str()).unwrap_or("user");

    if role == "user" {
        if let Some(blocks) = item.get("content").and_then(|v| v.as_array()) {
            let has_tool_result = blocks
                .iter()
                .any(|b| b.get("type").and_then(|v| v.as_str()) == Some("tool_result"));

            if has_tool_result {
                for block in blocks {
                    if block.get("type").and_then(|v| v.as_str()) == Some("tool_result") {
                        out.push(json!({
                            "role": "tool",
                            "tool_call_id": block.get("tool_use_id").and_then(|v| v.as_str()).unwrap_or(""),
                            "content": block.get("content").map(content_to_string).unwrap_or_default(),
                        }));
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
                        tool_calls.push(json!({
                            "id": block.get("id").and_then(|v| v.as_str()).unwrap_or(""),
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

            let mut msg = json!({
                "role": "assistant",
                "content": text_parts.join(""),
            });
            if !tool_calls.is_empty() {
                msg["tool_calls"] = Value::Array(tool_calls);
            }
            out.push(msg);
            return;
        }
    }

    let content = extract_anthropic_content(item.get("content"));
    out.push(json!({"role": role, "content": content}));
}

fn convert_openai_tool_call_to_anthropic(tc: &Value) -> Option<Value> {
    let func = tc.get("function")?;
    let name = func.get("name")?.as_str()?;
    let args_str = func.get("arguments").and_then(|v| v.as_str()).unwrap_or("{}");
    let input: Value = serde_json::from_str(args_str).unwrap_or(json!({}));
    Some(json!({
        "type": "tool_use",
        "id": tc.get("id").and_then(|v| v.as_str()).unwrap_or(""),
        "name": name,
        "input": input,
    }))
}

fn convert_anthropic_tools(tools: &Value) -> Value {
    if let Some(arr) = tools.as_array() {
        let converted: Vec<Value> = arr
            .iter()
            .filter_map(|tool| {
                let name = tool.get("name")?.as_str()?;
                Some(json!({
                    "type": "function",
                    "function": {
                        "name": name,
                        "description": tool.get("description").cloned().unwrap_or(Value::String(String::new())),
                        "parameters": tool.get("input_schema").cloned().unwrap_or(json!({"type": "object", "properties": {}})),
                    }
                }))
            })
            .collect();
        return Value::Array(converted);
    }
    tools.clone()
}

fn convert_openai_tools(tools: &Value) -> Value {
    if let Some(arr) = tools.as_array() {
        let converted: Vec<Value> = arr
            .iter()
            .filter_map(|tool| {
                let func = tool.get("function")?;
                let name = func.get("name")?.as_str()?;
                Some(json!({
                    "name": name,
                    "description": func.get("description").cloned().unwrap_or(Value::String(String::new())),
                    "input_schema": func.get("parameters").cloned().unwrap_or(json!({"type": "object", "properties": {}})),
                }))
            })
            .collect();
        return Value::Array(converted);
    }
    Value::Array(vec![])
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

fn extract_anthropic_content(content: Option<&Value>) -> Value {
    match content {
        Some(Value::String(text)) => Value::String(text.clone()),
        Some(Value::Array(blocks)) => {
            let text = blocks
                .iter()
                .filter_map(|block| {
                    if block.get("type").and_then(|v| v.as_str()) == Some("text") {
                        block.get("text").and_then(|v| v.as_str())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            Value::String(text)
        }
        _ => Value::String(String::new()),
    }
}

fn message_content_as_str(content: Option<&Value>) -> Option<String> {
    match content {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Array(parts)) => {
            let text = parts
                .iter()
                .filter_map(|p| {
                    if p.get("type").and_then(|v| v.as_str()) == Some("text") {
                        p.get("text").and_then(|v| v.as_str())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("");
            Some(text)
        }
        _ => None,
    }
}

fn openai_user_content_to_anthropic(content: Option<&Value>) -> Value {
    match content {
        Some(Value::String(s)) => Value::String(s.clone()),
        Some(Value::Array(parts)) => {
            let blocks: Vec<Value> = parts
                .iter()
                .map(|p| {
                    let kind = p.get("type").and_then(|v| v.as_str()).unwrap_or("text");
                    match kind {
                        "text" => json!({
                            "type": "text",
                            "text": p.get("text").and_then(|v| v.as_str()).unwrap_or(""),
                        }),
                        "image_url" => json!({
                            "type": "image",
                            "source": {
                                "type": "url",
                                "url": p.get("image_url")
                                    .and_then(|v| v.get("url"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or(""),
                            }
                        }),
                        _ => json!({"type": "text", "text": ""}),
                    }
                })
                .collect();
            Value::Array(blocks)
        }
        _ => Value::String(String::new()),
    }
}

fn content_to_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

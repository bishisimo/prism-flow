use serde_json::{json, Value};
use uuid::Uuid;

use super::sse::{format_openai_data, format_openai_done, SseBuffer, SseDataLine};

/// 将 Anthropic Messages SSE 流转换为 OpenAI Chat Completions SSE 流。
pub struct AnthropicToOpenAiStream {
    model: String,
    completion_id: String,
    sse_buffer: SseBuffer,
    started: bool,
    text_emitted: bool,
    tool_index_map: std::collections::HashMap<u32, u32>,
    openai_tool_index: u32,
    finished: bool,
    stop_reason: Option<String>,
}

impl AnthropicToOpenAiStream {
    pub fn new(model: String) -> Self {
        Self {
            model,
            completion_id: format!("chatcmpl-{}", Uuid::new_v4()),
            sse_buffer: SseBuffer::default(),
            started: false,
            text_emitted: false,
            tool_index_map: std::collections::HashMap::new(),
            openai_tool_index: 0,
            finished: false,
            stop_reason: None,
        }
    }

    pub fn push_chunk(&mut self, chunk: &[u8]) -> Vec<String> {
        let lines = self.sse_buffer.push(chunk);
        let mut out = Vec::new();
        for line in lines {
            out.extend(self.process_line(line));
        }
        out
    }

    pub fn drain_finish(&mut self) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        self.finished = true;
        self.emit_terminal()
    }

    pub fn finish(&mut self) -> Vec<String> {
        let lines = self.sse_buffer.finish();
        let mut out = Vec::new();
        for line in lines {
            out.extend(self.process_line(line));
        }
        out.extend(self.drain_finish());
        out
    }

    fn process_line(&mut self, line: SseDataLine) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }

        match line {
            SseDataLine::Done => {
                self.finished = true;
                return self.emit_terminal();
            }
            SseDataLine::Json(payload) => {
                let Ok(value) = serde_json::from_str::<Value>(&payload) else {
                    return Vec::new();
                };
                return self.process_anthropic_event(&value);
            }
            _ => Vec::new(),
        }
    }

    fn process_anthropic_event(&mut self, event: &Value) -> Vec<String> {
        let mut out = Vec::new();
        let event_type = event.get("type").and_then(|v| v.as_str()).unwrap_or("");

        match event_type {
            "message_start" => {
                if !self.started {
                    out.push(self.emit_openai_start());
                    self.started = true;
                }
            }
            "content_block_delta" => {
                if !self.started {
                    out.push(self.emit_openai_start());
                    self.started = true;
                }
                let index = event.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let delta = event.get("delta").cloned().unwrap_or(json!({}));
                let delta_type = delta.get("type").and_then(|v| v.as_str()).unwrap_or("");

                match delta_type {
                    "text_delta" => {
                        if let Some(text) = delta.get("text").and_then(|v| v.as_str()) {
                            if !text.is_empty() {
                                out.push(self.emit_content_delta(text));
                                self.text_emitted = true;
                            }
                        }
                    }
                    "input_json_delta" => {
                        let oai_index = *self.tool_index_map.entry(index).or_insert_with(|| {
                            let idx = self.openai_tool_index;
                            self.openai_tool_index += 1;
                            idx
                        });
                        let partial = delta
                            .get("partial_json")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        out.push(self.emit_tool_arguments_delta(oai_index, partial));
                    }
                    _ => {}
                }
            }
            "content_block_start" => {
                if !self.started {
                    out.push(self.emit_openai_start());
                    self.started = true;
                }
                let index = event.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                if let Some(block) = event.get("content_block") {
                    if block.get("type").and_then(|v| v.as_str()) == Some("tool_use") {
                        let oai_index = *self.tool_index_map.entry(index).or_insert_with(|| {
                            let idx = self.openai_tool_index;
                            self.openai_tool_index += 1;
                            idx
                        });
                        let id = block
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let name = block
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        out.push(self.emit_tool_start_delta(oai_index, id, name));
                    }
                }
            }
            "message_delta" => {
                if let Some(stop) = event
                    .get("delta")
                    .and_then(|d| d.get("stop_reason"))
                    .and_then(|v| v.as_str())
                {
                    self.stop_reason = Some(stop.to_string());
                }
            }
            "message_stop" => {
                self.finished = true;
                out.extend(self.emit_terminal());
            }
            "ping" => {}
            _ => {}
        }

        out
    }

    fn emit_openai_start(&self) -> String {
        format_openai_data(&json!({
            "id": self.completion_id,
            "object": "chat.completion.chunk",
            "created": chrono::Utc::now().timestamp(),
            "model": self.model,
            "choices": [{
                "index": 0,
                "delta": {"role": "assistant", "content": ""},
                "finish_reason": null,
            }]
        }))
    }

    fn emit_content_delta(&self, text: &str) -> String {
        format_openai_data(&json!({
            "id": self.completion_id,
            "object": "chat.completion.chunk",
            "created": chrono::Utc::now().timestamp(),
            "model": self.model,
            "choices": [{
                "index": 0,
                "delta": {"content": text},
                "finish_reason": null,
            }]
        }))
    }

    fn emit_tool_start_delta(&self, oai_index: u32, id: &str, name: &str) -> String {
        format_openai_data(&json!({
            "id": self.completion_id,
            "object": "chat.completion.chunk",
            "created": chrono::Utc::now().timestamp(),
            "model": self.model,
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": oai_index,
                        "id": id,
                        "type": "function",
                        "function": {"name": name, "arguments": ""}
                    }]
                },
                "finish_reason": null,
            }]
        }))
    }

    fn emit_tool_arguments_delta(&self, oai_index: u32, partial: &str) -> String {
        format_openai_data(&json!({
            "id": self.completion_id,
            "object": "chat.completion.chunk",
            "created": chrono::Utc::now().timestamp(),
            "model": self.model,
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": oai_index,
                        "function": {"arguments": partial}
                    }]
                },
                "finish_reason": null,
            }]
        }))
    }

    fn emit_terminal(&mut self) -> Vec<String> {
        if !self.started {
            return vec![format_openai_done()];
        }

        let finish = self
            .stop_reason
            .as_deref()
            .map(map_anthropic_stop_to_openai)
            .unwrap_or(Value::String("stop".into()));

        let mut out = vec![format_openai_data(&json!({
            "id": self.completion_id,
            "object": "chat.completion.chunk",
            "created": chrono::Utc::now().timestamp(),
            "model": self.model,
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": finish,
            }]
        }))];

        out.push(format_openai_done());
        out
    }
}

fn map_anthropic_stop_to_openai(reason: &str) -> Value {
    match reason {
        "tool_use" => Value::String("tool_calls".into()),
        "max_tokens" => Value::String("length".into()),
        "end_turn" => Value::String("stop".into()),
        _ => Value::String("stop".into()),
    }
}

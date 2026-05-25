use serde_json::{json, Value};
use uuid::Uuid;

use super::sse::{SseBuffer, SseDataLine};

/// OpenAI Chat Completions SSE → Responses API SSE。
pub struct ChatToResponsesStream {
    model: String,
    response_id: String,
    sse_buffer: SseBuffer,
    started: bool,
    message_item_id: String,
    output_index: u32,
    text_started: bool,
    tool_items: std::collections::HashMap<u32, ToolItemState>,
    finished: bool,
    input_tokens: u64,
    output_tokens: u64,
}

struct ToolItemState {
    item_id: String,
    call_id: String,
    name: String,
    output_index: u32,
    started: bool,
}

impl ChatToResponsesStream {
    pub fn new(model: String) -> Self {
        Self {
            model,
            response_id: format!("resp_{}", Uuid::new_v4()),
            sse_buffer: SseBuffer::default(),
            started: false,
            message_item_id: format!("msg_{}", Uuid::new_v4()),
            output_index: 0,
            text_started: false,
            tool_items: std::collections::HashMap::new(),
            finished: false,
            input_tokens: 0,
            output_tokens: 0,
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
        self.emit_completed()
    }

    fn process_line(&mut self, line: SseDataLine) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }

        match line {
            SseDataLine::Done => {
                self.finished = true;
                return self.emit_completed();
            }
            SseDataLine::Json(payload) => {
                let Ok(value) = serde_json::from_str::<Value>(&payload) else {
                    return Vec::new();
                };
                return self.process_openai_chunk(&value);
            }
            _ => Vec::new(),
        }
    }

    fn process_openai_chunk(&mut self, chunk: &Value) -> Vec<String> {
        let mut out = Vec::new();

        if let Some(usage) = chunk.get("usage") {
            self.input_tokens = usage
                .get("prompt_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(self.input_tokens);
            self.output_tokens = usage
                .get("completion_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(self.output_tokens);
        }

        if !self.started {
            out.extend(self.emit_created());
            self.started = true;
        }

        let choice = chunk
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first());

        let Some(choice) = choice else {
            return out;
        };

        let delta = choice.get("delta").cloned().unwrap_or(json!({}));

        if let Some(content) = delta.get("content").and_then(|v| v.as_str()) {
            if !content.is_empty() {
                if !self.text_started {
                    out.extend(self.emit_message_item_added());
                    self.text_started = true;
                }
                out.push(format_responses_event(
                    "response.output_text.delta",
                    json!({
                        "type": "response.output_text.delta",
                        "item_id": self.message_item_id,
                        "output_index": self.output_index,
                        "content_index": 0,
                        "delta": content,
                    }),
                ));
            }
        }

        if let Some(tool_calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
            for tc in tool_calls {
                out.extend(self.process_tool_delta(tc));
            }
        }

        if choice.get("finish_reason").is_some() && !self.finished {
            // wait for [DONE] or drain_finish for completed event
        }

        out
    }

    fn process_tool_delta(&mut self, tc: &Value) -> Vec<String> {
        let mut out = Vec::new();
        let oai_index = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;

        let entry = self.tool_items.entry(oai_index).or_insert_with(|| {
            let idx = self.output_index + 1 + oai_index;
            ToolItemState {
                item_id: format!("fc_{}", Uuid::new_v4()),
                call_id: String::new(),
                name: String::new(),
                output_index: idx,
                started: false,
            }
        });

        if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
            entry.call_id = id.to_string();
        }

        if let Some(func) = tc.get("function") {
            if let Some(name) = func.get("name").and_then(|v| v.as_str()) {
                entry.name = name.to_string();
            }
            if let Some(args) = func.get("arguments").and_then(|v| v.as_str()) {
                if !entry.started {
                    if entry.call_id.is_empty() {
                        entry.call_id = format!("call_{}", Uuid::new_v4());
                    }
                    out.push(format_responses_event(
                        "response.output_item.added",
                        json!({
                            "type": "response.output_item.added",
                            "output_index": entry.output_index,
                            "item": {
                                "type": "function_call",
                                "id": entry.item_id,
                                "call_id": entry.call_id,
                                "name": entry.name,
                                "arguments": "",
                                "status": "in_progress",
                            }
                        }),
                    ));
                    entry.started = true;
                }
                if !args.is_empty() {
                    out.push(format_responses_event(
                        "response.function_call_arguments.delta",
                        json!({
                            "type": "response.function_call_arguments.delta",
                            "item_id": entry.item_id,
                            "output_index": entry.output_index,
                            "delta": args,
                        }),
                    ));
                }
            }
        }

        out
    }

    fn emit_created(&self) -> Vec<String> {
        vec![
            format_responses_event(
                "response.created",
                json!({
                    "type": "response.created",
                    "response": {
                        "id": self.response_id,
                        "object": "response",
                        "status": "in_progress",
                        "model": self.model,
                        "output": [],
                    }
                }),
            ),
            format_responses_event(
                "response.in_progress",
                json!({
                    "type": "response.in_progress",
                    "response": {
                        "id": self.response_id,
                        "status": "in_progress",
                    }
                }),
            ),
        ]
    }

    fn emit_message_item_added(&mut self) -> Vec<String> {
        self.output_index = 0;
        vec![format_responses_event(
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "output_index": self.output_index,
                "item": {
                    "type": "message",
                    "id": self.message_item_id,
                    "role": "assistant",
                    "status": "in_progress",
                    "content": [],
                }
            }),
        )]
    }

    fn emit_completed(&self) -> Vec<String> {
        vec![format_responses_event(
            "response.completed",
            json!({
                "type": "response.completed",
                "response": {
                    "id": self.response_id,
                    "object": "response",
                    "status": "completed",
                    "model": self.model,
                    "output": [],
                    "usage": {
                        "input_tokens": self.input_tokens,
                        "output_tokens": self.output_tokens.max(1),
                        "total_tokens": self.input_tokens + self.output_tokens.max(1),
                    }
                }
            }),
        )]
    }
}

fn format_responses_event(event_type: &str, data: Value) -> String {
    format!(
        "event: {event_type}\ndata: {}\n\n",
        serde_json::to_string(&data).unwrap_or_else(|_| "{}".into())
    )
}

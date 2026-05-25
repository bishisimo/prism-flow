use serde_json::{json, Value};
use uuid::Uuid;

use super::sse::{format_anthropic_event, SseBuffer, SseDataLine};

/// 将 OpenAI Chat Completions SSE 流转换为 Anthropic Messages SSE 流。
pub struct OpenAiToAnthropicStream {
    model: String,
    message_id: String,
    sse_buffer: SseBuffer,
    message_started: bool,
    text_block_open: bool,
    text_block_index: u32,
    next_block_index: u32,
    tool_blocks: std::collections::HashMap<u32, ToolBlockState>,
    openai_tool_index_to_block: std::collections::HashMap<u32, u32>,
    finished: bool,
    input_tokens: u64,
    output_tokens: u64,
}

struct ToolBlockState {
    block_index: u32,
    id: String,
    name: String,
    started: bool,
}

impl OpenAiToAnthropicStream {
    pub fn new(model: String) -> Self {
        let message_id = format!("msg_{}", Uuid::new_v4());
        Self {
            model,
            message_id,
            sse_buffer: SseBuffer::default(),
            message_started: false,
            text_block_open: false,
            text_block_index: 0,
            next_block_index: 0,
            tool_blocks: std::collections::HashMap::new(),
            openai_tool_index_to_block: std::collections::HashMap::new(),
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
        self.emit_close_sequence("end_turn")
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
                return self.emit_close_sequence("end_turn");
            }
            SseDataLine::Ping => {
                return vec![format_anthropic_event(
                    "ping",
                    &json!({"type": "ping"}),
                )];
            }
            SseDataLine::Json(payload) => {
                let Ok(value) = serde_json::from_str::<Value>(&payload) else {
                    return Vec::new();
                };
                return self.process_openai_chunk(&value);
            }
            SseDataLine::Other(_) => Vec::new(),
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

        if !self.message_started {
            out.push(self.emit_message_start());
            self.message_started = true;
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
                if !self.text_block_open {
                    out.push(self.emit_text_block_start());
                    self.text_block_open = true;
                }
                out.push(self.emit_text_delta(content));
            }
        }

        if let Some(tool_calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
            for tc in tool_calls {
                out.extend(self.process_tool_call_delta(tc));
            }
        }

        if let Some(reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
            let stop = map_openai_finish_to_anthropic(reason);
            out.extend(self.emit_close_sequence(stop));
            self.finished = true;
        }

        out
    }

    fn process_tool_call_delta(&mut self, tc: &Value) -> Vec<String> {
        let mut out = Vec::new();
        let oai_index = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;

        let block_index = if let Some(&bi) = self.openai_tool_index_to_block.get(&oai_index) {
            bi
        } else {
            let bi = self.next_block_index;
            self.next_block_index += 1;
            self.openai_tool_index_to_block.insert(oai_index, bi);
            bi
        };

        let entry = self
            .tool_blocks
            .entry(oai_index)
            .or_insert_with(|| ToolBlockState {
                block_index,
                id: String::new(),
                name: String::new(),
                started: false,
            });

        if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
            entry.id = id.to_string();
        }

        if let Some(func) = tc.get("function") {
            if let Some(name) = func.get("name").and_then(|v| v.as_str()) {
                entry.name = name.to_string();
            }
            if let Some(args) = func.get("arguments").and_then(|v| v.as_str()) {
                if !entry.started {
                    if entry.id.is_empty() {
                        entry.id = format!("toolu_{}", Uuid::new_v4());
                    }
                    out.push(format_anthropic_event(
                        "content_block_start",
                        &json!({
                            "type": "content_block_start",
                            "index": entry.block_index,
                            "content_block": {
                                "type": "tool_use",
                                "id": entry.id,
                                "name": entry.name,
                                "input": {},
                            }
                        }),
                    ));
                    entry.started = true;
                }
                if !args.is_empty() {
                    out.push(format_anthropic_event(
                        "content_block_delta",
                        &json!({
                            "type": "content_block_delta",
                            "index": entry.block_index,
                            "delta": {
                                "type": "input_json_delta",
                                "partial_json": args,
                            }
                        }),
                    ));
                }
            } else if !entry.started && !entry.name.is_empty() {
                if entry.id.is_empty() {
                    entry.id = format!("toolu_{}", Uuid::new_v4());
                }
                out.push(format_anthropic_event(
                    "content_block_start",
                    &json!({
                        "type": "content_block_start",
                        "index": entry.block_index,
                        "content_block": {
                            "type": "tool_use",
                            "id": entry.id,
                            "name": entry.name,
                            "input": {},
                        }
                    }),
                ));
                entry.started = true;
            }
        }

        out
    }

    fn emit_message_start(&self) -> String {
        format_anthropic_event(
            "message_start",
            &json!({
                "type": "message_start",
                "message": {
                    "id": self.message_id,
                    "type": "message",
                    "role": "assistant",
                    "model": self.model,
                    "content": [],
                    "stop_reason": null,
                    "stop_sequence": null,
                    "usage": {
                        "input_tokens": self.input_tokens,
                        "output_tokens": 0,
                    }
                }
            }),
        )
    }

    fn emit_text_block_start(&mut self) -> String {
        self.text_block_index = self.next_block_index;
        self.next_block_index += 1;
        format_anthropic_event(
            "content_block_start",
            &json!({
                "type": "content_block_start",
                "index": self.text_block_index,
                "content_block": {"type": "text", "text": ""}
            }),
        )
    }

    fn emit_text_delta(&self, text: &str) -> String {
        format_anthropic_event(
            "content_block_delta",
            &json!({
                "type": "content_block_delta",
                "index": self.text_block_index,
                "delta": {"type": "text_delta", "text": text}
            }),
        )
    }

    fn emit_close_sequence(&mut self, stop_reason: &str) -> Vec<String> {
        if self.finished && stop_reason == "end_turn" && !self.message_started {
            return Vec::new();
        }

        let mut out = Vec::new();

        if self.text_block_open {
            out.push(format_anthropic_event(
                "content_block_stop",
                &json!({
                    "type": "content_block_stop",
                    "index": self.text_block_index,
                }),
            ));
            self.text_block_open = false;
        }

        for entry in self.tool_blocks.values() {
            if entry.started {
                out.push(format_anthropic_event(
                    "content_block_stop",
                    &json!({
                        "type": "content_block_stop",
                        "index": entry.block_index,
                    }),
                ));
            }
        }

        if self.message_started {
            out.push(format_anthropic_event(
                "message_delta",
                &json!({
                    "type": "message_delta",
                    "delta": {"stop_reason": stop_reason, "stop_sequence": null},
                    "usage": {
                        "output_tokens": self.output_tokens.max(1),
                    }
                }),
            ));
            out.push(format_anthropic_event(
                "message_stop",
                &json!({"type": "message_stop"}),
            ));
        }

        out
    }
}

fn map_openai_finish_to_anthropic(reason: &str) -> &'static str {
    match reason {
        "tool_calls" => "tool_use",
        "length" => "max_tokens",
        "stop" => "end_turn",
        _ => "end_turn",
    }
}

use serde_json::{json, Value};
use uuid::Uuid;

use super::ir::{FinishReason, StreamEvent, UsageIr};
use super::sse::{
    format_anthropic_event, format_openai_data, format_openai_done, format_responses_event,
    SseBuffer, SseDataLine,
};
use super::{
    finish_from_anthropic, finish_from_openai, finish_to_anthropic, finish_to_openai,
    StreamDecoder, StreamEncoder,
};

/// OpenAI Chat Completions SSE → StreamEvent。
pub struct OpenAiStreamDecoder {
    sse_buffer: SseBuffer,
    started: bool,
    finished: bool,
    #[allow(dead_code)]
    model: String,
}

impl OpenAiStreamDecoder {
    pub fn new(model: String) -> Self {
        Self {
            sse_buffer: SseBuffer::default(),
            started: false,
            finished: false,
            model,
        }
    }

    fn process_chunk(&mut self, chunk: &Value) -> Vec<StreamEvent> {
        let mut out = Vec::new();

        if let Some(usage) = chunk.get("usage") {
            out.push(StreamEvent::Usage(UsageIr {
                input_tokens: usage
                    .get("prompt_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
                output_tokens: usage
                    .get("completion_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
            }));
        }

        let choice = chunk
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first());
        let Some(choice) = choice else {
            return out;
        };

        if !self.started {
            out.push(StreamEvent::MessageStart);
            self.started = true;
        }

        let delta = choice.get("delta").cloned().unwrap_or(json!({}));
        if let Some(content) = delta.get("content").and_then(|v| v.as_str()) {
            if !content.is_empty() {
                out.push(StreamEvent::TextDelta(content.to_string()));
            }
        }

        if let Some(tool_calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
            for tc in tool_calls {
                let index = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let name = tc
                    .pointer("/function/name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let args = tc
                    .pointer("/function/arguments")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");

                if !id.is_empty() || !name.is_empty() {
                    out.push(StreamEvent::ToolCallStart {
                        index,
                        id: id.to_string(),
                        name: name.to_string(),
                    });
                }
                if !args.is_empty() {
                    out.push(StreamEvent::ToolCallArgumentsDelta {
                        index,
                        arguments: args.to_string(),
                    });
                }
            }
        }

        if let Some(reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
            out.push(StreamEvent::MessageEnd {
                finish_reason: finish_from_openai(Some(reason)),
            });
            self.finished = true;
        }

        out
    }
}

impl StreamDecoder for OpenAiStreamDecoder {
    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<StreamEvent> {
        let lines = self.sse_buffer.push(chunk);
        let mut out = Vec::new();
        for line in lines {
            if self.finished {
                break;
            }
            match line {
                SseDataLine::Done => {
                    if !self.finished {
                        self.finished = true;
                        if self.started {
                            out.push(StreamEvent::MessageEnd {
                                finish_reason: FinishReason::Stop,
                            });
                        }
                    }
                }
                SseDataLine::Json(payload) => {
                    if let Ok(value) = serde_json::from_str::<Value>(&payload) {
                        out.extend(self.process_chunk(&value));
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn drain_finish(&mut self) -> Vec<StreamEvent> {
        if self.finished {
            return Vec::new();
        }
        self.finished = true;
        if self.started {
            vec![StreamEvent::MessageEnd {
                finish_reason: FinishReason::Stop,
            }]
        } else {
            Vec::new()
        }
    }
}

/// Anthropic Messages SSE → StreamEvent。
pub struct AnthropicStreamDecoder {
    sse_buffer: SseBuffer,
    started: bool,
    finished: bool,
    tool_index_map: std::collections::HashMap<u32, u32>,
    next_tool_index: u32,
    stop_reason: Option<String>,
    thinking_text: String,
    emitted_text: bool,
    #[allow(dead_code)]
    model: String,
}

impl AnthropicStreamDecoder {
    pub fn new(model: String) -> Self {
        Self {
            sse_buffer: SseBuffer::default(),
            started: false,
            finished: false,
            tool_index_map: std::collections::HashMap::new(),
            next_tool_index: 0,
            stop_reason: None,
            thinking_text: String::new(),
            emitted_text: false,
            model,
        }
    }

    fn process_event(&mut self, event: &Value) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        let event_type = event.get("type").and_then(|v| v.as_str()).unwrap_or("");

        match event_type {
            "message_start" => {
                if !self.started {
                    out.push(StreamEvent::MessageStart);
                    self.started = true;
                }
            }
            "content_block_start" => {
                if !self.started {
                    out.push(StreamEvent::MessageStart);
                    self.started = true;
                }
                let index = event.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                if let Some(block) = event.get("content_block") {
                    if block.get("type").and_then(|v| v.as_str()) == Some("tool_use") {
                        let oai_index = *self.tool_index_map.entry(index).or_insert_with(|| {
                            let idx = self.next_tool_index;
                            self.next_tool_index += 1;
                            idx
                        });
                        out.push(StreamEvent::ToolCallStart {
                            index: oai_index,
                            id: block
                                .get("id")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            name: block
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                        });
                    }
                }
            }
            "content_block_delta" => {
                if !self.started {
                    out.push(StreamEvent::MessageStart);
                    self.started = true;
                }
                let index = event.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let delta = event.get("delta").cloned().unwrap_or(json!({}));
                match delta.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                    "text_delta" => {
                        if let Some(text) = delta.get("text").and_then(|v| v.as_str()) {
                            if !text.is_empty() {
                                self.emitted_text = true;
                                out.push(StreamEvent::TextDelta(text.to_string()));
                            }
                        }
                    }
                    "thinking_delta" | "reasoning_delta" => {
                        let piece = delta
                            .get("thinking")
                            .or_else(|| delta.get("text"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        if !piece.is_empty() {
                            self.thinking_text.push_str(piece);
                        }
                    }
                    "input_json_delta" => {
                        let oai_index = *self.tool_index_map.entry(index).or_insert_with(|| {
                            let idx = self.next_tool_index;
                            self.next_tool_index += 1;
                            idx
                        });
                        let partial = delta
                            .get("partial_json")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        out.push(StreamEvent::ToolCallArgumentsDelta {
                            index: oai_index,
                            arguments: partial.to_string(),
                        });
                    }
                    _ => {}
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
                if let Some(usage) = event.get("usage") {
                    out.push(StreamEvent::Usage(UsageIr {
                        input_tokens: 0,
                        output_tokens: usage
                            .get("output_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0),
                    }));
                }
            }
            "message_stop" => {
                self.finished = true;
                out.extend(self.flush_thinking_if_needed());
                out.push(StreamEvent::MessageEnd {
                    finish_reason: finish_from_anthropic(self.stop_reason.as_deref()),
                });
            }
            _ => {}
        }
        out
    }

    fn flush_thinking_if_needed(&mut self) -> Vec<StreamEvent> {
        if self.emitted_text || self.thinking_text.is_empty() {
            return Vec::new();
        }
        let text = std::mem::take(&mut self.thinking_text);
        self.emitted_text = true;
        let mut out = Vec::new();
        if !self.started {
            out.push(StreamEvent::MessageStart);
            self.started = true;
        }
        out.push(StreamEvent::TextDelta(text));
        out
    }
}

impl StreamDecoder for AnthropicStreamDecoder {
    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<StreamEvent> {
        let lines = self.sse_buffer.push(chunk);
        let mut out = Vec::new();
        for line in lines {
            if self.finished {
                break;
            }
            match line {
                SseDataLine::Json(payload) => {
                    if let Ok(value) = serde_json::from_str::<Value>(&payload) {
                        out.extend(self.process_event(&value));
                    }
                }
                SseDataLine::Done => {
                    self.finished = true;
                    let mut done = self.flush_thinking_if_needed();
                    done.push(StreamEvent::MessageEnd {
                        finish_reason: finish_from_anthropic(self.stop_reason.as_deref()),
                    });
                    out.extend(done);
                }
                _ => {}
            }
        }
        out
    }

    fn drain_finish(&mut self) -> Vec<StreamEvent> {
        if self.finished {
            return Vec::new();
        }
        self.finished = true;
        let mut out = self.flush_thinking_if_needed();
        out.push(StreamEvent::MessageEnd {
            finish_reason: finish_from_anthropic(self.stop_reason.as_deref()),
        });
        out
    }
}

/// StreamEvent → OpenAI Chat Completions SSE。
pub struct ChatStreamEncoder {
    model: String,
    completion_id: String,
    started: bool,
    finished: bool,
}

impl ChatStreamEncoder {
    pub fn new(model: String) -> Self {
        Self {
            model,
            completion_id: format!("chatcmpl-{}", Uuid::new_v4()),
            started: false,
            finished: false,
        }
    }

    fn emit_start(&self) -> String {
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
}

impl StreamEncoder for ChatStreamEncoder {
    fn encode(&mut self, event: &StreamEvent) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        let mut out = Vec::new();
        match event {
            StreamEvent::MessageStart => {
                if !self.started {
                    out.push(self.emit_start());
                    self.started = true;
                }
            }
            StreamEvent::TextDelta(text) => {
                if !self.started {
                    out.push(self.emit_start());
                    self.started = true;
                }
                out.push(format_openai_data(&json!({
                    "id": self.completion_id,
                    "object": "chat.completion.chunk",
                    "created": chrono::Utc::now().timestamp(),
                    "model": self.model,
                    "choices": [{
                        "index": 0,
                        "delta": {"content": text},
                        "finish_reason": null,
                    }]
                })));
            }
            StreamEvent::ToolCallStart { index, id, name } => {
                if !self.started {
                    out.push(self.emit_start());
                    self.started = true;
                }
                out.push(format_openai_data(&json!({
                    "id": self.completion_id,
                    "object": "chat.completion.chunk",
                    "created": chrono::Utc::now().timestamp(),
                    "model": self.model,
                    "choices": [{
                        "index": 0,
                        "delta": {
                            "tool_calls": [{
                                "index": index,
                                "id": id,
                                "type": "function",
                                "function": {"name": name, "arguments": ""}
                            }]
                        },
                        "finish_reason": null,
                    }]
                })));
            }
            StreamEvent::ToolCallArgumentsDelta { index, arguments } => {
                out.push(format_openai_data(&json!({
                    "id": self.completion_id,
                    "object": "chat.completion.chunk",
                    "created": chrono::Utc::now().timestamp(),
                    "model": self.model,
                    "choices": [{
                        "index": 0,
                        "delta": {
                            "tool_calls": [{
                                "index": index,
                                "function": {"arguments": arguments}
                            }]
                        },
                        "finish_reason": null,
                    }]
                })));
            }
            StreamEvent::MessageEnd { finish_reason } => {
                self.finished = true;
                if self.started {
                    out.push(format_openai_data(&json!({
                        "id": self.completion_id,
                        "object": "chat.completion.chunk",
                        "created": chrono::Utc::now().timestamp(),
                        "model": self.model,
                        "choices": [{
                            "index": 0,
                            "delta": {},
                            "finish_reason": finish_to_openai(finish_reason),
                        }]
                    })));
                }
                out.push(format_openai_done());
            }
            StreamEvent::Usage(usage) => {
                out.push(format_openai_data(&json!({
                    "id": self.completion_id,
                    "object": "chat.completion.chunk",
                    "created": chrono::Utc::now().timestamp(),
                    "model": self.model,
                    "choices": [],
                    "usage": {
                        "prompt_tokens": usage.input_tokens,
                        "completion_tokens": usage.output_tokens,
                        "total_tokens": usage.input_tokens + usage.output_tokens,
                    }
                })));
            }
            StreamEvent::Error { message } => {
                out.push(format_openai_data(&json!({
                    "error": {"message": message, "type": "server_error"}
                })));
            }
        }
        out
    }

    fn drain_finish(&mut self) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        self.encode(&StreamEvent::MessageEnd {
            finish_reason: FinishReason::Stop,
        })
    }
}

/// StreamEvent → Anthropic Messages SSE。
pub struct AnthropicStreamEncoder {
    model: String,
    message_id: String,
    message_started: bool,
    text_block_open: bool,
    text_block_index: u32,
    next_block_index: u32,
    tool_blocks: std::collections::HashMap<u32, (u32, String, String, bool)>,
    finished: bool,
    input_tokens: u64,
    output_tokens: u64,
}

impl AnthropicStreamEncoder {
    pub fn new(model: String) -> Self {
        Self {
            model,
            message_id: format!("msg_{}", Uuid::new_v4()),
            message_started: false,
            text_block_open: false,
            text_block_index: 0,
            next_block_index: 0,
            tool_blocks: std::collections::HashMap::new(),
            finished: false,
            input_tokens: 0,
            output_tokens: 0,
        }
    }

    fn ensure_message_start(&mut self, out: &mut Vec<String>) {
        if !self.message_started {
            out.push(format_anthropic_event(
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
            ));
            self.message_started = true;
        }
    }

    fn close_sequence(&mut self, stop_reason: &str) -> Vec<String> {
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
        for (block_index, _, _, started) in self.tool_blocks.values() {
            if *started {
                out.push(format_anthropic_event(
                    "content_block_stop",
                    &json!({
                        "type": "content_block_stop",
                        "index": block_index,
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
                    "usage": {"output_tokens": self.output_tokens.max(1)},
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

impl StreamEncoder for AnthropicStreamEncoder {
    fn encode(&mut self, event: &StreamEvent) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        let mut out = Vec::new();
        match event {
            StreamEvent::MessageStart => {
                self.ensure_message_start(&mut out);
            }
            StreamEvent::TextDelta(text) => {
                self.ensure_message_start(&mut out);
                if !self.text_block_open {
                    self.text_block_index = self.next_block_index;
                    self.next_block_index += 1;
                    out.push(format_anthropic_event(
                        "content_block_start",
                        &json!({
                            "type": "content_block_start",
                            "index": self.text_block_index,
                            "content_block": {"type": "text", "text": ""}
                        }),
                    ));
                    self.text_block_open = true;
                }
                out.push(format_anthropic_event(
                    "content_block_delta",
                    &json!({
                        "type": "content_block_delta",
                        "index": self.text_block_index,
                        "delta": {"type": "text_delta", "text": text}
                    }),
                ));
            }
            StreamEvent::ToolCallStart { index, id, name } => {
                self.ensure_message_start(&mut out);
                let block_index = self.next_block_index;
                self.next_block_index += 1;
                let id = if id.is_empty() {
                    format!("toolu_{}", Uuid::new_v4())
                } else {
                    id.clone()
                };
                self.tool_blocks
                    .insert(*index, (block_index, id.clone(), name.clone(), true));
                out.push(format_anthropic_event(
                    "content_block_start",
                    &json!({
                        "type": "content_block_start",
                        "index": block_index,
                        "content_block": {
                            "type": "tool_use",
                            "id": id,
                            "name": name,
                            "input": {},
                        }
                    }),
                ));
            }
            StreamEvent::ToolCallArgumentsDelta { index, arguments } => {
                if let Some((block_index, id, name, started)) = self.tool_blocks.get_mut(index) {
                    if !*started {
                        out.push(format_anthropic_event(
                            "content_block_start",
                            &json!({
                                "type": "content_block_start",
                                "index": *block_index,
                                "content_block": {
                                    "type": "tool_use",
                                    "id": id,
                                    "name": name,
                                    "input": {},
                                }
                            }),
                        ));
                        *started = true;
                    }
                    if !arguments.is_empty() {
                        out.push(format_anthropic_event(
                            "content_block_delta",
                            &json!({
                                "type": "content_block_delta",
                                "index": *block_index,
                                "delta": {
                                    "type": "input_json_delta",
                                    "partial_json": arguments,
                                }
                            }),
                        ));
                    }
                } else {
                    // arguments before start — create block
                    let block_index = self.next_block_index;
                    self.next_block_index += 1;
                    let id = format!("toolu_{}", Uuid::new_v4());
                    self.tool_blocks
                        .insert(*index, (block_index, id.clone(), String::new(), true));
                    out.push(format_anthropic_event(
                        "content_block_start",
                        &json!({
                            "type": "content_block_start",
                            "index": block_index,
                            "content_block": {
                                "type": "tool_use",
                                "id": id,
                                "name": "",
                                "input": {},
                            }
                        }),
                    ));
                    if !arguments.is_empty() {
                        out.push(format_anthropic_event(
                            "content_block_delta",
                            &json!({
                                "type": "content_block_delta",
                                "index": block_index,
                                "delta": {
                                    "type": "input_json_delta",
                                    "partial_json": arguments,
                                }
                            }),
                        ));
                    }
                }
            }
            StreamEvent::MessageEnd { finish_reason } => {
                self.finished = true;
                out.extend(self.close_sequence(finish_to_anthropic(finish_reason)));
            }
            StreamEvent::Usage(usage) => {
                self.input_tokens = usage.input_tokens;
                self.output_tokens = usage.output_tokens;
            }
            StreamEvent::Error { message } => {
                out.push(format_anthropic_event(
                    "error",
                    &json!({"type": "error", "error": {"type": "api_error", "message": message}}),
                ));
            }
        }
        out
    }

    fn drain_finish(&mut self) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        self.encode(&StreamEvent::MessageEnd {
            finish_reason: FinishReason::Stop,
        })
    }
}

/// OpenAI Responses SSE → StreamEvent（供 Chat/Anthropic 客户端经 IR 消费 Responses 上游时使用）。
pub struct ResponsesStreamDecoder {
    sse_buffer: SseBuffer,
    started: bool,
    finished: bool,
    next_tool_index: u32,
    tool_id_to_index: std::collections::HashMap<String, u32>,
    #[allow(dead_code)]
    model: String,
}

impl ResponsesStreamDecoder {
    pub fn new(model: String) -> Self {
        Self {
            sse_buffer: SseBuffer::default(),
            started: false,
            finished: false,
            next_tool_index: 0,
            tool_id_to_index: std::collections::HashMap::new(),
            model,
        }
    }

    fn process_event(&mut self, event: &Value) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        let event_type = event.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match event_type {
            "response.created" | "response.in_progress" => {
                if !self.started {
                    out.push(StreamEvent::MessageStart);
                    self.started = true;
                }
            }
            "response.output_text.delta" => {
                if !self.started {
                    out.push(StreamEvent::MessageStart);
                    self.started = true;
                }
                if let Some(text) = event.get("delta").and_then(|v| v.as_str()) {
                    if !text.is_empty() {
                        out.push(StreamEvent::TextDelta(text.to_string()));
                    }
                }
            }
            "response.output_item.added" => {
                if !self.started {
                    out.push(StreamEvent::MessageStart);
                    self.started = true;
                }
                if let Some(item) = event.get("item") {
                    if item.get("type").and_then(|v| v.as_str()) == Some("function_call") {
                        let call_id = item
                            .get("call_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let index =
                            *self
                                .tool_id_to_index
                                .entry(call_id.clone())
                                .or_insert_with(|| {
                                    let idx = self.next_tool_index;
                                    self.next_tool_index += 1;
                                    idx
                                });
                        out.push(StreamEvent::ToolCallStart {
                            index,
                            id: call_id,
                            name: item
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                        });
                    }
                }
            }
            "response.function_call_arguments.delta" => {
                let item_id = event.get("item_id").and_then(|v| v.as_str()).unwrap_or("");
                let index = self.tool_id_to_index.get(item_id).copied().or_else(|| {
                    // call_id 可能与 item_id 不同；用下一个索引兜底
                    None
                });
                if let Some(index) = index {
                    if let Some(delta) = event.get("delta").and_then(|v| v.as_str()) {
                        out.push(StreamEvent::ToolCallArgumentsDelta {
                            index,
                            arguments: delta.to_string(),
                        });
                    }
                }
            }
            "response.completed" => {
                self.finished = true;
                if let Some(usage) = event.pointer("/response/usage") {
                    out.push(StreamEvent::Usage(UsageIr {
                        input_tokens: usage
                            .get("input_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0),
                        output_tokens: usage
                            .get("output_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0),
                    }));
                }
                out.push(StreamEvent::MessageEnd {
                    finish_reason: FinishReason::Stop,
                });
            }
            "error" => {
                let message = event
                    .pointer("/error/message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("upstream error");
                out.push(StreamEvent::Error {
                    message: message.to_string(),
                });
            }
            _ => {}
        }
        out
    }
}

impl StreamDecoder for ResponsesStreamDecoder {
    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<StreamEvent> {
        let lines = self.sse_buffer.push(chunk);
        let mut out = Vec::new();
        for line in lines {
            if self.finished {
                break;
            }
            match line {
                SseDataLine::Json(payload) => {
                    if let Ok(value) = serde_json::from_str::<Value>(&payload) {
                        out.extend(self.process_event(&value));
                    }
                }
                SseDataLine::Done => {
                    self.finished = true;
                    out.push(StreamEvent::MessageEnd {
                        finish_reason: FinishReason::Stop,
                    });
                }
                _ => {}
            }
        }
        out
    }

    fn drain_finish(&mut self) -> Vec<StreamEvent> {
        if self.finished {
            return Vec::new();
        }
        self.finished = true;
        vec![StreamEvent::MessageEnd {
            finish_reason: FinishReason::Stop,
        }]
    }
}

/// StreamEvent → Responses API SSE。
pub struct ResponsesStreamEncoder {
    model: String,
    response_id: String,
    started: bool,
    message_item_id: String,
    output_index: u32,
    text_started: bool,
    text_content: String,
    /// index → (item_id, call_id, name, output_index, started, arguments)
    tool_items: std::collections::HashMap<u32, (String, String, String, u32, bool, String)>,
    finished: bool,
    input_tokens: u64,
    output_tokens: u64,
}

impl ResponsesStreamEncoder {
    pub fn new(model: String) -> Self {
        Self {
            model,
            response_id: format!("resp_{}", Uuid::new_v4()),
            started: false,
            message_item_id: format!("msg_{}", Uuid::new_v4()),
            output_index: 0,
            text_started: false,
            text_content: String::new(),
            tool_items: std::collections::HashMap::new(),
            finished: false,
            input_tokens: 0,
            output_tokens: 0,
        }
    }

    fn emit_created(&self) -> Vec<String> {
        vec![
            format_responses_event(
                "response.created",
                &json!({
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
                &json!({
                    "type": "response.in_progress",
                    "response": {
                        "id": self.response_id,
                        "status": "in_progress",
                    }
                }),
            ),
        ]
    }

    fn build_completed_output(&self) -> Vec<Value> {
        let mut output = Vec::new();
        if self.text_started {
            output.push(json!({
                "type": "message",
                "id": self.message_item_id,
                "role": "assistant",
                "status": "completed",
                "content": [{"type": "output_text", "text": self.text_content}],
            }));
        }
        let mut tools: Vec<_> = self.tool_items.values().cloned().collect();
        tools.sort_by_key(|(_, _, _, output_index, _, _)| *output_index);
        for (item_id, call_id, name, _, _, arguments) in tools {
            output.push(json!({
                "type": "function_call",
                "id": item_id,
                "call_id": call_id,
                "name": name,
                "arguments": arguments,
                "status": "completed",
            }));
        }
        output
    }
}

impl StreamEncoder for ResponsesStreamEncoder {
    fn encode(&mut self, event: &StreamEvent) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        let mut out = Vec::new();
        match event {
            StreamEvent::MessageStart => {
                if !self.started {
                    out.extend(self.emit_created());
                    self.started = true;
                }
            }
            StreamEvent::TextDelta(text) => {
                if !self.started {
                    out.extend(self.emit_created());
                    self.started = true;
                }
                if !self.text_started {
                    self.output_index = 0;
                    out.push(format_responses_event(
                        "response.output_item.added",
                        &json!({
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
                    ));
                    self.text_started = true;
                }
                self.text_content.push_str(text);
                out.push(format_responses_event(
                    "response.output_text.delta",
                    &json!({
                        "type": "response.output_text.delta",
                        "item_id": self.message_item_id,
                        "output_index": self.output_index,
                        "content_index": 0,
                        "delta": text,
                    }),
                ));
            }
            StreamEvent::ToolCallStart { index, id, name } => {
                if !self.started {
                    out.extend(self.emit_created());
                    self.started = true;
                }
                let output_index = if self.text_started {
                    self.output_index + 1 + index
                } else {
                    *index
                };
                let item_id = format!("fc_{}", Uuid::new_v4());
                let call_id = if id.is_empty() {
                    format!("call_{}", Uuid::new_v4())
                } else {
                    id.clone()
                };
                self.tool_items.insert(
                    *index,
                    (
                        item_id.clone(),
                        call_id.clone(),
                        name.clone(),
                        output_index,
                        true,
                        String::new(),
                    ),
                );
                out.push(format_responses_event(
                    "response.output_item.added",
                    &json!({
                        "type": "response.output_item.added",
                        "output_index": output_index,
                        "item": {
                            "type": "function_call",
                            "id": item_id,
                            "call_id": call_id,
                            "name": name,
                            "arguments": "",
                            "status": "in_progress",
                        }
                    }),
                ));
            }
            StreamEvent::ToolCallArgumentsDelta { index, arguments } => {
                if let Some((item_id, call_id, name, output_index, started, args)) =
                    self.tool_items.get_mut(index)
                {
                    if !*started {
                        out.push(format_responses_event(
                            "response.output_item.added",
                            &json!({
                                "type": "response.output_item.added",
                                "output_index": *output_index,
                                "item": {
                                    "type": "function_call",
                                    "id": item_id,
                                    "call_id": call_id,
                                    "name": name,
                                    "arguments": "",
                                    "status": "in_progress",
                                }
                            }),
                        ));
                        *started = true;
                    }
                    if !arguments.is_empty() {
                        args.push_str(arguments);
                        out.push(format_responses_event(
                            "response.function_call_arguments.delta",
                            &json!({
                                "type": "response.function_call_arguments.delta",
                                "item_id": item_id,
                                "output_index": *output_index,
                                "delta": arguments,
                            }),
                        ));
                    }
                }
            }
            StreamEvent::MessageEnd { .. } => {
                self.finished = true;

                if self.text_started {
                    out.push(format_responses_event(
                        "response.output_text.done",
                        &json!({
                            "type": "response.output_text.done",
                            "item_id": self.message_item_id,
                            "output_index": self.output_index,
                            "content_index": 0,
                            "text": self.text_content,
                        }),
                    ));
                    out.push(format_responses_event(
                        "response.output_item.done",
                        &json!({
                            "type": "response.output_item.done",
                            "output_index": self.output_index,
                            "item": {
                                "type": "message",
                                "id": self.message_item_id,
                                "role": "assistant",
                                "status": "completed",
                                "content": [{"type": "output_text", "text": self.text_content}],
                            }
                        }),
                    ));
                }

                let mut tools: Vec<_> = self.tool_items.values().cloned().collect();
                tools.sort_by_key(|(_, _, _, output_index, _, _)| *output_index);
                for (item_id, call_id, name, output_index, _, arguments) in &tools {
                    out.push(format_responses_event(
                        "response.function_call_arguments.done",
                        &json!({
                            "type": "response.function_call_arguments.done",
                            "item_id": item_id,
                            "output_index": output_index,
                            "arguments": arguments,
                        }),
                    ));
                    out.push(format_responses_event(
                        "response.output_item.done",
                        &json!({
                            "type": "response.output_item.done",
                            "output_index": output_index,
                            "item": {
                                "type": "function_call",
                                "id": item_id,
                                "call_id": call_id,
                                "name": name,
                                "arguments": arguments,
                                "status": "completed",
                            }
                        }),
                    ));
                }

                let output = self.build_completed_output();
                out.push(format_responses_event(
                    "response.completed",
                    &json!({
                        "type": "response.completed",
                        "response": {
                            "id": self.response_id,
                            "object": "response",
                            "status": "completed",
                            "model": self.model,
                            "output": output,
                            "usage": {
                                "input_tokens": self.input_tokens,
                                "output_tokens": self.output_tokens.max(1),
                                "total_tokens": self.input_tokens + self.output_tokens.max(1),
                            }
                        }
                    }),
                ));
            }
            StreamEvent::Usage(usage) => {
                self.input_tokens = usage.input_tokens;
                self.output_tokens = usage.output_tokens;
            }
            StreamEvent::Error { message } => {
                out.push(format_responses_event(
                    "error",
                    &json!({"type": "error", "error": {"message": message}}),
                ));
            }
        }
        out
    }

    fn drain_finish(&mut self) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        self.encode(&StreamEvent::MessageEnd {
            finish_reason: FinishReason::Stop,
        })
    }
}

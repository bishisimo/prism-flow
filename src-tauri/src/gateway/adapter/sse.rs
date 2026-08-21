/// SSE 帧解析与格式化工具。
pub struct SseBuffer {
    buf: Vec<u8>,
    start: usize,
}

impl Default for SseBuffer {
    fn default() -> Self {
        Self {
            buf: Vec::new(),
            start: 0,
        }
    }
}

impl SseBuffer {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseDataLine> {
        self.buf.extend_from_slice(chunk);
        let mut lines = Vec::new();

        loop {
            let rest = &self.buf[self.start..];
            let Some(pos) = rest.iter().position(|&b| b == b'\n') else {
                break;
            };
            let mut line_bytes = &rest[..pos];
            if line_bytes.ends_with(&[b'\r']) {
                line_bytes = &line_bytes[..line_bytes.len() - 1];
            }
            let line = String::from_utf8_lossy(line_bytes);
            if let Some(data) = parse_data_line(&line) {
                lines.push(data);
            }
            self.start += pos + 1;
        }

        if self.start > 0 {
            self.buf.drain(..self.start);
            self.start = 0;
        }

        lines
    }

    pub fn finish(&mut self) -> Vec<SseDataLine> {
        let mut lines = Vec::new();
        if self.start < self.buf.len() {
            let rest = &self.buf[self.start..];
            let line = String::from_utf8_lossy(rest);
            if let Some(data) = parse_data_line(line.trim()) {
                lines.push(data);
            }
        }
        self.buf.clear();
        self.start = 0;
        lines
    }
}

#[derive(Debug, Clone)]
pub enum SseDataLine {
    Json(String),
    Done,
    Other(()),
}

fn parse_data_line(line: &str) -> Option<SseDataLine> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }

    let payload = line.strip_prefix("data:")?.trim();
    if payload == "[DONE]" {
        return Some(SseDataLine::Done);
    }
    if payload.starts_with('{') || payload.starts_with('[') {
        return Some(SseDataLine::Json(payload.to_string()));
    }
    Some(SseDataLine::Other(()))
}

pub fn format_anthropic_event(event_type: &str, data: &serde_json::Value) -> String {
    format!(
        "event: {event_type}\ndata: {}\n\n",
        serde_json::to_string(data).unwrap_or_else(|_| "{}".into())
    )
}

pub fn format_openai_data(data: &serde_json::Value) -> String {
    format!(
        "data: {}\n\n",
        serde_json::to_string(data).unwrap_or_else(|_| "{}".into())
    )
}

pub fn format_openai_done() -> String {
    "data: [DONE]\n\n".to_string()
}

pub fn format_responses_event(event_type: &str, data: &serde_json::Value) -> String {
    format!(
        "event: {event_type}\ndata: {}\n\n",
        serde_json::to_string(data).unwrap_or_else(|_| "{}".into())
    )
}

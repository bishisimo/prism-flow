/// SSE 帧解析与格式化工具。
pub struct SseBuffer {
    pending: String,
}

impl Default for SseBuffer {
    fn default() -> Self {
        Self {
            pending: String::new(),
        }
    }
}

impl SseBuffer {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseDataLine> {
        self.pending.push_str(&String::from_utf8_lossy(chunk));
        let mut lines = Vec::new();

        while let Some(pos) = self.pending.find('\n') {
            let mut line = self.pending.drain(..=pos).collect::<String>();
            if line.ends_with('\n') {
                line.pop();
            }
            if line.ends_with('\r') {
                line.pop();
            }
            if let Some(data) = parse_data_line(&line) {
                lines.push(data);
            }
        }

        lines
    }

    pub fn finish(&mut self) -> Vec<SseDataLine> {
        let mut lines = Vec::new();
        if let Some(data) = parse_data_line(self.pending.trim()) {
            lines.push(data);
        }
        self.pending.clear();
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

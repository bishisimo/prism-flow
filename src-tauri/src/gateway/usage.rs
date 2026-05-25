use serde_json::Value;

use crate::gateway::rectifier::sse::{SseBuffer, SseDataLine};

#[derive(Debug, Clone, Copy, Default)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

impl TokenUsage {
    pub fn merge(self, other: Self) -> Self {
        Self {
            input_tokens: other.input_tokens.max(self.input_tokens),
            output_tokens: other.output_tokens.max(self.output_tokens),
            total_tokens: other.total_tokens.max(self.total_tokens),
        }
    }
}

pub fn extract_usage_from_json(body: &[u8]) -> Option<TokenUsage> {
    let value: Value = serde_json::from_slice(body).ok()?;
    extract_usage_from_value(&value)
}

pub fn extract_usage_from_value(value: &Value) -> Option<TokenUsage> {
    if let Some(usage) = value.get("usage") {
        if let Some(parsed) = parse_usage_object(usage) {
            return Some(parsed);
        }
    }

    if let Some(response) = value.get("response") {
        if let Some(usage) = response.get("usage").and_then(parse_usage_object) {
            return Some(usage);
        }
    }

    if value.get("type").and_then(|v| v.as_str()) == Some("message_stop") {
        if let Some(usage) = value.get("message").and_then(|m| m.get("usage")) {
            return parse_usage_object(usage);
        }
        if let Some(usage) = value.get("usage") {
            return parse_usage_object(usage);
        }
    }

    None
}

fn parse_usage_object(usage: &Value) -> Option<TokenUsage> {
    let input = usage
        .get("input_tokens")
        .or_else(|| usage.get("prompt_tokens"))
        .and_then(|v| v.as_u64())?;
    let output = usage
        .get("output_tokens")
        .or_else(|| usage.get("completion_tokens"))
        .and_then(|v| v.as_u64())?;
    let total = usage
        .get("total_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(input + output);

    Some(TokenUsage {
        input_tokens: input,
        output_tokens: output,
        total_tokens: total,
    })
}

#[derive(Default)]
pub struct UsageTracker {
    buffer: SseBuffer,
    usage: Option<TokenUsage>,
}

impl UsageTracker {
    pub fn feed(&mut self, chunk: &[u8]) {
        for line in self.buffer.push(chunk) {
            self.ingest_line(line);
        }
    }

    pub fn finish(&mut self) {
        for line in self.buffer.finish() {
            self.ingest_line(line);
        }
    }

    pub fn usage(&self) -> Option<TokenUsage> {
        self.usage
    }

    fn ingest_line(&mut self, line: SseDataLine) {
        let SseDataLine::Json(data) = line else {
            return;
        };
        let Ok(value) = serde_json::from_str::<Value>(&data) else {
            return;
        };
        if let Some(parsed) = extract_usage_from_value(&value) {
            self.usage = Some(
                self.usage
                    .map(|current| current.merge(parsed))
                    .unwrap_or(parsed),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_openai_chat_usage() {
        let body = json!({
            "usage": {"prompt_tokens": 12, "completion_tokens": 34, "total_tokens": 46}
        });
        let usage = extract_usage_from_value(&body).unwrap();
        assert_eq!(usage.input_tokens, 12);
        assert_eq!(usage.output_tokens, 34);
        assert_eq!(usage.total_tokens, 46);
    }

    #[test]
    fn parses_anthropic_usage() {
        let body = json!({
            "usage": {"input_tokens": 8, "output_tokens": 16}
        });
        let usage = extract_usage_from_value(&body).unwrap();
        assert_eq!(usage.input_tokens, 8);
        assert_eq!(usage.output_tokens, 16);
        assert_eq!(usage.total_tokens, 24);
    }

    #[test]
    fn parses_responses_completed_event() {
        let body = json!({
            "type": "response.completed",
            "response": {
                "usage": {"input_tokens": 5, "output_tokens": 7, "total_tokens": 12}
            }
        });
        let usage = extract_usage_from_value(&body).unwrap();
        assert_eq!(usage.total_tokens, 12);
    }

    #[test]
    fn tracker_collects_stream_usage() {
        let mut tracker = UsageTracker::default();
        tracker.feed(b"data: {\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\n");
        tracker.finish();
        let usage = tracker.usage().unwrap();
        assert_eq!(usage.input_tokens, 3);
        assert_eq!(usage.output_tokens, 2);
    }
}

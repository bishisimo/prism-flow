use serde_json::Value;

use crate::gateway::rectifier::sse::{SseBuffer, SseDataLine};
use crate::models::LogContentNode;

#[derive(Debug, Clone, Copy, Default)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

impl TokenUsage {
    pub fn merge(self, other: Self) -> Self {
        Self {
            input_tokens: other.input_tokens.max(self.input_tokens),
            output_tokens: other.output_tokens.max(self.output_tokens),
            total_tokens: other.total_tokens.max(self.total_tokens),
            cache_read_tokens: other.cache_read_tokens.max(self.cache_read_tokens),
            cache_write_tokens: other.cache_write_tokens.max(self.cache_write_tokens),
        }
    }

    /// 归一化 input_tokens 和 total_tokens，使上游 API 的差异在系统内部统一。
    ///
    /// 部分非标准 Provider 上报的 `input_tokens` 不包含 cache（与 Anthropic/OpenAI
    /// 的标准行为相反）。检测条件：`input_tokens < cache_read + cache_write`。
    /// 归一化后 input_tokens 始终表示"总输入（含 cache）"。
    pub fn normalize(mut self) -> Self {
        let cache_total = self.cache_read_tokens + self.cache_write_tokens;
        if cache_total > 0 && self.input_tokens < cache_total {
            self.input_tokens += cache_total;
        }
        self.total_tokens = self.input_tokens + self.output_tokens;
        self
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
    let cache_read = usage
        .get("cache_read_input_tokens")
        .and_then(|v| v.as_u64())
        .or_else(|| {
            usage
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .and_then(|v| v.as_u64())
        })
        .unwrap_or(0);

    let cache_write = usage
        .get("cache_creation_input_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let total = usage
        .get("total_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(input + output);

    Some(
        TokenUsage {
            input_tokens: input,
            output_tokens: output,
            total_tokens: total,
            cache_read_tokens: cache_read,
            cache_write_tokens: cache_write,
        }
        .normalize(),
    )
}

const MAX_TEXT_LEN: usize = 8_000;

/// Combined usage tracker + content capture with a single SseBuffer.
/// Replaces the separate UsageTracker + ResponseContentCapture pair
/// to avoid parsing each SSE line twice.
#[derive(Default)]
pub struct StreamLogCapture {
    buffer: SseBuffer,
    usage: Option<TokenUsage>,
    text: String,
    path: String,
}

impl StreamLogCapture {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            buffer: SseBuffer::default(),
            usage: None,
            text: String::new(),
            path: path.into(),
        }
    }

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

    pub fn content_node(&self) -> Option<LogContentNode> {
        if self.text.is_empty() {
            return None;
        }
        Some(LogContentNode {
            role: Some("assistant".into()),
            kind: if self.path.contains("responses") {
                "response".into()
            } else {
                "message".into()
            },
            label: Some("流式回复".into()),
            text: Some(truncate(&self.text)),
            children: Vec::new(),
        })
    }

    fn ingest_line(&mut self, line: SseDataLine) {
        let SseDataLine::Json(data) = line else {
            return;
        };
        let Ok(value) = serde_json::from_str::<Value>(&data) else {
            return;
        };

        // Extract usage
        if let Some(parsed) = extract_usage_from_value(&value) {
            self.usage = Some(
                self.usage
                    .map(|current| current.merge(parsed))
                    .unwrap_or(parsed),
            );
        }

        // Extract text content
        if let Some(delta) = value
            .pointer("/choices/0/delta/content")
            .and_then(|v| v.as_str())
        {
            self.text.push_str(delta);
        }

        if let Some(delta) = value
            .pointer("/delta/text")
            .and_then(|v| v.as_str())
        {
            self.text.push_str(delta);
        }

        if value.get("type").and_then(|v| v.as_str()) == Some("content_block_delta") {
            if let Some(text) = value
                .pointer("/delta/text")
                .and_then(|v| v.as_str())
            {
                self.text.push_str(text);
            }
        }

        if let Some(text) = value
            .pointer("/response/output_text/delta")
            .and_then(|v| v.as_str())
        {
            self.text.push_str(text);
        }
    }
}

fn truncate(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT_LEN {
        return text.to_string();
    }
    text.chars().take(MAX_TEXT_LEN).collect::<String>() + "…"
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
    fn parses_openai_cached_tokens() {
        let body = json!({
            "usage": {
                "prompt_tokens": 100,
                "completion_tokens": 20,
                "total_tokens": 120,
                "prompt_tokens_details": { "cached_tokens": 40 }
            }
        });
        let usage = extract_usage_from_value(&body).unwrap();
        assert_eq!(usage.cache_read_tokens, 40);
    }

    #[test]
    fn parses_anthropic_cache_fields() {
        let body = json!({
            "usage": {
                "input_tokens": 500,
                "output_tokens": 50,
                "cache_read_input_tokens": 200,
                "cache_creation_input_tokens": 100
            }
        });
        let usage = extract_usage_from_value(&body).unwrap();
        assert_eq!(usage.cache_read_tokens, 200);
        assert_eq!(usage.cache_write_tokens, 100);
    }

    #[test]
    fn tracker_collects_stream_usage() {
        let mut cap = StreamLogCapture::new("/v1/chat/completions");
        cap.feed(b"data: {\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\n");
        cap.finish();
        let usage = cap.usage().unwrap();
        assert_eq!(usage.input_tokens, 3);
        assert_eq!(usage.output_tokens, 2);
    }
}

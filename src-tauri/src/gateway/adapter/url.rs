//! 上游 base_url 规范化：OpenAI / Anthropic 均保证以 `/v1` 结尾后再拼接路径。
//!
//! new-api 等网关通常只暴露 `/v1/chat/completions` 与 `/v1/messages`；
//! 若用户填写 `http://host:3000`，Anthropic 侧会自动补 `/v1`，OpenAI 侧也必须一致。

/// 规范化 OpenAI 兼容 base（结果不含尾斜杠，且以 `/v1` 结尾）。
pub fn normalize_openai_base(base_url: &str) -> String {
    ensure_v1_suffix(base_url)
}

/// 规范化 Anthropic 兼容 base（结果不含尾斜杠，且以 `/v1` 结尾）。
pub fn normalize_anthropic_base(base_url: &str) -> String {
    ensure_v1_suffix(base_url)
}

fn ensure_v1_suffix(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.ends_with("/v1") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1")
    }
}

/// OpenAI Chat Completions 完整探测/转发 URL。
pub fn openai_chat_completions_url(base_url: &str) -> String {
    format!("{}/chat/completions", normalize_openai_base(base_url))
}

/// OpenAI Responses 完整探测 URL。
pub fn openai_responses_url(base_url: &str) -> String {
    format!("{}/responses", normalize_openai_base(base_url))
}

/// Anthropic Messages 完整探测/转发 URL。
pub fn anthropic_messages_url(base_url: &str) -> String {
    format!("{}/messages", normalize_anthropic_base(base_url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_appends_v1_like_anthropic() {
        assert_eq!(
            normalize_openai_base("http://127.0.0.1:3000"),
            "http://127.0.0.1:3000/v1"
        );
        assert_eq!(
            normalize_openai_base("http://127.0.0.1:3000/v1"),
            "http://127.0.0.1:3000/v1"
        );
        assert_eq!(
            normalize_openai_base("http://127.0.0.1:3000/v1/"),
            "http://127.0.0.1:3000/v1"
        );
        assert_eq!(
            openai_chat_completions_url("http://host:3000"),
            "http://host:3000/v1/chat/completions"
        );
        assert_eq!(
            anthropic_messages_url("http://host:3000"),
            "http://host:3000/v1/messages"
        );
    }
}

/// 截断文本到指定字符数，超出时追加 "…"。
pub fn truncate_str(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    format!("{}…", text.chars().take(max_chars).collect::<String>())
}

/// 将 `Option<String>` 转换为 `Option<&str>`，同时 trim 并过滤空值。
pub fn non_empty_option(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

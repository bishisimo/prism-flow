use axum::http::HeaderMap;

use crate::models::RouteContext;

/// 从请求头读取首个非空值；HeaderMap 名称匹配不区分大小写。
fn header_value(headers: &HeaderMap, names: &[&str]) -> Option<String> {
    for name in names {
        if let Some(value) = headers
            .get(*name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(value.to_string());
        }
    }
    None
}

pub fn route_context_from_headers(headers: &HeaderMap, inferred_client: Option<&str>) -> RouteContext {
    let client = headers
        .get("x-code-flow-client")
        .or_else(|| headers.get("x-codeflow-client"))
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or_else(|| inferred_client.map(str::to_string));

    let profile = headers
        .get("x-code-flow-profile")
        .or_else(|| headers.get("x-codeflow-profile"))
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let workspace = headers
        .get("x-code-flow-workspace")
        .or_else(|| headers.get("x-codeflow-workspace"))
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let cc_session = header_value(headers, &["x-claude-code-session-id"]);
    let codex_session = header_value(headers, &["session-id", "session_id"]);
    let session_id = match inferred_client {
        Some("codex") => codex_session.or(cc_session),
        Some("claude-code") => cc_session.or(codex_session),
        _ => cc_session.or(codex_session),
    };

    let thread_id = header_value(headers, &["thread-id", "thread_id"]);

    RouteContext {
        client,
        profile,
        workspace,
        session_id,
        thread_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;

    #[test]
    fn parses_claude_code_session_header() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-claude-code-session-id",
            "cc-sess-1".parse().unwrap(),
        );
        let ctx = route_context_from_headers(&headers, Some("claude-code"));
        assert_eq!(ctx.session_id.as_deref(), Some("cc-sess-1"));
        assert!(ctx.thread_id.is_none());
    }

    #[test]
    fn parses_codex_session_and_thread_headers() {
        let mut headers = HeaderMap::new();
        headers.insert("session-id", "codex-sess-1".parse().unwrap());
        headers.insert("thread-id", "thread-1".parse().unwrap());
        let ctx = route_context_from_headers(&headers, Some("codex"));
        assert_eq!(ctx.session_id.as_deref(), Some("codex-sess-1"));
        assert_eq!(ctx.thread_id.as_deref(), Some("thread-1"));
    }

    #[test]
    fn codex_client_prefers_codex_session_over_cc_header() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-claude-code-session-id",
            "cc-sess".parse().unwrap(),
        );
        headers.insert("session_id", "codex-sess".parse().unwrap());
        let ctx = route_context_from_headers(&headers, Some("codex"));
        assert_eq!(ctx.session_id.as_deref(), Some("codex-sess"));
    }
}

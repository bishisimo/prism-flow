use crate::error::{AppError, AppResult};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use uuid::Uuid;

/// Provider metadata lives in ordinary config. Authentication stays in the vault.
pub fn request_headers(rows: &[(String, String)], session: Option<&str>) -> AppResult<HeaderMap> {
    let mut headers = HeaderMap::new();
    let mut fallback = None;
    for (index, (key, raw)) in rows.iter().enumerate() {
        let error = |reason: &str| AppError::Message(format!("第 {} 个请求头{reason}", index + 1));
        let name = HeaderName::from_bytes(key.trim().as_bytes()).map_err(|_| error("名称无效"))?;
        if matches!(
            name.as_str(),
            "authorization"
                | "proxy-authorization"
                | "x-api-key"
                | "api-key"
                | "cookie"
                | "host"
                | "connection"
                | "upgrade"
                | "transfer-encoding"
                | "content-length"
                | "content-type"
                | "content-encoding"
                | "trailer"
                | "te"
                | "keep-alive"
                | "proxy-connection"
        ) {
            return Err(error("由网关管理，请使用其他名称"));
        }
        if headers.contains_key(&name) {
            return Err(error("名称重复"));
        }
        if raw.trim().is_empty() || raw.contains(['\r', '\n']) {
            return Err(error("值不能为空或包含换行"));
        }
        let value = if raw.trim() == "{session_id}" {
            session.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
                fallback
                    .get_or_insert_with(|| Uuid::new_v4().to_string())
                    .as_str()
            })
        } else {
            raw.trim()
        };
        let value = HeaderValue::from_str(value).map_err(|_| error("值无效"))?;
        headers.insert(name, value);
    }
    Ok(headers)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expands_session_and_preserves_static_values() {
        let rows = [
            ("User-Agent".into(), "prism-flow/1".into()),
            ("x-opencode-session".into(), "{session_id}".into()),
        ];
        let h = request_headers(&rows, Some("thread-42")).unwrap();
        assert_eq!(h["user-agent"], "prism-flow/1");
        assert_eq!(h["x-opencode-session"], "thread-42");
        let generated = request_headers(&rows, None).unwrap();
        assert!(Uuid::parse_str(generated["x-opencode-session"].to_str().unwrap()).is_ok());
    }
    #[test]
    fn rejects_unsafe_or_duplicate_headers() {
        for key in [
            "Host",
            "AUTHORIZATION",
            "X-Api-Key",
            "Content-Length",
            "bad key",
            "X-Test",
        ] {
            assert!(request_headers(
                &[("x-test".into(), "a".into()), (key.into(), "b".into())],
                None
            )
            .is_err());
        }
        assert!(request_headers(&[("x-test".into(), "a\r\nb".into())], None).is_err());
    }
}

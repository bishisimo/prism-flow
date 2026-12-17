use super::ChannelCtx;
use crate::error::{AppError, AppResult};
use crate::gateway::adapter::url::normalize_openai_base;
use crate::models::{QuotaMeter, QuotaPeriod};
use serde::Deserialize;

/// The inference endpoints have an extra protocol segment before /v1.
pub fn control_base(base_url: &str) -> String {
    let base = normalize_openai_base(base_url);
    match base
        .strip_suffix("/openai/v1")
        .or_else(|| base.strip_suffix("/anthropic/v1"))
    {
        Some(root) => format!("{root}/v1"),
        None => base,
    }
}

#[derive(Deserialize)]
struct UsageResponse {
    usage: Usage,
}

#[derive(Deserialize)]
struct Usage {
    rolling: Option<Meter>,
    daily: Option<Meter>,
    weekly: Option<Meter>,
    monthly: Option<Meter>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meter {
    percent: u8,
    status: Status,
    resets_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Ok,
    RateLimited,
}

fn parse_usage(bytes: &[u8]) -> AppResult<Vec<QuotaMeter>> {
    let usage = serde_json::from_slice::<UsageResponse>(bytes)
        .map_err(|_| AppError::Message("无法解析 OpenCode Go 套餐额度".into()))?
        .usage;
    let mut meters = Vec::new();
    for (period, entry) in [
        (QuotaPeriod::Rolling { hours: 5 }, usage.rolling),
        (QuotaPeriod::Daily, usage.daily),
        (QuotaPeriod::Weekly, usage.weekly),
        (QuotaPeriod::Monthly, usage.monthly),
    ] {
        let Some(entry) = entry else { continue };
        if entry.percent > 100 {
            return Err(AppError::Message("套餐使用比例超出范围".into()));
        }
        meters.push(QuotaMeter {
            period,
            used_percent: entry.percent,
            limited: matches!(entry.status, Status::RateLimited),
            resets_at: entry.resets_at,
        });
    }
    if meters.is_empty() {
        return Err(AppError::Message("上游未返回套餐额度".into()));
    }
    Ok(meters)
}

pub async fn go_usage(ctx: &ChannelCtx<'_>) -> AppResult<Vec<QuotaMeter>> {
    let url = format!("{}/usage", control_base(&ctx.provider.base_url));
    let response = ctx
        .http
        .get(url)
        .bearer_auth(ctx.api_key)
        .headers(super::request_headers(&ctx.provider.request_headers, None)?)
        .send()
        .await?;
    match response.status().as_u16() {
        200 => parse_usage(&response.bytes().await?),
        401 => Err(AppError::Message("OpenCode Go API Key 无效".into())),
        403 => Err(AppError::Message(
            "当前密钥没有可用的 OpenCode Go 订阅权限".into(),
        )),
        status => Err(AppError::Message(format!(
            "查询 OpenCode Go 套餐额度失败（HTTP {status}）"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn control_paths_keep_the_plan() {
        assert_eq!(
            control_base("https://opencode.ai/inference/go/openai/v1/"),
            "https://opencode.ai/inference/go/v1"
        );
        assert_eq!(
            control_base("https://opencode.ai/inference/anthropic/v1"),
            "https://opencode.ai/inference/v1"
        );
    }
    #[test]
    fn rolling_is_not_daily() {
        let meters = parse_usage(
            br#"{"usage":{
            "rolling":{"status":"ok","percent":30,"resetsAt":"2026-11-21T15:00:00.000Z"},
            "weekly":{"status":"rate-limited","percent":100,"resetsAt":"2026-11-23T00:00:00Z"},
            "monthly":{"status":"ok","percent":50,"resetsAt":"2026-12-01T00:00:00Z"}}}"#,
        )
        .unwrap();
        assert_eq!(meters.len(), 3);
        assert!(matches!(
            meters[0].period,
            QuotaPeriod::Rolling { hours: 5 }
        ));
        assert!(meters[1].limited);
        assert_eq!(meters[2].used_percent, 50);
        let daily = parse_usage(
            br#"{"usage":{"daily":{"status":"ok","percent":0,"resetsAt":"2026-12-01T00:00:00Z"}}}"#,
        )
        .unwrap();
        assert!(matches!(daily[0].period, QuotaPeriod::Daily));
        assert!(parse_usage(br#"{"usage":{}}"#).is_err());
        assert!(parse_usage(br#"{"usage":{"daily":{"status":"ok","percent":101,"resetsAt":"2026-12-01T00:00:00Z"}}}"#).is_err());
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    use crate::channel::{account_info, list_remote_models};
    use crate::models::{ChannelKind, Provider, ProviderProtocol};
    use axum::{http::HeaderMap, routing::get, Json, Router};
    use serde_json::json;

    #[tokio::test]
    async fn go_queries_use_control_paths_and_provider_headers() {
        let app = Router::new()
            .route("/go/v1/usage", get(|headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], "Bearer test-key");
                assert_eq!(headers["user-agent"], "prism-flow/test");
                Json(json!({"usage":{"weekly":{"status":"ok","percent":45,"resetsAt":"2026-12-21T00:00:00Z"}}}))
            }))
            .route("/go/v1/models", get(|headers: HeaderMap| async move {
                assert_eq!(headers["user-agent"], "prism-flow/test");
                Json(json!({"data":[{"id":"a","type":"chat"},{"id":"b","type":"embedding"}]}))
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider = Provider {
            id: "test".into(),
            name: "Go".into(),
            base_url: format!("http://{}/go/openai/v1", listener.local_addr().unwrap()),
            protocol: ProviderProtocol::OpenAiCompatible,
            capabilities: Default::default(),
            enabled: true,
            has_api_key: true,
            proxy_url: None,
            channel_kind: Some(ChannelKind::OpencodeGo),
            request_headers: vec![("user-agent".into(), "prism-flow/test".into())],
        };
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let ctx = ChannelCtx {
            provider: &provider,
            http: &http,
            api_key: "test-key",
        };
        let account = serde_json::to_value(account_info(&ctx).await.unwrap()).unwrap();
        assert_eq!(account["kind"], "quota");
        assert_eq!(account["meters"][0]["period"]["unit"], "weekly");
        let models = list_remote_models(&ctx).await.unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "a");
        server.abort();
    }
}

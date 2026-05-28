use std::time::Instant;

use chrono::Utc;
use reqwest::Client;
use serde_json::Value;
use uuid::Uuid;

use crate::gateway::{apply_usage, extract_usage_from_json, log_capture};
use crate::models::{
    ClaudeModelTier, ModelTestResult, Provider, ProviderProtocol, ProviderTestResult,
    RequestLogDetailPayload, RequestLogEntry, ResolvedRoute,
};

const PROBE_PROMPT: &str = "ping";
const CLIENT_PROVIDER_TEST: &str = "provider-test";
const CLIENT_PROVIDER_TEST_DRAFT: &str = "provider-test-draft";

pub struct ProviderProbeOutcome {
    pub result: ProviderTestResult,
    pub log: Option<(RequestLogEntry, RequestLogDetailPayload)>,
}

pub async fn test_provider_upstream(
    provider: &Provider,
    api_key: &str,
    is_draft: bool,
) -> ProviderProbeOutcome {
    let client_label = if is_draft {
        CLIENT_PROVIDER_TEST_DRAFT
    } else {
        CLIENT_PROVIDER_TEST
    };

    if api_key.trim().is_empty() {
        return ProviderProbeOutcome {
            result: ProviderTestResult {
                ok: false,
                latency_ms: 0,
                message: "未配置 API Key".into(),
                models: Vec::new(),
                probe: None,
                model_results: Vec::new(),
            },
            log: None,
        };
    }

    if !provider.enabled {
        return ProviderProbeOutcome {
            result: ProviderTestResult {
                ok: false,
                latency_ms: 0,
                message: "Provider 已禁用".into(),
                models: Vec::new(),
                probe: None,
                model_results: Vec::new(),
            },
            log: None,
        };
    }

    let started = Instant::now();
    let client = Client::new();

    probe_chat_request(&client, provider, api_key, started, client_label).await
}

fn build_probe_record(
    provider: &Provider,
    client: &str,
    url: &str,
    model: &str,
    request_body: &Value,
    status: u16,
    latency_ms: u64,
    response_body: &str,
    transport_error: Option<String>,
) -> (RequestLogEntry, RequestLogDetailPayload) {
    let path = url_path(url);
    let route = ResolvedRoute {
        provider_id: provider.id.clone(),
        model: model.to_string(),
        profile_id: None,
        profile_name: None,
        workspace: None,
        client: Some(client.to_string()),
        client_session_id: None,
        thread_id: None,
    };
    let body_bytes = serde_json::to_vec(request_body).unwrap_or_default();
    let mut detail = log_capture::capture_request(&path, &body_bytes, &route);
    if !response_body.is_empty() {
        detail.response = log_capture::capture_response(&path, response_body.as_bytes());
    }

    let mut entry = RequestLogEntry {
        id: Uuid::new_v4().to_string(),
        timestamp: Utc::now().to_rfc3339(),
        method: "POST".into(),
        path,
        client: Some(client.to_string()),
        workspace: None,
        profile_id: None,
        provider_id: Some(provider.id.clone()),
        model: Some(model.to_string()),
        status,
        latency_ms,
        error: transport_error.or_else(|| {
            if status >= 400 || status == 0 {
                Some(format_http_error(status, response_body))
            } else {
                None
            }
        }),
        input_tokens: None,
        output_tokens: None,
        total_tokens: None,
        cache_read_tokens: None,
        cache_write_tokens: None,
        estimated_cost_usd: None,
        conversation_key: detail.analysis.conversation_key.clone(),
        client_session_id: route.client_session_id.clone(),
        thread_id: route.thread_id.clone(),
        message_count: detail.analysis.message_count,
        turn_number: detail.analysis.turn_number,
        is_multi_turn: detail.analysis.is_multi_turn,
        upstream_connect_ms: None,
        ttft_ms: None,
    };

    if (200..300).contains(&status) {
        if let Some(usage) = extract_usage_from_json(response_body.as_bytes()) {
            apply_usage(&mut entry, usage);
        }
    }

    (entry, detail)
}

fn url_path(url: &str) -> String {
    reqwest::Url::parse(url)
        .map(|parsed| parsed.path().to_string())
        .unwrap_or_else(|_| url.to_string())
}

fn build_openai_chat_probe(
    provider: &Provider,
    api_key: &str,
    model: &str,
) -> Result<(String, Value, Vec<(&'static str, String)>), String> {
    let url = format!("{}/chat/completions", normalize_openai_base(&provider.base_url));
    let body = serde_json::json!({
        "model": model,
        "messages": [{ "role": "user", "content": PROBE_PROMPT }],
        "max_tokens": 1,
        "stream": false
    });
    let headers = vec![("Authorization", format!("Bearer {api_key}"))];
    Ok((url, body, headers))
}

fn build_openai_responses_probe(
    provider: &Provider,
    api_key: &str,
    model: &str,
) -> Result<(String, Value, Vec<(&'static str, String)>), String> {
    let url = format!("{}/responses", normalize_openai_base(&provider.base_url));
    let body = serde_json::json!({
        "model": model,
        "input": PROBE_PROMPT,
        "max_output_tokens": 1,
        "stream": false
    });
    let headers = vec![("Authorization", format!("Bearer {api_key}"))];
    Ok((url, body, headers))
}

fn build_anthropic_chat_probe(
    provider: &Provider,
    api_key: &str,
    model: &str,
) -> Result<(String, Value, Vec<(&'static str, String)>), String> {
    let url = format!("{}/messages", normalize_anthropic_base(&provider.base_url));
    let body = serde_json::json!({
        "model": model,
        "max_tokens": 1,
        "messages": [{ "role": "user", "content": PROBE_PROMPT }]
    });
    let headers = vec![
        ("x-api-key", api_key.to_string()),
        ("anthropic-version", "2023-06-01".to_string()),
    ];
    Ok((url, body, headers))
}

fn normalize_openai_base(base_url: &str) -> String {
    base_url.trim_end_matches('/').to_string()
}

fn normalize_anthropic_base(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1")
    }
}

fn should_fallback_to_responses(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("http 404")
        || lower.contains("http 405")
        || lower.contains("not found")
        || lower.contains("unknown url")
        || lower.contains("does not exist")
        || lower.contains("chat/completions")
}

fn all_probe_models(provider: &Provider) -> Vec<String> {
    let mut models = Vec::new();
    if provider.protocol == ProviderProtocol::AnthropicCompatible {
        for tier in [
            ClaudeModelTier::Default,
            ClaudeModelTier::Sonnet,
            ClaudeModelTier::Opus,
            ClaudeModelTier::Haiku,
        ] {
            if let Some(alias) = provider
                .models
                .iter()
                .find(|entry| entry.tier.as_ref() == Some(&tier))
            {
                let id = alias.upstream_id.clone().unwrap_or_else(|| alias.registry_id.clone());
                if !id.is_empty() && !models.contains(&id) {
                    models.push(id);
                }
            }
        }
    }
    for alias in &provider.models {
        let id = alias.upstream_id.clone().unwrap_or_else(|| alias.registry_id.clone());
        if !id.is_empty() && !models.contains(&id) {
            models.push(id);
        }
    }
    models
}

async fn probe_chat_request(
    client: &Client,
    provider: &Provider,
    api_key: &str,
    started: Instant,
    client_label: &'static str,
) -> ProviderProbeOutcome {
    let models = all_probe_models(provider);
    if models.is_empty() {
        return ProviderProbeOutcome {
            result: ProviderTestResult {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                message: "请至少配置一个上游模型 ID 后再测试".into(),
                models: Vec::new(),
                probe: None,
                model_results: Vec::new(),
            },
            log: None,
        };
    }

    let primary_model = &models[0];
    let mut model_results: Vec<ModelTestResult> = Vec::new();
    let mut first_log: Option<(RequestLogEntry, RequestLogDetailPayload)> = None;
    let mut first_probe: Option<String> = None;

    for model in &models {
        let probe_start = Instant::now();
        let (probe_result, log) = match provider.protocol {
            ProviderProtocol::OpenAiCompatible => {
                probe_single_openai(client, provider, api_key, model, client_label).await
            }
            ProviderProtocol::AnthropicCompatible => {
                probe_single_anthropic(client, provider, api_key, model, client_label).await
            }
        };
        let _probe_ms = probe_start.elapsed().as_millis() as u64;

        model_results.push(ModelTestResult {
            model: model.clone(),
            ok: probe_result.ok,
            latency_ms: probe_result.latency_ms,
            status: probe_result.status,
            upstream_connect_ms: probe_result.upstream_connect_ms,
            ttft_ms: probe_result.ttft_ms,
            error: if probe_result.ok { None } else { Some(probe_result.message.clone()) },
        });

        if first_log.is_none() && log.is_some() {
            first_log = log;
            first_probe = probe_result.probe.clone();
        }
    }

    let any_ok = model_results.iter().any(|r| r.ok);
    let total_ms = started.elapsed().as_millis() as u64;
    let primary_result = model_results.iter().find(|r| &r.model == primary_model);

    let message = if models.len() == 1 {
        let r = &model_results[0];
        if r.ok {
            format!("对话探测成功（{} · {}）", first_probe.as_deref().unwrap_or("chat"), r.model)
        } else {
            r.error.clone().unwrap_or_else(|| "探测失败".into())
        }
    } else {
        let ok_count = model_results.iter().filter(|r| r.ok).count();
        format!("模型测试 {}/{} 成功", ok_count, models.len())
    };

    ProviderProbeOutcome {
        result: ProviderTestResult {
            ok: any_ok,
            latency_ms: primary_result.map(|r| r.latency_ms).unwrap_or(total_ms),
            message,
            models: models.clone(),
            probe: first_probe,
            model_results,
        },
        log: first_log,
    }
}

struct SingleProbeResult {
    ok: bool,
    latency_ms: u64,
    status: u16,
    upstream_connect_ms: Option<u64>,
    ttft_ms: Option<u64>,
    message: String,
    probe: Option<String>,
}

async fn probe_single_openai(
    client: &Client,
    provider: &Provider,
    api_key: &str,
    model: &str,
    client_label: &str,
) -> (SingleProbeResult, Option<(RequestLogEntry, RequestLogDetailPayload)>) {
    let started = Instant::now();
    let (chat_url, chat_body, chat_headers) = match build_openai_chat_probe(provider, api_key, model) {
        Ok(parts) => parts,
        Err(message) => {
            return (SingleProbeResult {
                ok: false, latency_ms: 0, status: 0,
                upstream_connect_ms: None, ttft_ms: None,
                message, probe: Some("chat".into()),
            }, None);
        }
    };

    let (result, log) = send_probe(client, provider, client_label, &chat_url, chat_body, chat_headers, model, started, "chat").await;
    if result.ok {
        return (result, log);
    }
    if !should_fallback_to_responses(&result.message) {
        return (result, log);
    }

    let (resp_url, resp_body, resp_headers) = match build_openai_responses_probe(provider, api_key, model) {
        Ok(parts) => parts,
        Err(message) => {
            return (SingleProbeResult {
                ok: false, latency_ms: started.elapsed().as_millis() as u64, status: 0,
                upstream_connect_ms: None, ttft_ms: None,
                message, probe: Some("responses".into()),
            }, log);
        }
    };
    let (mut resp_result, resp_log) = send_probe(client, provider, client_label, &resp_url, resp_body, resp_headers, model, started, "responses").await;
    if !resp_result.ok {
        resp_result.message = format!("对话探测失败（chat: {}；responses: {}）", result.message, resp_result.message);
    }
    (resp_result, resp_log.or(log))
}

async fn probe_single_anthropic(
    client: &Client,
    provider: &Provider,
    api_key: &str,
    model: &str,
    client_label: &str,
) -> (SingleProbeResult, Option<(RequestLogEntry, RequestLogDetailPayload)>) {
    let started = Instant::now();
    let (url, body, headers) = match build_anthropic_chat_probe(provider, api_key, model) {
        Ok(parts) => parts,
        Err(message) => {
            return (SingleProbeResult {
                ok: false, latency_ms: 0, status: 0,
                upstream_connect_ms: None, ttft_ms: None,
                message, probe: Some("chat".into()),
            }, None);
        }
    };
    send_probe(client, provider, client_label, &url, body, headers, model, started, "chat").await
}

async fn send_probe(
    client: &Client,
    provider: &Provider,
    client_label: &str,
    url: &str,
    body: Value,
    headers: Vec<(&str, String)>,
    model: &str,
    started: Instant,
    probe: &str,
) -> (SingleProbeResult, Option<(RequestLogEntry, RequestLogDetailPayload)>) {
    let connect_start = Instant::now();
    let mut request = client.post(url).json(&body);
    for (name, value) in &headers {
        request = request.header(*name, value);
    }

    let response = match request.send().await {
        Ok(r) => r,
        Err(err) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            let connect_ms = connect_start.elapsed().as_millis() as u64;
            let log = build_probe_record(provider, client_label, url, model, &body, 0, latency_ms, "", Some(err.to_string()));
            return (SingleProbeResult {
                ok: false, latency_ms, status: 0,
                upstream_connect_ms: Some(connect_ms), ttft_ms: Some(connect_ms),
                message: err.to_string(), probe: Some(probe.into()),
            }, Some(log));
        }
    };

    let status = response.status().as_u16();
    let connect_ms = connect_start.elapsed().as_millis() as u64;
    let response_body = response.text().await.unwrap_or_default();
    let latency_ms = started.elapsed().as_millis() as u64;
    let log = build_probe_record(provider, client_label, url, model, &body, status, latency_ms, &response_body, None);

    if (200..300).contains(&status) {
        (SingleProbeResult {
            ok: true, latency_ms, status,
            upstream_connect_ms: Some(connect_ms), ttft_ms: Some(connect_ms),
            message: format!("对话探测成功（{probe} · {model}）"),
            probe: Some(probe.into()),
        }, Some(log))
    } else {
        let message = format_http_error(status, &response_body);
        (SingleProbeResult {
            ok: false, latency_ms, status,
            upstream_connect_ms: Some(connect_ms), ttft_ms: Some(connect_ms),
            message, probe: Some(probe.into()),
        }, Some(log))
    }
}

fn format_http_error(status: u16, body: &str) -> String {
    let detail = extract_error_message(body);
    if detail.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {detail}")
    }
}

fn extract_error_message(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        for key in ["message", "error", "detail"] {
            if let Some(message) = value.get(key).and_then(Value::as_str) {
                return truncate(message, 240);
            }
            if let Some(error) = value.get(key) {
                if let Some(message) = error.get("message").and_then(Value::as_str) {
                    return truncate(message, 240);
                }
                if let Some(message) = error.as_str() {
                    return truncate(message, 240);
                }
            }
        }
    }

    truncate(body.trim(), 240)
}

fn truncate(input: &str, max: usize) -> String {
    if input.chars().count() <= max {
        return input.to_string();
    }
    input.chars().take(max).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ModelAlias;

    fn make_test_alias(registry_id: &str, tier: Option<ClaudeModelTier>) -> ModelAlias {
        ModelAlias {
            registry_id: registry_id.into(),
            upstream_id: None,
            tier,
            is_customized: false,
            pricing: None,
            max_context: None,
        }
    }

    #[test]
    fn picks_anthropic_default_tier_first() {
        let provider = Provider {
            id: "p1".into(),
            name: "Anthropic".into(),
            protocol: ProviderProtocol::AnthropicCompatible,
            base_url: "https://api.anthropic.com".into(),
            models: vec![
                make_test_alias("claude-haiku-id", Some(ClaudeModelTier::Haiku)),
                make_test_alias("claude-default-id", Some(ClaudeModelTier::Default)),
            ],
            capabilities: Default::default(),
            enabled: true,
            has_api_key: true,
        };

        let models = all_probe_models(&provider);
        assert_eq!(models.first().map(|s| s.as_str()), Some("claude-default-id"));
    }

    #[test]
    fn openai_chat_probe_matches_gateway_base_url() {
        let provider = Provider {
            id: "p1".into(),
            name: "OpenAI".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://api.example.com/v1".into(),
            models: vec![make_test_alias("gpt-4o", None)],
            capabilities: Default::default(),
            enabled: true,
            has_api_key: true,
        };

        let (url, body, _) =
            build_openai_chat_probe(&provider, "sk-test", "gpt-4o").expect("request");
        assert_eq!(url, "https://api.example.com/v1/chat/completions");
        assert_eq!(body["messages"][0]["content"], PROBE_PROMPT);
        assert_eq!(body["max_tokens"], 1);
    }

    #[test]
    fn anthropic_chat_probe_appends_v1_when_missing() {
        let provider = Provider {
            id: "p1".into(),
            name: "Anthropic".into(),
            protocol: ProviderProtocol::AnthropicCompatible,
            base_url: "https://api.anthropic.com".into(),
            models: vec![make_test_alias("claude-sonnet", Some(ClaudeModelTier::Sonnet))],
            capabilities: Default::default(),
            enabled: true,
            has_api_key: true,
        };

        let (url, body, _) =
            build_anthropic_chat_probe(&provider, "sk-test", "claude-sonnet").expect("request");
        assert_eq!(url, "https://api.anthropic.com/v1/messages");
        assert_eq!(body["messages"][0]["content"], PROBE_PROMPT);
    }

    #[test]
    fn responses_fallback_triggers_on_404() {
        assert!(should_fallback_to_responses("HTTP 404: Not Found"));
        assert!(!should_fallback_to_responses("HTTP 401: invalid api key"));
    }

    #[test]
    fn probe_log_uses_url_path_and_client_label() {
        let provider = Provider {
            id: "p1".into(),
            name: "OpenAI".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://api.example.com/v1".into(),
            models: vec![],
            capabilities: Default::default(),
            enabled: true,
            has_api_key: true,
        };

        let body = serde_json::json!({
            "model": "gpt-4o",
            "messages": [{"role": "user", "content": "ping"}]
        });
        let (entry, detail) = build_probe_record(
            &provider,
            CLIENT_PROVIDER_TEST,
            "https://api.example.com/v1/chat/completions",
            "gpt-4o",
            &body,
            200,
            42,
            r#"{"usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}}"#,
            None,
        );

        assert_eq!(entry.path, "/v1/chat/completions");
        assert_eq!(entry.client.as_deref(), Some(CLIENT_PROVIDER_TEST));
        assert_eq!(entry.provider_id.as_deref(), Some("p1"));
        assert_eq!(entry.total_tokens, Some(4));
        assert_eq!(detail.request_messages.len(), 1);
    }
}

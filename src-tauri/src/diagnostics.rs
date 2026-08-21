use std::time::Instant;

use chrono::Utc;
use reqwest::Client;

use crate::error::AppResult;
use crate::models::{Provider, RouteContext, SelfCheckCommand, SelfCheckItem, SelfCheckReport};
use crate::state::SharedState;

pub async fn run_self_check(
    state: &SharedState,
    include_upstream: bool,
) -> AppResult<SelfCheckReport> {
    let gateway = state.gateway_status();
    let mut checks = Vec::new();

    checks.push(check_gateway_running(gateway.running));

    if gateway.running {
        checks.push(
            check_http_get("health", "GET /health", &format!("{}/health", gateway.url)).await,
        );
        checks.push(
            check_http_get(
                "models",
                "GET /v1/models",
                &format!("{}/v1/models", gateway.url),
            )
            .await,
        );
    } else {
        checks.push(SelfCheckItem {
            id: "health".into(),
            name: "GET /health".into(),
            ok: false,
            latency_ms: 0,
            message: "Gateway 未运行，跳过 HTTP 探针".into(),
        });
        checks.push(SelfCheckItem {
            id: "models".into(),
            name: "GET /v1/models".into(),
            ok: false,
            latency_ms: 0,
            message: "Gateway 未运行，跳过 HTTP 探针".into(),
        });
    }

    checks.push(check_default_provider(state));
    checks.extend(check_provider_keys(state));

    if include_upstream {
        checks.extend(check_providers_upstream(state).await);
    }

    checks.push(check_route_resolve(state));

    let ok = checks.iter().all(|c| c.ok);
    Ok(SelfCheckReport {
        ok,
        timestamp: Utc::now().to_rfc3339(),
        gateway_url: gateway.url.clone(),
        shell_commands: shell_commands(&gateway.url),
        checks,
    })
}

pub fn shell_commands(gateway_url: &str) -> Vec<SelfCheckCommand> {
    vec![
        SelfCheckCommand {
            name: "健康检查".into(),
            command: format!("curl -sS '{gateway_url}/health' | jq ."),
        },
        SelfCheckCommand {
            name: "模型列表".into(),
            command: format!("curl -sS '{gateway_url}/v1/models' | jq ."),
        },
        SelfCheckCommand {
            name: "诊断报告".into(),
            command: format!("curl -sS '{gateway_url}/v1/diagnostics' | jq ."),
        },
        SelfCheckCommand {
            name: "诊断报告（含上游）".into(),
            command: format!("curl -sS '{gateway_url}/v1/diagnostics?upstream=true' | jq ."),
        },
        SelfCheckCommand {
            name: "路由探针（Codex）".into(),
            command: format!(
                "curl -sS '{gateway_url}/v1/chat/completions' \\\n  -H 'Content-Type: application/json' \\\n  -H 'X-Prism-Flow-Client: codex' \\\n  -d '{{\"model\":\"gpt-4o\",\"messages\":[{{\"role\":\"user\",\"content\":\"ping\"}}],\"max_tokens\":5}}' | jq ."
            ),
        },
        SelfCheckCommand {
            name: "路由探针（Claude Code）".into(),
            command: format!(
                "curl -sS '{gateway_url}/anthropic/v1/messages' \\\n  -H 'Content-Type: application/json' \\\n  -H 'X-Prism-Flow-Client: claude-code' \\\n  -d '{{\"model\":\"claude-sonnet-4-20250514\",\"max_tokens\":5,\"messages\":[{{\"role\":\"user\",\"content\":\"ping\"}}]}}' | jq ."
            ),
        },
    ]
}

pub async fn probe_provider_upstream(
    provider: &Provider,
    api_key: &str,
    is_draft: bool,
    client: &Client,
) -> crate::provider_test::ProviderProbeOutcome {
    crate::provider_test::test_provider_upstream(provider, api_key, is_draft, client).await
}

fn check_gateway_running(running: bool) -> SelfCheckItem {
    SelfCheckItem {
        id: "gateway".into(),
        name: "Gateway 进程".into(),
        ok: running,
        latency_ms: 0,
        message: if running {
            "Gateway 正在运行".into()
        } else {
            "Gateway 未运行".into()
        },
    }
}

async fn check_http_get(id: &str, name: &str, url: &str) -> SelfCheckItem {
    let started = Instant::now();
    let client = Client::new();

    match client.get(url).send().await {
        Ok(resp) if resp.status().is_success() => SelfCheckItem {
            id: id.into(),
            name: name.into(),
            ok: true,
            latency_ms: started.elapsed().as_millis() as u64,
            message: format!("HTTP {}", resp.status()),
        },
        Ok(resp) => SelfCheckItem {
            id: id.into(),
            name: name.into(),
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            message: format!("HTTP {}", resp.status()),
        },
        Err(err) => SelfCheckItem {
            id: id.into(),
            name: name.into(),
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            message: err.to_string(),
        },
    }
}

fn check_default_provider(state: &SharedState) -> SelfCheckItem {
    let started = Instant::now();
    match state.config.read(|c| c.default_provider_id.clone()) {
        Some(id) => match state.get_provider(&id) {
            Ok(provider) if provider.enabled => SelfCheckItem {
                id: "default_provider".into(),
                name: "默认 Provider".into(),
                ok: true,
                latency_ms: started.elapsed().as_millis() as u64,
                message: format!("{} ({})", provider.name, id),
            },
            Ok(_) => SelfCheckItem {
                id: "default_provider".into(),
                name: "默认 Provider".into(),
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                message: format!("默认 Provider {id} 已禁用"),
            },
            Err(err) => SelfCheckItem {
                id: "default_provider".into(),
                name: "默认 Provider".into(),
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                message: err.to_string(),
            },
        },
        None => SelfCheckItem {
            id: "default_provider".into(),
            name: "默认 Provider".into(),
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            message: "未配置默认 Provider".into(),
        },
    }
}

fn check_provider_keys(state: &SharedState) -> Vec<SelfCheckItem> {
    let providers = state.list_providers();
    let enabled: Vec<_> = providers.iter().filter(|p| p.enabled).collect();

    if enabled.is_empty() {
        return vec![SelfCheckItem {
            id: "provider_keys".into(),
            name: "Provider API Key".into(),
            ok: false,
            latency_ms: 0,
            message: "没有已启用的 Provider".into(),
        }];
    }

    enabled
        .into_iter()
        .map(|provider| {
            let started = Instant::now();
            match state.provider_api_key(&provider.id) {
                Ok(_) => SelfCheckItem {
                    id: format!("provider_key:{}", provider.id),
                    name: format!("API Key · {}", provider.name),
                    ok: true,
                    latency_ms: started.elapsed().as_millis() as u64,
                    message: "钥匙串中已配置".into(),
                },
                Err(err) => SelfCheckItem {
                    id: format!("provider_key:{}", provider.id),
                    name: format!("API Key · {}", provider.name),
                    ok: false,
                    latency_ms: started.elapsed().as_millis() as u64,
                    message: err.to_string(),
                },
            }
        })
        .collect()
}

async fn check_providers_upstream(state: &SharedState) -> Vec<SelfCheckItem> {
    let providers = state.list_providers();
    let mut items = Vec::new();

    for provider in providers.iter().filter(|p| p.enabled) {
        let started = Instant::now();
        let item = match state.provider_api_key(&provider.id) {
            Ok(api_key) => {
                let outcome = probe_provider_upstream(
                    provider,
                    &api_key,
                    false,
                    state.http_client_for_provider(provider).as_ref(),
                )
                .await;
                SelfCheckItem {
                    id: format!("provider_upstream:{}", provider.id),
                    name: format!("上游连通 · {}", provider.name),
                    ok: outcome.result.ok,
                    latency_ms: started.elapsed().as_millis() as u64,
                    message: outcome.result.message,
                }
            }
            Err(err) => SelfCheckItem {
                id: format!("provider_upstream:{}", provider.id),
                name: format!("上游连通 · {}", provider.name),
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                message: err.to_string(),
            },
        };
        items.push(item);
    }

    if items.is_empty() {
        items.push(SelfCheckItem {
            id: "provider_upstream".into(),
            name: "上游连通".into(),
            ok: false,
            latency_ms: 0,
            message: "没有已启用的 Provider".into(),
        });
    }

    items
}

fn check_route_resolve(state: &SharedState) -> SelfCheckItem {
    let started = Instant::now();
    let ctx = RouteContext {
        client: Some("codex".into()),
        workspace: None,
        session_id: None,
        thread_id: None,
    };

    match state.resolve_route(&ctx, "unknown") {
        Ok((route, provider)) => SelfCheckItem {
            id: "route_resolve".into(),
            name: "路由解析".into(),
            ok: true,
            latency_ms: started.elapsed().as_millis() as u64,
            message: format!(
                "{} → {} ({})",
                route.model, provider.name, route.provider_id
            ),
        },
        Err(err) => SelfCheckItem {
            id: "route_resolve".into(),
            name: "路由解析".into(),
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            message: err.to_string(),
        },
    }
}

use std::time::Instant;

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::Utc;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::diagnostics;
use crate::error::AppError;
use crate::models::{BindSessionPayload, ProviderProtocol, RequestLogEntry, ResolvedRoute};
use crate::state::SharedState;

use super::context::route_context_from_headers;
use super::log_capture;
use super::models::{anthropic_discovery_model_list, openai_model_list};
use super::proxy::{self, ProxyMetrics};
use super::response_log;

pub fn routes() -> Router<SharedState> {
    Router::new()
        .route("/health", get(health))
        .route("/v1/diagnostics", get(diagnostics))
        .route("/v1/models", get(list_models))
        .route("/anthropic/v1/models", get(list_anthropic_models))
        .route("/v1/chat/completions", post(chat_completions))
        .route("/v1/responses", post(responses_create))
        .route("/v1/routing/sessions", post(bind_routing_session))
        .route("/anthropic/v1/messages", post(anthropic_messages))
}

async fn health(State(state): State<SharedState>) -> impl IntoResponse {
    let status = state.gateway_status();
    axum::Json(serde_json::json!({
        "status": if status.running { "ok" } else { "stopped" },
        "gateway": status,
    }))
}

async fn diagnostics(
    State(state): State<SharedState>,
    Query(query): Query<DiagnosticsQuery>,
) -> Result<impl IntoResponse, AppError> {
    let report = diagnostics::run_self_check(&state, query.upstream).await?;
    Ok(axum::Json(report))
}

#[derive(Debug, Deserialize)]
struct DiagnosticsQuery {
    #[serde(default)]
    upstream: bool,
}

async fn list_models(State(state): State<SharedState>) -> Result<impl IntoResponse, AppError> {
    let registry = state.model_registry();
    let providers = state.list_providers();
    let count = providers.iter().filter(|p| p.enabled).count();
    tracing::debug!(path = "/v1/models", providers = count, "model list requested");
    Ok(axum::Json(openai_model_list(&providers, &registry)))
}

async fn list_anthropic_models(
    State(state): State<SharedState>,
) -> Result<impl IntoResponse, AppError> {
    let registry = state.model_registry();
    let providers = state.list_providers();
    let count = providers.iter().filter(|p| p.enabled).count();
    tracing::debug!(path = "/anthropic/v1/models", providers = count, "model list requested");
    Ok(axum::Json(anthropic_discovery_model_list(
        &providers,
        &registry,
    )))
}

async fn bind_routing_session(
    State(state): State<SharedState>,
    axum::Json(payload): axum::Json<BindSessionPayload>,
) -> impl IntoResponse {
    state.bind_session_dir(&payload.session_id, &payload.project_dir);
    axum::Json(serde_json::json!({ "ok": true }))
}

async fn chat_completions(
    State(state): State<SharedState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    let started = Instant::now();
    let ctx = route_context_from_headers(&headers, Some("codex"));
    let (model, stream) = parse_openai_body(&body)?;
    let (route, provider) = state.resolve_route(&ctx, &model)?;
    let api_key = state.provider_api_key(&provider.id)?;
    let mapped_model = state.map_model(&provider, &route.model);

    tracing::debug!(
        path = "/v1/chat/completions",
        client = %ctx.client.as_deref().unwrap_or("-"),
        session = %ctx.session_id.as_deref().unwrap_or("-"),
        workspace = %ctx.workspace.as_deref().unwrap_or("-"),
        profile = %route.profile_id.as_deref().unwrap_or("-"),
        provider = %provider.name,
        requested_model = %model,
        mapped_model = %mapped_model,
        stream,
        "route resolved"
    );

    let mut parsed: Value = serde_json::from_slice(&body)?;
    if mapped_model != model {
        if let Some(obj) = parsed.as_object_mut() {
            obj.insert("model".into(), Value::String(mapped_model.clone()));
        }
    }

    let mut proxy_metrics = ProxyMetrics::default();
    let client = state.http_client_for_provider(&provider);
    let client = client.as_ref();
    let result = match provider.protocol {
        ProviderProtocol::OpenAiCompatible => {
            proxy::forward_openai_chat(
                client,
                &provider.base_url,
                &api_key,
                &parsed,
                stream,
                Some(&mut proxy_metrics),
            )
            .await
        }
        ProviderProtocol::AnthropicCompatible => {
            proxy::openai_to_anthropic_proxy(
                client,
                &provider.base_url,
                &api_key,
                &parsed,
                &mapped_model,
                stream,
                Some(&mut proxy_metrics),
            )
            .await
        }
    };

    finish_request(
        state.clone(),
        started,
        &route,
        "POST",
        "/v1/chat/completions",
        Some(mapped_model),
        Some(model),
        stream,
        &body,
        result,
        &proxy_metrics,
    )
    .await
}

async fn responses_create(
    State(state): State<SharedState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    let started = Instant::now();
    let ctx = route_context_from_headers(&headers, Some("codex"));
    let (model, stream) = parse_responses_body(&body)?;
    let (route, provider) = state.resolve_route(&ctx, &model)?;
    let api_key = state.provider_api_key(&provider.id)?;
    let mapped_model = state.map_model(&provider, &route.model);

    tracing::debug!(
        path = "/v1/responses",
        client = %ctx.client.as_deref().unwrap_or("-"),
        session = %ctx.session_id.as_deref().unwrap_or("-"),
        workspace = %ctx.workspace.as_deref().unwrap_or("-"),
        profile = %route.profile_id.as_deref().unwrap_or("-"),
        provider = %provider.name,
        requested_model = %model,
        mapped_model = %mapped_model,
        stream,
        "route resolved"
    );

    let parsed: Value = serde_json::from_slice(&body)?;

    let mut proxy_metrics = ProxyMetrics::default();
    let client = state.http_client_for_provider(&provider);
    let client = client.as_ref();
    let result = proxy::responses_proxy(
        client,
        &provider.base_url,
        &api_key,
        provider.protocol.clone(),
        &parsed,
        &mapped_model,
        stream,
        Some(&mut proxy_metrics),
    )
    .await;

    finish_request(
        state.clone(),
        started,
        &route,
        "POST",
        "/v1/responses",
        Some(mapped_model),
        Some(model),
        stream,
        &body,
        result,
        &proxy_metrics,
    )
    .await
}

async fn anthropic_messages(
    State(state): State<SharedState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    let started = Instant::now();
    let ctx = route_context_from_headers(&headers, Some("claude-code"));
    let (model, stream) = parse_anthropic_body(&body)?;
    let (route, provider) = state.resolve_route(&ctx, &model)?;
    let api_key = state.provider_api_key(&provider.id)?;
    let mapped_model = state.map_model(&provider, &model);

    tracing::debug!(
        path = "/anthropic/v1/messages",
        client = %ctx.client.as_deref().unwrap_or("-"),
        session = %ctx.session_id.as_deref().unwrap_or("-"),
        workspace = %ctx.workspace.as_deref().unwrap_or("-"),
        profile = %route.profile_id.as_deref().unwrap_or("-"),
        provider = %provider.name,
        requested_model = %model,
        mapped_model = %mapped_model,
        stream,
        "route resolved"
    );

    let mut parsed: Value = serde_json::from_slice(&body)?;
    if mapped_model != model {
        if let Some(obj) = parsed.as_object_mut() {
            obj.insert("model".into(), Value::String(mapped_model.clone()));
        }
    }

    let mut proxy_metrics = ProxyMetrics::default();
    let client = state.http_client_for_provider(&provider);
    let client = client.as_ref();
    let result = match provider.protocol {
        ProviderProtocol::AnthropicCompatible => {
            proxy::forward_anthropic_messages(client, &provider.base_url, &api_key, &parsed, stream, Some(&mut proxy_metrics))
                .await
        }
        ProviderProtocol::OpenAiCompatible => {
            proxy::anthropic_to_openai_proxy(
                client,
                &provider.base_url,
                &api_key,
                &parsed,
                &mapped_model,
                stream,
                Some(&mut proxy_metrics),
            )
            .await
        }
    };

    finish_request(
        state.clone(),
        started,
        &route,
        "POST",
        "/anthropic/v1/messages",
        Some(mapped_model),
        Some(model),
        stream,
        &body,
        result,
        &proxy_metrics,
    )
    .await
}

async fn finish_request(
    state: SharedState,
    started: Instant,
    route: &ResolvedRoute,
    method: &str,
    path: &str,
    model: Option<String>,
    requested_model: Option<String>,
    stream: bool,
    request_body: &[u8],
    result: Result<Response, AppError>,
    proxy_metrics: &ProxyMetrics,
) -> Result<Response, AppError> {
    let latency_ms = started.elapsed().as_millis() as u64;
    let mut detail = log_capture::capture_request(path, request_body, route);

    match result {
        Ok(response) => {
            let status = response.status().as_u16();
            let entry = build_log_entry(route, method, path, model, requested_model, status, latency_ms, None, &detail, proxy_metrics);
            response_log::wrap_logged_response(state, entry, &mut detail, path, stream, response).await
        }
        Err(err) => {
            let entry = build_log_entry(
                route,
                method,
                path,
                model,
                requested_model,
                500,
                latency_ms,
                Some(err.to_string()),
                &detail,
                proxy_metrics,
            );
            state.append_log(entry, detail);
            Err(err)
        }
    }
}

fn build_log_entry(
    route: &ResolvedRoute,
    method: &str,
    path: &str,
    model: Option<String>,
    requested_model: Option<String>,
    status: u16,
    latency_ms: u64,
    error: Option<String>,
    detail: &crate::models::RequestLogDetailPayload,
    proxy_metrics: &ProxyMetrics,
) -> RequestLogEntry {
    let outcome = if error.is_some() {
        crate::models::RequestOutcome::Failed
    } else {
        crate::models::RequestOutcome::Ok
    };
    RequestLogEntry {
        id: Uuid::new_v4().to_string(),
        timestamp: Utc::now().to_rfc3339(),
        method: method.to_string(),
        path: path.to_string(),
        client: route.client.clone(),
        workspace: route.workspace.clone(),
        profile_id: route.profile_id.clone(),
        provider_id: Some(route.provider_id.clone()),
        model,
        requested_model,
        status,
        latency_ms,
        error,
        outcome,
        error_detail: None,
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
        upstream_connect_ms: Some(proxy_metrics.upstream_connect_ms),
        ttft_ms: None, // set by wrap_streaming_response background task for streaming
    }
}

fn parse_openai_body(body: &[u8]) -> Result<(String, bool), AppError> {
    let value: Value = serde_json::from_slice(body)?;
    let model = value
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let stream = value
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Ok((model, stream))
}

fn parse_responses_body(body: &[u8]) -> Result<(String, bool), AppError> {
    let value: Value = serde_json::from_slice(body)?;
    let model = value
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let stream = value
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Ok((model, stream))
}

fn parse_anthropic_body(body: &[u8]) -> Result<(String, bool), AppError> {
    let value: Value = serde_json::from_slice(body)?;
    let model = value
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let stream = value
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Ok((model, stream))
}

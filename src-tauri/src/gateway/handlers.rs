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
use crate::gateway::adapter::ir::ClientShape;
use crate::gateway::adapter::pipeline;
use crate::models::{RequestLogEntry, ResolvedRoute};
use crate::state::SharedState;

use super::context::route_context_from_headers;
use super::models::{anthropic_discovery_model_list_from_config, openai_model_list_from_config};
use super::proxy::ProxyMetrics;
use super::response_log;

pub fn routes() -> Router<SharedState> {
    Router::new()
        .route("/health", get(health))
        .route("/v1/diagnostics", get(diagnostics))
        .route("/v1/models", get(list_models))
        .route("/anthropic/v1/models", get(list_anthropic_models))
        .route("/v1/chat/completions", post(chat_completions))
        .route("/v1/responses", post(responses_create))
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
    let list = state.config.read(|c| {
        tracing::debug!(
            path = "/v1/models",
            providers = c.providers.iter().filter(|p| p.enabled).count(),
            "model list requested"
        );
        openai_model_list_from_config(c)
    });
    Ok(axum::Json(list))
}

async fn list_anthropic_models(
    State(state): State<SharedState>,
) -> Result<impl IntoResponse, AppError> {
    let list = state.config.read(|c| {
        tracing::debug!(
            path = "/anthropic/v1/models",
            providers = c.providers.iter().filter(|p| p.enabled).count(),
            "model list requested"
        );
        anthropic_discovery_model_list_from_config(c)
    });
    Ok(axum::Json(list))
}

async fn chat_completions(
    State(state): State<SharedState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    proxy_messages(
        state,
        headers,
        body,
        ClientShape::ChatCompletions,
        "codex",
        "/v1/chat/completions",
    )
    .await
}

async fn responses_create(
    State(state): State<SharedState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    proxy_messages(
        state,
        headers,
        body,
        ClientShape::Responses,
        "codex",
        "/v1/responses",
    )
    .await
}

async fn anthropic_messages(
    State(state): State<SharedState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, AppError> {
    proxy_messages(
        state,
        headers,
        body,
        ClientShape::AnthropicMessages,
        "claude-code",
        "/anthropic/v1/messages",
    )
    .await
}

async fn proxy_messages(
    state: SharedState,
    headers: HeaderMap,
    body: axum::body::Bytes,
    shape: ClientShape,
    inferred_client: &'static str,
    path: &'static str,
) -> Result<Response, AppError> {
    let started = Instant::now();
    let ctx = route_context_from_headers(&headers, Some(inferred_client));
    let parsed: Value = serde_json::from_slice(&body)?;
    let (requested_model, stream) = parse_request_meta(&parsed);
    let (route, provider) = state.resolve_route(&ctx, &requested_model)?;
    let api_key = state.provider_api_key(&provider.id)?;
    let mapped_model = route.model.clone();

    tracing::debug!(
        path,
        client = %ctx.client.as_deref().unwrap_or("-"),
        session = %ctx.session_id.as_deref().unwrap_or("-"),
        workspace = %ctx.workspace.as_deref().unwrap_or("-"),
        provider = %provider.name,
        public_model = %route.public_model.as_deref().unwrap_or("-"),
        requested_model = %requested_model,
        mapped_model = %mapped_model,
        stream,
        "route resolved"
    );

    let mut proxy_metrics = ProxyMetrics::default();
    let client = state.http_client_for_provider(&provider);
    let result = pipeline::forward(
        client.as_ref(),
        shape,
        &provider.protocol,
        &provider.base_url,
        crate::channel::request_headers(
            &provider.request_headers,
            headers
                .get("x-opencode-session")
                .and_then(|v| v.to_str().ok())
                .or(ctx.session_id.as_deref())
                .or(ctx.thread_id.as_deref()),
        )?,
        &api_key,
        &parsed,
        &mapped_model,
        stream,
        Some(&mut proxy_metrics),
    )
    .await;

    finish_request(
        state,
        started,
        route,
        "POST",
        path,
        Some(mapped_model),
        Some(requested_model),
        stream,
        parsed,
        crate::gateway::log_capture::capture_http_headers(&headers),
        result,
        &proxy_metrics,
    )
    .await
}

async fn finish_request(
    state: SharedState,
    started: Instant,
    route: ResolvedRoute,
    method: &'static str,
    path: &'static str,
    model: Option<String>,
    requested_model: Option<String>,
    stream: bool,
    request_body: Value,
    request_headers: Vec<crate::models::CapturedHeader>,
    result: Result<Response, AppError>,
    proxy_metrics: &ProxyMetrics,
) -> Result<Response, AppError> {
    let latency_ms = started.elapsed().as_millis() as u64;

    match result {
        Ok(response) => {
            let status = response.status().as_u16();
            let entry = build_log_entry(
                &route,
                method,
                path,
                model,
                requested_model,
                status,
                latency_ms,
                None,
                proxy_metrics,
            );
            response_log::wrap_logged_response(
                state,
                entry,
                route,
                request_body,
                request_headers,
                path,
                stream,
                response,
            )
            .await
        }
        Err(err) => {
            let entry = build_log_entry(
                &route,
                method,
                path,
                model,
                requested_model,
                500,
                latency_ms,
                Some(err.to_string()),
                proxy_metrics,
            );
            response_log::persist_failed_request(
                state,
                entry,
                route,
                request_body,
                request_headers,
                path,
            );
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
        profile_id: None,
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
        conversation_key: None,
        client_session_id: route.client_session_id.clone(),
        thread_id: route.thread_id.clone(),
        message_count: 0,
        turn_number: 0,
        is_multi_turn: false,
        upstream_connect_ms: Some(proxy_metrics.upstream_connect_ms),
        ttft_ms: None,
        detail_present: true,
    }
}

fn parse_request_meta(value: &Value) -> (String, bool) {
    let model = value
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let stream = value
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    (model, stream)
}

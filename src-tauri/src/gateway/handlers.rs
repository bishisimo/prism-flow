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
use crate::models::{ProviderProtocol, RequestLogEntry, ResolvedRoute};
use crate::state::SharedState;

use super::context::route_context_from_headers;
use super::proxy;
use super::response_log;

pub fn routes() -> Router<SharedState> {
    Router::new()
        .route("/health", get(health))
        .route("/v1/diagnostics", get(diagnostics))
        .route("/v1/models", get(list_models))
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
    let providers = state.list_providers();
    let mut data = Vec::new();

    for provider in providers.iter().filter(|p| p.enabled) {
        for model in &provider.models {
            data.push(serde_json::json!({
                "id": model.id,
                "object": "model",
                "owned_by": provider.name,
                "provider_id": provider.id,
                "aliases": model.aliases,
                "tier": model.tier,
            }));
        }
    }

    Ok(axum::Json(serde_json::json!({
        "object": "list",
        "data": data,
    })))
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

    let result = match provider.protocol {
        ProviderProtocol::OpenAiCompatible => {
            let upstream_body = if mapped_model != model {
                rewrite_model_in_body(body.clone(), &mapped_model)?
            } else {
                body.to_vec()
            };
            proxy::forward_openai_chat(
                &provider.base_url,
                &api_key,
                upstream_body,
                stream,
            )
            .await
        }
        ProviderProtocol::AnthropicCompatible => {
            proxy::openai_to_anthropic_proxy(
                &provider.base_url,
                &api_key,
                &body,
                &mapped_model,
                stream,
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
        result,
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

    let result = proxy::responses_proxy(
        &provider.base_url,
        &api_key,
        provider.protocol.clone(),
        &body,
        &mapped_model,
        stream,
    )
    .await;

    finish_request(
        state.clone(),
        started,
        &route,
        "POST",
        "/v1/responses",
        Some(mapped_model),
        result,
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
    let mapped_model = state.map_model(&provider, &route.model);

    let result = match provider.protocol {
        ProviderProtocol::AnthropicCompatible => {
            let upstream_body = if mapped_model != model {
                rewrite_anthropic_model(body.clone(), &mapped_model)?
            } else {
                body.to_vec()
            };
            proxy::forward_anthropic_messages(&provider.base_url, &api_key, upstream_body, stream)
                .await
        }
        ProviderProtocol::OpenAiCompatible => {
            proxy::anthropic_to_openai_proxy(
                &provider.base_url,
                &api_key,
                &body,
                &mapped_model,
                stream,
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
        result,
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
    result: Result<Response, AppError>,
) -> Result<Response, AppError> {
    let latency_ms = started.elapsed().as_millis() as u64;

    match result {
        Ok(response) => {
            let status = response.status().as_u16();
            let entry = build_log_entry(route, method, path, model, status, latency_ms, None);
            response_log::wrap_logged_response(state, entry, response).await
        }
        Err(err) => {
            let entry = build_log_entry(
                route,
                method,
                path,
                model,
                500,
                latency_ms,
                Some(err.to_string()),
            );
            state.append_log(entry);
            Err(err)
        }
    }
}

fn build_log_entry(
    route: &ResolvedRoute,
    method: &str,
    path: &str,
    model: Option<String>,
    status: u16,
    latency_ms: u64,
    error: Option<String>,
) -> RequestLogEntry {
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
        status,
        latency_ms,
        error,
        input_tokens: None,
        output_tokens: None,
        total_tokens: None,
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

fn rewrite_model_in_body(body: axum::body::Bytes, model: &str) -> Result<Vec<u8>, AppError> {
    let mut value: Value = serde_json::from_slice(&body)?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("model".into(), Value::String(model.to_string()));
    }
    Ok(serde_json::to_vec(&value)?)
}

fn rewrite_anthropic_model(body: axum::body::Bytes, model: &str) -> Result<Vec<u8>, AppError> {
    rewrite_model_in_body(body, model)
}

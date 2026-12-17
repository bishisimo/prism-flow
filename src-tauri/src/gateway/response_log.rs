use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::http::{header, StatusCode};
use axum::response::Response;
use futures::StreamExt;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::error::AppError;
use crate::gateway::log_capture::{
    capture_error_body, capture_request, capture_response, format_bytes_body,
};
use crate::models::CapturedHeader;
use crate::gateway::stream_error::{apply_prism_flow_headers, UpstreamErrorTracker};
use crate::gateway::usage::{extract_usage_from_json, StreamLogCapture, TokenUsage};
use crate::models::{
    error_kind_from_slug, error_layer_from_slug, ErrorKind, ErrorLayer, LogContentNode,
    RequestErrorDetail, RequestLogDetailPayload, RequestLogEntry, ResolvedRoute,
};
use crate::state::SharedState;

const STREAM_ERROR_RAW_CAP: usize = 16 * 1024;
const WIRE_BODY_CAP: usize = 100_000;

pub async fn wrap_logged_response(
    state: SharedState,
    mut entry: RequestLogEntry,
    route: ResolvedRoute,
    request_body: Value,
    request_headers: Vec<CapturedHeader>,
    path: &str,
    stream: bool,
    response: Response,
) -> Result<Response, AppError> {
    let request_id = entry.id.clone();
    let status = response.status();

    if stream && is_event_stream(&response) {
        return Ok(wrap_streaming_response(
            state,
            entry,
            route,
            request_body,
            request_headers,
            path.to_string(),
            status,
            response,
        ));
    }

    let tracker = response
        .extensions()
        .get::<Arc<UpstreamErrorTracker>>()
        .cloned();
    let (parts, body) = response.into_parts();
    let bytes = body_to_bytes(body).await?;
    let bytes_for_log = bytes.clone();
    let path = path.to_string();
    let status_code = status.as_u16();
    let failed = !status.is_success();
    let response_headers = crate::gateway::log_capture::capture_http_headers(&parts.headers);
    tokio::task::spawn_blocking(move || {
        let mut detail = capture_request(&path, &request_body, &route);
        detail.request_headers = request_headers;
        detail.response_headers = response_headers;
        detail.response_body = Some(format_bytes_body(&bytes_for_log, false));
        fill_entry_from_request_detail(&mut entry, &detail);
        if let Some(usage) = extract_usage_from_json(&bytes_for_log) {
            apply_usage(&mut entry, usage);
        }
        if let Some(tracker) = tracker {
            apply_tracker_to_entry(&mut entry, &tracker);
        }
        if failed {
            let (summary, node) = capture_error_body(status_code, &bytes_for_log);
            detail.response = Some(node);
            if entry.error_detail.is_none() {
                let err_detail = http_failure_detail(status_code, &summary, &bytes_for_log);
                log_upstream_failure(&entry, &path, status_code, &err_detail.message);
                entry.apply_error_detail(err_detail, 0);
            }
        } else {
            detail.response = capture_response(&path, &bytes_for_log);
        }
        state.append_log(entry, detail);
    });
    let mut response = Response::from_parts(parts, Body::from(bytes));
    apply_prism_flow_headers(&mut response, &request_id);
    Ok(response)
}

/// 在后台解析请求体并写入失败日志，不阻塞把错误返回给客户端。
pub fn persist_failed_request(
    state: SharedState,
    mut entry: RequestLogEntry,
    route: ResolvedRoute,
    request_body: Value,
    request_headers: Vec<CapturedHeader>,
    path: &str,
) {
    let path = path.to_string();
    tokio::task::spawn_blocking(move || {
        let mut detail = capture_request(&path, &request_body, &route);
        detail.request_headers = request_headers;
        fill_entry_from_request_detail(&mut entry, &detail);
        if let Some(message) = entry.error.clone() {
            detail.response = Some(LogContentNode {
                role: None,
                kind: "error".into(),
                label: Some("网关错误".into()),
                text: Some(message.clone()),
                children: Vec::new(),
            });
            tracing::error!(
                path = %path,
                status = entry.status,
                provider = %entry.provider_id.as_deref().unwrap_or("-"),
                model = %entry.model.as_deref().unwrap_or("-"),
                error = %message,
                "gateway request failed"
            );
        }
        state.append_log(entry, detail);
    });
}

fn wrap_streaming_response(
    state: SharedState,
    mut entry: RequestLogEntry,
    route: ResolvedRoute,
    request_body: Value,
    request_headers: Vec<CapturedHeader>,
    path: String,
    status: StatusCode,
    response: Response,
) -> Response {
    let request_id = entry.id.clone();
    let tracker = response
        .extensions()
        .get::<Arc<UpstreamErrorTracker>>()
        .cloned();
    let ttft = response.extensions().get::<Arc<AtomicU64>>().cloned();
    let (parts, body) = response.into_parts();
    let (cap_tx, mut cap_rx) = mpsc::unbounded_channel::<Bytes>();

    let byte_stream = body.into_data_stream().map(move |chunk_result| {
        if let Ok(chunk) = &chunk_result {
            let _ = cap_tx.send(chunk.clone());
        }
        chunk_result
    });

    let failed = !status.is_success();
    let status_code = status.as_u16();
    let response_headers = crate::gateway::log_capture::capture_http_headers(&parts.headers);
    tokio::spawn(async move {
        let mut detail = capture_request(&path, &request_body, &route);
        detail.request_headers = request_headers;
        detail.response_headers = response_headers;
        fill_entry_from_request_detail(&mut entry, &detail);

        let mut cap = StreamLogCapture::new(path.as_str());
        let mut raw_error = Vec::new();
        let mut raw_body = Vec::new();
        let mut body_truncated = false;
        while let Some(chunk) = cap_rx.recv().await {
            if raw_body.len() < WIRE_BODY_CAP {
                let remain = WIRE_BODY_CAP - raw_body.len();
                let take = remain.min(chunk.len());
                raw_body.extend_from_slice(&chunk[..take]);
                if take < chunk.len() {
                    body_truncated = true;
                }
            } else {
                body_truncated = true;
            }
            if failed && raw_error.len() < STREAM_ERROR_RAW_CAP {
                let remain = STREAM_ERROR_RAW_CAP - raw_error.len();
                let take = remain.min(chunk.len());
                raw_error.extend_from_slice(&chunk[..take]);
            }
            cap.feed(&chunk);
        }
        detail.response_body = Some(format_bytes_body(&raw_body, body_truncated));
        cap.finish();
        if let Some(usage) = cap.usage() {
            apply_usage(&mut entry, usage);
        }
        detail.response = cap.content_node();
        if let Some(tracker) = tracker {
            apply_tracker_to_entry(&mut entry, &tracker);
        }
        if failed && entry.error_detail.is_none() {
            let (summary, node) = capture_error_body(status_code, &raw_error);
            if detail.response.is_none() {
                detail.response = Some(node);
            }
            let err_detail = http_failure_detail(status_code, &summary, &raw_error);
            log_upstream_failure(&entry, &path, status_code, &err_detail.message);
            entry.apply_error_detail(err_detail, 0);
        }
        if let Some(ttft) = ttft {
            entry.ttft_ms = Some(ttft.load(Ordering::Relaxed));
        }
        state.append_log(entry, detail);
    });

    let mut response = Response::from_parts(parts, Body::from_stream(byte_stream));
    apply_prism_flow_headers(&mut response, &request_id);
    response
}

fn fill_entry_from_request_detail(entry: &mut RequestLogEntry, detail: &RequestLogDetailPayload) {
    entry.conversation_key = detail.analysis.conversation_key.clone();
    entry.message_count = detail.analysis.message_count;
    entry.turn_number = detail.analysis.turn_number;
    entry.is_multi_turn = detail.analysis.is_multi_turn;
}

fn http_failure_detail(status: u16, summary: &str, body: &[u8]) -> RequestErrorDetail {
    let value = serde_json::from_slice::<Value>(body).ok();
    if let Some(kind_slug) = value
        .as_ref()
        .and_then(|v| v.pointer("/prism_flow/kind"))
        .and_then(Value::as_str)
    {
        let kind = error_kind_from_slug(kind_slug).unwrap_or(ErrorKind::UpstreamHttpError);
        let layer = value
            .as_ref()
            .and_then(|v| v.pointer("/prism_flow/layer"))
            .and_then(Value::as_str)
            .and_then(error_layer_from_slug)
            .unwrap_or(ErrorLayer::Upstream);
        let message = if summary.is_empty() {
            format!("HTTP {status}")
        } else {
            summary.to_string()
        };
        return RequestErrorDetail {
            layer,
            kind,
            message,
            upstream_status: None,
            upstream_url: None,
            bytes_sent_to_client: None,
        };
    }

    let message = if summary.is_empty() {
        format!("HTTP {status}")
    } else {
        summary.to_string()
    };
    RequestErrorDetail {
        layer: ErrorLayer::Upstream,
        kind: ErrorKind::UpstreamHttpError,
        message,
        upstream_status: Some(status),
        upstream_url: None,
        bytes_sent_to_client: None,
    }
}

fn log_upstream_failure(entry: &RequestLogEntry, path: &str, status: u16, message: &str) {
    tracing::warn!(
        status,
        path,
        provider = %entry.provider_id.as_deref().unwrap_or("-"),
        model = %entry.model.as_deref().unwrap_or("-"),
        error = %message,
        "upstream request failed"
    );
}

fn apply_tracker_to_entry(entry: &mut RequestLogEntry, tracker: &UpstreamErrorTracker) {
    if let Some(mut detail) = tracker
        .error
        .lock()
        .expect("upstream error tracker lock")
        .clone()
    {
        let bytes = tracker
            .bytes_forwarded
            .load(std::sync::atomic::Ordering::Relaxed);
        detail.bytes_sent_to_client = Some(bytes);
        entry.apply_error_detail(detail, bytes);
    }
}

pub fn apply_usage(entry: &mut RequestLogEntry, usage: TokenUsage) {
    entry.input_tokens = Some(usage.input_tokens);
    entry.output_tokens = Some(usage.output_tokens);
    entry.total_tokens = Some(usage.total_tokens);
    entry.cache_read_tokens = Some(usage.cache_read_tokens);
    entry.cache_write_tokens = Some(usage.cache_write_tokens);
}

fn is_event_stream(response: &Response) -> bool {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.contains("text/event-stream"))
        .unwrap_or(false)
}

async fn body_to_bytes(body: Body) -> Result<Bytes, AppError> {
    let mut stream = body.into_data_stream();
    let mut buf = Vec::new();
    while let Some(chunk) = stream.next().await {
        buf.extend_from_slice(&chunk.map_err(|err| AppError::Gateway(err.to_string()))?);
    }
    Ok(Bytes::from(buf))
}

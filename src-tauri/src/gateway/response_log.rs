use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::http::header;
use axum::response::Response;
use futures::StreamExt;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::error::AppError;
use crate::gateway::log_capture::{capture_request, capture_response};
use crate::gateway::stream_error::{apply_prism_flow_headers, UpstreamErrorTracker};
use crate::gateway::usage::{extract_usage_from_json, StreamLogCapture, TokenUsage};
use crate::models::{RequestLogDetailPayload, RequestLogEntry, ResolvedRoute};
use crate::state::SharedState;

pub async fn wrap_logged_response(
    state: SharedState,
    mut entry: RequestLogEntry,
    route: ResolvedRoute,
    request_body: Value,
    path: &str,
    stream: bool,
    response: Response,
) -> Result<Response, AppError> {
    let request_id = entry.id.clone();

    if !response.status().is_success() {
        entry.outcome = crate::models::RequestOutcome::Failed;
        persist_failed_request(state, entry, route, request_body, path);
        let mut response = response;
        apply_prism_flow_headers(&mut response, &request_id);
        return Ok(response);
    }

    if stream && is_event_stream(&response) {
        return Ok(wrap_streaming_response(
            state,
            entry,
            route,
            request_body,
            path.to_string(),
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
    tokio::task::spawn_blocking(move || {
        let mut detail = capture_request(&path, &request_body, &route);
        fill_entry_from_request_detail(&mut entry, &detail);
        if let Some(usage) = extract_usage_from_json(&bytes_for_log) {
            apply_usage(&mut entry, usage);
        }
        detail.response = capture_response(&path, &bytes_for_log);
        if let Some(tracker) = tracker {
            apply_tracker_to_entry(&mut entry, &tracker);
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
    path: &str,
) {
    let path = path.to_string();
    tokio::task::spawn_blocking(move || {
        let detail = capture_request(&path, &request_body, &route);
        fill_entry_from_request_detail(&mut entry, &detail);
        state.append_log(entry, detail);
    });
}

fn wrap_streaming_response(
    state: SharedState,
    mut entry: RequestLogEntry,
    route: ResolvedRoute,
    request_body: Value,
    path: String,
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

    tokio::spawn(async move {
        let mut detail = capture_request(&path, &request_body, &route);
        fill_entry_from_request_detail(&mut entry, &detail);

        let mut cap = StreamLogCapture::new(path.as_str());
        while let Some(chunk) = cap_rx.recv().await {
            cap.feed(&chunk);
        }
        cap.finish();
        if let Some(usage) = cap.usage() {
            apply_usage(&mut entry, usage);
        }
        detail.response = cap.content_node();
        if let Some(tracker) = tracker {
            apply_tracker_to_entry(&mut entry, &tracker);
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

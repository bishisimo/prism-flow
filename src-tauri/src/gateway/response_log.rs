use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::http::header;
use axum::response::Response;
use futures::StreamExt;

use crate::error::AppError;
use crate::gateway::log_capture::capture_response;
use crate::gateway::stream_error::{apply_prism_flow_headers, UpstreamErrorTracker};
use crate::gateway::usage::{extract_usage_from_json, StreamLogCapture, TokenUsage};
use crate::models::{RequestLogDetailPayload, RequestLogEntry, RequestOutcome};
use crate::state::SharedState;

pub async fn wrap_logged_response(
    state: SharedState,
    mut entry: RequestLogEntry,
    detail: &mut RequestLogDetailPayload,
    path: &str,
    stream: bool,
    response: Response,
) -> Result<Response, AppError> {
    let request_id = entry.id.clone();

    if !response.status().is_success() {
        entry.outcome = RequestOutcome::Failed;
        state.append_log(entry, detail.clone());
        let mut response = response;
        apply_prism_flow_headers(&mut response, &request_id);
        return Ok(response);
    }

    if stream && is_event_stream(&response) {
        return Ok(wrap_streaming_response(
            state,
            entry,
            detail.clone(),
            path,
            response,
        ));
    }

    let tracker = response
        .extensions()
        .get::<Arc<UpstreamErrorTracker>>()
        .cloned();
    let (parts, body) = response.into_parts();
    let bytes = body_to_bytes(body).await?;
    if let Some(usage) = extract_usage_from_json(&bytes) {
        apply_usage(&mut entry, usage);
    }
    detail.response = capture_response(path, &bytes);
    if let Some(tracker) = tracker {
        apply_tracker_to_entry(&mut entry, &tracker);
    }
    state.append_log(entry, detail.clone());
    let mut response = Response::from_parts(parts, Body::from(bytes));
    apply_prism_flow_headers(&mut response, &request_id);
    Ok(response)
}

fn wrap_streaming_response(
    state: SharedState,
    mut entry: RequestLogEntry,
    mut detail: RequestLogDetailPayload,
    path: &str,
    response: Response,
) -> Response {
    let request_id = entry.id.clone();
    let tracker = response
        .extensions()
        .get::<Arc<UpstreamErrorTracker>>()
        .cloned();
    let ttft = response
        .extensions()
        .get::<Arc<AtomicU64>>()
        .cloned();
    let (parts, body) = response.into_parts();
    let capture = Arc::new(Mutex::new(StreamLogCapture::new(path)));
    let capture_chunk = capture.clone();

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();

    let byte_stream = body.into_data_stream().flat_map(move |chunk_result| {
        match chunk_result {
            Ok(chunk) => {
                if let Ok(mut cap) = capture_chunk.lock() {
                    cap.feed(&chunk);
                }
                futures::stream::once(async move { Result::<Bytes, axum::Error>::Ok(chunk) })
                    .boxed()
            }
            Err(err) => futures::stream::once(async move { Err(err) }).boxed(),
        }
    });

    let signal = futures::stream::once(async {
        let _ = tx.send(());
        Result::<Bytes, axum::Error>::Ok(Bytes::new())
    });
    let combined = byte_stream.chain(signal);

    // Save log in a background task: runs regardless of client disconnect.
    tokio::spawn(async move {
        let _ = rx.await;
        if let Ok(mut cap) = capture.lock() {
            cap.finish();
            if let Some(usage) = cap.usage() {
                apply_usage(&mut entry, usage);
            }
            detail.response = cap.content_node();
        }
        if let Some(tracker) = tracker {
            apply_tracker_to_entry(&mut entry, &tracker);
        }
        if let Some(ttft) = ttft {
            entry.ttft_ms = Some(ttft.load(Ordering::Relaxed));
        }
        state.append_log(entry, detail);
    });

    let mut response = Response::from_parts(parts, Body::from_stream(combined));
    apply_prism_flow_headers(&mut response, &request_id);
    response
}

fn apply_tracker_to_entry(entry: &mut RequestLogEntry, tracker: &UpstreamErrorTracker) {
    if let Some(mut detail) = tracker
        .error
        .lock()
        .expect("upstream error tracker lock")
        .clone()
    {
        let bytes = tracker.bytes_forwarded.load(std::sync::atomic::Ordering::Relaxed);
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

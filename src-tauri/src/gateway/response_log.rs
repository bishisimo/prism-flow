use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::http::header;
use axum::response::Response;
use futures::StreamExt;

use crate::error::AppError;
use crate::gateway::usage::{extract_usage_from_json, TokenUsage, UsageTracker};
use crate::models::RequestLogEntry;
use crate::state::SharedState;

pub async fn wrap_logged_response(
    state: SharedState,
    mut entry: RequestLogEntry,
    response: Response,
) -> Result<Response, AppError> {
    if !response.status().is_success() {
        state.append_log(entry);
        return Ok(response);
    }

    if is_event_stream(&response) {
        return Ok(wrap_streaming_response(state, entry, response));
    }

    let (parts, body) = response.into_parts();
    let bytes = body_to_bytes(body).await?;
    if let Some(usage) = extract_usage_from_json(&bytes) {
        apply_usage(&mut entry, usage);
    }
    state.append_log(entry);
    Ok(Response::from_parts(parts, Body::from(bytes)))
}

fn wrap_streaming_response(
    state: SharedState,
    mut entry: RequestLogEntry,
    response: Response,
) -> Response {
    let (parts, body) = response.into_parts();
    let tracker = Arc::new(Mutex::new(UsageTracker::default()));
    let tracker_chunk = tracker.clone();
    let state_done = state;

    let byte_stream = body.into_data_stream().flat_map(move |chunk_result| {
        match chunk_result {
            Ok(chunk) => {
                if let Ok(mut tr) = tracker_chunk.lock() {
                    tr.feed(&chunk);
                }
                futures::stream::once(async move { Ok(chunk) }).boxed()
            }
            Err(err) => futures::stream::once(async move { Err(err) }).boxed(),
        }
    });

    let finish_stream = futures::stream::once(async move {
        if let Ok(mut tr) = tracker.lock() {
            tr.finish();
            if let Some(usage) = tr.usage() {
                apply_usage(&mut entry, usage);
            }
        }
        state_done.append_log(entry);
        Ok(Bytes::new())
    });

    let combined = byte_stream.chain(finish_stream);
    Response::from_parts(parts, Body::from_stream(combined))
}

pub fn apply_usage(entry: &mut RequestLogEntry, usage: TokenUsage) {
    entry.input_tokens = Some(usage.input_tokens);
    entry.output_tokens = Some(usage.output_tokens);
    entry.total_tokens = Some(usage.total_tokens);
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

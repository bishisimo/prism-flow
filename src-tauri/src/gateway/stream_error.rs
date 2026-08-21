use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use axum::body::Body;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use futures::Stream;
use serde_json::json;

use crate::gateway::adapter::sse::{
    format_anthropic_event, format_openai_data, format_openai_done,
};
use crate::models::{ErrorKind, ErrorLayer, RequestErrorDetail};

/// SSE 错误收尾格式，与下游客户端协议对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamErrorFormat {
    OpenAiChat,
    AnthropicMessages,
    OpenAiResponses,
}

#[derive(Default)]
pub struct UpstreamErrorTracker {
    pub error: Mutex<Option<RequestErrorDetail>>,
    pub bytes_forwarded: AtomicU64,
}

impl UpstreamErrorTracker {
    pub fn record_bytes(&self, n: usize) {
        if n > 0 {
            self.bytes_forwarded.fetch_add(n as u64, Ordering::Relaxed);
        }
    }

    pub fn set_error(&self, detail: RequestErrorDetail) {
        *self.error.lock().expect("upstream error tracker lock") = Some(detail);
    }

    pub fn has_error(&self) -> bool {
        self.error
            .lock()
            .expect("upstream error tracker lock")
            .is_some()
    }
}

pub fn classify_upstream_error(raw: &str, upstream_url: Option<&str>) -> RequestErrorDetail {
    let lower = raw.to_ascii_lowercase();
    let kind = if lower.contains("timed out") || lower.contains("timeout") {
        ErrorKind::UpstreamTimeout
    } else if lower.contains("connect")
        || lower.contains("dns")
        || lower.contains("connection refused")
    {
        ErrorKind::UpstreamConnectFailed
    } else if lower.contains("closed unexpectedly")
        || lower.contains("connection reset")
        || lower.contains("broken pipe")
        || lower.contains("stream error")
        || lower.contains("incomplete message")
    {
        ErrorKind::UpstreamStreamAborted
    } else {
        ErrorKind::UpstreamStreamAborted
    };

    RequestErrorDetail {
        layer: ErrorLayer::Upstream,
        kind,
        message: format!("Upstream request failed: {raw}"),
        upstream_status: None,
        upstream_url: upstream_url.map(str::to_string),
        bytes_sent_to_client: None,
    }
}

pub fn format_stream_error_and_finish(
    format: StreamErrorFormat,
    detail: &RequestErrorDetail,
) -> String {
    let mut out = format_stream_error_events(format, detail);
    out.extend(format_stream_finish_events(format));
    out.join("")
}

fn format_stream_error_events(
    format: StreamErrorFormat,
    detail: &RequestErrorDetail,
) -> Vec<String> {
    let code = kind_code(detail.kind);
    match format {
        StreamErrorFormat::OpenAiChat => vec![format_openai_data(&json!({
            "error": {
                "message": detail.message,
                "type": "upstream_error",
                "code": code,
                "param": null,
            }
        }))],
        StreamErrorFormat::AnthropicMessages => vec![format_anthropic_event(
            "error",
            &json!({
                "type": "error",
                "error": {
                    "type": "api_error",
                    "message": detail.message,
                }
            }),
        )],
        StreamErrorFormat::OpenAiResponses => vec![format_responses_event(
            "response.failed",
            json!({
                "type": "response.failed",
                "response": {
                    "id": format!("resp_err_{}", uuid::Uuid::new_v4()),
                    "object": "response",
                    "status": "failed",
                    "error": {
                        "code": code,
                        "message": detail.message,
                    }
                }
            }),
        )],
    }
}

fn format_stream_finish_events(format: StreamErrorFormat) -> Vec<String> {
    match format {
        StreamErrorFormat::OpenAiChat => vec![format_openai_done()],
        StreamErrorFormat::AnthropicMessages => vec![format_anthropic_event(
            "message_stop",
            &json!({"type": "message_stop"}),
        )],
        StreamErrorFormat::OpenAiResponses => vec![],
    }
}

fn kind_code(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::UpstreamConnectFailed => "upstream_connect_failed",
        ErrorKind::UpstreamTimeout => "upstream_timeout",
        ErrorKind::UpstreamStreamAborted => "upstream_stream_aborted",
        ErrorKind::UpstreamHttpError => "upstream_http_error",
        ErrorKind::GatewayTransformFailed => "gateway_transform_failed",
        ErrorKind::GatewayRouteNotFound => "gateway_route_not_found",
        ErrorKind::ClientInvalidRequest => "client_invalid_request",
    }
}

fn format_responses_event(event_type: &str, data: serde_json::Value) -> String {
    format!(
        "event: {event_type}\ndata: {}\n\n",
        serde_json::to_string(&data).unwrap_or_else(|_| "{}".into())
    )
}

pub fn graceful_upstream_error_stream(
    format: StreamErrorFormat,
    tracker: &UpstreamErrorTracker,
    raw_error: &str,
    upstream_url: Option<&str>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
    let mut detail = classify_upstream_error(raw_error, upstream_url);
    detail.bytes_sent_to_client = Some(tracker.bytes_forwarded.load(Ordering::Relaxed));
    tracker.set_error(detail.clone());
    let payload = format_stream_error_and_finish(format, &detail);
    futures::stream::once(async move { Ok(Bytes::from(payload)) })
}

pub fn build_upstream_error_json_response(
    format: StreamErrorFormat,
    detail: &RequestErrorDetail,
) -> Response {
    let code = kind_code(detail.kind);
    let body = match format {
        StreamErrorFormat::OpenAiChat | StreamErrorFormat::OpenAiResponses => json!({
            "error": {
                "message": detail.message,
                "type": "upstream_error",
                "code": code,
                "param": null,
            },
            "prism_flow": {
                "layer": "upstream",
                "kind": code,
            }
        }),
        StreamErrorFormat::AnthropicMessages => json!({
            "type": "error",
            "error": {
                "type": "api_error",
                "message": detail.message,
            },
            "prism_flow": {
                "layer": "upstream",
                "kind": code,
            }
        }),
    };

    Response::builder()
        .status(StatusCode::BAD_GATEWAY)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

pub fn apply_prism_flow_headers(response: &mut Response, request_id: &str) {
    if let Ok(value) = HeaderValue::from_str(request_id) {
        response
            .headers_mut()
            .insert("X-Prism-Flow-Request-Id", value);
    }

    let error_headers = response
        .extensions()
        .get::<std::sync::Arc<UpstreamErrorTracker>>()
        .and_then(|tracker| {
            tracker
                .error
                .lock()
                .expect("upstream error tracker lock")
                .as_ref()
                .map(|detail| (layer_slug(detail.layer), kind_code(detail.kind)))
        });

    if let Some((layer, kind)) = error_headers {
        if let Ok(value) = HeaderValue::from_str(layer) {
            response
                .headers_mut()
                .insert("X-Prism-Flow-Error-Layer", value);
        }
        if let Ok(value) = HeaderValue::from_str(kind) {
            response
                .headers_mut()
                .insert("X-Prism-Flow-Error-Kind", value);
        }
    }
}

fn layer_slug(layer: ErrorLayer) -> &'static str {
    match layer {
        ErrorLayer::Gateway => "gateway",
        ErrorLayer::Upstream => "upstream",
        ErrorLayer::Client => "client",
    }
}

pub fn attach_tracker(response: &mut Response, tracker: std::sync::Arc<UpstreamErrorTracker>) {
    response.extensions_mut().insert(tracker);
}

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use futures::StreamExt;
use reqwest::Client;
use serde_json::{json, Value};

use crate::error::AppError;
use crate::gateway::adapter::ir::ClientShape;
use crate::gateway::adapter::url::{
    anthropic_messages_url, openai_chat_completions_url, openai_responses_url,
};
use crate::gateway::adapter::{
    inbound_for_shape, outbound_for_protocol, same_protocol_passthrough, InboundAdapter,
    OutboundAdapter,
};
use crate::gateway::proxy::ProxyMetrics;
use crate::gateway::stream_error::{
    attach_tracker, build_upstream_error_json_response, classify_upstream_error,
    graceful_upstream_error_stream, StreamErrorFormat, UpstreamErrorTracker,
};
use crate::models::ProviderProtocol;

pub async fn forward(
    client: &Client,
    shape: ClientShape,
    protocol: &ProviderProtocol,
    base_url: &str,
    api_key: &str,
    body: &Value,
    mapped_model: &str,
    stream: bool,
    metrics: Option<&mut ProxyMetrics>,
) -> Result<Response, AppError> {
    let error_format = match shape {
        ClientShape::ChatCompletions => StreamErrorFormat::OpenAiChat,
        ClientShape::Responses => StreamErrorFormat::OpenAiResponses,
        ClientShape::AnthropicMessages => StreamErrorFormat::AnthropicMessages,
    };

    // Codex Responses → OpenAI Responses：同形透传（只改 model）。
    if shape == ClientShape::Responses && *protocol == ProviderProtocol::OpenAiResponses {
        return responses_openai_responses_passthrough(
            client,
            base_url,
            api_key,
            body,
            mapped_model,
            stream,
            error_format,
            metrics,
        )
        .await;
    }

    // Chat / Anthropic 同协议：只改 model、stream，以及 Chat 的 developer→system。
    if same_protocol_passthrough(shape, protocol) {
        return passthrough_same_protocol(
            client,
            shape,
            base_url,
            api_key,
            body,
            mapped_model,
            stream,
            error_format,
            metrics,
        )
        .await;
    }

    let inbound = inbound_for_shape(shape);
    let outbound = outbound_for_protocol(protocol);

    let mut req = inbound.decode_request(body)?;
    req.model = mapped_model.to_string();
    req.stream = stream;

    let upstream_req = outbound.encode_request(&req, base_url, api_key)?;

    let connect_start = Instant::now();
    let mut builder = client.post(&upstream_req.url);
    for (k, v) in &upstream_req.headers {
        builder = builder.header(k, v);
    }
    let upstream = match builder.body(upstream_req.body).send().await {
        Ok(resp) => resp,
        Err(err) => {
            let detail = classify_upstream_error(&err.to_string(), Some(base_url));
            return Ok(build_upstream_error_json_response(error_format, &detail));
        }
    };
    let connect_ms = connect_start.elapsed().as_millis() as u64;
    if let Some(m) = metrics {
        m.upstream_connect_ms = connect_ms;
    }

    if stream {
        return stream_via_ir(
            upstream,
            inbound.as_ref(),
            outbound.as_ref(),
            mapped_model,
            error_format,
            base_url,
            connect_start,
            inbound.shape(),
        )
        .await;
    }

    let status = upstream.status();
    let bytes = upstream.bytes().await?;
    if !status.is_success() {
        return Ok(Response::builder()
            .status(
                StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            )
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(bytes))
            .map_err(|e| AppError::Gateway(e.to_string()))?);
    }

    let response_ir = outbound.decode_response(&bytes, mapped_model)?;
    let encoded = inbound.encode_response(&response_ir)?;
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(encoded))
        .unwrap_or_else(|_| Response::new(Body::empty())))
}

/// Responses 客户端 → OpenAI `/v1/responses` 上游：改写 model 后原样转发。
async fn responses_openai_responses_passthrough(
    client: &Client,
    base_url: &str,
    api_key: &str,
    body: &Value,
    mapped_model: &str,
    stream: bool,
    error_format: StreamErrorFormat,
    metrics: Option<&mut ProxyMetrics>,
) -> Result<Response, AppError> {
    let mut upstream_body = body.clone();
    if let Some(obj) = upstream_body.as_object_mut() {
        obj.insert("model".into(), Value::String(mapped_model.to_string()));
        obj.insert("stream".into(), Value::Bool(stream));
    }

    let url = openai_responses_url(base_url);
    let connect_start = Instant::now();
    let upstream = match client
        .post(&url)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .body(serde_json::to_vec(&upstream_body)?)
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(err) => {
            let detail = classify_upstream_error(&err.to_string(), Some(base_url));
            return Ok(build_upstream_error_json_response(error_format, &detail));
        }
    };
    let connect_ms = connect_start.elapsed().as_millis() as u64;
    if let Some(m) = metrics {
        m.upstream_connect_ms = connect_ms;
    }

    passthrough_response(
        upstream,
        stream,
        error_format,
        base_url,
        connect_start,
        ClientShape::Responses,
    )
    .await
}

async fn passthrough_same_protocol(
    client: &Client,
    shape: ClientShape,
    base_url: &str,
    api_key: &str,
    body: &Value,
    mapped_model: &str,
    stream: bool,
    error_format: StreamErrorFormat,
    metrics: Option<&mut ProxyMetrics>,
) -> Result<Response, AppError> {
    let upstream_body = prepare_same_protocol_body(shape, body, mapped_model, stream);
    let (url, headers) = same_protocol_upstream(shape, base_url, api_key);

    let connect_start = Instant::now();
    let mut builder = client.post(&url);
    for (k, v) in &headers {
        builder = builder.header(*k, v);
    }
    let upstream = match builder
        .body(serde_json::to_vec(&upstream_body)?)
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(err) => {
            let detail = classify_upstream_error(&err.to_string(), Some(base_url));
            return Ok(build_upstream_error_json_response(error_format, &detail));
        }
    };
    let connect_ms = connect_start.elapsed().as_millis() as u64;
    if let Some(m) = metrics {
        m.upstream_connect_ms = connect_ms;
    }

    passthrough_response(
        upstream,
        stream,
        error_format,
        base_url,
        connect_start,
        shape,
    )
    .await
}

/// 同协议转发：改写 model / stream，Chat 侧把 developer 归一为 system。
pub(crate) fn prepare_same_protocol_body(
    shape: ClientShape,
    body: &Value,
    mapped_model: &str,
    stream: bool,
) -> Value {
    let mut upstream = body.clone();
    let Some(obj) = upstream.as_object_mut() else {
        return upstream;
    };
    obj.insert("model".into(), Value::String(mapped_model.to_string()));
    obj.insert("stream".into(), Value::Bool(stream));

    if shape == ClientShape::ChatCompletions {
        if let Some(messages) = obj.get_mut("messages").and_then(|v| v.as_array_mut()) {
            for msg in messages {
                if msg.get("role").and_then(|v| v.as_str()) == Some("developer") {
                    if let Some(msg_obj) = msg.as_object_mut() {
                        msg_obj.insert("role".into(), Value::String("system".into()));
                    }
                }
            }
        }
        if stream {
            let mut options = obj
                .get("stream_options")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if let Some(options_obj) = options.as_object_mut() {
                options_obj.entry("include_usage").or_insert(json!(true));
                obj.insert("stream_options".into(), options);
            }
        }
    }

    upstream
}

fn same_protocol_upstream(
    shape: ClientShape,
    base_url: &str,
    api_key: &str,
) -> (String, Vec<(&'static str, String)>) {
    match shape {
        ClientShape::ChatCompletions => (
            openai_chat_completions_url(base_url),
            vec![
                ("Authorization", format!("Bearer {api_key}")),
                ("Content-Type", "application/json".into()),
            ],
        ),
        ClientShape::AnthropicMessages => (
            anthropic_messages_url(base_url),
            vec![
                ("x-api-key", api_key.to_string()),
                ("anthropic-version", "2023-06-01".into()),
                ("Content-Type", "application/json".into()),
            ],
        ),
        ClientShape::Responses => (
            openai_responses_url(base_url),
            vec![
                ("Authorization", format!("Bearer {api_key}")),
                ("Content-Type", "application/json".into()),
            ],
        ),
    }
}

async fn passthrough_response(
    upstream: reqwest::Response,
    stream: bool,
    error_format: StreamErrorFormat,
    upstream_url: &str,
    connect_start: Instant,
    shape: ClientShape,
) -> Result<Response, AppError> {
    let status = StatusCode::from_u16(upstream.status().as_u16())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut headers = HeaderMap::new();
    for (key, value) in upstream.headers().iter() {
        if is_hop_by_hop(key.as_str()) {
            continue;
        }
        headers.insert(key.clone(), value.clone());
    }

    if stream {
        let tracker = Arc::new(UpstreamErrorTracker::default());
        let tracker_chunk = tracker.clone();
        let tracker_err = tracker.clone();
        let url = upstream_url.to_string();
        let ttft = Arc::new(AtomicU64::new(0));
        let ttft_stream = ttft.clone();

        let byte_stream =
            upstream
                .bytes_stream()
                .flat_map(move |chunk_result| match chunk_result {
                    Ok(chunk) => {
                        tracker_chunk.record_bytes(chunk.len());
                        if ttft_stream.load(Ordering::Relaxed) == 0 {
                            ttft_stream.store(
                                connect_start.elapsed().as_millis() as u64,
                                Ordering::Relaxed,
                            );
                        }
                        futures::stream::once(async move { Ok(chunk) }).boxed()
                    }
                    Err(err) => graceful_upstream_error_stream(
                        error_format,
                        &tracker_err,
                        &err.to_string(),
                        Some(&url),
                    )
                    .boxed(),
                });

        let mut response = Response::new(Body::from_stream(byte_stream));
        *response.status_mut() = status;
        *response.headers_mut() = headers;
        if !response.headers().contains_key(header::CONTENT_TYPE) {
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/event-stream"),
            );
        }
        if shape == ClientShape::AnthropicMessages {
            response
                .headers_mut()
                .insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
        }
        attach_tracker(&mut response, tracker);
        response.extensions_mut().insert(ttft);
        return Ok(response);
    }

    let bytes = upstream.bytes().await?;
    if !headers.contains_key(header::CONTENT_TYPE) {
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
    }
    let mut builder = Response::builder().status(status);
    for (key, value) in headers.iter() {
        builder = builder.header(key, value);
    }
    builder
        .body(Body::from(bytes))
        .map_err(|err| AppError::Gateway(err.to_string()))
}

async fn stream_via_ir(
    upstream: reqwest::Response,
    inbound: &dyn InboundAdapter,
    outbound: &dyn OutboundAdapter,
    model: &str,
    error_format: StreamErrorFormat,
    upstream_url: &str,
    connect_start: Instant,
    shape: ClientShape,
) -> Result<Response, AppError> {
    let status = StatusCode::from_u16(upstream.status().as_u16())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);

    if !upstream.status().is_success() {
        let bytes = upstream.bytes().await?;
        return Ok(Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(bytes))
            .map_err(|e| AppError::Gateway(e.to_string()))?);
    }

    let decoder = Arc::new(Mutex::new(outbound.new_stream_decoder(model)));
    let encoder = Arc::new(Mutex::new(inbound.new_stream_encoder(model)));
    let tracker = Arc::new(UpstreamErrorTracker::default());
    let tracker_chunk = tracker.clone();
    let tracker_err = tracker.clone();
    let url = upstream_url.to_string();
    let ttft = Arc::new(AtomicU64::new(0));
    let ttft_stream = ttft.clone();
    let decoder_chunk = decoder.clone();
    let encoder_chunk = encoder.clone();
    let decoder_done = decoder;
    let encoder_done = encoder;

    let byte_stream = upstream
        .bytes_stream()
        .flat_map(move |chunk_result| match chunk_result {
            Ok(chunk) => {
                tracker_chunk.record_bytes(chunk.len());
                if ttft_stream.load(Ordering::Relaxed) == 0 {
                    ttft_stream.store(
                        connect_start.elapsed().as_millis() as u64,
                        Ordering::Relaxed,
                    );
                }
                let events = {
                    let mut dec = decoder_chunk.lock().expect("stream decoder lock");
                    dec.push_chunk(&chunk)
                };
                let frames = {
                    let mut enc = encoder_chunk.lock().expect("stream encoder lock");
                    let mut out = Vec::new();
                    for ev in &events {
                        out.extend(enc.encode(ev));
                    }
                    out
                };
                futures::stream::iter(frames.into_iter().map(|f| Ok(Bytes::from(f)))).boxed()
            }
            Err(err) => graceful_upstream_error_stream(
                error_format,
                &tracker_err,
                &err.to_string(),
                Some(&url),
            )
            .boxed(),
        });

    let tracker_finish = tracker.clone();
    let finish_stream = futures::stream::once(async move {
        if tracker_finish.has_error() {
            return Ok(Bytes::new());
        }
        let events = {
            let mut dec = decoder_done.lock().expect("stream decoder lock");
            dec.drain_finish()
        };
        let frames = {
            let mut enc = encoder_done.lock().expect("stream encoder lock");
            let mut out = Vec::new();
            for ev in &events {
                out.extend(enc.encode(ev));
            }
            out.extend(enc.drain_finish());
            out
        };
        Ok(Bytes::from(frames.join("")))
    });

    let combined = byte_stream.chain(finish_stream);
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    if shape == ClientShape::AnthropicMessages {
        headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
    }

    let mut response = Response::new(Body::from_stream(combined));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    attach_tracker(&mut response, tracker);
    response.extensions_mut().insert(ttft);
    Ok(response)
}

fn is_hop_by_hop(name: &str) -> bool {
    matches!(
        name,
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailers"
            | "transfer-encoding"
            | "upgrade"
    )
}

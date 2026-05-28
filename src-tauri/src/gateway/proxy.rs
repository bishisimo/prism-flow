use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use futures::StreamExt;
use reqwest::Client;
use serde_json::Value;

use crate::error::AppError;
use crate::gateway::rectifier::{
    anthropic_to_openai_request, anthropic_to_openai_response, chat_completions_to_responses,
    openai_to_anthropic_request, openai_to_anthropic_response, responses_to_chat_completions,
    AnthropicToOpenAiStream, ChatToResponsesStream, OpenAiToAnthropicStream,
};
use crate::models::ProviderProtocol;

/// Latency metrics collected during upstream request forwarding.
pub struct ProxyMetrics {
    /// Time to establish TCP + TLS connection to upstream (ms).
    pub upstream_connect_ms: u64,
    /// Time to first token for streaming, or total upstream latency for non-streaming (ms).
    pub ttft_ms: u64,
}

impl Default for ProxyMetrics {
    fn default() -> Self {
        Self { upstream_connect_ms: 0, ttft_ms: 0 }
    }
}

pub async fn forward_openai_chat(
    client: &Client,
    base_url: &str,
    api_key: &str,
    body: &Value,
    stream: bool,
    metrics: Option<&mut ProxyMetrics>,
) -> Result<Response, AppError> {
    let url = format!("{}/chat/completions", normalize_base(base_url));
    let body_bytes = serde_json::to_vec(body)?;

    let connect_start = Instant::now();
    let upstream = client
        .post(url)
        .header(header::AUTHORIZATION, format!("Bearer {api_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body_bytes)
        .send()
        .await?;
    let connect_ms = connect_start.elapsed().as_millis() as u64;

    if let Some(m) = metrics {
        m.upstream_connect_ms = connect_ms;
        m.ttft_ms = connect_ms;
    }

    build_passthrough_response(upstream, stream).await
}

pub async fn forward_anthropic_messages(
    client: &Client,
    base_url: &str,
    api_key: &str,
    body: &Value,
    stream: bool,
    metrics: Option<&mut ProxyMetrics>,
) -> Result<Response, AppError> {
    let url = format!("{}/messages", normalize_anthropic_base(base_url));
    let body_bytes = serde_json::to_vec(body)?;

    let connect_start = Instant::now();
    let upstream = client
        .post(url)
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .header(header::CONTENT_TYPE, "application/json")
        .body(body_bytes)
        .send()
        .await?;
    let connect_ms = connect_start.elapsed().as_millis() as u64;

    if let Some(m) = metrics {
        m.upstream_connect_ms = connect_ms;
        m.ttft_ms = connect_ms;
    }

    build_passthrough_response(upstream, stream).await
}

/// Claude Code（Anthropic 入站）→ OpenAI Provider
pub async fn anthropic_to_openai_proxy(
    client: &Client,
    base_url: &str,
    api_key: &str,
    body: &Value,
    mapped_model: &str,
    stream: bool,
    metrics: Option<&mut ProxyMetrics>,
) -> Result<Response, AppError> {
    let openai_body = anthropic_to_openai_request(body, mapped_model, stream)?;
    let url = format!("{}/chat/completions", normalize_base(base_url));

    let connect_start = Instant::now();
    let upstream = client
        .post(url)
        .header(header::AUTHORIZATION, format!("Bearer {api_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(openai_body)
        .send()
        .await?;
    let connect_ms = connect_start.elapsed().as_millis() as u64;

    if let Some(m) = metrics {
        m.upstream_connect_ms = connect_ms;
        m.ttft_ms = connect_ms;
    }

    if stream {
        return build_openai_to_anthropic_stream_response(upstream, mapped_model).await;
    }

    let status = upstream.status();
    let bytes = upstream.bytes().await?;
    if !status.is_success() {
        return build_error_passthrough(status.as_u16(), bytes.to_vec());
    }

    let converted = openai_to_anthropic_response(&bytes, mapped_model)?;
    Ok(json_response(StatusCode::OK, converted))
}

/// Codex / OpenAI 入站 → Anthropic Provider
pub async fn openai_to_anthropic_proxy(
    client: &Client,
    base_url: &str,
    api_key: &str,
    body: &Value,
    mapped_model: &str,
    stream: bool,
    metrics: Option<&mut ProxyMetrics>,
) -> Result<Response, AppError> {
    let anthropic_body = openai_to_anthropic_request(body, mapped_model, stream)?;
    let url = format!("{}/messages", normalize_anthropic_base(base_url));

    let connect_start = Instant::now();
    let upstream = client
        .post(url)
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .header(header::CONTENT_TYPE, "application/json")
        .body(anthropic_body)
        .send()
        .await?;
    let connect_ms = connect_start.elapsed().as_millis() as u64;

    if let Some(m) = metrics {
        m.upstream_connect_ms = connect_ms;
        m.ttft_ms = connect_ms;
    }

    if stream {
        return build_anthropic_to_openai_stream_response(upstream, mapped_model).await;
    }

    let status = upstream.status();
    let bytes = upstream.bytes().await?;
    if !status.is_success() {
        return build_error_passthrough(status.as_u16(), bytes.to_vec());
    }

    let converted = anthropic_to_openai_response(&bytes, mapped_model)?;
    Ok(json_response(StatusCode::OK, converted))
}

/// Codex Responses API 入站 → OpenAI / Anthropic Provider
pub async fn responses_proxy(
    client: &Client,
    base_url: &str,
    api_key: &str,
    protocol: ProviderProtocol,
    body: &Value,
    mapped_model: &str,
    stream: bool,
    metrics: Option<&mut ProxyMetrics>,
) -> Result<Response, AppError> {
    match protocol {
        ProviderProtocol::OpenAiCompatible => {
            let chat_body = responses_to_chat_completions(body, mapped_model, stream)?;
            let url = format!("{}/chat/completions", normalize_base(base_url));
            let connect_start = Instant::now();
            let upstream = client
                .post(url)
                .header(header::AUTHORIZATION, format!("Bearer {api_key}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(chat_body)
                .send()
                .await?;
            let connect_ms = connect_start.elapsed().as_millis() as u64;
            if let Some(m) = metrics {
                m.upstream_connect_ms = connect_ms;
                m.ttft_ms = connect_ms;
            }

            if stream {
                return build_chat_to_responses_stream_response(upstream, mapped_model).await;
            }

            let status = upstream.status();
            let bytes = upstream.bytes().await?;
            if !status.is_success() {
                return build_error_passthrough(status.as_u16(), bytes.to_vec());
            }
            let converted = chat_completions_to_responses(&bytes, mapped_model)?;
            Ok(json_response(StatusCode::OK, converted))
        }
        ProviderProtocol::AnthropicCompatible => {
            let chat_body = responses_to_chat_completions(body, mapped_model, stream)?;
            let chat_value: Value = serde_json::from_slice(&chat_body)?;
            let anthropic_body = openai_to_anthropic_request(&chat_value, mapped_model, stream)?;
            let url = format!("{}/messages", normalize_anthropic_base(base_url));
            let connect_start2 = Instant::now();
            let upstream = client
                .post(url)
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .header(header::CONTENT_TYPE, "application/json")
                .body(anthropic_body)
                .send()
                .await?;
            let connect_ms = connect_start2.elapsed().as_millis() as u64;
            if let Some(m) = metrics {
                m.upstream_connect_ms = connect_ms;
                m.ttft_ms = connect_ms;
            }

            if stream {
                return build_anthropic_to_responses_stream_response(upstream, mapped_model).await;
            }

            let status = upstream.status();
            let bytes = upstream.bytes().await?;
            if !status.is_success() {
                return build_error_passthrough(status.as_u16(), bytes.to_vec());
            }
            let openai_bytes = anthropic_to_openai_response(&bytes, mapped_model)?;
            let converted = chat_completions_to_responses(&openai_bytes, mapped_model)?;
            Ok(json_response(StatusCode::OK, converted))
        }
    }
}

async fn build_chat_to_responses_stream_response(
    upstream: reqwest::Response,
    model: &str,
) -> Result<Response, AppError> {
    let status = StatusCode::from_u16(upstream.status().as_u16())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);

    if !upstream.status().is_success() {
        let bytes = upstream.bytes().await?;
        return build_error_passthrough(status.as_u16(), bytes.to_vec());
    }

    let transformer = Arc::new(Mutex::new(ChatToResponsesStream::new(model.to_string())));
    stream_with_transformer(upstream, transformer, status, false).await
}

async fn build_anthropic_to_responses_stream_response(
    upstream: reqwest::Response,
    model: &str,
) -> Result<Response, AppError> {
    let status = StatusCode::from_u16(upstream.status().as_u16())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);

    if !upstream.status().is_success() {
        let bytes = upstream.bytes().await?;
        return build_error_passthrough(status.as_u16(), bytes.to_vec());
    }

    struct Pipeline {
        anthropic: AnthropicToOpenAiStream,
        responses: ChatToResponsesStream,
    }

    impl Pipeline {
        fn push_chunk(&mut self, chunk: &[u8]) -> Vec<String> {
            let openai_chunks = self.anthropic.push_chunk(chunk);
            let mut out = Vec::new();
            for openai_chunk in openai_chunks {
                out.extend(self.responses.push_chunk(openai_chunk.as_bytes()));
            }
            out
        }

        fn drain_finish(&mut self) -> Vec<String> {
            let openai_chunks = self.anthropic.drain_finish();
            let mut out = Vec::new();
            for chunk in openai_chunks {
                out.extend(self.responses.push_chunk(chunk.as_bytes()));
            }
            out.extend(self.responses.drain_finish());
            out
        }
    }

    let transformer = Arc::new(Mutex::new(Pipeline {
        anthropic: AnthropicToOpenAiStream::new(model.to_string()),
        responses: ChatToResponsesStream::new(model.to_string()),
    }));

    let tr_chunk = transformer.clone();
    let tr_done = transformer;

    let byte_stream = upstream.bytes_stream().flat_map(move |chunk_result| {
        let events = match chunk_result {
            Ok(chunk) => {
                let mut tr = tr_chunk.lock().expect("stream transformer lock");
                tr.push_chunk(&chunk)
            }
            Err(err) => {
                return futures::stream::once(async move {
                    Err::<Bytes, std::io::Error>(std::io::Error::other(err.to_string()))
                })
                .boxed();
            }
        };
        futures::stream::iter(events.into_iter().map(|event| Ok(Bytes::from(event)))).boxed()
    });

    let finish_stream = futures::stream::iter({
        let mut tr = tr_done.lock().expect("stream transformer lock");
        tr.drain_finish()
    })
    .map(|event| Ok(Bytes::from(event)));

    let combined = byte_stream.chain(finish_stream);

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));

    let mut response = Response::new(Body::from_stream(combined));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    Ok(response)
}

async fn stream_with_transformer<T>(
    upstream: reqwest::Response,
    transformer: Arc<Mutex<T>>,
    status: StatusCode,
    anthropic_headers: bool,
) -> Result<Response, AppError>
where
    T: Send + 'static,
    T: StreamTransformer,
{
    let tr_chunk = transformer.clone();
    let tr_done = transformer;

    let byte_stream = upstream.bytes_stream().flat_map(move |chunk_result| {
        let events = match chunk_result {
            Ok(chunk) => {
                let mut tr = tr_chunk.lock().expect("stream transformer lock");
                tr.push_chunk(&chunk)
            }
            Err(err) => {
                return futures::stream::once(async move {
                    Err::<Bytes, std::io::Error>(std::io::Error::other(err.to_string()))
                })
                .boxed();
            }
        };
        futures::stream::iter(events.into_iter().map(|event| Ok(Bytes::from(event)))).boxed()
    });

    let finish_stream = futures::stream::iter({
        let mut tr = tr_done.lock().expect("stream transformer lock");
        tr.drain_finish()
    })
    .map(|event| Ok(Bytes::from(event)));

    let combined = byte_stream.chain(finish_stream);

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    if anthropic_headers {
        headers.insert(
            "anthropic-version",
            HeaderValue::from_static("2023-06-01"),
        );
    }

    let mut response = Response::new(Body::from_stream(combined));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    Ok(response)
}

trait StreamTransformer {
    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<String>;
    fn drain_finish(&mut self) -> Vec<String>;
}

impl StreamTransformer for OpenAiToAnthropicStream {
    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<String> {
        self.push_chunk(chunk)
    }
    fn drain_finish(&mut self) -> Vec<String> {
        self.drain_finish()
    }
}

impl StreamTransformer for AnthropicToOpenAiStream {
    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<String> {
        self.push_chunk(chunk)
    }
    fn drain_finish(&mut self) -> Vec<String> {
        self.drain_finish()
    }
}

impl StreamTransformer for ChatToResponsesStream {
    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<String> {
        self.push_chunk(chunk)
    }
    fn drain_finish(&mut self) -> Vec<String> {
        self.drain_finish()
    }
}

async fn build_openai_to_anthropic_stream_response(
    upstream: reqwest::Response,
    model: &str,
) -> Result<Response, AppError> {
    let status = StatusCode::from_u16(upstream.status().as_u16())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);

    if !upstream.status().is_success() {
        let bytes = upstream.bytes().await?;
        return build_error_passthrough(status.as_u16(), bytes.to_vec());
    }

    let transformer = Arc::new(Mutex::new(OpenAiToAnthropicStream::new(model.to_string())));
    let tr_chunk = transformer.clone();
    let tr_done = transformer;

    let byte_stream = upstream.bytes_stream().flat_map(move |chunk_result| {
        let events = match chunk_result {
            Ok(chunk) => {
                let mut tr = tr_chunk.lock().expect("stream transformer lock");
                tr.push_chunk(&chunk)
            }
            Err(err) => {
                return futures::stream::once(async move {
                    Err::<Bytes, std::io::Error>(std::io::Error::other(err.to_string()))
                })
                .boxed();
            }
        };
        futures::stream::iter(events.into_iter().map(|event| Ok(Bytes::from(event)))).boxed()
    });

    let finish_stream = futures::stream::iter({
        let mut tr = tr_done.lock().expect("stream transformer lock");
        tr.drain_finish()
    })
    .map(|event| Ok(Bytes::from(event)));

    let combined = byte_stream.chain(finish_stream);

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(
        "anthropic-version",
        HeaderValue::from_static("2023-06-01"),
    );

    let mut response = Response::new(Body::from_stream(combined));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    Ok(response)
}

async fn build_anthropic_to_openai_stream_response(
    upstream: reqwest::Response,
    model: &str,
) -> Result<Response, AppError> {
    let status = StatusCode::from_u16(upstream.status().as_u16())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);

    if !upstream.status().is_success() {
        let bytes = upstream.bytes().await?;
        return build_error_passthrough(status.as_u16(), bytes.to_vec());
    }

    let transformer = Arc::new(Mutex::new(AnthropicToOpenAiStream::new(model.to_string())));
    let tr_chunk = transformer.clone();
    let tr_done = transformer;

    let byte_stream = upstream.bytes_stream().flat_map(move |chunk_result| {
        let events = match chunk_result {
            Ok(chunk) => {
                let mut tr = tr_chunk.lock().expect("stream transformer lock");
                tr.push_chunk(&chunk)
            }
            Err(err) => {
                return futures::stream::once(async move {
                    Err::<Bytes, std::io::Error>(std::io::Error::other(err.to_string()))
                })
                .boxed();
            }
        };
        futures::stream::iter(events.into_iter().map(|event| Ok(Bytes::from(event)))).boxed()
    });

    let finish_stream = futures::stream::iter({
        let mut tr = tr_done.lock().expect("stream transformer lock");
        tr.drain_finish()
    })
    .map(|event| Ok(Bytes::from(event)));

    let combined = byte_stream.chain(finish_stream);

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));

    let mut response = Response::new(Body::from_stream(combined));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    Ok(response)
}

async fn build_passthrough_response(
    upstream: reqwest::Response,
    stream: bool,
) -> Result<Response, AppError> {
    let status = StatusCode::from_u16(upstream.status().as_u16())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut headers = HeaderMap::new();

    for (key, value) in upstream.headers().iter() {
        if is_hop_by_hop_header(key.as_str()) {
            continue;
        }
        headers.insert(key.clone(), value.clone());
    }

    if stream {
        let byte_stream = upstream
            .bytes_stream()
            .map(|chunk| chunk.map_err(|err| std::io::Error::other(err.to_string())));

        let body = Body::from_stream(byte_stream);
        let mut response = Response::new(body);
        *response.status_mut() = status;
        *response.headers_mut() = headers;

        if !response.headers().contains_key(header::CONTENT_TYPE) {
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/event-stream"),
            );
        }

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

fn json_response(status: StatusCode, body: Vec<u8>) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

fn build_error_passthrough(status: u16, body: Vec<u8>) -> Result<Response, AppError> {
    Ok(Response::builder()
        .status(StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .map_err(|e| AppError::Gateway(e.to_string()))?)
}

fn normalize_base(base_url: &str) -> String {
    base_url.trim_end_matches('/').to_string()
}

fn normalize_anthropic_base(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1")
    }
}

fn is_hop_by_hop_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "connection" | "keep-alive" | "proxy-authenticate" | "proxy-authorization"
            | "te" | "trailers" | "transfer-encoding" | "upgrade"
    )
}

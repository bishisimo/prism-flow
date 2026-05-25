use axum::http::HeaderMap;

use crate::models::RouteContext;

pub fn route_context_from_headers(headers: &HeaderMap, inferred_client: Option<&str>) -> RouteContext {
    let client = headers
        .get("x-code-flow-client")
        .or_else(|| headers.get("x-codeflow-client"))
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or_else(|| inferred_client.map(str::to_string));

    let workspace = headers
        .get("x-code-flow-workspace")
        .or_else(|| headers.get("x-codeflow-workspace"))
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    RouteContext {
        client,
        workspace,
    }
}

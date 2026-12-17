import type { ErrorKind, ErrorLayer, RequestErrorDetail, RequestOutcome } from "../types";

const LAYER_LABELS: Record<ErrorLayer, string> = {
  gateway: "网关",
  upstream: "上游 Provider",
  client: "客户端",
};

const KIND_LABELS: Record<ErrorKind, string> = {
  upstream_connect_failed: "连接失败",
  upstream_timeout: "超时",
  upstream_stream_aborted: "流传输中断",
  upstream_http_error: "HTTP 错误",
  gateway_transform_failed: "协议转换失败",
  gateway_route_not_found: "路由未找到",
  client_invalid_request: "请求无效",
};

const OUTCOME_LABELS: Record<RequestOutcome, string> = {
  ok: "成功",
  partial: "部分成功",
  failed: "失败",
};

export function errorLayerLabel(layer: ErrorLayer): string {
  return LAYER_LABELS[layer] ?? layer;
}

export function errorKindLabel(kind: ErrorKind): string {
  return KIND_LABELS[kind] ?? kind;
}

export function requestOutcomeLabel(outcome: RequestOutcome | undefined): string {
  if (!outcome) {
    return OUTCOME_LABELS.ok;
  }
  return OUTCOME_LABELS[outcome] ?? outcome;
}

export function requestOutcomeTagType(
  outcome: RequestOutcome | undefined,
): "success" | "warning" | "error" | "default" {
  switch (outcome) {
    case "partial":
      return "warning";
    case "failed":
      return "error";
    case "ok":
      return "success";
    default:
      return "default";
  }
}

export function formatErrorAttribution(detail: RequestErrorDetail): string {
  const layer = errorLayerLabel(detail.layer);
  const kind = errorKindLabel(detail.kind);
  return `${layer} · ${kind}`;
}

const SLUG_PREFIX = /^(?:gateway|upstream|client)\/[a-z0-9_]+:\s*/i;
const HTTP_PREFIX = /^上游返回 HTTP \d+:\s*/i;
const REQUEST_ID = /request id:\s*([^)]+)\)/i;

function rawErrorText(error: string | null | undefined, detail?: RequestErrorDetail | null): string {
  return detail?.message || error || "";
}

export function humanErrorMessage(
  error: string | null | undefined,
  detail?: RequestErrorDetail | null,
): string {
  const stripped = rawErrorText(error, detail)
    .replace(SLUG_PREFIX, "")
    .replace(HTTP_PREFIX, "")
    .replace(/\s*\(request id:\s*[^)]+\)\s*/i, " ")
    .replace(/\s+/g, " ")
    .trim();
  return stripped;
}

export function errorRequestId(
  error: string | null | undefined,
  detail?: RequestErrorDetail | null,
): string | null {
  const match = rawErrorText(error, detail).match(REQUEST_ID);
  const id = match?.[1]?.trim();
  return id ? id : null;
}

export function isUpstreamFailure(detail: RequestErrorDetail | null | undefined): boolean {
  return detail?.layer === "upstream";
}

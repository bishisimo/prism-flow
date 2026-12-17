import type { ModelDefinition, ModelTestResult, ModelUpstream, RequestLogEntry } from "../types";

export interface ProbeTarget {
  key: string;
  providerId: string;
  model: string;
  title: string;
  subtitle: string;
  active: boolean;
}

export function probeKey(providerId: string, model: string): string {
  return `${providerId}\n${model}`;
}

export function upstreamModelName(def: ModelDefinition, upstream: ModelUpstream): string {
  const override = upstream.upstream_model?.trim();
  return override || def.name.trim() || def.model_ref;
}

export function snapshotFromLog(log: RequestLogEntry): ModelTestResult {
  const ok = log.status >= 200 && log.status < 300 && !log.error;
  return {
    model: log.model ?? "",
    ok,
    latency_ms: log.latency_ms,
    status: log.status,
    upstream_connect_ms: log.upstream_connect_ms,
    ttft_ms: log.ttft_ms,
    error: log.error,
  };
}

/** 每个 Provider + 上游模型只保留最新一条探测。日志应按时间从新到旧。 */
export function snapshotsFromLogs(logs: RequestLogEntry[]): Record<string, ModelTestResult> {
  const out: Record<string, ModelTestResult> = {};
  for (const log of logs) {
    if (!log.provider_id || !log.model) continue;
    const key = probeKey(log.provider_id, log.model);
    if (out[key]) continue;
    out[key] = snapshotFromLog(log);
  }
  return out;
}

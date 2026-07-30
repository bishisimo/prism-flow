export type ProviderProtocol =
  | "open_ai_compatible"
  | "openai_responses"
  | "anthropic_compatible";

export type MatchRuleType = "exact_path" | "path_prefix" | "git_remote";

/** Claude 公开发现别名（主模型 / Opus / Sonnet / Haiku），供 /anthropic/v1/models 投影，不是 Provider 结构。 */
export type ClaudeModelTier = "default" | "opus" | "sonnet" | "haiku";

export interface ModelPricing {
  input_per_million: number;
  output_per_million: number;
  cache_read_per_million?: number;
  cache_write_per_million?: number;
}

export interface ModelAlias {
  registry_id: string;
  tier?: ClaudeModelTier;
  is_customized?: boolean;
  pricing?: ModelPricing;
  max_context?: number;
  /** 是否对外发布到下游 /v1/models */
  published?: boolean;
}

export type ChannelKind = "deep_seek";

export interface RouteCandidate {
  provider_id: string;
  upstream_model: string;
  priority?: number;
}

export interface ModelProxy {
  id: string;
  display_name: string;
  enabled: boolean;
  candidates: RouteCandidate[];
}

export interface ClientModelEntry {
  client_model: string;
  proxy_id: string;
  published: boolean;
  is_default: boolean;
}

export interface ClientModelMap {
  client: string;
  entries: ClientModelEntry[];
}

export interface ClientProxyAlias {
  client: string;
  client_model: string;
  published: boolean;
  is_default: boolean;
}

export interface UpsertModelProxyPayload {
  id: string;
  display_name: string;
  enabled: boolean;
  candidates: RouteCandidate[];
  client_aliases: ClientProxyAlias[];
}

export interface WorkspacePolicy {
  default_model?: string | null;
  allowlist?: string[];
  pin_provider?: string | null;
  prefer?: string | null;
}

export interface BalanceEntry {
  currency: string;
  total_balance: string;
  granted_balance?: string | null;
  topped_up_balance?: string | null;
}

export interface BalanceInfo {
  is_available: boolean;
  balances: BalanceEntry[];
  raw_message?: string | null;
}

export interface SyncModelsResult {
  ok: boolean;
  message: string;
  imported: number;
  published: number;
  models: string[];
}

export interface RemoteModel {
  id: string;
  owned_by?: string | null;
}

export interface ModelDefinition {
  model_ref: string;
  name: string;
  group?: string;
  tags: string[];
  pricing?: ModelPricing;
  max_context?: number;
  max_output?: number;
  supports_streaming?: boolean;
  supports_tools?: boolean;
  supports_vision?: boolean;
}

export interface ModelRegistry {
  models: ModelDefinition[];
}

export interface UpsertModelDefinitionPayload {
  model_ref: string;
  name: string;
  group?: string;
  tags?: string[];
  pricing?: ModelPricing;
  max_context?: number;
  max_output?: number;
  supports_streaming?: boolean;
  supports_tools?: boolean;
  supports_vision?: boolean;
}

export interface ProviderCapabilities {
  streaming: boolean;
  tools: boolean;
  vision: boolean;
  max_context: number;
}

export interface Provider {
  id: string;
  name: string;
  protocol: ProviderProtocol;
  base_url: string;
  models: ModelAlias[];
  capabilities: ProviderCapabilities;
  enabled: boolean;
  has_api_key?: boolean;
  proxy_url?: string;
  channel_kind?: ChannelKind | null;
  allow_passthrough?: boolean;
}

export interface VaultStatus {
  locked: boolean;
  uses_master_password: boolean;
  ready: boolean;
  remember_unlock_in_keychain?: boolean;
}

export interface BootstrapSnapshot {
  settings: AppSettings;
  gateway: GatewayStatus;
  vault: VaultStatus;
}

export interface UpsertProviderPayload {
  id?: string;
  name: string;
  protocol: ProviderProtocol;
  base_url: string;
  api_key?: string;
  models: ModelAlias[];
  capabilities?: ProviderCapabilities;
  enabled: boolean;
  proxy_url?: string;
  channel_kind?: ChannelKind | null;
  allow_passthrough?: boolean;
}

export interface MatchRule {
  rule_type: MatchRuleType;
  pattern: string;
}

export interface ClientBinding {
  provider_id: string;
  model: string;
}

export interface ProjectProfile {
  id: string;
  name: string;
  project_dir?: string | null;
  match_rule: MatchRule;
  bindings: Record<string, ClientBinding>;
  policy?: WorkspacePolicy;
  enabled: boolean;
  auto_created?: boolean;
}

export interface UpsertProjectProfilePayload {
  id?: string;
  name: string;
  project_dir?: string | null;
  match_rule: MatchRule;
  bindings: Record<string, ClientBinding>;
  policy?: WorkspacePolicy;
  enabled: boolean;
}

export interface SettingsDiff {
  kind: "added" | "modified" | "overwritten" | "removed" | "preserved";
  key: string;
  current: string | null;
  incoming: string | null;
  note: string;
}

export interface CcIntegrationResult {
  ok: boolean;
  settings_path: string;
  message: string;
  has_conflicts: boolean;
  differences: SettingsDiff[];
}

export interface CodexIntegrationResult {
  ok: boolean;
  settings_path: string;
  message: string;
  has_conflicts: boolean;
  differences: SettingsDiff[];
}

export interface ResolvedRoute {
  provider_id: string;
  model: string;
  profile_id: string | null;
  profile_name: string | null;
  workspace: string | null;
  client: string | null;
  client_session_id?: string | null;
  thread_id?: string | null;
  public_model?: string | null;
  proxy_id?: string | null;
  client_model?: string | null;
  upstream_model?: string | null;
}

export interface GatewayStatus {
  running: boolean;
  port: number;
  bind_address: string;
  url: string;
}

export type AppearanceMode = "light" | "dark" | "system";
export type ProviderSwitchMode = "follow_default" | "session_bind";

export interface AppSettings {
  gateway_port: number;
  auto_start_gateway: boolean;
  bind_address: string;
  appearance: AppearanceMode;
  archive_after_days: number;
  compress_details: boolean;
  gateway_debug_log: boolean;
  close_to_tray: boolean;
  provider_switch_mode: ProviderSwitchMode;
}

export type RequestOutcome = "ok" | "partial" | "failed";

export interface RequestLogEntry {
  id: string;
  timestamp: string;
  method: string;
  path: string;
  client: string | null;
  workspace: string | null;
  profile_id: string | null;
  provider_id: string | null;
  model: string | null;
  requested_model?: string | null;
  status: number;
  latency_ms: number;
  error: string | null;
  outcome?: "ok" | "partial" | "failed";
  error_detail?: RequestErrorDetail | null;
  input_tokens: number | null;
  output_tokens: number | null;
  total_tokens: number | null;
  cache_read_tokens?: number | null;
  cache_write_tokens?: number | null;
  estimated_cost_usd?: number | null;
  conversation_key: string | null;
  client_session_id?: string | null;
  thread_id?: string | null;
  message_count: number;
  turn_number: number;
  is_multi_turn: boolean;
  upstream_connect_ms?: number | null;
  ttft_ms?: number | null;
  /** 是否仍保留请求详情（消息体等）；归档后为 false */
  detail_present?: boolean;
}

export type ErrorLayer = "gateway" | "upstream" | "client";

export type ErrorKind =
  | "upstream_connect_failed"
  | "upstream_timeout"
  | "upstream_stream_aborted"
  | "upstream_http_error"
  | "gateway_transform_failed"
  | "gateway_route_not_found"
  | "client_invalid_request";

export interface RequestErrorDetail {
  layer: ErrorLayer;
  kind: ErrorKind;
  message: string;
  upstream_status?: number | null;
  upstream_url?: string | null;
  bytes_sent_to_client?: number | null;
}

export interface PagedRequestLogs {
  data: RequestLogEntry[];
  total: number;
}

export interface LogContentNode {
  role: string | null;
  kind: string;
  label?: string | null;
  text?: string | null;
  children?: LogContentNode[];
}

export interface ConversationAnalysis {
  conversation_key: string | null;
  message_count: number;
  turn_number: number;
  is_multi_turn: boolean;
  has_system: boolean;
  has_tool_use: boolean;
  debug_client_session_id?: string | null;
}

export interface RequestLogDetailView {
  log: RequestLogEntry;
  request_messages: LogContentNode[];
  response: LogContentNode | null;
  analysis: ConversationAnalysis;
  related_requests: RequestLogEntry[];
}

export interface UsageTotals {
  request_count: number;
  requests_with_usage: number;
  input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  cache_read_tokens?: number;
  cache_write_tokens?: number;
  estimated_cost_usd: number;
  priced_request_count: number;
  unpriced_request_count: number;
  // S 级分析扩展
  cache_hit_rate?: number;
  cache_input_tokens?: number;
  error_count?: number;
  partial_count?: number;
  ok_count?: number;
}

export interface UsageBreakdown {
  key: string;
  label: string;
  request_count: number;
  input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  cache_read_tokens?: number;
  cache_write_tokens?: number;
  estimated_cost_usd: number;
  priced_request_count: number;
  unpriced_request_count: number;
  client?: string | null;
  workspace?: string | null;
  last_seen_at?: string | null;
  conversation_count?: number;
  /** 统计来自持久化 Session 表，明细可能已被日志轮转裁掉。 */
  partial_history?: boolean;
  /** 归一化前的原始输入 Token（用于缓存命中率计算） */
  cache_input_tokens?: number;
}

export interface DailyUsage {
  date: string;
  request_count: number;
  input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  cache_read_tokens?: number;
  cache_write_tokens?: number;
  estimated_cost_usd: number;
  priced_request_count: number;
  unpriced_request_count: number;
  // S 级分析扩展
  cache_input_tokens?: number;
  error_count?: number;
  partial_count?: number;
}

export interface UsageSummary {
  totals: UsageTotals;
  by_provider: UsageBreakdown[];
  by_model: UsageBreakdown[];
  by_client: UsageBreakdown[];
  by_client_session?: UsageBreakdown[];
  by_conversation?: UsageBreakdown[];
  daily: DailyUsage[];
  range_start?: string | null;
  range_end?: string | null;
  filtered_provider_id?: string | null;
  // S 级分析
  cache_analysis?: CacheAnalysis | null;
  error_analysis?: ErrorAnalysis | null;
  cost_anomaly?: CostAnomalyReport | null;
}

// ── S 级：缓存分析 ──────────────────────────────

export interface CacheAnalysis {
  /** 整体缓存命中率（百分比，如 41.5） */
  overall_hit_rate: number;
  /** 缓存净节省 Token 数（cache_read - cache_write） */
  net_saved_tokens: number;
  /** 缓存节省金额估算（USD） */
  estimated_savings_usd: number;
  /** 缓存读取花费（近似） */
  cache_read_cost: number;
  /** 缓存写入花费（近似） */
  cache_write_cost: number;
  /** 按模型分组的缓存命中率排名 */
  by_model: CacheBreakdownItem[];
  /** 按 Provider 分组的缓存命中率排名 */
  by_provider: CacheBreakdownItem[];
  /** 每日缓存命中率趋势 */
  daily_trend: DailyCacheTrend[];
}

export interface CacheBreakdownItem {
  key: string;
  label: string;
  cache_read_tokens: number;
  cache_write_tokens: number;
  non_cache_input: number;
  hit_rate: number;
  request_count: number;
}

export interface DailyCacheTrend {
  date: string;
  hit_rate: number;
  cache_read_tokens: number;
  cache_write_tokens: number;
}

// ── S 级：错误分析 ──────────────────────────────

export interface ErrorAnalysis {
  success_rate: number;
  error_rate: number;
  partial_rate: number;
  by_kind: ErrorKindBreakdown[];
  by_provider: ProviderErrorStats[];
  daily_trend: DailyErrorTrend[];
}

export interface ErrorKindBreakdown {
  layer: string;
  kind: string;
  count: number;
  percentage: number;
}

export interface ProviderErrorStats {
  provider_id: string;
  provider_name: string;
  request_count: number;
  error_count: number;
  error_rate: number;
}

export interface DailyErrorTrend {
  date: string;
  success_rate: number;
  error_count: number;
  total_count: number;
}

// ── S 级：成本异常 ──────────────────────────────

export interface CostAnomalyReport {
  avg_daily_cost: number;
  day_over_day_change: number | null;
  week_over_week_change: number | null;
  anomaly_days: CostAnomalyDay[];
}

export interface CostAnomalyDay {
  date: string;
  cost: number;
  baseline_avg: number | null;
  deviation_percent: number | null;
  is_spike: boolean;
}

export type TimeGranularity = "daily" | "hourly" | "minute";

export interface CostRecalcPreviewItem {
  provider_id: string;
  provider_name: string;
  model: string;
  record_count: number;
}

export interface UsageSummaryQuery {
  start?: string | null;
  end?: string | null;
  provider_id?: string | null;
  granularity?: TimeGranularity;
}

export interface ModelTestResult {
  model: string;
  ok: boolean;
  latency_ms: number;
  status: number;
  upstream_connect_ms?: number | null;
  ttft_ms?: number | null;
  error?: string | null;
  probe_url?: string | null;
  probe_kind?: string | null;
}

export interface ProviderTestResult {
  ok: boolean;
  latency_ms: number;
  message: string;
  models: string[];
  probe?: string | null;
  model_results?: ModelTestResult[];
}

export interface SelfCheckItem {
  id: string;
  name: string;
  ok: boolean;
  latency_ms: number;
  message: string;
}

export interface SelfCheckCommand {
  name: string;
  command: string;
}

export interface SelfCheckReport {
  ok: boolean;
  timestamp: string;
  gateway_url: string;
  checks: SelfCheckItem[];
  shell_commands: SelfCheckCommand[];
}

export interface ClientSetup {
  gateway_url: string;
  openai: Record<string, string>;
  anthropic: Record<string, string>;
  codex_hint: string;
  claude_code_hint: string;
  routing_headers?: Record<string, string>;
}

export interface LogsFilter {
  client_session_id?: string | null;
  conversation_key?: string | null;
  label?: string | null;
  /** 筛选来源，用于范围条文案 */
  source?: "sessions" | "usage" | null;
}

export type SessionActivityStatus = "active" | "idle" | "archived";

export interface SessionConversationOverview {
  conversation_key: string;
  summary: string;
  turn_count: number;
  model: string | null;
  input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  context_usage_percent: number | null;
  last_seen_at: string;
}

export interface ClientSessionOverview {
  session_id: string;
  client: string | null;
  workspace: string | null;
  project_label: string | null;
  profile_id: string | null;
  provider_id: string | null;
  provider_name: string | null;
  started_at: string;
  last_seen_at: string;
  status: SessionActivityStatus;
  model: string | null;
  context_usage_percent: number | null;
  conversation_count: number;
  request_count: number;
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens: number;
  cache_write_tokens: number;
  total_tokens: number;
  estimated_cost_usd: number;
  conversations: SessionConversationOverview[];
}

export type ViewId =
  | "dashboard"
  | "providers"
  | "provider-edit"
  | "projects"
  | "project-edit"
  | "model-proxies"
  | "model-proxy-edit"
  | "model-registry"
  | "model-registry-edit"
  | "usage"
  | "sessions"
  | "logs"
  | "debug-logs"
  | "settings";

export interface DebugLogEntry {
  timestamp: string;
  level: string;
  target: string;
  message: string;
}

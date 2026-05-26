use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderProtocol {
    OpenAiCompatible,
    AnthropicCompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub streaming: bool,
    pub tools: bool,
    pub vision: bool,
    pub max_context: u32,
}

impl Default for ProviderCapabilities {
    fn default() -> Self {
        Self {
            streaming: true,
            tools: true,
            vision: false,
            max_context: 128_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeModelTier {
    Default,
    Opus,
    Sonnet,
    Haiku,
}

impl ClaudeModelTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Opus => "opus",
            Self::Sonnet => "sonnet",
            Self::Haiku => "haiku",
        }
    }

    /// 从 Claude Code 请求的模型名推断 tier（如 `claude-sonnet-4-…` → Sonnet）。
    pub fn from_claude_model_name(name: &str) -> Option<Self> {
        let haystack = name.to_lowercase();
        if haystack.contains("haiku") {
            return Some(Self::Haiku);
        }
        if haystack.contains("opus") {
            return Some(Self::Opus);
        }
        if haystack.contains("sonnet") {
            return Some(Self::Sonnet);
        }
        if haystack == "default" || haystack == "claude" {
            return Some(Self::Default);
        }
        None
    }

    pub fn discovery_id(self) -> &'static str {
        match self {
            Self::Default => "claude",
            Self::Opus => "claude-opus",
            Self::Sonnet => "claude-sonnet",
            Self::Haiku => "claude-haiku",
        }
    }
}

/// 模型单价（USD / 1M tokens），用于预估花费。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPricing {
    pub input_per_million: f64,
    pub output_per_million: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_per_million: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_per_million: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelAlias {
    pub id: String,
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<ClaudeModelTier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<ModelPricing>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub protocol: ProviderProtocol,
    pub base_url: String,
    pub models: Vec<ModelAlias>,
    pub capabilities: ProviderCapabilities,
    pub enabled: bool,
    /// 是否已配置 API Key（持久化于 config，不存储密钥本身）。
    #[serde(default)]
    pub has_api_key: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    Light,
    #[default]
    Dark,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub gateway_port: u16,
    pub auto_start_gateway: bool,
    pub bind_address: String,
    #[serde(default)]
    pub appearance: AppearanceMode,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            gateway_port: 8787,
            auto_start_gateway: true,
            bind_address: "127.0.0.1".to_string(),
            appearance: AppearanceMode::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestLogEntry {
    pub id: String,
    pub timestamp: String,
    pub method: String,
    pub path: String,
    pub client: Option<String>,
    pub workspace: Option<String>,
    pub profile_id: Option<String>,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub status: u16,
    pub latency_ms: u64,
    pub error: Option<String>,
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub total_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_key: Option<String>,
    /// 客户端工具级会话 ID（Claude Code session / Codex session_id header）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_session_id: Option<String>,
    /// Codex 对话线 ID（thread_id header）；Claude Code 通常为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub message_count: u32,
    #[serde(default)]
    pub turn_number: u32,
    #[serde(default)]
    pub is_multi_turn: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogContentNode {
    pub role: Option<String>,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<LogContentNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationAnalysis {
    pub conversation_key: Option<String>,
    pub message_count: u32,
    pub turn_number: u32,
    pub is_multi_turn: bool,
    pub has_system: bool,
    pub has_tool_use: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_client_session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestLogDetailPayload {
    pub request_messages: Vec<LogContentNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<LogContentNode>,
    pub analysis: ConversationAnalysis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestLogDetailView {
    pub log: RequestLogEntry,
    pub request_messages: Vec<LogContentNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<LogContentNode>,
    pub analysis: ConversationAnalysis,
    pub related_requests: Vec<RequestLogEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayStatus {
    pub running: bool,
    pub port: u16,
    pub bind_address: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultStatus {
    pub locked: bool,
    pub uses_master_password: bool,
    /// 凭证库快照是否已加载，可用于读取密钥。
    pub ready: bool,
    /// 是否已开启「启动时用本机钥匙串自动解锁」。
    #[serde(default)]
    pub remember_unlock_in_keychain: bool,
}

/// 应用启动时一次性返回的轻量快照，避免前端多次 invoke 阻塞首屏。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapSnapshot {
    pub settings: AppSettings,
    pub gateway: GatewayStatus,
    pub vault: VaultStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetVaultMasterPasswordPayload {
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeVaultMasterPasswordPayload {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnlockVaultPayload {
    pub password: String,
    #[serde(default)]
    pub remember_in_keychain: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisableVaultMasterPasswordPayload {
    pub current_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertProviderPayload {
    pub id: Option<String>,
    pub name: String,
    pub protocol: ProviderProtocol,
    pub base_url: String,
    pub api_key: Option<String>,
    pub models: Vec<ModelAlias>,
    pub capabilities: Option<ProviderCapabilities>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelfCheckItem {
    pub id: String,
    pub name: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelfCheckCommand {
    pub name: String,
    pub command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelfCheckReport {
    pub ok: bool,
    pub timestamp: String,
    pub gateway_url: String,
    pub checks: Vec<SelfCheckItem>,
    pub shell_commands: Vec<SelfCheckCommand>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    pub version: u32,
    pub settings: AppSettings,
    pub providers: Vec<Provider>,
    pub default_provider_id: Option<String>,
    #[serde(default)]
    pub project_profiles: Vec<ProjectProfile>,
    #[serde(default)]
    pub manual_profile_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MatchRuleType {
    ExactPath,
    PathPrefix,
    GitRemote,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchRule {
    pub rule_type: MatchRuleType,
    pub pattern: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientBinding {
    pub provider_id: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub project_dir: Option<String>,
    pub match_rule: MatchRule,
    pub bindings: HashMap<String, ClientBinding>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertProjectProfilePayload {
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub project_dir: Option<String>,
    pub match_rule: MatchRule,
    pub bindings: HashMap<String, ClientBinding>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BindSessionPayload {
    pub session_id: String,
    pub project_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ResolveRoutePreviewArgs {
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteContext {
    pub client: Option<String>,
    /// 请求头 `X-Code-Flow-Profile` 的值，对应 `ProjectProfile.id`。
    pub profile: Option<String>,
    pub workspace: Option<String>,
    /// 工具级会话 ID：Claude Code `x-claude-code-session-id` 或 Codex `session_id` header。
    pub session_id: Option<String>,
    /// Codex 对话线 ID（`thread_id` header），用于 conversation 分组。
    #[serde(default)]
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedRoute {
    pub provider_id: String,
    pub model: String,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub workspace: Option<String>,
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UsageTotals {
    pub request_count: u64,
    pub requests_with_usage: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    #[serde(default)]
    pub estimated_cost_usd: f64,
    #[serde(default)]
    pub priced_request_count: u64,
    #[serde(default)]
    pub unpriced_request_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UsageBreakdown {
    pub key: String,
    pub label: String,
    pub request_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    #[serde(default)]
    pub estimated_cost_usd: f64,
    #[serde(default)]
    pub priced_request_count: u64,
    #[serde(default)]
    pub unpriced_request_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<String>,
    /// 该 Client Session 下 distinct conversation 数量。
    #[serde(default)]
    pub conversation_count: u64,
    /// 统计来自持久化 Session 表（请求明细可能已被日志轮转裁掉）。
    #[serde(default)]
    pub partial_history: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientSessionRecord {
    pub session_id: String,
    pub client: Option<String>,
    pub workspace: Option<String>,
    pub profile_id: Option<String>,
    pub provider_id: Option<String>,
    pub started_at: String,
    pub last_seen_at: String,
    pub request_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub total_tokens: u64,
    pub estimated_cost_usd: f64,
    pub conversation_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationRecord {
    pub conversation_key: String,
    pub client: Option<String>,
    pub workspace: Option<String>,
    pub profile_id: Option<String>,
    pub provider_id: Option<String>,
    pub client_session_id: Option<String>,
    pub thread_id: Option<String>,
    pub started_at: String,
    pub last_seen_at: String,
    pub request_count: u64,
    pub turn_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub total_tokens: u64,
    pub estimated_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionActivityStatus {
    Active,
    Idle,
    Archived,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionConversationOverview {
    pub conversation_key: String,
    pub summary: String,
    pub turn_count: u64,
    pub model: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub context_usage_percent: Option<f64>,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientSessionOverview {
    pub session_id: String,
    pub client: Option<String>,
    pub workspace: Option<String>,
    pub project_label: Option<String>,
    pub profile_id: Option<String>,
    pub provider_id: Option<String>,
    pub provider_name: Option<String>,
    pub started_at: String,
    pub last_seen_at: String,
    pub status: SessionActivityStatus,
    pub model: Option<String>,
    pub context_usage_percent: Option<f64>,
    pub conversation_count: u64,
    pub request_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub total_tokens: u64,
    pub estimated_cost_usd: f64,
    pub conversations: Vec<SessionConversationOverview>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DailyUsage {
    pub date: String,
    pub request_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    #[serde(default)]
    pub estimated_cost_usd: f64,
    #[serde(default)]
    pub priced_request_count: u64,
    #[serde(default)]
    pub unpriced_request_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TimeGranularity {
    #[default]
    Daily,
    Hourly,
    Minute,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UsageSummaryQuery {
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub end: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub granularity: TimeGranularity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageSummary {
    pub totals: UsageTotals,
    pub by_provider: Vec<UsageBreakdown>,
    pub by_model: Vec<UsageBreakdown>,
    pub by_client: Vec<UsageBreakdown>,
    #[serde(default)]
    pub by_client_session: Vec<UsageBreakdown>,
    #[serde(default)]
    pub by_conversation: Vec<UsageBreakdown>,
    pub daily: Vec<DailyUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filtered_provider_id: Option<String>,
}

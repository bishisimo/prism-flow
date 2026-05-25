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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelAlias {
    pub id: String,
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<ClaudeModelTier>,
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
    #[serde(default)]
    pub request_logs: Vec<RequestLogEntry>,
}

impl AppConfig {
    pub const MAX_LOGS: usize = 500;

    pub fn push_log(&mut self, entry: RequestLogEntry) {
        self.request_logs.insert(0, entry);
        if self.request_logs.len() > Self::MAX_LOGS {
            self.request_logs.truncate(Self::MAX_LOGS);
        }
    }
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
    pub match_rule: MatchRule,
    pub bindings: HashMap<String, ClientBinding>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertProjectProfilePayload {
    pub id: Option<String>,
    pub name: String,
    pub match_rule: MatchRule,
    pub bindings: HashMap<String, ClientBinding>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteContext {
    pub client: Option<String>,
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedRoute {
    pub provider_id: String,
    pub model: String,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub workspace: Option<String>,
    pub client: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UsageTotals {
    pub request_count: u64,
    pub requests_with_usage: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UsageBreakdown {
    pub key: String,
    pub label: String,
    pub request_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DailyUsage {
    pub date: String,
    pub request_count: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageSummary {
    pub totals: UsageTotals,
    pub by_provider: Vec<UsageBreakdown>,
    pub by_model: Vec<UsageBreakdown>,
    pub by_client: Vec<UsageBreakdown>,
    pub daily: Vec<DailyUsage>,
}

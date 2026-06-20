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

    pub fn discovery_id(&self) -> &'static str {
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

/// 全局模型定义（模型注册表中的规范描述）。
///
/// `model_ref` 是稳定引用键，Provider 通过 ModelAlias.registry_id 引用此键。
/// `name` 是上游 API 的模型名称（如 `gpt-4o`、`claude-sonnet-4-20250514`），随版本迭代可变。
/// `tags` 用于区分通用模型和渠道专属模型（如 `["channel:azure"]`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelDefinition {
    /// 稳定引用键，创建后不可变。Provider 的 ModelAlias.registry_id 指向此值。
    pub model_ref: String,
    /// 上游 API 认可的模型名称，发给上游的实际标识。随模型版本迭代可变。
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<ModelPricing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_context: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports_streaming: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports_tools: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports_vision: Option<bool>,
}

/// 全局模型注册表。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRegistry {
    pub models: Vec<ModelDefinition>,
}

impl Default for ModelRegistry {
    fn default() -> Self {
        Self { models: Vec::new() }
    }
}

impl ModelRegistry {
    /// 按稳定引用键查找模型定义。
    pub fn get(&self, model_ref: &str) -> Option<&ModelDefinition> {
        self.models.iter().find(|m| m.model_ref == model_ref)
    }

    /// 按上游 API 名称查找模型定义（兜底用）。
    pub fn find_by_name(&self, name: &str) -> Option<&ModelDefinition> {
        self.models.iter().find(|m| m.name == name)
    }

    /// 验证所有 provider 引用的 registry_id 是否有效，返回无效引用列表。
    pub fn validate_references(&self, providers: &[Provider]) -> Vec<String> {
        let mut invalid = Vec::new();
        for provider in providers {
            for alias in &provider.models {
                if self.get(&alias.registry_id).is_none() {
                    invalid.push(format!(
                        "{}: {}",
                        provider.name, alias.registry_id
                    ));
                }
            }
        }
        invalid
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelAlias {
    /// 引用 ModelDefinition.model_ref（必填）。
    pub registry_id: String,
    /// Anthropic tier 映射（下游约定：opus / sonnet / haiku / default）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<ClaudeModelTier>,
    /// false（默认）= 继承注册表的定价和上下文；true = 使用渠道自定义配置。
    #[serde(default)]
    pub is_customized: bool,
    /// 仅当 is_customized = true 时生效的渠道自定义定价。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<ModelPricing>,
    /// 仅当 is_customized = true 时生效的渠道自定义上下文窗口。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_context: Option<u32>,
}

impl ModelAlias {
    /// 获取该 alias 对应的上游模型名称（发送给 provider 的实际模型名）。
    /// 解析链：ModelDefinition.name → registry_id 兜底。
    pub fn effective_upstream_id<'a>(&'a self, registry: &'a ModelRegistry) -> &'a str {
        registry
            .get(&self.registry_id)
            .map(|d| d.name.as_str())
            .unwrap_or(&self.registry_id)
    }

    /// 获取该 alias 的所有可匹配名称（用于匹配入站请求）。
    /// 返回上游名称、model_ref（如果与 name 不同）、tier 发现名。
    pub fn matchable_names(&self, registry: &ModelRegistry) -> Vec<String> {
        let mut names = Vec::new();
        if let Some(def) = registry.get(&self.registry_id) {
            names.push(def.name.clone());
            if def.model_ref != def.name {
                names.push(def.model_ref.clone());
            }
        } else {
            names.push(self.registry_id.clone());
        }
        if let Some(ref tier) = self.tier {
            let tid = tier.discovery_id().to_string();
            if !names.contains(&tid) {
                names.push(tid);
            }
        }
        names
    }

    /// 解析该 alias 对应的上游上下文窗口（u64），用于会话视图与用量统计。
    /// 解析链：is_customized → alias.max_context → registry → provider.capabilities
    pub fn resolve_max_context(&self, provider: &Provider, registry: &ModelRegistry) -> u64 {
        if self.is_customized {
            if let Some(ctx) = self.max_context {
                return ctx as u64;
            }
        }
        if let Some(def) = registry.get(&self.registry_id) {
            if let Some(ctx) = def.max_context {
                return ctx as u64;
            }
        }
        provider.capabilities.max_context as u64
    }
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
    /// 上游请求代理地址（HTTP / SOCKS5），如 `http://127.0.0.1:7890` 或 `socks5://127.0.0.1:1080`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    Light,
    #[default]
    Dark,
    System,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProviderSwitchMode {
    #[default]
    FollowDefault,
    SessionBind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub gateway_port: u16,
    pub auto_start_gateway: bool,
    pub bind_address: String,
    #[serde(default)]
    pub appearance: AppearanceMode,
    /// 自动归档天数：0 表示不归档，>0 表示删除 N 天前的请求日志明细。
    #[serde(default)]
    pub archive_after_days: u32,
    /// 是否对请求日志明细启用 zstd 压缩存储。
    #[serde(default)]
    pub compress_details: bool,
    /// 是否启用 Gateway 调试日志（等效于 RUST_LOG=debug）。
    #[serde(default)]
    pub gateway_debug_log: bool,
    /// 关闭主窗口时隐藏到菜单栏托盘，而非退出应用。
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    /// 默认 Provider 变更时会话行为。
    #[serde(default)]
    pub provider_switch_mode: ProviderSwitchMode,
}

fn default_close_to_tray() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            gateway_port: 8787,
            auto_start_gateway: true,
            bind_address: "127.0.0.1".to_string(),
            appearance: AppearanceMode::default(),
            archive_after_days: 0,
            compress_details: false,
            gateway_debug_log: false,
            close_to_tray: true,
            provider_switch_mode: ProviderSwitchMode::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorLayer {
    Gateway,
    Upstream,
    Client,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    UpstreamConnectFailed,
    UpstreamTimeout,
    UpstreamStreamAborted,
    UpstreamHttpError,
    GatewayTransformFailed,
    GatewayRouteNotFound,
    ClientInvalidRequest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestErrorDetail {
    pub layer: ErrorLayer,
    pub kind: ErrorKind,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_sent_to_client: Option<u64>,
}

impl RequestErrorDetail {
    pub fn log_message(&self) -> String {
        format!("{}/{}: {}", layer_slug(self.layer), kind_slug(self.kind), self.message)
    }
}

fn layer_slug(layer: ErrorLayer) -> &'static str {
    match layer {
        ErrorLayer::Gateway => "gateway",
        ErrorLayer::Upstream => "upstream",
        ErrorLayer::Client => "client",
    }
}

fn kind_slug(kind: ErrorKind) -> &'static str {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestOutcome {
    Ok,
    Partial,
    Failed,
}

impl Default for RequestOutcome {
    fn default() -> Self {
        Self::Ok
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
    /// 客户端请求中的原始模型名（映射前），用于调试路由问题。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_model: Option<String>,
    pub status: u16,
    pub latency_ms: u64,
    pub error: Option<String>,
    #[serde(default)]
    pub outcome: RequestOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_detail: Option<RequestErrorDetail>,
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
    /// Upstream TCP+TLS connect time in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_connect_ms: Option<u64>,
    /// Time to first token (streaming) or total upstream latency (non-streaming).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_ms: Option<u64>,
}

impl RequestLogEntry {
    pub fn apply_error_detail(&mut self, detail: RequestErrorDetail, bytes_forwarded: u64) {
        self.outcome = if bytes_forwarded > 0 {
            RequestOutcome::Partial
        } else {
            RequestOutcome::Failed
        };
        self.error = Some(detail.log_message());
        self.error_detail = Some(detail);
    }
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
#[serde(rename_all = "camelCase")]
pub struct PagedRequestLogs {
    pub data: Vec<RequestLogEntry>,
    pub total: i64,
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
    /// 上游请求代理地址（HTTP / SOCKS5），如 `http://127.0.0.1:7890` 或 `socks5://127.0.0.1:1080`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelTestResult {
    pub model: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_connect_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub model_results: Vec<ModelTestResult>,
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
    #[serde(default)]
    pub model_registry: ModelRegistry,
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

/// 项目绑定中的虚拟 Provider：路由时解析为当前全局默认 Provider。
pub const GLOBAL_DEFAULT_BINDING_PROVIDER_ID: &str = "__global_default__";

pub fn is_global_default_binding_provider(provider_id: &str) -> bool {
    provider_id == GLOBAL_DEFAULT_BINDING_PROVIDER_ID
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientBinding {
    pub provider_id: String,
    pub model: String,
}

impl ClientBinding {
    /// 将绑定解析为实际 Provider 与模型；`requested_model` 非空且非 `unknown` 时优先使用。
    pub fn resolve(
        &self,
        default_provider_id: &Option<String>,
        default_model: &str,
        requested_model: &str,
    ) -> crate::error::AppResult<(String, String)> {
        use crate::error::AppError;

        let provider_id = if is_global_default_binding_provider(&self.provider_id) {
            default_provider_id.clone().ok_or_else(|| {
                AppError::Message("未配置全局默认 Provider".into())
            })?
        } else {
            self.provider_id.clone()
        };

        let model = if !requested_model.is_empty() && requested_model != "unknown" {
            requested_model.to_string()
        } else if is_global_default_binding_provider(&self.provider_id)
            && self.model.trim().is_empty()
        {
            default_model.to_string()
        } else {
            self.model.clone()
        };

        Ok((provider_id, model))
    }
}

/// 将自动创建的项目配置恢复为虚拟全局默认绑定（各客户端绑定同一具体 Provider 时）。
pub fn migrate_auto_created_global_default_bindings(config: &mut AppConfig) {
    for profile in &mut config.project_profiles {
        if !profile.auto_created {
            continue;
        }
        let provider_ids: Vec<&str> = profile
            .bindings
            .values()
            .map(|b| b.provider_id.as_str())
            .collect();
        if provider_ids.is_empty() {
            continue;
        }
        let first = provider_ids[0];
        if is_global_default_binding_provider(first) {
            continue;
        }
        if !provider_ids.iter().all(|id| *id == first) {
            continue;
        }
        for binding in profile.bindings.values_mut() {
            binding.provider_id = GLOBAL_DEFAULT_BINDING_PROVIDER_ID.to_string();
            binding.model.clear();
        }
    }
}

/// 一次性启动迁移：v1 → v2
///
/// 在 JSON 层面将旧结构转为新结构：
/// - ModelDefinition: `id` → `model_ref` + `name`
/// - ModelAlias: 移除 `upstream_id`（如果指向不同于 registry 的名称，自动创建新的 ModelDefinition）
/// - version: 1 → 2
///
/// 迁移完成后可安全删除此函数。
pub fn migrate_config_v1_to_v2(raw: &str) -> Option<String> {
    let mut v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let version = v.get("version").and_then(|v| v.as_u64()).unwrap_or(1);
    if version >= 2 {
        return None;
    }

    // 收集需要新建的 ModelDefinition（从 alias.upstream_id 中提取）
    let mut extra_defs: Vec<serde_json::Value> = Vec::new();

    // 迁移 providers 中的 ModelAlias
    if let Some(providers) = v.get_mut("providers").and_then(|p| p.as_array_mut()) {
        for provider in providers {
            if let Some(models) = provider.get_mut("models").and_then(|m| m.as_array_mut()) {
                for alias in models {
                    // 提取 upstream_id
                    let upstream = alias.get("upstream_id").and_then(|u| u.as_str()).map(String::from);
                    let registry_id = alias
                        .get("registry_id")
                        .and_then(|r| r.as_str())
                        .unwrap_or("")
                        .to_string();

                    if let Some(uid) = upstream {
                        if !uid.is_empty() && uid != registry_id {
                            // upstream_id 指向另一个模型，需要为其创建 ModelDefinition
                            extra_defs.push(serde_json::json!({
                                "model_ref": uid,
                                "name": uid
                            }));
                        }
                    }

                    // 移除 upstream_id
                    if let Some(obj) = alias.as_object_mut() {
                        obj.remove("upstream_id");
                    }
                }
            }
        }
    }

    // 迁移 model_registry 中的 ModelDefinition: id → model_ref + name
    if let Some(registry) = v.get_mut("model_registry") {
        if let Some(models) = registry.get_mut("models").and_then(|m| m.as_array_mut()) {
            for def in models.iter_mut() {
                if let Some(obj) = def.as_object_mut() {
                    if let Some(id_val) = obj.remove("id") {
                        let id_str = id_val.as_str().unwrap_or("").to_string();
                        obj.entry("model_ref".to_string()).or_insert(id_val);
                        obj.entry("name".to_string())
                            .or_insert(serde_json::Value::String(id_str));
                    }
                }
            }
            // 追加从 upstream_id 提取的额外定义（去重）
            for extra in &extra_defs {
                let ref_key = extra.get("model_ref").and_then(|r| r.as_str()).unwrap_or("");
                let already_exists = models.iter().any(|m| {
                    m.get("model_ref").and_then(|r| r.as_str()) == Some(ref_key)
                });
                if !already_exists {
                    models.push(extra.clone());
                }
            }
        }
    }

    // 更新版本号
    if let Some(version) = v.get_mut("version") {
        *version = serde_json::json!(2);
    }

    serde_json::to_string_pretty(&v).ok()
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
    #[serde(default)]
    pub auto_created: bool,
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
    /// 请求头 `X-Prism-Flow-Profile` 的值，对应 `ProjectProfile.id`。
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
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    #[serde(default)]
    pub estimated_cost_usd: f64,
    #[serde(default)]
    pub priced_request_count: u64,
    #[serde(default)]
    pub unpriced_request_count: u64,
    // S 级分析扩展字段
    /// 缓存分析
    #[serde(default)]
    pub cache_hit_rate: f64,          // cache_read / (cache_read + non_cache_input)
    #[serde(default)]
    pub cache_input_tokens: u64,       // raw_input_tokens (non_cache portion, 去重后)
    #[serde(default)]
    pub error_count: u64,              // outcome == Failed
    #[serde(default)]
    pub partial_count: u64,            // outcome == Partial
    #[serde(default)]
    pub ok_count: u64,                 // outcome == Ok
}

/// 缓存命中率分析（按维度分组的缓存表现）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CacheAnalysis {
    /// 整体缓存命中率
    pub overall_hit_rate: f64,
    /// 缓存节省 Token 数（cache_read - cache_write 的净节约）
    pub net_saved_tokens: i64,
    /// 缓存节省金额估算（当定价信息可用时）
    pub estimated_savings_usd: f64,
    /// 实际缓存读取花费
    pub cache_read_cost: f64,
    /// 缓存写入花费
    pub cache_write_cost: f64,
    /// 按模型分组的缓存命中排名 top 10
    pub by_model: Vec<CacheBreakdownItem>,
    /// 按 Provider 分组的缓存命中排名
    pub by_provider: Vec<CacheBreakdownItem>,
    /// 每日缓存命中率趋势
    pub daily_trend: Vec<DailyCacheTrend>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheBreakdownItem {
    pub key: String,
    pub label: String,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub non_cache_input: u64,
    pub hit_rate: f64,
    pub request_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyCacheTrend {
    pub date: String,
    pub hit_rate: f64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

/// 错误分析
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ErrorAnalysis {
    /// 整体成功率（ok_count / total）
    pub success_rate: f64,
    /// 整体错误率（error_count / total）
    pub error_rate: f64,
    /// 整体部分失败率（partial_count / total）
    pub partial_rate: f64,
    /// 按 (layer, kind) 分组的错误分布
    pub by_kind: Vec<ErrorKindBreakdown>,
    /// 按 Provider 分组的错误率
    pub by_provider: Vec<ProviderErrorStats>,
    /// 每日成功率趋势
    pub daily_trend: Vec<DailyErrorTrend>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorKindBreakdown {
    pub layer: String,
    pub kind: String,
    pub count: u64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderErrorStats {
    pub provider_id: String,
    pub provider_name: String,
    pub request_count: u64,
    pub error_count: u64,
    pub error_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyErrorTrend {
    pub date: String,
    pub success_rate: f64,
    pub error_count: u64,
    pub total_count: u64,
}

/// 成本异常检测
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CostAnomalyReport {
    /// 日均花费
    pub avg_daily_cost: f64,
    /// 最近一天的环比变化百分比（今日 vs 昨日）
    pub day_over_day_change: Option<f64>,
    /// 最近一周的环比变化百分比（本周 vs 上周）
    pub week_over_week_change: Option<f64>,
    /// 异常标记的天数
    pub anomaly_days: Vec<CostAnomalyDay>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostAnomalyDay {
    pub date: String,
    pub cost: f64,
    pub baseline_avg: Option<f64>,
    pub deviation_percent: Option<f64>,
    pub is_spike: bool,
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
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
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
    // S 级分析扩展
    /// raw_input_tokens（用于计算缓存命中率，归一化前的原始值）
    #[serde(default)]
    pub cache_input_tokens: u64,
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
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    #[serde(default)]
    pub estimated_cost_usd: f64,
    #[serde(default)]
    pub priced_request_count: u64,
    #[serde(default)]
    pub unpriced_request_count: u64,
    // S 级分析扩展
    /// 当日 raw_input_tokens（cache 前的原始输入）
    #[serde(default)]
    pub cache_input_tokens: u64,
    /// 当日错误数
    #[serde(default)]
    pub error_count: u64,
    /// 当日部分失败数
    #[serde(default)]
    pub partial_count: u64,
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
    // S 级分析
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_analysis: Option<CacheAnalysis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_analysis: Option<ErrorAnalysis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_anomaly: Option<CostAnomalyReport>,
}

/// 费用重算预览：按 (provider, model) 分组的记录数。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostRecalcPreviewItem {
    pub provider_id: String,
    /// 前端展示用的 Provider 名称（在 commands 层填充）。
    #[serde(default)]
    pub provider_name: String,
    pub model: String,
    pub record_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertModelDefinitionPayload {
    /// 稳定引用键（创建时必填，编辑时用于匹配已有定义）。
    pub model_ref: String,
    /// 上游 API 认可的模型名称。
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pricing: Option<ModelPricing>,
    #[serde(default)]
    pub max_context: Option<u32>,
    #[serde(default)]
    pub max_output: Option<u32>,
    #[serde(default)]
    pub supports_streaming: Option<bool>,
    #[serde(default)]
    pub supports_tools: Option<bool>,
    #[serde(default)]
    pub supports_vision: Option<bool>,
}

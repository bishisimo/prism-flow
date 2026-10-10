use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderProtocol {
    /// 上游 OpenAI Chat Completions：`/v1/chat/completions`
    OpenAiCompatible,
    /// 上游 OpenAI Responses：`/v1/responses`（Codex 推荐）
    /// 显式 rename：避免 `OpenAi` → `open_ai` 变成 `open_ai_responses`，与前端 `openai_responses` 不一致。
    #[serde(rename = "openai_responses", alias = "open_ai_responses")]
    OpenAiResponses,
    /// 上游 Anthropic Messages：`/v1/messages`
    AnthropicCompatible,
}

impl ProviderProtocol {
    /// 该协议唯一对应的上游探测/转发路径标签。
    pub fn upstream_wire_label(&self) -> &'static str {
        match self {
            Self::OpenAiCompatible => "chat",
            Self::OpenAiResponses => "responses",
            Self::AnthropicCompatible => "messages",
        }
    }
}

#[cfg(test)]
mod protocol_serde_tests {
    use super::ProviderProtocol;

    #[test]
    fn frontend_openai_responses_wire_deserializes() {
        let p: ProviderProtocol =
            serde_json::from_str(r#""openai_responses""#).expect("frontend wire");
        assert_eq!(p, ProviderProtocol::OpenAiResponses);
        assert_eq!(serde_json::to_string(&p).unwrap(), r#""openai_responses""#);
    }

    #[test]
    fn legacy_open_ai_responses_alias_deserializes() {
        let p: ProviderProtocol =
            serde_json::from_str(r#""open_ai_responses""#).expect("legacy alias");
        assert_eq!(p, ProviderProtocol::OpenAiResponses);
    }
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

    /// 精确匹配 Claude Code 门面名 / tier 短名（不含 `claude-sonnet-4-…` 这类完整型号）。
    pub fn from_discovery_id(name: &str) -> Option<Self> {
        match name.trim() {
            "claude" | "default" => Some(Self::Default),
            "claude-opus" | "opus" => Some(Self::Opus),
            "claude-sonnet" | "sonnet" => Some(Self::Sonnet),
            "claude-haiku" | "haiku" => Some(Self::Haiku),
            _ => None,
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
                    invalid.push(format!("{}: {}", provider.name, alias.registry_id));
                }
            }
        }
        invalid
    }
}

fn default_true() -> bool {
    true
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
    /// 是否对外发布到下游 `/v1/models`（默认同步库存不自动全量对外时可关闭）。
    #[serde(default = "default_true")]
    pub published: bool,
}

/// 内置渠道种类；`None` 表示纯自定义 Provider。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    DeepSeek,
}

/// 公开模型到上游通道的一条候选路由。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteCandidate {
    pub provider_id: String,
    /// 发给上游的实际模型名。
    pub upstream_model: String,
    /// 越小越优先。
    #[serde(default)]
    pub priority: u32,
}

/// 公开模型 ID → 有序上游候选（旧结构；加载时迁入 ModelProxy）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRoute {
    pub public_id: String,
    #[serde(default)]
    pub candidates: Vec<RouteCandidate>,
}

/// 核心模型代理：客户端可见名最终落到的稳定 ID → 上游候选。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelProxy {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub candidates: Vec<RouteCandidate>,
}

/// 单个客户端的进线映射条目：客户端可见模型名 → 代理 ID。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientModelEntry {
    pub client_model: String,
    pub proxy_id: String,
    #[serde(default = "default_true")]
    pub published: bool,
    #[serde(default)]
    pub is_default: bool,
}

/// 按客户端的门面映射表。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientModelMap {
    pub client: String,
    #[serde(default)]
    pub entries: Vec<ClientModelEntry>,
}

/// 新建 / 更新模型代理的载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertModelProxyPayload {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub candidates: Vec<RouteCandidate>,
    /// 各客户端门面暴露名；写入时会同步到对应 ClientModelMap。
    #[serde(default)]
    pub client_aliases: Vec<ClientProxyAlias>,
}

/// 代理在某客户端上的暴露名。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientProxyAlias {
    pub client: String,
    pub client_model: String,
    #[serde(default = "default_true")]
    pub published: bool,
    #[serde(default)]
    pub is_default: bool,
}

/// 上游账户余额（渠道 Driver 返回）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceInfo {
    pub is_available: bool,
    #[serde(default)]
    pub balances: Vec<BalanceEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceEntry {
    pub currency: String,
    pub total_balance: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_balance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topped_up_balance: Option<String>,
}

/// 从上游 `/models` 同步到的远程模型条目。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteModel {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
}

/// 同步上游模型的结果摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncModelsResult {
    pub ok: bool,
    pub message: String,
    pub imported: usize,
    pub published: usize,
    pub models: Vec<String>,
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

    /// 判断请求模型名是否命中该 alias（上游名、model_ref、tier 发现名或短名）。
    pub fn matches_name(&self, requested: &str, registry: &ModelRegistry) -> bool {
        if let Some(def) = registry.get(&self.registry_id) {
            if def.name == requested || def.model_ref == requested {
                return true;
            }
        } else if self.registry_id == requested {
            return true;
        }
        self.tier
            .as_ref()
            .is_some_and(|tier| requested == tier.discovery_id() || requested == tier.as_str())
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
    /// 内置渠道种类；缺省为纯自定义。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_kind: Option<ChannelKind>,
    /// 允许未登记模型名原样透传到该 Provider（默认关闭）。
    #[serde(default)]
    pub allow_passthrough: bool,
    /// 已废弃：曾用于在 OpenAI 兼容内嵌套 Chat/Responses；加载时迁移为独立协议。
    #[serde(default, skip_serializing)]
    pub openai_upstream_api: Option<String>,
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
    /// 自动归档天数：0 表示不归档，>0 表示删除 N 天前的请求详情（消息体等），统计元数据保留。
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
        format!(
            "{}/{}: {}",
            layer_slug(self.layer),
            kind_slug(self.kind),
            self.message
        )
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
    /// 是否仍保留请求详情（消息体等）；归档后为 false。
    #[serde(default = "default_true")]
    pub detail_present: bool,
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

/// 用量聚合所需的请求元数据列，不含 method/path/详情体。
#[derive(Debug, Clone)]
pub struct UsageFact {
    pub timestamp: String,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub client: Option<String>,
    pub workspace: Option<String>,
    pub client_session_id: Option<String>,
    pub conversation_key: Option<String>,
    pub outcome: RequestOutcome,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub estimated_cost_usd: Option<f64>,
    pub error_detail: Option<RequestErrorDetail>,
}

impl From<&RequestLogEntry> for UsageFact {
    fn from(log: &RequestLogEntry) -> Self {
        Self {
            timestamp: log.timestamp.clone(),
            provider_id: log.provider_id.clone(),
            model: log.model.clone(),
            client: log.client.clone(),
            workspace: log.workspace.clone(),
            client_session_id: log.client_session_id.clone(),
            conversation_key: log.conversation_key.clone(),
            outcome: log.outcome,
            input_tokens: log.input_tokens,
            output_tokens: log.output_tokens,
            total_tokens: log.total_tokens,
            cache_read_tokens: log.cache_read_tokens,
            cache_write_tokens: log.cache_write_tokens,
            estimated_cost_usd: log.estimated_cost_usd,
            error_detail: log.error_detail.clone(),
        }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_kind: Option<ChannelKind>,
    #[serde(default)]
    pub allow_passthrough: bool,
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
    /// 实际探测 URL（含协议规范化后的路径），便于确认是否打到 /v1/...。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_url: Option<String>,
    /// chat / responses / messages
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_kind: Option<String>,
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
    /// 遗留公开路由表；加载后迁入 model_proxies，写入时与之同步以便兼容。
    #[serde(default)]
    pub model_routes: Vec<ModelRoute>,
    /// 核心模型代理（选路真相源）。
    #[serde(default)]
    pub model_proxies: Vec<ModelProxy>,
    /// 按客户端的进线门面映射。
    #[serde(default)]
    pub client_model_maps: Vec<ClientModelMap>,
}

/// 启动时确保模型代理数据面可用：迁移旧 routes、从库存补全路由、同步客户端门面。
pub fn ensure_model_first_config(config: &mut AppConfig) {
    migrate_openai_upstream_api_to_protocol(config);
    ensure_model_proxy_config(config);
}

/// 将嵌套的 `openai_upstream_api=responses` 迁移为独立协议 `openai_responses`。
fn migrate_openai_upstream_api_to_protocol(config: &mut AppConfig) {
    for provider in &mut config.providers {
        let legacy = provider
            .openai_upstream_api
            .as_deref()
            .map(|s| s.eq_ignore_ascii_case("responses"))
            .unwrap_or(false);
        if legacy && provider.protocol == ProviderProtocol::OpenAiCompatible {
            provider.protocol = ProviderProtocol::OpenAiResponses;
        }
        provider.openai_upstream_api = None;
    }
}

/// 确保 model_proxies / client_model_maps 可用，并与遗留 model_routes 同步。
pub fn ensure_model_proxy_config(config: &mut AppConfig) {
    migrate_model_routes_to_proxies(config);
    merge_inventory_into_proxies(config);
    ensure_client_model_maps(config);
    sync_model_routes_from_proxies(config);
}

fn migrate_model_routes_to_proxies(config: &mut AppConfig) {
    if !config.model_proxies.is_empty() {
        return;
    }
    if config.model_routes.is_empty() {
        return;
    }
    config.model_proxies = config
        .model_routes
        .iter()
        .map(|route| ModelProxy {
            id: route.public_id.clone(),
            display_name: route.public_id.clone(),
            enabled: true,
            candidates: route.candidates.clone(),
        })
        .collect();
}

/// 将 Provider 库存模型合并进代理表，供绑定与按真实型号透传；不删除用户已有代理。
fn merge_inventory_into_proxies(config: &mut AppConfig) {
    for provider in &config.providers {
        for (idx, alias) in provider.models.iter().enumerate() {
            let proxy_id = alias.registry_id.clone();
            if proxy_id.trim().is_empty() {
                continue;
            }
            let upstream = alias
                .effective_upstream_id(&config.model_registry)
                .to_string();
            let candidate = RouteCandidate {
                provider_id: provider.id.clone(),
                upstream_model: upstream,
                priority: idx as u32,
            };

            if let Some(proxy) = config.model_proxies.iter_mut().find(|p| p.id == proxy_id) {
                if !proxy.candidates.iter().any(|c| {
                    c.provider_id == candidate.provider_id
                        && c.upstream_model == candidate.upstream_model
                }) {
                    proxy.candidates.push(candidate);
                }
            } else {
                config.model_proxies.push(ModelProxy {
                    id: proxy_id.clone(),
                    display_name: proxy_id,
                    enabled: true,
                    candidates: vec![candidate],
                });
            }
        }
    }
    config.model_proxies.sort_by(|a, b| a.id.cmp(&b.id));
}

fn ensure_client_model_maps(config: &mut AppConfig) {
    // 不再维护名为 default 的伪客户端；历史空槽直接去掉
    config
        .client_model_maps
        .retain(|m| m.client != "default" || !m.entries.is_empty());
    config.client_model_maps.retain(|m| m.client != "default");

    for client in ["claude-code", "codex"] {
        if !config.client_model_maps.iter().any(|m| m.client == client) {
            config.client_model_maps.push(ClientModelMap {
                client: client.to_string(),
                entries: Vec::new(),
            });
        }
    }

    // 未绑定的内置占位名会拦截透传；启动时清掉，可见名改由用户按需添加并绑定。
    for map in &mut config.client_model_maps {
        if looks_like_legacy_codex_proxy_seed(map, &config.model_proxies)
            || looks_like_unbound_builtin_preset(map)
        {
            map.entries.clear();
        }
    }
}

const CODEX_DEFAULT_MODELS: &[&str] = &["gpt-5", "gpt-5-mini", "o4-mini"];
const CLAUDE_CODE_DEFAULT_MODELS: &[&str] =
    &["claude", "claude-sonnet", "claude-opus", "claude-haiku"];

/// 旧逻辑把全部启用代理 ID 直接当作 Codex 可选模型。
fn looks_like_legacy_codex_proxy_seed(map: &ClientModelMap, proxies: &[ModelProxy]) -> bool {
    if map.client != "codex" {
        return false;
    }
    let enabled: Vec<&ModelProxy> = proxies.iter().filter(|p| p.enabled).collect();
    if enabled.is_empty() || map.entries.is_empty() {
        return false;
    }
    if map.entries.len() != enabled.len() {
        return false;
    }
    let all_identity = map
        .entries
        .iter()
        .all(|e| e.client_model == e.proxy_id && enabled.iter().any(|p| p.id == e.proxy_id));
    if !all_identity {
        return false;
    }
    enabled
        .iter()
        .all(|p| map.entries.iter().any(|e| e.proxy_id == p.id))
}

fn looks_like_unbound_builtin_preset(map: &ClientModelMap) -> bool {
    if map.entries.is_empty() || map.entries.iter().any(|e| !e.proxy_id.trim().is_empty()) {
        return false;
    }
    let preset = match map.client.as_str() {
        "codex" => CODEX_DEFAULT_MODELS,
        "claude-code" => CLAUDE_CODE_DEFAULT_MODELS,
        _ => return false,
    };
    map.entries.len() == preset.len()
        && map
            .entries
            .iter()
            .all(|e| preset.contains(&e.client_model.as_str()))
        && preset
            .iter()
            .all(|name| map.entries.iter().any(|e| e.client_model == *name))
}

fn sync_model_routes_from_proxies(config: &mut AppConfig) {
    config.model_routes = config
        .model_proxies
        .iter()
        .filter(|p| p.enabled)
        .map(|p| ModelRoute {
            public_id: p.id.clone(),
            candidates: p.candidates.clone(),
        })
        .collect();
}

/// 供控制面在仅更新门面时同步遗留 routes 字段。
pub fn sync_model_routes_from_proxies_pub(config: &mut AppConfig) {
    sync_model_routes_from_proxies(config);
}

/// 从各 Provider 库存合并进 ModelProxy（兼容旧调用点）。
pub fn rebuild_model_routes(config: &mut AppConfig) {
    ensure_model_proxy_config(config);
}

/// 按代理 ID 查找已启用代理。
pub fn find_model_proxy<'a>(config: &'a AppConfig, proxy_id: &str) -> Option<&'a ModelProxy> {
    config
        .model_proxies
        .iter()
        .find(|p| p.id == proxy_id && p.enabled)
}

/// 查找某客户端门面映射表。
pub fn find_client_model_map<'a>(
    config: &'a AppConfig,
    client: &str,
) -> Option<&'a ClientModelMap> {
    config.client_model_maps.iter().find(|m| m.client == client)
}

/// 将代理的 client_aliases 写回各 ClientModelMap。
pub fn apply_proxy_client_aliases(
    config: &mut AppConfig,
    proxy_id: &str,
    aliases: &[ClientProxyAlias],
) {
    for map in &mut config.client_model_maps {
        map.entries.retain(|e| e.proxy_id != proxy_id);
    }
    for alias in aliases {
        let client = alias.client.trim();
        if client.is_empty() || alias.client_model.trim().is_empty() {
            continue;
        }
        if !config.client_model_maps.iter().any(|m| m.client == client) {
            config.client_model_maps.push(ClientModelMap {
                client: client.to_string(),
                entries: Vec::new(),
            });
        }
        let map = config
            .client_model_maps
            .iter_mut()
            .find(|m| m.client == client)
            .expect("map just ensured");
        map.entries.retain(|e| e.client_model != alias.client_model);
        if alias.is_default {
            for e in &mut map.entries {
                e.is_default = false;
            }
        }
        map.entries.push(ClientModelEntry {
            client_model: alias.client_model.trim().to_string(),
            proxy_id: proxy_id.to_string(),
            published: alias.published,
            is_default: alias.is_default,
        });
    }
}

/// 收集某代理当前在各客户端上的别名。
pub fn collect_proxy_client_aliases(config: &AppConfig, proxy_id: &str) -> Vec<ClientProxyAlias> {
    let mut out = Vec::new();
    for map in &config.client_model_maps {
        for entry in &map.entries {
            if entry.proxy_id == proxy_id {
                out.push(ClientProxyAlias {
                    client: map.client.clone(),
                    client_model: entry.client_model.clone(),
                    published: entry.published,
                    is_default: entry.is_default,
                });
            }
        }
    }
    out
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
                    let upstream = alias
                        .get("upstream_id")
                        .and_then(|u| u.as_str())
                        .map(String::from);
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
                let ref_key = extra
                    .get("model_ref")
                    .and_then(|r| r.as_str())
                    .unwrap_or("");
                let already_exists = models
                    .iter()
                    .any(|m| m.get("model_ref").and_then(|r| r.as_str()) == Some(ref_key));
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
pub struct RouteContext {
    pub client: Option<String>,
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
    /// 发给上游的模型名（与 upstream_model 一致，兼容旧日志字段）。
    pub model: String,
    pub workspace: Option<String>,
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// 对外公开模型 / 代理 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_model: Option<String>,
    /// 核心模型代理 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_id: Option<String>,
    /// 命中的客户端门面模型名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_model: Option<String>,
    /// 实际上游模型名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_model: Option<String>,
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
    pub cache_hit_rate: f64, // cache_read / (cache_read + non_cache_input)
    #[serde(default)]
    pub cache_input_tokens: u64, // raw_input_tokens (non_cache portion, 去重后)
    #[serde(default)]
    pub error_count: u64, // outcome == Failed
    #[serde(default)]
    pub partial_count: u64, // outcome == Partial
    #[serde(default)]
    pub ok_count: u64, // outcome == Ok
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
    /// 最近一次请求的上游模型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_model: Option<String>,
    /// 最近一次请求的 input tokens，用于上下文占用估算。
    #[serde(default)]
    pub last_input_tokens: u64,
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
    /// 首次用户消息摘要；写入后不再覆盖。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// 最近一次请求的上游模型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_model: Option<String>,
    #[serde(default)]
    pub last_input_tokens: u64,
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
pub struct ProviderLatencyStat {
    pub provider_id: String,
    pub request_count: u64,
    pub avg_connect_ms: u64,
    pub avg_ttft_ms: u64,
    pub avg_total_ms: u64,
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

#[cfg(test)]
mod codex_facade_seed_tests {
    use super::*;

    fn proxy(id: &str) -> ModelProxy {
        ModelProxy {
            id: id.into(),
            display_name: id.into(),
            enabled: true,
            candidates: vec![],
        }
    }

    #[test]
    fn empty_codex_map_stays_empty() {
        let mut config = AppConfig {
            model_proxies: vec![proxy("deepseek-chat"), proxy("claude-sonnet")],
            client_model_maps: vec![],
            ..AppConfig::default()
        };
        ensure_model_proxy_config(&mut config);
        let map = config
            .client_model_maps
            .iter()
            .find(|m| m.client == "codex")
            .expect("codex map");
        assert!(map.entries.is_empty());
        let cc = config
            .client_model_maps
            .iter()
            .find(|m| m.client == "claude-code")
            .expect("claude-code map");
        assert!(cc.entries.is_empty());
    }

    #[test]
    fn legacy_all_proxy_seed_is_cleared() {
        let mut config = AppConfig {
            model_proxies: vec![proxy("deepseek-chat"), proxy("gpt-5")],
            client_model_maps: vec![ClientModelMap {
                client: "codex".into(),
                entries: vec![
                    ClientModelEntry {
                        client_model: "deepseek-chat".into(),
                        proxy_id: "deepseek-chat".into(),
                        published: true,
                        is_default: true,
                    },
                    ClientModelEntry {
                        client_model: "gpt-5".into(),
                        proxy_id: "gpt-5".into(),
                        published: true,
                        is_default: false,
                    },
                ],
            }],
            ..AppConfig::default()
        };
        ensure_model_proxy_config(&mut config);
        let map = config
            .client_model_maps
            .iter()
            .find(|m| m.client == "codex")
            .expect("codex map");
        assert!(map.entries.is_empty());
    }

    #[test]
    fn unbound_builtin_preset_is_cleared() {
        let mut config = AppConfig {
            model_proxies: vec![proxy("deepseek-chat")],
            client_model_maps: vec![ClientModelMap {
                client: "codex".into(),
                entries: vec![
                    ClientModelEntry {
                        client_model: "gpt-5".into(),
                        proxy_id: String::new(),
                        published: true,
                        is_default: true,
                    },
                    ClientModelEntry {
                        client_model: "gpt-5-mini".into(),
                        proxy_id: String::new(),
                        published: true,
                        is_default: false,
                    },
                    ClientModelEntry {
                        client_model: "o4-mini".into(),
                        proxy_id: String::new(),
                        published: true,
                        is_default: false,
                    },
                ],
            }],
            ..AppConfig::default()
        };
        ensure_model_proxy_config(&mut config);
        let map = config
            .client_model_maps
            .iter()
            .find(|m| m.client == "codex")
            .expect("codex map");
        assert!(map.entries.is_empty());
    }

    #[test]
    fn custom_codex_facade_is_preserved() {
        let mut config = AppConfig {
            model_proxies: vec![proxy("deepseek-chat")],
            client_model_maps: vec![ClientModelMap {
                client: "codex".into(),
                entries: vec![ClientModelEntry {
                    client_model: "gpt-5".into(),
                    proxy_id: "deepseek-chat".into(),
                    published: true,
                    is_default: true,
                }],
            }],
            ..AppConfig::default()
        };
        ensure_model_proxy_config(&mut config);
        let map = config
            .client_model_maps
            .iter()
            .find(|m| m.client == "codex")
            .expect("codex map");
        assert_eq!(map.entries.len(), 1);
        assert_eq!(map.entries[0].client_model, "gpt-5");
        assert_eq!(map.entries[0].proxy_id, "deepseek-chat");
    }
}

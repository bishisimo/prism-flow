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
    Fable,
    Mythos,
}

impl ClaudeModelTier {
    /// 从模型名推断家族。haiku / opus / sonnet / fable / mythos 优先于裸 `claude`。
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
        if haystack.contains("fable") {
            return Some(Self::Fable);
        }
        if haystack.contains("mythos") {
            return Some(Self::Mythos);
        }
        if haystack == "default" || haystack == "claude" {
            return Some(Self::Default);
        }
        None
    }

    /// 客户端门面上的发现名。Fable / Mythos 只用于标注，不参与选路。
    pub fn discovery_id(&self) -> Option<&'static str> {
        match self {
            Self::Default => Some("claude"),
            Self::Opus => Some("claude-opus"),
            Self::Sonnet => Some("claude-sonnet"),
            Self::Haiku => Some("claude-haiku"),
            Self::Fable | Self::Mythos => None,
        }
    }

    /// Anthropic 发现列表上的家族标记。Default 不写这个字段。
    pub fn anthropic_family_tier(&self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::Opus => Some("opus"),
            Self::Sonnet => Some("sonnet"),
            Self::Haiku => Some("haiku"),
            Self::Fable => Some("fable"),
            Self::Mythos => Some("mythos"),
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

/// 模型是否仍参与连通性测试与日常使用。过时模型仍可被选路，直到从注册表删除。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModelLifecycle {
    #[default]
    Current,
    Outdated,
}

/// 注册表模型到某个 Provider 账号的一条上游绑定。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelUpstream {
    pub provider_id: String,
    /// 发给该账号的模型名。空则使用 [`ModelDefinition::name`]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_model: Option<String>,
    /// 越小越优先。
    #[serde(default)]
    pub priority: u32,
    /// 该账号上的单价覆盖。空则使用定义上的定价。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<ModelPricing>,
}

impl ModelUpstream {
    /// 实际发给上游的模型名。
    pub fn effective_model<'a>(&'a self, def: &'a ModelDefinition) -> &'a str {
        self.upstream_model
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(def.name.as_str())
    }
}

/// 全局模型定义（模型注册表中的规范描述）。
///
/// `model_ref` 是稳定引用键。`name` 是默认发给上游的模型名称。
/// 一条模型只绑定一个 Provider。多个账号提供同一上游模型时，各建一条模型，再用混合组排序。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelDefinition {
    /// 稳定引用键。创建后由调用方保持不变。
    pub model_ref: String,
    /// 发给上游的默认模型名称。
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
    /// 上游绑定。一条模型只使用一个 Provider；已有的多条绑定仍可读，直到被改成一条。
    #[serde(default)]
    pub upstreams: Vec<ModelUpstream>,
    /// 活跃或过时。缺省为活跃。
    #[serde(default)]
    pub lifecycle: ModelLifecycle,
}

impl ModelDefinition {
    pub fn bare(model_ref: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            model_ref: model_ref.into(),
            name: name.into(),
            group: None,
            tags: Vec::new(),
            pricing: None,
            max_context: None,
            max_output: None,
            supports_streaming: None,
            supports_tools: None,
            supports_vision: None,
            upstreams: Vec::new(),
            lifecycle: ModelLifecycle::Current,
        }
    }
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

    /// 按引用键或上游名称查找。
    pub fn find_by_ref_or_name(&self, name: &str) -> Option<&ModelDefinition> {
        self.get(name).or_else(|| self.find_by_name(name))
    }

    /// 该 Provider 上生命周期为活跃的探测模型名。
    pub fn current_probe_models(&self, provider_id: &str) -> Vec<String> {
        let mut names = Vec::new();
        for def in &self.models {
            if def.lifecycle != ModelLifecycle::Current {
                continue;
            }
            if let Some(binding) = def
                .upstreams
                .iter()
                .find(|upstream| upstream.provider_id == provider_id)
            {
                let name = binding.effective_model(def).to_string();
                if !name.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names
    }

    /// 绑定了不存在的 Provider 的模型，返回 `model_ref: provider_id`。
    pub fn invalid_upstream_providers(&self, providers: &[Provider]) -> Vec<String> {
        let mut invalid = Vec::new();
        for def in &self.models {
            for upstream in &def.upstreams {
                if !providers
                    .iter()
                    .any(|provider| provider.id == upstream.provider_id)
                {
                    invalid.push(format!("{}: {}", def.model_ref, upstream.provider_id));
                }
            }
        }
        invalid
    }

    /// 在绑定到该 Provider 的定义中，按请求名匹配模型与对应绑定。
    pub fn find_binding<'a>(
        &'a self,
        provider_id: &str,
        model_name: &str,
    ) -> Option<(&'a ModelDefinition, &'a ModelUpstream)> {
        let needle = model_name.trim();
        if needle.is_empty() {
            return None;
        }
        for def in &self.models {
            let Some(binding) = def
                .upstreams
                .iter()
                .find(|upstream| upstream.provider_id == provider_id)
            else {
                continue;
            };
            if def.model_ref == needle
                || def.name == needle
                || binding.effective_model(def) == needle
            {
                return Some((def, binding));
            }
        }
        None
    }
}

/// 把上游模型挂到这个 Provider。已挂在本账号上则跳过；引用键被别的账号占用时另建一条，上游名保持不变。
pub fn bind_remote_model(models: &mut Vec<ModelDefinition>, provider_id: &str, remote_id: &str) -> bool {
    let remote_id = remote_id.trim();
    let provider_id = provider_id.trim();
    if remote_id.is_empty() || provider_id.is_empty() {
        return false;
    }
    let already_here = models.iter().any(|model| {
        model.upstreams.iter().any(|upstream| {
            upstream.provider_id == provider_id && upstream.effective_model(model) == remote_id
        }) || (model.model_ref == remote_id
            && model
                .upstreams
                .iter()
                .any(|upstream| upstream.provider_id == provider_id))
    });
    if already_here {
        return false;
    }
    if let Some(def) = models
        .iter_mut()
        .find(|model| model.model_ref == remote_id && model.upstreams.is_empty())
    {
        def.upstreams.push(single_upstream(provider_id));
        return true;
    }
    let model_ref = unique_model_ref(models, remote_id, provider_id);
    let mut def = ModelDefinition::bare(model_ref, remote_id.to_string());
    def.upstreams.push(single_upstream(provider_id));
    models.push(def);
    true
}

fn single_upstream(provider_id: &str) -> ModelUpstream {
    ModelUpstream {
        provider_id: provider_id.to_string(),
        upstream_model: None,
        priority: 0,
        pricing: None,
    }
}

fn unique_model_ref(models: &[ModelDefinition], remote_id: &str, provider_id: &str) -> String {
    if !models.iter().any(|model| model.model_ref == remote_id) {
        return remote_id.to_string();
    }
    let qualified = format!("{remote_id}@{provider_id}");
    if !models.iter().any(|model| model.model_ref == qualified) {
        return qualified;
    }
    let mut n = 2u32;
    loop {
        let candidate = format!("{qualified}-{n}");
        if !models.iter().any(|model| model.model_ref == candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn default_true() -> bool {
    true
}

/// 内置渠道种类；`None` 表示纯自定义 Provider。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    DeepSeek,
    Minimax,
    Kimi,
    Mimo,
    Bailian,
    Siliconflow,
    OpencodeGo,
    OpencodeZen,
    OpenAi,
    OpenRouter,
    Anthropic,
}

/// 模型代理的一个回退目标，指向注册表中的 `model_ref`。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyTarget {
    pub model_ref: String,
    /// 越小越优先。
    #[serde(default)]
    pub priority: u32,
}

/// 混合组：按优先级在多个注册表模型之间回退。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelProxy {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 按优先级指向注册表模型。跨模型回退时有多项。
    #[serde(default)]
    pub targets: Vec<ProxyTarget>,
}

/// 客户端可见模型名到注册表模型或混合组的绑定。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientModelEntry {
    pub client_model: String,
    /// 直接绑定的注册表 `model_ref`。与 `proxy_id` 同时存在时以此为准。
    #[serde(default)]
    pub model_ref: String,
    /// 混合组 ID。仅在未填写 `model_ref` 时使用。
    #[serde(default)]
    pub proxy_id: String,
    /// 兼容旧配置；有效绑定现已自动列出，不再受此值控制。
    #[serde(default = "default_true")]
    pub published: bool,
    #[serde(default)]
    pub is_default: bool,
}

impl ClientModelEntry {
    /// 已指定注册表模型或混合组。未绑定的名字不参与选路和模型列表。
    pub fn is_bound(&self) -> bool {
        !self.model_ref.trim().is_empty() || !self.proxy_id.trim().is_empty()
    }

    /// 有效绑定会自动出现在该客户端的模型列表中。保留此字段仅用于兼容旧配置。
    pub fn is_listed(&self, config: &AppConfig) -> bool {
        self.target_routable(config)
    }

    pub fn target_routable(&self, config: &AppConfig) -> bool {
        let model_ref = self.model_ref.trim();
        if !model_ref.is_empty() {
            return config.model_registry.get(model_ref).is_some();
        }
        let proxy_id = self.proxy_id.trim();
        !proxy_id.is_empty()
            && config
                .model_proxies
                .iter()
                .any(|proxy| proxy.id == proxy_id && proxy.enabled)
    }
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
    pub targets: Vec<ProxyTarget>,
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

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccountInfo {
    Balance(BalanceInfo),
    Quota { meters: Vec<QuotaMeter> },
}

#[derive(Debug, Serialize)]
#[serde(tag = "unit", rename_all = "snake_case")]
pub enum QuotaPeriod {
    Rolling { hours: u32 },
    Daily,
    Weekly,
    Monthly,
}

#[derive(Debug, Serialize)]
pub struct QuotaMeter {
    pub period: QuotaPeriod,
    pub used_percent: u8,
    pub limited: bool,
    pub resets_at: chrono::DateTime<chrono::Utc>,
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
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub protocol: ProviderProtocol,
    pub base_url: String,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub request_headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    #[default]
    Light,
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
    #[serde(default = "default_appearance_palette")]
    pub appearance_palette: String,
    /// 自动归档天数：0 表示不归档，>0 表示删除 N 天前的请求详情（消息体等），统计元数据保留。
    #[serde(default)]
    pub archive_after_days: u32,
    /// 是否启用 Gateway 调试日志（等效于 RUST_LOG=debug）。
    #[serde(default)]
    pub gateway_debug_log: bool,
    /// 关闭主窗口时隐藏到菜单栏托盘，而非退出应用。
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    /// 未命中客户端门面时，把请求模型名原样发给这个 Provider。空表示关闭透传。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passthrough_provider_id: Option<String>,
}

fn default_appearance_palette() -> String {
    "tianqing".to_string()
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
            appearance_palette: default_appearance_palette(),
            archive_after_days: 0,
            gateway_debug_log: false,
            close_to_tray: true,
            passthrough_provider_id: None,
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

pub(crate) fn error_kind_from_slug(slug: &str) -> Option<ErrorKind> {
    Some(match slug {
        "upstream_connect_failed" => ErrorKind::UpstreamConnectFailed,
        "upstream_timeout" => ErrorKind::UpstreamTimeout,
        "upstream_stream_aborted" => ErrorKind::UpstreamStreamAborted,
        "upstream_http_error" => ErrorKind::UpstreamHttpError,
        "gateway_transform_failed" => ErrorKind::GatewayTransformFailed,
        "gateway_route_not_found" => ErrorKind::GatewayRouteNotFound,
        "client_invalid_request" => ErrorKind::ClientInvalidRequest,
        _ => return None,
    })
}

pub(crate) fn error_layer_from_slug(slug: &str) -> Option<ErrorLayer> {
    Some(match slug {
        "gateway" => ErrorLayer::Gateway,
        "upstream" => ErrorLayer::Upstream,
        "client" => ErrorLayer::Client,
        _ => return None,
    })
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
pub struct CapturedHeader {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestLogDetailPayload {
    pub request_messages: Vec<LogContentNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<LogContentNode>,
    pub analysis: ConversationAnalysis,
    /// 客户端请求头。密钥类头在写入前已打码。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub request_headers: Vec<CapturedHeader>,
    /// 客户端请求体，过长时截断。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_body: Option<String>,
    /// 返回给客户端的响应头。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub response_headers: Vec<CapturedHeader>,
    /// 返回给客户端的响应体，过长时截断。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_body: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestLogDetailView {
    pub log: RequestLogEntry,
    pub request_messages: Vec<LogContentNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<LogContentNode>,
    pub analysis: ConversationAnalysis,
    pub related_requests: Vec<RequestLogEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub request_headers: Vec<CapturedHeader>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_body: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub response_headers: Vec<CapturedHeader>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_body: Option<String>,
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
    pub capabilities: Option<ProviderCapabilities>,
    pub enabled: bool,
    /// 上游请求代理地址（HTTP / SOCKS5），如 `http://127.0.0.1:7890` 或 `socks5://127.0.0.1:1080`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_kind: Option<ChannelKind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub request_headers: Vec<(String, String)>,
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

/// 一条上游绑定的连通性结果。探测的是该绑定的实际上游模型名。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelUpstreamTestResult {
    pub provider_id: String,
    pub provider_name: String,
    pub upstream_model: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upstream_connect_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_kind: Option<String>,
}

/// 按模型定义草稿探测各上游绑定。不要求定义已保存。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConnectivityResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
    #[serde(default)]
    pub upstream_results: Vec<ModelUpstreamTestResult>,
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
    /// 混合组。客户端门面可以指向它，在多个注册表模型之间回退。
    #[serde(default)]
    pub model_proxies: Vec<ModelProxy>,
    /// 按客户端的进线门面映射。
    #[serde(default)]
    pub client_model_maps: Vec<ClientModelMap>,
}

/// 两个客户端共用的绑定整形：去掉空白、同一名字只留一条、有模型引用时不再保留混合组。
pub fn normalize_client_bindings(config: &mut AppConfig) {
    for map in &mut config.client_model_maps {
        let mut seen = std::collections::HashSet::new();
        map.entries.retain(|entry| {
            let name = entry.client_model.trim();
            !name.is_empty() && seen.insert(name.to_string())
        });
        for entry in &mut map.entries {
            entry.client_model = entry.client_model.trim().to_string();
            entry.model_ref = entry.model_ref.trim().to_string();
            entry.proxy_id = entry.proxy_id.trim().to_string();
            if !entry.model_ref.is_empty() {
                entry.proxy_id.clear();
            }
        }
        let mut found_default = false;
        for entry in &mut map.entries {
            if !entry.is_default {
                continue;
            }
            if found_default {
                entry.is_default = false;
            } else {
                found_default = true;
            }
        }
    }
}

/// 删除注册表定义，并去掉指向它们的代理目标与因此悬空的客户端门面条目。
pub fn purge_model_refs(config: &mut AppConfig, refs: &[String]) {
    if refs.is_empty() {
        return;
    }
    config
        .model_registry
        .models
        .retain(|model| !refs.iter().any(|id| id == &model.model_ref));
    for proxy in &mut config.model_proxies {
        proxy
            .targets
            .retain(|target| !refs.iter().any(|id| id == &target.model_ref));
    }
    config
        .model_proxies
        .retain(|proxy| !proxy.targets.is_empty());
    let live: std::collections::HashSet<&str> = config
        .model_proxies
        .iter()
        .map(|proxy| proxy.id.as_str())
        .collect();
    for map in &mut config.client_model_maps {
        for entry in &mut map.entries {
            if refs.iter().any(|id| id == entry.model_ref.trim()) {
                entry.model_ref.clear();
            }
        }
        map.entries.retain(|entry| {
            let id = entry.proxy_id.trim();
            id.is_empty() || live.contains(id)
        });
    }
}

/// 复制注册表模型。新定义使用调用方给出的引用键和上游名称，生命周期为活跃。客户端按这两个名称直接选路。
pub fn duplicate_model_definition(
    config: &mut AppConfig,
    payload: &DuplicateModelPayload,
) -> Result<ModelDefinition, String> {
    let source_ref = payload.source_ref.trim();
    let model_ref = payload.model_ref.trim();
    let name = payload.name.trim();
    if model_ref.is_empty() || name.is_empty() {
        return Err("模型引用键和上游名称不能为空".into());
    }
    if config.model_registry.get(model_ref).is_some() {
        return Err(format!("模型引用键已存在: {model_ref}"));
    }
    let Some(source) = config.model_registry.get(source_ref).cloned() else {
        return Err(format!("源模型不存在: {source_ref}"));
    };
    let mut def = source;
    def.model_ref = model_ref.to_string();
    def.name = name.to_string();
    def.lifecycle = ModelLifecycle::Current;
    config.model_registry.models.push(def.clone());
    Ok(def)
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
            model_ref: String::new(),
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

/// 一个会话按轮次、模型和失败聚合后的组成。不返回单条请求。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionComposition {
    pub turns: Vec<SessionTurnStat>,
    pub models: Vec<SessionModelCost>,
    pub failures: Vec<SessionFailureCluster>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionTurnStat {
    pub turn_number: u32,
    pub request_count: u64,
    pub estimated_cost_usd: f64,
    pub max_input_tokens: u64,
    pub output_tokens: u64,
    pub failed_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionModelCost {
    pub model: String,
    pub request_count: u64,
    pub estimated_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionFailureCluster {
    pub turn_number: u32,
    pub status: u16,
    pub model: String,
    pub count: u64,
    pub sample_error: Option<String>,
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
    #[serde(default)]
    pub upstreams: Vec<ModelUpstream>,
    #[serde(default)]
    pub lifecycle: ModelLifecycle,
}

/// 从已有模型复制一条新定义。`model_ref` 与 `name` 必须非空且引用键不可冲突。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateModelPayload {
    pub source_ref: String,
    pub model_ref: String,
    pub name: String,
}

#[cfg(test)]
mod codex_facade_seed_tests {
    use super::*;

    fn proxy(id: &str) -> ModelProxy {
        ModelProxy {
            id: id.into(),
            display_name: id.into(),
            enabled: true,
            targets: vec![ProxyTarget {
                model_ref: id.into(),
                priority: 0,
            }],
        }
    }

    #[test]
    fn empty_maps_stay_empty() {
        let mut config = AppConfig {
            model_proxies: vec![proxy("deepseek-chat"), proxy("claude-sonnet")],
            client_model_maps: vec![],
            ..AppConfig::default()
        };
        normalize_client_bindings(&mut config);
        assert!(config.client_model_maps.is_empty());
    }

    #[test]
    fn unbound_names_stay_as_drafts_for_both_clients() {
        let mut config = AppConfig {
            model_proxies: vec![proxy("deepseek-chat")],
            client_model_maps: vec![
                ClientModelMap {
                    client: "codex".into(),
                    entries: vec![ClientModelEntry {
                        client_model: "gpt-5".into(),
                        model_ref: String::new(),
                        proxy_id: String::new(),
                        published: true,
                        is_default: true,
                    }],
                },
                ClientModelMap {
                    client: "claude-code".into(),
                    entries: vec![ClientModelEntry {
                        client_model: "claude-sonnet".into(),
                        model_ref: String::new(),
                        proxy_id: String::new(),
                        published: true,
                        is_default: true,
                    }],
                },
            ],
            ..AppConfig::default()
        };
        normalize_client_bindings(&mut config);
        for client in ["codex", "claude-code"] {
            let map = config
                .client_model_maps
                .iter()
                .find(|m| m.client == client)
                .expect(client);
            assert_eq!(map.entries.len(), 1, "{client}");
            assert!(!map.entries[0].is_bound());
        }
    }

    #[test]
    fn custom_codex_facade_is_preserved() {
        let mut config = AppConfig {
            model_proxies: vec![proxy("deepseek-chat")],
            client_model_maps: vec![ClientModelMap {
                client: "codex".into(),
                entries: vec![ClientModelEntry {
                    client_model: "gpt-5".into(),
                    model_ref: String::new(),
                    proxy_id: "deepseek-chat".into(),
                    published: true,
                    is_default: true,
                }],
            }],
            ..AppConfig::default()
        };
        normalize_client_bindings(&mut config);
        let map = config
            .client_model_maps
            .iter()
            .find(|m| m.client == "codex")
            .expect("codex map");
        assert_eq!(map.entries.len(), 1);
        assert_eq!(map.entries[0].client_model, "gpt-5");
        assert!(map.entries[0].model_ref.is_empty());
        assert_eq!(map.entries[0].proxy_id, "deepseek-chat");
    }

    #[test]
    fn claude_code_models_bound_by_model_ref_survive_reload() {
        let mut config = AppConfig {
            model_registry: ModelRegistry {
                models: vec![ModelDefinition::bare("sonnet", "claude-sonnet-4")],
            },
            client_model_maps: vec![ClientModelMap {
                client: "claude-code".into(),
                entries: ["claude", "claude-sonnet", "claude-opus", "claude-haiku"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| ClientModelEntry {
                        client_model: name.into(),
                        model_ref: "sonnet".into(),
                        proxy_id: String::new(),
                        published: true,
                        is_default: i == 0,
                    })
                    .collect(),
            }],
            ..AppConfig::default()
        };
        normalize_client_bindings(&mut config);
        normalize_client_bindings(&mut config);
        let map = config
            .client_model_maps
            .iter()
            .find(|m| m.client == "claude-code")
            .expect("claude-code map");
        assert_eq!(map.entries.len(), 4);
        assert!(map.entries.iter().all(|e| e.model_ref == "sonnet"));
    }
}

#[cfg(test)]
mod registry_binding_tests {
    use super::*;

    fn provider(id: &str) -> Provider {
        Provider {
            id: id.into(),
            name: id.into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://example.com/v1".into(),
            capabilities: ProviderCapabilities::default(),
            enabled: true,
            has_api_key: true,
            proxy_url: None,
            channel_kind: None,
            request_headers: vec![],
        }
    }

    #[test]
    fn probe_skips_outdated_and_duplicate_requires_identity() {
        let mut def = ModelDefinition::bare("gpt-4o", "gpt-4o");
        def.lifecycle = ModelLifecycle::Outdated;
        def.upstreams.push(ModelUpstream {
            provider_id: "p1".into(),
            upstream_model: None,
            priority: 0,
            pricing: None,
        });
        let mut config = AppConfig {
            providers: vec![provider("p1")],
            model_registry: ModelRegistry { models: vec![def] },
            ..AppConfig::default()
        };
        assert!(config.model_registry.current_probe_models("p1").is_empty());

        let err = duplicate_model_definition(
            &mut config,
            &DuplicateModelPayload {
                source_ref: "gpt-4o".into(),
                model_ref: "  ".into(),
                name: "".into(),
            },
        )
        .unwrap_err();
        assert!(err.contains("不能为空"));

        let copied = duplicate_model_definition(
            &mut config,
            &DuplicateModelPayload {
                source_ref: "gpt-4o".into(),
                model_ref: "gpt-6.0-sol".into(),
                name: "gpt-6.0-sol".into(),
            },
        )
        .unwrap();
        assert_eq!(copied.lifecycle, ModelLifecycle::Current);
        assert_eq!(copied.upstreams.len(), 1);
    }

    #[test]
    fn remote_model_on_second_provider_gets_its_own_definition() {
        let mut models = vec![ModelDefinition {
            upstreams: vec![ModelUpstream {
                provider_id: "official".into(),
                upstream_model: None,
                priority: 0,
                pricing: None,
            }],
            ..ModelDefinition::bare("claude-sonnet-4-5", "claude-sonnet-4-5")
        }];
        assert!(!bind_remote_model(
            &mut models,
            "official",
            "claude-sonnet-4-5"
        ));
        assert!(bind_remote_model(
            &mut models,
            "relay",
            "claude-sonnet-4-5"
        ));
        assert_eq!(models.len(), 2);
        assert_eq!(models[1].model_ref, "claude-sonnet-4-5@relay");
        assert_eq!(models[1].name, "claude-sonnet-4-5");
        assert_eq!(models[1].upstreams.len(), 1);
        assert_eq!(models[1].upstreams[0].provider_id, "relay");
        assert!(bind_remote_model(&mut models, "relay", "claude-sonnet-4-5") == false);
    }
}

#[cfg(test)]
mod appearance_settings_tests {
    use super::{AppSettings, AppearanceMode};

    #[test]
    fn existing_settings_preserve_mode_and_gain_palette() {
        let old = serde_json::json!({"gateway_port": 8787, "auto_start_gateway": true, "bind_address": "127.0.0.1", "appearance": "dark"});
        let mut settings: AppSettings = serde_json::from_value(old).unwrap();
        assert_eq!(settings.appearance, AppearanceMode::Dark);
        assert_eq!(settings.appearance_palette, "tianqing");
        settings.appearance_palette = "zhusha".into();
        let saved = serde_json::to_value(&settings).unwrap();
        let restored: AppSettings = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.appearance_palette, "zhusha");
        assert_eq!(restored.gateway_port, 8787);
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestLogQuery {
    pub search: Option<String>,
    pub provider_id: Option<String>,
    pub client: Option<String>,
    pub outcome: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub client_session_id: Option<String>,
    pub conversation_key: Option<String>,
    pub request_id: Option<String>,
    pub grouped: bool,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClientRoutePayload {
    pub client: String,
    pub original_name: Option<String>,
    pub name: String,
    pub targets: Vec<String>,
    pub is_default: bool,
}

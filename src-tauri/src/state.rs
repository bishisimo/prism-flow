use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::RwLock;
use reqwest::Client;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

/// 将路径解析到最近的 git 仓库根目录。如果不在 git 仓库中，返回 None。
pub fn resolve_git_root(path: &str) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(["-C", path, "rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if output.status.success() {
        let root = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !root.is_empty() {
            return Some(root);
        }
    }
    None
}

use crate::error::{AppError, AppResult};
use crate::gateway::GatewayHandle;
use crate::models::{
    AppSettings, ClaudeModelTier, ClientBinding, GatewayStatus, MatchRule, MatchRuleType,
    ProjectProfile, Provider, ProviderProtocol, RequestLogEntry, ResolvedRoute, RouteContext,
    UpsertProjectProfilePayload,
};
use crate::sessions;
use crate::store::{ConfigStore, DbSizeBreakdown, LogStore, SecretStore};

fn sync_provider_key_hints(config: &mut crate::models::AppConfig) {
    if !SecretStore::is_vault_ready() {
        return;
    }
    for provider in &mut config.providers {
        provider.has_api_key = SecretStore::has_api_key(&provider.id);
    }
}
use crate::usage;

pub struct AppState {
    pub config: ConfigStore,
    pub logs: LogStore,
    pub gateway: GatewayHandle,
    pub http_client: Client,
    /// 按 proxy_url 缓存的带代理 HTTP 客户端。
    proxy_clients: RwLock<HashMap<String, Arc<Client>>>,
    log_writer: Sender<(RequestLogEntry, crate::models::RequestLogDetailPayload)>,
    pub app_handle: RwLock<Option<AppHandle>>,
    /// Claude Code session_id → 当前项目目录（由 CC Hook 上报，启动时从 DB 恢复）
    pub session_dirs: RwLock<HashMap<String, String>>,
    /// 客户端会话 session_id → 首次命中的 provider_id（遗留，选路已不再使用）
    #[allow(dead_code)]
    pub session_provider_bindings: RwLock<HashMap<String, String>>,
    filter_reloader: Arc<dyn crate::FilterReloader>,
    pub debug_log_buffer: Arc<crate::debug_log::DebugLogBuffer>,
}

impl AppState {
    pub fn new(config_path: std::path::PathBuf, db_path: std::path::PathBuf, filter_reloader: Arc<dyn crate::FilterReloader>, debug_log_buffer: Arc<crate::debug_log::DebugLogBuffer>) -> AppResult<Self> {
        let config = ConfigStore::load(config_path)?;
        // Log any invalid registry references
        let invalid = config.read(|c| {
            c.model_registry.validate_references(&c.providers)
        });
        if !invalid.is_empty() {
            tracing::warn!("Invalid model registry references: {invalid:?}");
        }
        let logs = LogStore::open(db_path)?;
        let session_dirs = logs.load_session_dirs().unwrap_or_else(|err| {
            tracing::warn!("Failed to restore session dirs from database: {err}");
            HashMap::new()
        });
        let session_provider_bindings = logs.load_session_provider_bindings().unwrap_or_else(|err| {
            tracing::warn!("Failed to restore session provider bindings from database: {err}");
            HashMap::new()
        });
        let http_client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(600))
            .build()
            .expect("failed to build HTTP client");
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let logs = logs.clone();
            std::thread::Builder::new()
                .name("log-writer".into())
                .spawn(move || {
                    while let Ok((entry, detail)) = rx.recv() {
                        if let Err(err) = logs.append(&entry, &detail, true) {
                            tracing::error!("Failed to append request log: {err}");
                        }
                    }
                })
                .expect("failed to spawn log writer thread");
        }
        Ok(Self {
            config,
            logs,
            gateway: GatewayHandle::new(),
            http_client,
            proxy_clients: RwLock::new(HashMap::new()),
            log_writer: tx,
            app_handle: RwLock::new(None),
            session_dirs: RwLock::new(session_dirs),
            session_provider_bindings: RwLock::new(session_provider_bindings),
            filter_reloader,
            debug_log_buffer,
        })
    }

    pub fn set_app_handle(&self, handle: AppHandle) {
        *self.app_handle.write() = Some(handle);
    }

    pub fn refresh_tray(&self) {
        if let Some(app) = self.app_handle.read().clone() {
            crate::tray::refresh(&app, self);
        }
    }

    /// 将当前 Gateway 状态推送给前端，并在菜单栏托盘可用时刷新托盘菜单。
    pub fn notify_gateway_changed(&self) {
        self.emit_gateway_status();
        self.refresh_tray();
    }

    /// 根据 Provider 的 proxy_url 返回对应的 HTTP 客户端；无代理时返回全局客户端。
    pub fn http_client_for_provider(&self, provider: &crate::models::Provider) -> Arc<Client> {
        let Some(ref proxy_url) = provider.proxy_url else {
            return Arc::new(self.http_client.clone());
        };
        let proxy_url = proxy_url.trim();
        if proxy_url.is_empty() {
            return Arc::new(self.http_client.clone());
        }
        // 快速读路径：缓存命中
        {
            let cache = self.proxy_clients.read();
            if let Some(client) = cache.get(proxy_url) {
                return client.clone();
            }
        }
        // 构建带代理的客户端
        match reqwest::Proxy::all(proxy_url) {
            Ok(proxy) => {
                match Client::builder()
                    .proxy(proxy)
                    .connect_timeout(Duration::from_secs(15))
                    .read_timeout(Duration::from_secs(600))
                    .build()
                {
                    Ok(client) => {
                        let client = Arc::new(client);
                        let mut cache = self.proxy_clients.write();
                        cache.insert(proxy_url.to_string(), client.clone());
                        client
                    }
                    Err(err) => {
                        tracing::warn!("Failed to build proxy client for {proxy_url}: {err}");
                        Arc::new(self.http_client.clone())
                    }
                }
            }
            Err(err) => {
                tracing::warn!("Invalid proxy URL {proxy_url}: {err}");
                Arc::new(self.http_client.clone())
            }
        }
    }

    pub fn emit_gateway_status(&self) {
        if let Some(handle) = self.app_handle.read().as_ref() {
            let status = self.gateway_status();
            let _ = handle.emit("gateway:status_changed", &status);
        }
    }

    pub fn set_default_provider_id(&self, id: &str) -> AppResult<()> {
        self.get_provider(id)?;
        self.config.write(|config| {
            config.default_provider_id = Some(id.to_string());
            Ok(())
        })?;
        self.refresh_tray();
        Ok(())
    }

    pub fn set_debug_log(&self, enabled: bool) {
        self.filter_reloader.reload_debug(enabled);
    }

    pub fn emit_log(&self, entry: &RequestLogEntry) {
        if let Some(handle) = self.app_handle.read().as_ref() {
            let _ = handle.emit("gateway:request_completed", entry);
        }
    }

    pub fn settings(&self) -> AppSettings {
        self.config.read(|c| c.settings.clone())
    }

    pub fn gateway_status(&self) -> GatewayStatus {
        let settings = self.settings();
        let running = self.gateway.is_running();
        GatewayStatus {
            running,
            port: settings.gateway_port,
            bind_address: settings.bind_address.clone(),
            url: format!("http://{}:{}", settings.bind_address, settings.gateway_port),
        }
    }

    pub fn list_providers(&self) -> Vec<Provider> {
        self.refresh_key_hints();
        self.config.read(|c| c.providers.clone())
    }

    pub fn model_registry(&self) -> crate::models::ModelRegistry {
        self.config.read(|c| c.model_registry.clone())
    }

    pub fn list_project_profiles(&self) -> Vec<ProjectProfile> {
        self.config.read(|c| c.project_profiles.clone())
    }

    pub fn list_model_proxies(&self) -> Vec<crate::models::ModelProxy> {
        self.config.read(|c| c.model_proxies.clone())
    }

    pub fn list_client_model_maps(&self) -> Vec<crate::models::ClientModelMap> {
        self.config.read(|c| c.client_model_maps.clone())
    }

    pub fn upsert_client_model_map(
        &self,
        map: crate::models::ClientModelMap,
    ) -> AppResult<crate::models::ClientModelMap> {
        let client = map.client.trim().to_string();
        if client.is_empty() {
            return Err(AppError::Message("客户端 ID 不能为空".into()));
        }
        if !client
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(AppError::Message(
                "客户端 ID 仅支持字母、数字、下划线和连字符".into(),
            ));
        }

        let saved = self.config.write(|config| {
            let mut cleaned = crate::models::ClientModelMap {
                client: client.clone(),
                entries: Vec::new(),
            };
            let mut seen = std::collections::HashSet::new();
            for entry in map.entries {
                let name = entry.client_model.trim().to_string();
                if name.is_empty() || !seen.insert(name.clone()) {
                    continue;
                }
                let proxy_id = entry.proxy_id.trim().to_string();
                if !proxy_id.is_empty()
                    && !config.model_proxies.iter().any(|p| p.id == proxy_id)
                {
                    return Err(AppError::Message(format!(
                        "绑定的模型代理不存在: {proxy_id}"
                    )));
                }
                cleaned.entries.push(crate::models::ClientModelEntry {
                    client_model: name,
                    proxy_id,
                    published: entry.published,
                    is_default: entry.is_default,
                });
            }
            // 至多一个默认
            let default_count = cleaned.entries.iter().filter(|e| e.is_default).count();
            if default_count > 1 {
                let mut found = false;
                for e in &mut cleaned.entries {
                    if e.is_default {
                        if found {
                            e.is_default = false;
                        } else {
                            found = true;
                        }
                    }
                }
            }

            if let Some(existing) = config
                .client_model_maps
                .iter_mut()
                .find(|m| m.client == client)
            {
                *existing = cleaned.clone();
            } else {
                config.client_model_maps.push(cleaned.clone());
            }
            crate::models::sync_model_routes_from_proxies_pub(config);
            Ok(cleaned)
        })?;
        Ok(saved)
    }

    pub fn delete_client_model_map(&self, client: &str) -> AppResult<()> {
        let client = client.trim();
        if client.is_empty() {
            return Err(AppError::Message("客户端 ID 不能为空".into()));
        }
        self.config.write(|config| {
            config.client_model_maps.retain(|m| m.client != client);
            Ok(())
        })
    }

    pub fn upsert_model_proxy(
        &self,
        payload: crate::models::UpsertModelProxyPayload,
    ) -> AppResult<crate::models::ModelProxy> {
        let id = payload.id.trim().to_string();
        if id.is_empty() {
            return Err(AppError::Message("代理 ID 不能为空".into()));
        }
        let aliases = payload.client_aliases.clone();
        let proxy = self.config.write(|config| {
            let proxy = crate::models::ModelProxy {
                id: id.clone(),
                display_name: if payload.display_name.trim().is_empty() {
                    id.clone()
                } else {
                    payload.display_name.trim().to_string()
                },
                enabled: payload.enabled,
                candidates: payload.candidates,
            };
            if let Some(existing) = config.model_proxies.iter_mut().find(|p| p.id == id) {
                *existing = proxy.clone();
            } else {
                config.model_proxies.push(proxy.clone());
            }
            // 仅在显式传入别名时同步门面，避免代理编辑清空客户端映射
            if !aliases.is_empty() {
                crate::models::apply_proxy_client_aliases(config, &id, &aliases);
            }
            crate::models::ensure_model_proxy_config(config);
            Ok(proxy)
        })?;
        Ok(proxy)
    }

    pub fn delete_model_proxy(&self, id: &str) -> AppResult<()> {
        self.config.write(|config| {
            config.model_proxies.retain(|p| p.id != id);
            for map in &mut config.client_model_maps {
                map.entries.retain(|e| e.proxy_id != id);
            }
            crate::models::ensure_model_proxy_config(config);
            Ok(())
        })
    }

    pub fn proxy_client_aliases(&self, proxy_id: &str) -> Vec<crate::models::ClientProxyAlias> {
        self.config
            .read(|c| crate::models::collect_proxy_client_aliases(c, proxy_id))
    }

    pub fn manual_profile_id(&self) -> Option<String> {
        self.config.read(|c| c.manual_profile_id.clone())
    }

    pub fn get_provider(&self, id: &str) -> AppResult<Provider> {
        self.config.read(|c| {
            c.providers
                .iter()
                .find(|p| p.id == id)
                .cloned()
                .ok_or_else(|| AppError::Message(format!("Provider not found: {id}")))
        })
    }

    /// Refresh `has_api_key` hints from the vault. Call from UI paths only,
    /// not from the gateway hot path.
    pub fn refresh_key_hints(&self) {
        let _ = self.config.write(|config| {
            sync_provider_key_hints(config);
            Ok(())
        });
    }

    pub fn default_model(&self) -> String {
        self.config.read(|c| {
            for client in ["codex", "claude-code"] {
                if let Some(map) = c.client_model_maps.iter().find(|m| m.client == client) {
                    if let Some(entry) = map.entries.iter().find(|e| e.is_default) {
                        return entry.client_model.clone();
                    }
                    if let Some(entry) = map.entries.first() {
                        return entry.client_model.clone();
                    }
                }
            }
            if let Some(proxy) = c.model_proxies.iter().find(|p| p.enabled) {
                return proxy.id.clone();
            }
            "gpt-4o".to_string()
        })
    }

    pub fn bind_session_dir(&self, session_id: &str, project_dir: &str) {
        let session_id = session_id.trim();
        let project_dir = project_dir.trim();
        if session_id.is_empty() || project_dir.is_empty() {
            return;
        }
        // 解析到 git 根目录：src-tauri/ → 实际项目根目录
        let resolved = resolve_git_root(project_dir).unwrap_or_else(|| project_dir.to_string());
        let mut dirs = self.session_dirs.write();
        // 已有有效路径时，不允许被覆盖为空
        if dirs.contains_key(session_id) && resolved.is_empty() {
            return;
        }
        dirs.insert(session_id.to_string(), resolved);
    }

    pub fn session_project_dir(&self, session_id: &str) -> Option<String> {
        self.session_dirs.read().get(session_id).cloned()
    }

    pub fn resolve_route(
        &self,
        ctx: &RouteContext,
        requested_model: &str,
    ) -> AppResult<(ResolvedRoute, Provider)> {
        let mut ctx = ctx.clone();
        // workspace 仅作观测标签：可从 session 反查，不参与选路
        if ctx.workspace.is_none() {
            if let Some(session_id) = ctx.session_id.as_deref() {
                ctx.workspace = self.session_project_dir(session_id);
            }
        }

        let resolution = self.config.read(|c| {
            crate::model_resolver::resolve_model_route(c, ctx.client.as_deref(), requested_model)
        })?;

        tracing::debug!(
            proxy_id = %resolution.proxy_id,
            client_model = %resolution.client_model.as_deref().unwrap_or("-"),
            provider = %resolution.provider_id,
            upstream = %resolution.upstream_model,
            candidates = resolution.candidates_considered.len(),
            "model-proxy route resolved"
        );

        let route = ResolvedRoute {
            provider_id: resolution.provider_id.clone(),
            model: resolution.upstream_model.clone(),
            profile_id: None,
            profile_name: None,
            workspace: ctx.workspace.clone(),
            client: ctx.client.clone(),
            client_session_id: ctx.session_id.clone(),
            thread_id: ctx.thread_id.clone(),
            public_model: Some(resolution.public_id.clone()),
            proxy_id: Some(resolution.proxy_id.clone()),
            client_model: resolution.client_model.clone(),
            upstream_model: Some(resolution.upstream_model.clone()),
        };

        let provider = self.get_provider(&route.provider_id)?;
        Ok((route, provider))
    }

    pub fn provider_api_key(&self, provider_id: &str) -> AppResult<String> {
        SecretStore::get_api_key(provider_id)
    }

    pub fn map_model(&self, provider: &Provider, requested: &str) -> String {
        let registry = self.config.read(|c| c.model_registry.clone());
        if let Some(id) = Self::match_provider_model(provider, requested, &registry) {
            return id;
        }

        if let Some(tier) = ClaudeModelTier::from_claude_model_name(requested) {
            if let Some(id) = Self::provider_model_for_tier(provider, tier, &registry) {
                return id;
            }
        }

        if let Some(id) = Self::match_provider_model(provider, "default", &registry) {
            return id;
        }

        provider
            .models
            .first()
            .map(|m| m.effective_upstream_id(&registry).to_string())
            .unwrap_or_else(|| requested.to_string())
    }

    fn match_provider_model(
        provider: &Provider,
        requested: &str,
        registry: &crate::models::ModelRegistry,
    ) -> Option<String> {
        for alias in &provider.models {
            let names = alias.matchable_names(registry);
            if names.iter().any(|n| n == requested) {
                return Some(alias.effective_upstream_id(registry).to_string());
            }
            if let Some(tier) = &alias.tier {
                if requested == tier.as_str() {
                    return Some(alias.effective_upstream_id(registry).to_string());
                }
            }
        }
        None
    }

    fn provider_model_for_tier(
        provider: &Provider,
        tier: ClaudeModelTier,
        registry: &crate::models::ModelRegistry,
    ) -> Option<String> {
        provider
            .models
            .iter()
            .find(|m| m.tier.as_ref() == Some(&tier))
            .map(|m| m.effective_upstream_id(registry).to_string())
    }

    pub fn upsert_project_profile(
        &self,
        payload: UpsertProjectProfilePayload,
    ) -> AppResult<ProjectProfile> {
        let profile_id = payload.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
        let project_dir = payload
            .project_dir
            .as_ref()
            .map(|dir| dir.trim().to_string())
            .filter(|dir| !dir.is_empty());

        let mut match_rule = payload.match_rule;
        if match_rule.pattern.trim().is_empty() {
            if let Some(ref dir) = project_dir {
                match_rule.rule_type = crate::models::MatchRuleType::PathPrefix;
                match_rule.pattern = dir.clone();
            }
        }

        let profile = self.config.write(|config| {
            let mut policy = payload.policy;
            if policy.default_model.is_none() {
                // 从旧 bindings 推导
                let preferred = ["codex", "claude-code", "default"];
                if let Some(b) = preferred
                    .iter()
                    .find_map(|k| payload.bindings.get(*k))
                    .or_else(|| payload.bindings.values().next())
                {
                    if !b.model.trim().is_empty() {
                        policy.default_model = Some(b.model.clone());
                    }
                    if !crate::models::is_global_default_binding_provider(&b.provider_id) {
                        policy.pin_provider = Some(b.provider_id.clone());
                    }
                }
            }

            let profile = ProjectProfile {
                id: profile_id.clone(),
                name: payload.name,
                project_dir: project_dir.clone(),
                match_rule,
                bindings: payload.bindings,
                policy,
                enabled: payload.enabled,
                auto_created: false,
            };

            if let Some(index) = config
                .project_profiles
                .iter()
                .position(|p| p.id == profile_id)
            {
                config.project_profiles[index] = profile.clone();
            } else {
                config.project_profiles.push(profile.clone());
            }

            Ok(profile)
        })?;
        self.refresh_tray();
        Ok(profile)
    }

    pub fn install_claude_code_integration(&self) -> AppResult<crate::cc_integration::CcIntegrationResult> {
        crate::cc_integration::install_global_claude_code(&self.gateway_status().url)
    }

    pub fn confirm_claude_code_integration(&self) -> AppResult<crate::cc_integration::CcIntegrationResult> {
        crate::cc_integration::confirm_install_global_claude_code(&self.gateway_status().url)
    }

    pub fn claude_code_integration_installed(&self) -> bool {
        crate::cc_integration::is_global_integration_installed()
    }

    pub fn install_codex_integration(&self) -> AppResult<crate::codex_integration::CodexIntegrationResult> {
        crate::codex_integration::install_codex_integration(&self.gateway_status().url)
    }

    pub fn confirm_codex_integration(&self) -> AppResult<crate::codex_integration::CodexIntegrationResult> {
        crate::codex_integration::confirm_install_codex_integration(&self.gateway_status().url)
    }

    pub fn codex_integration_installed(&self) -> bool {
        crate::codex_integration::is_codex_integration_installed(&self.gateway_status().url)
    }

    pub fn delete_project_profile(&self, id: &str) -> AppResult<()> {
        self.config.write(|config| {
            config.project_profiles.retain(|p| p.id != id);
            if config.manual_profile_id.as_deref() == Some(id) {
                config.manual_profile_id = None;
            }
            Ok(())
        })?;
        self.refresh_tray();
        Ok(())
    }

    pub fn set_manual_profile(&self, id: Option<String>) -> AppResult<()> {
        if let Some(profile_id) = id.as_deref() {
            let exists = self
                .config
                .read(|c| c.project_profiles.iter().any(|p| p.id == profile_id));
            if !exists {
                return Err(AppError::Message(format!(
                    "Project profile not found: {profile_id}"
                )));
            }
        }

        self.config.write(|config| {
            config.manual_profile_id = id;
            Ok(())
        })?;
        self.refresh_tray();
        Ok(())
    }

    pub fn append_log(&self, mut entry: RequestLogEntry, detail: crate::models::RequestLogDetailPayload) {
        let (providers, registry) = self.config.read(|config| {
            (config.providers.clone(), config.model_registry.clone())
        });
        crate::pricing::apply_estimated_cost(&mut entry, &providers, &registry);

        if let Err(err) = self.log_writer.send((entry.clone(), detail)) {
            tracing::error!("Failed to enqueue request log: {err}");
        }
        self.emit_log(&entry);
    }

    pub fn request_log_detail(&self, id: &str) -> AppResult<crate::models::RequestLogDetailView> {
        let log = self
            .logs
            .get(id)?
            .ok_or_else(|| AppError::Message(format!("Request log not found: {id}")))?;
        let related_requests = if let Some(key) = &log.conversation_key {
            self.logs.list_by_conversation(key, id, 20)?
        } else {
            Vec::new()
        };

        // 详情可能已被归档；元数据仍可用，用日志字段合成 analysis。
        let (request_messages, response, analysis) = match self.logs.get_detail(id)? {
            Some(detail) => (detail.request_messages, detail.response, detail.analysis),
            None => (
                Vec::new(),
                None,
                crate::models::ConversationAnalysis {
                    conversation_key: log.conversation_key.clone(),
                    message_count: log.message_count,
                    turn_number: log.turn_number,
                    is_multi_turn: log.is_multi_turn,
                    has_system: false,
                    has_tool_use: false,
                    debug_client_session_id: log.client_session_id.clone(),
                },
            ),
        };

        Ok(crate::models::RequestLogDetailView {
            log,
            request_messages,
            response,
            analysis,
            related_requests,
        })
    }

    pub fn request_logs(&self, limit: usize, offset: usize) -> (Vec<RequestLogEntry>, i64) {
        let count = self.logs.count().unwrap_or_else(|err| {
            tracing::error!("Failed to count request logs: {err}");
            0
        });
        let logs = self.logs.list(limit, offset).unwrap_or_else(|err| {
            tracing::error!("Failed to read request logs: {err}");
            Vec::new()
        });
        (logs, count)
    }

    /// 按对话（conversation_key）分页请求日志。
    /// count 返回的是对话数而非条目数。
    pub fn request_logs_by_conversation(&self, limit: usize, offset: usize) -> (Vec<RequestLogEntry>, i64) {
        let count = self.logs.count_conversations().unwrap_or_else(|err| {
            tracing::error!("Failed to count conversations: {err}");
            0
        });
        let logs = self.logs.list_conversation_entries(limit, offset).unwrap_or_else(|err| {
            tracing::error!("Failed to read conversation entries: {err}");
            Vec::new()
        });
        (logs, count)
    }

    pub fn recalculate_costs(&self) -> AppResult<u64> {
        let (providers, registry) = self.config.read(|config| {
            (config.providers.clone(), config.model_registry.clone())
        });
        self.logs.recalculate_all_costs(&providers, &registry)
    }

    pub fn recalculate_preview(&self) -> AppResult<Vec<crate::models::CostRecalcPreviewItem>> {
        self.logs.recalculate_preview()
    }

    pub fn usage_summary(
        &self,
        query: crate::models::UsageSummaryQuery,
    ) -> crate::models::UsageSummary {
        // 用量只从 request_logs 统计元数据汇总；不依赖 request_log_details，也不用聚合表补洞。
        let logs = self
            .logs
            .list_filtered(
                query.start.as_deref(),
                query.end.as_deref(),
                query.provider_id.as_deref(),
            )
            .unwrap_or_else(|err| {
                tracing::error!("Failed to read request logs for usage summary: {err}");
                Vec::new()
            });
        let (providers, registry) = self.config.read(|config| {
            (config.providers.clone(), config.model_registry.clone())
        });
        let mut summary =
            usage::summarize_logs_with_granularity(&logs, &providers, &registry, query.granularity, query.start.as_deref(), query.end.as_deref());
        summary.range_start = query.start;
        summary.range_end = query.end;
        summary.filtered_provider_id = query.provider_id;
        summary
    }

    pub fn list_client_session_overviews(&self, limit: usize) -> AppResult<Vec<crate::models::ClientSessionOverview>> {
        let (providers, registry) = self.config.read(|config| {
            (config.providers.clone(), config.model_registry.clone())
        });
        sessions::list_client_session_overviews(&self.logs, &providers, &registry, limit)
    }

    /// 删除 archive_after_days 天前的请求详情；`request_logs` 统计元数据保留。
    pub fn run_archive(&self) -> usize {
        let days = self.config.read(|c| c.settings.archive_after_days);
        if days == 0 {
            return 0;
        }
        let cutoff = (chrono::Utc::now() - chrono::Duration::days(days as i64))
            .format("%Y-%m-%dT%H:%M:%S%.fZ")
            .to_string();
        match self.logs.archive_old_logs(&cutoff) {
            Ok(count) => {
                if count > 0 {
                    tracing::info!("Archived {count} request log details older than {days} days");
                }
                count
            }
            Err(err) => {
                tracing::error!("Failed to archive old log details: {err}");
                0
            }
        }
    }

    /// 删除指定日期之前的请求详情；统计元数据保留。
    pub fn archive_before(&self, before: &str) -> usize {
        match self.logs.archive_old_logs(before) {
            Ok(count) => {
                if count > 0 {
                    tracing::info!("Archived {count} request log details before {before}");
                }
                count
            }
            Err(err) => {
                tracing::error!("Failed to archive log details before {before}: {err}");
                0
            }
        }
    }

    /// 返回数据库文件大小（字节）。
    pub fn db_size(&self) -> u64 {
        self.logs.db_size()
    }

    /// 返回数据库各部分大小分布。
    pub fn db_size_breakdown(&self) -> AppResult<DbSizeBreakdown> {
        self.logs.db_size_breakdown()
    }

    /// 压缩最多 batch_size 条未压缩的 detail_json 行。
    pub fn compress_batch(&self, batch_size: usize) -> AppResult<usize> {
        self.logs.compress_batch(batch_size)
    }

    /// 压缩所有未压缩的 detail_json 行。
    pub fn compress_all_uncompressed(&self) -> AppResult<usize> {
        self.logs.compress_all_uncompressed()
    }

    /// 执行 VACUUM 回收物理空间。
    pub fn vacuum_db(&self) -> AppResult<()> {
        self.logs.vacuum()
    }
}

pub type SharedState = Arc<AppState>;

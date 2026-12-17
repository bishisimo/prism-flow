use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::RwLock;
use reqwest::Client;
use tauri::{AppHandle, Emitter};

use crate::error::{AppError, AppResult};
use crate::gateway::GatewayHandle;
use crate::models::{
    AppSettings, CapturedHeader, GatewayStatus, Provider, RequestLogEntry, ResolvedRoute,
    RouteContext,
};

const RECENT_HEADER_LIMIT: usize = 10;

struct RecentHeaders {
    id: String,
    request_headers: Vec<CapturedHeader>,
    response_headers: Vec<CapturedHeader>,
}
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
    pub http_client: Arc<Client>,
    /// 按 proxy_url 缓存的带代理 HTTP 客户端。
    proxy_clients: RwLock<HashMap<String, Arc<Client>>>,
    /// Provider API Key 的进程内缓存；写入/删除密钥时失效。
    api_key_cache: RwLock<HashMap<String, String>>,
    log_writer: Sender<(RequestLogEntry, crate::models::RequestLogDetailPayload)>,
    /// 请求头不落盘。只留最近若干条，进程退出即丢。
    recent_headers: RwLock<VecDeque<RecentHeaders>>,
    pub app_handle: RwLock<Option<AppHandle>>,
    filter_reloader: Arc<dyn crate::FilterReloader>,
    pub debug_log_buffer: Arc<crate::debug_log::DebugLogBuffer>,
}

impl AppState {
    pub fn new(
        config_path: std::path::PathBuf,
        db_path: std::path::PathBuf,
        filter_reloader: Arc<dyn crate::FilterReloader>,
        debug_log_buffer: Arc<crate::debug_log::DebugLogBuffer>,
    ) -> AppResult<Self> {
        let config = ConfigStore::load(config_path)?;
        // Log any invalid registry references
        let invalid = config.read(|c| c.model_registry.invalid_upstream_providers(&c.providers));
        if !invalid.is_empty() {
            tracing::warn!("Invalid model registry references: {invalid:?}");
        }
        let logs = LogStore::open(db_path)?;
        let http_client = Arc::new(
            Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(600))
                .build()
                .expect("failed to build HTTP client"),
        );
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
            api_key_cache: RwLock::new(HashMap::new()),
            log_writer: tx,
            recent_headers: RwLock::new(VecDeque::with_capacity(RECENT_HEADER_LIMIT)),
            app_handle: RwLock::new(None),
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
            return self.http_client.clone();
        };
        let proxy_url = proxy_url.trim();
        if proxy_url.is_empty() {
            return self.http_client.clone();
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
                        self.http_client.clone()
                    }
                }
            }
            Err(err) => {
                tracing::warn!("Invalid proxy URL {proxy_url}: {err}");
                self.http_client.clone()
            }
        }
    }

    pub fn emit_gateway_status(&self) {
        if let Some(handle) = self.app_handle.read().as_ref() {
            let status = self.gateway_status();
            let _ = handle.emit("gateway:status_changed", &status);
        }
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

    pub fn list_model_proxies(&self) -> Vec<crate::models::ModelProxy> {
        self.config.read(|c| c.model_proxies.clone())
    }

    pub fn list_client_model_maps(&self) -> Vec<crate::models::ClientModelMap> {
        self.config.read(|c| c.client_model_maps.clone())
    }

    pub fn save_client_route(&self, payload: crate::models::ClientRoutePayload) -> AppResult<crate::models::ClientModelMap> {
        use crate::models::{ClientModelEntry, ClientModelMap, ModelProxy, ProxyTarget};
        let client = payload.client.trim().to_string();
        let name = payload.name.trim().to_string();
        if client.is_empty() || !client.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') || name.is_empty() {
            return Err(AppError::Message("请填写有效的客户端和可见名称".into()));
        }
        self.config.write_transaction(|config| {
            if payload.targets.is_empty() { return Err(AppError::Message("请选择主模型".into())); }
            let mut seen = std::collections::HashSet::new();
            for target in &payload.targets {
                if !seen.insert(target) || config.model_registry.get(target).is_none() {
                    return Err(AppError::Message(format!("模型不存在或重复: {target}")));
                }
            }
            let mut map = config.client_model_maps.iter().find(|m| m.client == client).cloned().unwrap_or(ClientModelMap { client: client.clone(), entries: vec![] });
            if let Some(original) = &payload.original_name {
                if !map.entries.iter().any(|e| &e.client_model == original) { return Err(AppError::Message("路由已被删除，请刷新后重试".into())); }
            }
            if map.entries.iter().any(|e| e.client_model == name && Some(&e.client_model) != payload.original_name.as_ref()) {
                return Err(AppError::Message("该客户端已有同名路由".into()));
            }
            let old_proxy = map.entries.iter().find(|e| Some(&e.client_model) == payload.original_name.as_ref()).map(|e| e.proxy_id.clone()).unwrap_or_default();
            let mut proxy_id = String::new();
            let mut model_ref = payload.targets[0].clone();
            if payload.targets.len() > 1 {
                // Shared groups remain unchanged: route editing uses a private copy.
                let used_elsewhere = config.client_model_maps.iter().any(|m| m.entries.iter().any(|e| e.proxy_id == old_proxy && !(m.client == client && Some(&e.client_model) == payload.original_name.as_ref())));
                proxy_id = if old_proxy.starts_with("route-") && !used_elsewhere { old_proxy } else { format!("route-{}", uuid::Uuid::new_v4()) };
                let proxy = ModelProxy { id: proxy_id.clone(), display_name: format!("{client} / {name}"), enabled: true, targets: payload.targets.iter().enumerate().map(|(i, model_ref)| ProxyTarget { model_ref: model_ref.clone(), priority: i as u32 }).collect() };
                config.model_proxies.retain(|p| p.id != proxy_id);
                config.model_proxies.push(proxy);
                model_ref.clear();
            }
            let entry = ClientModelEntry { client_model: name, model_ref, proxy_id, published: true, is_default: payload.is_default };
            if payload.is_default { for e in &mut map.entries { e.is_default = false; } }
            if let Some(index) = map.entries.iter().position(|e| Some(&e.client_model) == payload.original_name.as_ref()) { map.entries[index] = entry; } else { map.entries.push(entry); }
            config.client_model_maps.retain(|m| m.client != client);
            config.client_model_maps.push(map.clone());
            crate::models::normalize_client_bindings(config);
            Ok(map)
        })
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
                let model_ref = entry.model_ref.trim().to_string();
                let mut proxy_id = entry.proxy_id.trim().to_string();
                if !model_ref.is_empty() {
                    if config.model_registry.get(&model_ref).is_none() {
                        return Err(AppError::Message(format!("绑定的模型不存在: {model_ref}")));
                    }
                    proxy_id.clear();
                } else if !proxy_id.is_empty()
                    && !config.model_proxies.iter().any(|p| p.id == proxy_id)
                {
                    return Err(AppError::Message(format!("绑定的混合组不存在: {proxy_id}")));
                }
                cleaned.entries.push(crate::models::ClientModelEntry {
                    client_model: name,
                    model_ref,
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
            crate::models::normalize_client_bindings(config);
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
                targets: payload.targets,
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
            crate::models::normalize_client_bindings(config);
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
            crate::models::normalize_client_bindings(config);
            Ok(())
        })
    }

    pub fn proxy_client_aliases(&self, proxy_id: &str) -> Vec<crate::models::ClientProxyAlias> {
        self.config
            .read(|c| crate::models::collect_proxy_client_aliases(c, proxy_id))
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

    pub fn resolve_route(
        &self,
        ctx: &RouteContext,
        requested_model: &str,
    ) -> AppResult<(ResolvedRoute, Provider)> {
        self.config.read(|c| {
            let resolution = crate::model_resolver::resolve_model_route(
                c,
                ctx.client.as_deref(),
                requested_model,
            )?;
            let provider = c
                .providers
                .iter()
                .find(|p| p.id == resolution.provider_id)
                .cloned()
                .ok_or_else(|| {
                    AppError::Message(format!("Provider not found: {}", resolution.provider_id))
                })?;
            let mapped = {
                let trimmed = resolution.upstream_model.trim();
                if trimmed.is_empty() {
                    requested_model.to_string()
                } else {
                    trimmed.to_string()
                }
            };

            tracing::debug!(
                proxy_id = %resolution.proxy_id,
                client_model = %resolution.client_model.as_deref().unwrap_or("-"),
                provider = %resolution.provider_id,
                upstream = %mapped,
                candidates = resolution.candidates_considered.len(),
                "model-proxy route resolved"
            );

            let route = ResolvedRoute {
                provider_id: resolution.provider_id.clone(),
                model: mapped.clone(),
                workspace: ctx.workspace.clone(),
                client: ctx.client.clone(),
                client_session_id: ctx.session_id.clone(),
                thread_id: ctx.thread_id.clone(),
                public_model: Some(resolution.proxy_id.clone()),
                proxy_id: Some(resolution.proxy_id.clone()),
                client_model: resolution.client_model.clone(),
                upstream_model: Some(mapped),
            };
            Ok((route, provider))
        })
    }

    pub fn provider_api_key(&self, provider_id: &str) -> AppResult<String> {
        {
            let cache = self.api_key_cache.read();
            if let Some(key) = cache.get(provider_id) {
                return Ok(key.clone());
            }
        }
        let key = SecretStore::get_api_key(provider_id)?;
        self.api_key_cache
            .write()
            .insert(provider_id.to_string(), key.clone());
        Ok(key)
    }

    pub fn remember_api_key(&self, provider_id: &str, api_key: &str) {
        self.api_key_cache
            .write()
            .insert(provider_id.to_string(), api_key.to_string());
    }

    pub fn forget_api_key(&self, provider_id: &str) {
        self.api_key_cache.write().remove(provider_id);
    }

    pub fn install_claude_code_integration(
        &self,
    ) -> AppResult<crate::cc_integration::CcIntegrationResult> {
        crate::cc_integration::install_global_claude_code(&self.gateway_status().url)
    }

    pub fn confirm_claude_code_integration(
        &self,
    ) -> AppResult<crate::cc_integration::CcIntegrationResult> {
        crate::cc_integration::confirm_install_global_claude_code(&self.gateway_status().url)
    }

    pub fn claude_code_integration_installed(&self) -> bool {
        crate::cc_integration::is_global_integration_installed()
    }

    pub fn install_codex_integration(
        &self,
    ) -> AppResult<crate::codex_integration::CodexIntegrationResult> {
        crate::codex_integration::install_codex_integration(&self.gateway_status().url)
    }

    pub fn confirm_codex_integration(
        &self,
    ) -> AppResult<crate::codex_integration::CodexIntegrationResult> {
        crate::codex_integration::confirm_install_codex_integration(&self.gateway_status().url)
    }

    pub fn codex_integration_installed(&self) -> bool {
        crate::codex_integration::is_codex_integration_installed(&self.gateway_status().url)
    }

    pub fn append_log(
        &self,
        mut entry: RequestLogEntry,
        mut detail: crate::models::RequestLogDetailPayload,
    ) {
        self.config.read(|config| {
            crate::pricing::apply_estimated_cost(
                &mut entry,
                &config.providers,
                &config.model_registry,
            );
        });

        self.remember_headers(
            &entry.id,
            std::mem::take(&mut detail.request_headers),
            std::mem::take(&mut detail.response_headers),
        );

        if let Err(err) = self.log_writer.send((entry.clone(), detail)) {
            tracing::error!("Failed to enqueue request log: {err}");
        }
        self.emit_log(&entry);
    }

    fn remember_headers(
        &self,
        id: &str,
        request_headers: Vec<CapturedHeader>,
        response_headers: Vec<CapturedHeader>,
    ) {
        if request_headers.is_empty() && response_headers.is_empty() {
            return;
        }
        let mut ring = self.recent_headers.write();
        ring.retain(|item| item.id != id);
        ring.push_back(RecentHeaders {
            id: id.to_string(),
            request_headers,
            response_headers,
        });
        while ring.len() > RECENT_HEADER_LIMIT {
            ring.pop_front();
        }
    }

    fn headers_for(&self, id: &str) -> (Vec<CapturedHeader>, Vec<CapturedHeader>) {
        self.recent_headers
            .read()
            .iter()
            .rev()
            .find(|item| item.id == id)
            .map(|item| (item.request_headers.clone(), item.response_headers.clone()))
            .unwrap_or_default()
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
        let (request_messages, response, analysis, request_body, response_body) =
            match self.logs.get_detail(id)? {
                Some(detail) => (
                    detail.request_messages,
                    detail.response,
                    detail.analysis,
                    detail.request_body,
                    detail.response_body,
                ),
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
                    None,
                    None,
                ),
            };
        let (request_headers, response_headers) = self.headers_for(id);

        Ok(crate::models::RequestLogDetailView {
            log,
            request_messages,
            response,
            analysis,
            related_requests,
            request_headers,
            request_body,
            response_headers,
            response_body,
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

    pub fn recent_failures(
        &self,
        start: Option<&str>,
        end: Option<&str>,
        provider_id: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<RequestLogEntry>> {
        self.logs.list_failures(start, end, provider_id, limit)
    }

    /// 按对话（conversation_key）分页请求日志。
    /// count 返回的是对话数而非条目数。
    pub fn request_logs_by_conversation(
        &self,
        limit: usize,
        offset: usize,
    ) -> (Vec<RequestLogEntry>, i64) {
        let count = self.logs.count_conversations().unwrap_or_else(|err| {
            tracing::error!("Failed to count conversations: {err}");
            0
        });
        let logs = self
            .logs
            .list_conversation_entries(limit, offset)
            .unwrap_or_else(|err| {
                tracing::error!("Failed to read conversation entries: {err}");
                Vec::new()
            });
        (logs, count)
    }

    pub fn recalculate_costs(&self) -> AppResult<u64> {
        let (providers, registry) = self
            .config
            .read(|config| (config.providers.clone(), config.model_registry.clone()));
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
            .list_usage_facts(
                query.start.as_deref(),
                query.end.as_deref(),
                query.provider_id.as_deref(),
            )
            .unwrap_or_else(|err| {
                tracing::error!("Failed to read request logs for usage summary: {err}");
                Vec::new()
            });
        let (providers, registry) = self
            .config
            .read(|config| (config.providers.clone(), config.model_registry.clone()));
        let mut summary = usage::summarize_facts(
            &logs,
            &providers,
            &registry,
            query.granularity,
            query.start.as_deref(),
            query.end.as_deref(),
        );
        summary.range_start = query.start;
        summary.range_end = query.end;
        summary.filtered_provider_id = query.provider_id;
        summary
    }

    pub fn provider_latency_stats(
        &self,
        start: &str,
    ) -> AppResult<Vec<crate::models::ProviderLatencyStat>> {
        self.logs.provider_latency_stats(start)
    }

    pub fn list_client_session_overviews(
        &self,
        limit: usize,
    ) -> AppResult<Vec<crate::models::ClientSessionOverview>> {
        let (providers, registry) = self
            .config
            .read(|config| (config.providers.clone(), config.model_registry.clone()));
        sessions::list_client_session_overviews(&self.logs, &providers, &registry, limit)
    }

    pub fn session_composition(
        &self,
        session_id: &str,
    ) -> AppResult<crate::models::SessionComposition> {
        self.logs.session_composition(session_id)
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

#[cfg(test)]
mod route_workspace_tests {
    use super::*;
    use crate::models::{ClientRoutePayload, ModelDefinition};
    struct NoopReload;
    impl crate::FilterReloader for NoopReload { fn reload_debug(&self, _: bool) {} }

    #[tokio::test]
    async fn route_workspace_saves_order_and_rejects_invalid_targets_without_mutation() {
        let dir = std::env::temp_dir().join(format!("prism-route-workspace-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState::new(dir.join("config.json"), dir.join("logs.db"), Arc::new(NoopReload), crate::debug_log::DebugLogBuffer::new()).unwrap();
        state.config.write(|c| { c.model_registry.models = vec![ModelDefinition::bare("primary", "Primary"), ModelDefinition::bare("backup", "Backup")]; Ok(()) }).unwrap();
        let payload = |name: &str, targets: Vec<&str>| ClientRoutePayload { client: "codex".into(), original_name: None, name: name.into(), targets: targets.into_iter().map(str::to_string).collect(), is_default: true };
        let map = state.save_client_route(payload("fast", vec!["primary", "backup"])).unwrap();
        let entry = &map.entries[0];
        assert!(entry.model_ref.is_empty());
        assert!(entry.published);
        let groups = state.list_model_proxies();
        let group = groups.iter().find(|p| p.id == entry.proxy_id).unwrap();
        assert_eq!(group.targets[0].model_ref, "primary");
        assert_eq!(group.targets[1].model_ref, "backup");
        assert_eq!(group.targets[1].priority, 1);
        let before = std::fs::read(dir.join("config.json")).unwrap();
        assert!(state.save_client_route(payload("invalid", vec!["primary", "missing"])).is_err());
        assert!(state.save_client_route(payload("duplicate", vec!["primary", "primary"])).is_err());
        assert_eq!(std::fs::read(dir.join("config.json")).unwrap(), before);
        assert_eq!(state.list_client_model_maps()[0].entries.len(), 1);
        // A group referenced by another client must not be changed by this route editor.
        state.upsert_client_model_map(crate::models::ClientModelMap { client: "other".into(), entries: vec![crate::models::ClientModelEntry { client_model: "shared".into(), proxy_id: entry.proxy_id.clone(), model_ref: String::new(), published: true, is_default: true }] }).unwrap();
        let mut updated = payload("renamed", vec!["backup", "primary"]);
        updated.original_name = Some("fast".into());
        let changed = state.save_client_route(updated).unwrap();
        assert_ne!(changed.entries[0].proxy_id, entry.proxy_id);
        let groups = state.list_model_proxies();
        assert_eq!(groups.iter().find(|p| p.id == entry.proxy_id).unwrap().targets[0].model_ref, "primary");
        assert_eq!(changed.entries[0].client_model, "renamed");
        // Disk failure must not publish the staged route in memory either.
        let before_maps = serde_json::to_value(state.list_client_model_maps()).unwrap();
        std::fs::remove_file(dir.join("config.json")).unwrap();
        std::fs::create_dir(dir.join("config.json")).unwrap();
        assert!(state.save_client_route(payload("disk-failure", vec!["primary"])).is_err());
        assert_eq!(serde_json::to_value(state.list_client_model_maps()).unwrap(), before_maps);
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
    }
}

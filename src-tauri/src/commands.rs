use uuid::Uuid;

use crate::diagnostics;
use crate::error::AppResult;
use crate::models::{
    AppSettings, BootstrapSnapshot, ChangeVaultMasterPasswordPayload, ClientModelMap,
    ClientSessionOverview, DisableVaultMasterPasswordPayload, GatewayStatus,
    ModelConnectivityResult, ModelDefinition, ModelProxy, ModelRegistry, ModelUpstreamTestResult,
    PagedRequestLogs, Provider, ProviderLatencyStat, ProviderTestResult, RequestLogDetailView,
    RequestLogEntry, SelfCheckCommand, SelfCheckReport, SessionComposition,
    SetVaultMasterPasswordPayload, UnlockVaultPayload, UpsertModelDefinitionPayload,
    UpsertModelProxyPayload, UpsertProviderPayload, UsageSummary, UsageSummaryQuery, VaultStatus,
};
use crate::state::SharedState;
use crate::store::SecretStore;

#[tauri::command]
pub fn get_bootstrap(state: tauri::State<'_, SharedState>) -> BootstrapSnapshot {
    BootstrapSnapshot {
        settings: state.settings(),
        gateway: state.gateway_status(),
        vault: SecretStore::status(),
    }
}

#[tauri::command]
pub fn get_gateway_status(state: tauri::State<'_, SharedState>) -> GatewayStatus {
    state.gateway_status()
}

#[tauri::command]
pub async fn start_gateway(state: tauri::State<'_, SharedState>) -> AppResult<GatewayStatus> {
    state.gateway.start(state.inner().clone()).await?;
    state.notify_gateway_changed();
    Ok(state.gateway_status())
}

#[tauri::command]
pub async fn stop_gateway(state: tauri::State<'_, SharedState>) -> AppResult<GatewayStatus> {
    state.gateway.stop().await?;
    state.notify_gateway_changed();
    Ok(state.gateway_status())
}

#[tauri::command]
pub fn get_settings(state: tauri::State<'_, SharedState>) -> AppSettings {
    state.settings()
}

#[tauri::command]
pub fn update_settings(
    state: tauri::State<'_, SharedState>,
    settings: AppSettings,
) -> AppResult<AppSettings> {
    let debug_changed = state.settings().gateway_debug_log != settings.gateway_debug_log;
    state.config.write(|config| {
        config.settings = settings;
        Ok(config.settings.clone())
    })?;
    if debug_changed {
        state.set_debug_log(state.settings().gateway_debug_log);
    }
    state.refresh_tray();
    Ok(state.settings())
}

#[tauri::command]
pub fn get_debug_logs(
    state: tauri::State<'_, SharedState>,
) -> Vec<crate::debug_log::DebugLogEntry> {
    state.debug_log_buffer.list()
}

#[tauri::command]
pub fn clear_debug_logs(state: tauri::State<'_, SharedState>) {
    state.debug_log_buffer.clear();
}

#[tauri::command]
pub fn list_providers(state: tauri::State<'_, SharedState>) -> Vec<Provider> {
    state.list_providers()
}

#[tauri::command]
pub async fn upsert_provider(
    state: tauri::State<'_, SharedState>,
    payload: UpsertProviderPayload,
) -> AppResult<Provider> {
    crate::channel::request_headers(&payload.request_headers, None)?;
    let provider_id = payload
        .id
        .clone()
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let wrote_api_key = payload
        .api_key
        .as_ref()
        .map(|key| key.trim())
        .filter(|key| !key.is_empty())
        .is_some();

    if let Some(api_key) = payload.api_key.as_ref().filter(|k| !k.is_empty()) {
        let id = provider_id.clone();
        let key = api_key.trim().to_string();
        tauri::async_runtime::spawn_blocking({
            let id = id.clone();
            let key = key.clone();
            move || SecretStore::set_api_key(&id, &key)
        })
        .await
        .map_err(|err| crate::error::AppError::Message(format!("保存 API Key 失败: {err}")))??;
        state.remember_api_key(&id, &key);
    }

    let has_stored_key = if wrote_api_key {
        true
    } else {
        let from_config = state.config.read(|config| {
            config
                .providers
                .iter()
                .find(|p| p.id == provider_id)
                .map(|p| p.has_api_key)
                .unwrap_or(false)
        });
        if from_config {
            true
        } else {
            let id = provider_id.clone();
            tauri::async_runtime::spawn_blocking(move || SecretStore::has_api_key(&id))
                .await
                .unwrap_or(false)
        }
    };

    let provider = state.config.write(|config| {
        let mut provider = Provider {
            id: provider_id.clone(),
            name: payload.name,
            protocol: payload.protocol,
            base_url: payload.base_url,
            capabilities: payload.capabilities.unwrap_or_default(),
            enabled: payload.enabled,
            has_api_key: false,
            proxy_url: payload.proxy_url,
            channel_kind: payload.channel_kind,
            request_headers: payload.request_headers,
        };
        provider.has_api_key = has_stored_key;

        if let Some(index) = config.providers.iter().position(|p| p.id == provider_id) {
            config.providers[index] = provider.clone();
        } else {
            config.providers.push(provider.clone());
        }

        Ok(provider)
    })?;
    state.refresh_tray();
    Ok(provider)
}

#[tauri::command]
pub async fn delete_provider(state: tauri::State<'_, SharedState>, id: String) -> AppResult<()> {
    let provider_id = id.clone();
    tauri::async_runtime::spawn_blocking(move || SecretStore::delete_api_key(&provider_id))
        .await
        .map_err(|err| crate::error::AppError::Message(format!("删除 API Key 失败: {err}")))??;
    state.forget_api_key(&id);

    state.config.write(|config| {
        config.providers.retain(|p| p.id != id);
        if config.settings.passthrough_provider_id.as_deref() == Some(id.as_str()) {
            config.settings.passthrough_provider_id = None;
        }
        Ok(())
    })?;
    state.refresh_tray();
    Ok(())
}

#[tauri::command]
pub async fn test_provider(
    state: tauri::State<'_, SharedState>,
    id: String,
    api_key: Option<String>,
    models: Option<Vec<String>>,
) -> AppResult<ProviderTestResult> {
    let provider = state.get_provider(&id)?;
    let api_key = match resolve_provider_api_key(&id, api_key, &state) {
        Ok(key) => key,
        Err(err) => return Ok(failed_provider_test(err.to_string())),
    };
    let probe_models = probe_model_selection(&state, &id, models);
    let outcome = diagnostics::probe_provider_upstream(
        &provider,
        &api_key,
        false,
        state.http_client_for_provider(&provider).as_ref(),
        &probe_models,
    )
    .await;
    for (log, detail) in outcome.logs {
        state.append_log(log, detail);
    }
    Ok(outcome.result)
}

/// 指定模型时只测这些上游名；否则测该 Provider 上的全部活跃模型。
fn probe_model_selection(
    state: &SharedState,
    provider_id: &str,
    models: Option<Vec<String>>,
) -> Vec<String> {
    let requested: Vec<String> = models
        .unwrap_or_default()
        .into_iter()
        .map(|model| model.trim().to_string())
        .filter(|model| !model.is_empty())
        .collect();
    if requested.is_empty() {
        state.model_registry().current_probe_models(provider_id)
    } else {
        requested
    }
}

#[tauri::command]
pub async fn test_provider_draft(
    state: tauri::State<'_, SharedState>,
    payload: UpsertProviderPayload,
    model: Option<String>,
) -> AppResult<ProviderTestResult> {
    // 使用表单当前协议/地址探测，而不是已落盘配置（避免改协议未保存时仍测旧线缆）。
    let provider_id = payload.id.clone().unwrap_or_else(|| "draft".into());
    let api_key = match resolve_provider_api_key(&provider_id, payload.api_key.clone(), &state) {
        Ok(key) => key,
        Err(err) => {
            // 新建草稿没有 Stronghold 密钥时，给出更明确的提示
            if payload.id.is_none() {
                return Ok(failed_provider_test("请填写 API Key 后再测试".into()));
            }
            return Ok(failed_provider_test(err.to_string()));
        }
    };

    let provider = Provider {
        id: provider_id.clone(),
        name: payload.name,
        protocol: payload.protocol,
        base_url: payload.base_url,
        capabilities: payload.capabilities.unwrap_or_default(),
        enabled: payload.enabled,
        has_api_key: true,
        proxy_url: payload.proxy_url,
        channel_kind: payload.channel_kind,
        request_headers: payload.request_headers,
    };
    let probe_models = probe_model_selection(&state, &provider_id, model.map(|id| vec![id]));

    let outcome = diagnostics::probe_provider_upstream(
        &provider,
        &api_key,
        true,
        state.http_client_for_provider(&provider).as_ref(),
        &probe_models,
    )
    .await;
    Ok(outcome.result)
}

/// 从上游同步模型到注册表，并为该 Provider 追加绑定。已有定义只补绑定，不覆盖定价或生命周期。
#[tauri::command]
pub async fn sync_provider_models(
    state: tauri::State<'_, SharedState>,
    id: String,
) -> AppResult<crate::models::SyncModelsResult> {
    let provider = state.get_provider(&id)?;
    if !crate::channel::supports_model_sync(&provider) {
        return Err(crate::error::AppError::Message(
            "当前渠道不支持同步上游模型".into(),
        ));
    }
    let api_key = state.provider_api_key(&id)?;
    let http = state.http_client_for_provider(&provider);
    let ctx = crate::channel::ChannelCtx {
        provider: &provider,
        api_key: &api_key,
        http: http.as_ref(),
    };
    let remote = crate::channel::list_remote_models(&ctx).await?;

    let result = state.config.write(|config| {
        if !config.providers.iter().any(|provider| provider.id == id) {
            return Err(crate::error::AppError::Message(format!(
                "Provider 不存在: {id}"
            )));
        }

        let mut imported = 0usize;
        let mut model_ids = Vec::new();

        for remote_model in &remote {
            model_ids.push(remote_model.id.clone());
            if crate::models::bind_remote_model(
                &mut config.model_registry.models,
                &id,
                &remote_model.id,
            ) {
                imported += 1;
            }
        }

        let current = config.model_registry.current_probe_models(&id).len();

        Ok(crate::models::SyncModelsResult {
            ok: true,
            message: format!(
                "同步完成：上游 {} 个，新导入 {} 个，活跃 {} 个",
                remote.len(),
                imported,
                current
            ),
            imported,
            models: model_ids,
        })
    })?;

    Ok(result)
}

/// 按表单草稿拉取内置渠道的上游模型列表（不落盘）。
#[tauri::command]
pub async fn list_provider_remote_models_draft(
    state: tauri::State<'_, SharedState>,
    payload: UpsertProviderPayload,
) -> AppResult<Vec<crate::models::RemoteModel>> {
    if !crate::channel::supports_model_sync_kind(payload.channel_kind.as_ref(), &payload.protocol) {
        return Err(crate::error::AppError::Message(
            "当前渠道不支持同步上游模型".into(),
        ));
    }
    let (provider, api_key) = draft_provider_with_key(payload, &state)?;
    let http = state.http_client_for_provider(&provider);
    let ctx = crate::channel::ChannelCtx {
        provider: &provider,
        api_key: &api_key,
        http: http.as_ref(),
    };
    crate::channel::list_remote_models(&ctx).await
}

/// Query a saved account or the current unsaved connection settings.
#[tauri::command]
pub async fn get_provider_account(
    state: tauri::State<'_, SharedState>,
    id: Option<String>,
    payload: Option<UpsertProviderPayload>,
) -> AppResult<Option<crate::models::AccountInfo>> {
    let (provider, api_key) = match (id, payload) {
        (None, Some(draft)) => draft_provider_with_key(draft, &state)?,
        (Some(id), None) => (state.get_provider(&id)?, state.provider_api_key(&id)?),
        _ => {
            return Err(crate::error::AppError::Message(
                "请选择一个渠道或提供当前草稿".into(),
            ))
        }
    };
    let http = state.http_client_for_provider(&provider);
    crate::channel::account_info(&crate::channel::ChannelCtx {
        provider: &provider,
        api_key: &api_key,
        http: http.as_ref(),
    })
    .await
}

/// 返回内置渠道默认 Base URL（供前端预设使用）。
#[tauri::command]
pub fn channel_default_base_url(kind: crate::models::ChannelKind) -> String {
    crate::channel::default_base_url(kind).to_string()
}

fn draft_provider_with_key(
    payload: UpsertProviderPayload,
    state: &SharedState,
) -> AppResult<(Provider, String)> {
    let provider_id = payload.id.clone().unwrap_or_else(|| "draft".into());
    let api_key = match resolve_provider_api_key(&provider_id, payload.api_key.clone(), state) {
        Ok(key) => key,
        Err(err) => {
            if payload.id.is_none() {
                return Err(crate::error::AppError::Message(
                    "请填写 API Key 后再操作".into(),
                ));
            }
            return Err(err);
        }
    };

    let provider = Provider {
        id: provider_id,
        name: payload.name,
        protocol: payload.protocol,
        base_url: payload.base_url,
        capabilities: payload.capabilities.unwrap_or_default(),
        enabled: payload.enabled,
        has_api_key: true,
        proxy_url: payload.proxy_url,
        channel_kind: payload.channel_kind,
        request_headers: payload.request_headers,
    };
    Ok((provider, api_key))
}

fn failed_provider_test(message: String) -> ProviderTestResult {
    ProviderTestResult {
        ok: false,
        latency_ms: 0,
        message,
        models: Vec::new(),
        probe: None,
        model_results: Vec::new(),
    }
}

fn resolve_provider_api_key(
    id: &str,
    override_key: Option<String>,
    state: &SharedState,
) -> AppResult<String> {
    if let Some(key) = override_key {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    state.provider_api_key(id)
}

#[tauri::command]
pub fn get_request_logs(
    state: tauri::State<'_, SharedState>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> PagedRequestLogs {
    let (data, total) = state.request_logs(limit.unwrap_or(50), offset.unwrap_or(0));
    PagedRequestLogs { data, total }
}

#[tauri::command]
pub fn get_recent_failures(
    state: tauri::State<'_, SharedState>,
    start: Option<String>,
    end: Option<String>,
    provider_id: Option<String>,
    limit: Option<usize>,
) -> AppResult<Vec<RequestLogEntry>> {
    state.recent_failures(
        start.as_deref(),
        end.as_deref(),
        provider_id.as_deref(),
        limit.unwrap_or(20).clamp(1, 50),
    )
}

#[tauri::command]
pub fn get_request_logs_grouped(
    state: tauri::State<'_, SharedState>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> PagedRequestLogs {
    let (data, total) =
        state.request_logs_by_conversation(limit.unwrap_or(50), offset.unwrap_or(0));
    PagedRequestLogs { data, total }
}

#[tauri::command]
pub fn get_latest_test_logs(
    state: tauri::State<'_, SharedState>,
) -> AppResult<Vec<RequestLogEntry>> {
    state.logs.latest_test_logs()
}

#[tauri::command]
pub fn get_request_log_detail(
    state: tauri::State<'_, SharedState>,
    id: String,
) -> AppResult<RequestLogDetailView> {
    state.request_log_detail(&id)
}

#[tauri::command]
pub fn get_client_setup(state: tauri::State<'_, SharedState>) -> AppResult<serde_json::Value> {
    let status = state.gateway_status();
    Ok(serde_json::json!({
        "gateway_url": status.url,
        "openai": {
            "OPENAI_BASE_URL": format!("{}/v1", status.url),
            "OPENAI_API_KEY": "prism-flow-local"
        },
        "anthropic": {
            "ANTHROPIC_BASE_URL": format!("{}/anthropic", status.url),
            "ANTHROPIC_AUTH_TOKEN": "prism-flow-local"
        },
        "codex_hint": "在 Prism Flow 中安装 Codex 集成：写入 ~/.codex/config.toml 的 [model_providers.prism-flow]（base_url 指向 Gateway /v1，wire_api=responses）。在 Codex 中选择公开模型名（如 gpt-5），由模型代理映射到上游。",
        "claude_code_hint": "在 Prism Flow 中安装 Claude Code 集成（仅需一次）。在 CC 中选择 claude / claude-sonnet 等门面模型，由模型代理映射到上游。",
        "routing_headers": {
            "X-Prism-Flow-Client": "codex | claude-code | default",
            "X-Prism-Flow-Workspace": "/absolute/path/to/project (optional, logging only)"
        }
    }))
}

#[tauri::command]
pub fn list_model_proxies(state: tauri::State<'_, SharedState>) -> Vec<ModelProxy> {
    state.list_model_proxies()
}

#[tauri::command]
pub fn list_client_model_maps(state: tauri::State<'_, SharedState>) -> Vec<ClientModelMap> {
    state.list_client_model_maps()
}

#[tauri::command]
pub fn upsert_client_model_map(
    state: tauri::State<'_, SharedState>,
    map: ClientModelMap,
) -> AppResult<ClientModelMap> {
    state.upsert_client_model_map(map)
}

#[tauri::command]
pub fn delete_client_model_map(
    state: tauri::State<'_, SharedState>,
    client: String,
) -> AppResult<()> {
    state.delete_client_model_map(&client)
}

#[tauri::command]
pub fn upsert_model_proxy(
    state: tauri::State<'_, SharedState>,
    payload: UpsertModelProxyPayload,
) -> AppResult<ModelProxy> {
    state.upsert_model_proxy(payload)
}

#[tauri::command]
pub fn delete_model_proxy(state: tauri::State<'_, SharedState>, id: String) -> AppResult<()> {
    state.delete_model_proxy(&id)
}

#[tauri::command]
pub fn get_proxy_client_aliases(
    state: tauri::State<'_, SharedState>,
    proxy_id: String,
) -> Vec<crate::models::ClientProxyAlias> {
    state.proxy_client_aliases(&proxy_id)
}

#[tauri::command]
pub fn install_claude_code_integration(
    state: tauri::State<'_, SharedState>,
) -> AppResult<crate::cc_integration::CcIntegrationResult> {
    state.install_claude_code_integration()
}

#[tauri::command]
pub fn confirm_claude_code_integration(
    state: tauri::State<'_, SharedState>,
) -> AppResult<crate::cc_integration::CcIntegrationResult> {
    state.confirm_claude_code_integration()
}

#[tauri::command]
pub fn get_claude_code_integration_installed(state: tauri::State<'_, SharedState>) -> bool {
    state.claude_code_integration_installed()
}

#[tauri::command]
pub fn install_codex_integration(
    state: tauri::State<'_, SharedState>,
) -> AppResult<crate::codex_integration::CodexIntegrationResult> {
    state.install_codex_integration()
}

#[tauri::command]
pub fn confirm_codex_integration(
    state: tauri::State<'_, SharedState>,
) -> AppResult<crate::codex_integration::CodexIntegrationResult> {
    state.confirm_codex_integration()
}

#[tauri::command]
pub fn get_codex_integration_installed(state: tauri::State<'_, SharedState>) -> bool {
    state.codex_integration_installed()
}

#[tauri::command]
pub async fn run_gateway_self_check(
    state: tauri::State<'_, SharedState>,
    include_upstream: Option<bool>,
) -> AppResult<SelfCheckReport> {
    diagnostics::run_self_check(state.inner(), include_upstream.unwrap_or(false)).await
}

#[tauri::command]
pub fn get_gateway_self_check_commands(
    state: tauri::State<'_, SharedState>,
) -> Vec<SelfCheckCommand> {
    diagnostics::shell_commands(&state.gateway_status().url)
}

#[tauri::command]
pub fn get_vault_status() -> VaultStatus {
    SecretStore::status()
}

#[tauri::command]
pub fn unlock_vault(payload: UnlockVaultPayload) -> AppResult<VaultStatus> {
    SecretStore::unlock(&payload.password, payload.remember_in_keychain)?;
    Ok(SecretStore::status())
}

#[tauri::command]
pub fn disable_vault_master_password(
    state: tauri::State<'_, SharedState>,
    payload: DisableVaultMasterPasswordPayload,
) -> AppResult<VaultStatus> {
    SecretStore::disable_master_password(&payload.current_password, &all_provider_ids(&state))?;
    Ok(SecretStore::status())
}

#[tauri::command]
pub fn lock_vault() -> AppResult<VaultStatus> {
    SecretStore::lock()?;
    Ok(SecretStore::status())
}

#[tauri::command]
pub fn set_vault_master_password(
    state: tauri::State<'_, SharedState>,
    payload: SetVaultMasterPasswordPayload,
) -> AppResult<VaultStatus> {
    SecretStore::set_master_password(&payload.new_password, &all_provider_ids(&state))?;
    Ok(SecretStore::status())
}

#[tauri::command]
pub fn change_vault_master_password(
    state: tauri::State<'_, SharedState>,
    payload: ChangeVaultMasterPasswordPayload,
) -> AppResult<VaultStatus> {
    SecretStore::change_master_password(
        &payload.current_password,
        &payload.new_password,
        &all_provider_ids(&state),
    )?;
    Ok(SecretStore::status())
}

fn all_provider_ids(state: &SharedState) -> Vec<String> {
    state
        .config
        .read(|config| config.providers.iter().map(|p| p.id.clone()).collect())
}

#[tauri::command]
pub async fn get_usage_summary(
    state: tauri::State<'_, SharedState>,
    query: Option<UsageSummaryQuery>,
) -> AppResult<UsageSummary> {
    let state = state.inner().clone();
    let query = query.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        let mut summary = state.usage_summary(query);
        let providers = state.config.read(|c| c.providers.clone());
        for item in &mut summary.by_provider {
            if let Some(provider) = providers.iter().find(|p| p.id == item.key) {
                item.label = provider.name.clone();
            }
        }
        Ok(summary)
    })
    .await
    .map_err(|err| crate::error::AppError::Message(err.to_string()))?
}

#[tauri::command]
pub async fn get_provider_latency_stats(
    state: tauri::State<'_, SharedState>,
    start: String,
) -> AppResult<Vec<ProviderLatencyStat>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.provider_latency_stats(&start))
        .await
        .map_err(|err| crate::error::AppError::Message(err.to_string()))?
}

#[tauri::command]
pub fn recalculate_costs(state: tauri::State<'_, SharedState>) -> AppResult<u64> {
    state.recalculate_costs()
}

#[tauri::command]
pub fn get_recalculate_preview(
    state: tauri::State<'_, SharedState>,
) -> AppResult<Vec<crate::models::CostRecalcPreviewItem>> {
    let mut items = state.recalculate_preview()?;
    let providers = state.list_providers();
    for item in &mut items {
        if let Some(p) = providers.iter().find(|p| p.id == item.provider_id) {
            item.provider_name = p.name.clone();
        } else {
            item.provider_name = item.provider_id.clone();
        }
    }
    Ok(items)
}

#[tauri::command]
pub async fn list_client_session_overviews(
    state: tauri::State<'_, SharedState>,
    limit: Option<usize>,
) -> AppResult<Vec<ClientSessionOverview>> {
    let state = state.inner().clone();
    let limit = limit.unwrap_or(100);
    tauri::async_runtime::spawn_blocking(move || state.list_client_session_overviews(limit))
        .await
        .map_err(|err| crate::error::AppError::Message(err.to_string()))?
}

#[tauri::command]
pub async fn get_session_composition(
    state: tauri::State<'_, SharedState>,
    session_id: String,
) -> AppResult<SessionComposition> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.session_composition(&session_id))
        .await
        .map_err(|err| crate::error::AppError::Message(err.to_string()))?
}

#[tauri::command]
pub fn get_model_registry(state: tauri::State<'_, SharedState>) -> ModelRegistry {
    state.model_registry()
}

#[tauri::command]
pub fn list_model_definitions(state: tauri::State<'_, SharedState>) -> Vec<ModelDefinition> {
    state.model_registry().models
}

/// 按当前表单探测模型绑定的上游渠道。使用已保存的密钥，不把定义写入注册表。
#[tauri::command]
pub async fn test_model_definition(
    state: tauri::State<'_, SharedState>,
    payload: UpsertModelDefinitionPayload,
) -> AppResult<ModelConnectivityResult> {
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Ok(failed_model_connectivity("上游模型名称不能为空".into()));
    }

    let upstreams = match normalize_upstreams(payload.upstreams) {
        Ok(upstreams) if !upstreams.is_empty() => upstreams,
        Ok(_) => {
            return Ok(failed_model_connectivity(
                "还没有上游绑定，无法验证连通性".into(),
            ));
        }
        Err(err) => return Ok(failed_model_connectivity(err.to_string())),
    };
    if upstreams.len() > 1 {
        return Ok(failed_model_connectivity(
            "一条模型只能测试一个上游渠道。请编辑模型，清理旧的多渠道绑定后再测试。".into(),
        ));
    }

    let mut def = ModelDefinition::bare(payload.model_ref.trim(), name);
    def.upstreams = upstreams;

    let started = std::time::Instant::now();
    let mut upstream_results = Vec::with_capacity(def.upstreams.len());
    for upstream in &def.upstreams {
        let model_name = upstream.effective_model(&def).to_string();
        let provider = match state.get_provider(&upstream.provider_id) {
            Ok(provider) => provider,
            Err(err) => {
                upstream_results.push(failed_upstream_test(
                    &upstream.provider_id,
                    &upstream.provider_id,
                    &model_name,
                    err.to_string(),
                ));
                continue;
            }
        };
        let api_key = match state.provider_api_key(&provider.id) {
            Ok(key) => key,
            Err(err) => {
                upstream_results.push(failed_upstream_test(
                    &provider.id,
                    &provider.name,
                    &model_name,
                    err.to_string(),
                ));
                continue;
            }
        };

        let outcome = diagnostics::probe_provider_upstream(
            &provider,
            &api_key,
            false,
            state.http_client_for_provider(&provider).as_ref(),
            std::slice::from_ref(&model_name),
        )
        .await;
        for (log, detail) in outcome.logs {
            state.append_log(log, detail);
        }

        upstream_results.push(match outcome.result.model_results.into_iter().next() {
            Some(item) => ModelUpstreamTestResult {
                provider_id: provider.id,
                provider_name: provider.name,
                upstream_model: model_name,
                ok: item.ok,
                latency_ms: item.latency_ms,
                status: item.status,
                upstream_connect_ms: item.upstream_connect_ms,
                ttft_ms: item.ttft_ms,
                error: item.error,
                probe_url: item.probe_url,
                probe_kind: item.probe_kind,
            },
            None => failed_upstream_test(
                &provider.id,
                &provider.name,
                &model_name,
                outcome.result.message,
            ),
        });
    }

    let ok_count = upstream_results.iter().filter(|item| item.ok).count();
    let ok = ok_count == upstream_results.len();
    let message = format!("上游 {}/{} 连通", ok_count, upstream_results.len());
    Ok(ModelConnectivityResult {
        ok,
        latency_ms: started.elapsed().as_millis() as u64,
        message,
        upstream_results,
    })
}

fn failed_model_connectivity(message: String) -> ModelConnectivityResult {
    ModelConnectivityResult {
        ok: false,
        latency_ms: 0,
        message,
        upstream_results: Vec::new(),
    }
}

fn failed_upstream_test(
    provider_id: &str,
    provider_name: &str,
    upstream_model: &str,
    message: String,
) -> ModelUpstreamTestResult {
    ModelUpstreamTestResult {
        provider_id: provider_id.to_string(),
        provider_name: provider_name.to_string(),
        upstream_model: upstream_model.to_string(),
        ok: false,
        latency_ms: 0,
        status: 0,
        upstream_connect_ms: None,
        ttft_ms: None,
        error: Some(message),
        probe_url: None,
        probe_kind: None,
    }
}

#[tauri::command]
pub fn upsert_model_definition(
    state: tauri::State<'_, SharedState>,
    payload: UpsertModelDefinitionPayload,
) -> AppResult<ModelDefinition> {
    let model_ref = payload.model_ref.trim().to_string();
    if model_ref.is_empty() {
        return Err(crate::error::AppError::Message("模型引用键不能为空".into()));
    }
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(crate::error::AppError::Message(
            "上游模型名称不能为空".into(),
        ));
    }
    let upstreams = normalize_upstreams(payload.upstreams)?;

    state.config.write(|config| {
        let def = ModelDefinition {
            model_ref: model_ref.clone(),
            name,
            group: payload.group,
            tags: payload.tags,
            pricing: payload.pricing,
            max_context: payload.max_context,
            max_output: payload.max_output,
            supports_streaming: payload.supports_streaming,
            supports_tools: payload.supports_tools,
            supports_vision: payload.supports_vision,
            upstreams,
            lifecycle: payload.lifecycle,
        };

        let old_provider_ids: Vec<String> = config
            .model_registry
            .get(&model_ref)
            .map(|model| {
                model
                    .upstreams
                    .iter()
                    .map(|upstream| upstream.provider_id.clone())
                    .collect()
            })
            .unwrap_or_default();
        ensure_single_provider(&old_provider_ids, &def.upstreams)?;
        if let Some(index) = config
            .model_registry
            .models
            .iter()
            .position(|m| m.model_ref == model_ref)
        {
            config.model_registry.models[index] = def.clone();
        } else {
            config.model_registry.models.push(def.clone());
        }

        Ok(def)
    })
}

#[tauri::command]
pub fn delete_model_definition(state: tauri::State<'_, SharedState>, id: String) -> AppResult<()> {
    state.config.write(|config| {
        crate::models::purge_model_refs(config, &[id]);
        Ok(())
    })
}

#[tauri::command]
pub fn duplicate_model_definition(
    state: tauri::State<'_, SharedState>,
    payload: crate::models::DuplicateModelPayload,
) -> AppResult<ModelDefinition> {
    state.config.write(|config| {
        crate::models::duplicate_model_definition(config, &payload)
            .map_err(crate::error::AppError::Message)
    })
}

/// 删除已标为过时的模型。`provider_id` 有值时只删除绑到该账号的过时模型。
#[tauri::command]
pub fn delete_outdated_models(
    state: tauri::State<'_, SharedState>,
    provider_id: Option<String>,
) -> AppResult<Vec<String>> {
    state.config.write(|config| {
        let refs: Vec<String> = config
            .model_registry
            .models
            .iter()
            .filter(|model| model.lifecycle == crate::models::ModelLifecycle::Outdated)
            .filter(|model| match provider_id.as_deref() {
                Some(id) if !id.is_empty() => model
                    .upstreams
                    .iter()
                    .any(|upstream| upstream.provider_id == id),
                _ => true,
            })
            .map(|model| model.model_ref.clone())
            .collect();
        crate::models::purge_model_refs(config, &refs);
        Ok(refs)
    })
}

fn normalize_upstreams(
    upstreams: Vec<crate::models::ModelUpstream>,
) -> AppResult<Vec<crate::models::ModelUpstream>> {
    let mut seen = std::collections::HashSet::new();
    let mut normalized = Vec::new();
    for mut upstream in upstreams {
        let provider_id = upstream.provider_id.trim().to_string();
        if provider_id.is_empty() {
            continue;
        }
        if !seen.insert(provider_id.clone()) {
            return Err(crate::error::AppError::Message(format!(
                "同一模型不能重复绑定 Provider: {provider_id}"
            )));
        }
        upstream.provider_id = provider_id;
        upstream.upstream_model = upstream
            .upstream_model
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty());
        normalized.push(upstream);
    }
    Ok(normalized)
}

/// 新的绑定只能有一个 Provider。已有的多条绑定可以原样保存或减少，不能再增加账号。
fn ensure_single_provider(
    old_provider_ids: &[String],
    upstreams: &[crate::models::ModelUpstream],
) -> AppResult<()> {
    if upstreams.len() <= 1 {
        return Ok(());
    }
    let old_ids: std::collections::HashSet<&str> =
        old_provider_ids.iter().map(String::as_str).collect();
    let new_ids: std::collections::HashSet<&str> = upstreams
        .iter()
        .map(|upstream| upstream.provider_id.as_str())
        .collect();
    if !old_ids.is_empty() && new_ids.is_subset(&old_ids) {
        return Ok(());
    }
    Err(crate::error::AppError::Message(
        "一条模型只能绑定一个 Provider。多个账号请分别建模型，再放进混合组。".into(),
    ))
}

/// 按模型名称的第一段（以 `-` 或 `_` 分割）自动分组
#[tauri::command]
pub fn auto_group_models(state: tauri::State<'_, SharedState>) -> AppResult<Vec<ModelDefinition>> {
    state.config.write(|config| {
        for def in &mut config.model_registry.models {
            let group = def
                .name
                .split(|c: char| c == '-' || c == '_')
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_lowercase());
            def.group = group;
        }
        Ok(config.model_registry.models.clone())
    })
}

#[tauri::command]
pub fn run_log_archive(state: tauri::State<'_, SharedState>) -> usize {
    state.run_archive()
}

#[tauri::command]
pub fn run_log_archive_before(state: tauri::State<'_, SharedState>, before: String) -> usize {
    state.archive_before(&before)
}

#[tauri::command]
pub fn get_db_size(state: tauri::State<'_, SharedState>) -> u64 {
    state.db_size()
}

#[tauri::command]
pub fn get_db_size_breakdown(
    state: tauri::State<'_, SharedState>,
) -> Result<crate::store::DbSizeBreakdown, String> {
    state
        .db_size_breakdown()
        .map_err(|e: crate::error::AppError| e.to_string())
}

#[tauri::command]
pub fn compress_existing_details_batch(
    state: tauri::State<'_, SharedState>,
    batch_size: Option<usize>,
) -> Result<usize, String> {
    state
        .compress_batch(batch_size.unwrap_or(200))
        .map_err(|e: crate::error::AppError| e.to_string())
}

#[tauri::command]
pub fn compress_existing_details(state: tauri::State<'_, SharedState>) -> Result<usize, String> {
    state
        .compress_all_uncompressed()
        .map_err(|e: crate::error::AppError| e.to_string())
}

#[tauri::command]
pub fn vacuum_db(state: tauri::State<'_, SharedState>) -> Result<(), String> {
    state
        .vacuum_db()
        .map_err(|e: crate::error::AppError| e.to_string())
}

#[tauri::command]
pub fn query_request_logs(
    state: tauri::State<'_, SharedState>,
    query: crate::models::RequestLogQuery,
) -> AppResult<PagedRequestLogs> {
    state.logs.query_workspace(&query)
}

#[tauri::command]
pub fn save_client_route(
    state: tauri::State<'_, SharedState>,
    payload: crate::models::ClientRoutePayload,
) -> AppResult<ClientModelMap> {
    state.save_client_route(payload)
}

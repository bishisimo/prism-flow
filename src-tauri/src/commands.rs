use uuid::Uuid;

use crate::diagnostics;
use crate::error::AppResult;
use crate::models::{
    AppSettings, BootstrapSnapshot, ChangeVaultMasterPasswordPayload, ClientModelMap, GatewayStatus,
    ModelDefinition, ModelProxy, ModelRegistry, PagedRequestLogs, ProjectProfile, Provider,
    ProviderTestResult, RequestLogDetailView, RequestLogEntry, ResolvedRoute, RouteContext,
    SelfCheckCommand, SelfCheckReport, SetVaultMasterPasswordPayload, UnlockVaultPayload,
    DisableVaultMasterPasswordPayload, UpsertModelDefinitionPayload, UpsertModelProxyPayload,
    UpsertProjectProfilePayload, ResolveRoutePreviewArgs, UpsertProviderPayload, UsageSummary,
    UsageSummaryQuery, VaultStatus, ClientSessionOverview,
};
use crate::state::SharedState;
use crate::store::SecretStore;
use crate::util;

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
pub fn get_debug_logs(state: tauri::State<'_, SharedState>) -> Vec<crate::debug_log::DebugLogEntry> {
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
    let provider_id = payload.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());

    let wrote_api_key = payload
        .api_key
        .as_ref()
        .map(|key| key.trim())
        .filter(|key| !key.is_empty())
        .is_some();

    if let Some(api_key) = payload.api_key.as_ref().filter(|k| !k.is_empty()) {
        let id = provider_id.clone();
        let key = api_key.trim().to_string();
        tauri::async_runtime::spawn_blocking(move || SecretStore::set_api_key(&id, &key))
            .await
            .map_err(|err| crate::error::AppError::Message(format!("保存 API Key 失败: {err}")))??;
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
            models: payload.models,
            capabilities: payload.capabilities.unwrap_or_default(),
            enabled: payload.enabled,
            has_api_key: false,
            proxy_url: payload.proxy_url,
            channel_kind: payload.channel_kind,
            allow_passthrough: payload.allow_passthrough,
            openai_upstream_api: None,
        };
        provider.has_api_key = has_stored_key;

        if let Some(index) = config.providers.iter().position(|p| p.id == provider_id) {
            config.providers[index] = provider.clone();
        } else {
            config.providers.push(provider.clone());
            if config.default_provider_id.is_none() {
                config.default_provider_id = Some(provider_id);
            }
        }

        crate::models::rebuild_model_routes(config);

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

    state.config.write(|config| {
        config.providers.retain(|p| p.id != id);
        if config.default_provider_id.as_deref() == Some(id.as_str()) {
            config.default_provider_id = config.providers.first().map(|p| p.id.clone());
        }
        crate::models::rebuild_model_routes(config);
        Ok(())
    })?;
    state.refresh_tray();
    Ok(())
}

#[tauri::command]
pub fn set_default_provider(
    state: tauri::State<'_, SharedState>,
    id: String,
) -> AppResult<()> {
    state.set_default_provider_id(&id)
}

#[tauri::command]
pub async fn test_provider(
    state: tauri::State<'_, SharedState>,
    id: String,
    api_key: Option<String>,
) -> AppResult<ProviderTestResult> {
    let provider = state.get_provider(&id)?;
    let api_key = match resolve_provider_api_key(&id, api_key, &state) {
        Ok(key) => key,
        Err(err) => return Ok(failed_provider_test(err.to_string())),
    };
    let outcome =
        diagnostics::probe_provider_upstream(&provider, &api_key, false, state.http_client_for_provider(&provider).as_ref()).await;
    if let Some((log, detail)) = outcome.log {
        state.append_log(log, detail);
    }
    Ok(outcome.result)
}

#[tauri::command]
pub async fn test_provider_draft(
    state: tauri::State<'_, SharedState>,
    payload: UpsertProviderPayload,
) -> AppResult<ProviderTestResult> {
    // 使用表单当前协议/地址探测，而不是已落盘配置（避免改协议未保存时仍测旧线缆）。
    let provider_id = payload
        .id
        .clone()
        .unwrap_or_else(|| "draft".into());
    let api_key = match resolve_provider_api_key(&provider_id, payload.api_key.clone(), &state) {
        Ok(key) => key,
        Err(err) => {
            // 新建草稿没有 Stronghold 密钥时，给出更明确的提示
            if payload.id.is_none() {
                return Ok(failed_provider_test(
                    "请填写 API Key 后再测试".into(),
                ));
            }
            return Ok(failed_provider_test(err.to_string()));
        }
    };

    let provider = Provider {
        id: provider_id,
        name: payload.name,
        protocol: payload.protocol,
        base_url: payload.base_url,
        models: payload.models,
        capabilities: payload.capabilities.unwrap_or_default(),
        enabled: payload.enabled,
        has_api_key: true,
        proxy_url: payload.proxy_url,
        channel_kind: payload.channel_kind,
        allow_passthrough: payload.allow_passthrough,
        openai_upstream_api: None,
    };

    let outcome =
        diagnostics::probe_provider_upstream(&provider, &api_key, true, state.http_client_for_provider(&provider).as_ref()).await;
    Ok(outcome.result)
}

/// 从上游同步模型到 Provider 库存，并重建公开 ModelRoute。
///
/// 默认同步入库但 `published=false`，避免中转站目录污染下游；已存在的模型保留原 published。
#[tauri::command]
pub async fn sync_provider_models(
    state: tauri::State<'_, SharedState>,
    id: String,
    publish_all: Option<bool>,
) -> AppResult<crate::models::SyncModelsResult> {
    let provider = state.get_provider(&id)?;
    let api_key = state.provider_api_key(&id)?;
    let http = state.http_client_for_provider(&provider);
    let ctx = crate::channel::ChannelCtx {
        provider: &provider,
        api_key: &api_key,
        http: http.as_ref(),
    };
    let remote = crate::channel::list_remote_models(&ctx).await?;
    let publish = publish_all.unwrap_or(false);

    let result = state.config.write(|config| {
        let provider_index = config
            .providers
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| crate::error::AppError::Message(format!("Provider 不存在: {id}")))?;

        let mut imported = 0usize;
        let mut model_ids = Vec::new();
        let mut new_aliases = Vec::new();

        for remote_model in &remote {
            model_ids.push(remote_model.id.clone());
            if config.providers[provider_index]
                .models
                .iter()
                .any(|m| m.registry_id == remote_model.id)
            {
                continue;
            }
            if config.model_registry.get(&remote_model.id).is_none() {
                config.model_registry.models.push(crate::models::ModelDefinition {
                    model_ref: remote_model.id.clone(),
                    name: remote_model.id.clone(),
                    group: None,
                    tags: vec![],
                    pricing: None,
                    max_context: None,
                    max_output: None,
                    supports_streaming: None,
                    supports_tools: None,
                    supports_vision: None,
                });
            }
            new_aliases.push(crate::models::ModelAlias {
                registry_id: remote_model.id.clone(),
                tier: None,
                is_customized: false,
                pricing: None,
                max_context: None,
                published: publish,
            });
            imported += 1;
        }

        config.providers[provider_index]
            .models
            .extend(new_aliases);
        let published = config.providers[provider_index]
            .models
            .iter()
            .filter(|m| m.published)
            .count();

        crate::models::rebuild_model_routes(config);

        Ok(crate::models::SyncModelsResult {
            ok: true,
            message: format!(
                "同步完成：上游 {} 个，新导入 {} 个，已发布 {} 个",
                remote.len(),
                imported,
                published
            ),
            imported,
            published,
            models: model_ids,
        })
    })?;

    Ok(result)
}

/// 按表单草稿拉取上游模型列表（不落盘）；用于新建时填入 Key 后预览/导入库存。
#[tauri::command]
pub async fn list_provider_remote_models_draft(
    state: tauri::State<'_, SharedState>,
    payload: UpsertProviderPayload,
) -> AppResult<Vec<crate::models::RemoteModel>> {
    let (provider, api_key) = draft_provider_with_key(payload, &state)?;
    let http = state.http_client_for_provider(&provider);
    let ctx = crate::channel::ChannelCtx {
        provider: &provider,
        api_key: &api_key,
        http: http.as_ref(),
    };
    crate::channel::list_remote_models(&ctx).await
}

/// 查询渠道余额（仅内置 Driver 支持时有值）。
#[tauri::command]
pub async fn get_provider_balance(
    state: tauri::State<'_, SharedState>,
    id: String,
) -> AppResult<Option<crate::models::BalanceInfo>> {
    let provider = state.get_provider(&id)?;
    if !crate::channel::supports_balance(provider.channel_kind.as_ref()) {
        return Ok(None);
    }
    let api_key = state.provider_api_key(&id)?;
    let http = state.http_client_for_provider(&provider);
    let ctx = crate::channel::ChannelCtx {
        provider: &provider,
        api_key: &api_key,
        http: http.as_ref(),
    };
    crate::channel::get_balance(&ctx).await
}

/// 按表单草稿查询余额（不落盘）。
#[tauri::command]
pub async fn get_provider_balance_draft(
    state: tauri::State<'_, SharedState>,
    payload: UpsertProviderPayload,
) -> AppResult<Option<crate::models::BalanceInfo>> {
    if !crate::channel::supports_balance(payload.channel_kind.as_ref()) {
        return Ok(None);
    }
    let (provider, api_key) = draft_provider_with_key(payload, &state)?;
    let http = state.http_client_for_provider(&provider);
    let ctx = crate::channel::ChannelCtx {
        provider: &provider,
        api_key: &api_key,
        http: http.as_ref(),
    };
    crate::channel::get_balance(&ctx).await
}

/// 是否支持余额查询。
#[tauri::command]
pub fn provider_supports_balance(
    state: tauri::State<'_, SharedState>,
    id: String,
) -> AppResult<bool> {
    let provider = state.get_provider(&id)?;
    Ok(crate::channel::supports_balance(provider.channel_kind.as_ref()))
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
        models: payload.models,
        capabilities: payload.capabilities.unwrap_or_default(),
        enabled: payload.enabled,
        has_api_key: true,
        proxy_url: payload.proxy_url,
        channel_kind: payload.channel_kind,
        allow_passthrough: payload.allow_passthrough,
        openai_upstream_api: None,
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
pub fn get_request_logs_grouped(
    state: tauri::State<'_, SharedState>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> PagedRequestLogs {
    let (data, total) = state.request_logs_by_conversation(limit.unwrap_or(50), offset.unwrap_or(0));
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
pub fn get_default_provider_id(state: tauri::State<'_, SharedState>) -> Option<String> {
    state.config.read(|c| c.default_provider_id.clone())
}

#[tauri::command]
pub fn list_project_profiles(state: tauri::State<'_, SharedState>) -> Vec<ProjectProfile> {
    state.list_project_profiles()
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
pub fn upsert_project_profile(
    state: tauri::State<'_, SharedState>,
    payload: UpsertProjectProfilePayload,
) -> AppResult<ProjectProfile> {
    state.upsert_project_profile(payload)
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
pub fn get_claude_code_integration_installed(
    state: tauri::State<'_, SharedState>,
) -> bool {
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
pub fn get_codex_integration_installed(
    state: tauri::State<'_, SharedState>,
) -> bool {
    state.codex_integration_installed()
}

#[tauri::command]
pub fn delete_project_profile(state: tauri::State<'_, SharedState>, id: String) -> AppResult<()> {
    state.delete_project_profile(&id)
}

#[tauri::command]
pub fn set_manual_profile(
    state: tauri::State<'_, SharedState>,
    id: Option<String>,
) -> AppResult<()> {
    state.set_manual_profile(id)
}

#[tauri::command]
pub fn get_manual_profile_id(state: tauri::State<'_, SharedState>) -> Option<String> {
    state.manual_profile_id()
}

#[tauri::command]
pub fn resolve_route_preview(
    state: tauri::State<'_, SharedState>,
    args: ResolveRoutePreviewArgs,
) -> AppResult<ResolvedRoute> {
    let profile = util::non_empty_option(&args.profile).map(String::from);
    let session_id = util::non_empty_option(&args.session_id).map(String::from);
    let workspace = util::non_empty_option(&args.workspace).map(String::from);
    let client = util::non_empty_option(&args.client).map(String::from);
    let model = util::non_empty_option(&args.model).map(String::from);

    if let (Some(session_id), Some(workspace)) = (&session_id, &workspace) {
        state.bind_session_dir(session_id, workspace);
    }

    let ctx = RouteContext {
        client,
        profile,
        workspace,
        session_id,
        thread_id: None,
    };
    let requested = model.unwrap_or_else(|| state.default_model());
    let (route, _provider) = state.resolve_route(&ctx, &requested)?;
    Ok(route)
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
pub fn get_usage_summary(
    state: tauri::State<'_, SharedState>,
    query: Option<UsageSummaryQuery>,
) -> UsageSummary {
    let query = query.unwrap_or_default();
    let mut summary = state.usage_summary(query);
    let providers = state.list_providers();
    for item in &mut summary.by_provider {
        if let Some(provider) = providers.iter().find(|p| p.id == item.key) {
            item.label = provider.name.clone();
        }
    }
    summary
}

#[tauri::command]
pub fn recalculate_costs(state: tauri::State<'_, SharedState>) -> AppResult<u64> {
    state.recalculate_costs()
}

#[tauri::command]
pub fn get_recalculate_preview(state: tauri::State<'_, SharedState>) -> AppResult<Vec<crate::models::CostRecalcPreviewItem>> {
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
pub fn list_client_session_overviews(
    state: tauri::State<'_, SharedState>,
    limit: Option<usize>,
) -> AppResult<Vec<ClientSessionOverview>> {
    state.list_client_session_overviews(limit.unwrap_or(100))
}

#[tauri::command]
pub fn get_model_registry(state: tauri::State<'_, SharedState>) -> ModelRegistry {
    state.model_registry()
}

#[tauri::command]
pub fn list_model_definitions(state: tauri::State<'_, SharedState>) -> Vec<ModelDefinition> {
    state.model_registry().models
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
    let name = if payload.name.trim().is_empty() {
        model_ref.clone()
    } else {
        payload.name.trim().to_string()
    };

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
        };

        if let Some(index) = config.model_registry.models.iter().position(|m| m.model_ref == model_ref) {
            config.model_registry.models[index] = def.clone();
        } else {
            config.model_registry.models.push(def.clone());
        }

        Ok(def)
    })
}

#[tauri::command]
pub fn delete_model_definition(
    state: tauri::State<'_, SharedState>,
    id: String,
) -> AppResult<()> {
    state.config.write(|config| {
        config.model_registry.models.retain(|m| m.model_ref != id);
        Ok(())
    })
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
pub fn run_log_archive_before(
    state: tauri::State<'_, SharedState>,
    before: String,
) -> usize {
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
    state.db_size_breakdown().map_err(|e: crate::error::AppError| e.to_string())
}

#[tauri::command]
pub fn compress_existing_details_batch(
    state: tauri::State<'_, SharedState>,
    batch_size: Option<usize>,
) -> Result<usize, String> {
    state.compress_batch(batch_size.unwrap_or(200)).map_err(|e: crate::error::AppError| e.to_string())
}

#[tauri::command]
pub fn compress_existing_details(
    state: tauri::State<'_, SharedState>,
) -> Result<usize, String> {
    state.compress_all_uncompressed().map_err(|e: crate::error::AppError| e.to_string())
}

#[tauri::command]
pub fn vacuum_db(
    state: tauri::State<'_, SharedState>,
) -> Result<(), String> {
    state.vacuum_db().map_err(|e: crate::error::AppError| e.to_string())
}

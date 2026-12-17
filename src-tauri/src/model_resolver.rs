//! 模型选路：客户端门面或请求名 → 注册表模型 → 上游绑定。

use crate::error::{AppError, AppResult};
use crate::models::{
    find_client_model_map, find_model_proxy, AppConfig, ClaudeModelTier, ModelDefinition,
    ModelUpstream, Provider, ProxyTarget,
};

/// 选路结果。
#[derive(Debug, Clone)]
pub struct ModelResolution {
    /// 命中的代理 ID；请求名直接命中注册表时等于 `model_ref`。
    pub proxy_id: String,
    /// 命中的客户端门面名（若有）。
    pub client_model: Option<String>,
    pub provider_id: String,
    pub upstream_model: String,
    pub candidates_considered: Vec<ProxyTarget>,
}

fn provider_usable(provider: &Provider) -> bool {
    provider.enabled && provider.has_api_key
}

fn provider_enabled(provider: &Provider) -> bool {
    provider.enabled
}

fn client_key(client: Option<&str>) -> Option<&str> {
    client.map(str::trim).filter(|s| !s.is_empty())
}

fn facade_lookup<'a>(
    config: &'a AppConfig,
    client: Option<&str>,
    requested: &str,
) -> Option<&'a crate::models::ClientModelEntry> {
    let client = client_key(client)?;
    let map = find_client_model_map(config, client)?;
    map.entries
        .iter()
        .find(|entry| entry.client_model == requested && entry.is_bound())
}

fn facade_default_entry<'a>(
    config: &'a AppConfig,
    client: Option<&str>,
) -> Option<&'a crate::models::ClientModelEntry> {
    let client = client_key(client)?;
    let map = find_client_model_map(config, client)?;
    map.entries
        .iter()
        .find(|entry| entry.is_default && entry.is_bound())
        .or_else(|| map.entries.iter().find(|entry| entry.is_bound()))
}

fn resolve_bound_entry(
    config: &AppConfig,
    entry: &crate::models::ClientModelEntry,
) -> AppResult<ModelResolution> {
    let client_model = Some(entry.client_model.clone());
    let model_ref = entry.model_ref.trim();
    if !model_ref.is_empty() {
        let def = config
            .model_registry
            .get(model_ref)
            .ok_or_else(|| AppError::Message(format!("绑定的模型 '{model_ref}' 不存在")))?;
        return pick_definition_binding(config, def, &def.model_ref, client_model, &[]);
    }
    pick_proxy(config, entry.proxy_id.trim(), client_model)
}

fn sorted_targets(proxy: &crate::models::ModelProxy) -> Vec<ProxyTarget> {
    let mut targets = proxy.targets.clone();
    targets.sort_by_key(|target| target.priority);
    targets
}

fn resolution_from_binding(
    def: &ModelDefinition,
    binding: &ModelUpstream,
    proxy_id: &str,
    client_model: &Option<String>,
    considered: &[ProxyTarget],
) -> ModelResolution {
    ModelResolution {
        proxy_id: proxy_id.to_string(),
        client_model: client_model.clone(),
        provider_id: binding.provider_id.clone(),
        upstream_model: binding.effective_model(def).to_string(),
        candidates_considered: considered.to_vec(),
    }
}

fn first_binding(
    config: &AppConfig,
    def: &ModelDefinition,
    bindings: &[ModelUpstream],
    proxy_id: &str,
    client_model: &Option<String>,
    considered: &[ProxyTarget],
    require_key: bool,
) -> Option<ModelResolution> {
    for binding in bindings {
        let Some(provider) = config
            .providers
            .iter()
            .find(|provider| provider.id == binding.provider_id)
        else {
            continue;
        };
        let usable = if require_key {
            provider_usable(provider)
        } else {
            provider_enabled(provider)
        };
        if !usable {
            continue;
        }
        return Some(resolution_from_binding(
            def,
            binding,
            proxy_id,
            client_model,
            considered,
        ));
    }
    None
}

fn pick_definition_binding(
    config: &AppConfig,
    def: &ModelDefinition,
    proxy_id: &str,
    client_model: Option<String>,
    considered: &[ProxyTarget],
) -> AppResult<ModelResolution> {
    let mut bindings = def.upstreams.clone();
    bindings.sort_by_key(|binding| binding.priority);
    if let Some(resolution) = first_binding(
        config,
        def,
        &bindings,
        proxy_id,
        &client_model,
        considered,
        true,
    ) {
        return Ok(resolution);
    }
    if let Some(resolution) = first_binding(
        config,
        def,
        &bindings,
        proxy_id,
        &client_model,
        considered,
        false,
    ) {
        return Ok(resolution);
    }
    if bindings.is_empty() {
        return Err(AppError::Message(format!(
            "模型 '{}' 没有配置上游绑定",
            def.model_ref
        )));
    }
    Err(AppError::Message(format!(
        "模型 '{}' 没有可用的上游渠道（需启用 Provider）",
        def.model_ref
    )))
}

fn pick_proxy(
    config: &AppConfig,
    proxy_id: &str,
    client_model: Option<String>,
) -> AppResult<ModelResolution> {
    let proxy = find_model_proxy(config, proxy_id)
        .ok_or_else(|| AppError::Message(format!("模型代理 '{proxy_id}' 不存在或未启用")))?;
    let targets = sorted_targets(proxy);
    if targets.is_empty() {
        return Err(AppError::Message(format!(
            "模型代理 '{proxy_id}' 没有指向模型"
        )));
    }

    let mut saw_definition = false;
    for target in &targets {
        let Some(def) = config.model_registry.get(&target.model_ref) else {
            continue;
        };
        saw_definition = true;
        if let Ok(resolution) =
            pick_definition_binding(config, def, proxy_id, client_model.clone(), &targets)
        {
            return Ok(resolution);
        }
    }

    if !saw_definition {
        return Err(AppError::Message(format!(
            "模型代理 '{proxy_id}' 指向的模型不存在"
        )));
    }
    Err(AppError::Message(format!(
        "模型代理 '{proxy_id}' 没有可用的上游渠道（需启用 Provider）"
    )))
}

fn resolve_passthrough(config: &AppConfig, model: &str) -> AppResult<ModelResolution> {
    let Some(provider_id) = config
        .settings
        .passthrough_provider_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    else {
        return Err(AppError::Message(format!(
            "未映射模型 '{model}'，且未设置透传渠道"
        )));
    };
    let provider = config
        .providers
        .iter()
        .find(|provider| provider.id == provider_id)
        .ok_or_else(|| AppError::Message(format!("透传渠道 '{provider_id}' 不存在")))?;
    if !provider_enabled(provider) {
        return Err(AppError::Message(format!(
            "透传渠道 '{provider_id}' 未启用"
        )));
    }
    Ok(ModelResolution {
        proxy_id: model.to_string(),
        client_model: None,
        provider_id: provider.id.clone(),
        upstream_model: model.to_string(),
        candidates_considered: Vec::new(),
    })
}

/// 按客户端门面、模型代理或注册表身份解析上游通道。
pub fn resolve_model_route(
    config: &AppConfig,
    client: Option<&str>,
    requested_model: &str,
) -> AppResult<ModelResolution> {
    let trimmed = requested_model.trim();
    let wire = crate::client_wire::client_wire(client);
    let base = wire.canonical_request_model(trimmed);

    if trimmed.is_empty() || trimmed == "unknown" {
        let entry = facade_default_entry(config, client)
            .ok_or_else(|| AppError::Message("未指定模型，且无默认模型".into()))?;
        return resolve_bound_entry(config, entry);
    }

    let entry = facade_lookup(config, client, trimmed).or_else(|| {
        if base == trimmed {
            None
        } else {
            facade_lookup(config, client, base)
        }
    });
    if let Some(entry) = entry {
        return resolve_bound_entry(config, entry);
    }

    if wire.anthropic_family_alias {
        if let Some(tier) = ClaudeModelTier::from_claude_model_name(base) {
            if let Some(discovery) = tier.discovery_id() {
                if let Some(entry) = facade_lookup(config, client, discovery) {
                    return resolve_bound_entry(config, entry);
                }
            }
        }
    }

    if find_model_proxy(config, base).is_some() {
        return pick_proxy(config, base, None);
    }
    if let Some(def) = config.model_registry.find_by_ref_or_name(base) {
        return pick_definition_binding(config, def, &def.model_ref, None, &[]);
    }

    // 只有门面和模型目录都没有目标时，才使用显式配置的透传渠道。
    resolve_passthrough(config, base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ClientModelEntry, ClientModelMap, ModelDefinition, ModelLifecycle, ModelProxy,
        ModelRegistry, ModelUpstream, ProviderCapabilities, ProviderProtocol, ProxyTarget,
    };

    fn sample_config() -> AppConfig {
        AppConfig {
            version: 2,
            model_registry: ModelRegistry {
                models: vec![ModelDefinition {
                    upstreams: vec![ModelUpstream {
                        provider_id: "p1".into(),
                        upstream_model: None,
                        priority: 0,
                        pricing: None,
                    }],
                    ..ModelDefinition::bare("deepseek-chat", "deepseek-chat")
                }],
            },
            providers: vec![Provider {
                id: "p1".into(),
                name: "P1".into(),
                protocol: ProviderProtocol::OpenAiCompatible,
                base_url: "https://example.com/v1".into(),
                capabilities: ProviderCapabilities::default(),
                enabled: true,
                has_api_key: true,
                proxy_url: None,
                channel_kind: None,
                request_headers: vec![],
            }],
            model_proxies: vec![ModelProxy {
                id: "deepseek-pro".into(),
                display_name: "DeepSeek Pro".into(),
                enabled: true,
                targets: vec![ProxyTarget {
                    model_ref: "deepseek-chat".into(),
                    priority: 0,
                }],
            }],
            client_model_maps: vec![
                ClientModelMap {
                    client: "codex".into(),
                    entries: vec![ClientModelEntry {
                        client_model: "gpt-5".into(),
                        model_ref: String::new(),
                        proxy_id: "deepseek-pro".into(),
                        published: true,
                        is_default: true,
                    }],
                },
                ClientModelMap {
                    client: "claude-code".into(),
                    entries: vec![ClientModelEntry {
                        client_model: "claude-sonnet".into(),
                        model_ref: String::new(),
                        proxy_id: "deepseek-pro".into(),
                        published: true,
                        is_default: true,
                    }],
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn facade_maps_codex_gpt5_to_proxy() {
        let config = sample_config();
        let resolution = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap();
        assert_eq!(resolution.proxy_id, "deepseek-pro");
        assert_eq!(resolution.client_model.as_deref(), Some("gpt-5"));
        assert_eq!(resolution.upstream_model, "deepseek-chat");
    }

    #[test]
    fn facade_model_ref_binds_without_proxy() {
        let mut config = sample_config();
        let entry = &mut config.client_model_maps[0].entries[0];
        entry.proxy_id.clear();
        entry.model_ref = "deepseek-chat".into();
        let resolution = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap();
        assert_eq!(resolution.upstream_model, "deepseek-chat");
        assert_eq!(resolution.client_model.as_deref(), Some("gpt-5"));
    }

    #[test]
    fn facade_maps_claude_sonnet() {
        let config = sample_config();
        let resolution =
            resolve_model_route(&config, Some("claude-code"), "claude-sonnet").unwrap();
        assert_eq!(resolution.proxy_id, "deepseek-pro");
        assert_eq!(resolution.upstream_model, "deepseek-chat");
    }

    #[test]
    fn client_mapping_precedes_model_registry_and_aliases_stay_client_scoped() {
        let config = sample_config();
        let registry_model =
            resolve_model_route(&config, Some("third-party"), "deepseek-chat").unwrap();
        assert_eq!(registry_model.provider_id, "p1");
        assert_eq!(registry_model.upstream_model, "deepseek-chat");
        assert!(registry_model.client_model.is_none());

        assert!(resolve_model_route(&config, Some("claude-code"), "gpt-5").is_err());
        assert!(resolve_model_route(&config, Some("codex"), "claude-sonnet").is_err());

        let mut direct_config = config;
        direct_config.settings.passthrough_provider_id = Some("p1".into());
        let selected = resolve_model_route(&direct_config, Some("third-party"), "raw-id").unwrap();
        assert_eq!(selected.provider_id, "p1");
        assert_eq!(selected.upstream_model, "raw-id");
    }

    #[test]
    fn empty_model_uses_client_default() {
        let config = sample_config();
        let resolution = resolve_model_route(&config, Some("codex"), "").unwrap();
        assert_eq!(resolution.proxy_id, "deepseek-pro");
    }

    #[test]
    fn unknown_model_requires_explicit_passthrough_channel() {
        let config = sample_config();
        let err = resolve_model_route(&config, Some("codex"), "no-such-model").unwrap_err();
        assert!(err.to_string().contains("未设置透传渠道"));
    }

    #[test]
    fn passthrough_when_enabled() {
        let mut config = sample_config();
        config.settings.passthrough_provider_id = Some("p1".into());
        let resolution = resolve_model_route(&config, Some("codex"), "raw-upstream").unwrap();
        assert_eq!(resolution.upstream_model, "raw-upstream");
        assert_eq!(resolution.provider_id, "p1");
    }

    #[test]
    fn unbound_facade_name_requires_model_binding_or_passthrough() {
        let mut config = sample_config();
        config.client_model_maps[0].entries[0].proxy_id.clear();
        let err = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap_err();
        assert!(err.to_string().contains("未设置透传渠道"));
    }

    #[test]
    fn bound_facade_still_maps_after_unbound_siblings() {
        let mut config = sample_config();
        config.client_model_maps[0].entries.push(ClientModelEntry {
            client_model: "gpt-5-mini".into(),
            model_ref: String::new(),
            proxy_id: String::new(),
            published: true,
            is_default: false,
        });
        let resolution = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap();
        assert_eq!(resolution.proxy_id, "deepseek-pro");
        assert_eq!(resolution.upstream_model, "deepseek-chat");
    }

    #[test]
    fn empty_model_unbound_default_does_not_use_empty_proxy() {
        let mut config = sample_config();
        config.client_model_maps[0].entries[0].proxy_id.clear();
        let err = resolve_model_route(&config, Some("codex"), "").unwrap_err();
        assert!(err.to_string().contains("未指定模型"));
    }

    #[test]
    fn mapped_proxy_without_key_hint_still_resolves() {
        let mut config = sample_config();
        config.providers[0].has_api_key = false;
        let resolution = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap();
        assert_eq!(resolution.proxy_id, "deepseek-pro");
        assert_eq!(resolution.upstream_model, "deepseek-chat");
        assert_eq!(resolution.provider_id, "p1");
    }

    #[test]
    fn one_m_suffix_resolves_to_facade_without_forwarding_suffix() {
        let config = sample_config();
        let resolution =
            resolve_model_route(&config, Some("claude-code"), "claude-sonnet[1m]").unwrap();
        assert_eq!(resolution.proxy_id, "deepseek-pro");
        assert_eq!(resolution.upstream_model, "deepseek-chat");
        assert_eq!(resolution.client_model.as_deref(), Some("claude-sonnet"));
    }

    #[test]
    fn one_m_suffix_is_case_insensitive_and_stripped_on_passthrough() {
        let mut config = sample_config();
        config.settings.passthrough_provider_id = Some("p1".into());
        let resolution =
            resolve_model_route(&config, Some("claude-code"), "raw-upstream[1M]").unwrap();
        assert_eq!(resolution.upstream_model, "raw-upstream");
    }

    #[test]
    fn default_tier_suffix_still_maps() {
        let mut config = sample_config();
        config.client_model_maps[1].entries.push(ClientModelEntry {
            client_model: "claude".into(),
            model_ref: String::new(),
            proxy_id: "deepseek-pro".into(),
            published: true,
            is_default: false,
        });
        let resolution = resolve_model_route(&config, Some("claude-code"), "claude[1m]").unwrap();
        assert_eq!(resolution.proxy_id, "deepseek-pro");
        assert_eq!(resolution.upstream_model, "deepseek-chat");
    }

    #[test]
    fn outdated_model_still_routes() {
        let mut config = sample_config();
        config.model_registry.models[0].lifecycle = ModelLifecycle::Outdated;
        let resolution = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap();
        assert_eq!(resolution.upstream_model, "deepseek-chat");
    }
}

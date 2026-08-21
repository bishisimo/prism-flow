//! 模型代理选路：客户端门面 → ModelProxy → 上游 Provider + upstream model。

use crate::error::{AppError, AppResult};
use crate::models::{
    find_client_model_map, find_model_proxy, AppConfig, ClaudeModelTier, Provider, RouteCandidate,
};

/// 选路结果。
#[derive(Debug, Clone)]
pub struct ModelResolution {
    /// 核心代理 ID（或透传时的请求名）。
    pub proxy_id: String,
    /// 命中的客户端门面名（若有）。
    pub client_model: Option<String>,
    /// 兼容旧字段：等同 proxy_id。
    pub public_id: String,
    pub provider_id: String,
    pub upstream_model: String,
    pub candidates_considered: Vec<RouteCandidate>,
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

fn entry_bound(entry: &crate::models::ClientModelEntry) -> bool {
    !entry.proxy_id.trim().is_empty()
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
        .find(|e| e.client_model == requested && entry_bound(e))
}

fn facade_default_proxy(config: &AppConfig, client: Option<&str>) -> Option<String> {
    let client = client_key(client)?;
    let map = find_client_model_map(config, client)?;
    if let Some(entry) = map.entries.iter().find(|e| e.is_default && entry_bound(e)) {
        return Some(entry.proxy_id.clone());
    }
    map.entries
        .iter()
        .find(|e| entry_bound(e))
        .map(|e| e.proxy_id.clone())
}

/// 将请求模型名解析为代理 ID，并记录是否命中门面。
fn resolve_proxy_id(
    config: &AppConfig,
    client: Option<&str>,
    requested_model: &str,
) -> AppResult<(String, Option<String>)> {
    let trimmed = requested_model.trim();

    if trimmed.is_empty() || trimmed == "unknown" {
        let proxy_id = facade_default_proxy(config, client)
            .ok_or_else(|| AppError::Message("未指定模型，且无默认模型代理".into()))?;
        return Ok((proxy_id, None));
    }

    // 1. 当前客户端门面精确命中（无跨客户端 fallback）
    if let Some(entry) = facade_lookup(config, client, trimmed) {
        return Ok((entry.proxy_id.clone(), Some(entry.client_model.clone())));
    }

    // 2. 已是代理 ID
    if find_model_proxy(config, trimmed).is_some() {
        return Ok((trimmed.to_string(), None));
    }

    // 3. 兼容：Claude tier / 注册表名 → 再试门面或代理
    if let Some(tier) = ClaudeModelTier::from_claude_model_name(trimmed) {
        let discovery = tier.discovery_id();
        if let Some(entry) = facade_lookup(config, client, discovery) {
            return Ok((entry.proxy_id.clone(), Some(entry.client_model.clone())));
        }
        if find_model_proxy(config, discovery).is_some() {
            return Ok((discovery.to_string(), None));
        }
    }
    if let Some(def) = config
        .model_registry
        .get(trimmed)
        .or_else(|| config.model_registry.find_by_name(trimmed))
    {
        if find_model_proxy(config, &def.model_ref).is_some() {
            return Ok((def.model_ref.clone(), None));
        }
    }

    // 4. 透传标记：返回特殊 proxy_id 前缀由调用方处理
    Ok((format!("__passthrough__:{trimmed}"), None))
}

fn pick_candidate(
    config: &AppConfig,
    proxy_id: &str,
    client_model: Option<String>,
) -> AppResult<ModelResolution> {
    let proxy = find_model_proxy(config, proxy_id)
        .ok_or_else(|| AppError::Message(format!("模型代理 '{proxy_id}' 不存在或未启用")))?;

    let mut candidates = proxy.candidates.clone();
    candidates.sort_by_key(|c| c.priority);

    if let Some(resolution) =
        first_usable_candidate(config, proxy_id, &candidates, &client_model, true)
    {
        return Ok(resolution);
    }
    if let Some(resolution) =
        first_usable_candidate(config, proxy_id, &candidates, &client_model, false)
    {
        return Ok(resolution);
    }

    if candidates.is_empty() {
        return Err(AppError::Message(format!(
            "模型代理 '{proxy_id}' 没有配置上游候选"
        )));
    }
    Err(AppError::Message(format!(
        "模型代理 '{proxy_id}' 没有可用的上游渠道（需启用 Provider）"
    )))
}

fn first_usable_candidate(
    config: &AppConfig,
    proxy_id: &str,
    candidates: &[RouteCandidate],
    client_model: &Option<String>,
    require_key: bool,
) -> Option<ModelResolution> {
    for candidate in candidates {
        let Some(provider) = config
            .providers
            .iter()
            .find(|p| p.id == candidate.provider_id)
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
        return Some(ModelResolution {
            proxy_id: proxy_id.to_string(),
            client_model: client_model.clone(),
            public_id: proxy_id.to_string(),
            provider_id: candidate.provider_id.clone(),
            upstream_model: candidate.upstream_model.clone(),
            candidates_considered: candidates.to_vec(),
        });
    }
    None
}

fn passthrough_resolution(provider: &Provider, model: &str, upstream: &str) -> ModelResolution {
    ModelResolution {
        proxy_id: model.to_string(),
        client_model: None,
        public_id: model.to_string(),
        provider_id: provider.id.clone(),
        upstream_model: upstream.to_string(),
        candidates_considered: vec![RouteCandidate {
            provider_id: provider.id.clone(),
            upstream_model: upstream.to_string(),
            priority: 0,
        }],
    }
}

fn resolve_passthrough(config: &AppConfig, model: &str) -> AppResult<ModelResolution> {
    let keyed: Vec<&Provider> = config
        .providers
        .iter()
        .filter(|p| provider_usable(p))
        .collect();
    let enabled: Vec<&Provider> = if keyed.is_empty() {
        config
            .providers
            .iter()
            .filter(|p| provider_enabled(p))
            .collect()
    } else {
        keyed
    };

    for provider in &enabled {
        if let Some(alias) = provider.models.iter().find(|alias| {
            alias.registry_id == model || alias.matches_name(model, &config.model_registry)
        }) {
            return Ok(passthrough_resolution(
                provider,
                model,
                alias.effective_upstream_id(&config.model_registry),
            ));
        }
    }

    let provider = enabled
        .iter()
        .copied()
        .find(|p| p.allow_passthrough)
        .or_else(|| {
            config
                .default_provider_id
                .as_deref()
                .and_then(|id| enabled.iter().copied().find(|p| p.id == id))
        })
        .or_else(|| enabled.first().copied());

    let Some(provider) = provider else {
        return Err(AppError::Message(format!(
            "未映射模型 '{model}'，且没有可用渠道可透传"
        )));
    };

    Ok(passthrough_resolution(provider, model, model))
}

/// 按客户端门面 + 模型代理解析上游通道。
pub fn resolve_model_route(
    config: &AppConfig,
    client: Option<&str>,
    requested_model: &str,
) -> AppResult<ModelResolution> {
    let (proxy_id, client_model) = resolve_proxy_id(config, client, requested_model)?;

    if let Some(raw) = proxy_id.strip_prefix("__passthrough__:") {
        return resolve_passthrough(config, raw);
    }
    if proxy_id.trim().is_empty() {
        return resolve_passthrough(config, requested_model.trim());
    }

    pick_candidate(config, &proxy_id, client_model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ClientModelEntry, ClientModelMap, ModelAlias, ModelDefinition, ModelProxy, ModelRegistry,
        ProviderCapabilities, ProviderProtocol, RouteCandidate,
    };

    fn sample_config() -> AppConfig {
        AppConfig {
            version: 2,
            model_registry: ModelRegistry {
                models: vec![ModelDefinition {
                    model_ref: "deepseek-chat".into(),
                    name: "deepseek-chat".into(),
                    group: None,
                    tags: vec![],
                    pricing: None,
                    max_context: None,
                    max_output: None,
                    supports_streaming: None,
                    supports_tools: None,
                    supports_vision: None,
                }],
            },
            providers: vec![Provider {
                id: "p1".into(),
                name: "P1".into(),
                protocol: ProviderProtocol::OpenAiCompatible,
                base_url: "https://example.com/v1".into(),
                models: vec![ModelAlias {
                    registry_id: "deepseek-chat".into(),
                    tier: None,
                    is_customized: false,
                    pricing: None,
                    max_context: None,
                    published: true,
                }],
                capabilities: ProviderCapabilities::default(),
                enabled: true,
                has_api_key: true,
                proxy_url: None,
                channel_kind: None,
                allow_passthrough: false,
                openai_upstream_api: None,
            }],
            model_proxies: vec![ModelProxy {
                id: "deepseek-pro".into(),
                display_name: "DeepSeek Pro".into(),
                enabled: true,
                candidates: vec![RouteCandidate {
                    provider_id: "p1".into(),
                    upstream_model: "deepseek-chat".into(),
                    priority: 0,
                }],
            }],
            client_model_maps: vec![
                ClientModelMap {
                    client: "codex".into(),
                    entries: vec![ClientModelEntry {
                        client_model: "gpt-5".into(),
                        proxy_id: "deepseek-pro".into(),
                        published: true,
                        is_default: true,
                    }],
                },
                ClientModelMap {
                    client: "claude-code".into(),
                    entries: vec![ClientModelEntry {
                        client_model: "claude-sonnet".into(),
                        proxy_id: "deepseek-pro".into(),
                        published: true,
                        is_default: true,
                    }],
                },
            ],
            default_provider_id: Some("p1".into()),
            ..Default::default()
        }
    }

    #[test]
    fn facade_maps_codex_gpt5_to_proxy() {
        let config = sample_config();
        let r = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap();
        assert_eq!(r.proxy_id, "deepseek-pro");
        assert_eq!(r.client_model.as_deref(), Some("gpt-5"));
        assert_eq!(r.upstream_model, "deepseek-chat");
    }

    #[test]
    fn facade_maps_claude_sonnet() {
        let config = sample_config();
        let r = resolve_model_route(&config, Some("claude-code"), "claude-sonnet").unwrap();
        assert_eq!(r.proxy_id, "deepseek-pro");
        assert_eq!(r.upstream_model, "deepseek-chat");
    }

    #[test]
    fn proxy_id_direct_hit() {
        let config = sample_config();
        let r = resolve_model_route(&config, Some("codex"), "deepseek-pro").unwrap();
        assert_eq!(r.proxy_id, "deepseek-pro");
        assert_eq!(r.upstream_model, "deepseek-chat");
    }

    #[test]
    fn empty_model_uses_client_default() {
        let config = sample_config();
        let r = resolve_model_route(&config, Some("codex"), "").unwrap();
        assert_eq!(r.proxy_id, "deepseek-pro");
    }

    #[test]
    fn unknown_model_passthroughs_to_usable_provider() {
        let config = sample_config();
        let r = resolve_model_route(&config, Some("codex"), "no-such-model").unwrap();
        assert_eq!(r.upstream_model, "no-such-model");
        assert_eq!(r.provider_id, "p1");
    }

    #[test]
    fn passthrough_when_enabled() {
        let mut config = sample_config();
        config.providers[0].allow_passthrough = true;
        let r = resolve_model_route(&config, Some("codex"), "raw-upstream").unwrap();
        assert_eq!(r.upstream_model, "raw-upstream");
        assert_eq!(r.provider_id, "p1");
    }

    #[test]
    fn unbound_facade_passthroughs_instead_of_blocking() {
        let mut config = sample_config();
        config.client_model_maps[0].entries[0].proxy_id.clear();
        let r = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap();
        assert_eq!(r.upstream_model, "gpt-5");
        assert_eq!(r.provider_id, "p1");
    }

    #[test]
    fn bound_facade_still_maps_after_unbound_siblings() {
        let mut config = sample_config();
        config.client_model_maps[0].entries.push(ClientModelEntry {
            client_model: "gpt-5-mini".into(),
            proxy_id: String::new(),
            published: true,
            is_default: false,
        });
        let r = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap();
        assert_eq!(r.proxy_id, "deepseek-pro");
        assert_eq!(r.upstream_model, "deepseek-chat");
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
        let r = resolve_model_route(&config, Some("codex"), "gpt-5").unwrap();
        assert_eq!(r.proxy_id, "deepseek-pro");
        assert_eq!(r.upstream_model, "deepseek-chat");
        assert_eq!(r.provider_id, "p1");
    }
}

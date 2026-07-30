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
    map.entries.iter().find(|e| e.client_model == requested)
}

fn facade_default_proxy(config: &AppConfig, client: Option<&str>) -> Option<String> {
    if let Some(client) = client_key(client) {
        if let Some(map) = find_client_model_map(config, client) {
            if let Some(entry) = map.entries.iter().find(|e| e.is_default) {
                return Some(entry.proxy_id.clone());
            }
            if let Some(entry) = map.entries.first() {
                return Some(entry.proxy_id.clone());
            }
        }
    }
    config
        .model_proxies
        .iter()
        .find(|p| p.enabled)
        .map(|p| p.id.clone())
}

/// 将请求模型名解析为代理 ID，并记录是否命中门面。
fn resolve_proxy_id(
    config: &AppConfig,
    client: Option<&str>,
    requested_model: &str,
) -> AppResult<(String, Option<String>)> {
    let trimmed = requested_model.trim();

    if trimmed.is_empty() || trimmed == "unknown" {
        let proxy_id = facade_default_proxy(config, client).ok_or_else(|| {
            AppError::Message("未指定模型，且无默认模型代理".into())
        })?;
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
    let proxy = find_model_proxy(config, proxy_id).ok_or_else(|| {
        AppError::Message(format!("模型代理 '{proxy_id}' 不存在或未启用"))
    })?;

    let mut candidates = proxy.candidates.clone();
    candidates.sort_by_key(|c| c.priority);
    let considered = candidates.clone();

    for candidate in &candidates {
        let Some(provider) = config.providers.iter().find(|p| p.id == candidate.provider_id)
        else {
            continue;
        };
        if !provider_usable(provider) {
            continue;
        }
        return Ok(ModelResolution {
            proxy_id: proxy_id.to_string(),
            client_model,
            public_id: proxy_id.to_string(),
            provider_id: candidate.provider_id.clone(),
            upstream_model: candidate.upstream_model.clone(),
            candidates_considered: considered,
        });
    }

    Err(AppError::Message(format!(
        "模型代理 '{proxy_id}' 没有可用的上游渠道（需启用且已配置 API Key）"
    )))
}

fn resolve_passthrough(config: &AppConfig, model: &str) -> AppResult<ModelResolution> {
    let providers: Vec<&Provider> = config
        .providers
        .iter()
        .filter(|p| p.allow_passthrough && provider_usable(p))
        .collect();

    let Some(provider) = providers.first() else {
        return Err(AppError::Message(format!(
            "未登记模型代理 '{model}'，且没有开启透传的可用渠道"
        )));
    };

    Ok(ModelResolution {
        proxy_id: model.to_string(),
        client_model: None,
        public_id: model.to_string(),
        provider_id: provider.id.clone(),
        upstream_model: model.to_string(),
        candidates_considered: vec![RouteCandidate {
            provider_id: provider.id.clone(),
            upstream_model: model.to_string(),
            priority: 0,
        }],
    })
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
    fn unknown_without_passthrough_errors() {
        let config = sample_config();
        let err = resolve_model_route(&config, Some("codex"), "no-such-model").unwrap_err();
        assert!(err.to_string().contains("透传") || err.to_string().contains("未登记"));
    }

    #[test]
    fn passthrough_when_enabled() {
        let mut config = sample_config();
        config.providers[0].allow_passthrough = true;
        let r = resolve_model_route(&config, Some("codex"), "raw-upstream").unwrap();
        assert_eq!(r.upstream_model, "raw-upstream");
        assert_eq!(r.provider_id, "p1");
    }
}

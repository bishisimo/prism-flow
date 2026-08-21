use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::models::{AppConfig, ClaudeModelTier, ModelRegistry, Provider};

const TIER_DISCOVERY: [(ClaudeModelTier, &str); 4] = [
    (ClaudeModelTier::Default, "Claude 主模型"),
    (ClaudeModelTier::Opus, "Claude Opus"),
    (ClaudeModelTier::Sonnet, "Claude Sonnet"),
    (ClaudeModelTier::Haiku, "Claude Haiku"),
];

/// OpenAI 风格的模型列表（Codex / OpenAI 客户端）：按公开 ID 去重，不暴露 provider_id。
pub fn openai_model_list(providers: &[Provider], registry: &ModelRegistry) -> Value {
    let mut seen = HashSet::new();
    let mut data = Vec::new();

    for provider in providers.iter().filter(|p| p.enabled) {
        for alias in provider.models.iter().filter(|a| a.published) {
            let public_id = alias.registry_id.clone();
            if !seen.insert(public_id.clone()) {
                continue;
            }
            let upstream_id = alias.effective_upstream_id(registry);
            let max_context = alias.resolve_max_context(provider, registry);
            let names = alias.matchable_names(registry);
            data.push(json!({
                "id": public_id,
                "object": "model",
                "owned_by": "prism-flow",
                "aliases": names,
                "tier": alias.tier,
                "max_context": max_context,
                "upstream_hint": upstream_id,
            }));
        }
    }

    json!({ "object": "list", "data": data })
}

fn max_context_for_proxy(config: &AppConfig, proxy_id: &str) -> u32 {
    config
        .model_proxies
        .iter()
        .find(|p| p.id == proxy_id)
        .and_then(|p| p.candidates.first())
        .and_then(|c| {
            config
                .providers
                .iter()
                .find(|p| p.id == c.provider_id)
                .map(|p| p.capabilities.max_context)
        })
        .unwrap_or(128_000)
}

/// 基于 Codex 客户端门面映射生成 OpenAI `/v1/models` 列表。
///
/// 条目为门面中已发布、且 `proxy_id` 指向启用代理的请求模型名（如 gpt-5）。
pub fn openai_model_list_from_config(config: &AppConfig) -> Value {
    let mut data = Vec::new();
    let mut seen = HashSet::new();

    for client in ["codex"] {
        let Some(map) = config.client_model_maps.iter().find(|m| m.client == client) else {
            continue;
        };
        for entry in map.entries.iter().filter(|e| e.published) {
            if entry.proxy_id.trim().is_empty() {
                continue;
            }
            if !seen.insert(entry.client_model.clone()) {
                continue;
            }
            if !config
                .model_proxies
                .iter()
                .any(|p| p.id == entry.proxy_id && p.enabled)
            {
                continue;
            }
            data.push(json!({
                "id": entry.client_model,
                "object": "model",
                "owned_by": "prism-flow",
                "proxy_id": entry.proxy_id,
                "max_context": max_context_for_proxy(config, &entry.proxy_id),
            }));
        }
    }

    json!({ "object": "list", "data": data })
}

/// Claude Code Gateway 模型发现：只列出已绑定的 claude-code 门面，不回退到库存。
pub fn anthropic_discovery_model_list_from_config(config: &AppConfig) -> Value {
    let mut seen = HashSet::new();
    let mut data = Vec::new();

    if let Some(map) = config
        .client_model_maps
        .iter()
        .find(|m| m.client == "claude-code")
    {
        for entry in map.entries.iter().filter(|e| e.published) {
            if entry.proxy_id.trim().is_empty() {
                continue;
            }
            if !seen.insert(entry.client_model.clone()) {
                continue;
            }
            if !config
                .model_proxies
                .iter()
                .any(|p| p.id == entry.proxy_id && p.enabled)
            {
                continue;
            }
            let display = TIER_DISCOVERY
                .iter()
                .find(|(tier, _)| tier.discovery_id() == entry.client_model)
                .map(|(_, label)| (*label).to_string())
                .unwrap_or_else(|| entry.client_model.clone());
            data.push(json!({
                "id": entry.client_model,
                "object": "model",
                "display_name": display,
                "owned_by": "prism-flow",
                "proxy_id": entry.proxy_id,
            }));
        }
    }

    json!({ "object": "list", "data": data })
}

/// Claude Code Gateway 模型发现：ID 须以 `claude` 或 `anthropic` 开头。
pub fn anthropic_discovery_model_list(providers: &[Provider], _registry: &ModelRegistry) -> Value {
    let mut seen = HashSet::new();
    let mut data = Vec::new();
    let mut tier_labels: HashMap<String, String> = HashMap::new();

    for provider in providers.iter().filter(|p| p.enabled) {
        for (tier, label) in TIER_DISCOVERY {
            let configured = provider
                .models
                .iter()
                .any(|m| m.published && m.tier.as_ref() == Some(&tier));
            if !configured {
                continue;
            }
            let discovery_id = tier.discovery_id();
            if seen.insert(discovery_id.to_string()) {
                tier_labels.insert(discovery_id.to_string(), (*label).to_string());
                data.push(json!({
                    "id": discovery_id,
                    "object": "model",
                    "display_name": label,
                    "owned_by": "prism-flow",
                }));
            }
        }
    }

    let _ = tier_labels;
    json!({ "object": "list", "data": data })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ModelAlias, ModelDefinition, ModelRegistry, ProviderCapabilities, ProviderProtocol,
    };

    fn make_alias(registry_id: &str, tier: Option<ClaudeModelTier>) -> ModelAlias {
        ModelAlias {
            registry_id: registry_id.into(),
            tier,
            is_customized: false,
            pricing: None,
            max_context: None,
            published: true,
        }
    }

    fn sample_registry() -> ModelRegistry {
        ModelRegistry {
            models: vec![
                ModelDefinition {
                    model_ref: "gpt-4o".into(),
                    name: "gpt-4o".into(),
                    group: None,
                    tags: vec![],
                    pricing: None,
                    max_context: None,
                    max_output: None,
                    supports_streaming: None,
                    supports_tools: None,
                    supports_vision: None,
                },
                ModelDefinition {
                    model_ref: "gpt-4.1".into(),
                    name: "gpt-4.1".into(),
                    group: None,
                    tags: vec![],
                    pricing: None,
                    max_context: None,
                    max_output: None,
                    supports_streaming: None,
                    supports_tools: None,
                    supports_vision: None,
                },
            ],
        }
    }

    #[test]
    fn openai_list_dedupes_same_public_id() {
        let registry = sample_registry();
        let providers = vec![
            Provider {
                id: "a".into(),
                name: "A".into(),
                protocol: ProviderProtocol::OpenAiCompatible,
                base_url: "https://a.example/v1".into(),
                models: vec![make_alias("gpt-4o", None)],
                capabilities: ProviderCapabilities::default(),
                enabled: true,
                has_api_key: true,
                proxy_url: None,
                channel_kind: None,
                allow_passthrough: false,
                openai_upstream_api: None,
            },
            Provider {
                id: "b".into(),
                name: "B".into(),
                protocol: ProviderProtocol::OpenAiCompatible,
                base_url: "https://b.example/v1".into(),
                models: vec![make_alias("gpt-4o", None)],
                capabilities: ProviderCapabilities::default(),
                enabled: true,
                has_api_key: true,
                proxy_url: None,
                channel_kind: None,
                allow_passthrough: false,
                openai_upstream_api: None,
            },
        ];
        let list = openai_model_list(&providers, &registry);
        let data = list.get("data").and_then(|v| v.as_array()).unwrap();
        assert_eq!(data.len(), 1);
    }

    #[test]
    fn codex_list_only_exposes_bound_facade_models() {
        use crate::models::{
            AppConfig, ClientModelEntry, ClientModelMap, ModelProxy, RouteCandidate,
        };

        let config = AppConfig {
            model_proxies: vec![
                ModelProxy {
                    id: "deepseek-chat".into(),
                    display_name: "DeepSeek".into(),
                    enabled: true,
                    candidates: vec![RouteCandidate {
                        provider_id: "ds".into(),
                        upstream_model: "deepseek-chat".into(),
                        priority: 0,
                    }],
                },
                ModelProxy {
                    id: "gpt-5".into(),
                    display_name: "GPT-5 proxy".into(),
                    enabled: true,
                    candidates: vec![RouteCandidate {
                        provider_id: "ds".into(),
                        upstream_model: "deepseek-chat".into(),
                        priority: 0,
                    }],
                },
            ],
            client_model_maps: vec![ClientModelMap {
                client: "codex".into(),
                entries: vec![
                    ClientModelEntry {
                        client_model: "gpt-5".into(),
                        proxy_id: "gpt-5".into(),
                        published: true,
                        is_default: true,
                    },
                    ClientModelEntry {
                        client_model: "gpt-5-mini".into(),
                        proxy_id: "".into(),
                        published: true,
                        is_default: false,
                    },
                ],
            }],
            providers: vec![Provider {
                id: "ds".into(),
                name: "DS".into(),
                protocol: ProviderProtocol::OpenAiCompatible,
                base_url: "https://api.deepseek.com".into(),
                models: vec![make_alias("deepseek-chat", None)],
                capabilities: ProviderCapabilities::default(),
                enabled: true,
                has_api_key: true,
                proxy_url: None,
                channel_kind: None,
                allow_passthrough: false,
                openai_upstream_api: None,
            }],
            ..AppConfig::default()
        };

        let list = openai_model_list_from_config(&config);
        let data = list.get("data").and_then(|v| v.as_array()).unwrap();
        let ids: Vec<&str> = data
            .iter()
            .filter_map(|m| m.get("id").and_then(|v| v.as_str()))
            .collect();
        assert_eq!(ids, vec!["gpt-5"]);
        assert!(!ids.contains(&"deepseek-chat"));
    }

    #[test]
    fn codex_list_does_not_fallback_to_all_proxies_or_inventory() {
        use crate::models::AppConfig;

        let config = AppConfig {
            model_proxies: vec![crate::models::ModelProxy {
                id: "deepseek-chat".into(),
                display_name: "DeepSeek".into(),
                enabled: true,
                candidates: vec![],
            }],
            client_model_maps: vec![crate::models::ClientModelMap {
                client: "codex".into(),
                entries: vec![],
            }],
            providers: vec![Provider {
                id: "ds".into(),
                name: "DS".into(),
                protocol: ProviderProtocol::OpenAiCompatible,
                base_url: "https://api.deepseek.com".into(),
                models: vec![make_alias("deepseek-chat", None)],
                capabilities: ProviderCapabilities::default(),
                enabled: true,
                has_api_key: true,
                proxy_url: None,
                channel_kind: None,
                allow_passthrough: false,
                openai_upstream_api: None,
            }],
            ..AppConfig::default()
        };

        let list = openai_model_list_from_config(&config);
        let data = list.get("data").and_then(|v| v.as_array()).unwrap();
        assert!(data.is_empty());
    }

    #[test]
    fn claude_list_does_not_fallback_to_inventory() {
        use crate::models::{AppConfig, ClientModelMap, ModelProxy};

        let config = AppConfig {
            model_proxies: vec![ModelProxy {
                id: "deepseek-chat".into(),
                display_name: "DeepSeek".into(),
                enabled: true,
                candidates: vec![],
            }],
            client_model_maps: vec![ClientModelMap {
                client: "claude-code".into(),
                entries: vec![],
            }],
            providers: vec![Provider {
                id: "ds".into(),
                name: "DS".into(),
                protocol: ProviderProtocol::AnthropicCompatible,
                base_url: "https://api.example.com".into(),
                models: vec![make_alias("deepseek-chat", Some(ClaudeModelTier::Sonnet))],
                capabilities: ProviderCapabilities::default(),
                enabled: true,
                has_api_key: true,
                proxy_url: None,
                channel_kind: None,
                allow_passthrough: false,
                openai_upstream_api: None,
            }],
            ..AppConfig::default()
        };

        let list = anthropic_discovery_model_list_from_config(&config);
        let data = list.get("data").and_then(|v| v.as_array()).unwrap();
        assert!(data.is_empty());

        let inventory = anthropic_discovery_model_list(&config.providers, &config.model_registry);
        let inventory_data = inventory.get("data").and_then(|v| v.as_array()).unwrap();
        assert_eq!(inventory_data.len(), 1);
    }
}

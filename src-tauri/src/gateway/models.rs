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

/// 基于 AppConfig.model_routes 的去重列表（优先）。
pub fn openai_model_list_from_config(config: &AppConfig) -> Value {
    let mut data = Vec::new();
    let mut seen = HashSet::new();

    for route in &config.model_routes {
        // 跳过纯 discovery 别名路由（若同时有 registry 实体则以实体为准）——
        // 仍列出所有 public_id，但 Claude discovery 留给 anthropic 端点。
        if matches!(
            route.public_id.as_str(),
            "claude" | "claude-opus" | "claude-sonnet" | "claude-haiku"
        ) {
            continue;
        }
        if !seen.insert(route.public_id.clone()) {
            continue;
        }
        let max_context = route
            .candidates
            .first()
            .and_then(|c| {
                config
                    .providers
                    .iter()
                    .find(|p| p.id == c.provider_id)
                    .map(|p| p.capabilities.max_context)
            })
            .unwrap_or(128_000);

        data.push(json!({
            "id": route.public_id,
            "object": "model",
            "owned_by": "prism-flow",
            "max_context": max_context,
        }));
    }

    // 若 routes 为空则回退到 provider 扫描
    if data.is_empty() {
        return openai_model_list(&config.providers, &config.model_registry);
    }

    json!({ "object": "list", "data": data })
}

/// Claude Code Gateway 模型发现：ID 须以 `claude` 或 `anthropic` 开头。
pub fn anthropic_discovery_model_list(providers: &[Provider], _registry: &ModelRegistry) -> Value {
    let mut seen = HashSet::new();
    let mut data = Vec::new();
    // display_name 不带渠道名，避免泄漏 provider
    let mut tier_labels: HashMap<String, String> = HashMap::new();

    for provider in providers.iter().filter(|p| p.enabled) {
        for (tier, label) in TIER_DISCOVERY {
            let configured = provider.models.iter().any(|m| {
                m.published && m.tier.as_ref() == Some(&tier)
            });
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
    use crate::models::{ModelAlias, ModelDefinition, ModelRegistry, ProviderCapabilities, ProviderProtocol};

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
        assert_eq!(data[0].get("id").and_then(|v| v.as_str()), Some("gpt-4o"));
        assert!(data[0].get("provider_id").is_none());
    }
}

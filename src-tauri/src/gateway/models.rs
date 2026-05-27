use std::collections::HashSet;

use serde_json::{json, Value};

use crate::models::{ClaudeModelTier, ModelRegistry, Provider};

const TIER_DISCOVERY: [(ClaudeModelTier, &str); 4] = [
    (ClaudeModelTier::Default, "Claude 主模型"),
    (ClaudeModelTier::Opus, "Claude Opus"),
    (ClaudeModelTier::Sonnet, "Claude Sonnet"),
    (ClaudeModelTier::Haiku, "Claude Haiku"),
];

/// 模型的上下文窗口解析：is_customized + max_context → 注册表 → provider fallback。
fn resolve_model_max_context(
    alias: &crate::models::ModelAlias,
    provider: &Provider,
    registry: &ModelRegistry,
) -> Option<u32> {
    // 渠道自定义上下文
    if alias.is_customized {
        if let Some(ctx) = alias.max_context {
            return Some(ctx);
        }
    }
    // 继承注册表上下文
    if let Some(def) = registry.get(&alias.registry_id) {
        if let Some(ctx) = def.max_context {
            return Some(ctx);
        }
    }
    Some(provider.capabilities.max_context)
}

/// OpenAI 风格的模型列表（Codex / OpenAI 客户端）。
pub fn openai_model_list(providers: &[Provider], registry: &ModelRegistry) -> Value {
    let mut data = Vec::new();
    for provider in providers.iter().filter(|p| p.enabled) {
        for alias in &provider.models {
            let upstream_id = alias.effective_upstream_id(registry);
            let max_context = resolve_model_max_context(alias, provider, registry);
            let names = alias.matchable_names(registry);
            data.push(json!({
                "id": upstream_id,
                "object": "model",
                "owned_by": provider.name,
                "provider_id": provider.id,
                "aliases": names,
                "tier": alias.tier,
                "max_context": max_context,
            }));
        }
    }
    json!({ "object": "list", "data": data })
}

/// Claude Code Gateway 模型发现：ID 须以 `claude` 或 `anthropic` 开头。
pub fn anthropic_discovery_model_list(providers: &[Provider], registry: &ModelRegistry) -> Value {
    let mut seen = HashSet::new();
    let mut data = Vec::new();

    for provider in providers.iter().filter(|p| p.enabled) {
        for (tier, label) in TIER_DISCOVERY {
            let configured = provider.models.iter().any(|m| {
                m.tier.as_ref() == Some(&tier)
            });
            if !configured {
                continue;
            }
            let discovery_id = tier.discovery_id();
            if seen.insert(discovery_id.to_string()) {
                data.push(json!({
                    "id": discovery_id,
                    "object": "model",
                    "display_name": format!("{label} · {}", provider.name),
                    "owned_by": provider.name,
                }));
            }
        }

        for alias in &provider.models {
            let upstream_id = alias.effective_upstream_id(registry);
            if upstream_id.is_empty() {
                continue;
            }
            if !upstream_id.starts_with("claude") && !upstream_id.starts_with("anthropic") {
                continue;
            }
            if seen.insert(upstream_id.to_string()) {
                data.push(json!({
                    "id": upstream_id,
                    "object": "model",
                    "display_name": format!("{upstream_id} · {}", provider.name),
                    "owned_by": provider.name,
                }));
            }
        }
    }

    json!({ "object": "list", "data": data })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ModelAlias, ModelDefinition, ModelRegistry, ProviderCapabilities, ProviderProtocol};

    fn make_alias(registry_id: &str, tier: Option<ClaudeModelTier>) -> ModelAlias {
        ModelAlias {
            registry_id: registry_id.into(),
            upstream_id: None,
            tier,
            is_customized: false,
            pricing: None,
            max_context: None,
        }
    }

    fn sample_registry() -> ModelRegistry {
        ModelRegistry {
            models: vec![
                ModelDefinition {
                    id: "gpt-4o".into(),
                    display_name: "GPT-4o".into(),
                    aliases: vec!["default".into()],
                    protocol: None,
                    pricing: None,
                    max_context: None,
                    max_output: None,
                    supports_streaming: None,
                    supports_tools: None,
                    supports_vision: None,
                    deprecated: false,
                    successor: None,
                },
                ModelDefinition {
                    id: "gpt-4.1".into(),
                    display_name: "GPT-4.1".into(),
                    aliases: vec!["sonnet".into()],
                    protocol: None,
                    pricing: None,
                    max_context: None,
                    max_output: None,
                    supports_streaming: None,
                    supports_tools: None,
                    supports_vision: None,
                    deprecated: false,
                    successor: None,
                },
            ],
        }
    }

    fn sample_provider() -> Provider {
        Provider {
            id: "p1".into(),
            name: "Test".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://api.openai.com/v1".into(),
            models: vec![
                make_alias("gpt-4o", Some(ClaudeModelTier::Default)),
                make_alias("gpt-4.1", Some(ClaudeModelTier::Sonnet)),
            ],
            capabilities: ProviderCapabilities::default(),
            enabled: true,
            has_api_key: true,
        }
    }

    #[test]
    fn discovery_lists_claude_tier_ids() {
        let registry = sample_registry();
        let body = anthropic_discovery_model_list(&[sample_provider()], &registry);
        let ids: Vec<String> = body["data"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_string))
            .collect();
        assert!(ids.contains(&"claude".to_string()));
        assert!(ids.contains(&"claude-sonnet".to_string()));
    }

    #[test]
    fn infers_sonnet_from_claude_model_name() {
        assert_eq!(
            ClaudeModelTier::from_claude_model_name("claude-sonnet-4-20250514"),
            Some(ClaudeModelTier::Sonnet)
        );
    }
}

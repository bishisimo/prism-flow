use std::collections::HashSet;

use serde_json::{json, Value};

use crate::models::{ClaudeModelTier, Provider};

const TIER_DISCOVERY: [(ClaudeModelTier, &str); 4] = [
    (ClaudeModelTier::Default, "Claude 主模型"),
    (ClaudeModelTier::Opus, "Claude Opus"),
    (ClaudeModelTier::Sonnet, "Claude Sonnet"),
    (ClaudeModelTier::Haiku, "Claude Haiku"),
];

/// OpenAI 风格的模型列表（Codex / OpenAI 客户端）。
pub fn openai_model_list(providers: &[Provider]) -> Value {
    let mut data = Vec::new();
    for provider in providers.iter().filter(|p| p.enabled) {
        for model in &provider.models {
            if model.id.trim().is_empty() {
                continue;
            }
            data.push(json!({
                "id": model.id,
                "object": "model",
                "owned_by": provider.name,
                "provider_id": provider.id,
                "aliases": model.aliases,
                "tier": model.tier,
            }));
        }
    }
    json!({ "object": "list", "data": data })
}

/// Claude Code Gateway 模型发现：ID 须以 `claude` 或 `anthropic` 开头。
pub fn anthropic_discovery_model_list(providers: &[Provider]) -> Value {
    let mut seen = HashSet::new();
    let mut data = Vec::new();

    for provider in providers.iter().filter(|p| p.enabled) {
        for (tier, label) in TIER_DISCOVERY {
            let configured = provider.models.iter().any(|m| {
                m.tier.as_ref() == Some(&tier) && !m.id.trim().is_empty()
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

        for model in &provider.models {
            let id = model.id.trim();
            if id.is_empty() {
                continue;
            }
            if !id.starts_with("claude") && !id.starts_with("anthropic") {
                continue;
            }
            if seen.insert(id.to_string()) {
                data.push(json!({
                    "id": id,
                    "object": "model",
                    "display_name": format!("{id} · {}", provider.name),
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
    use crate::models::{ModelAlias, ProviderCapabilities, ProviderProtocol};

    fn sample_provider() -> Provider {
        Provider {
            id: "p1".into(),
            name: "Test".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://api.openai.com/v1".into(),
            models: vec![
                ModelAlias {
                    id: "gpt-4o".into(),
                    aliases: vec!["default".into()],
                    tier: Some(ClaudeModelTier::Default),
                    pricing: None,
                },
                ModelAlias {
                    id: "gpt-4.1".into(),
                    aliases: vec!["sonnet".into()],
                    tier: Some(ClaudeModelTier::Sonnet),
                    pricing: None,
                },
            ],
            capabilities: ProviderCapabilities::default(),
            enabled: true,
            has_api_key: true,
        }
    }

    #[test]
    fn discovery_lists_claude_tier_ids() {
        let body = anthropic_discovery_model_list(&[sample_provider()]);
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

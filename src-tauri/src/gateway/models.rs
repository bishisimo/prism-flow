use std::collections::HashSet;

use serde_json::{json, Value};

use crate::models::{AppConfig, ClaudeModelTier};

const TIER_DISCOVERY: [(ClaudeModelTier, &str); 4] = [
    (ClaudeModelTier::Default, "Claude 主模型"),
    (ClaudeModelTier::Opus, "Claude Opus"),
    (ClaudeModelTier::Sonnet, "Claude Sonnet"),
    (ClaudeModelTier::Haiku, "Claude Haiku"),
];

fn listed_bindings<'a>(
    config: &'a AppConfig,
    client: &str,
) -> Vec<&'a crate::models::ClientModelEntry> {
    config
        .client_model_maps
        .iter()
        .find(|map| map.client == client)
        .map(|map| {
            map.entries
                .iter()
                .filter(|entry| entry.is_listed(config))
                .collect()
        })
        .unwrap_or_default()
}

fn max_context_for_model(config: &AppConfig, model_ref: &str) -> u32 {
    let Some(def) = config.model_registry.get(model_ref) else {
        return 128_000;
    };
    if let Some(ctx) = def.max_context {
        return ctx;
    }
    def.upstreams
        .iter()
        .min_by_key(|upstream| upstream.priority)
        .and_then(|upstream| {
            config
                .providers
                .iter()
                .find(|provider| provider.id == upstream.provider_id)
                .map(|provider| provider.capabilities.max_context)
        })
        .unwrap_or(128_000)
}

fn max_context_for_entry(config: &AppConfig, entry: &crate::models::ClientModelEntry) -> u32 {
    let model_ref = entry.model_ref.trim();
    if !model_ref.is_empty() {
        return max_context_for_model(config, model_ref);
    }
    max_context_for_proxy(config, entry.proxy_id.trim())
}

fn max_context_for_proxy(config: &AppConfig, proxy_id: &str) -> u32 {
    let Some(proxy) = config
        .model_proxies
        .iter()
        .find(|proxy| proxy.id == proxy_id)
    else {
        return 128_000;
    };
    let Some(target) = proxy.targets.iter().min_by_key(|target| target.priority) else {
        return 128_000;
    };
    let Some(def) = config.model_registry.get(&target.model_ref) else {
        return 128_000;
    };
    if let Some(ctx) = def.max_context {
        return ctx;
    }
    def.upstreams
        .iter()
        .min_by_key(|upstream| upstream.priority)
        .and_then(|upstream| {
            config
                .providers
                .iter()
                .find(|provider| provider.id == upstream.provider_id)
                .map(|provider| provider.capabilities.max_context)
        })
        .unwrap_or(128_000)
}

/// Codex 的 OpenAI `/v1/models` 列表。数据来自与 Claude Code 相同的客户端绑定。
pub fn openai_model_list_from_config(config: &AppConfig) -> Value {
    let mut data = Vec::new();
    let mut seen = HashSet::new();

    for entry in listed_bindings(config, "codex") {
        if !seen.insert(entry.client_model.clone()) {
            continue;
        }
        let mut item = json!({
            "id": entry.client_model,
            "object": "model",
            "owned_by": "prism-flow",
            "max_context": max_context_for_entry(config, entry),
        });
        if !entry.model_ref.trim().is_empty() {
            item["model_ref"] = json!(entry.model_ref);
        } else {
            item["proxy_id"] = json!(entry.proxy_id);
        }
        data.push(item);
    }

    json!({ "object": "list", "data": data })
}

/// Claude Desktop 的网关校验：ID 要能对应到 Claude 家族，且不能是其他厂商的模型名。
fn usable_claude_gateway_id(id: &str) -> bool {
    let id = id.trim().to_ascii_lowercase();
    if id.is_empty() {
        return false;
    }
    const REJECT: &[&str] = &[
        "gpt", "deepseek", "glm", "qwen", "kimi", "gemini", "llama", "mistral", "grok", "openai",
        "codex", "minimax", "doubao", "moonshot", "nemotron", "hunyuan", "mimo",
    ];
    if REJECT.iter().any(|word| id.contains(word)) {
        return false;
    }
    const ACCEPT: &[&str] = &[
        "claude",
        "anthropic",
        "sonnet",
        "opus",
        "haiku",
        "fable",
        "mythos",
    ];
    ACCEPT.iter().any(|word| id.contains(word))
}

fn push_claude_discovery_model(
    data: &mut Vec<Value>,
    seen: &mut HashSet<String>,
    client_model: &str,
    max_context: u32,
    mut display: String,
    binding_key: &str,
    binding_value: &str,
) {
    if !usable_claude_gateway_id(client_model) {
        return;
    }
    let published =
        crate::client_wire::client_wire(Some("claude-code")).publish_id(client_model, max_context);
    let id = published.id;
    if !usable_claude_gateway_id(&id) || !seen.insert(id.clone()) {
        return;
    }
    if let Some(marker) = published.marker.filter(|_| id != client_model) {
        let token = marker.display_suffix.trim().to_ascii_lowercase();
        if !token.is_empty() && !display.to_ascii_lowercase().contains(&token) {
            display.push_str(marker.display_suffix);
        }
    }
    let mut item = json!({
        "id": id,
        "type": "model",
        "object": "model",
        "display_name": display,
        "owned_by": "prism-flow",
        "max_input_tokens": max_context,
        "supports_1m": max_context >= 1_000_000,
    });
    if let Some(tier) = ClaudeModelTier::from_claude_model_name(client_model)
        .and_then(|tier| tier.anthropic_family_tier())
    {
        item["anthropic_family_tier"] = json!(tier);
    }
    if !binding_value.trim().is_empty() {
        item[binding_key] = json!(binding_value);
    }
    data.push(item);
}

/// Claude Code / Desktop 模型发现。绑定表与 Codex 相同，这里只改成 Anthropic 列表格式。
pub fn anthropic_discovery_model_list_from_config(config: &AppConfig) -> Value {
    let mut seen = HashSet::new();
    let mut data = Vec::new();

    for entry in listed_bindings(config, "claude-code") {
        let max_context = max_context_for_entry(config, entry);
        let display = TIER_DISCOVERY
            .iter()
            .find(|(tier, _)| tier.discovery_id() == Some(entry.client_model.as_str()))
            .map(|(_, label)| (*label).to_string())
            .unwrap_or_else(|| entry.client_model.clone());
        let (binding_key, binding_value) = if !entry.model_ref.trim().is_empty() {
            ("model_ref", entry.model_ref.trim())
        } else {
            ("proxy_id", entry.proxy_id.trim())
        };
        push_claude_discovery_model(
            &mut data,
            &mut seen,
            &entry.client_model,
            max_context,
            display,
            binding_key,
            binding_value,
        );
    }

    json!({ "object": "list", "data": data })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ModelDefinition, ModelRegistry};

    #[test]
    fn codex_list_exposes_valid_bound_routes_even_from_legacy_unpublished_entries() {
        use crate::models::{AppConfig, ClientModelEntry, ClientModelMap, ModelProxy};

        let config = AppConfig {
            model_proxies: vec![
                ModelProxy {
                    id: "deepseek-chat".into(),
                    display_name: "DeepSeek".into(),
                    enabled: true,
                    targets: vec![],
                },
                ModelProxy {
                    id: "gpt-5".into(),
                    display_name: "GPT-5 proxy".into(),
                    enabled: true,
                    targets: vec![],
                },
            ],
            client_model_maps: vec![ClientModelMap {
                client: "codex".into(),
                entries: vec![
                    ClientModelEntry {
                        client_model: "gpt-5".into(),
                        model_ref: String::new(),
                        proxy_id: "gpt-5".into(),
                        published: false,
                        is_default: true,
                    },
                    ClientModelEntry {
                        client_model: "gpt-5-mini".into(),
                        model_ref: String::new(),
                        proxy_id: "".into(),
                        published: true,
                        is_default: false,
                    },
                ],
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
                targets: vec![],
            }],
            client_model_maps: vec![crate::models::ClientModelMap {
                client: "codex".into(),
                entries: vec![],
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
                targets: vec![],
            }],
            client_model_maps: vec![ClientModelMap {
                client: "claude-code".into(),
                entries: vec![],
            }],
            ..AppConfig::default()
        };

        let list = anthropic_discovery_model_list_from_config(&config);
        let data = list.get("data").and_then(|v| v.as_array()).unwrap();
        assert!(data.is_empty());
    }

    fn claude_facade_config(max_context: Option<u32>, client_model: &str) -> AppConfig {
        use crate::models::{AppConfig, ClientModelEntry, ClientModelMap};

        let mut def = ModelDefinition::bare("deepseek-chat", "deepseek-chat");
        def.max_context = max_context;
        AppConfig {
            model_registry: ModelRegistry { models: vec![def] },
            client_model_maps: vec![ClientModelMap {
                client: "claude-code".into(),
                entries: vec![ClientModelEntry {
                    client_model: client_model.into(),
                    model_ref: "deepseek-chat".into(),
                    proxy_id: String::new(),
                    published: true,
                    is_default: true,
                }],
            }],
            ..AppConfig::default()
        }
    }

    #[test]
    fn claude_list_appends_1m_suffix_when_context_is_at_least_one_million() {
        let config = claude_facade_config(Some(1_000_000), "claude-sonnet");
        let list = anthropic_discovery_model_list_from_config(&config);
        let item = &list["data"][0];
        assert_eq!(item["id"], "claude-sonnet[1m]");
        assert_eq!(item["display_name"], "Claude Sonnet 1M");
    }

    #[test]
    fn claude_list_keeps_id_when_context_is_below_one_million() {
        let config = claude_facade_config(Some(200_000), "claude-sonnet");
        let list = anthropic_discovery_model_list_from_config(&config);
        assert_eq!(list["data"][0]["id"], "claude-sonnet");
        assert_eq!(list["data"][0]["display_name"], "Claude Sonnet");
    }

    #[test]
    fn claude_list_does_not_double_existing_1m_suffix() {
        let config = claude_facade_config(Some(1_000_000), "claude-opus[1m]");
        let list = anthropic_discovery_model_list_from_config(&config);
        assert_eq!(list["data"][0]["id"], "claude-opus[1m]");
    }

    #[test]
    fn empty_claude_facade_does_not_list_unbound_proxies() {
        use crate::models::{AppConfig, ClientModelMap, ModelProxy, ProxyTarget};

        let mut sonnet = ModelDefinition::bare("claude-sonnet-4-6", "claude-sonnet-4-6");
        sonnet.max_context = Some(1_000_000);
        let mut deepseek = ModelDefinition::bare("deepseek-chat", "deepseek-chat");
        deepseek.max_context = Some(1_000_000);
        let config = AppConfig {
            model_registry: ModelRegistry {
                models: vec![sonnet, deepseek],
            },
            model_proxies: vec![
                ModelProxy {
                    id: "claude-sonnet".into(),
                    display_name: "Claude Sonnet".into(),
                    enabled: true,
                    targets: vec![ProxyTarget {
                        model_ref: "claude-sonnet-4-6".into(),
                        priority: 0,
                    }],
                },
                ModelProxy {
                    id: "deepseek-chat".into(),
                    display_name: "DeepSeek".into(),
                    enabled: true,
                    targets: vec![ProxyTarget {
                        model_ref: "deepseek-chat".into(),
                        priority: 0,
                    }],
                },
            ],
            client_model_maps: vec![ClientModelMap {
                client: "claude-code".into(),
                entries: vec![],
            }],
            ..AppConfig::default()
        };

        let list = anthropic_discovery_model_list_from_config(&config);
        let data = list["data"].as_array().unwrap();
        assert!(data.is_empty());
    }
}

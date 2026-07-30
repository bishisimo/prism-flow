//! Model-first 路由：公开模型 ID → 上游 Provider + upstream model。

use crate::error::{AppError, AppResult};
use crate::models::{
    AppConfig, ClaudeModelTier, ModelRoute, Provider, RouteCandidate, WorkspacePolicy,
};

/// 选路结果。
#[derive(Debug, Clone)]
pub struct ModelResolution {
    pub public_id: String,
    pub provider_id: String,
    pub upstream_model: String,
    pub candidates_considered: Vec<RouteCandidate>,
}

/// 将请求模型名归一化为公开模型 ID（别名 / Claude tier）。
pub fn normalize_public_id(requested: &str, config: &AppConfig) -> String {
    let trimmed = requested.trim();
    if trimmed.is_empty() || trimmed == "unknown" {
        return trimmed.to_string();
    }

    // 已是某条 ModelRoute 的 public_id
    if config.model_routes.iter().any(|r| r.public_id == trimmed) {
        return trimmed.to_string();
    }

    // registry name / model_ref
    if let Some(def) = config.model_registry.get(trimmed) {
        return def.model_ref.clone();
    }
    if let Some(def) = config.model_registry.find_by_name(trimmed) {
        return def.model_ref.clone();
    }

    // Claude tier 名 → discovery id
    if let Some(tier) = ClaudeModelTier::from_claude_model_name(trimmed) {
        return tier.discovery_id().to_string();
    }

    trimmed.to_string()
}

fn find_route<'a>(config: &'a AppConfig, public_id: &str) -> Option<&'a ModelRoute> {
    config
        .model_routes
        .iter()
        .find(|r| r.public_id == public_id)
}

fn provider_usable(provider: &Provider) -> bool {
    provider.enabled && provider.has_api_key
}

/// 按计划优先级解析公开模型到上游通道。
pub fn resolve_model_route(
    config: &AppConfig,
    policy: &WorkspacePolicy,
    requested_model: &str,
    global_default_model: &str,
) -> AppResult<ModelResolution> {
    let requested = policy.resolve_requested_model(requested_model, global_default_model);
    let public_id = normalize_public_id(&requested, config);

    if public_id.is_empty() || public_id == "unknown" {
        return Err(AppError::Message("未指定模型，且无默认公开模型".into()));
    }

    if !policy.allows(&public_id) {
        return Err(AppError::Message(format!(
            "模型 '{public_id}' 不在当前项目的允许列表中"
        )));
    }

    let Some(route) = find_route(config, &public_id) else {
        // 透传：在允许 passthrough 的 Provider 上原样发送
        return resolve_passthrough(config, policy, &public_id);
    };

    let mut candidates = route.candidates.clone();
    candidates.sort_by_key(|c| c.priority);

    if let Some(pin) = policy
        .pin_provider
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        candidates.retain(|c| c.provider_id == pin);
        if candidates.is_empty() {
            return Err(AppError::Message(format!(
                "项目钉死渠道 '{pin}'，但模型 '{public_id}' 在该渠道无候选"
            )));
        }
    }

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
            public_id,
            provider_id: candidate.provider_id.clone(),
            upstream_model: candidate.upstream_model.clone(),
            candidates_considered: considered,
        });
    }

    Err(AppError::Message(format!(
        "模型 '{public_id}' 没有可用的上游渠道（需启用且已配置 API Key）"
    )))
}

fn resolve_passthrough(
    config: &AppConfig,
    policy: &WorkspacePolicy,
    model: &str,
) -> AppResult<ModelResolution> {
    let mut providers: Vec<&Provider> = config
        .providers
        .iter()
        .filter(|p| p.allow_passthrough && provider_usable(p))
        .collect();

    if let Some(pin) = policy
        .pin_provider
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        providers.retain(|p| p.id == *pin);
        if providers.is_empty() {
            return Err(AppError::Message(format!(
                "未登记模型 '{model}'，且钉死渠道 '{pin}' 未开启透传"
            )));
        }
    }

    let Some(provider) = providers.first() else {
        return Err(AppError::Message(format!(
            "未登记公开模型 '{model}'，且没有开启透传的可用渠道"
        )));
    };

    Ok(ModelResolution {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ModelAlias, ModelDefinition, ModelRegistry, ProviderCapabilities, ProviderProtocol,
        RouteCandidate,
    };

    fn sample_config() -> AppConfig {
        AppConfig {
            version: 2,
            model_registry: ModelRegistry {
                models: vec![ModelDefinition {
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
                }],
            },
            providers: vec![Provider {
                id: "p1".into(),
                name: "P1".into(),
                protocol: ProviderProtocol::OpenAiCompatible,
                base_url: "https://example.com/v1".into(),
                models: vec![ModelAlias {
                    registry_id: "gpt-4o".into(),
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
            model_routes: vec![ModelRoute {
                public_id: "gpt-4o".into(),
                candidates: vec![RouteCandidate {
                    provider_id: "p1".into(),
                    upstream_model: "gpt-4o".into(),
                    priority: 0,
                }],
            }],
            default_provider_id: Some("p1".into()),
            ..Default::default()
        }
    }

    #[test]
    fn resolves_published_model() {
        let config = sample_config();
        let policy = WorkspacePolicy::default();
        let r = resolve_model_route(&config, &policy, "gpt-4o", "gpt-4o").unwrap();
        assert_eq!(r.provider_id, "p1");
        assert_eq!(r.upstream_model, "gpt-4o");
    }

    #[test]
    fn allowlist_blocks() {
        let config = sample_config();
        let policy = WorkspacePolicy {
            allowlist: vec!["deepseek-*".into()],
            ..Default::default()
        };
        let err = resolve_model_route(&config, &policy, "gpt-4o", "gpt-4o").unwrap_err();
        assert!(err.to_string().contains("允许列表"));
    }

    #[test]
    fn pin_provider_requires_candidate() {
        let config = sample_config();
        let policy = WorkspacePolicy {
            pin_provider: Some("missing".into()),
            ..Default::default()
        };
        assert!(resolve_model_route(&config, &policy, "gpt-4o", "gpt-4o").is_err());
    }
}

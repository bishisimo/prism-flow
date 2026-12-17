use crate::gateway::TokenUsage;
use crate::models::{ModelPricing, ModelRegistry, Provider, RequestLogEntry};

fn configured_pricing(pricing: Option<&ModelPricing>) -> Option<&ModelPricing> {
    pricing.filter(|p| p.input_per_million > 0.0 || p.output_per_million > 0.0)
}

/// 综合解析模型单价：绑定覆盖 → 注册表定义 → None。
fn resolve_pricing<'a>(
    provider: &'a Provider,
    model_name: &str,
    registry: &'a ModelRegistry,
) -> Option<&'a ModelPricing> {
    if let Some((def, binding)) = registry.find_binding(&provider.id, model_name) {
        if let Some(pricing) = configured_pricing(binding.pricing.as_ref()) {
            return Some(pricing);
        }
        if let Some(pricing) = configured_pricing(def.pricing.as_ref()) {
            return Some(pricing);
        }
    }

    let needle = model_name.trim();
    if !needle.is_empty() {
        if let Some(def) = registry.find_by_ref_or_name(needle) {
            if let Some(pricing) = configured_pricing(def.pricing.as_ref()) {
                return Some(pricing);
            }
        }
    }

    None
}

pub fn token_usage_from_entry(entry: &RequestLogEntry) -> Option<TokenUsage> {
    token_usage_from_parts(
        entry.input_tokens,
        entry.output_tokens,
        entry.cache_read_tokens,
        entry.cache_write_tokens,
        entry.total_tokens,
    )
}

fn token_usage_from_parts(
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    cache_write_tokens: Option<u64>,
    _total_tokens: Option<u64>,
) -> Option<TokenUsage> {
    let raw_input = input_tokens?;
    let output = output_tokens?;
    let cache_read = cache_read_tokens.unwrap_or(0);
    let cache_write = cache_write_tokens.unwrap_or(0);

    // 归一化 input 使其始终表示"总输入（含 cache）"
    let cache_total = cache_read + cache_write;
    let input = if cache_total > 0 && raw_input < cache_total {
        raw_input + cache_total
    } else {
        raw_input
    };
    let total = input + output;

    Some(TokenUsage {
        input_tokens: input,
        output_tokens: output,
        total_tokens: total,
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
    })
}

/// 缓存价格：None 或 0.0 时回退到对应正常价格（不区分缓存）。
fn effective_cache_rate(cache_rate: Option<f64>, fallback: f64) -> f64 {
    match cache_rate {
        Some(rate) if rate > 0.0 => rate,
        _ => fallback,
    }
}

/// 根据 token 用量与单价估算花费（USD）。
pub fn estimate_cost(usage: &TokenUsage, pricing: &ModelPricing) -> f64 {
    let regular_input = usage
        .input_tokens
        .saturating_sub(usage.cache_read_tokens)
        .saturating_sub(usage.cache_write_tokens);

    let input_cost = tokens_to_cost(regular_input, pricing.input_per_million);
    let output_cost = tokens_to_cost(usage.output_tokens, pricing.output_per_million);

    let cache_read_rate =
        effective_cache_rate(pricing.cache_read_per_million, pricing.input_per_million);
    let cache_write_rate =
        effective_cache_rate(pricing.cache_write_per_million, pricing.input_per_million);

    let cache_read_cost = tokens_to_cost(usage.cache_read_tokens, cache_read_rate);
    let cache_write_cost = tokens_to_cost(usage.cache_write_tokens, cache_write_rate);

    input_cost + output_cost + cache_read_cost + cache_write_cost
}

pub fn estimate_for_log(
    entry: &RequestLogEntry,
    providers: &[Provider],
    registry: &ModelRegistry,
) -> Option<f64> {
    let usage = token_usage_from_entry(entry)?;
    let provider_id = entry.provider_id.as_deref()?;
    let model = entry.model.as_deref()?;
    let provider = providers.iter().find(|p| p.id == provider_id)?;
    let pricing = resolve_pricing(provider, model, registry)?;
    Some(estimate_cost(&usage, pricing))
}

pub fn estimate_for_ids(
    provider_id: Option<&str>,
    model: Option<&str>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    cache_write_tokens: Option<u64>,
    total_tokens: Option<u64>,
    providers: &[Provider],
    registry: &ModelRegistry,
) -> Option<f64> {
    let usage = token_usage_from_parts(
        input_tokens,
        output_tokens,
        cache_read_tokens,
        cache_write_tokens,
        total_tokens,
    )?;
    let provider_id = provider_id?;
    let model = model?;
    let provider = providers.iter().find(|p| p.id == provider_id)?;
    let pricing = resolve_pricing(provider, model, registry)?;
    Some(estimate_cost(&usage, pricing))
}

/// 为请求日志写入预估花费（USD）；已有值时不覆盖。
pub fn apply_estimated_cost(
    entry: &mut RequestLogEntry,
    providers: &[Provider],
    registry: &ModelRegistry,
) {
    if entry.estimated_cost_usd.is_some() {
        return;
    }
    entry.estimated_cost_usd = estimate_for_log(entry, providers, registry);
}

fn tokens_to_cost(tokens: u64, per_million: f64) -> f64 {
    if tokens == 0 || per_million <= 0.0 {
        return 0.0;
    }
    (tokens as f64 / 1_000_000.0) * per_million
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ModelDefinition, ProviderCapabilities, ProviderProtocol};

    fn registry_with_gpt4o(pricing: Option<ModelPricing>) -> ModelRegistry {
        let mut def = ModelDefinition::bare("gpt-4o", "gpt-4o");
        def.pricing = pricing;
        def.upstreams.push(crate::models::ModelUpstream {
            provider_id: "p1".into(),
            upstream_model: None,
            priority: 0,
            pricing: None,
        });
        ModelRegistry { models: vec![def] }
    }

    #[test]
    fn resolves_by_registry_id() {
        let registry = registry_with_gpt4o(Some(ModelPricing {
            input_per_million: 2.5,
            output_per_million: 10.0,
            cache_read_per_million: Some(1.25),
            cache_write_per_million: None,
        }));
        let provider = Provider {
            id: "p1".into(),
            name: "Test".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://example.com".into(),
            capabilities: ProviderCapabilities::default(),
            enabled: true,
            has_api_key: true,
            proxy_url: None,
            channel_kind: None,
            request_headers: vec![],
        };
        // 匹配 registry_id
        assert!(resolve_pricing(&provider, "gpt-4o", &registry).is_some());
        // 未知模型
        assert!(resolve_pricing(&provider, "unknown", &registry).is_none());
    }

    #[test]
    fn registry_pricing_inherited_when_not_customized() {
        let registry = registry_with_gpt4o(Some(ModelPricing {
            input_per_million: 5.0,
            output_per_million: 15.0,
            cache_read_per_million: None,
            cache_write_per_million: None,
        }));
        let provider = Provider {
            id: "p1".into(),
            name: "Test".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://example.com".into(),
            capabilities: ProviderCapabilities::default(),
            enabled: true,
            has_api_key: true,
            proxy_url: None,
            channel_kind: None,
            request_headers: vec![],
        };
        let pricing = resolve_pricing(&provider, "gpt-4o", &registry).unwrap();
        assert_eq!(pricing.input_per_million, 5.0);
    }

    #[test]
    fn customized_pricing_takes_precedence() {
        let mut registry = registry_with_gpt4o(Some(ModelPricing {
            input_per_million: 5.0,
            output_per_million: 15.0,
            cache_read_per_million: None,
            cache_write_per_million: None,
        }));
        registry.models[0].upstreams[0].pricing = Some(ModelPricing {
            input_per_million: 1.0,
            output_per_million: 5.0,
            cache_read_per_million: None,
            cache_write_per_million: None,
        });
        let provider = Provider {
            id: "p1".into(),
            name: "Test".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://example.com".into(),
            capabilities: ProviderCapabilities::default(),
            enabled: true,
            has_api_key: true,
            proxy_url: None,
            channel_kind: None,
            request_headers: vec![],
        };
        let pricing = resolve_pricing(&provider, "gpt-4o", &registry).unwrap();
        assert_eq!(pricing.input_per_million, 1.0);
    }

    #[test]
    fn estimates_basic_and_cache_cost() {
        let pricing = ModelPricing {
            input_per_million: 3.0,
            output_per_million: 15.0,
            cache_read_per_million: Some(0.3),
            cache_write_per_million: Some(3.75),
        };
        let usage = TokenUsage {
            input_tokens: 1_000_000,
            output_tokens: 100_000,
            total_tokens: 1_100_000,
            cache_read_tokens: 200_000,
            cache_write_tokens: 100_000,
        };
        // regular input = 1M - 200k - 100k = 700k -> $2.1
        // output 100k -> $1.5
        // cache read 200k @ 0.3 -> $0.06
        // cache write 100k @ 3.75 -> $0.375
        let cost = estimate_cost(&usage, &pricing);
        assert!((cost - 4.035).abs() < 0.001);
    }

    #[test]
    fn cache_none_defaults_to_normal_rates() {
        let pricing = ModelPricing {
            input_per_million: 3.0,
            output_per_million: 15.0,
            cache_read_per_million: None,
            cache_write_per_million: None,
        };
        let usage = TokenUsage {
            input_tokens: 1_000_000,
            output_tokens: 100_000,
            total_tokens: 1_100_000,
            cache_read_tokens: 200_000,
            cache_write_tokens: 100_000,
        };
        // regular input = 700k -> $2.1
        // output 100k -> $1.5
        // cache read 200k @ 3.0 (input rate) -> $0.6
        // cache write 100k @ 3.0 (input rate) -> $0.3
        let cost = estimate_cost(&usage, &pricing);
        assert!((cost - 4.5).abs() < 0.001);
    }

    #[test]
    fn cache_zero_same_as_none() {
        let pricing_none = ModelPricing {
            input_per_million: 3.0,
            output_per_million: 15.0,
            cache_read_per_million: None,
            cache_write_per_million: None,
        };
        let pricing_zero = ModelPricing {
            input_per_million: 3.0,
            output_per_million: 15.0,
            cache_read_per_million: Some(0.0),
            cache_write_per_million: Some(0.0),
        };
        let usage = TokenUsage {
            input_tokens: 500_000,
            output_tokens: 50_000,
            total_tokens: 550_000,
            cache_read_tokens: 100_000,
            cache_write_tokens: 50_000,
        };
        let cost_none = estimate_cost(&usage, &pricing_none);
        let cost_zero = estimate_cost(&usage, &pricing_zero);
        assert!((cost_none - cost_zero).abs() < 0.0001);
    }
}

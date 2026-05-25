use crate::gateway::TokenUsage;
use crate::models::{ClaudeModelTier, ModelPricing, Provider, RequestLogEntry};

/// 按 Provider 内模型配置解析单价；匹配顺序：精确 id → 别名 → Claude tier 推断。
pub fn resolve_model_pricing<'a>(
    provider: &'a Provider,
    model_name: &str,
) -> Option<&'a ModelPricing> {
    let needle = model_name.trim();
    if needle.is_empty() {
        return None;
    }

    for model in &provider.models {
        if model.id == needle {
            return configured_pricing(model.pricing.as_ref());
        }
    }

    for model in &provider.models {
        if model.aliases.iter().any(|alias| alias == needle) {
            return configured_pricing(model.pricing.as_ref());
        }
    }

    if provider.protocol == crate::models::ProviderProtocol::AnthropicCompatible {
        if let Some(tier) = ClaudeModelTier::from_claude_model_name(needle) {
            for model in &provider.models {
                if model.tier.as_ref() == Some(&tier) {
                    return configured_pricing(model.pricing.as_ref());
                }
            }
        }
    }

    let lower = needle.to_lowercase();
    for model in &provider.models {
        if model.id.to_lowercase() == lower {
            return configured_pricing(model.pricing.as_ref());
        }
        if model.aliases.iter().any(|alias| alias.to_lowercase() == lower) {
            return configured_pricing(model.pricing.as_ref());
        }
    }

    None
}

fn configured_pricing(pricing: Option<&ModelPricing>) -> Option<&ModelPricing> {
    pricing.filter(|p| p.input_per_million > 0.0 || p.output_per_million > 0.0)
}

pub fn token_usage_from_entry(entry: &RequestLogEntry) -> Option<TokenUsage> {
    let input = entry.input_tokens?;
    let output = entry.output_tokens?;
    let total = entry.total_tokens.unwrap_or(input + output);
    Some(TokenUsage {
        input_tokens: input,
        output_tokens: output,
        total_tokens: total,
        cache_read_tokens: entry.cache_read_tokens.unwrap_or(0),
        cache_write_tokens: entry.cache_write_tokens.unwrap_or(0),
    })
}

/// 根据 token 用量与单价估算花费（USD）。
pub fn estimate_cost(usage: &TokenUsage, pricing: &ModelPricing) -> f64 {
    let regular_input = usage
        .input_tokens
        .saturating_sub(usage.cache_read_tokens)
        .saturating_sub(usage.cache_write_tokens);

    let input_cost = tokens_to_cost(regular_input, pricing.input_per_million);
    let output_cost = tokens_to_cost(usage.output_tokens, pricing.output_per_million);

    let cache_read_rate = pricing
        .cache_read_per_million
        .unwrap_or(pricing.input_per_million * 0.1);
    let cache_write_rate = pricing
        .cache_write_per_million
        .unwrap_or(pricing.input_per_million * 1.25);

    let cache_read_cost = tokens_to_cost(usage.cache_read_tokens, cache_read_rate);
    let cache_write_cost = tokens_to_cost(usage.cache_write_tokens, cache_write_rate);

    input_cost + output_cost + cache_read_cost + cache_write_cost
}

pub fn estimate_for_log(entry: &RequestLogEntry, providers: &[Provider]) -> Option<f64> {
    let usage = token_usage_from_entry(entry)?;
    let provider_id = entry.provider_id.as_deref()?;
    let model = entry.model.as_deref()?;
    let provider = providers.iter().find(|p| p.id == provider_id)?;
    let pricing = resolve_model_pricing(provider, model)?;
    Some(estimate_cost(&usage, pricing))
}

/// 为请求日志写入预估花费（USD）；已有值时不覆盖。
pub fn apply_estimated_cost(entry: &mut RequestLogEntry, providers: &[Provider]) {
    if entry.estimated_cost_usd.is_some() {
        return;
    }
    entry.estimated_cost_usd = estimate_for_log(entry, providers);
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
    use crate::models::{
        ModelAlias, ProviderCapabilities, ProviderProtocol,
    };

    fn sample_provider() -> Provider {
        Provider {
            id: "p1".into(),
            name: "Test".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://example.com".into(),
            models: vec![ModelAlias {
                id: "gpt-4o".into(),
                aliases: vec!["gpt-4o-mini-alias".into()],
                tier: None,
                pricing: Some(ModelPricing {
                    input_per_million: 2.5,
                    output_per_million: 10.0,
                    cache_read_per_million: Some(1.25),
                    cache_write_per_million: None,
                }),
            }],
            capabilities: ProviderCapabilities::default(),
            enabled: true,
            has_api_key: true,
        }
    }

    #[test]
    fn resolves_by_id_and_alias() {
        let provider = sample_provider();
        assert!(resolve_model_pricing(&provider, "gpt-4o").is_some());
        assert!(resolve_model_pricing(&provider, "gpt-4o-mini-alias").is_some());
        assert!(resolve_model_pricing(&provider, "unknown").is_none());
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
}

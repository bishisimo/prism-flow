use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};

use crate::models::{
    DailyUsage, Provider, RequestLogEntry, UsageBreakdown, UsageSummary, UsageTotals,
};
use crate::pricing;

pub fn summarize_logs(logs: &[RequestLogEntry], providers: &[Provider]) -> UsageSummary {
    let mut totals = UsageTotals {
        request_count: logs.len() as u64,
        ..Default::default()
    };

    let mut by_provider: HashMap<String, UsageBreakdown> = HashMap::new();
    let mut by_model: HashMap<String, UsageBreakdown> = HashMap::new();
    let mut by_client: HashMap<String, UsageBreakdown> = HashMap::new();
    let mut by_day: HashMap<NaiveDate, DailyUsage> = HashMap::new();

    for log in logs {
        let has_usage = log.total_tokens.is_some();
        if has_usage {
            totals.requests_with_usage += 1;
        }

        let input = log.input_tokens.unwrap_or(0);
        let output = log.output_tokens.unwrap_or(0);
        let total = log.total_tokens.unwrap_or(input + output);
        let cost = cost_for_log(log, providers);
        let is_priced = has_usage && cost.is_some();
        let is_unpriced = has_usage && cost.is_none();

        if has_usage {
            totals.input_tokens += input;
            totals.output_tokens += output;
            totals.total_tokens += total;
        }

        if is_priced {
            totals.estimated_cost_usd += cost.unwrap_or(0.0);
            totals.priced_request_count += 1;
        } else if is_unpriced {
            totals.unpriced_request_count += 1;
        }

        if let Some(provider_id) = &log.provider_id {
            accumulate_breakdown(
                &mut by_provider,
                provider_id.clone(),
                provider_id.clone(),
                input,
                output,
                total,
                has_usage,
                cost,
            );
        }

        if let Some(model) = &log.model {
            accumulate_breakdown(
                &mut by_model,
                model.clone(),
                model.clone(),
                input,
                output,
                total,
                has_usage,
                cost,
            );
        }

        let client_key = log.client.clone().unwrap_or_else(|| "unknown".into());
        accumulate_breakdown(
            &mut by_client,
            client_key.clone(),
            client_key,
            input,
            output,
            total,
            has_usage,
            cost,
        );

        if let Some(date) = parse_log_date(&log.timestamp) {
            let day = by_day.entry(date).or_insert_with(|| DailyUsage {
                date: date.to_string(),
                ..Default::default()
            });
            day.request_count += 1;
            if has_usage {
                day.input_tokens += input;
                day.output_tokens += output;
                day.total_tokens += total;
            }
            if is_priced {
                day.estimated_cost_usd += cost.unwrap_or(0.0);
                day.priced_request_count += 1;
            } else if is_unpriced {
                day.unpriced_request_count += 1;
            }
        }
    }

    let mut daily: Vec<DailyUsage> = by_day.into_values().collect();
    daily.sort_by(|a, b| b.date.cmp(&a.date));
    if daily.len() > 90 {
        daily.truncate(90);
    }

    UsageSummary {
        totals,
        by_provider: sort_breakdowns(by_provider),
        by_model: sort_breakdowns(by_model),
        by_client: sort_breakdowns(by_client),
        daily,
        range_start: None,
        range_end: None,
        filtered_provider_id: None,
    }
}

fn cost_for_log(log: &RequestLogEntry, providers: &[Provider]) -> Option<f64> {
    if log.total_tokens.is_none() {
        return None;
    }
    if let Some(cost) = log.estimated_cost_usd {
        return Some(cost);
    }
    pricing::estimate_for_log(log, providers)
}

fn accumulate_breakdown(
    map: &mut HashMap<String, UsageBreakdown>,
    key: String,
    label: String,
    input: u64,
    output: u64,
    total: u64,
    has_usage: bool,
    cost: Option<f64>,
) {
    let entry = map.entry(key).or_insert_with(|| UsageBreakdown {
        key: label.clone(),
        label,
        ..Default::default()
    });
    entry.request_count += 1;
    if has_usage {
        entry.input_tokens += input;
        entry.output_tokens += output;
        entry.total_tokens += total;
    }
    if let Some(amount) = cost {
        entry.estimated_cost_usd += amount;
        entry.priced_request_count += 1;
    } else if has_usage {
        entry.unpriced_request_count += 1;
    }
}

fn sort_breakdowns(map: HashMap<String, UsageBreakdown>) -> Vec<UsageBreakdown> {
    let mut items: Vec<_> = map.into_values().collect();
    items.sort_by(|a, b| b.total_tokens.cmp(&a.total_tokens));
    items
}

fn parse_log_date(timestamp: &str) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(timestamp)
        .ok()
        .map(|dt| dt.with_timezone(&Utc).date_naive())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ModelAlias, ModelPricing, Provider, ProviderCapabilities, ProviderProtocol,
    };

    fn sample_log(total: u64, cost: Option<f64>, model: &str) -> RequestLogEntry {
        RequestLogEntry {
            id: "1".into(),
            timestamp: "2026-05-25T10:00:00Z".into(),
            method: "POST".into(),
            path: "/v1/chat/completions".into(),
            client: Some("codex".into()),
            workspace: None,
            profile_id: None,
            provider_id: Some("p1".into()),
            model: Some(model.into()),
            status: 200,
            latency_ms: 100,
            error: None,
            input_tokens: Some(total / 2),
            output_tokens: Some(total / 2),
            total_tokens: Some(total),
            cache_read_tokens: None,
            cache_write_tokens: None,
            estimated_cost_usd: cost,
            conversation_key: None,
            message_count: 1,
            turn_number: 1,
            is_multi_turn: false,
        }
    }

    fn sample_provider() -> Provider {
        Provider {
            id: "p1".into(),
            name: "Test".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://example.com".into(),
            models: vec![ModelAlias {
                id: "gpt-4o".into(),
                aliases: vec![],
                tier: None,
                pricing: Some(ModelPricing {
                    input_per_million: 1.0,
                    output_per_million: 1.0,
                    cache_read_per_million: None,
                    cache_write_per_million: None,
                }),
            }],
            capabilities: ProviderCapabilities::default(),
            enabled: true,
            has_api_key: true,
        }
    }

    #[test]
    fn summarizes_token_totals() {
        let summary = summarize_logs(&[sample_log(100, None, "gpt-4o"), sample_log(50, None, "gpt-4o")], &[]);
        assert_eq!(summary.totals.request_count, 2);
        assert_eq!(summary.totals.total_tokens, 150);
        assert_eq!(summary.by_model.len(), 1);
        assert_eq!(summary.by_model[0].total_tokens, 150);
    }

    #[test]
    fn summarizes_priced_and_unpriced() {
        let providers = vec![sample_provider()];
        let summary = summarize_logs(
            &[
                sample_log(1_000_000, Some(2.0), "gpt-4o"),
                sample_log(1_000_000, None, "unknown-model"),
            ],
            &providers,
        );
        assert_eq!(summary.totals.priced_request_count, 1);
        assert_eq!(summary.totals.unpriced_request_count, 1);
        assert!((summary.totals.estimated_cost_usd - 2.0).abs() < 0.001);
    }

    #[test]
    fn provider_scoped_logs_only_include_matching_models() {
        let mut openai = sample_log(100, None, "gpt-4o");
        openai.provider_id = Some("openai".into());
        let mut claude = sample_log(200, None, "claude-sonnet-4");
        claude.provider_id = Some("anthropic".into());

        let summary = summarize_logs(&[openai], &[]);
        assert_eq!(summary.by_model.len(), 1);
        assert_eq!(summary.by_model[0].label, "gpt-4o");
        assert_eq!(summary.totals.total_tokens, 100);

        let anthropic_only = summarize_logs(&[claude], &[]);
        assert_eq!(anthropic_only.by_model.len(), 1);
        assert_eq!(anthropic_only.by_model[0].label, "claude-sonnet-4");
    }
}

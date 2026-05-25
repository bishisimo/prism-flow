use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};

use crate::models::{
    DailyUsage, RequestLogEntry, UsageBreakdown, UsageSummary, UsageTotals,
};

pub fn summarize_logs(logs: &[RequestLogEntry]) -> UsageSummary {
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

        if has_usage {
            totals.input_tokens += input;
            totals.output_tokens += output;
            totals.total_tokens += total;
        }

        if let Some(provider_id) = &log.provider_id {
            accumulate_breakdown(
                &mut by_provider,
                provider_id.clone(),
                provider_id.clone(),
                log,
                input,
                output,
                total,
                has_usage,
            );
        }

        if let Some(model) = &log.model {
            accumulate_breakdown(
                &mut by_model,
                model.clone(),
                model.clone(),
                log,
                input,
                output,
                total,
                has_usage,
            );
        }

        let client_key = log.client.clone().unwrap_or_else(|| "unknown".into());
        accumulate_breakdown(
            &mut by_client,
            client_key.clone(),
            client_key,
            log,
            input,
            output,
            total,
            has_usage,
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
        }
    }

    let mut daily: Vec<DailyUsage> = by_day.into_values().collect();
    daily.sort_by(|a, b| b.date.cmp(&a.date));
    daily.truncate(14);

    UsageSummary {
        totals,
        by_provider: sort_breakdowns(by_provider),
        by_model: sort_breakdowns(by_model),
        by_client: sort_breakdowns(by_client),
        daily,
    }
}

fn accumulate_breakdown(
    map: &mut HashMap<String, UsageBreakdown>,
    key: String,
    label: String,
    _log: &RequestLogEntry,
    input: u64,
    output: u64,
    total: u64,
    has_usage: bool,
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

    fn sample_log(total: u64) -> RequestLogEntry {
        RequestLogEntry {
            id: "1".into(),
            timestamp: "2026-05-25T10:00:00Z".into(),
            method: "POST".into(),
            path: "/v1/chat/completions".into(),
            client: Some("codex".into()),
            workspace: None,
            profile_id: None,
            provider_id: Some("p1".into()),
            model: Some("gpt-4o".into()),
            status: 200,
            latency_ms: 100,
            error: None,
            input_tokens: Some(total / 2),
            output_tokens: Some(total / 2),
            total_tokens: Some(total),
            conversation_key: None,
            message_count: 1,
            turn_number: 1,
            is_multi_turn: false,
        }
    }

    #[test]
    fn summarizes_token_totals() {
        let summary = summarize_logs(&[sample_log(100), sample_log(50)]);
        assert_eq!(summary.totals.request_count, 2);
        assert_eq!(summary.totals.total_tokens, 150);
        assert_eq!(summary.by_model.len(), 1);
        assert_eq!(summary.by_model[0].total_tokens, 150);
    }
}

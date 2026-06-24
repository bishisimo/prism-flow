use std::collections::{HashMap, HashSet};

use chrono::{DateTime, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};

use crate::models::{
    ClientSessionRecord, ConversationRecord, DailyUsage, ErrorAnalysis, ErrorKindBreakdown,
    Provider, ProviderErrorStats, RequestLogEntry, TimeGranularity, UsageBreakdown, UsageSummary,
    UsageTotals,
};
use crate::models::{
    CacheAnalysis, CacheBreakdownItem, CostAnomalyDay, CostAnomalyReport, DailyCacheTrend,
    DailyErrorTrend,
};
use crate::pricing;
use crate::util;

struct BreakdownBucket {
    breakdown: UsageBreakdown,
    conversation_keys: HashSet<String>,
}

/// Test helper — wraps `summarize_logs_with_granularity` with daily granularity.
#[cfg(test)]
pub fn summarize_logs(
    logs: &[RequestLogEntry],
    providers: &[Provider],
    registry: &crate::models::ModelRegistry,
) -> UsageSummary {
    summarize_logs_with_granularity(logs, providers, registry, TimeGranularity::Daily, None, None)
}

pub fn summarize_logs_with_granularity(
    logs: &[RequestLogEntry],
    providers: &[Provider],
    registry: &crate::models::ModelRegistry,
    granularity: TimeGranularity,
    start: Option<&str>,
    end: Option<&str>,
) -> UsageSummary {
    let mut totals = UsageTotals {
        request_count: logs.len() as u64,
        ..Default::default()
    };

    let mut by_provider: HashMap<String, UsageBreakdown> = HashMap::new();
    let mut by_model: HashMap<String, UsageBreakdown> = HashMap::new();
    let mut by_client: HashMap<String, UsageBreakdown> = HashMap::new();
    let mut by_client_session: HashMap<String, BreakdownBucket> = HashMap::new();
    let mut by_conversation: HashMap<String, BreakdownBucket> = HashMap::new();
    let mut by_time: HashMap<TimeBucket, DailyUsage> = HashMap::new();
    // 错误类型分布（按 layer/kind 分组）
    let mut error_kind_map: HashMap<(String, String), u64> = HashMap::new();
    // 按 Provider 错误计数
    let mut provider_errors: HashMap<String, (u64, u64)> = HashMap::new(); // (total_reqs, errors)

    for log in logs {
        let has_usage = log.total_tokens.is_some();
        if has_usage {
            totals.requests_with_usage += 1;
        }

        // 追踪 outcome
        match log.outcome {
            crate::models::RequestOutcome::Ok => totals.ok_count += 1,
            crate::models::RequestOutcome::Partial => totals.partial_count += 1,
            crate::models::RequestOutcome::Failed => totals.error_count += 1,
        }

        let raw_input = log.input_tokens.unwrap_or(0);
        let output = log.output_tokens.unwrap_or(0);
        let cache_read = log.cache_read_tokens.unwrap_or(0);
        let cache_write = log.cache_write_tokens.unwrap_or(0);

        // 归一化 input 使其始终表示"总输入（含 cache）"
        // 部分非标准 Provider 上报的 input_tokens 不含 cache
        let cache_total = cache_read + cache_write;
        let input = if cache_total > 0 && raw_input < cache_total {
            raw_input + cache_total
        } else {
            raw_input
        };
        let total = input + output;
        let cost = cost_for_log(log, providers, registry);
        let is_priced = has_usage && cost.is_some();
        let is_unpriced = has_usage && cost.is_none();

        if has_usage {
            totals.input_tokens += input;
            totals.output_tokens += output;
            totals.total_tokens += total;
            totals.cache_read_tokens += cache_read;
            totals.cache_write_tokens += cache_write;
            // 追踪非缓存读取的输入（用于缓存命中率计算）
            let non_cache_input = raw_input.saturating_sub(cache_read);
            totals.cache_input_tokens += non_cache_input;
        }

        if is_priced {
            totals.estimated_cost_usd += cost.unwrap_or(0.0);
            totals.priced_request_count += 1;
        } else if is_unpriced {
            totals.unpriced_request_count += 1;
        }

        // 错误类型分布
        if let Some(ref detail) = log.error_detail {
            let layer = format!("{:?}", detail.layer).to_lowercase();
            let kind = format!("{:?}", detail.kind);
            let kind_display = kind_name(&kind);
            *error_kind_map.entry((layer, kind_display.to_string())).or_insert(0) += 1;
        }

        // 按 Provider 错误计数
        if let Some(provider_id) = &log.provider_id {
            let entry = provider_errors
                .entry(provider_id.clone())
                .or_insert((0, 0));
            entry.0 += 1;
            if log.outcome == crate::models::RequestOutcome::Failed {
                entry.1 += 1;
            }
        }

        let cache_input = raw_input.saturating_sub(cache_read); // 非缓存读取输入

        if let Some(provider_id) = &log.provider_id {
            accumulate_breakdown(
                &mut by_provider,
                provider_id.clone(),
                provider_id.clone(),
                input,
                output,
                total,
                cache_read,
                cache_write,
                cache_input,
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
                cache_read,
                cache_write,
                cache_input,
                has_usage,
                cost,
            );
        }

        let client_key = log.client.clone().unwrap_or_else(|| "unknown".into());
        accumulate_breakdown(
            &mut by_client,
            client_key.clone(),
            client_key.clone(),
            input,
            output,
            total,
            cache_read,
            cache_write,
            cache_input,
            has_usage,
            cost,
        );

        if let Some(session_id) = util::non_empty_option(&log.client_session_id) {
            let label = session_group_label(&client_key, session_id);
            accumulate_group(
                &mut by_client_session,
                session_id.to_string(),
                label,
                log,
                input,
                output,
                total,
                cache_read,
                cache_write,
                cache_input,
                has_usage,
                cost,
            );
        }

        if let Some(conversation_key) = util::non_empty_option(&log.conversation_key) {
            let label = conversation_group_label(&client_key, conversation_key);
            accumulate_group(
                &mut by_conversation,
                conversation_key.to_string(),
                label,
                log,
                input,
                output,
                total,
                cache_read,
                cache_write,
                cache_input,
                has_usage,
                cost,
            );
        }

        if let Some(bucket) = parse_log_time(&log.timestamp, granularity) {
            let label = bucket.to_label(granularity);
            let day = by_time.entry(bucket).or_insert_with(|| DailyUsage {
                date: label,
                ..Default::default()
            });
            day.request_count += 1;
            if has_usage {
                day.input_tokens += input;
                day.output_tokens += output;
                day.total_tokens += total;
                day.cache_read_tokens += cache_read;
                day.cache_write_tokens += cache_write;
                day.cache_input_tokens += cache_input;
            }
            if is_priced {
                day.estimated_cost_usd += cost.unwrap_or(0.0);
                day.priced_request_count += 1;
            } else if is_unpriced {
                day.unpriced_request_count += 1;
            }
            // 每日错误计数
            if log.outcome == crate::models::RequestOutcome::Failed {
                day.error_count += 1;
            } else if log.outcome == crate::models::RequestOutcome::Partial {
                day.partial_count += 1;
            }
        }
    }

    // Fill missing time buckets with zero-valued entries
    if let (Some(s), Some(e)) = (start, end) {
        if let (Ok(start_dt), Ok(end_dt)) = (
            DateTime::<FixedOffset>::parse_from_rfc3339(s),
            DateTime::<FixedOffset>::parse_from_rfc3339(e),
        ) {
            let start_local = start_dt.with_timezone(&Local).naive_local();
            let end_local = end_dt.with_timezone(&Local).naive_local();
            fill_time_buckets(&mut by_time, start_local, end_local, granularity);
        }
    }

    let mut daily: Vec<DailyUsage> = by_time.into_values().collect();
    daily.sort_by(|a, b| b.date.cmp(&a.date));
    if daily.len() > 90 {
        daily.truncate(90);
    }

    let by_provider = sort_breakdowns(by_provider);
    let by_model = sort_breakdowns(by_model);

    // 构建 S 级分析
    let cache_analysis = build_cache_analysis(&totals, &by_provider, &by_model, &daily);
    let error_analysis = build_error_analysis(&totals, &daily, &error_kind_map, &provider_errors, &by_provider, providers);
    let cost_anomaly = build_cost_anomaly(&daily);

    UsageSummary {
        totals,
        by_provider,
        by_model,
        by_client: sort_breakdowns(by_client),
        by_client_session: finalize_groups(by_client_session),
        by_conversation: finalize_groups(by_conversation),
        daily,
        range_start: None,
        range_end: None,
        filtered_provider_id: None,
        cache_analysis: Some(cache_analysis),
        error_analysis: Some(error_analysis),
        cost_anomaly: Some(cost_anomaly),
    }
}

/// 构建缓存分析报告
fn build_cache_analysis(
    totals: &UsageTotals,
    by_provider: &[UsageBreakdown],
    by_model: &[UsageBreakdown],
    daily: &[DailyUsage],
) -> CacheAnalysis {
    let total_cache_denom = totals.cache_read_tokens + totals.cache_input_tokens;
    let overall_hit_rate = if total_cache_denom > 0 {
        (totals.cache_read_tokens as f64 / total_cache_denom as f64 * 10000.0).round() / 100.0
    } else {
        0.0
    };

    let net_saved_tokens = (totals.cache_read_tokens as i64) - (totals.cache_write_tokens as i64);

    // 缓存花费估算（使用 input 价格近似）
    let estimated_savings_usd = estimate_cache_savings(&totals);
    let cache_read_cost = estimate_cache_read_cost(&totals);
    let cache_write_cost = estimate_cache_write_cost(&totals);

    // 按模型缓存命中率排名（top 10）
    let mut by_model_cache: Vec<CacheBreakdownItem> = by_model
        .iter()
        .filter(|b| b.cache_read_tokens > 0 || b.cache_write_tokens > 0)
        .map(|b| {
            let denom = b.cache_read_tokens + b.cache_input_tokens;
            let hit_rate = if denom > 0 {
                (b.cache_read_tokens as f64 / denom as f64 * 10000.0).round() / 100.0
            } else {
                0.0
            };
            CacheBreakdownItem {
                key: b.key.clone(),
                label: b.label.clone(),
                cache_read_tokens: b.cache_read_tokens,
                cache_write_tokens: b.cache_write_tokens,
                non_cache_input: b.cache_input_tokens,
                hit_rate,
                request_count: b.request_count,
            }
        })
        .collect();
    by_model_cache.sort_by(|a, b| b.hit_rate.partial_cmp(&a.hit_rate).unwrap_or(std::cmp::Ordering::Equal));
    by_model_cache.truncate(10);

    // 按 Provider 缓存命中率排名
    let mut by_provider_cache: Vec<CacheBreakdownItem> = by_provider
        .iter()
        .filter(|b| b.cache_read_tokens > 0 || b.cache_write_tokens > 0)
        .map(|b| {
            let denom = b.cache_read_tokens + b.cache_input_tokens;
            let hit_rate = if denom > 0 {
                (b.cache_read_tokens as f64 / denom as f64 * 10000.0).round() / 100.0
            } else {
                0.0
            };
            CacheBreakdownItem {
                key: b.key.clone(),
                label: b.label.clone(),
                cache_read_tokens: b.cache_read_tokens,
                cache_write_tokens: b.cache_write_tokens,
                non_cache_input: b.cache_input_tokens,
                hit_rate,
                request_count: b.request_count,
            }
        })
        .collect();
    by_provider_cache.sort_by(|a, b| b.hit_rate.partial_cmp(&a.hit_rate).unwrap_or(std::cmp::Ordering::Equal));
    by_provider_cache.truncate(10);

    // 每日缓存命中率趋势（按日期升序）
    let mut daily_trend: Vec<DailyCacheTrend> = daily
        .iter()
        .map(|d| {
            let denom = d.cache_read_tokens + d.cache_input_tokens;
            let hit_rate = if denom > 0 {
                (d.cache_read_tokens as f64 / denom as f64 * 10000.0).round() / 100.0
            } else {
                0.0
            };
            DailyCacheTrend {
                date: d.date.clone(),
                hit_rate,
                cache_read_tokens: d.cache_read_tokens,
                cache_write_tokens: d.cache_write_tokens,
            }
        })
        .collect();
    daily_trend.reverse(); // 升序

    CacheAnalysis {
        overall_hit_rate,
        net_saved_tokens,
        estimated_savings_usd,
        cache_read_cost,
        cache_write_cost,
        by_model: by_model_cache,
        by_provider: by_provider_cache,
        daily_trend,
    }
}

/// 估算缓存节省金额（无缓存 vs 有缓存的差价）
fn estimate_cache_savings(totals: &UsageTotals) -> f64 {
    // 没有定价信息时，以 input 价格 3$/M 的近似值估算
    // 精确值需要定价信息，这里做合理近似
    let approx_input_price = 3.0; // $/M tokens 典型输入价
    let approx_cache_read_price = 0.30; // 缓存读约 input 的 10%
    let approx_cache_write_price = 3.75; // 缓存写通常比 input 贵 25%

    let without_cache = (totals.cache_input_tokens + totals.cache_read_tokens + totals.cache_write_tokens) as f64 / 1_000_000.0 * approx_input_price;
    let with_cache = totals.cache_input_tokens as f64 / 1_000_000.0 * approx_input_price
        + totals.cache_read_tokens as f64 / 1_000_000.0 * approx_cache_read_price
        + totals.cache_write_tokens as f64 / 1_000_000.0 * approx_cache_write_price;

    (without_cache - with_cache).max(0.0)
}

fn estimate_cache_read_cost(totals: &UsageTotals) -> f64 {
    totals.cache_read_tokens as f64 / 1_000_000.0 * 0.30
}

fn estimate_cache_write_cost(totals: &UsageTotals) -> f64 {
    if totals.cache_write_tokens > 0 {
        totals.cache_write_tokens as f64 / 1_000_000.0 * 3.75
    } else {
        0.0
    }
}

/// 构建错误分析报告
fn build_error_analysis(
    totals: &UsageTotals,
    daily: &[DailyUsage],
    error_kind_map: &HashMap<(String, String), u64>,
    provider_errors: &HashMap<String, (u64, u64)>,
    _by_provider_breakdown: &[UsageBreakdown],
    providers: &[Provider],
) -> ErrorAnalysis {
    let total = totals.request_count;
    let success_rate = if total > 0 {
        ((totals.ok_count as f64 / total as f64) * 10000.0).round() / 100.0
    } else {
        0.0
    };
    let error_rate = if total > 0 {
        ((totals.error_count as f64 / total as f64) * 10000.0).round() / 100.0
    } else {
        0.0
    };
    let partial_rate = if total > 0 {
        ((totals.partial_count as f64 / total as f64) * 10000.0).round() / 100.0
    } else {
        0.0
    };

    // 按错误类型分组
    let total_errors: u64 = error_kind_map.values().sum();
    let mut by_kind: Vec<ErrorKindBreakdown> = error_kind_map
        .iter()
        .map(|((layer, kind), count)| ErrorKindBreakdown {
            layer: layer.clone(),
            kind: kind.clone(),
            count: *count,
            percentage: if total_errors > 0 {
                (*count as f64 / total_errors as f64 * 10000.0).round() / 100.0
            } else {
                0.0
            },
        })
        .collect();
    by_kind.sort_by(|a, b| b.count.cmp(&a.count));

    // 按 Provider 错误率
    let provider_name_map: HashMap<&str, &str> =
        providers.iter().map(|p| (p.id.as_str(), p.name.as_str())).collect();
    let mut by_provider: Vec<ProviderErrorStats> = provider_errors
        .iter()
        .map(|(id, (reqs, errs))| {
            let name = provider_name_map
                .get(id.as_str())
                .copied()
                .unwrap_or(id.as_str());
            let per_provider_rate = if *reqs > 0 {
                (*errs as f64 / *reqs as f64 * 10000.0).round() / 100.0
            } else {
                0.0
            };
            ProviderErrorStats {
                provider_id: id.clone(),
                provider_name: name.to_string(),
                request_count: *reqs,
                error_count: *errs,
                error_rate: per_provider_rate,
            }
        })
        .collect();
    by_provider.sort_by(|a, b| b.error_rate.partial_cmp(&a.error_rate).unwrap_or(std::cmp::Ordering::Equal));

    // 每日成功率趋势
    let mut daily_trend: Vec<DailyErrorTrend> = daily
        .iter()
        .map(|d| {
            let success = d.request_count.saturating_sub(d.error_count + d.partial_count);
            let sr = if d.request_count > 0 {
                (success as f64 / d.request_count as f64 * 10000.0).round() / 100.0
            } else {
                100.0
            };
            DailyErrorTrend {
                date: d.date.clone(),
                success_rate: sr,
                error_count: d.error_count,
                total_count: d.request_count,
            }
        })
        .collect();
    daily_trend.reverse(); // 升序

    ErrorAnalysis {
        success_rate,
        error_rate,
        partial_rate,
        by_kind,
        by_provider,
        daily_trend,
    }
}

/// 构建成本异常报告
fn build_cost_anomaly(daily: &[DailyUsage]) -> CostAnomalyReport {
    // 每日为（按日期升序排列用于计算）
    let mut asc: Vec<&DailyUsage> = daily.iter().collect();
    asc.reverse(); // daily 是降序，reverse 后升序

    let days_with_costs: Vec<&DailyUsage> = asc
        .iter()
        .filter(|d| d.estimated_cost_usd > 0.0)
        .copied()
        .collect();

    let day_count = days_with_costs.len();
    let total_cost: f64 = days_with_costs.iter().map(|d| d.estimated_cost_usd).sum();
    let avg_daily_cost = if day_count > 0 {
        (total_cost / day_count as f64 * 100.0).round() / 100.0
    } else {
        0.0
    };

    // 环比：今日 vs 昨日
    let day_over_day_change = if day_count >= 2 {
        let latest = days_with_costs[day_count - 1].estimated_cost_usd;
        let previous = days_with_costs[day_count - 2].estimated_cost_usd;
        if previous > 0.0 {
            Some(((latest - previous) / previous * 10000.0).round() / 100.0)
        } else {
            None
        }
    } else {
        None
    };

    // 周同比：本周 vs 上周
    let week_over_week_change = if day_count >= 14 {
        let this_week: f64 = days_with_costs[day_count - 7..].iter().map(|d| d.estimated_cost_usd).sum();
        let last_week: f64 = days_with_costs[day_count - 14..day_count - 7]
            .iter()
            .map(|d| d.estimated_cost_usd)
            .sum();
        if last_week > 0.0 {
            Some(((this_week - last_week) / last_week * 10000.0).round() / 100.0)
        } else {
            None
        }
    } else {
        None
    };

    // 异常标记：寻找花费突增的天
    // 使用 3 天滑动窗口均值为基线，超过 2x 或突增 > $1 标记
    let mut anomaly_days: Vec<CostAnomalyDay> = Vec::new();
    for i in 0..asc.len() {
        let day = &asc[i];
        if day.estimated_cost_usd <= 0.0 {
            continue;
        }
        // 计算前 3 天（排除当天）的均值
        let window_start = if i >= 3 { i - 3 } else { 0 };
        let _window_len = if i >= 3 { 3 } else { i };
        let window_days = &asc[window_start..i];
        let window_count = window_days.len();
        let baseline = if window_count > 0 {
            window_days.iter().map(|d| d.estimated_cost_usd).sum::<f64>() / window_count as f64
        } else {
            0.0
        };

        let deviation = if baseline > 0.0 {
            ((day.estimated_cost_usd - baseline) / baseline * 10000.0).round() / 100.0
        } else {
            0.0
        };

        let is_spike = baseline > 0.0
            && day.estimated_cost_usd > baseline * 2.0
            && (day.estimated_cost_usd - baseline).abs() > 0.50;

        anomaly_days.push(CostAnomalyDay {
            date: day.date.clone(),
            cost: (day.estimated_cost_usd * 100.0).round() / 100.0,
            baseline_avg: Some((baseline * 100.0).round() / 100.0),
            deviation_percent: Some(deviation),
            is_spike,
        });
    }

    CostAnomalyReport {
        avg_daily_cost,
        day_over_day_change,
        week_over_week_change,
        anomaly_days,
    }
}

/// 将 ErrorKind enum Debug 输出转为可读的中文名称
fn kind_name(kind: &str) -> &str {
    match kind {
        "UpstreamConnectFailed" => "上游连接失败",
        "UpstreamTimeout" => "上游超时",
        "UpstreamStreamAborted" => "流中断",
        "UpstreamHttpError" => "上游 HTTP 错误",
        "GatewayTransformFailed" => "协议转换失败",
        "GatewayRouteNotFound" => "路由未匹配",
        "ClientInvalidRequest" => "客户端请求非法",
        _ => kind,
    }
}

/// 将持久化 Session 合并进用量汇总：补齐日志轮转后缺失的 Session 行。
pub fn merge_persisted_client_sessions(
    summary: &mut UsageSummary,
    persisted: &[ClientSessionRecord],
) {
    if persisted.is_empty() {
        return;
    }

    let existing: HashSet<String> = summary
        .by_client_session
        .iter()
        .map(|item| item.key.clone())
        .collect();

    for session in persisted {
        if existing.contains(&session.session_id) {
            continue;
        }

        let client = session
            .client
            .clone()
            .unwrap_or_else(|| "unknown".into());
        let has_cost = session.estimated_cost_usd > 0.0;

        summary.by_client_session.push(UsageBreakdown {
            key: session.session_id.clone(),
            label: session_group_label(&client, &session.session_id),
            request_count: session.request_count,
            input_tokens: session.input_tokens,
            output_tokens: session.output_tokens,
            total_tokens: session.total_tokens,
            cache_read_tokens: session.cache_read_tokens,
            cache_write_tokens: session.cache_write_tokens,
            estimated_cost_usd: session.estimated_cost_usd,
            priced_request_count: if has_cost { session.request_count } else { 0 },
            unpriced_request_count: if has_cost { 0 } else { session.request_count },
            client: session.client.clone(),
            workspace: session.workspace.clone(),
            last_seen_at: Some(session.last_seen_at.clone()),
            conversation_count: session.conversation_count,
            partial_history: true,
            cache_input_tokens: 0, // 持久化 session 不追踪原始输入
        });
    }

    summary
        .by_client_session
        .sort_by(|a, b| b.last_seen_at.cmp(&a.last_seen_at).then_with(|| b.total_tokens.cmp(&a.total_tokens)));
}

/// 将持久化 Conversation 合并进用量汇总：补齐日志轮转后缺失的对话行。
pub fn merge_persisted_conversations(
    summary: &mut UsageSummary,
    persisted: &[ConversationRecord],
) {
    if persisted.is_empty() {
        return;
    }

    let existing: HashSet<String> = summary
        .by_conversation
        .iter()
        .map(|item| item.key.clone())
        .collect();

    for conversation in persisted {
        if existing.contains(&conversation.conversation_key) {
            continue;
        }

        let client = conversation
            .client
            .clone()
            .unwrap_or_else(|| "unknown".into());
        let has_cost = conversation.estimated_cost_usd > 0.0;

        summary.by_conversation.push(UsageBreakdown {
            key: conversation.conversation_key.clone(),
            label: conversation_group_label(&client, &conversation.conversation_key),
            request_count: conversation.request_count,
            input_tokens: conversation.input_tokens,
            output_tokens: conversation.output_tokens,
            total_tokens: conversation.total_tokens,
            cache_read_tokens: conversation.cache_read_tokens,
            cache_write_tokens: conversation.cache_write_tokens,
            estimated_cost_usd: conversation.estimated_cost_usd,
            priced_request_count: if has_cost {
                conversation.request_count
            } else {
                0
            },
            unpriced_request_count: if has_cost {
                0
            } else {
                conversation.request_count
            },
            client: conversation.client.clone(),
            workspace: conversation.workspace.clone(),
            last_seen_at: Some(conversation.last_seen_at.clone()),
            conversation_count: 1,
            partial_history: true,
            cache_input_tokens: 0, // 持久化 conversation 不追踪原始输入
        });
    }

    summary
        .by_conversation
        .sort_by(|a, b| b.last_seen_at.cmp(&a.last_seen_at).then_with(|| b.total_tokens.cmp(&a.total_tokens)));
}

fn session_group_label(client: &str, session_id: &str) -> String {
    format!("{client} · {}", util::truncate_str(session_id, 14))
}

fn conversation_group_label(client: &str, conversation_key: &str) -> String {
    if conversation_key.starts_with("fp_") {
        format!("{client} · 对话")
    } else {
        format!("{client} · {}", util::truncate_str(conversation_key, 14))
    }
}

fn accumulate_group(
    map: &mut HashMap<String, BreakdownBucket>,
    key: String,
    label: String,
    log: &RequestLogEntry,
    input: u64,
    output: u64,
    total: u64,
    cache_read: u64,
    cache_write: u64,
    cache_input: u64,
    has_usage: bool,
    cost: Option<f64>,
) {
    let bucket = map.entry(key.clone()).or_insert_with(|| BreakdownBucket {
        breakdown: UsageBreakdown {
            key,
            label,
            client: log.client.clone(),
            workspace: log.workspace.clone(),
            last_seen_at: Some(log.timestamp.clone()),
            ..Default::default()
        },
        conversation_keys: HashSet::new(),
    });

    apply_usage_to_breakdown(
        &mut bucket.breakdown,
        input,
        output,
        total,
        cache_read,
        cache_write,
        cache_input,
        has_usage,
        cost,
    );
    touch_group_metadata(&mut bucket.breakdown, log);
    if let Some(conversation_key) = util::non_empty_option(&log.conversation_key) {
        bucket.conversation_keys.insert(conversation_key.to_string());
    }
    bucket.breakdown.conversation_count = bucket.conversation_keys.len() as u64;
}

fn touch_group_metadata(breakdown: &mut UsageBreakdown, log: &RequestLogEntry) {
    if is_newer_timestamp(log.timestamp.as_str(), breakdown.last_seen_at.as_deref()) {
        breakdown.last_seen_at = Some(log.timestamp.clone());
        breakdown.workspace = log.workspace.clone();
    }
    if breakdown.client.is_none() {
        breakdown.client = log.client.clone();
    }
}

fn is_newer_timestamp(candidate: &str, current: Option<&str>) -> bool {
    match current {
        None => true,
        Some(existing) => candidate > existing,
    }
}

fn finalize_groups(map: HashMap<String, BreakdownBucket>) -> Vec<UsageBreakdown> {
    let mut items: Vec<UsageBreakdown> = map.into_values().map(|bucket| bucket.breakdown).collect();
    items.sort_by(|a, b| {
        b.last_seen_at
            .cmp(&a.last_seen_at)
            .then_with(|| b.total_tokens.cmp(&a.total_tokens))
    });
    items
}

fn cost_for_log(log: &RequestLogEntry, providers: &[Provider], registry: &crate::models::ModelRegistry) -> Option<f64> {
    if log.total_tokens.is_none() {
        return None;
    }
    if let Some(cost) = log.estimated_cost_usd {
        return Some(cost);
    }
    pricing::estimate_for_log(log, providers, registry)
}

fn accumulate_breakdown(
    map: &mut HashMap<String, UsageBreakdown>,
    key: String,
    label: String,
    input: u64,
    output: u64,
    total: u64,
    cache_read: u64,
    cache_write: u64,
    cache_input: u64,
    has_usage: bool,
    cost: Option<f64>,
) {
    let entry = map.entry(key.clone()).or_insert_with(|| UsageBreakdown {
        key,
        label,
        ..Default::default()
    });
    apply_usage_to_breakdown(entry, input, output, total, cache_read, cache_write, cache_input, has_usage, cost);
}

fn apply_usage_to_breakdown(
    entry: &mut UsageBreakdown,
    input: u64,
    output: u64,
    total: u64,
    cache_read: u64,
    cache_write: u64,
    cache_input: u64,
    has_usage: bool,
    cost: Option<f64>,
) {
    entry.request_count += 1;
    if has_usage {
        entry.input_tokens += input;
        entry.output_tokens += output;
        entry.total_tokens += total;
        entry.cache_read_tokens += cache_read;
        entry.cache_write_tokens += cache_write;
        entry.cache_input_tokens += cache_input;
    }
    if let Some(amount) = cost {
        entry.estimated_cost_usd += amount;
        entry.priced_request_count += 1;
    } else if has_usage {
        entry.unpriced_request_count += 1;
    }
}

fn sort_breakdowns(map: HashMap<String, UsageBreakdown>) -> Vec<UsageBreakdown> {
    let mut items: Vec<_> = map
        .into_values()
        .filter(|item| item.total_tokens > 0)
        .collect();
    items.sort_by(|a, b| b.total_tokens.cmp(&a.total_tokens));
    items
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum TimeBucket {
    Day(NaiveDate),
    Hour(NaiveDateTime),
    Minute(NaiveDateTime),
}

impl TimeBucket {
    fn to_label(&self, _granularity: TimeGranularity) -> String {
        match self {
            TimeBucket::Day(d) => d.to_string(),
            TimeBucket::Hour(dt) => format!("{} {:02}:00", dt.date(), dt.hour()),
            TimeBucket::Minute(dt) => format!("{} {:02}:{:02}", dt.date(), dt.hour(), dt.minute()),
        }
    }
}

fn parse_log_time(timestamp: &str, granularity: TimeGranularity) -> Option<TimeBucket> {
    let dt = DateTime::parse_from_rfc3339(timestamp)
        .ok()?
        .with_timezone(&Local)
        .naive_local();
    match granularity {
        TimeGranularity::Daily => Some(TimeBucket::Day(dt.date())),
        TimeGranularity::Hourly => Some(TimeBucket::Hour(NaiveDateTime::new(
            dt.date(),
            NaiveTime::from_hms_opt(dt.hour(), 0, 0).unwrap_or(NaiveTime::default()),
        ))),
        TimeGranularity::Minute => Some(TimeBucket::Minute(NaiveDateTime::new(
            dt.date(),
            NaiveTime::from_hms_opt(dt.hour(), dt.minute(), 0).unwrap_or(NaiveTime::default()),
        ))),
    }
}

fn fill_time_buckets(
    by_time: &mut HashMap<TimeBucket, DailyUsage>,
    start: NaiveDateTime,
    end: NaiveDateTime,
    granularity: TimeGranularity,
) {
    match granularity {
        TimeGranularity::Daily => {
            let mut d = start.date();
            while d <= end.date() {
                let bucket = TimeBucket::Day(d);
                by_time.entry(bucket).or_insert_with(|| DailyUsage {
                    date: d.to_string(),
                    ..Default::default()
                });
                d += chrono::Duration::days(1);
            }
        }
        TimeGranularity::Hourly => {
            let mut current = NaiveDateTime::new(
                start.date(),
                NaiveTime::from_hms_opt(start.hour(), 0, 0).unwrap_or_default(),
            );
            while current <= end {
                let bucket = TimeBucket::Hour(current);
                by_time.entry(bucket).or_insert_with(|| DailyUsage {
                    date: format!("{} {:02}:00", current.date(), current.hour()),
                    ..Default::default()
                });
                current += chrono::Duration::hours(1);
            }
        }
        TimeGranularity::Minute => {
            let mut current = NaiveDateTime::new(
                start.date(),
                NaiveTime::from_hms_opt(start.hour(), start.minute(), 0).unwrap_or_default(),
            );
            while current <= end {
                let bucket = TimeBucket::Minute(current);
                by_time.entry(bucket).or_insert_with(|| DailyUsage {
                    date: format!(
                        "{} {:02}:{:02}",
                        current.date(),
                        current.hour(),
                        current.minute()
                    ),
                    ..Default::default()
                });
                current += chrono::Duration::minutes(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ModelAlias, ModelPricing, ModelRegistry, Provider, ProviderCapabilities, ProviderProtocol,
    };

    fn empty_registry() -> ModelRegistry {
        ModelRegistry { models: Vec::new() }
    }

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
            requested_model: None,
            status: 200,
            latency_ms: 100,
            error: None,
            outcome: crate::models::RequestOutcome::Ok,
            error_detail: None,
            input_tokens: Some(total / 2),
            output_tokens: Some(total / 2),
            total_tokens: Some(total),
            cache_read_tokens: Some(0),
            cache_write_tokens: Some(0),
            estimated_cost_usd: cost,
            conversation_key: None,
            client_session_id: None,
            thread_id: None,
            message_count: 1,
            turn_number: 1,
            is_multi_turn: false,
            upstream_connect_ms: None,
            ttft_ms: None,
        }
    }

    fn sample_provider() -> Provider {
        Provider {
            id: "p1".into(),
            name: "Test".into(),
            protocol: ProviderProtocol::OpenAiCompatible,
            base_url: "https://example.com".into(),
            models: vec![ModelAlias {
                registry_id: "gpt-4o".into(),
                tier: None,
                is_customized: true,
                pricing: Some(ModelPricing {
                    input_per_million: 1.0,
                    output_per_million: 1.0,
                    cache_read_per_million: None,
                    cache_write_per_million: None,
                }),
                max_context: None,
            }],
            capabilities: ProviderCapabilities::default(),
            enabled: true,
            has_api_key: true,
            proxy_url: None,
        }
    }

    #[test]
    fn summarizes_token_totals() {
        let summary = summarize_logs(&[sample_log(100, None, "gpt-4o"), sample_log(50, None, "gpt-4o")], &[], &empty_registry());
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
            &empty_registry(),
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

        let summary = summarize_logs(&[openai], &[], &empty_registry());
        assert_eq!(summary.by_model.len(), 1);
        assert_eq!(summary.by_model[0].label, "gpt-4o");
        assert_eq!(summary.totals.total_tokens, 100);

        let anthropic_only = summarize_logs(&[claude], &[], &empty_registry());
        assert_eq!(anthropic_only.by_model.len(), 1);
        assert_eq!(anthropic_only.by_model[0].label, "claude-sonnet-4");
    }

    #[test]
    fn summarizes_by_client_session_and_conversation() {
        let mut turn_one = sample_log(100, Some(0.1), "gpt-4o");
        turn_one.id = "t1".into();
        turn_one.timestamp = "2026-05-25T10:00:00Z".into();
        turn_one.client_session_id = Some("sess-a".into());
        turn_one.conversation_key = Some("conv-1".into());
        turn_one.workspace = Some("/tmp/project".into());

        let mut turn_two = sample_log(50, Some(0.05), "gpt-4o");
        turn_two.id = "t2".into();
        turn_two.timestamp = "2026-05-25T11:00:00Z".into();
        turn_two.client_session_id = Some("sess-a".into());
        turn_two.conversation_key = Some("conv-2".into());
        turn_two.workspace = Some("/tmp/project".into());

        let summary = summarize_logs(&[turn_one, turn_two], &[], &empty_registry());
        assert_eq!(summary.by_client_session.len(), 1);
        assert_eq!(summary.by_client_session[0].key, "sess-a");
        assert_eq!(summary.by_client_session[0].total_tokens, 150);
        assert_eq!(summary.by_client_session[0].conversation_count, 2);
        assert_eq!(
            summary.by_client_session[0].last_seen_at.as_deref(),
            Some("2026-05-25T11:00:00Z")
        );

        assert_eq!(summary.by_conversation.len(), 2);
        let conv_tokens: u64 = summary.by_conversation.iter().map(|item| item.total_tokens).sum();
        assert_eq!(conv_tokens, 150);
    }

    fn persisted_session(session_id: &str, last_seen_at: &str, total_tokens: u64) -> ClientSessionRecord {
        ClientSessionRecord {
            session_id: session_id.into(),
            client: Some("codex".into()),
            workspace: Some("/tmp/project".into()),
            profile_id: None,
            provider_id: Some("p1".into()),
            started_at: "2026-05-20T08:00:00Z".into(),
            last_seen_at: last_seen_at.into(),
            request_count: 3,
            input_tokens: total_tokens / 2,
            output_tokens: total_tokens / 2,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            total_tokens,
            estimated_cost_usd: 0.12,
            conversation_count: 2,
        }
    }

    #[test]
    fn merge_persisted_client_sessions_adds_missing_rows() {
        let mut turn = sample_log(100, Some(0.1), "gpt-4o");
        turn.client_session_id = Some("sess-live".into());
        turn.conversation_key = Some("conv-1".into());

        let mut summary = summarize_logs(&[turn], &[], &empty_registry());
        merge_persisted_client_sessions(
            &mut summary,
            &[
                persisted_session("sess-live", "2026-05-25T10:00:00Z", 999),
                persisted_session("sess-archived", "2026-05-18T09:00:00Z", 300),
            ],
        );

        assert_eq!(summary.by_client_session.len(), 2);

        let live = summary
            .by_client_session
            .iter()
            .find(|item| item.key == "sess-live")
            .expect("live session");
        assert!(!live.partial_history);
        assert_eq!(live.total_tokens, 100);

        let archived = summary
            .by_client_session
            .iter()
            .find(|item| item.key == "sess-archived")
            .expect("archived session");
        assert!(archived.partial_history);
        assert_eq!(archived.total_tokens, 300);
        assert_eq!(archived.conversation_count, 2);
    }

    #[test]
    fn merge_persisted_client_sessions_sorts_by_last_seen() {
        let mut summary = summarize_logs(&[], &[], &empty_registry());
        merge_persisted_client_sessions(
            &mut summary,
            &[
                persisted_session("sess-old", "2026-05-10T08:00:00Z", 50),
                persisted_session("sess-new", "2026-05-25T18:00:00Z", 80),
            ],
        );

        assert_eq!(summary.by_client_session[0].key, "sess-new");
        assert_eq!(summary.by_client_session[1].key, "sess-old");
    }

    fn persisted_conversation(
        conversation_key: &str,
        last_seen_at: &str,
        total_tokens: u64,
    ) -> ConversationRecord {
        ConversationRecord {
            conversation_key: conversation_key.into(),
            client: Some("codex".into()),
            workspace: Some("/tmp/project".into()),
            profile_id: None,
            provider_id: Some("p1".into()),
            client_session_id: Some("sess-a".into()),
            thread_id: Some(conversation_key.into()),
            started_at: "2026-05-20T08:00:00Z".into(),
            last_seen_at: last_seen_at.into(),
            request_count: 4,
            turn_count: 2,
            input_tokens: total_tokens / 2,
            output_tokens: total_tokens / 2,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            total_tokens,
            estimated_cost_usd: 0.08,
        }
    }

    #[test]
    fn merge_persisted_conversations_adds_missing_rows() {
        let mut turn = sample_log(100, Some(0.1), "gpt-4o");
        turn.conversation_key = Some("conv-live".into());

        let mut summary = summarize_logs(&[turn], &[], &empty_registry());
        merge_persisted_conversations(
            &mut summary,
            &[
                persisted_conversation("conv-live", "2026-05-25T10:00:00Z", 999),
                persisted_conversation("conv-archived", "2026-05-18T09:00:00Z", 200),
            ],
        );

        assert_eq!(summary.by_conversation.len(), 2);

        let live = summary
            .by_conversation
            .iter()
            .find(|item| item.key == "conv-live")
            .expect("live conversation");
        assert!(!live.partial_history);
        assert_eq!(live.total_tokens, 100);

        let archived = summary
            .by_conversation
            .iter()
            .find(|item| item.key == "conv-archived")
            .expect("archived conversation");
        assert!(archived.partial_history);
        assert_eq!(archived.total_tokens, 200);
    }

    #[test]
    fn merge_persisted_conversations_sorts_by_last_seen() {
        let mut summary = summarize_logs(&[], &[], &empty_registry());
        merge_persisted_conversations(
            &mut summary,
            &[
                persisted_conversation("conv-old", "2026-05-10T08:00:00Z", 50),
                persisted_conversation("conv-new", "2026-05-25T18:00:00Z", 80),
            ],
        );

        assert_eq!(summary.by_conversation[0].key, "conv-new");
        assert_eq!(summary.by_conversation[1].key, "conv-old");
    }

    #[test]
    fn hourly_gap_filling_fills_missing_hours() {
        let mut log1 = sample_log(100, None, "gpt-4o");
        log1.timestamp = "2026-05-26T08:15:00+08:00".into();
        let mut log2 = sample_log(50, None, "gpt-4o");
        log2.timestamp = "2026-05-26T14:30:00+08:00".into();

        let summary = summarize_logs_with_granularity(
            &[log1, log2],
            &[],
            &empty_registry(),
            TimeGranularity::Hourly,
            Some("2026-05-26T00:00:00+08:00"),
            Some("2026-05-26T16:00:00+08:00"),
        );

        // 00:00 through 16:00 = 17 hours
        assert_eq!(summary.daily.len(), 17);

        // Hours with activity should have requests
        let h08 = summary.daily.iter().find(|d| d.date.ends_with("08:00")).unwrap();
        assert_eq!(h08.request_count, 1);
        assert_eq!(h08.total_tokens, 100);

        let h14 = summary.daily.iter().find(|d| d.date.ends_with("14:00")).unwrap();
        assert_eq!(h14.request_count, 1);
        assert_eq!(h14.total_tokens, 50);

        // Empty hours should have zero requests
        let h00 = summary.daily.iter().find(|d| d.date.ends_with("00:00")).unwrap();
        assert_eq!(h00.request_count, 0);
        assert_eq!(h00.total_tokens, 0);
    }
}

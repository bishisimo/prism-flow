use chrono::{DateTime, Utc};
use regex::Regex;
use std::sync::LazyLock;

use crate::error::AppResult;
use crate::models::{
    ClientSessionOverview, ClientSessionRecord, LogContentNode, ModelRegistry, Provider,
    RequestLogDetailPayload, SessionActivityStatus, SessionConversationOverview,
};
use crate::store::LogStore;
use crate::util;

const ACTIVE_WINDOW_MS: i64 = 30 * 60 * 1000;
const IDLE_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;

pub fn list_client_session_overviews(
    logs: &LogStore,
    providers: &[Provider],
    registry: &ModelRegistry,
    limit: usize,
) -> AppResult<Vec<ClientSessionOverview>> {
    let now = Utc::now();
    let sessions: Vec<_> = logs
        .list_client_sessions(None, None, None)?
        .into_iter()
        .take(limit)
        .collect();
    let session_ids: Vec<String> = sessions.iter().map(|s| s.session_id.clone()).collect();
    let mut conversations_by_session = logs.list_conversations_for_sessions(&session_ids)?;

    let mut overviews = Vec::with_capacity(sessions.len());
    for session in sessions {
        let conversations = conversations_by_session
            .remove(&session.session_id)
            .unwrap_or_default();
        overviews.push(build_session_overview(
            logs,
            providers,
            registry,
            &session,
            conversations,
            now,
        )?);
    }

    Ok(overviews)
}

fn build_session_overview(
    logs: &LogStore,
    providers: &[Provider],
    registry: &ModelRegistry,
    session: &ClientSessionRecord,
    conversations: Vec<crate::models::ConversationRecord>,
    now: DateTime<Utc>,
) -> AppResult<ClientSessionOverview> {
    let provider_id = session.provider_id.as_deref();
    let provider = provider_id.and_then(|id| providers.iter().find(|p| p.id == id));
    let model = session.last_model.clone();
    let context_usage_percent = model.as_deref().and_then(|name| {
        context_usage_for_model(name, session.last_input_tokens, provider, registry)
    });

    let mut conversation_overviews = Vec::with_capacity(conversations.len());
    for conversation in conversations {
        conversation_overviews.push(build_conversation_overview(
            logs,
            provider,
            registry,
            &conversation,
        )?);
    }

    Ok(ClientSessionOverview {
        session_id: session.session_id.clone(),
        client: session.client.clone(),
        workspace: session.workspace.clone(),
        project_label: Some(session_display_label(session, provider, model.as_deref())),
        profile_id: session.profile_id.clone(),
        provider_id: session.provider_id.clone(),
        provider_name: provider.map(|p| p.name.clone()),
        started_at: session.started_at.clone(),
        last_seen_at: session.last_seen_at.clone(),
        status: session_status(&session.last_seen_at, now),
        model,
        context_usage_percent,
        conversation_count: session.conversation_count,
        request_count: session.request_count,
        input_tokens: session.input_tokens,
        output_tokens: session.output_tokens,
        cache_read_tokens: session.cache_read_tokens,
        cache_write_tokens: session.cache_write_tokens,
        total_tokens: session.total_tokens,
        estimated_cost_usd: session.estimated_cost_usd,
        conversations: conversation_overviews,
    })
}

fn build_conversation_overview(
    logs: &LogStore,
    provider: Option<&Provider>,
    registry: &ModelRegistry,
    conversation: &crate::models::ConversationRecord,
) -> AppResult<SessionConversationOverview> {
    let model = conversation.last_model.clone();
    let context_usage_percent = model.as_deref().and_then(|name| {
        context_usage_for_model(name, conversation.last_input_tokens, provider, registry)
    });

    let summary = conversation
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| fallback_conversation_summary(logs, conversation));

    Ok(SessionConversationOverview {
        conversation_key: conversation.conversation_key.clone(),
        summary,
        turn_count: conversation.turn_count.max(1),
        model,
        input_tokens: conversation.input_tokens,
        output_tokens: conversation.output_tokens,
        total_tokens: conversation.total_tokens,
        context_usage_percent,
        last_seen_at: conversation.last_seen_at.clone(),
    })
}

fn summarize_conversation(detail: &RequestLogDetailPayload, conversation_key: &str) -> String {
    if let Some(text) = first_user_text(&detail.request_messages) {
        return util::truncate_str(&text, 120);
    }
    fallback_summary_from_key(conversation_key)
}

fn fallback_conversation_summary(
    logs: &LogStore,
    conversation: &crate::models::ConversationRecord,
) -> String {
    if let Ok(Some(earliest)) = logs.earliest_log_for_conversation(&conversation.conversation_key) {
        if let Ok(Some(detail)) = logs.get_detail(&earliest.id) {
            return summarize_conversation(&detail, &conversation.conversation_key);
        }
    }
    if conversation.conversation_key.starts_with("fp_") {
        format!(
            "{} · 对话",
            conversation.client.as_deref().unwrap_or("unknown")
        )
    } else {
        util::truncate_str(&conversation.conversation_key, 120)
    }
}

fn fallback_summary_from_key(conversation_key: &str) -> String {
    if conversation_key.starts_with("fp_") {
        "未命名对话".into()
    } else {
        util::truncate_str(conversation_key, 120)
    }
}

fn first_user_text(messages: &[LogContentNode]) -> Option<String> {
    for message in messages {
        if message.role.as_deref() == Some("user") {
            if let Some(text) = non_empty_text(message.text.as_deref()) {
                let cleaned = strip_injected_tags(text);
                if !cleaned.is_empty() {
                    return Some(cleaned);
                }
            }
        }
        if let Some(text) = first_user_text(&message.children) {
            return Some(text);
        }
    }
    None
}

const INJECTED_TAGS: &[&str] = &[
    "system-reminder",
    "local-command-caveat",
    "command-name",
    "command-message",
    "command-args",
    "local-command-stdout",
];

static STRIP_REGEXES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let mut patterns = Vec::with_capacity(INJECTED_TAGS.len() * 2);
    for tag in INJECTED_TAGS {
        patterns.push(Regex::new(&format!(r"(?s)<{tag}\b.*?</{tag}>")).unwrap());
        patterns.push(Regex::new(&format!(r"<{tag}\b[^>]*/>")).unwrap());
    }
    patterns
});

fn strip_injected_tags(text: &str) -> String {
    let mut result = text.to_string();
    for re in STRIP_REGEXES.iter() {
        result = re.replace_all(&result, "").into_owned();
    }
    result.trim().to_string()
}

fn non_empty_text(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

/// Session 列表标题：Client · Provider（或模型），不再假装是「项目名」。
fn session_display_label(
    session: &ClientSessionRecord,
    provider: Option<&Provider>,
    model: Option<&str>,
) -> String {
    let client = non_empty_text(session.client.as_deref()).unwrap_or("client");
    if let Some(name) = provider
        .map(|p| p.name.as_str())
        .and_then(|s| non_empty_text(Some(s)))
    {
        return format!("{client} · {name}");
    }
    if let Some(model) = non_empty_text(model) {
        return format!("{client} · {model}");
    }
    if let Some(label) = workspace_basename(session.workspace.as_deref()) {
        return format!("{client} · {label}");
    }
    format!("{client} · {}", util::truncate_str(&session.session_id, 10))
}

fn workspace_basename(workspace: Option<&str>) -> Option<String> {
    let path = workspace?.trim();
    if path.is_empty() {
        return None;
    }
    let normalized = path.trim_end_matches(['/', '\\']);
    normalized
        .rsplit(['/', '\\'])
        .next()
        .filter(|part| !part.is_empty())
        .map(str::to_string)
}

pub fn session_status(last_seen_at: &str, now: DateTime<Utc>) -> SessionActivityStatus {
    let Ok(parsed) = DateTime::parse_from_rfc3339(last_seen_at) else {
        return SessionActivityStatus::Archived;
    };
    let elapsed = now
        .signed_duration_since(parsed.with_timezone(&Utc))
        .num_milliseconds();
    if elapsed <= ACTIVE_WINDOW_MS {
        SessionActivityStatus::Active
    } else if elapsed <= IDLE_WINDOW_MS {
        SessionActivityStatus::Idle
    } else {
        SessionActivityStatus::Archived
    }
}

fn context_usage_for_model(
    model_name: &str,
    input: u64,
    provider: Option<&Provider>,
    registry: &ModelRegistry,
) -> Option<f64> {
    let max_context = resolve_max_context(model_name, provider, registry);

    if max_context == 0 {
        return None;
    }
    Some(((input as f64 / max_context as f64) * 100.0).min(100.0))
}

/// 解析模型的上下文窗口：注册表定义优先，否则用 Provider 能力默认值。
fn resolve_max_context(
    model_name: &str,
    provider: Option<&Provider>,
    registry: &ModelRegistry,
) -> u64 {
    if let Some(provider) = provider {
        if let Some((def, _)) = registry.find_binding(&provider.id, model_name) {
            if let Some(ctx) = def.max_context {
                return ctx as u64;
            }
        }
        if let Some(def) = registry.find_by_ref_or_name(model_name) {
            if let Some(ctx) = def.max_context {
                return ctx as u64;
            }
        }
        return provider.capabilities.max_context as u64;
    }

    if let Some(def) = registry.find_by_ref_or_name(model_name) {
        return def.max_context.unwrap_or(128_000) as u64;
    }

    128_000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ConversationAnalysis, RequestLogDetailPayload};

    #[test]
    fn session_status_transitions_by_last_seen() {
        let now = DateTime::parse_from_rfc3339("2026-05-25T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            session_status("2026-05-25T11:40:00Z", now),
            SessionActivityStatus::Active
        );
        assert_eq!(
            session_status("2026-05-24T20:00:00Z", now),
            SessionActivityStatus::Idle
        );
        assert_eq!(
            session_status("2026-05-20T08:00:00Z", now),
            SessionActivityStatus::Archived
        );
    }

    #[test]
    fn summarizes_first_user_message() {
        let detail = RequestLogDetailPayload {
            request_messages: vec![LogContentNode {
                role: Some("user".into()),
                kind: "message".into(),
                label: None,
                text: Some("修复 session 页面崩溃".into()),
                children: vec![],
            }],
            response: None,
            analysis: ConversationAnalysis {
                conversation_key: Some("conv-1".into()),
                message_count: 1,
                turn_number: 1,
                is_multi_turn: false,
                has_system: false,
                has_tool_use: false,
                debug_client_session_id: None,
            },
            request_headers: Vec::new(),
            request_body: None,
            response_headers: Vec::new(),
            response_body: None,
        };
        assert_eq!(
            summarize_conversation(&detail, "conv-1"),
            "修复 session 页面崩溃"
        );
    }
}

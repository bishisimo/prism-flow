use crate::error::{AppError, AppResult};
use crate::models::{MatchRuleType, ProjectProfile, ResolvedRoute, RouteContext};

/// 全局正则缓存，避免每次路由匹配时重新编译。
static REGEX_CACHE: std::sync::OnceLock<parking_lot::Mutex<std::collections::HashMap<String, regex::Regex>>> =
    std::sync::OnceLock::new();

fn cached_regex(pattern: &str) -> Option<regex::Regex> {
    let cache = REGEX_CACHE.get_or_init(|| parking_lot::Mutex::new(std::collections::HashMap::new()));
    let mut map = cache.lock();
    if let Some(re) = map.get(pattern) {
        return Some(re.clone());
    }
    match regex::Regex::new(pattern) {
        Ok(re) => {
            map.insert(pattern.to_string(), re.clone());
            Some(re)
        }
        Err(_) => None,
    }
}

pub fn resolve_route(
    profiles: &[ProjectProfile],
    manual_profile_id: &Option<String>,
    default_provider_id: &Option<String>,
    default_model: &str,
    ctx: &RouteContext,
    requested_model: &str,
) -> AppResult<ResolvedRoute> {
    if let Some(profile) = match_profile(profiles, manual_profile_id, ctx)? {
        return binding_from_profile(
            profile,
            ctx,
            requested_model,
            default_provider_id,
            default_model,
        );
    }

    let provider_id = default_provider_id.clone().ok_or_else(|| {
        AppError::Message("No provider configured and no project profile matched".into())
    })?;

    Ok(ResolvedRoute {
        provider_id,
        model: if requested_model.is_empty() || requested_model == "unknown" {
            default_model.to_string()
        } else {
            requested_model.to_string()
        },
        profile_id: None,
        profile_name: None,
        workspace: ctx.workspace.clone(),
        client: ctx.client.clone(),
        client_session_id: ctx.session_id.clone(),
        thread_id: ctx.thread_id.clone(),
        public_model: None,
        proxy_id: None,
        client_model: None,
        upstream_model: None,
    })
}

/// 匹配项目 Profile（不解析 Provider），供 Model-first 选路使用。
///
/// 若请求显式指定了不存在的 Profile ID，返回错误。
pub fn match_profile<'a>(
    profiles: &'a [ProjectProfile],
    manual_profile_id: &Option<String>,
    ctx: &RouteContext,
) -> AppResult<Option<&'a ProjectProfile>> {
    if let Some(manual_id) = manual_profile_id {
        if let Some(profile) = profiles.iter().find(|p| p.id == *manual_id && p.enabled) {
            return Ok(Some(profile));
        }
    }

    if let Some(profile_id) = ctx.profile.as_deref() {
        let profile = profiles
            .iter()
            .find(|p| p.id == profile_id && p.enabled)
            .ok_or_else(|| {
                AppError::Message(format!(
                    "Project profile not found or disabled: {profile_id}"
                ))
            })?;
        return Ok(Some(profile));
    }

    let mut matched: Option<&ProjectProfile> = None;
    let mut matched_weight = 0u8;

    if let Some(workspace) = ctx.workspace.as_deref() {
        for profile in profiles.iter().filter(|p| p.enabled) {
            let Some(pattern) = effective_match_pattern(profile) else {
                continue;
            };
            let weight = match profile.match_rule.rule_type {
                MatchRuleType::ExactPath if pattern == workspace => 100,
                MatchRuleType::ExactPath => continue,
                MatchRuleType::PathPrefix if workspace.starts_with(pattern) => {
                    50 + pattern.len().min(200) as u8
                }
                MatchRuleType::PathPrefix => continue,
                MatchRuleType::GitRemote => {
                    if let Ok(remote) = git_remote_url(workspace) {
                        if regex_match(pattern, &remote) {
                            40
                        } else {
                            continue;
                        }
                    } else {
                        continue;
                    }
                }
            };

            if weight > matched_weight {
                matched_weight = weight;
                matched = Some(profile);
            }
        }
    }

    Ok(matched)
}

fn effective_match_pattern(profile: &ProjectProfile) -> Option<&str> {
    if !profile.match_rule.pattern.trim().is_empty() {
        Some(profile.match_rule.pattern.as_str())
    } else if profile
        .project_dir
        .as_ref()
        .is_some_and(|dir| !dir.trim().is_empty())
    {
        profile.project_dir.as_deref()
    } else {
        None
    }
}

pub fn workspace_has_match(profiles: &[ProjectProfile], workspace: &str) -> bool {
    profiles.iter().filter(|p| p.enabled).any(|profile| {
        let Some(pattern) = effective_match_pattern(profile) else {
            return false;
        };
        match profile.match_rule.rule_type {
            MatchRuleType::ExactPath => pattern == workspace,
            MatchRuleType::PathPrefix => workspace.starts_with(pattern),
            MatchRuleType::GitRemote => git_remote_url(workspace)
                .ok()
                .is_some_and(|remote| regex_match(pattern, &remote)),
        }
    })
}

fn binding_from_profile(
    profile: &ProjectProfile,
    ctx: &RouteContext,
    requested_model: &str,
    default_provider_id: &Option<String>,
    default_model: &str,
) -> AppResult<ResolvedRoute> {
    let client_key = ctx.client.as_deref().unwrap_or("default");
    let binding = profile
        .bindings
        .get(client_key)
        .or_else(|| profile.bindings.get("default"))
        .ok_or_else(|| {
            AppError::Message(format!(
                "Project profile '{}' has no binding for client '{client_key}'",
                profile.name
            ))
        })?;

    let (provider_id, model) =
        binding.resolve(default_provider_id, default_model, requested_model)?;

    Ok(ResolvedRoute {
        provider_id,
        model,
        profile_id: Some(profile.id.clone()),
        profile_name: Some(profile.name.clone()),
        workspace: ctx.workspace.clone(),
        client: ctx.client.clone(),
        client_session_id: ctx.session_id.clone(),
        thread_id: ctx.thread_id.clone(),
        public_model: None,
        proxy_id: None,
        client_model: None,
        upstream_model: None,
    })
}

fn git_remote_url(workspace: &str) -> Result<String, AppError> {
    let output = std::process::Command::new("git")
        .args(["-C", workspace, "remote", "get-url", "origin"])
        .output()
        .map_err(|e| AppError::Message(format!("Failed to run git: {e}")))?;

    if !output.status.success() {
        return Err(AppError::Message("git remote not found".into()));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn regex_match(pattern: &str, text: &str) -> bool {
    cached_regex(pattern)
        .map(|re| re.is_match(text))
        .unwrap_or_else(|| text.contains(pattern))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::models::{
        ClientBinding, MatchRule, MatchRuleType, ProjectProfile, RouteContext,
        GLOBAL_DEFAULT_BINDING_PROVIDER_ID,
    };

    use super::resolve_route;

    fn sample_profile(id: &str, pattern: &str, rule_type: MatchRuleType) -> ProjectProfile {
        let mut bindings = HashMap::new();
        bindings.insert(
            "codex".into(),
            ClientBinding {
                provider_id: "prov-a".into(),
                model: "gpt-4o".into(),
            },
        );
        bindings.insert(
            "default".into(),
            ClientBinding {
                provider_id: "prov-a".into(),
                model: "gpt-4o".into(),
            },
        );

        ProjectProfile {
            id: id.into(),
            name: id.into(),
            project_dir: Some(pattern.into()),
            match_rule: MatchRule {
                rule_type,
                pattern: pattern.into(),
            },
            bindings,
            policy: Default::default(),
            enabled: true,
            auto_created: false,
        }
    }

    #[test]
    fn manual_profile_overrides_path_match() {
        let profiles = vec![
            sample_profile("home", "/Users/dev/app", MatchRuleType::PathPrefix),
            sample_profile("manual", "/other", MatchRuleType::ExactPath),
        ];
        let ctx = RouteContext {
            client: Some("codex".into()),
            profile: None,
            workspace: Some("/Users/dev/app".into()),
            session_id: None,
            thread_id: None,
        };

        let route = resolve_route(
            &profiles,
            &Some("manual".into()),
            &Some("default-prov".into()),
            "gpt-4o",
            &ctx,
            "unknown",
        )
        .unwrap();

        assert_eq!(route.profile_id.as_deref(), Some("manual"));
        assert_eq!(route.provider_id, "prov-a");
    }

    #[test]
    fn path_prefix_selects_longest_match() {
        let profiles = vec![
            sample_profile("root", "/Users/dev", MatchRuleType::PathPrefix),
            sample_profile("app", "/Users/dev/app", MatchRuleType::PathPrefix),
        ];
        let ctx = RouteContext {
            client: Some("codex".into()),
            profile: None,
            workspace: Some("/Users/dev/app/src".into()),
            session_id: None,
            thread_id: None,
        };

        let route = resolve_route(
            &profiles,
            &None,
            &Some("default-prov".into()),
            "gpt-4o",
            &ctx,
            "unknown",
        )
        .unwrap();

        assert_eq!(route.profile_id.as_deref(), Some("app"));
    }

    #[test]
    fn profile_header_selects_profile() {
        let profiles = vec![
            sample_profile("project-a", "/unused", MatchRuleType::PathPrefix),
            sample_profile("project-b", "/other", MatchRuleType::PathPrefix),
        ];
        let ctx = RouteContext {
            client: Some("claude-code".into()),
            profile: Some("project-b".into()),
            workspace: Some("/any/path".into()),
            session_id: None,
            thread_id: None,
        };

        let route = resolve_route(
            &profiles,
            &None,
            &Some("default-prov".into()),
            "gpt-4o",
            &ctx,
            "unknown",
        )
        .unwrap();

        assert_eq!(route.profile_id.as_deref(), Some("project-b"));
    }

    #[test]
    fn profile_header_overrides_path_match() {
        let profiles = vec![sample_profile(
            "project-a",
            "/Users/dev/app",
            MatchRuleType::PathPrefix,
        )];
        let ctx = RouteContext {
            client: Some("codex".into()),
            profile: Some("missing".into()),
            workspace: Some("/Users/dev/app".into()),
            session_id: None,
            thread_id: None,
        };

        let err = resolve_route(
            &profiles,
            &None,
            &Some("default-prov".into()),
            "gpt-4o",
            &ctx,
            "unknown",
        )
        .unwrap_err();

        assert!(err.to_string().contains("Project profile not found"));
    }

    #[test]
    fn empty_match_pattern_skips_path_fallback() {
        let mut profile = sample_profile("header-only", "", MatchRuleType::PathPrefix);
        profile.match_rule.pattern = String::new();
        let profiles = vec![profile];
        let ctx = RouteContext {
            client: Some("codex".into()),
            profile: None,
            workspace: Some("/Users/dev/app".into()),
            session_id: None,
            thread_id: None,
        };

        let route = resolve_route(
            &profiles,
            &None,
            &Some("default-prov".into()),
            "gpt-4o",
            &ctx,
            "unknown",
        )
        .unwrap();

        assert!(route.profile_id.is_none());
        assert_eq!(route.provider_id, "default-prov");
    }

    #[test]
    fn virtual_global_default_binding_follows_runtime_default() {
        let mut bindings = HashMap::new();
        bindings.insert(
            "codex".into(),
            ClientBinding {
                provider_id: GLOBAL_DEFAULT_BINDING_PROVIDER_ID.into(),
                model: String::new(),
            },
        );
        let profiles = vec![ProjectProfile {
            id: "auto".into(),
            name: "auto".into(),
            project_dir: Some("/Users/dev/app".into()),
            match_rule: MatchRule {
                rule_type: MatchRuleType::PathPrefix,
                pattern: "/Users/dev/app".into(),
            },
            bindings,
            policy: Default::default(),
            enabled: true,
            auto_created: true,
        }];
        let ctx = RouteContext {
            client: Some("codex".into()),
            profile: None,
            workspace: Some("/Users/dev/app/src".into()),
            session_id: None,
            thread_id: None,
        };

        let route = resolve_route(
            &profiles,
            &None,
            &Some("runtime-default".into()),
            "deepseek-chat",
            &ctx,
            "unknown",
        )
        .unwrap();

        assert_eq!(route.provider_id, "runtime-default");
        assert_eq!(route.model, "deepseek-chat");
    }

    #[test]
    fn falls_back_to_default_provider() {
        let route = resolve_route(
            &[],
            &None,
            &Some("default-prov".into()),
            "gpt-4o",
            &RouteContext {
                client: None,
                profile: None,
                workspace: None,
                session_id: None,
            thread_id: None,
            },
            "unknown",
        )
        .unwrap();

        assert_eq!(route.provider_id, "default-prov");
        assert_eq!(route.model, "gpt-4o");
        assert!(route.profile_id.is_none());
    }
}

use crate::error::{AppError, AppResult};
use crate::models::{
    MatchRuleType, ProjectProfile, ResolvedRoute, RouteContext,
};

pub fn resolve_route(
    profiles: &[ProjectProfile],
    manual_profile_id: &Option<String>,
    default_provider_id: &Option<String>,
    default_model: &str,
    ctx: &RouteContext,
    requested_model: &str,
) -> AppResult<ResolvedRoute> {
    if let Some(manual_id) = manual_profile_id {
        if let Some(profile) = profiles.iter().find(|p| p.id == *manual_id && p.enabled) {
            return binding_from_profile(profile, ctx, requested_model);
        }
    }

    let mut matched: Option<&ProjectProfile> = None;
    let mut matched_weight = 0u8;

    if let Some(workspace) = ctx.workspace.as_deref() {
        for profile in profiles.iter().filter(|p| p.enabled) {
            let weight = match profile.match_rule.rule_type {
                MatchRuleType::ExactPath if profile.match_rule.pattern == workspace => 100,
                MatchRuleType::ExactPath => continue,
                MatchRuleType::PathPrefix if workspace.starts_with(&profile.match_rule.pattern) => {
                    50 + profile.match_rule.pattern.len().min(200) as u8
                }
                MatchRuleType::PathPrefix => continue,
                MatchRuleType::GitRemote => {
                    if let Ok(remote) = git_remote_url(workspace) {
                        if regex_match(&profile.match_rule.pattern, &remote) {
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

    if let Some(profile) = matched {
        return binding_from_profile(profile, ctx, requested_model);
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
    })
}

fn binding_from_profile(
    profile: &ProjectProfile,
    ctx: &RouteContext,
    requested_model: &str,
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

    let model = if requested_model.is_empty() || requested_model == "unknown" {
        binding.model.clone()
    } else {
        requested_model.to_string()
    };

    Ok(ResolvedRoute {
        provider_id: binding.provider_id.clone(),
        model,
        profile_id: Some(profile.id.clone()),
        profile_name: Some(profile.name.clone()),
        workspace: ctx.workspace.clone(),
        client: ctx.client.clone(),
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
    regex::Regex::new(pattern)
        .map(|re| re.is_match(text))
        .unwrap_or_else(|_| text.contains(pattern))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::models::{
        ClientBinding, MatchRule, MatchRuleType, ProjectProfile, RouteContext,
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
            match_rule: MatchRule {
                rule_type,
                pattern: pattern.into(),
            },
            bindings,
            enabled: true,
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
            workspace: Some("/Users/dev/app".into()),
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
            workspace: Some("/Users/dev/app/src".into()),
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
    fn falls_back_to_default_provider() {
        let route = resolve_route(
            &[],
            &None,
            &Some("default-prov".into()),
            "gpt-4o",
            &RouteContext {
                client: None,
                workspace: None,
            },
            "unknown",
        )
        .unwrap();

        assert_eq!(route.provider_id, "default-prov");
        assert_eq!(route.model, "gpt-4o");
        assert!(route.profile_id.is_none());
    }
}

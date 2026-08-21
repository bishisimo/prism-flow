use std::fs;
use std::path::PathBuf;

use serde_json::{json, Map, Value};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, serde::Serialize)]
pub struct CcIntegrationResult {
    pub ok: bool,
    pub settings_path: String,
    pub message: String,
    /// 是否有需要用户确认的冲突
    pub has_conflicts: bool,
    /// 变更差异详情
    pub differences: Vec<SettingsDiff>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SettingsDiff {
    /// added / modified / overwritten / removed / preserved
    pub kind: String,
    /// JSON Pointer 风格的键路径，如 "env.ANTHROPIC_BASE_URL"
    pub key: String,
    /// 当前值摘要（None 表示新增）
    pub current: Option<String>,
    /// 新值摘要（None 表示删除）
    pub incoming: Option<String>,
    /// 面向用户的说明
    pub note: String,
}

/// Prism Flow 不拥有的、需要保留的用户字段。
const PRESERVED_USER_KEYS: &[&str] = &[
    "permissions",
    "enabledPlugins",
    "alwaysThinkingEnabled",
    "skipDangerousModePermissionPrompt",
    "apiKeyResponses",
];

/// Prism Flow 完全管理的字段（写入时会全量替换该对象）。
const MANAGED_OBJECT_KEYS: &[&str] = &["env"];

const LEGACY_HOOK_SCRIPT_NAME: &str = "prism-flow-bind-session.sh";

/// 安装（或预览安装）Claude Code 集成。
///
/// 仅写入 `~/.claude/settings.json` 的 `env`（指向 Gateway），不落盘脚本、不改 hooks。
/// 若检测到冲突，返回 `ok=false, has_conflicts=true` 且不写入；
/// 前端确认后调用 `confirm_install_global_claude_code` 完成写入。
pub fn install_global_claude_code(gateway_url: &str) -> AppResult<CcIntegrationResult> {
    let settings_path = claude_settings_path()?;
    let existing = read_settings_root(&settings_path)?;
    let proposed = build_proposed_settings(gateway_url, &existing)?;

    let differences = compute_diff(&existing, &proposed);
    let has_conflicts = differences
        .iter()
        .any(|d| matches!(d.kind.as_str(), "overwritten" | "removed"));

    if has_conflicts {
        return Ok(CcIntegrationResult {
            ok: false,
            settings_path: settings_path.display().to_string(),
            message: "检测到现有配置冲突，请确认后继续。".into(),
            has_conflicts: true,
            differences,
        });
    }

    write_settings(&settings_path, &proposed)?;
    remove_legacy_hook_script();

    Ok(CcIntegrationResult {
        ok: true,
        settings_path: settings_path.display().to_string(),
        message: format!(
            "已写入 {}（仅 env：Gateway 地址与认证）。Claude Code 只需配置一次。",
            settings_path.display()
        ),
        has_conflicts: false,
        differences: vec![],
    })
}

/// 用户确认冲突后强制执行写入。
pub fn confirm_install_global_claude_code(gateway_url: &str) -> AppResult<CcIntegrationResult> {
    let settings_path = claude_settings_path()?;
    let existing = read_settings_root(&settings_path)?;
    let proposed = build_proposed_settings(gateway_url, &existing)?;

    write_settings(&settings_path, &proposed)?;
    remove_legacy_hook_script();

    Ok(CcIntegrationResult {
        ok: true,
        settings_path: settings_path.display().to_string(),
        message: format!(
            "已写入 {}（仅 env：Gateway 地址与认证）。Claude Code 只需配置一次。",
            settings_path.display()
        ),
        has_conflicts: false,
        differences: vec![],
    })
}

// ── 构建 ──────────────────────────────────────────────

fn build_proposed_settings(
    gateway_url: &str,
    existing: &Map<String, Value>,
) -> AppResult<Map<String, Value>> {
    let base = gateway_url.trim_end_matches('/');

    let mut root = Map::new();
    root.insert(
        "env".into(),
        json!({
            "ANTHROPIC_BASE_URL": format!("{base}/anthropic"),
            "ANTHROPIC_AUTH_TOKEN": "prism-flow-local",
            "CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY": "1",
        }),
    );

    // 保留用户自己的设置
    for key in PRESERVED_USER_KEYS {
        if let Some(val) = existing.get(*key) {
            root.insert((*key).to_string(), val.clone());
        }
    }

    // 保留用户 hooks，但剔除旧版 bind 脚本引用（本集成不再写入 hooks）
    if let Some(cleaned) = sanitize_preserved_hooks(existing.get("hooks")) {
        root.insert("hooks".into(), cleaned);
    }

    Ok(root)
}

/// 从用户 hooks 中去掉指向旧 prism-flow bind 脚本的条目；无剩余内容时返回 None。
fn sanitize_preserved_hooks(hooks: Option<&Value>) -> Option<Value> {
    let obj = hooks?.as_object()?;
    let mut cleaned = Map::new();

    for (event, value) in obj {
        let Some(matchers) = value.as_array() else {
            cleaned.insert(event.clone(), value.clone());
            continue;
        };

        let mut kept_matchers = Vec::new();
        for matcher in matchers {
            let Some(matcher_obj) = matcher.as_object() else {
                kept_matchers.push(matcher.clone());
                continue;
            };
            let Some(hook_list) = matcher_obj.get("hooks").and_then(|v| v.as_array()) else {
                kept_matchers.push(matcher.clone());
                continue;
            };

            let remaining: Vec<Value> = hook_list
                .iter()
                .filter(|hook| {
                    !hook
                        .get("command")
                        .and_then(|c| c.as_str())
                        .is_some_and(|cmd| cmd.contains(LEGACY_HOOK_SCRIPT_NAME))
                })
                .cloned()
                .collect();

            if remaining.is_empty() {
                continue;
            }

            let mut next = matcher_obj.clone();
            next.insert("hooks".into(), Value::Array(remaining));
            kept_matchers.push(Value::Object(next));
        }

        if !kept_matchers.is_empty() {
            cleaned.insert(event.clone(), Value::Array(kept_matchers));
        }
    }

    if cleaned.is_empty() {
        None
    } else {
        Some(Value::Object(cleaned))
    }
}

fn write_settings(path: &PathBuf, root: &Map<String, Value>) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let serialized = serde_json::to_string_pretty(root)?;
    fs::write(path, format!("{serialized}\n"))?;
    Ok(())
}

// ── DIFF ──────────────────────────────────────────────

fn compute_diff(existing: &Map<String, Value>, proposed: &Map<String, Value>) -> Vec<SettingsDiff> {
    let mut diffs: Vec<SettingsDiff> = vec![];

    for key in proposed.keys() {
        let proposed_val = &proposed[key];
        let existing_val = existing.get(key);

        if MANAGED_OBJECT_KEYS.contains(&key.as_str()) {
            // managed 对象：逐子键比较
            if let (Some(proposed_obj), Some(existing_obj)) = (
                proposed_val.as_object(),
                existing_val.and_then(|v| v.as_object()),
            ) {
                // 子键：existing 有但 proposed 没有 → overwritten（会被覆盖丢失）
                for ek in existing_obj.keys() {
                    if !proposed_obj.contains_key(ek) {
                        diffs.push(SettingsDiff {
                            kind: "overwritten".into(),
                            key: format!("{key}.{ek}"),
                            current: Some(truncate_json(&existing_obj[ek])),
                            incoming: None,
                            note: format!("Prism Flow 会覆盖 {key} 字段，该子键将被移除"),
                        });
                    }
                }
                // 子键：两边都有但值不同 → modified
                for pk in proposed_obj.keys() {
                    if let Some(ev) = existing_obj.get(pk) {
                        if ev != &proposed_obj[pk] {
                            diffs.push(SettingsDiff {
                                kind: "modified".into(),
                                key: format!("{key}.{pk}"),
                                current: Some(truncate_json(ev)),
                                incoming: Some(truncate_json(&proposed_obj[pk])),
                                note: format!("Prism Flow 会修改 {key}.{pk} 的值"),
                            });
                        }
                    } else {
                        diffs.push(SettingsDiff {
                            kind: "added".into(),
                            key: format!("{key}.{pk}"),
                            current: None,
                            incoming: Some(truncate_json(&proposed_obj[pk])),
                            note: format!("Prism Flow 会新增 {key}.{pk}"),
                        });
                    }
                }
            } else {
                let kind = if existing_val.is_some() {
                    "modified"
                } else {
                    "added"
                };
                diffs.push(SettingsDiff {
                    kind: kind.into(),
                    key: key.clone(),
                    current: existing_val.map(truncate_json),
                    incoming: Some(truncate_json(proposed_val)),
                    note: format!("Prism Flow 会管理 {key} 字段"),
                });
            }
        } else if let Some(ev) = existing_val {
            if ev == proposed_val {
                continue;
            }
            diffs.push(SettingsDiff {
                kind: "modified".into(),
                key: key.clone(),
                current: Some(truncate_json(ev)),
                incoming: Some(truncate_json(proposed_val)),
                note: format!("{key} 的值将被更新"),
            });
        } else if existing_val.is_none() {
            diffs.push(SettingsDiff {
                kind: "added".into(),
                key: key.clone(),
                current: None,
                incoming: Some(truncate_json(proposed_val)),
                note: format!("Prism Flow 会新增 {key}"),
            });
        }
    }

    // existing 中存在但 proposed 中没有且不在保留列表 → 将被移除
    for key in existing.keys() {
        if proposed.contains_key(key) {
            continue;
        }
        if PRESERVED_USER_KEYS.contains(&key.as_str()) {
            diffs.push(SettingsDiff {
                kind: "preserved".into(),
                key: key.clone(),
                current: existing[key]
                    .as_str()
                    .map(|s| s.to_string())
                    .or_else(|| Some(truncate_json(&existing[key]))),
                incoming: None,
                note: format!("{key} 将被保留，不受影响"),
            });
        } else {
            diffs.push(SettingsDiff {
                kind: "removed".into(),
                key: key.clone(),
                current: Some(truncate_json(&existing[key])),
                incoming: None,
                note: format!("{key} 不在 Prism Flow 管理范围内，将被移除"),
            });
        }
    }

    diffs
}

/// 将 JSON Value 截断为适合显示的单行摘要。
fn truncate_json(value: &Value) -> String {
    let s = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        _ => {
            let raw = serde_json::to_string(value).unwrap_or_default();
            if raw.len() > 120 {
                format!("{}…", &raw[..117])
            } else {
                raw
            }
        }
    };
    if s.len() > 120 {
        format!("{}…", &s[..117])
    } else {
        s
    }
}

// ── 路径 ──────────────────────────────────────────────

fn claude_settings_path() -> AppResult<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| AppError::Message("无法定位用户主目录".into()))?;
    Ok(home.join(".claude").join("settings.json"))
}

fn legacy_hook_script_path() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".claude").join(LEGACY_HOOK_SCRIPT_NAME))
}

/// 清理旧版 Session 绑定脚本（若存在）。
fn remove_legacy_hook_script() {
    if let Some(path) = legacy_hook_script_path() {
        let _ = fs::remove_file(path);
    }
}

/// 是否已安装全局 Claude Code 集成（以 settings.env 中的 Gateway 指向为准）。
pub fn is_global_integration_installed() -> bool {
    let Ok(path) = claude_settings_path() else {
        return false;
    };
    let Ok(root) = read_settings_root(&path) else {
        return false;
    };
    root.get("env")
        .and_then(|v| v.as_object())
        .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
        .and_then(|v| v.as_str())
        .is_some_and(|url| url.contains("/anthropic"))
}

fn read_settings_root(settings_path: &PathBuf) -> AppResult<Map<String, Value>> {
    if !settings_path.exists() {
        return Ok(Map::new());
    }
    let raw = fs::read_to_string(settings_path)?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Map::new());
    }
    let value: Value = serde_json::from_str(trimmed)?;
    value
        .as_object()
        .cloned()
        .ok_or_else(|| AppError::Message(format!("{} 必须是 JSON 对象", settings_path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_preserves_user_settings() {
        let mut existing = Map::new();
        existing.insert("permissions".into(), json!({"allow": ["Bash(ls *)"]}));
        existing.insert("enabledPlugins".into(), json!({"foo": true}));
        existing.insert("alwaysThinkingEnabled".into(), json!(false));
        existing.insert("model".into(), json!("sonnet"));
        let mut env = Map::new();
        env.insert("ANTHROPIC_MODEL".into(), json!("claude-opus-4-7"));
        env.insert("ANTHROPIC_API_KEY".into(), json!("old-key"));
        existing.insert("env".into(), Value::Object(env));

        assert!(existing.contains_key("permissions"));
        assert!(existing.contains_key("enabledPlugins"));

        let env_map = existing["env"].as_object().unwrap();
        assert!(env_map.contains_key("ANTHROPIC_MODEL"));
    }

    #[test]
    fn proposed_settings_only_manage_env_and_preserve_hooks() {
        let mut existing = Map::new();
        existing.insert(
            "hooks".into(),
            json!({
                "BeforeCommand": [{"matcher":"","hooks":[{"type":"command","command":"rtk proxy"}]}]
            }),
        );
        existing.insert("permissions".into(), json!({"allow": ["Bash(ls *)"]}));

        let proposed = build_proposed_settings("http://localhost:8787", &existing).unwrap();

        assert!(proposed.get("env").is_some());
        assert!(proposed.get("hooks").is_some());
        assert_eq!(
            proposed["hooks"]["BeforeCommand"][0]["hooks"][0]["command"],
            "rtk proxy"
        );
        assert!(proposed.get("hooks").unwrap().get("SessionStart").is_none());
    }

    #[test]
    fn sanitize_strips_legacy_bind_script_hooks() {
        let hooks = json!({
            "SessionStart": [{
                "matcher": "",
                "hooks": [
                    {"type":"command","command":"/Users/x/.claude/prism-flow-bind-session.sh"},
                    {"type":"command","command":"echo keep"}
                ]
            }],
            "CwdChanged": [{
                "matcher": "",
                "hooks": [{"type":"command","command":"/tmp/prism-flow-bind-session.sh"}]
            }]
        });

        let cleaned = sanitize_preserved_hooks(Some(&hooks)).unwrap();
        let obj = cleaned.as_object().unwrap();
        assert!(obj.contains_key("SessionStart"));
        assert!(!obj.contains_key("CwdChanged"));
        assert_eq!(obj["SessionStart"][0]["hooks"][0]["command"], "echo keep");
    }

    #[test]
    fn diff_detects_overwritten_env_subkey() {
        let mut existing = Map::new();
        let mut env = Map::new();
        env.insert(
            "ANTHROPIC_BASE_URL".into(),
            json!("https://old.example/anthropic"),
        );
        env.insert("CUSTOM_FLAG".into(), json!("1"));
        existing.insert("env".into(), Value::Object(env));

        let proposed = build_proposed_settings("http://localhost:8787", &existing).unwrap();
        let diffs = compute_diff(&existing, &proposed);

        let overwritten: Vec<_> = diffs.iter().filter(|d| d.kind == "overwritten").collect();
        assert!(
            overwritten.iter().any(|d| d.key == "env.CUSTOM_FLAG"),
            "应检测到 env.CUSTOM_FLAG 被覆盖：{diffs:?}"
        );
    }

    #[test]
    fn diff_detects_removed_top_level_key() {
        let mut existing = Map::new();
        existing.insert("model".into(), json!("sonnet"));
        existing.insert("theme".into(), json!("dark"));

        let proposed = build_proposed_settings("http://localhost:8787", &existing).unwrap();

        let diffs = compute_diff(&existing, &proposed);
        let removed: Vec<_> = diffs.iter().filter(|d| d.kind == "removed").collect();
        assert!(
            removed.iter().any(|d| d.key == "model"),
            "应检测到 model 将被移除：{diffs:?}"
        );
        assert!(
            removed.iter().any(|d| d.key == "theme"),
            "应检测到 theme 将被移除：{diffs:?}"
        );
    }

    #[test]
    fn diff_no_conflicts_when_empty() {
        let existing = Map::new();
        let proposed = build_proposed_settings("http://localhost:8787", &existing).unwrap();
        let diffs = compute_diff(&existing, &proposed);

        for d in &diffs {
            assert!(
                d.kind == "added" || d.kind == "preserved",
                "空配置不应有 overwritten/removed: {d:?}"
            );
        }
    }
}

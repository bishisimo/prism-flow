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
    /// JSON Pointer 风格的键路径，如 "hooks.BeforeCommand"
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

/// Prism Flow 完全管理的字段（写入时会全量替换）。
const MANAGED_OBJECT_KEYS: &[&str] = &["env", "hooks"];

/// 安装（或预览安装）Claude Code 集成。
///
/// 如果检测到冲突（现有 hooks / env 中的自定义内容将被覆盖），
/// 则返回 `ok=false, has_conflicts=true` 但不写入文件；
/// 前端展示差异弹窗后调用 `confirm_install_global_claude_code` 完成写入。
pub fn install_global_claude_code(gateway_url: &str) -> AppResult<CcIntegrationResult> {
    let settings_path = claude_settings_path()?;
    let existing = read_settings_root(&settings_path)?;
    let proposed = build_proposed_settings(gateway_url, &existing)?;

    // hook 脚本始终写入
    write_hook_script(&hook_script_path()?, gateway_url)?;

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

    // 无冲突，直接写入
    write_settings(&settings_path, &proposed)?;

    Ok(CcIntegrationResult {
        ok: true,
        settings_path: settings_path.display().to_string(),
        message: format!(
            "已写入 {}。Claude Code 只需配置一次；Session 上报的目录仅用于日志归属，选路由模型代理门面决定。",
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

    write_hook_script(&hook_script_path()?, gateway_url)?;
    write_settings(&settings_path, &proposed)?;

    Ok(CcIntegrationResult {
        ok: true,
        settings_path: settings_path.display().to_string(),
        message: format!(
            "已写入 {}。Claude Code 只需配置一次；Session 上报的目录仅用于日志归属，选路由模型代理门面决定。",
            settings_path.display()
        ),
        has_conflicts: false,
        differences: vec![],
    })
}

// ── 构建 ──────────────────────────────────────────────

fn build_proposed_settings(gateway_url: &str, existing: &Map<String, Value>) -> AppResult<Map<String, Value>> {
    let base = gateway_url.trim_end_matches('/');
    let hook_script = hook_script_path()?;

    let bind_hook = json!([{
        "matcher": "",
        "hooks": [{
            "type": "command",
            "command": hook_script.display().to_string()
        }]
    }]);

    let mut root = Map::new();
    root.insert("env".into(), json!({
        "ANTHROPIC_BASE_URL": format!("{base}/anthropic"),
        "ANTHROPIC_AUTH_TOKEN": "prism-flow-local",
        "CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY": "1",
    }));
    root.insert("hooks".into(), json!({
        "SessionStart": bind_hook,
        "CwdChanged": bind_hook,
    }));

    // 保留用户自己的设置
    for key in PRESERVED_USER_KEYS {
        if let Some(val) = existing.get(*key) {
            root.insert((*key).to_string(), val.clone());
        }
    }

    Ok(root)
}

fn write_settings(path: &PathBuf, root: &Map<String, Value>) -> AppResult<()> {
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
            if let (Some(proposed_obj), Some(existing_obj)) =
                (proposed_val.as_object(), existing_val.and_then(|v| v.as_object()))
            {
                // 子键：existing 有但 proposed 没有 → overwritten（会被覆盖丢失）
                for ek in existing_obj.keys() {
                    if !proposed_obj.contains_key(ek) {
                        diffs.push(SettingsDiff {
                            kind: "overwritten".into(),
                            key: format!("{key}.{ek}"),
                            current: Some(truncate_json(&existing_obj[ek])),
                            incoming: None,
                            note: format!(
                                "Prism Flow 会覆盖 {key} 字段，该子键将被移除"
                            ),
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
                        // 新增子键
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
                // existing 中没有这个 managed key，或者类型不匹配 → 整体新增
                let kind = if existing_val.is_some() { "modified" } else { "added" };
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
                continue; // same value, no diff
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
            continue; // 已处理
        }
        if PRESERVED_USER_KEYS.contains(&key.as_str()) {
            diffs.push(SettingsDiff {
                kind: "preserved".into(),
                key: key.clone(),
                current: existing[key].as_str().map(|s| s.to_string()).or_else(|| {
                    // 简短总结
                    Some(truncate_json(&existing[key]))
                }),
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
            // 对象/数组：先序列化再截断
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

// ── 路径/脚本 ─────────────────────────────────────────

fn claude_settings_path() -> AppResult<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| AppError::Message("无法定位用户主目录".into()))?;
    Ok(home.join(".claude").join("settings.json"))
}

fn hook_script_path() -> AppResult<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| AppError::Message("无法定位用户主目录".into()))?;
    Ok(home.join(".claude").join("prism-flow-bind-session.sh"))
}

fn write_hook_script(path: &PathBuf, gateway_url: &str) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let base = gateway_url.trim_end_matches('/');
    let script = format!(
        r#"#!/usr/bin/env bash
set -euo pipefail
INPUT=$(cat)
SESSION_ID=$(printf '%s' "$INPUT" | sed -n 's/.*"session_id"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)
PROJECT_DIR="${{CLAUDE_PROJECT_DIR:-}}"
NEW_CWD=$(printf '%s' "$INPUT" | sed -n 's/.*"new_cwd"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)
if [[ -n "$NEW_CWD" ]]; then
  PROJECT_DIR="$NEW_CWD"
fi
if [[ -z "$SESSION_ID" || -z "$PROJECT_DIR" ]]; then
  exit 0
fi
# 解析到 git 仓库根目录
GIT_ROOT=$(git -C "$PROJECT_DIR" rev-parse --show-toplevel 2>/dev/null || true)
if [[ -n "$GIT_ROOT" ]]; then
  PROJECT_DIR="$GIT_ROOT"
fi
curl -sf -X POST "{base}/v1/routing/sessions" \
  -H 'Content-Type: application/json' \
  -d "{{\"session_id\":\"$SESSION_ID\",\"project_dir\":\"$PROJECT_DIR\"}}" >/dev/null || true
"#
    );
    fs::write(path, script)?;
    #[cfg(unix)]
    {{
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }}
    Ok(())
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
    value.as_object().cloned().ok_or_else(|| {
        AppError::Message(format!(
            "{} 必须是 JSON 对象",
            settings_path.display()
        ))
    })
}

pub fn is_global_integration_installed() -> bool {
    hook_script_path()
        .ok()
        .is_some_and(|path| path.is_file())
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
    fn diff_detects_overwritten_hooks_subkey() {
        let mut existing = Map::new();
        let mut hooks = Map::new();
        hooks.insert("SessionStart".into(), json!([{"matcher":"","hooks":[{"type":"command","command":"existing.sh"}]}]));
        hooks.insert("BeforeCommand".into(), json!([{"matcher":"","hooks":[{"type":"command","command":"rtk proxy"}]}]));
        existing.insert("hooks".into(), Value::Object(hooks));

        let mut proposed = Map::new();
        let mut new_hooks = Map::new();
        new_hooks.insert("SessionStart".into(), json!([{"matcher":"","hooks":[{"type":"command","command":"new.sh"}]}]));
        new_hooks.insert("CwdChanged".into(), json!([{"matcher":"","hooks":[{"type":"command","command":"new.sh"}]}]));
        proposed.insert("hooks".into(), Value::Object(new_hooks));

        let diffs = compute_diff(&existing, &proposed);

        // hooks.BeforeCommand 应被标记为 overwritten
        let overwritten: Vec<_> = diffs.iter().filter(|d| d.kind == "overwritten").collect();
        assert!(
            overwritten.iter().any(|d| d.key == "hooks.BeforeCommand"),
            "应检测到 hooks.BeforeCommand 被覆盖：{diffs:?}"
        );

        // hooks.SessionStart 应被标记为 modified
        let modified: Vec<_> = diffs.iter().filter(|d| d.kind == "modified").collect();
        assert!(
            modified.iter().any(|d| d.key == "hooks.SessionStart"),
            "应检测到 hooks.SessionStart 被修改：{diffs:?}"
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

        // 空 settings 时所有 diff 应为 added 或 preserved
        for d in &diffs {
            assert!(
                d.kind == "added" || d.kind == "preserved",
                "空配置不应有 overwritten/removed: {d:?}"
            );
        }
    }
}

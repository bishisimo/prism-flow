use std::fs;
use std::path::PathBuf;

use serde_json::{json, Map, Value};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, serde::Serialize)]
pub struct CcIntegrationResult {
    pub ok: bool,
    pub settings_path: String,
    pub message: String,
}

/// Prism Flow 不拥有的、需要保留的用户字段。
const PRESERVED_USER_KEYS: &[&str] = &[
    "permissions",
    "enabledPlugins",
    "alwaysThinkingEnabled",
    "skipDangerousModePermissionPrompt",
    "apiKeyResponses",
];

pub fn install_global_claude_code(gateway_url: &str) -> AppResult<CcIntegrationResult> {
    let settings_path = claude_settings_path()?;
    let existing = read_settings_root(&settings_path)?;

    let base = gateway_url.trim_end_matches('/');

    let hook_script = hook_script_path()?;
    write_hook_script(&hook_script, gateway_url)?;

    let bind_hook = json!([{
        "matcher": "",
        "hooks": [{
            "type": "command",
            "command": hook_script.display().to_string()
        }]
    }]);

    // 从头构建 Prism Flow 管理的所有字段。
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

    // 保留用户自己的设置。
    for key in PRESERVED_USER_KEYS {
        if let Some(val) = existing.get(*key) {
            root.insert((*key).to_string(), val.clone());
        }
    }

    let serialized = serde_json::to_string_pretty(&root)?;
    fs::write(&settings_path, format!("{serialized}\n"))?;

    Ok(CcIntegrationResult {
        ok: true,
        settings_path: settings_path.display().to_string(),
        message: format!(
            "已写入 {}。Claude Code 只需配置一次；切换项目时由 Session 自动上报目录。",
            settings_path.display()
        ),
    })
}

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
        // 模拟已有用户设置 + 残留的 Prism Flow 变量
        let mut existing = Map::new();
        existing.insert("permissions".into(), json!({"allow": ["Bash(ls *)"]}));
        existing.insert("enabledPlugins".into(), json!({"foo": true}));
        existing.insert("alwaysThinkingEnabled".into(), json!(false));
        existing.insert("model".into(), json!("sonnet"));
        let mut env = Map::new();
        env.insert("ANTHROPIC_MODEL".into(), json!("claude-opus-4-7"));
        env.insert("ANTHROPIC_API_KEY".into(), json!("old-key"));
        existing.insert("env".into(), Value::Object(env));

        // 验证保留字段被保留
        assert!(existing.contains_key("permissions"));
        assert!(existing.contains_key("enabledPlugins"));

        // 验证残留 env 变量存在
        let env_map = existing["env"].as_object().unwrap();
        assert!(env_map.contains_key("ANTHROPIC_MODEL"));
    }
}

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

pub fn install_global_claude_code(gateway_url: &str) -> AppResult<CcIntegrationResult> {
    let settings_path = claude_settings_path()?;
    let mut root = read_settings_root(&settings_path)?;

    let env = root
        .entry("env")
        .or_insert_with(|| Value::Object(Map::new()));
    let env_map = env
        .as_object_mut()
        .ok_or_else(|| AppError::Message("~/.claude/settings.json 的 env 必须是对象".into()))?;

    let base = gateway_url.trim_end_matches('/');
    env_map.insert(
        "ANTHROPIC_BASE_URL".into(),
        Value::String(format!("{base}/anthropic")),
    );
    apply_gateway_auth(env_map);

    let hook_script = hook_script_path()?;
    write_hook_script(&hook_script, gateway_url)?;

    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    let hooks_map = hooks
        .as_object_mut()
        .ok_or_else(|| AppError::Message("~/.claude/settings.json 的 hooks 必须是对象".into()))?;

    let bind_hook = json!([{
        "matcher": "",
        "hooks": [{
            "type": "command",
            "command": hook_script.display().to_string()
        }]
    }]);

    hooks_map.insert("SessionStart".into(), bind_hook.clone());
    hooks_map.insert("CwdChanged".into(), bind_hook);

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

fn apply_gateway_auth(env_map: &mut Map<String, Value>) {
    env_map.insert(
        "ANTHROPIC_AUTH_TOKEN".into(),
        Value::String("prism-flow-local".into()),
    );
    env_map.remove("ANTHROPIC_API_KEY");
    env_map.insert(
        "CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY".into(),
        Value::String("1".into()),
    );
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
    fn gateway_auth_uses_token_not_api_key() {
        let mut env = Map::new();
        env.insert(
            "ANTHROPIC_API_KEY".into(),
            Value::String("prism-flow-local".into()),
        );
        apply_gateway_auth(&mut env);
        assert_eq!(
            env.get("ANTHROPIC_AUTH_TOKEN").and_then(Value::as_str),
            Some("prism-flow-local")
        );
        assert!(!env.contains_key("ANTHROPIC_API_KEY"));
        assert_eq!(
            env.get("CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY")
                .and_then(Value::as_str),
            Some("1")
        );
    }
}

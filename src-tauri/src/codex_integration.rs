use std::fs;
use std::path::PathBuf;

use crate::cc_integration::SettingsDiff;
use crate::error::{AppError, AppResult};

/// Codex 自定义 provider ID（不可使用内置保留 ID：openai / ollama / lmstudio）。
const PROVIDER_ID: &str = "prism-flow";
const PROVIDER_NAME: &str = "Prism Flow";
const LOCAL_API_KEY: &str = "prism-flow-local";
const WIRE_API: &str = "responses";
const CLIENT_HEADER: &str = "X-Prism-Flow-Client";
const CLIENT_VALUE: &str = "codex";

#[derive(Debug, Clone, serde::Serialize)]
pub struct CodexIntegrationResult {
    pub ok: bool,
    pub settings_path: String,
    pub message: String,
    /// 是否有需要用户确认的冲突
    pub has_conflicts: bool,
    /// 变更差异详情
    pub differences: Vec<SettingsDiff>,
}

fn codex_config_path() -> AppResult<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| AppError::Message("无法定位用户主目录".into()))?;
    Ok(home.join(".codex").join("config.toml"))
}

fn normalize_url(url: &str) -> String {
    url.trim_end_matches('/').to_string()
}

/// Gateway OpenAI 兼容根路径（含 `/v1`）。
fn gateway_v1_url(gateway_url: &str) -> String {
    format!("{}/v1", normalize_url(gateway_url))
}

fn build_provider_table(base_url: &str) -> toml::Value {
    let mut headers = toml::map::Map::new();
    headers.insert(
        CLIENT_HEADER.into(),
        toml::Value::String(CLIENT_VALUE.into()),
    );

    let mut table = toml::map::Map::new();
    table.insert("name".into(), toml::Value::String(PROVIDER_NAME.into()));
    table.insert("base_url".into(), toml::Value::String(base_url.to_string()));
    table.insert("wire_api".into(), toml::Value::String(WIRE_API.into()));
    table.insert(
        "experimental_bearer_token".into(),
        toml::Value::String(LOCAL_API_KEY.into()),
    );
    table.insert("http_headers".into(), toml::Value::Table(headers));
    toml::Value::Table(table)
}

fn read_config_root(path: &PathBuf) -> AppResult<toml::map::Map<String, toml::Value>> {
    if !path.exists() {
        return Ok(toml::map::Map::new());
    }
    let raw = fs::read_to_string(path)?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(toml::map::Map::new());
    }
    let value: toml::Value = toml::from_str(trimmed).map_err(|e| AppError::Toml(e.to_string()))?;
    value
        .as_table()
        .cloned()
        .ok_or_else(|| AppError::Message(format!("{} 必须是 TOML table", path.display())))
}

fn write_config(path: &PathBuf, root: &toml::map::Map<String, toml::Value>) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let serialized = toml::to_string_pretty(&toml::Value::Table(root.clone()))
        .map_err(|e| AppError::Toml(e.to_string()))?;
    fs::write(path, serialized)?;
    Ok(())
}

fn truncate_toml(value: &toml::Value) -> String {
    let raw = match value {
        toml::Value::String(s) => s.clone(),
        toml::Value::Integer(n) => n.to_string(),
        toml::Value::Float(n) => n.to_string(),
        toml::Value::Boolean(b) => b.to_string(),
        toml::Value::Datetime(d) => d.to_string(),
        _ => toml::to_string(value)
            .unwrap_or_default()
            .replace('\n', " "),
    };
    if raw.len() > 120 {
        format!("{}…", &raw[..117])
    } else {
        raw
    }
}

/// 计算将要写入的 managed 键相对现有配置的差异。
fn compute_diff(
    existing: &toml::map::Map<String, toml::Value>,
    target_base_url: &str,
) -> Vec<SettingsDiff> {
    let mut diffs = Vec::new();
    let proposed_provider = build_provider_table(target_base_url);

    match existing.get("model_provider").and_then(|v| v.as_str()) {
        None => diffs.push(SettingsDiff {
            kind: "added".into(),
            key: "model_provider".into(),
            current: None,
            incoming: Some(PROVIDER_ID.into()),
            note: "Prism Flow 会将默认 model_provider 设为 prism-flow".into(),
        }),
        Some(current) if current == PROVIDER_ID => {}
        Some(current) => diffs.push(SettingsDiff {
            kind: "overwritten".into(),
            key: "model_provider".into(),
            current: Some(current.to_string()),
            incoming: Some(PROVIDER_ID.into()),
            note: "现有默认 provider 将被切换为 prism-flow（内置 openai 等不受影响，可稍后改回）"
                .into(),
        }),
    }

    let existing_provider = existing
        .get("model_providers")
        .and_then(|v| v.as_table())
        .and_then(|t| t.get(PROVIDER_ID));

    match existing_provider {
        None => diffs.push(SettingsDiff {
            kind: "added".into(),
            key: format!("model_providers.{PROVIDER_ID}"),
            current: None,
            incoming: Some(truncate_toml(&proposed_provider)),
            note: "新增 Prism Flow 自定义 provider，指向 Gateway /v1".into(),
        }),
        Some(current) if current == &proposed_provider => {}
        Some(current) => diffs.push(SettingsDiff {
            kind: "modified".into(),
            key: format!("model_providers.{PROVIDER_ID}"),
            current: Some(truncate_toml(current)),
            incoming: Some(truncate_toml(&proposed_provider)),
            note: "更新 prism-flow provider 配置以匹配当前 Gateway".into(),
        }),
    }

    if let Some(legacy) = existing.get("base_url") {
        diffs.push(SettingsDiff {
            kind: "removed".into(),
            key: "base_url".into(),
            current: Some(truncate_toml(legacy)),
            incoming: None,
            note: "移除无效的顶层 base_url（Codex 不识别该键）".into(),
        });
    }

    diffs
}

/// 将 Prism Flow managed 键合并进现有配置，保留用户其它字段与其它 model_providers。
fn apply_integration(root: &mut toml::map::Map<String, toml::Value>, target_base_url: &str) {
    root.insert(
        "model_provider".into(),
        toml::Value::String(PROVIDER_ID.into()),
    );

    let providers = root
        .entry("model_providers".to_string())
        .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
    if let Some(table) = providers.as_table_mut() {
        table.insert(
            PROVIDER_ID.to_string(),
            build_provider_table(target_base_url),
        );
    }

    root.remove("base_url");
}

fn install_at_path(
    config_path: &PathBuf,
    gateway_url: &str,
    force: bool,
) -> AppResult<CodexIntegrationResult> {
    let target_base_url = gateway_v1_url(gateway_url);
    let existing = read_config_root(config_path)?;
    let differences = compute_diff(&existing, &target_base_url);
    let has_conflicts = differences
        .iter()
        .any(|d| matches!(d.kind.as_str(), "overwritten" | "removed"));

    if has_conflicts && !force {
        return Ok(CodexIntegrationResult {
            ok: false,
            settings_path: config_path.display().to_string(),
            message: "检测到现有配置冲突，请确认后继续。".into(),
            has_conflicts: true,
            differences,
        });
    }

    let mut root = existing;
    apply_integration(&mut root, &target_base_url);
    write_config(config_path, &root)?;

    Ok(CodexIntegrationResult {
        ok: true,
        settings_path: config_path.display().to_string(),
        message: format!(
            "已写入 {}（model_provider=prism-flow → {}）。内置 openai 登录不受影响。",
            config_path.display(),
            target_base_url
        ),
        has_conflicts: false,
        differences: vec![],
    })
}

/// 安装（或预览安装）Codex 集成。
///
/// 写入 `~/.codex/config.toml` 的自定义 `[model_providers.prism-flow]`，并将
/// `model_provider` 指向它。若会覆盖用户现有默认 provider 或清理无效 `base_url`，
/// 则返回冲突供前端确认；确认后调用 [`confirm_install_codex_integration`]。
pub fn install_codex_integration(gateway_url: &str) -> AppResult<CodexIntegrationResult> {
    install_at_path(&codex_config_path()?, gateway_url, false)
}

/// 用户确认冲突后强制写入 Codex 集成配置。
pub fn confirm_install_codex_integration(gateway_url: &str) -> AppResult<CodexIntegrationResult> {
    install_at_path(&codex_config_path()?, gateway_url, true)
}

/// 判断 Codex 是否已指向当前 Gateway 的 prism-flow provider。
pub fn is_codex_integration_installed(gateway_url: &str) -> bool {
    let config_path = match codex_config_path() {
        Ok(p) => p,
        Err(_) => return false,
    };
    let root = match read_config_root(&config_path) {
        Ok(r) => r,
        Err(_) => return false,
    };

    if root.get("model_provider").and_then(|v| v.as_str()) != Some(PROVIDER_ID) {
        return false;
    }

    let Some(provider) = root
        .get("model_providers")
        .and_then(|v| v.as_table())
        .and_then(|t| t.get(PROVIDER_ID))
        .and_then(|v| v.as_table())
    else {
        return false;
    };

    let Some(stored) = provider.get("base_url").and_then(|v| v.as_str()) else {
        return false;
    };

    normalize_url(stored) == gateway_v1_url(gateway_url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_config_path(name: &str) -> PathBuf {
        let n = TEMP_SEQ.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!("prism-flow-codex-{name}-{n}.toml"))
    }

    #[test]
    fn gateway_v1_url_appends_v1_once() {
        assert_eq!(
            gateway_v1_url("http://127.0.0.1:8787/"),
            "http://127.0.0.1:8787/v1"
        );
        assert_eq!(
            gateway_v1_url("http://127.0.0.1:8787"),
            "http://127.0.0.1:8787/v1"
        );
    }

    #[test]
    fn provider_table_uses_responses_and_client_header() {
        let table = build_provider_table("http://127.0.0.1:8787/v1");
        let t = table.as_table().unwrap();
        assert_eq!(
            t.get("wire_api").and_then(|v| v.as_str()),
            Some("responses")
        );
        assert_eq!(
            t.get("experimental_bearer_token").and_then(|v| v.as_str()),
            Some("prism-flow-local")
        );
        let headers = t.get("http_headers").and_then(|v| v.as_table()).unwrap();
        assert_eq!(
            headers.get("X-Prism-Flow-Client").and_then(|v| v.as_str()),
            Some("codex")
        );
    }

    #[test]
    fn fresh_install_writes_provider_without_conflict() {
        let path = temp_config_path("fresh");
        let _ = fs::remove_file(&path);

        let result = install_at_path(&path, "http://127.0.0.1:8787", false).unwrap();
        assert!(result.ok);
        assert!(!result.has_conflicts);

        let root = read_config_root(&path).unwrap();
        assert_eq!(
            root.get("model_provider").and_then(|v| v.as_str()),
            Some("prism-flow")
        );
        let provider = root
            .get("model_providers")
            .and_then(|v| v.as_table())
            .and_then(|t| t.get("prism-flow"))
            .and_then(|v| v.as_table())
            .unwrap();
        assert_eq!(
            provider.get("base_url").and_then(|v| v.as_str()),
            Some("http://127.0.0.1:8787/v1")
        );
        assert!(!root.contains_key("base_url"));

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn install_preserves_other_providers_and_keys() {
        let path = temp_config_path("preserve");
        fs::write(
            &path,
            r#"
model = "gpt-5"
approval_policy = "on-request"

[model_providers.azure]
name = "Azure"
base_url = "https://example.openai.azure.com/openai"
env_key = "AZURE_OPENAI_API_KEY"
"#,
        )
        .unwrap();

        let result = install_at_path(&path, "http://127.0.0.1:8787", false).unwrap();
        assert!(result.ok);

        let root = read_config_root(&path).unwrap();
        assert_eq!(root.get("model").and_then(|v| v.as_str()), Some("gpt-5"));
        assert!(root
            .get("model_providers")
            .and_then(|v| v.as_table())
            .unwrap()
            .contains_key("azure"));
        assert!(root
            .get("model_providers")
            .and_then(|v| v.as_table())
            .unwrap()
            .contains_key("prism-flow"));

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn overwriting_model_provider_requires_confirm() {
        let path = temp_config_path("conflict");
        fs::write(&path, "model_provider = \"ollama\"\n").unwrap();

        let preview = install_at_path(&path, "http://127.0.0.1:8787", false).unwrap();
        assert!(!preview.ok);
        assert!(preview.has_conflicts);
        assert!(preview
            .differences
            .iter()
            .any(|d| d.key == "model_provider" && d.kind == "overwritten"));

        // 未 force 时文件不变
        let root = read_config_root(&path).unwrap();
        assert_eq!(
            root.get("model_provider").and_then(|v| v.as_str()),
            Some("ollama")
        );

        let confirmed = install_at_path(&path, "http://127.0.0.1:8787", true).unwrap();
        assert!(confirmed.ok);
        let root = read_config_root(&path).unwrap();
        assert_eq!(
            root.get("model_provider").and_then(|v| v.as_str()),
            Some("prism-flow")
        );

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn legacy_base_url_is_conflict_and_removed_on_confirm() {
        let path = temp_config_path("legacy");
        fs::write(&path, "base_url = \"http://127.0.0.1:8787\"\n").unwrap();

        let preview = install_at_path(&path, "http://127.0.0.1:8787", false).unwrap();
        assert!(preview.has_conflicts);
        assert!(preview
            .differences
            .iter()
            .any(|d| d.key == "base_url" && d.kind == "removed"));

        let confirmed = install_at_path(&path, "http://127.0.0.1:8787", true).unwrap();
        assert!(confirmed.ok);
        let root = read_config_root(&path).unwrap();
        assert!(!root.contains_key("base_url"));

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn installed_check_matches_gateway_v1() {
        let path = temp_config_path("check");
        let _ = fs::remove_file(&path);
        install_at_path(&path, "http://127.0.0.1:8787", true).unwrap();

        // 通过 apply 后的内容验证判定逻辑的核心条件
        let root = read_config_root(&path).unwrap();
        assert_eq!(
            root.get("model_provider").and_then(|v| v.as_str()),
            Some("prism-flow")
        );
        let base = root
            .get("model_providers")
            .and_then(|v| v.as_table())
            .and_then(|t| t.get("prism-flow"))
            .and_then(|v| v.as_table())
            .and_then(|t| t.get("base_url"))
            .and_then(|v| v.as_str())
            .unwrap();
        assert_eq!(normalize_url(base), gateway_v1_url("http://127.0.0.1:8787"));

        let _ = fs::remove_file(&path);
    }
}

use std::fs;
use std::path::PathBuf;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, serde::Serialize)]
pub struct CodexIntegrationResult {
    pub ok: bool,
    pub settings_path: String,
    pub message: String,
}

fn codex_config_path() -> AppResult<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| AppError::Message("Cannot locate home directory".into()))?;
    Ok(home.join(".codex").join("config.toml"))
}

fn normalize_url(url: &str) -> String {
    url.trim_end_matches('/').to_string()
}

pub fn install_codex_integration(gateway_url: &str) -> AppResult<CodexIntegrationResult> {
    let config_path = codex_config_path()?;
    let target_url = normalize_url(gateway_url);

    let mut root = if config_path.exists() {
        let raw = fs::read_to_string(&config_path)?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            toml::Value::Table(toml::map::Map::new())
        } else {
            toml::from_str::<toml::Value>(trimmed)
                .map_err(|e| AppError::Toml(e.to_string()))?
        }
    } else {
        toml::Value::Table(toml::map::Map::new())
    };

    let table = root
        .as_table_mut()
        .ok_or_else(|| AppError::Message(format!("{} must be a TOML table", config_path.display())))?;

    table.insert("base_url".into(), toml::Value::String(target_url));

    if let Some(parent) = config_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let serialized = toml::to_string_pretty(&root).map_err(|e| AppError::Toml(e.to_string()))?;
    fs::write(&config_path, serialized)?;

    Ok(CodexIntegrationResult {
        ok: true,
        settings_path: config_path.display().to_string(),
        message: format!("已写入 {}", config_path.display()),
    })
}

pub fn is_codex_integration_installed(gateway_url: &str) -> bool {
    let config_path = match codex_config_path() {
        Ok(p) => p,
        Err(_) => return false,
    };

    if !config_path.exists() {
        return false;
    }

    let raw = match fs::read_to_string(&config_path) {
        Ok(r) => r,
        Err(_) => return false,
    };

    let root: toml::Value = match toml::from_str(raw.trim()) {
        Ok(v) => v,
        Err(_) => return false,
    };

    let table = match root.as_table() {
        Some(t) => t,
        None => return false,
    };

    let stored = match table.get("base_url").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return false,
    };

    normalize_url(stored) == normalize_url(gateway_url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_url_strips_trailing_slash() {
        assert_eq!(normalize_url("http://localhost:9000/"), "http://localhost:9000");
        assert_eq!(normalize_url("http://localhost:9000"), "http://localhost:9000");
    }
}

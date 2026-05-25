use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultMeta {
    pub version: u32,
    pub uses_master_password: bool,
    /// 主密码已存入本机钥匙串，应用启动时自动解锁。
    #[serde(default)]
    pub remember_unlock_in_keychain: bool,
}

impl Default for VaultMeta {
    fn default() -> Self {
        Self {
            version: 1,
            uses_master_password: false,
            remember_unlock_in_keychain: false,
        }
    }
}

impl VaultMeta {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("vault.meta.json")
    }

    pub fn load(data_dir: &Path) -> AppResult<Self> {
        let path = Self::path(data_dir);
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&path)?;
        serde_json::from_str(&raw).map_err(AppError::from)
    }

    pub fn save(&self, data_dir: &Path) -> AppResult<()> {
        fs::create_dir_all(data_dir)?;
        let raw = serde_json::to_string_pretty(self)?;
        fs::write(Self::path(data_dir), raw)?;
        Ok(())
    }
}

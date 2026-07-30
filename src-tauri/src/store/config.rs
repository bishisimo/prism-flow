use std::fs;
use std::path::PathBuf;

use parking_lot::RwLock;

use crate::error::AppResult;
use crate::models::{
    ensure_model_first_config, migrate_auto_created_global_default_bindings, migrate_config_v1_to_v2,
    AppConfig,
};

pub struct ConfigStore {
    path: PathBuf,
    inner: RwLock<AppConfig>,
}

impl ConfigStore {
    pub fn load(path: PathBuf) -> AppResult<Self> {
        let existed = path.exists();
        let mut config = if existed {
            let raw = fs::read_to_string(&path)?;
            // 一次性迁移：v1 → v2（model_ref + name 重构）
            if let Some(migrated) = migrate_config_v1_to_v2(&raw) {
                // 写回迁移后的 JSON，后续加载直接走新格式
                let tmp_path = path.with_extension("json.tmp");
                fs::write(&tmp_path, &migrated)?;
                fs::rename(&tmp_path, &path)?;
                serde_json::from_str(&migrated)?
            } else {
                serde_json::from_str(&raw)?
            }
        } else {
            AppConfig {
                version: 2,
                ..Default::default()
            }
        };
        migrate_auto_created_global_default_bindings(&mut config);
        ensure_model_first_config(&mut config);

        let store = Self {
            path,
            inner: RwLock::new(config),
        };
        if existed {
            let _ = store.persist();
        }
        Ok(store)
    }

    pub fn read<F, T>(&self, f: F) -> T
    where
        F: FnOnce(&AppConfig) -> T,
    {
        f(&self.inner.read())
    }

    pub fn write<F, T>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&mut AppConfig) -> AppResult<T>,
    {
        let result = f(&mut self.inner.write())?;
        self.persist()?;
        Ok(result)
    }

    pub fn persist(&self) -> AppResult<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_string_pretty(&*self.inner.read())?;
        let tmp_path = self.path.with_extension("json.tmp");
        fs::write(&tmp_path, &raw)?;
        fs::rename(&tmp_path, &self.path)?;
        Ok(())
    }
}

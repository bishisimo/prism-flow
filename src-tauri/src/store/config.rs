use std::fs;
use std::path::PathBuf;

use parking_lot::RwLock;

use crate::error::AppResult;
use crate::models::{migrate_auto_created_global_default_bindings, AppConfig};

pub struct ConfigStore {
    path: PathBuf,
    inner: RwLock<AppConfig>,
}

impl ConfigStore {
    pub fn load(path: PathBuf) -> AppResult<Self> {
        let mut config = if path.exists() {
            let raw = fs::read_to_string(&path)?;
            serde_json::from_str(&raw)?
        } else {
            AppConfig {
                version: 1,
                ..Default::default()
            }
        };
        migrate_auto_created_global_default_bindings(&mut config);

        let existed = path.exists();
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
        fs::write(&self.path, raw)?;
        Ok(())
    }
}

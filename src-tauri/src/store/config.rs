use std::fs;
use std::path::PathBuf;

use parking_lot::RwLock;

use crate::error::AppResult;
use crate::models::{normalize_client_bindings, AppConfig};

pub struct ConfigStore {
    path: PathBuf,
    inner: RwLock<AppConfig>,
}

impl ConfigStore {
    pub fn load(path: PathBuf) -> AppResult<Self> {
        let existed = path.exists();
        let mut config = if existed {
            let raw = fs::read_to_string(&path)?;
            serde_json::from_str(&raw)?
        } else {
            AppConfig {
                version: 2,
                ..Default::default()
            }
        };
        normalize_client_bindings(&mut config);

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

    /// Commit related route/group changes only after the complete file is persisted.
    pub fn write_transaction<F, T>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&mut AppConfig) -> AppResult<T>,
    {
        let mut current = self.inner.write();
        let mut next = current.clone();
        let result = f(&mut next)?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_string_pretty(&next)?;
        let tmp_path = self.path.with_extension("json.tmp");
        fs::write(&tmp_path, raw)?;
        fs::rename(&tmp_path, &self.path)?;
        *current = next;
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

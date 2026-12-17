use super::vault::{Header, Vault};
use crate::{
    error::{AppError, AppResult},
    models::VaultStatus,
};
use parking_lot::Mutex;
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};
use zeroize::{Zeroize, Zeroizing};

#[cfg(test)]
const KEYCHAIN_SERVICE: &str = "com.aiden.prism-flow.tests";
#[cfg(not(test))]
const KEYCHAIN_SERVICE: &str = "com.aiden.prism-flow";
const KEYCHAIN_ACCOUNT: &str = "vault-master-password";
static STORE: OnceLock<Mutex<State>> = OnceLock::new();
struct State {
    dir: PathBuf,
    header: Header,
    vault: Option<Vault>,
}
impl State {
    fn install(&mut self, vault: Vault) {
        self.header = vault.header;
        self.vault = Some(vault);
    }
    fn ready(&mut self) -> AppResult<&mut Vault> {
        if self.vault.is_none() {
            if self.header.master {
                return Err("凭证库已锁定，请前往「设置 → 安全与凭证」输入主密码解锁".into());
            }
            self.install(Vault::open(&self.dir, None)?);
        }
        self.vault.as_mut().ok_or_else(|| "凭证库尚未就绪".into())
    }
    fn rekey(&mut self, current: Option<&str>, new: Option<&str>) -> AppResult<()> {
        if self.header.master != current.is_some() {
            return Err("当前凭证库模式不匹配".into());
        }
        if new.is_some_and(str::is_empty) {
            return Err("新主密码不能为空".into());
        }
        let old = Vault::open(&self.dir, current)?;
        if self.header.remember {
            clear_keychain_password()?;
        }
        let vault = Vault::create(&self.dir, new, false, old.records)?;
        self.install(vault);
        Ok(())
    }
    fn update(&mut self, id: &str, value: Option<&str>) -> AppResult<()> {
        let dir = self.dir.clone();
        let vault = self.ready()?;
        let previous = vault.records.clone();
        vault.records.retain_mut(|pair| {
            if pair.0 == id {
                pair.zeroize();
                false
            } else {
                true
            }
        });
        if let Some(value) = value {
            vault.records.push((id.to_owned(), value.to_owned()))
        }
        if let Err(e) = vault.save(&dir) {
            vault.records = previous;
            return Err(e);
        }
        Ok(())
    }
}
fn state() -> AppResult<parking_lot::MutexGuard<'static, State>> {
    STORE
        .get()
        .map(Mutex::lock)
        .ok_or_else(|| "凭证库未初始化".into())
}

pub struct SecretStore;
impl SecretStore {
    pub fn init(dir: &Path) -> AppResult<()> {
        std::fs::create_dir_all(dir)?;
        let header = Header::load(dir)?;
        STORE
            .set(Mutex::new(State {
                dir: dir.to_owned(),
                header,
                vault: None,
            }))
            .map_err(|_| "凭证库已初始化".into())
    }
    pub fn warm_up_device_vault() -> AppResult<()> {
        let mut s = state()?;
        if !s.header.master {
            s.ready()?;
        }
        Ok(())
    }
    pub fn needs_device_warm_up() -> bool {
        state().is_ok_and(|s| !s.header.master)
    }
    pub fn is_vault_ready() -> bool {
        state().is_ok_and(|s| s.vault.is_some())
    }
    pub fn status() -> VaultStatus {
        let (h, ready) = state()
            .map(|s| (s.header, s.vault.is_some()))
            .unwrap_or_default();
        VaultStatus {
            locked: h.master && !ready,
            uses_master_password: h.master,
            ready,
            remember_unlock_in_keychain: h.remember,
        }
    }
    pub fn try_keychain_auto_unlock() -> AppResult<()> {
        let mut s = state()?;
        if s.header.master && s.header.remember {
            let password = Zeroizing::new(load_keychain_password()?);
            let v = Vault::open(&s.dir, Some(&password))?;
            s.install(v);
        }
        Ok(())
    }
    pub fn unlock(password: &str, remember: bool) -> AppResult<()> {
        let mut s = state()?;
        if !s.header.master {
            return Err("当前未启用主密码".into());
        }
        let password = password.trim();
        let mut vault = Vault::open(&s.dir, Some(password))?;
        if remember {
            store_keychain_password(password)?
        } else if s.header.remember {
            clear_keychain_password()?
        }
        if vault.header.remember != remember {
            vault.header.remember = remember;
            vault.save(&s.dir)?;
        }
        s.install(vault);
        Ok(())
    }
    pub fn lock() -> AppResult<()> {
        let mut s = state()?;
        if !s.header.master {
            return Err("未启用主密码时无需锁定".into());
        }
        s.vault = None;
        Ok(())
    }
    pub fn disable_master_password(password: &str) -> AppResult<()> {
        state()?.rekey(Some(password.trim()), None)
    }
    pub fn set_master_password(new: &str) -> AppResult<()> {
        state()?.rekey(None, Some(new.trim()))
    }
    pub fn change_master_password(current: &str, new: &str) -> AppResult<()> {
        state()?.rekey(Some(current.trim()), Some(new.trim()))
    }
    pub fn set_api_key(id: &str, key: &str) -> AppResult<()> {
        state()?.update(id, Some(key))
    }
    pub fn delete_api_key(id: &str) -> AppResult<()> {
        state()?.update(id, None)
    }
    pub fn get_api_key(id: &str) -> AppResult<String> {
        state()?
            .ready()?
            .records
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| "尚未配置 API Key，请编辑该 Provider 填写密钥并保存".into())
    }
    pub fn has_api_key(id: &str) -> bool {
        state().is_ok_and(|s| {
            s.vault
                .as_ref()
                .is_some_and(|v| v.records.iter().any(|(k, v)| k == id && !v.is_empty()))
        })
    }
}
fn store_keychain_password(password: &str) -> AppResult<()> {
    keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
        .map_err(|err| AppError::Message(format!("无法访问本机钥匙串: {err}")))?
        .set_password(password)
        .map_err(|err| AppError::Message(format!("无法保存到本机钥匙串: {err}")))
}

fn load_keychain_password() -> AppResult<String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
        .map_err(|err| AppError::Message(format!("无法访问本机钥匙串: {err}")))?
        .get_password()
        .map_err(|err| AppError::Message(format!("无法从本机钥匙串读取主密码: {err}")))
}

fn clear_keychain_password() -> AppResult<()> {
    match keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
        .and_then(|entry| entry.delete_credential())
    {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(AppError::Message(format!(
            "无法清除本机保存的主密码: {err}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_data_dir(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        std::env::temp_dir().join(format!("prism-flow-{name}-{nanos}"))
    }

    #[test]
    fn failed_write_preserves_cached_key() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), None).unwrap();
        let mut state = State {
            header: vault.header,
            vault: Some(vault),
            dir: dir.path().into(),
        };
        state.update("a", Some("original")).unwrap();
        state.dir = dir.path().join("missing");
        assert!(state.update("a", Some("replacement")).is_err());
        assert_eq!(state.ready().unwrap().records[0].1, "original");
        assert_eq!(
            Vault::open(dir.path(), None).unwrap().records[0].1,
            "original"
        );
    }

    #[test]
    fn secret_lifecycle() {
        let dir = temp_data_dir("secrets");
        SecretStore::init(&dir).expect("init");
        SecretStore::warm_up_device_vault().expect("warm up");
        SecretStore::set_api_key("provider-a", "sk-test").expect("set");
        assert!(SecretStore::has_api_key("provider-a"));
        assert_eq!(
            SecretStore::get_api_key("provider-a").expect("get"),
            "sk-test"
        );

        SecretStore::set_master_password("secret-pass").expect("set master password");
        let status = SecretStore::status();
        assert!(status.uses_master_password);
        assert!(!status.locked);

        SecretStore::lock().expect("lock");
        assert!(SecretStore::status().locked);
        assert!(SecretStore::get_api_key("provider-a").is_err());

        SecretStore::unlock("secret-pass", false).expect("unlock");
        assert_eq!(
            SecretStore::get_api_key("provider-a").expect("get after unlock"),
            "sk-test"
        );

        assert!(SecretStore::change_master_password("wrong", "new").is_err());
        SecretStore::change_master_password("secret-pass", "new").unwrap();
        SecretStore::lock().unwrap();
        assert!(SecretStore::unlock("secret-pass", false).is_err());
        SecretStore::disable_master_password("new").unwrap();
        assert!(!SecretStore::status().uses_master_password);
        assert_eq!(Vault::open(&dir, None).unwrap().records[0].1, "sk-test");

        SecretStore::delete_api_key("provider-a").expect("delete");
        assert!(!SecretStore::has_api_key("provider-a"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

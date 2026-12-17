use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use parking_lot::{Mutex, RwLock};

use iota_stronghold::ClientError;

use crate::error::{AppError, AppResult};
use crate::models::VaultStatus;
use crate::store::stronghold_vault::{self, StrongholdVault, VaultError, VaultKeyMode};
use crate::store::vault_meta::VaultMeta;

#[cfg(test)]
const KEYCHAIN_SERVICE: &str = "com.aiden.prism-flow.tests";
#[cfg(not(test))]
const KEYCHAIN_SERVICE: &str = "com.aiden.prism-flow";
const KEYCHAIN_ACCOUNT: &str = "vault-master-password";

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static META: OnceLock<RwLock<VaultMeta>> = OnceLock::new();
static VAULT: OnceLock<Mutex<VaultSlot>> = OnceLock::new();

enum VaultSlot {
    /// 设备密钥模式：启动后尚未加载快照，在后台或首次访问时打开。
    Uninitialized,
    Unlocked(StrongholdVault),
    Locked,
    Failed(String),
}

pub struct SecretStore;

impl SecretStore {
    pub fn init(data_dir: &Path) -> AppResult<()> {
        stronghold_vault::configure_snapshot_encryption().map_err(map_vault_error)?;
        std::fs::create_dir_all(data_dir)?;
        let _ = DATA_DIR.set(data_dir.to_path_buf());

        let meta = VaultMeta::load(data_dir)?;
        let _ = META.set(RwLock::new(meta.clone()));

        let slot = if meta.uses_master_password {
            VaultSlot::Locked
        } else {
            VaultSlot::Uninitialized
        };
        let _ = VAULT
            .set(Mutex::new(slot))
            .map_err(|_| AppError::Message("密钥库已初始化".into()))?;
        Ok(())
    }

    /// 在后台预热设备密钥 vault，避免首次读写密钥时阻塞 UI。
    pub fn warm_up_device_vault() -> AppResult<()> {
        if meta_snapshot().uses_master_password {
            return Ok(());
        }
        let mut slot = vault_slot()?;
        open_device_vault_slot(&mut slot)
    }

    pub fn needs_device_warm_up() -> bool {
        !meta_snapshot().uses_master_password
    }

    pub fn is_vault_ready() -> bool {
        VAULT
            .get()
            .is_some_and(|vault| matches!(*vault.lock(), VaultSlot::Unlocked(_)))
    }

    pub fn status() -> VaultStatus {
        let meta = meta_snapshot();
        let (locked, ready) = VAULT
            .get()
            .map(|vault| match &*vault.lock() {
                VaultSlot::Locked => (true, false),
                VaultSlot::Uninitialized | VaultSlot::Failed(_) => {
                    (meta.uses_master_password, false)
                }
                VaultSlot::Unlocked(_) => (false, true),
            })
            .unwrap_or((true, false));
        VaultStatus {
            locked,
            uses_master_password: meta.uses_master_password,
            ready,
            remember_unlock_in_keychain: meta.remember_unlock_in_keychain,
        }
    }

    /// 应用启动时，若用户已授权将主密码存入本机钥匙串，则自动解锁。
    pub fn try_keychain_auto_unlock() -> AppResult<()> {
        let meta = meta_snapshot();
        if !meta.uses_master_password || !meta.remember_unlock_in_keychain {
            return Ok(());
        }
        let password = load_keychain_password()?;
        Self::unlock(&password, false)
    }

    pub fn unlock(master_password: &str, remember_in_keychain: bool) -> AppResult<()> {
        let data_dir = data_dir()?;
        let meta = meta_snapshot();
        if !meta.uses_master_password {
            return Err(AppError::Message(
                "当前未启用主密码，凭证库已自动解锁".into(),
            ));
        }

        let vault = open_vault(
            &data_dir,
            VaultKeyMode::MasterPassword(master_password.trim()),
        )?;

        let mut slot = vault_slot()?;
        *slot = VaultSlot::Unlocked(vault);

        if remember_in_keychain {
            store_keychain_password(master_password.trim())?;
            let mut meta = meta_snapshot();
            meta.remember_unlock_in_keychain = true;
            save_meta(&meta)?;
        } else {
            clear_keychain_password()?;
            let mut meta = meta_snapshot();
            meta.remember_unlock_in_keychain = false;
            save_meta(&meta)?;
        }
        Ok(())
    }

    /// 关闭主密码，改回设备密钥模式（本机自动解锁，无需每次输入）。
    pub fn disable_master_password(
        current_password: &str,
        provider_ids: &[String],
    ) -> AppResult<()> {
        let meta = meta_snapshot();
        if !meta.uses_master_password {
            return Err(AppError::Message("当前已是设备密钥模式".into()));
        }

        Self::unlock(current_password, false)?;
        let keys = export_provider_keys(provider_ids)?;
        let data_dir = data_dir()?;
        let (vault_path, _) = stronghold_vault::default_vault_paths(&data_dir);
        if vault_path.exists() {
            std::fs::remove_file(&vault_path).map_err(AppError::from)?;
        }

        let vault = open_vault(&data_dir, VaultKeyMode::Device)?;
        let client = vault.client().map_err(map_vault_error)?;
        for (provider_id, api_key) in keys {
            let key = Self::record_key(&provider_id);
            client
                .store()
                .insert(key, api_key.as_bytes().to_vec(), None)
                .map_err(map_client_error)?;
        }
        vault.save().map_err(map_vault_error)?;
        persist_unlocked_vault(vault)?;

        clear_keychain_password()?;
        let mut meta = meta_snapshot();
        meta.uses_master_password = false;
        meta.remember_unlock_in_keychain = false;
        save_meta(&meta)?;
        Ok(())
    }

    pub fn lock() -> AppResult<()> {
        let meta = meta_snapshot();
        if !meta.uses_master_password {
            return Err(AppError::Message("未启用主密码时无需锁定".into()));
        }
        Self::with_store(|vault| {
            vault.save().map_err(map_vault_error)?;
            Ok(())
        })?;
        let mut slot = vault_slot()?;
        *slot = VaultSlot::Locked;
        Ok(())
    }

    pub fn set_master_password(new_password: &str, provider_ids: &[String]) -> AppResult<()> {
        let trimmed = new_password.trim();
        if trimmed.is_empty() {
            return Err(AppError::Message("主密码不能为空".into()));
        }

        let data_dir = data_dir()?;
        let mut meta = meta_snapshot();
        if meta.uses_master_password {
            return Err(AppError::Message("已启用主密码，请使用更改主密码".into()));
        }

        let keys = export_provider_keys(provider_ids)?;
        let vault = open_with_master_password(&data_dir, trimmed, &keys)?;
        persist_unlocked_vault(vault)?;

        meta.uses_master_password = true;
        meta.remember_unlock_in_keychain = false;
        save_meta(&meta)?;
        clear_keychain_password()?;
        Ok(())
    }

    pub fn change_master_password(
        current_password: &str,
        new_password: &str,
        provider_ids: &[String],
    ) -> AppResult<()> {
        let current = current_password.trim();
        let new_password = new_password.trim();
        if new_password.is_empty() {
            return Err(AppError::Message("新主密码不能为空".into()));
        }

        let meta = meta_snapshot();
        if !meta.uses_master_password {
            return Err(AppError::Message("尚未设置主密码".into()));
        }

        Self::unlock(current, false)?;
        let keys = export_provider_keys(provider_ids)?;
        let data_dir = data_dir()?;
        let vault = open_with_master_password(&data_dir, new_password, &keys)?;
        persist_unlocked_vault(vault)?;
        Ok(())
    }

    pub fn set_api_key(provider_id: &str, api_key: &str) -> AppResult<()> {
        Self::with_store(|vault| {
            let client = vault.client().map_err(map_vault_error)?;
            let key = Self::record_key(provider_id);
            client
                .store()
                .insert(key, api_key.as_bytes().to_vec(), None)
                .map_err(map_client_error)?;
            vault.save().map_err(map_vault_error)?;
            Ok(())
        })
    }

    pub fn get_api_key(provider_id: &str) -> AppResult<String> {
        Self::with_store(|vault| {
            let client = vault.client().map_err(map_vault_error)?;
            let key = Self::record_key(provider_id);
            let bytes = client
                .store()
                .get(&key)
                .map_err(map_client_error)?
                .ok_or_else(|| {
                    AppError::Message("尚未配置 API Key，请编辑该 Provider 填写密钥并保存".into())
                })?;
            String::from_utf8(bytes).map_err(|_| AppError::Message("密钥数据无效".into()))
        })
    }

    /// 查询是否已保存 API Key。vault 尚未加载完成时返回 false，不阻塞 UI 去解密快照。
    pub fn has_api_key(provider_id: &str) -> bool {
        let Ok(slot) = vault_slot() else {
            return false;
        };
        let VaultSlot::Unlocked(vault) = &*slot else {
            return false;
        };
        Self::store_has_api_key(vault, provider_id).unwrap_or(false)
    }

    fn store_has_api_key(vault: &StrongholdVault, provider_id: &str) -> AppResult<bool> {
        let client = vault.client().map_err(map_vault_error)?;
        let key = Self::record_key(provider_id);
        match client.store().contains_key(&key) {
            Ok(true) => {
                let has_value = client
                    .store()
                    .get(&key)
                    .ok()
                    .and_then(|value| value)
                    .map(|bytes| !bytes.is_empty())
                    .unwrap_or(false);
                Ok(has_value)
            }
            Ok(false) => Ok(false),
            Err(err) => Err(map_client_error(err)),
        }
    }

    pub fn delete_api_key(provider_id: &str) -> AppResult<()> {
        Self::with_store(|vault| {
            let client = vault.client().map_err(map_vault_error)?;
            let key = Self::record_key(provider_id);
            let _ = client.store().delete(&key).map_err(map_client_error)?;
            vault.save().map_err(map_vault_error)?;
            Ok(())
        })
    }

    fn with_store<F, T>(operation: F) -> AppResult<T>
    where
        F: FnOnce(&StrongholdVault) -> AppResult<T>,
    {
        let mut slot = vault_slot()?;
        ensure_vault_ready(&mut slot)?;
        match &mut *slot {
            VaultSlot::Unlocked(vault) => operation(vault),
            VaultSlot::Locked => Err(AppError::Message(
                "凭证库已锁定，请前往「设置 → 安全与凭证」输入主密码解锁".into(),
            )),
            VaultSlot::Uninitialized => Err(AppError::Message("凭证库正在加载，请稍后再试".into())),
            VaultSlot::Failed(message) => {
                Err(AppError::Message(format!("凭证库不可用：{message}")))
            }
        }
    }

    fn record_key(provider_id: &str) -> Vec<u8> {
        format!("provider:{provider_id}").into_bytes()
    }
}

fn open_device_vault_slot(slot: &mut VaultSlot) -> AppResult<()> {
    if matches!(slot, VaultSlot::Unlocked(_)) {
        return Ok(());
    }
    if let VaultSlot::Failed(message) = slot {
        return Err(AppError::Message(format!("凭证库不可用：{message}")));
    }
    if meta_snapshot().uses_master_password {
        return Ok(());
    }

    let data_dir = data_dir()?;
    match open_vault(&data_dir, VaultKeyMode::Device) {
        Ok(vault) => {
            *slot = VaultSlot::Unlocked(vault);
            Ok(())
        }
        Err(err) => {
            let message = err.to_string();
            tracing::error!("failed to open device vault: {message}");
            *slot = VaultSlot::Failed(message.clone());
            Err(AppError::Message(format!("凭证库加载失败：{message}")))
        }
    }
}

fn ensure_vault_ready(slot: &mut VaultSlot) -> AppResult<()> {
    match slot {
        VaultSlot::Uninitialized => open_device_vault_slot(slot),
        VaultSlot::Failed(message) => Err(AppError::Message(format!("凭证库不可用：{message}"))),
        _ => Ok(()),
    }
}

fn open_vault(data_dir: &Path, key_mode: VaultKeyMode<'_>) -> AppResult<StrongholdVault> {
    let (vault_path, salt_path) = stronghold_vault::default_vault_paths(data_dir);
    let vault = StrongholdVault::open(vault_path, &salt_path, key_mode).map_err(map_vault_error)?;
    vault.ensure_client().map_err(map_vault_error)?;
    Ok(vault)
}

fn open_with_master_password(
    data_dir: &Path,
    master_password: &str,
    records: &[(String, String)],
) -> AppResult<StrongholdVault> {
    let (vault_path, salt_path) = stronghold_vault::default_vault_paths(data_dir);
    if vault_path.exists() {
        std::fs::remove_file(&vault_path).map_err(AppError::from)?;
    }

    let vault = StrongholdVault::open(
        &vault_path,
        &salt_path,
        VaultKeyMode::MasterPassword(master_password),
    )
    .map_err(map_vault_error)?;
    let client = vault.client().map_err(map_vault_error)?;
    for (provider_id, api_key) in records {
        let key = SecretStore::record_key(provider_id);
        client
            .store()
            .insert(key, api_key.as_bytes().to_vec(), None)
            .map_err(map_client_error)?;
    }
    vault.save().map_err(map_vault_error)?;
    Ok(vault)
}

fn export_provider_keys(provider_ids: &[String]) -> AppResult<Vec<(String, String)>> {
    let mut keys = Vec::new();
    for provider_id in provider_ids {
        if let Ok(api_key) = SecretStore::get_api_key(provider_id) {
            if !api_key.trim().is_empty() {
                keys.push((provider_id.clone(), api_key));
            }
        }
    }
    Ok(keys)
}

fn persist_unlocked_vault(vault: StrongholdVault) -> AppResult<()> {
    let mut slot = vault_slot()?;
    *slot = VaultSlot::Unlocked(vault);
    Ok(())
}

fn data_dir() -> AppResult<PathBuf> {
    DATA_DIR
        .get()
        .cloned()
        .ok_or_else(|| AppError::Message("密钥库尚未初始化".into()))
}

fn meta_snapshot() -> VaultMeta {
    META.get()
        .map(|meta| meta.read().clone())
        .unwrap_or_default()
}

fn save_meta(meta: &VaultMeta) -> AppResult<()> {
    let data_dir = data_dir()?;
    meta.save(&data_dir)?;
    if let Some(lock) = META.get() {
        *lock.write() = meta.clone();
    }
    Ok(())
}

fn vault_slot() -> AppResult<parking_lot::MutexGuard<'static, VaultSlot>> {
    VAULT
        .get()
        .ok_or_else(|| AppError::Message("密钥库尚未初始化".into()))
        .map(|vault| vault.lock())
}

fn map_vault_error(err: VaultError) -> AppError {
    match err {
        VaultError::InvalidPassword => AppError::Message("主密码不正确".into()),
        other => AppError::Message(format!("密钥库错误: {other}")),
    }
}

fn map_client_error(err: ClientError) -> AppError {
    AppError::Message(format!("密钥库错误: {err}"))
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
    match keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT) {
        Ok(entry) => {
            let _ = entry.delete_credential();
            Ok(())
        }
        Err(err) => Err(AppError::Message(format!("无法访问本机钥匙串: {err}"))),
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
    fn stronghold_secret_lifecycle() {
        let dir = temp_data_dir("secrets");
        SecretStore::init(&dir).expect("init");
        SecretStore::warm_up_device_vault().expect("warm up");
        SecretStore::set_api_key("provider-a", "sk-test").expect("set");
        assert!(SecretStore::has_api_key("provider-a"));
        assert_eq!(
            SecretStore::get_api_key("provider-a").expect("get"),
            "sk-test"
        );

        SecretStore::set_master_password("secret-pass", &["provider-a".into()])
            .expect("set master password");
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

        SecretStore::delete_api_key("provider-a").expect("delete");
        assert!(!SecretStore::has_api_key("provider-a"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

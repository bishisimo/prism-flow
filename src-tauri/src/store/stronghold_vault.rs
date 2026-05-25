use std::convert::TryFrom;
use std::path::{Path, PathBuf};

use iota_stronghold::{Client, ClientError, KeyProvider, SnapshotPath};
use thiserror::Error;
use zeroize::Zeroizing;

const DEVICE_VAULT_SECRET: &str = "com.aiden.code-flow.vault";
const HASH_LENGTH: usize = 32;
pub const CLIENT_NAME: &[u8] = b"code-flow-secrets";

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("stronghold client error: {0}")]
    Client(#[from] ClientError),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid master password")]
    InvalidPassword,
}

pub enum VaultKeyMode<'a> {
    Device,
    MasterPassword(&'a str),
}

pub struct StrongholdVault {
    inner: iota_stronghold::Stronghold,
    path: SnapshotPath,
    keyprovider: KeyProvider,
}

impl StrongholdVault {
    pub fn open(
        vault_path: impl AsRef<Path>,
        salt_path: &Path,
        key_mode: VaultKeyMode<'_>,
    ) -> Result<Self, VaultError> {
        let password = match key_mode {
            VaultKeyMode::Device => derive_device_key(salt_path),
            VaultKeyMode::MasterPassword(master) => derive_master_key(master, salt_path)?,
        };
        let path = SnapshotPath::from_path(vault_path);
        let stronghold = iota_stronghold::Stronghold::default();
        let keyprovider = KeyProvider::try_from(Zeroizing::new(password))
            .map_err(|err| VaultError::Client(ClientError::Inner(err.to_string())))?;
        if path.exists() {
            if let Err(err) = stronghold.load_snapshot(&keyprovider, &path) {
                if matches!(key_mode, VaultKeyMode::MasterPassword(_)) {
                    return Err(VaultError::InvalidPassword);
                }
                return Err(err.into());
            }
        }
        Ok(Self {
            inner: stronghold,
            path,
            keyprovider,
        })
    }

    pub fn save(&self) -> Result<(), VaultError> {
        self.inner.write_client(CLIENT_NAME)?;
        self.inner
            .commit_with_keyprovider(&self.path, &self.keyprovider)?;
        Ok(())
    }

    pub fn client(&self) -> Result<Client, VaultError> {
        match self.inner.get_client(CLIENT_NAME) {
            Ok(client) => Ok(client),
            Err(ClientError::ClientDataNotPresent) => match self.inner.load_client(CLIENT_NAME) {
                Ok(client) => Ok(client),
                Err(ClientError::ClientDataNotPresent) => {
                    self.inner.create_client(CLIENT_NAME).map_err(Into::into)
                }
                Err(err) => Err(err.into()),
            },
            Err(err) => Err(err.into()),
        }
    }

    pub fn ensure_client(&self) -> Result<(), VaultError> {
        let _ = self.client()?;
        Ok(())
    }

    pub fn export_records(&self, keys: &[Vec<u8>]) -> Result<Vec<(Vec<u8>, Vec<u8>)>, VaultError> {
        let client = self.client()?;
        let mut records = Vec::new();
        for key in keys {
            if let Some(value) = client.store().get(key)? {
                records.push((key.clone(), value));
            }
        }
        Ok(records)
    }
}

fn derive_device_key(salt_path: &Path) -> Vec<u8> {
    let salt = load_or_create_salt(salt_path);
    argon2::hash_raw(DEVICE_VAULT_SECRET.as_bytes(), &salt, &vault_kdf_config())
        .expect("failed to derive stronghold device key")
}

fn derive_master_key(master_password: &str, salt_path: &Path) -> Result<Vec<u8>, VaultError> {
    if master_password.trim().is_empty() {
        return Err(VaultError::InvalidPassword);
    }
    let salt = load_or_create_salt(salt_path);
    argon2::hash_raw(
        master_password.as_bytes(),
        &salt,
        &vault_kdf_config(),
    )
    .map_err(|_| VaultError::InvalidPassword)
}

fn vault_kdf_config() -> argon2::Config<'static> {
    argon2::Config {
        ad: &[],
        hash_length: 32,
        lanes: if cfg!(test) { 1 } else { 2 },
        mem_cost: if cfg!(test) { 512 } else { 4_096 },
        secret: &[],
        time_cost: if cfg!(test) { 1 } else { 2 },
        variant: argon2::Variant::Argon2id,
        version: argon2::Version::Version13,
    }
}

fn load_or_create_salt(salt_path: &Path) -> [u8; HASH_LENGTH] {
    let mut salt = [0u8; HASH_LENGTH];
    if salt_path.is_file() {
        let existing = std::fs::read(salt_path).expect("failed to read stronghold salt");
        salt.copy_from_slice(&existing);
    } else {
        if let Some(parent) = salt_path.parent() {
            std::fs::create_dir_all(parent).expect("failed to create stronghold salt directory");
        }
        use rand_chacha::ChaCha20Rng;
        use rand_core::{RngCore, SeedableRng};
        ChaCha20Rng::from_os_rng().fill_bytes(&mut salt);
        std::fs::write(salt_path, salt).expect("failed to write stronghold salt");
    }
    salt
}

pub fn default_vault_paths(data_dir: &Path) -> (PathBuf, PathBuf) {
    (
        data_dir.join("secrets.hold"),
        data_dir.join("secrets.salt"),
    )
}

/// 配置 Stronghold 快照加密强度。密钥已由 Argon2 派生，无需使用默认的最高 scrypt 强度。
pub fn configure_snapshot_encryption() -> Result<(), VaultError> {
    let work_factor = if cfg!(test) { 0 } else { 8 };
    iota_stronghold::engine::snapshot::try_set_encrypt_work_factor(work_factor)
        .map_err(|_| VaultError::Client(ClientError::Inner("invalid snapshot work factor".into())))
}

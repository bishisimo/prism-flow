#[cfg(not(test))]
use crate::error::AppError;
use crate::error::AppResult;
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305,
};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path};
use zeroize::Zeroizing;

pub type Records = Zeroizing<Vec<(String, String)>>;
type Key = Zeroizing<[u8; 32]>;
const FILE: &str = "secrets.vault";
#[derive(Clone, Copy, Serialize, Deserialize, Default)]
pub struct Header {
    version: u8,
    pub master: bool,
    pub remember: bool,
    salt: [u8; 16],
}
#[derive(Serialize, Deserialize)]
struct File {
    header: Header,
    nonce: [u8; 24],
    ciphertext: Vec<u8>,
}
pub struct Vault {
    pub header: Header,
    key: Key,
    pub records: Records,
}

fn random<const N: usize>() -> AppResult<[u8; N]> {
    let mut buf = [0; N];
    getrandom::fill(&mut buf).map_err(|_| "无法生成安全随机数")?;
    Ok(buf)
}
fn derive(password: &str, salt: &[u8]) -> AppResult<Key> {
    let mut key = Key::default();
    let params = Params::new(65536, 3, 1, Some(32)).map_err(|_| "密钥参数错误")?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|_| "无法派生密钥")?;
    Ok(key)
}
impl Header {
    pub fn load(dir: &Path) -> AppResult<Self> {
        if dir.join(FILE).try_exists()? {
            return Ok(read(dir)?.header);
        }
        Ok(Self::default())
    }
    fn key(&self, password: Option<&str>, create: bool) -> AppResult<Key> {
        match (self.master, password) {
            (true, Some(p)) if !p.is_empty() => derive(p, &self.salt),
            (false, None) => device_key(&self.salt, create),
            _ => Err("密钥库模式或主密码错误".into()),
        }
    }
}
fn read(dir: &Path) -> AppResult<File> {
    let file: File = serde_json::from_slice(&fs::read(dir.join(FILE))?)?;
    if file.header.version != 1 {
        return Err("密钥库版本不支持".into());
    }
    Ok(file)
}
impl Vault {
    pub fn open(dir: &Path, password: Option<&str>) -> AppResult<Self> {
        if !dir.join(FILE).try_exists()? {
            if password.is_some() {
                return Err("找不到已有密钥库，请恢复备份".into());
            }
            return Self::create(dir, None, false, Records::default());
        }
        let File {
            header,
            nonce,
            ciphertext,
        } = read(dir)?;
        let key = header.key(password, false)?;
        let plain = Zeroizing::new(
            XChaCha20Poly1305::new((&*key).into())
                .decrypt(
                    (&nonce).into(),
                    Payload {
                        msg: &ciphertext,
                        aad: &serde_json::to_vec(&header)?,
                    },
                )
                .map_err(|_| "主密码或设备密钥不正确，或密钥库已损坏")?,
        );
        Ok(Self {
            header,
            key,
            records: Zeroizing::new(serde_json::from_slice(&plain)?),
        })
    }
    pub fn create(
        dir: &Path,
        password: Option<&str>,
        remember: bool,
        records: Records,
    ) -> AppResult<Self> {
        let header = Header {
            version: 1,
            master: password.is_some(),
            remember,
            salt: random()?,
        };
        let key = header.key(password, true)?;
        let vault = Self {
            header,
            key,
            records,
        };
        vault.save(dir)?;
        Ok(vault)
    }
    pub fn save(&self, dir: &Path) -> AppResult<()> {
        let nonce = random()?;
        let plain = Zeroizing::new(serde_json::to_vec(&*self.records)?);
        let ciphertext = XChaCha20Poly1305::new((&*self.key).into())
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: &plain,
                    aad: &serde_json::to_vec(&self.header)?,
                },
            )
            .map_err(|_| "密钥库加密失败")?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec(&File {
            header: self.header,
            nonce,
            ciphertext,
        })?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join(FILE)).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(not(test))]
fn device_key(id: &[u8; 16], create: bool) -> AppResult<Key> {
    let name = format!("vault-device-{}", uuid::Uuid::from_bytes(*id));
    let entry = keyring::Entry::new("com.aiden.prism-flow", &name)
        .map_err(|e| AppError::Message(format!("无法访问系统凭据管理器：{e}")))?;
    if create {
        let key = Zeroizing::new(random::<32>()?);
        entry
            .set_secret(&key[..])
            .map_err(|e| AppError::Message(format!("无法保存设备密钥：{e}")))?;
        return Ok(key);
    }
    let raw = Zeroizing::new(
        entry
            .get_secret()
            .map_err(|_| "无法读取设备密钥，请使用原系统账户并检查凭据管理器")?,
    );
    Ok(Zeroizing::new(
        raw.as_slice().try_into().map_err(|_| "设备密钥长度异常")?,
    ))
}
#[cfg(test)]
fn device_key(id: &[u8; 16], _: bool) -> AppResult<Key> {
    let mut key = Key::default();
    key[..16].copy_from_slice(id);
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fresh_nonce_and_authenticated_header_and_ciphertext() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let mut vault = Vault::open(path, None).unwrap();
        vault.records.push(("a".into(), "test-secret".into()));
        vault.save(path).unwrap();
        let original = read(path).unwrap();
        vault.save(path).unwrap();
        let mut file = read(path).unwrap();
        assert_ne!(file.nonce, original.nonce);
        assert_ne!(file.ciphertext, original.ciphertext);
        file.header.remember = true;
        fs::write(path.join(FILE), serde_json::to_vec(&file).unwrap()).unwrap();
        assert!(Vault::open(path, None).is_err());
        file.header.remember = false;
        file.ciphertext[0] ^= 1;
        let modified = serde_json::to_vec(&file).unwrap();
        fs::write(path.join(FILE), &modified).unwrap();
        assert!(Vault::open(path, None).is_err());
        assert_eq!(fs::read(path.join(FILE)).unwrap(), modified);
    }
}

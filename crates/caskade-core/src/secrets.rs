//! Secrets kept out of SQLite, settings, logs, events, backups and sync (RomM
//! credentials, store sign-ins, streaming hosts' passwords, device sync key):
//! in an AES-256-GCM encrypted local vault under `<config>/secrets/` through
//! [`LocalSecrets`], or in memory for tests.

use crate::{Error, Result};
use aes_gcm::{
    Aes256Gcm, Key, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use async_trait::async_trait;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};
use zeroize::Zeroizing;

const HEADER: &[u8; 8] = b"CSKDSEC1";
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const KEY_FILE: &str = "vault.key";
const VAULT_FILE: &str = "vault.enc";
const LOCK_FILE: &str = ".lock";
const VAULT_VERSION: u32 = 1;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Where secrets live, keyed by an id (a server, account or host).
#[async_trait]
pub trait SecretStore: Send + Sync {
    async fn get(&self, key: &str) -> Result<Option<String>>;
    async fn set(&self, key: &str, secret: &str) -> Result<()>;
    /// Removing a missing secret is not an error.
    async fn delete(&self, key: &str) -> Result<()>;
}

/// Encrypted local secret store (`<config>/secrets/`), with entries scoped
/// under `service`.
#[derive(Debug, Clone)]
pub struct LocalSecrets {
    dir: PathBuf,
    service: &'static str,
}

impl LocalSecrets {
    pub fn new(dir: impl Into<PathBuf>, service: &'static str) -> Self {
        Self {
            dir: dir.into(),
            service,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Reads one secret synchronously (for callers running on their own
    /// blocking thread, such as sync's device key store).
    pub fn get_sync(&self, key: &str) -> Result<Option<String>> {
        vault_get(&self.dir, self.service, key).map_err(store_error)
    }

    /// Writes one secret synchronously.
    pub fn set_sync(&self, key: &str, secret: &str) -> Result<()> {
        vault_set(&self.dir, self.service, key, secret).map_err(store_error)
    }

    /// Removes one secret synchronously; removing a missing secret is not an
    /// error.
    pub fn delete_sync(&self, key: &str) -> Result<()> {
        vault_delete(&self.dir, self.service, key).map_err(store_error)
    }
}

#[async_trait]
impl SecretStore for LocalSecrets {
    async fn get(&self, key: &str) -> Result<Option<String>> {
        let this = self.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || this.get_sync(&key)).await?
    }

    async fn set(&self, key: &str, secret: &str) -> Result<()> {
        let this = self.clone();
        let key = key.to_owned();
        let secret = Zeroizing::new(secret.to_owned());
        tokio::task::spawn_blocking(move || this.set_sync(&key, &secret)).await?
    }

    async fn delete(&self, key: &str) -> Result<()> {
        let this = self.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || this.delete_sync(&key)).await?
    }
}

fn store_error(error: io::Error) -> Error {
    Error::Invalid(crate::tr!("local secret store: {error}", error = error))
}

#[derive(Debug, Serialize, Deserialize)]
struct VaultData {
    version: u32,
    #[serde(default)]
    services: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for VaultData {
    fn default() -> Self {
        Self {
            version: VAULT_VERSION,
            services: BTreeMap::new(),
        }
    }
}

fn stable_path(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let mut missing = Vec::new();
    let mut cur = path;
    while let Some(name) = cur.file_name() {
        missing.push(name.to_os_string());
        match cur.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                cur = parent;
                if let Ok(mut canon) = fs::canonicalize(cur) {
                    for part in missing.into_iter().rev() {
                        canon.push(part);
                    }
                    return canon;
                }
            }
            _ => break,
        }
    }
    path.to_path_buf()
}

fn process_lock(dir: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let key = stable_path(dir);
    crate::lock(map).entry(key).or_default().clone()
}

struct FileLockGuard(File);

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn acquire_file_lock(dir: &Path) -> io::Result<FileLockGuard> {
    let lock_path = dir.join(LOCK_FILE);
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(lock_path)?;
    file.lock_exclusive()?;
    Ok(FileLockGuard(file))
}

fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn vault_get(dir: &Path, service: &str, key: &str) -> io::Result<Option<String>> {
    let lock = process_lock(dir);
    let _guard = crate::lock(&lock);
    let vault_path = dir.join(VAULT_FILE);
    if !vault_path.exists() {
        return Ok(None);
    }
    let _file_lock = acquire_file_lock(dir)?;
    if !vault_path.exists() {
        return Ok(None);
    }
    let master_key = read_key(&dir.join(KEY_FILE))?;
    let data = read_vault(&vault_path, &master_key)?;
    Ok(data
        .services
        .get(service)
        .and_then(|entries| entries.get(key))
        .cloned())
}

fn vault_set(dir: &Path, service: &str, key: &str, secret: &str) -> io::Result<()> {
    let lock = process_lock(dir);
    let _guard = crate::lock(&lock);
    ensure_private_dir(dir)?;
    let _file_lock = acquire_file_lock(dir)?;

    let key_path = dir.join(KEY_FILE);
    let vault_path = dir.join(VAULT_FILE);
    let (master_key, mut data) = if vault_path.exists() {
        let master_key = read_key(&key_path)?;
        let data = read_vault(&vault_path, &master_key)?;
        (master_key, data)
    } else if key_path.exists() {
        let master_key = read_key(&key_path)?;
        (master_key, VaultData::default())
    } else {
        let master_key = generate_key()?;
        write_atomic(dir, &key_path, &*master_key)?;
        (master_key, VaultData::default())
    };

    data.services
        .entry(service.to_owned())
        .or_default()
        .insert(key.to_owned(), secret.to_owned());
    write_vault(dir, &vault_path, &master_key, &data)
}

fn vault_delete(dir: &Path, service: &str, key: &str) -> io::Result<()> {
    let lock = process_lock(dir);
    let _guard = crate::lock(&lock);
    let vault_path = dir.join(VAULT_FILE);
    if !vault_path.exists() {
        return Ok(());
    }
    let _file_lock = acquire_file_lock(dir)?;
    if !vault_path.exists() {
        return Ok(());
    }
    let master_key = read_key(&dir.join(KEY_FILE))?;
    let mut data = read_vault(&vault_path, &master_key)?;
    let removed = if let Some(entries) = data.services.get_mut(service) {
        let existed = entries.remove(key).is_some();
        if entries.is_empty() {
            data.services.remove(service);
        }
        existed
    } else {
        false
    };
    if removed {
        write_vault(dir, &vault_path, &master_key, &data)?;
    }
    Ok(())
}

fn generate_key() -> io::Result<Zeroizing<[u8; KEY_LEN]>> {
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    getrandom::fill(&mut *key).map_err(|e| io::Error::other(format!("random source: {e}")))?;
    Ok(key)
}

fn read_key(path: &Path) -> io::Result<Zeroizing<[u8; KEY_LEN]>> {
    let raw = Zeroizing::new(fs::read(path)?);
    if raw.len() != KEY_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "secret vault key has an unexpected size",
        ));
    }
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    key.copy_from_slice(&raw);
    Ok(key)
}

fn read_vault(path: &Path, master_key: &[u8; KEY_LEN]) -> io::Result<VaultData> {
    let bytes = fs::read(path)?;
    if bytes.len() < HEADER.len() + NONCE_LEN + 16 || &bytes[..HEADER.len()] != HEADER {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "secret vault header is invalid",
        ));
    }
    let nonce_start = HEADER.len();
    let ciphertext_start = nonce_start + NONCE_LEN;
    let nonce = Nonce::from_slice(&bytes[nonce_start..ciphertext_start]);
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(master_key));
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                nonce,
                Payload {
                    msg: &bytes[ciphertext_start..],
                    aad: HEADER,
                },
            )
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "secret vault could not be decrypted",
                )
            })?,
    );
    let data: VaultData = serde_json::from_slice(&plaintext).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "secret vault payload is not valid JSON",
        )
    })?;
    if data.version != VAULT_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "secret vault version is not supported",
        ));
    }
    Ok(data)
}

fn write_vault(
    dir: &Path,
    path: &Path,
    master_key: &[u8; KEY_LEN],
    data: &VaultData,
) -> io::Result<()> {
    let plaintext = Zeroizing::new(
        serde_json::to_vec(data)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "could not encode vault"))?,
    );
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce_bytes)
        .map_err(|e| io::Error::other(format!("random source: {e}")))?;
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(master_key));
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: &plaintext,
                aad: HEADER,
            },
        )
        .map_err(|_| io::Error::other("could not encrypt secret vault"))?;

    let mut out = Vec::with_capacity(HEADER.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(HEADER);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    write_atomic(dir, path, &out)
}

fn write_atomic(dir: &Path, target: &Path, bytes: &[u8]) -> io::Result<()> {
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("vault");
    let pid = std::process::id();
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{name}.{pid}.{seq}.tmp"));

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let write_res = (|| -> io::Result<()> {
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }

    #[cfg(unix)]
    if let Ok(parent) = File::open(dir) {
        let _ = parent.sync_all();
    }
    Ok(())
}

/// Secrets in memory (tests, or a session when the local secret store can't be
/// written).
#[derive(Debug, Clone, Default)]
pub struct MemorySecrets(Arc<Mutex<BTreeMap<String, String>>>);

impl MemorySecrets {
    fn map(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, String>> {
        crate::lock(&self.0)
    }
}

#[async_trait]
impl SecretStore for MemorySecrets {
    async fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.map().get(key).cloned())
    }

    async fn set(&self, key: &str, secret: &str) -> Result<()> {
        self.map().insert(key.to_owned(), secret.to_owned());
        Ok(())
    }

    async fn delete(&self, key: &str) -> Result<()> {
        self.map().remove(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn round_trip_persists_encrypted_and_isolates_services() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("secrets");

        let stores = LocalSecrets::new(&dir, "dev.caskade.store-accounts");
        let romm = LocalSecrets::new(&dir, "dev.caskade.romm");

        // Reading before anything exists does not create the directory.
        assert_eq!(stores.get("acct-1").await.unwrap(), None);
        assert!(!dir.exists());

        stores
            .set("acct-1", "super-secret-oauth-token")
            .await
            .unwrap();
        romm.set("acct-1", "romm-api-key-9999").await.unwrap();

        assert_eq!(
            stores.get("acct-1").await.unwrap().as_deref(),
            Some("super-secret-oauth-token")
        );
        assert_eq!(
            romm.get("acct-1").await.unwrap().as_deref(),
            Some("romm-api-key-9999")
        );

        // Fresh instances see the persisted values.
        let stores2 = LocalSecrets::new(&dir, "dev.caskade.store-accounts");
        assert_eq!(
            stores2.get("acct-1").await.unwrap().as_deref(),
            Some("super-secret-oauth-token")
        );

        // Ciphertext on disk must not leak keys or secret values.
        let raw = fs::read(dir.join(VAULT_FILE)).unwrap();
        assert!(raw.starts_with(HEADER));
        let text = String::from_utf8_lossy(&raw);
        assert!(!text.contains("super-secret-oauth-token"));
        assert!(!text.contains("romm-api-key-9999"));
        assert!(!text.contains("acct-1"));
        assert!(!text.contains("dev.caskade.romm"));

        // Deleting one service's entry leaves the other intact.
        stores.delete("acct-1").await.unwrap();
        assert_eq!(stores.get("acct-1").await.unwrap(), None);
        assert_eq!(
            romm.get("acct-1").await.unwrap().as_deref(),
            Some("romm-api-key-9999")
        );
        // Deleting a missing key is a no-op.
        stores.delete("missing").await.unwrap();
    }

    #[tokio::test]
    async fn tampered_vault_fails_and_is_not_silently_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("secrets");
        let store = LocalSecrets::new(&dir, "dev.caskade.sync");

        store.set("device-key", "deadbeef").await.unwrap();
        let vault_path = dir.join(VAULT_FILE);
        let mut bytes = fs::read(&vault_path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        fs::write(&vault_path, &bytes).unwrap();

        assert!(store.get("device-key").await.is_err());
        assert!(store.set("other", "value").await.is_err());
        // The damaged file is preserved, not clobbered.
        assert_eq!(fs::read(&vault_path).unwrap(), bytes);
    }

    #[tokio::test]
    async fn missing_key_file_with_existing_vault_fails_closed() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("secrets");
        let store = LocalSecrets::new(&dir, "dev.caskade.sync");

        store.set("device-key", "deadbeef").await.unwrap();
        fs::remove_file(dir.join(KEY_FILE)).unwrap();

        assert!(store.get("device-key").await.is_err());
        assert!(store.set("device-key", "new").await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unix_permissions_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("secrets");
        let store = LocalSecrets::new(&dir, "dev.caskade.sync");
        store.set("k", "v").await.unwrap();

        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(dir.join(KEY_FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(dir.join(VAULT_FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    #[tokio::test]
    async fn concurrent_writes_across_services_do_not_clobber() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("secrets");

        let mut tasks = Vec::new();
        for i in 0..16 {
            let store = LocalSecrets::new(&dir, "dev.caskade.store-accounts");
            tasks.push(tokio::spawn(async move {
                store.set(&format!("k{i}"), &format!("v{i}")).await.unwrap();
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }

        let store = LocalSecrets::new(&dir, "dev.caskade.store-accounts");
        for i in 0..16 {
            assert_eq!(
                store.get(&format!("k{i}")).await.unwrap().as_deref(),
                Some(format!("v{i}").as_str())
            );
        }
    }
}

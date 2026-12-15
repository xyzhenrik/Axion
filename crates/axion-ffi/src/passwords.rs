//! The password vault for the Apple apps: logins in the same `vault.sqlite` format as the
//! desktop (`axion-vault`), unlocked by a 256-bit secret the app keeps in the Keychain behind
//! Touch ID, Face ID or the device passcode (see `axion_vault`'s docs, "System-held secret").
//!
//! The Swift side reads the secret from the Keychain (the system asks the user) and hands it to
//! [`PasswordVault::open`] / [`PasswordVault::unlock`]; the bytes are copied into wiped-on-drop
//! memory and the passed buffer is zeroed. Lists never carry passwords: only
//! [`PasswordVault::reveal`] returns one, for one entry, on demand. The vault locks itself after
//! `passwords.lock_after_minutes` without use (checked on every call; the app also locks it when
//! it leaves the foreground). Nothing secret is logged, and the records' `Debug` hides secrets.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axion_vault::{ItemData, Login, SYSTEM_SECRET_LEN, SystemSecret, Vault, VaultError};
use zeroize::{Zeroize, Zeroizing};

use crate::lock;

/// The vault's file inside a profile directory (the desktop's name).
pub const VAULT_FILE: &str = "vault.sqlite";

/// What a vault call reports when it fails. No variant carries a secret.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum PasswordsError {
    /// The vault is locked (after `passwords.lock_after_minutes`, or by `lock`): unlock again.
    #[error("the passwords are locked")]
    Locked,
    /// The Keychain's secret does not open this vault (another device's, or a replaced item).
    #[error("the system's key does not open these passwords")]
    WrongSecret,
    /// The file is a desktop vault with a master password; the Apple apps do not open those.
    #[error("these passwords unlock with a master password")]
    NeedsPassword,
    /// An export's password is wrong.
    #[error("wrong password")]
    WrongExportPassword,
    /// The file is not an Axion passwords export.
    #[error("this isn't an Axion passwords export")]
    NotAnExport,
    /// No entry with that id.
    #[error("no entry with that id")]
    NoSuchEntry,
    /// An argument is not usable (a secret of the wrong length, an empty site).
    #[error("invalid input: {message}")]
    InvalidInput { message: String },
    /// The file could not be read or written, or is damaged.
    #[error("storage: {message}")]
    Storage { message: String },
}

impl From<VaultError> for PasswordsError {
    fn from(e: VaultError) -> Self {
        match e {
            VaultError::Locked => Self::Locked,
            VaultError::WrongSecret => Self::WrongSecret,
            VaultError::NeedsPassword => Self::NeedsPassword,
            VaultError::WrongPassword => Self::WrongExportPassword,
            VaultError::NotAnExport | VaultError::UnsupportedExport(_) => Self::NotAnExport,
            VaultError::NoSuchItem => Self::NoSuchEntry,
            VaultError::EmptyPassword => Self::InvalidInput { message: e.to_string() },
            other => Self::Storage { message: other.to_string() },
        }
    }
}

/// A saved login as lists show it: never its password.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PasswordEntryRecord {
    pub id: String,
    /// The site as saved (an address or a host).
    pub site: String,
    /// The site's host without `www.` (the list's title).
    pub host: String,
    pub username: String,
    /// Unix seconds.
    pub created: i64,
    /// Unix seconds of the last change.
    pub updated: i64,
}

/// One login's secrets, for showing or copying on demand.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PasswordSecretRecord {
    pub password: String,
    pub notes: String,
}

impl std::fmt::Debug for PasswordSecretRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordSecretRecord")
            .field("password", &"<hidden>")
            .field("notes", &"<hidden>")
            .finish()
    }
}

/// A login to add or to save over an entry.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PasswordInput {
    pub site: String,
    pub username: String,
    pub password: String,
    pub notes: String,
}

impl std::fmt::Debug for PasswordInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordInput")
            .field("site", &self.site)
            .field("username", &self.username)
            .field("password", &"<hidden>")
            .field("notes", &"<hidden>")
            .finish()
    }
}

/// Copies the secret into wiped-on-drop memory and zeroes the caller's buffer.
fn take_secret(mut bytes: Vec<u8>) -> Result<SystemSecret, PasswordsError> {
    let result = if bytes.len() == SYSTEM_SECRET_LEN {
        let mut secret = Zeroizing::new([0; SYSTEM_SECRET_LEN]);
        secret.copy_from_slice(&bytes);
        Ok(secret)
    } else {
        Err(PasswordsError::InvalidInput { message: format!("the secret must be {SYSTEM_SECRET_LEN} bytes") })
    };
    bytes.zeroize();
    result
}

fn vault_path(profile_dir: &str) -> PathBuf {
    Path::new(profile_dir).join(VAULT_FILE)
}

/// The vault of an Apple app's profile, opened with the Keychain's secret.
#[derive(uniffi::Object)]
pub struct PasswordVault {
    vault: Mutex<Vault>,
    /// 0: no idle lock (the app still locks when it leaves the foreground).
    lock_after: Mutex<Duration>,
}

impl std::fmt::Debug for PasswordVault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordVault").finish_non_exhaustive()
    }
}

#[uniffi::export]
impl PasswordVault {
    /// Opens the profile's vault with `secret` (32 bytes from the Keychain), creating it when
    /// the profile has none yet. Unlocked afterwards. `lock_after_seconds`:
    /// `passwords.lock_after_minutes` in seconds (0: no idle lock).
    #[uniffi::constructor]
    pub fn open(
        profile_dir: String,
        secret: Vec<u8>,
        lock_after_seconds: f64,
    ) -> Result<Arc<Self>, PasswordsError> {
        let secret = take_secret(secret)?;
        std::fs::create_dir_all(&profile_dir)
            .map_err(|e| PasswordsError::Storage { message: e.to_string() })?;
        let path = vault_path(&profile_dir);
        let vault = match Vault::open_with_secret(&path, &secret) {
            Err(VaultError::NotSetUp) => Vault::create_with_secret(&path, &secret)?,
            other => other?,
        };
        Ok(Arc::new(Self { vault: Mutex::new(vault), lock_after: Mutex::new(seconds(lock_after_seconds)) }))
    }

    /// An in-memory vault (tests, and the CI's demo vault of debug builds), unlocked.
    #[uniffi::constructor]
    pub fn in_memory(secret: Vec<u8>, lock_after_seconds: f64) -> Result<Arc<Self>, PasswordsError> {
        let secret = take_secret(secret)?;
        let vault = Vault::in_memory_with_secret(&secret)?;
        Ok(Arc::new(Self { vault: Mutex::new(vault), lock_after: Mutex::new(seconds(lock_after_seconds)) }))
    }

    /// Unlocks again after [`PasswordVault::lock`] or the idle lock.
    pub fn unlock(&self, secret: Vec<u8>) -> Result<(), PasswordsError> {
        let secret = take_secret(secret)?;
        lock(&self.vault).unlock_with_secret(&secret)?;
        Ok(())
    }

    /// Wipes the key, the decrypted entries and the index key from memory.
    pub fn lock(&self) {
        lock(&self.vault).lock();
    }

    /// Whether it is unlocked (an idle vault locks here first).
    pub fn is_unlocked(&self) -> bool {
        let mut vault = lock(&self.vault);
        self.lock_if_idle_inner(&mut vault);
        vault.is_unlocked()
    }

    /// Locks when `lock_after` passed without use; returns whether it just locked (the app's
    /// timer calls it so the list goes away even without a tap).
    pub fn lock_if_idle(&self) -> bool {
        let mut vault = lock(&self.vault);
        self.lock_if_idle_inner(&mut vault)
    }

    /// `passwords.lock_after_minutes` changed (in seconds; 0: no idle lock).
    pub fn set_lock_after_seconds(&self, seconds_value: f64) {
        *lock(&self.lock_after) = seconds(seconds_value);
    }

    /// Every saved login, by site; never with passwords.
    pub fn entries(&self) -> Result<Vec<PasswordEntryRecord>, PasswordsError> {
        self.search(String::new())
    }

    /// The logins whose site or user name contains `query` (case-insensitive; passwords and
    /// notes are never searched).
    pub fn search(&self, query: String) -> Result<Vec<PasswordEntryRecord>, PasswordsError> {
        self.with(|vault| {
            Ok(vault
                .items()
                .iter()
                .filter(|item| item.data.matches(&query))
                .filter_map(|item| match &item.data {
                    ItemData::Login(login) => Some(PasswordEntryRecord {
                        id: item.id.clone(),
                        site: login.site.clone(),
                        host: axion_vault::site::display_host(&login.site),
                        username: login.username.clone(),
                        created: item.created,
                        updated: item.modified,
                    }),
                    _ => None,
                })
                .collect())
        })
    }

    /// The password and notes of one login, for showing or copying.
    pub fn reveal(&self, id: String) -> Result<PasswordSecretRecord, PasswordsError> {
        self.with(|vault| match vault.get(&id).map(|item| &item.data) {
            Some(ItemData::Login(login)) => {
                Ok(PasswordSecretRecord { password: login.password.clone(), notes: login.notes.clone() })
            }
            _ => Err(PasswordsError::NoSuchEntry),
        })
    }

    /// Saves a new login; returns its id.
    pub fn add(&self, input: PasswordInput) -> Result<String, PasswordsError> {
        let data = login_data(input)?;
        self.with(|vault| Ok(vault.add(data)?))
    }

    /// Saves `input` over the login `id`.
    pub fn update(&self, id: String, input: PasswordInput) -> Result<(), PasswordsError> {
        let data = login_data(input)?;
        self.with(|vault| {
            if !matches!(vault.get(&id).map(|item| &item.data), Some(ItemData::Login(_))) {
                return Err(PasswordsError::NoSuchEntry);
            }
            Ok(vault.update(&id, data)?)
        })
    }

    /// Deletes the login `id` (an unknown id is not an error).
    pub fn delete(&self, id: String) -> Result<(), PasswordsError> {
        self.with(|vault| Ok(vault.delete(&id)?))
    }

    /// Adds the entries of a desktop Axion export (Settings › Passwords › Export, made with
    /// that vault's master password). Entries already here are skipped; returns how many were
    /// added.
    pub fn import_export(&self, bytes: Vec<u8>, password: String) -> Result<u32, PasswordsError> {
        let password = Zeroizing::new(password);
        self.with(|vault| Ok(u32::try_from(vault.import_export(&bytes, &password)?).unwrap_or(u32::MAX)))
    }

    /// Adds the logins of a CSV export of another browser or manager (duplicates skipped);
    /// returns how many were added.
    pub fn import_csv(&self, text: String) -> Result<u32, PasswordsError> {
        let text = Zeroizing::new(text);
        self.with(|vault| Ok(u32::try_from(vault.import_csv(&text)?).unwrap_or(u32::MAX)))
    }
}

impl PasswordVault {
    /// Runs `body` on the unlocked vault (an idle one locks first) and counts it as use.
    fn with<T>(
        &self,
        body: impl FnOnce(&mut Vault) -> Result<T, PasswordsError>,
    ) -> Result<T, PasswordsError> {
        let mut vault = lock(&self.vault);
        self.lock_if_idle_inner(&mut vault);
        if !vault.is_unlocked() {
            return Err(PasswordsError::Locked);
        }
        let result = body(&mut vault);
        vault.touch();
        result
    }

    fn lock_if_idle_inner(&self, vault: &mut Vault) -> bool {
        let after = *lock(&self.lock_after);
        !after.is_zero() && vault.lock_if_idle(after)
    }
}

fn seconds(value: f64) -> Duration {
    if value.is_finite() && value > 0.0 { Duration::from_secs_f64(value) } else { Duration::ZERO }
}

/// The login to store; the input's secrets move into it (the vault wipes its items on drop),
/// and are wiped here when the input is refused.
fn login_data(mut input: PasswordInput) -> Result<ItemData, PasswordsError> {
    if input.site.trim().is_empty() {
        input.password.zeroize();
        input.notes.zeroize();
        return Err(PasswordsError::InvalidInput { message: "the site is empty".into() });
    }
    Ok(ItemData::Login(Login {
        site: input.site.trim().to_owned(),
        username: input.username.trim().to_owned(),
        password: std::mem::take(&mut input.password),
        notes: std::mem::take(&mut input.notes),
    }))
}

/// Whether the profile has a set-up vault (the app then must not make a new Keychain secret).
#[uniffi::export]
pub fn passwords_vault_exists(profile_dir: String) -> bool {
    let path = vault_path(&profile_dir);
    path.exists()
        && Vault::open(&path, Arc::new(axion_vault::device::NoDeviceKey)).is_ok_and(|v| v.is_set_up())
}

/// Deletes the profile's vault file for good (the app asks first): only for a vault the
/// Keychain's secret no longer opens.
#[uniffi::export]
pub fn delete_passwords_vault(profile_dir: String) -> Result<(), PasswordsError> {
    let path = vault_path(&profile_dir);
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let file = PathBuf::from(format!("{}{suffix}", path.display()));
        match std::fs::remove_file(&file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(PasswordsError::Storage { message: e.to_string() }),
        }
    }
    Ok(())
}

/// A strong random password (the desktop's generator): `length` characters (at least 8) with
/// lower and upper case letters, digits and, with `symbols`, symbols.
#[uniffi::export]
pub fn generate_password(length: u32, symbols: bool) -> String {
    axion_vault::generator::generate(length as usize, symbols)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::temp;

    fn secret(byte: u8) -> Vec<u8> {
        vec![byte; SYSTEM_SECRET_LEN]
    }

    fn input(site: &str, user: &str, password: &str) -> PasswordInput {
        PasswordInput {
            site: site.into(),
            username: user.into(),
            password: password.into(),
            notes: String::new(),
        }
    }

    #[test]
    fn open_add_reveal_lock_unlock() {
        let dir = temp();
        let profile = dir.to_string_lossy().into_owned();
        assert!(!passwords_vault_exists(profile.clone()));
        assert!(matches!(
            PasswordVault::open(profile.clone(), vec![1; 5], 0.0),
            Err(PasswordsError::InvalidInput { .. })
        ));
        let v = PasswordVault::open(profile.clone(), secret(9), 0.0).unwrap();
        assert!(passwords_vault_exists(profile.clone()));
        let id = v.add(input("https://www.github.com/login", "me", "test-only-secret")).unwrap();
        v.add(input("https://example.org", "other", "pw")).unwrap();
        assert!(matches!(v.add(input(" ", "x", "y")), Err(PasswordsError::InvalidInput { .. })));
        let all = v.entries().unwrap();
        assert_eq!(all.len(), 2);
        let github = all.iter().find(|e| e.id == id).unwrap();
        assert_eq!((github.host.as_str(), github.username.as_str()), ("github.com", "me"));
        assert!(!format!("{all:?}").contains("test-only-secret"), "lists never carry passwords");
        assert_eq!(v.search("GITHUB".into()).unwrap().len(), 1);
        assert_eq!(v.search("test-only".into()).unwrap().len(), 0, "passwords are not searched");
        let revealed = v.reveal(id.clone()).unwrap();
        assert_eq!(revealed.password, "test-only-secret");
        assert!(!format!("{revealed:?}").contains("test-only-secret"));
        assert!(matches!(v.reveal("nope".into()), Err(PasswordsError::NoSuchEntry)));

        v.update(id.clone(), input("https://github.com", "me", "test-only-new")).unwrap();
        assert_eq!(v.reveal(id.clone()).unwrap().password, "test-only-new");
        assert!(matches!(
            v.update("nope".into(), input("a.com", "b", "c")),
            Err(PasswordsError::NoSuchEntry)
        ));

        v.lock();
        assert!(!v.is_unlocked());
        assert!(matches!(v.entries(), Err(PasswordsError::Locked)));
        assert!(matches!(v.unlock(secret(8)), Err(PasswordsError::WrongSecret)));
        v.unlock(secret(9)).unwrap();
        v.delete(id).unwrap();
        assert_eq!(v.entries().unwrap().len(), 1);
        drop(v);

        // Opened again from the file, with the same secret only.
        assert!(matches!(
            PasswordVault::open(profile.clone(), secret(8), 0.0),
            Err(PasswordsError::WrongSecret)
        ));
        let again = PasswordVault::open(profile.clone(), secret(9), 0.0).unwrap();
        assert_eq!(again.entries().unwrap().len(), 1);
        drop(again);
        delete_passwords_vault(profile.clone()).unwrap();
        assert!(!passwords_vault_exists(profile));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn idle_vaults_lock_themselves() {
        let v = PasswordVault::in_memory(secret(3), 0.0).unwrap();
        v.add(input("a.com", "u", "pw")).unwrap();
        assert!(!v.lock_if_idle(), "0: no idle lock");
        v.set_lock_after_seconds(1e-9);
        std::thread::sleep(Duration::from_millis(2));
        assert!(matches!(v.entries(), Err(PasswordsError::Locked)));
        v.set_lock_after_seconds(3600.0);
        v.unlock(secret(3)).unwrap();
        assert!(v.is_unlocked() && !v.lock_if_idle());
        assert_eq!(v.entries().unwrap().len(), 1);
    }

    #[test]
    fn a_desktop_vault_is_refused() {
        let dir = temp();
        {
            let device = Arc::new(axion_vault::MemoryDeviceKey::new([1; 32]));
            let mut desktop = Vault::open(&dir.join(VAULT_FILE), device).unwrap();
            desktop.setup_with("test-only-pass", axion_vault::KdfParams::TEST).unwrap();
        }
        let profile = dir.to_string_lossy().into_owned();
        assert!(matches!(PasswordVault::open(profile, secret(1), 0.0), Err(PasswordsError::NeedsPassword)));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn generated_passwords_follow_the_desktop() {
        let password = generate_password(20, true);
        assert_eq!(password.chars().count(), 20);
        assert_eq!(generate_password(3, false).len(), 8);
    }
}

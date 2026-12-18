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

use axion_vault::audit::{self, Policy};
use axion_vault::site::Related;
use axion_vault::{
    Address, Card, ItemData, KdfParams, Kind, Login, Note, SYSTEM_SECRET_LEN, SystemSecret, Vault, VaultError,
};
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
    /// A card, address or note with nothing in it.
    #[error("the entry is empty")]
    EmptyItem,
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

/// The kinds of things the vault holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum VaultItemKind {
    Login,
    Card,
    Address,
    Note,
}

impl From<VaultItemKind> for Kind {
    fn from(kind: VaultItemKind) -> Self {
        match kind {
            VaultItemKind::Login => Kind::Login,
            VaultItemKind::Card => Kind::Card,
            VaultItemKind::Address => Kind::Address,
            VaultItemKind::Note => Kind::Note,
        }
    }
}

impl From<Kind> for VaultItemKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Login => VaultItemKind::Login,
            Kind::Card => VaultItemKind::Card,
            Kind::Address => VaultItemKind::Address,
            Kind::Note => VaultItemKind::Note,
        }
    }
}

/// An item as a list shows it (any kind): a title and a second line that is never a secret (a
/// card shows only its last four digits, a note nothing).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct VaultItemRecord {
    pub id: String,
    pub kind: VaultItemKind,
    pub title: String,
    pub subtitle: String,
    /// Unix seconds.
    pub created: i64,
    pub updated: i64,
}

/// A payment card, to add, to save over a card, or read back on demand.
#[derive(Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct CardFields {
    /// A name for the card ("Work Visa").
    pub label: String,
    pub cardholder: String,
    pub number: String,
    /// "MM/YY".
    pub expiry: String,
    /// The security code.
    pub cvc: String,
}

impl std::fmt::Debug for CardFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CardFields").field("label", &self.label).finish_non_exhaustive()
    }
}

/// A postal address with contact details.
#[derive(Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct AddressFields {
    pub name: String,
    pub street: String,
    pub city: String,
    pub zip: String,
    pub country: String,
    pub email: String,
    pub phone: String,
}

impl std::fmt::Debug for AddressFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AddressFields").finish_non_exhaustive()
    }
}

/// A secure note.
#[derive(Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct NoteFields {
    pub title: String,
    pub text: String,
}

impl std::fmt::Debug for NoteFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoteFields").finish_non_exhaustive()
    }
}

/// What the password check found for one login (Passwords › Security): never the password.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PasswordIssueRecord {
    pub id: String,
    /// Too short, or too simple for its length.
    pub weak: bool,
    /// Another site's login uses the same password.
    pub reused: bool,
    /// One of the passwords attackers try first.
    pub common: bool,
    /// Logins that share a reused password share this number (0, 1, ...); `None` when not
    /// reused. The number means nothing outside this report.
    pub reuse_group: Option<u32>,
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

    /// Adds the logins (and secure notes) of a CSV export of another browser or manager
    /// (duplicates skipped); returns how many were added.
    pub fn import_csv(&self, text: String) -> Result<u32, PasswordsError> {
        let text = Zeroizing::new(text);
        self.with(|vault| Ok(u32::try_from(vault.import_csv(&text)?).unwrap_or(u32::MAX)))
    }

    /// A portable export of everything in the vault (logins, cards, addresses, notes),
    /// encrypted with `password` (any password; the desktop restores it with "Add from an
    /// export"). There is deliberately no plain-text export.
    pub fn export_encrypted(&self, password: String) -> Result<Vec<u8>, PasswordsError> {
        let password = Zeroizing::new(password);
        self.with(|vault| Ok(vault.export_with_password(&password, KdfParams::DEFAULT)?))
    }

    /// Groups of registrable domains that share one sign-in (`passwords.related_domains`).
    pub fn set_related_domains(&self, groups: Vec<Vec<String>>) {
        lock(&self.vault).set_related(Related::new(&groups));
    }

    // MARK: Cards, addresses and secure notes

    /// The items of one kind whose title or second line matches `query`, by title. Never with
    /// secrets (a card shows its last four digits).
    pub fn items(&self, kind: VaultItemKind, query: String) -> Result<Vec<VaultItemRecord>, PasswordsError> {
        let kind = Kind::from(kind);
        self.with(|vault| {
            Ok(vault
                .items()
                .iter()
                .filter(|item| item.data.kind() == kind && item.data.matches(&query))
                .map(|item| VaultItemRecord {
                    id: item.id.clone(),
                    kind: item.data.kind().into(),
                    title: item.data.title(),
                    subtitle: item.data.subtitle(),
                    created: item.created,
                    updated: item.modified,
                })
                .collect())
        })
    }

    /// How many items of each kind there are (logins, cards, addresses, notes).
    pub fn item_counts(&self) -> Result<Vec<u32>, PasswordsError> {
        self.with(|vault| {
            Ok(Kind::ALL
                .iter()
                .map(|kind| {
                    u32::try_from(vault.items().iter().filter(|i| i.data.kind() == *kind).count())
                        .unwrap_or(u32::MAX)
                })
                .collect())
        })
    }

    /// A card's every field, number and security code included (the app asks the user again
    /// before it calls this for a card).
    pub fn reveal_card(&self, id: String) -> Result<CardFields, PasswordsError> {
        self.with(|vault| match vault.get(&id).map(|item| &item.data) {
            Some(ItemData::Card(c)) => Ok(CardFields {
                label: c.label.clone(),
                cardholder: c.cardholder.clone(),
                number: c.number.clone(),
                expiry: c.expiry.clone(),
                cvc: c.cvc.clone(),
            }),
            _ => Err(PasswordsError::NoSuchEntry),
        })
    }

    pub fn reveal_address(&self, id: String) -> Result<AddressFields, PasswordsError> {
        self.with(|vault| match vault.get(&id).map(|item| &item.data) {
            Some(ItemData::Address(a)) => Ok(AddressFields {
                name: a.name.clone(),
                street: a.street.clone(),
                city: a.city.clone(),
                zip: a.zip.clone(),
                country: a.country.clone(),
                email: a.email.clone(),
                phone: a.phone.clone(),
            }),
            _ => Err(PasswordsError::NoSuchEntry),
        })
    }

    pub fn reveal_note(&self, id: String) -> Result<NoteFields, PasswordsError> {
        self.with(|vault| match vault.get(&id).map(|item| &item.data) {
            Some(ItemData::Note(n)) => Ok(NoteFields { title: n.title.clone(), text: n.text.clone() }),
            _ => Err(PasswordsError::NoSuchEntry),
        })
    }

    /// Saves a new card; returns its id.
    pub fn add_card(&self, card: CardFields) -> Result<String, PasswordsError> {
        let data = card_data(card)?;
        self.with(|vault| Ok(vault.add(data)?))
    }

    pub fn update_card(&self, id: String, card: CardFields) -> Result<(), PasswordsError> {
        let data = card_data(card)?;
        self.update_kind(&id, Kind::Card, data)
    }

    /// Saves a new address; returns its id.
    pub fn add_address(&self, address: AddressFields) -> Result<String, PasswordsError> {
        let data = address_data(address)?;
        self.with(|vault| Ok(vault.add(data)?))
    }

    pub fn update_address(&self, id: String, address: AddressFields) -> Result<(), PasswordsError> {
        let data = address_data(address)?;
        self.update_kind(&id, Kind::Address, data)
    }

    /// Saves a new secure note; returns its id.
    pub fn add_note(&self, note: NoteFields) -> Result<String, PasswordsError> {
        let data = note_data(note)?;
        self.with(|vault| Ok(vault.add(data)?))
    }

    pub fn update_note(&self, id: String, note: NoteFields) -> Result<(), PasswordsError> {
        let data = note_data(note)?;
        self.update_kind(&id, Kind::Note, data)
    }

    /// Deletes any item (an unknown id is not an error).
    pub fn delete_item(&self, id: String) -> Result<(), PasswordsError> {
        self.with(|vault| Ok(vault.delete(&id)?))
    }

    // MARK: Password check

    /// The logins with a weak, reused or commonly used password (Passwords › Security).
    /// Everything is computed here on the unlocked items; nothing leaves the device.
    /// `weak_length` / `strong_length`: `passwords.weak_length` / `passwords.strong_length`.
    pub fn security_issues(
        &self,
        weak_length: u32,
        strong_length: u32,
    ) -> Result<Vec<PasswordIssueRecord>, PasswordsError> {
        let policy = Policy { weak_length: weak_length as usize, strong_length: strong_length as usize };
        self.with(|vault| {
            let found = audit::audit(vault.items(), policy);
            // Reused logins that share a password share a group number.
            let mut groups: Vec<&str> = Vec::new();
            let mut out: Vec<PasswordIssueRecord> = Vec::new();
            for item in vault.items() {
                let (Some(issues), ItemData::Login(login)) = (found.get(&item.id), &item.data) else {
                    continue;
                };
                let reuse_group = issues.reused.then(|| {
                    let at = groups.iter().position(|p| *p == login.password).unwrap_or_else(|| {
                        groups.push(login.password.as_str());
                        groups.len() - 1
                    });
                    u32::try_from(at).unwrap_or(u32::MAX)
                });
                out.push(PasswordIssueRecord {
                    id: item.id.clone(),
                    weak: issues.weak,
                    reused: issues.reused,
                    common: issues.common,
                    reuse_group,
                });
            }
            Ok(out)
        })
    }
}

impl PasswordVault {
    /// Runs `body` on the unlocked vault (an idle one locks first) and counts it as use.
    pub(crate) fn with<T>(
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

    /// Reads the unlocked vault without counting it as use (page scans must not keep an idle
    /// vault unlocked). `None` while locked.
    pub(crate) fn read<T>(&self, body: impl FnOnce(&Vault) -> T) -> Option<T> {
        let mut vault = lock(&self.vault);
        self.lock_if_idle_inner(&mut vault);
        vault.is_unlocked().then(|| body(&vault))
    }

    /// Saves `data` over the item `id` of kind `kind`.
    fn update_kind(&self, id: &str, kind: Kind, data: ItemData) -> Result<(), PasswordsError> {
        self.with(|vault| {
            if vault.get(id).map(|item| item.data.kind()) != Some(kind) {
                return Err(PasswordsError::NoSuchEntry);
            }
            Ok(vault.update(id, data)?)
        })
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

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

fn card_data(c: CardFields) -> Result<ItemData, PasswordsError> {
    if blank(&c.number) && blank(&c.label) {
        return Err(PasswordsError::EmptyItem);
    }
    Ok(ItemData::Card(Card {
        label: c.label.trim().to_owned(),
        cardholder: c.cardholder.trim().to_owned(),
        number: c.number.trim().to_owned(),
        expiry: c.expiry.trim().to_owned(),
        cvc: c.cvc.trim().to_owned(),
    }))
}

fn address_data(a: AddressFields) -> Result<ItemData, PasswordsError> {
    if blank(&a.name) && blank(&a.street) && blank(&a.city) && blank(&a.email) {
        return Err(PasswordsError::EmptyItem);
    }
    let t = |s: String| s.trim().to_owned();
    Ok(ItemData::Address(Address {
        name: t(a.name),
        street: t(a.street),
        city: t(a.city),
        zip: t(a.zip),
        country: t(a.country),
        email: t(a.email),
        phone: t(a.phone),
    }))
}

fn note_data(n: NoteFields) -> Result<ItemData, PasswordsError> {
    if blank(&n.title) && blank(&n.text) {
        return Err(PasswordsError::EmptyItem);
    }
    Ok(ItemData::Note(Note { title: n.title.trim().to_owned(), text: n.text }))
}

/// The groups of registrable domains that share a sign-in by default
/// (`passwords.related_domains`), for an app whose settings do not have the key.
#[uniffi::export]
pub fn default_related_domains() -> Vec<Vec<String>> {
    axion_config::Config::default().passwords.related_domains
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
    fn cards_addresses_and_notes() {
        let v = PasswordVault::in_memory(secret(4), 0.0).unwrap();
        let card = CardFields {
            label: "Work Visa".into(),
            cardholder: "A. Person".into(),
            number: "4111 1111 1111 1111".into(),
            expiry: "12/30".into(),
            cvc: "123".into(),
        };
        let card_id = v.add_card(card.clone()).unwrap();
        let address_id = v
            .add_address(AddressFields {
                name: "Home".into(),
                street: "Main St 1".into(),
                ..Default::default()
            })
            .unwrap();
        let note_id =
            v.add_note(NoteFields { title: "Wifi".into(), text: "hunter2-test-only".into() }).unwrap();
        assert!(matches!(v.add_card(CardFields::default()), Err(PasswordsError::EmptyItem)));
        assert!(matches!(v.add_note(NoteFields::default()), Err(PasswordsError::EmptyItem)));
        assert!(matches!(v.add_address(AddressFields::default()), Err(PasswordsError::EmptyItem)));
        v.add(input("example.com", "me", "pw")).unwrap();

        // Lists: masked, never secrets, and only the asked kind.
        let cards = v.items(VaultItemKind::Card, String::new()).unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!((cards[0].title.as_str(), cards[0].subtitle.as_str()), ("Work Visa", "•••• 1111"));
        let listed = format!("{:?}{:?}", cards, v.items(VaultItemKind::Note, String::new()).unwrap());
        assert!(!listed.contains("4111") && !listed.contains("123\"") && !listed.contains("hunter2"));
        assert_eq!(v.items(VaultItemKind::Address, "main".into()).unwrap().len(), 1);
        assert_eq!(v.items(VaultItemKind::Note, "hunter2".into()).unwrap().len(), 0, "text is not searched");
        assert_eq!(v.item_counts().unwrap(), vec![1, 1, 1, 1]);
        assert_eq!(v.entries().unwrap().len(), 1, "the login list holds logins only");

        // Secrets come back on demand only, and Debug hides them.
        let read = v.reveal_card(card_id.clone()).unwrap();
        assert_eq!((read.number.as_str(), read.cvc.as_str()), ("4111 1111 1111 1111", "123"));
        assert!(!format!("{read:?}").contains("4111"));
        assert_eq!(v.reveal_note(note_id.clone()).unwrap().text, "hunter2-test-only");
        assert_eq!(v.reveal_address(address_id.clone()).unwrap().street, "Main St 1");
        assert!(matches!(v.reveal_card(note_id.clone()), Err(PasswordsError::NoSuchEntry)));
        assert!(matches!(v.reveal(card_id.clone()), Err(PasswordsError::NoSuchEntry)), "a card is no login");

        // Editing keeps the kind; another kind's id is refused.
        v.update_card(card_id.clone(), CardFields { cvc: "999".into(), ..card }).unwrap();
        assert_eq!(v.reveal_card(card_id.clone()).unwrap().cvc, "999");
        assert!(matches!(
            v.update_note(card_id.clone(), NoteFields { title: "x".into(), text: String::new() }),
            Err(PasswordsError::NoSuchEntry)
        ));
        v.delete_item(card_id).unwrap();
        v.delete_item(note_id).unwrap();
        assert_eq!(v.item_counts().unwrap(), vec![1, 0, 1, 0]);
        v.lock();
        assert!(matches!(v.items(VaultItemKind::Card, String::new()), Err(PasswordsError::Locked)));
    }

    #[test]
    fn the_password_check_finds_weak_reused_and_common_passwords() {
        let v = PasswordVault::in_memory(secret(6), 0.0).unwrap();
        let a = v.add(input("https://a.example.com", "me", "Same-Pass-123")).unwrap();
        let b = v.add(input("https://b.example.org", "me", "Same-Pass-123")).unwrap();
        let c = v.add(input("https://c.one.net", "me", "Other-Pass-456!")).unwrap();
        let d = v.add(input("https://d.two.net", "me", "Other-Pass-456!")).unwrap();
        let weak = v.add(input("https://e.example.net", "me", "abc")).unwrap();
        let common = v.add(input("https://f.example.net", "me", "Password1")).unwrap();
        v.add(input("https://g.example.net", "me", "Strong-And-Unique-789")).unwrap();
        let issues = v.security_issues(8, 12).unwrap();
        let of = |id: &str| issues.iter().find(|i| i.id == id).cloned();
        let (ia, ib) = (of(&a).unwrap(), of(&b).unwrap());
        assert!(ia.reused && ib.reused && ia.reuse_group.is_some());
        assert_eq!(ia.reuse_group, ib.reuse_group);
        assert_ne!(of(&c).unwrap().reuse_group, ia.reuse_group, "another password, another group");
        assert_eq!(of(&c).unwrap().reuse_group, of(&d).unwrap().reuse_group);
        assert!(of(&weak).unwrap().weak && !of(&weak).unwrap().reused);
        assert!(of(&common).unwrap().common);
        assert_eq!(issues.len(), 6, "the strong unique one is not listed");
        assert!(!format!("{issues:?}").contains("Same-Pass"), "no password in the report");
        // A stricter policy flags more.
        assert!(v.security_issues(30, 40).unwrap().len() > issues.len());
    }

    #[test]
    fn the_export_is_encrypted_and_restorable_with_its_password() {
        let v = PasswordVault::in_memory(secret(2), 0.0).unwrap();
        v.add(input("example.com", "me", "test-only-pass")).unwrap();
        v.add_note(NoteFields { title: "n".into(), text: "t".into() }).unwrap();
        assert!(matches!(v.export_encrypted(String::new()), Err(PasswordsError::InvalidInput { .. })));
        let bytes = v.export_encrypted("export-pass".into()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("test-only-pass"));
        let other = PasswordVault::in_memory(secret(3), 0.0).unwrap();
        assert!(matches!(
            other.import_export(bytes.clone(), "nope".into()),
            Err(PasswordsError::WrongExportPassword)
        ));
        assert_eq!(other.import_export(bytes.clone(), "export-pass".into()).unwrap(), 2);
        assert_eq!(other.import_export(bytes, "export-pass".into()).unwrap(), 0, "no duplicates");
        assert_eq!(other.entries().unwrap().len(), 1);
        v.lock();
        assert!(matches!(v.export_encrypted("x".into()), Err(PasswordsError::Locked)));
    }

    #[test]
    fn related_domains_widen_what_a_login_matches() {
        let v = PasswordVault::in_memory(secret(7), 0.0).unwrap();
        v.add(input("https://youtube.com", "me", "pw")).unwrap();
        let none = v.read(|vault| vault.logins_for("https://google.com/x").len()).unwrap();
        assert_eq!(none, 0);
        v.set_related_domains(default_related_domains());
        assert_eq!(v.read(|vault| vault.logins_for("https://accounts.google.com/x").len()).unwrap(), 1);
        v.lock();
        assert!(v.read(|_| ()).is_none(), "a locked vault is not read");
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

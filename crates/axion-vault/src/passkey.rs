//! Passkeys (WebAuthn discoverable credentials) that Axion's platform authenticator made.
//!
//! Each passkey is a record of its own in the vault's `passkeys` table, encrypted like the
//! items (XChaCha20-Poly1305 under the vault key, its id authenticated alongside with a
//! `passkey:` prefix so a passkey and an item can never be swapped). The private key is a
//! PKCS#8 document as Chromium's virtual authenticator hands it out; it is only ever given
//! back to that authenticator, for one sign-in at the site it belongs to. Passkeys are never
//! exported (the portable export holds items only): they stay on this device.
//!
//! While locked, nothing of a passkey is in memory; decrypted records are wiped when dropped.

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::{Result, Vault, VaultError, crypto, new_id, now};

/// What is encrypted for each passkey.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, Zeroize)]
#[serde(default)]
pub struct Passkey {
    /// The credential id the site knows the passkey by.
    pub credential_id: Vec<u8>,
    /// The relying party (a registrable domain or a host, `example.com`).
    pub rp_id: String,
    /// The site's id for the account (`user.id`; opaque bytes).
    pub user_handle: Vec<u8>,
    pub user_name: String,
    pub user_display_name: String,
    /// The private key, PKCS#8 DER. Secret.
    pub private_key: Vec<u8>,
    /// The signature counter the authenticator last reported.
    pub sign_count: u32,
    /// WebAuthn's backup flags (BE, BS) as the credential was made with.
    pub backup_eligible: bool,
    pub backup_state: bool,
    /// Unix seconds of the last sign-in (0: never).
    pub last_used: i64,
}

/// Debug never shows the private key or the user handle.
impl std::fmt::Debug for Passkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Passkey({:?}, {:?})", self.rp_id, self.user_name)
    }
}

impl Passkey {
    /// The list's second line (never a secret).
    pub fn subtitle(&self) -> String {
        if self.user_display_name.trim().is_empty() || self.user_display_name == self.user_name {
            self.user_name.clone()
        } else {
            format!("{} ({})", self.user_name, self.user_display_name)
        }
    }

    /// Whether the search query matches the site or the account (case-insensitive).
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || format!("{} {} {}", self.rp_id, self.user_name, self.user_display_name)
                .to_lowercase()
                .contains(&query)
    }
}

/// A stored passkey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasskeyEntry {
    pub id: String,
    pub data: Passkey,
    /// Unix seconds.
    pub created: i64,
    pub modified: i64,
}

impl Drop for PasskeyEntry {
    fn drop(&mut self) {
        self.data.zeroize();
    }
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    data: Passkey,
    created: i64,
    modified: i64,
}

pub(crate) const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS passkeys (id TEXT PRIMARY KEY, nonce BLOB NOT NULL, data BLOB NOT NULL);";

fn aad(id: &str) -> Vec<u8> {
    format!("passkey:{id}").into_bytes()
}

impl Vault {
    /// Reads and decrypts every passkey with `key`.
    pub(crate) fn read_passkeys(&self, key: &crypto::Key) -> Result<Vec<PasskeyEntry>> {
        let mut stmt = self.conn.prepare("SELECT id, nonce, data FROM passkeys")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?, r.get::<_, Vec<u8>>(2)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, nonce, data) = row?;
            let plain = crypto::open(key, &nonce, &data, &aad(&id))
                .map_err(|_| VaultError::Corrupt("a passkey doesn't decrypt"))?;
            let envelope: Envelope =
                serde_json::from_slice(&plain).map_err(|_| VaultError::Corrupt("a passkey doesn't parse"))?;
            out.push(PasskeyEntry {
                id,
                data: envelope.data,
                created: envelope.created,
                modified: envelope.modified,
            });
        }
        out.sort_by_cached_key(|p| (p.data.rp_id.clone(), p.data.user_name.to_lowercase()));
        Ok(out)
    }

    fn write_passkey_with(&self, key: &crypto::Key, entry: &PasskeyEntry) -> Result<()> {
        let envelope =
            Envelope { data: entry.data.clone(), created: entry.created, modified: entry.modified };
        let plain =
            Zeroizing::new(serde_json::to_vec(&envelope).map_err(|_| VaultError::Corrupt("serialize"))?);
        drop(envelope);
        let (nonce, data) =
            crypto::seal(key, &plain, &aad(&entry.id)).map_err(|_| VaultError::Corrupt("encryption"))?;
        self.conn.execute(
            "INSERT INTO passkeys (id, nonce, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET nonce = excluded.nonce, data = excluded.data",
            rusqlite::params![entry.id, nonce.as_slice(), data],
        )?;
        Ok(())
    }

    /// Writes every passkey in memory again with `key` (password change, format upgrade).
    pub(crate) fn rewrite_passkeys(&self, key: &crypto::Key) -> Result<()> {
        for entry in &self.passkeys {
            self.write_passkey_with(key, entry)?;
        }
        Ok(())
    }

    /// Every passkey, by site and account (empty while locked).
    pub fn passkeys(&self) -> &[PasskeyEntry] {
        &self.passkeys
    }

    pub fn passkey(&self, id: &str) -> Option<&PasskeyEntry> {
        self.passkeys.iter().find(|p| p.id == id)
    }

    /// The passkeys of one relying party (exact RP id: WebAuthn scopes credentials to it).
    pub fn passkeys_for(&self, rp_id: &str) -> Vec<&PasskeyEntry> {
        self.passkeys.iter().filter(|p| p.data.rp_id.eq_ignore_ascii_case(rp_id)).collect()
    }

    /// The passkey of `rp_id` with this credential id.
    pub fn passkey_by_credential(&self, rp_id: &str, credential_id: &[u8]) -> Option<&PasskeyEntry> {
        self.passkeys_for(rp_id).into_iter().find(|p| p.data.credential_id == credential_id)
    }

    /// Stores a new passkey; returns its id. Like an authenticator, a new passkey replaces the
    /// one of the same site and account (same RP id and user handle) and one with the same
    /// credential id.
    pub fn add_passkey(&mut self, data: Passkey) -> Result<String> {
        let key = self.key()?.clone();
        if data.rp_id.is_empty() || data.credential_id.is_empty() || data.private_key.is_empty() {
            return Err(VaultError::Corrupt("an incomplete passkey"));
        }
        let replaced: Vec<String> = self
            .passkeys
            .iter()
            .filter(|p| {
                p.data.rp_id.eq_ignore_ascii_case(&data.rp_id)
                    && (p.data.credential_id == data.credential_id
                        || (!data.user_handle.is_empty() && p.data.user_handle == data.user_handle))
            })
            .map(|p| p.id.clone())
            .collect();
        let at = now();
        let entry = PasskeyEntry { id: new_id(), data, created: at, modified: at };
        let tx = self.conn.unchecked_transaction()?;
        for id in &replaced {
            self.conn.execute("DELETE FROM passkeys WHERE id = ?1", [id])?;
        }
        self.write_passkey_with(&key, &entry)?;
        tx.commit()?;
        self.passkeys.retain(|p| !replaced.contains(&p.id));
        let id = entry.id.clone();
        self.passkeys.push(entry);
        self.passkeys.sort_by_cached_key(|p| (p.data.rp_id.clone(), p.data.user_name.to_lowercase()));
        self.touch();
        Ok(id)
    }

    /// Records a sign-in: the counter the authenticator reported now (never lowered).
    pub fn passkey_used(&mut self, id: &str, sign_count: u32) -> Result<()> {
        let key = self.key()?.clone();
        let i = self.passkeys.iter().position(|p| p.id == id).ok_or(VaultError::NoSuchItem)?;
        let mut entry = self.passkeys[i].clone();
        entry.data.sign_count = entry.data.sign_count.max(sign_count);
        entry.data.last_used = now();
        entry.modified = entry.data.last_used;
        self.write_passkey_with(&key, &entry)?;
        self.passkeys[i] = entry;
        self.touch();
        Ok(())
    }

    pub fn delete_passkey(&mut self, id: &str) -> Result<()> {
        self.key()?;
        self.conn.execute("DELETE FROM passkeys WHERE id = ?1", [id])?;
        self.passkeys.retain(|p| p.id != id);
        self.touch();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{DeviceKey, KdfParams, MemoryDeviceKey};

    fn device() -> Arc<dyn DeviceKey> {
        Arc::new(MemoryDeviceKey::new([7; 32]))
    }

    fn passkey(rp: &str, user: &str, cred: u8) -> Passkey {
        Passkey {
            credential_id: vec![cred; 16],
            rp_id: rp.into(),
            user_handle: user.as_bytes().to_vec(),
            user_name: user.into(),
            user_display_name: user.to_uppercase(),
            private_key: b"test-only-pkcs8".to_vec(),
            sign_count: 0,
            ..Passkey::default()
        }
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("axion-passkey-{name}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn round_trip_through_the_file_and_password_change() {
        let path = scratch("round-trip");
        {
            let mut vault = Vault::open(&path, device()).unwrap();
            vault.setup_with("pw", KdfParams::TEST).unwrap();
            let id = vault.add_passkey(passkey("example.com", "ada", 1)).unwrap();
            vault.add_passkey(passkey("other.org", "bob", 2)).unwrap();
            vault.passkey_used(&id, 5).unwrap();
            vault.passkey_used(&id, 3).unwrap();
            vault.change_password("pw", "pw2").unwrap();
        }
        // On disk: nothing readable.
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(15).any(|w| w == b"test-only-pkcs8"), "the private key is encrypted");
        assert!(!raw.windows(11).any(|w| w == b"example.com"), "the site is encrypted");
        let mut vault = Vault::open(&path, device()).unwrap();
        assert!(vault.passkeys().is_empty(), "nothing while locked");
        assert!(matches!(vault.unlock("pw"), Err(VaultError::WrongPassword)));
        vault.unlock("pw2").unwrap();
        assert_eq!(vault.passkeys().len(), 2);
        let ada = vault.passkey_by_credential("EXAMPLE.com", &[1; 16]).unwrap();
        assert_eq!(ada.data.sign_count, 5, "the counter never goes down");
        assert!(ada.data.last_used > 0);
        assert_eq!(ada.data.private_key, b"test-only-pkcs8");
        assert!(vault.passkey_by_credential("other.org", &[1; 16]).is_none(), "scoped to the RP");
        vault.lock();
        assert!(vault.passkeys().is_empty(), "locking wipes them");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn listing_replacing_deleting_and_no_secrets_in_debug() {
        let mut vault = Vault::in_memory(device()).unwrap();
        assert!(matches!(
            vault.add_passkey(passkey("a.com", "x", 1)),
            Err(VaultError::NotSetUp | VaultError::Locked)
        ));
        vault.setup_with("pw", KdfParams::TEST).unwrap();
        vault.add_passkey(passkey("b.com", "zed", 1)).unwrap();
        vault.add_passkey(passkey("a.com", "ada", 2)).unwrap();
        let old = vault.add_passkey(passkey("a.com", "bob", 3)).unwrap();
        let sites: Vec<_> =
            vault.passkeys().iter().map(|p| (p.data.rp_id.as_str(), p.data.user_name.as_str())).collect();
        assert_eq!(sites, [("a.com", "ada"), ("a.com", "bob"), ("b.com", "zed")]);
        assert_eq!(vault.passkeys_for("a.com").len(), 2);
        // Same site and account: the new one replaces the old.
        let new = vault.add_passkey(passkey("a.com", "bob", 4)).unwrap();
        assert!(vault.passkey(&old).is_none());
        assert_eq!(vault.passkey(&new).unwrap().data.credential_id, vec![4; 16]);
        assert_eq!(vault.passkeys_for("a.com").len(), 2);
        assert!(vault.passkeys()[0].data.matches("ADA"));
        assert!(!vault.passkeys()[0].data.matches("test-only"), "keys are not searchable");
        let debug = format!("{:?}", vault.passkeys());
        assert!(!debug.contains("116, 101, 115, 116") && !debug.contains("test-only"), "{debug}");
        vault.delete_passkey(&new).unwrap();
        assert_eq!(vault.passkeys_for("a.com").len(), 1);
        assert!(vault.add_passkey(Passkey::default()).is_err(), "incomplete passkeys are refused");
        // Items and passkeys stay apart.
        assert!(vault.items().is_empty());
    }

    #[test]
    fn a_swapped_record_does_not_decrypt() {
        let mut vault = Vault::in_memory(device()).unwrap();
        vault.setup_with("pw", KdfParams::TEST).unwrap();
        let a = vault.add_passkey(passkey("a.com", "ada", 1)).unwrap();
        let b = vault.add_passkey(passkey("b.com", "bob", 2)).unwrap();
        // Put a's ciphertext under b's id.
        vault
            .conn
            .execute(
                "UPDATE passkeys SET nonce = (SELECT nonce FROM passkeys WHERE id = ?1),
                 data = (SELECT data FROM passkeys WHERE id = ?1) WHERE id = ?2",
                [&a, &b],
            )
            .unwrap();
        vault.lock();
        assert!(matches!(vault.unlock("pw"), Err(VaultError::Corrupt(_))));
    }

    #[test]
    fn entries_are_wiped_on_drop() {
        let mut data = passkey("a.com", "ada", 1);
        data.zeroize();
        assert!(data.private_key.is_empty() && data.rp_id.is_empty() && data.credential_id.is_empty());
    }
}

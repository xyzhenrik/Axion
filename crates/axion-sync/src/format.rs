//! The file format (see docs/sync-format.md): a plain header (magic, version, Argon2id cost,
//! salt, device id, nonce) followed by one XChaCha20-Poly1305 ciphertext of the JSON payload.
//! The whole header is authenticated as associated data, so nothing in it can be changed
//! without the file failing to open; nothing but the device id is readable without the
//! passphrase.

use std::collections::{BTreeMap, HashMap};

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::rand_core::RngCore;
use chacha20poly1305::aead::{Aead, OsRng, Payload as AeadPayload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::record::Record;

pub const MAGIC: &[u8; 8] = b"AXIONSYN";
pub const VERSION: u8 = 1;
pub const SALT_LEN: usize = 16;
pub const DEVICE_LEN: usize = 16;
pub const NONCE_LEN: usize = 24;
pub const TAG_LEN: usize = 16;
pub const HEADER_LEN: usize = 8 + 1 + 12 + SALT_LEN + DEVICE_LEN + NONCE_LEN;

/// Largest Argon2 cost a file may ask for (a hostile file must not make Axion allocate a
/// gigabyte or spin for minutes).
const MAX_MEMORY_KIB: u32 = 1024 * 1024;
const MAX_ITERATIONS: u32 = 16;
const MAX_PARALLELISM: u32 = 16;

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum FormatError {
    #[error("not an Axion sync file")]
    NotSync,
    #[error("the file is still being written or was cut short")]
    Truncated,
    #[error("the file is {size} bytes, more than the limit of {limit}")]
    TooLarge { size: u64, limit: u64 },
    #[error("the file has format version {0}, which this Axion does not know")]
    UnsupportedVersion(u8),
    #[error("the file asks for an unreasonable key derivation cost")]
    BadKdf,
    /// The key did not open the file: wrong passphrase, or the file was changed.
    #[error("wrong passphrase or damaged file")]
    Authentication,
    #[error("the file's content is damaged")]
    Corrupt,
    #[error("key derivation failed")]
    Kdf,
}

/// Argon2id cost, stored in each file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Kdf {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Kdf {
    pub const DEFAULT: Kdf = Kdf { memory_kib: 64 * 1024, iterations: 3, parallelism: 1 };
    /// Cheap parameters for tests.
    pub const TEST: Kdf = Kdf { memory_kib: 64, iterations: 1, parallelism: 1 };

    fn valid(self) -> bool {
        (8..=MAX_MEMORY_KIB).contains(&self.memory_kib)
            && (1..=MAX_ITERATIONS).contains(&self.iterations)
            && (1..=MAX_PARALLELISM).contains(&self.parallelism)
    }
}

/// The sync passphrase. Kept only in memory, wiped when dropped.
#[derive(Clone)]
pub struct Passphrase(Zeroizing<String>);

impl Passphrase {
    pub fn new(text: &str) -> Self {
        Passphrase(Zeroizing::new(text.to_owned()))
    }
}

impl std::fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Passphrase(..)")
    }
}

/// Derived keys by (salt, cost), so a file is opened (and this device's own file written) with
/// one derivation per session, not one per file operation.
#[derive(Default)]
pub struct KeyCache {
    /// The passphrase the keys belong to: a different one empties the cache.
    owner: Option<Passphrase>,
    keys: HashMap<([u8; SALT_LEN], Kdf), Zeroizing<[u8; 32]>>,
}

impl KeyCache {
    fn key(&mut self, pass: &Passphrase, salt: [u8; SALT_LEN], kdf: Kdf) -> Result<&[u8; 32], FormatError> {
        if self.owner.as_ref().is_none_or(|o| o.0.as_str() != pass.0.as_str()) {
            self.keys.clear();
            self.owner = Some(pass.clone());
        }
        let key = match self.keys.entry((salt, kdf)) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                let params = Params::new(kdf.memory_kib, kdf.iterations, kdf.parallelism, Some(32))
                    .map_err(|_| FormatError::Kdf)?;
                let mut key = Zeroizing::new([0u8; 32]);
                Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                    .hash_password_into(pass.0.as_bytes(), &salt, key.as_mut())
                    .map_err(|_| FormatError::Kdf)?;
                e.insert(key)
            }
        };
        Ok(&**key)
    }
}

/// What is decrypted: the records of one device's merged view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payload {
    /// Payload schema version (1).
    pub v: u32,
    /// When the file was written (unix milliseconds); informational.
    pub written_ms: u64,
    pub records: BTreeMap<String, Record>,
}

/// The readable start of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub kdf: Kdf,
    pub salt: [u8; SALT_LEN],
    pub device: [u8; DEVICE_LEN],
    pub nonce: [u8; NONCE_LEN],
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

fn write_header(h: &Header) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&h.kdf.memory_kib.to_le_bytes());
    out.extend_from_slice(&h.kdf.iterations.to_le_bytes());
    out.extend_from_slice(&h.kdf.parallelism.to_le_bytes());
    out.extend_from_slice(&h.salt);
    out.extend_from_slice(&h.device);
    out.extend_from_slice(&h.nonce);
    out
}

/// Reads the header of `bytes` without any key (the device id of a file, for example).
pub fn read_header(bytes: &[u8]) -> Result<Header, FormatError> {
    if bytes.len() < MAGIC.len() || &bytes[..MAGIC.len()] != MAGIC {
        // A prefix of the magic is a file that is still arriving.
        return Err(if bytes.len() < MAGIC.len() && MAGIC.starts_with(bytes) {
            FormatError::Truncated
        } else {
            FormatError::NotSync
        });
    }
    if bytes.len() < HEADER_LEN + TAG_LEN {
        return Err(FormatError::Truncated);
    }
    if bytes[8] != VERSION {
        return Err(FormatError::UnsupportedVersion(bytes[8]));
    }
    let u32_at = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let kdf = Kdf { memory_kib: u32_at(9), iterations: u32_at(13), parallelism: u32_at(17) };
    if !kdf.valid() {
        return Err(FormatError::BadKdf);
    }
    let mut salt = [0; SALT_LEN];
    salt.copy_from_slice(&bytes[21..21 + SALT_LEN]);
    let mut device = [0; DEVICE_LEN];
    device.copy_from_slice(&bytes[37..37 + DEVICE_LEN]);
    let mut nonce = [0; NONCE_LEN];
    nonce.copy_from_slice(&bytes[53..53 + NONCE_LEN]);
    Ok(Header { kdf, salt, device, nonce })
}

/// Encrypts `payload` into a file's bytes with a fresh random nonce.
pub fn encrypt(
    pass: &Passphrase,
    cache: &mut KeyCache,
    device: [u8; DEVICE_LEN],
    salt: [u8; SALT_LEN],
    kdf: Kdf,
    payload: &Payload,
) -> Result<Vec<u8>, FormatError> {
    if !kdf.valid() {
        return Err(FormatError::BadKdf);
    }
    let header = Header { kdf, salt, device, nonce: random() };
    let head = write_header(&header);
    let plain = Zeroizing::new(serde_json::to_vec(payload).map_err(|_| FormatError::Corrupt)?);
    let key = cache.key(pass, salt, kdf)?;
    let cipher = XChaCha20Poly1305::new(key.into());
    let sealed = cipher
        .encrypt(XNonce::from_slice(&header.nonce), AeadPayload { msg: &plain, aad: &head })
        .map_err(|_| FormatError::Kdf)?;
    let mut out = head;
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Opens a file's bytes; `max_bytes` caps the size accepted.
pub fn decrypt(
    pass: &Passphrase,
    cache: &mut KeyCache,
    bytes: &[u8],
    max_bytes: u64,
) -> Result<(Header, Payload), FormatError> {
    if bytes.len() as u64 > max_bytes {
        return Err(FormatError::TooLarge { size: bytes.len() as u64, limit: max_bytes });
    }
    let header = read_header(bytes)?;
    let key = cache.key(pass, header.salt, header.kdf)?;
    let cipher = XChaCha20Poly1305::new(key.into());
    let plain = cipher
        .decrypt(
            XNonce::from_slice(&header.nonce),
            AeadPayload { msg: &bytes[HEADER_LEN..], aad: &bytes[..HEADER_LEN] },
        )
        .map(Zeroizing::new)
        .map_err(|_| FormatError::Authentication)?;
    let payload: Payload = serde_json::from_slice(&plain).map_err(|_| FormatError::Corrupt)?;
    if payload.v != 1 {
        return Err(FormatError::Corrupt);
    }
    Ok((header, payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Hlc;
    use serde_json::json;

    fn payload() -> Payload {
        let mut records = BTreeMap::new();
        records.insert(
            "bm:https://a.example/".to_owned(),
            Record { hlc: Hlc { ms: 5, counter: 1, node: 7 }, value: Some(json!({"t": "A", "f": "x / y"})) },
        );
        records.insert("bm:https://gone.example/".to_owned(), Record { hlc: Hlc::default(), value: None });
        Payload { v: 1, written_ms: 99, records }
    }

    fn seal(pass: &str) -> Vec<u8> {
        encrypt(&Passphrase::new(pass), &mut KeyCache::default(), [3; 16], [4; 16], Kdf::TEST, &payload())
            .expect("encrypt")
    }

    #[test]
    fn round_trips() {
        let bytes = seal("correct horse");
        assert_eq!(read_header(&bytes).expect("header").device, [3; 16]);
        let (header, back) =
            decrypt(&Passphrase::new("correct horse"), &mut KeyCache::default(), &bytes, 1 << 20)
                .expect("open");
        assert_eq!(back, payload());
        assert_eq!((header.salt, header.kdf), ([4; 16], Kdf::TEST));
    }

    #[test]
    fn nothing_readable_beyond_the_header() {
        let bytes = seal("pw");
        let text = String::from_utf8_lossy(&bytes[HEADER_LEN..]);
        assert!(!text.contains("a.example") && !text.contains("records"));
        // Two seals of the same data differ (fresh nonce).
        assert_ne!(bytes, seal("pw"));
    }

    #[test]
    fn a_wrong_passphrase_is_refused() {
        let bytes = seal("right");
        let err = decrypt(&Passphrase::new("wrong"), &mut KeyCache::default(), &bytes, 1 << 20).unwrap_err();
        assert_eq!(err, FormatError::Authentication);
    }

    #[test]
    fn any_changed_byte_is_detected() {
        let bytes = seal("pw");
        let pass = Passphrase::new("pw");
        let mut cache = KeyCache::default();
        // Header bytes (past the magic and version, which have their own errors) and ciphertext.
        for at in (9..bytes.len()).step_by(7) {
            let mut bad = bytes.clone();
            bad[at] ^= 0x01;
            let result = decrypt(&pass, &mut cache, &bad, 1 << 20);
            assert!(result.is_err(), "a change at byte {at} went unnoticed");
        }
        // The last byte (the tag) too.
        let mut bad = bytes.clone();
        *bad.last_mut().expect("bytes") ^= 0xFF;
        assert_eq!(decrypt(&pass, &mut cache, &bad, 1 << 20).unwrap_err(), FormatError::Authentication);
    }

    #[test]
    fn truncated_foreign_and_hostile_files() {
        let bytes = seal("pw");
        let pass = Passphrase::new("pw");
        let mut cache = KeyCache::default();
        for cut in [0, 3, 8, 40, HEADER_LEN, HEADER_LEN + 10] {
            let e = decrypt(&pass, &mut cache, &bytes[..cut], 1 << 20).unwrap_err();
            assert_eq!(e, FormatError::Truncated, "{cut}");
        }
        assert_eq!(
            decrypt(&pass, &mut cache, &bytes[..HEADER_LEN + TAG_LEN + 1], 1 << 20).unwrap_err(),
            FormatError::Authentication
        );
        assert_eq!(
            decrypt(&pass, &mut cache, b"not a sync file at all, just text", 1 << 20).unwrap_err(),
            FormatError::NotSync
        );
        assert_eq!(
            decrypt(&pass, &mut cache, &bytes, 10).unwrap_err(),
            FormatError::TooLarge { size: bytes.len() as u64, limit: 10 }
        );
        let mut future = bytes.clone();
        future[8] = 9;
        assert_eq!(
            decrypt(&pass, &mut cache, &future, 1 << 20).unwrap_err(),
            FormatError::UnsupportedVersion(9)
        );
        let mut greedy = bytes.clone();
        greedy[9..13].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decrypt(&pass, &mut cache, &greedy, 1 << 20).unwrap_err(), FormatError::BadKdf);
    }
}

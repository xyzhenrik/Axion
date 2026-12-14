//! Release signatures: ed25519 over the bytes of `SHA256SUMS` (or of the manifest).
//!
//! A release publishes `SHA256SUMS.sig` next to `SHA256SUMS` (a manifest publishes
//! `<manifest url>.sig`): one line, the 64-byte signature as 128 hex characters. The public
//! key that checks it is pinned in the binary ([`PINNED_PUBLIC_KEYS`]); a download is only
//! trusted when the checksum file it is compared against verifies. The private key never
//! lives in the repository: `axion-sign` (and `tools/package.sh`) read it from a file at
//! release time.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

use crate::UpdateError;

/// The public keys whose signatures releases are accepted with, hex (32 bytes each).
///
/// **PLACEHOLDER**: this is the ed25519 base point, a valid key nobody holds the private half
/// of, so no real release verifies against it. The maintainer must generate the release
/// keypair (see docs/update-signing.md), put the public half here and keep the private half
/// outside the repository. A second entry allows a key rotation: ship the new key in one
/// release, sign with it from the next.
pub const PINNED_PUBLIC_KEYS: &[&str] = &["5866666666666666666666666666666666666666666666666666666666666666"];

/// What the updater requires of a download, and the keys it trusts.
#[derive(Clone, Debug)]
pub struct Verification {
    /// The checksum file must carry a valid signature.
    pub require_signature: bool,
    /// A SHA-256 for the downloaded file must be published.
    pub require_checksum: bool,
    keys: Vec<VerifyingKey>,
}

impl Verification {
    /// The policy of `[updates]`, checked against the pinned keys.
    pub fn from_updates(updates: &axion_config::Updates) -> Self {
        let keys = PINNED_PUBLIC_KEYS.iter().filter_map(|hex| parse_public_key(hex).ok()).collect();
        Self {
            require_signature: updates.require_signature,
            require_checksum: updates.require_checksum,
            keys,
        }
    }

    /// A policy with explicit keys (hex), for tests and tools; the pinned keys do not apply.
    pub fn with_keys(
        require_signature: bool,
        require_checksum: bool,
        public_keys_hex: &[&str],
    ) -> Result<Self, UpdateError> {
        let keys = public_keys_hex.iter().map(|k| parse_public_key(k)).collect::<Result<Vec<_>, _>>()?;
        Ok(Self { require_signature, require_checksum, keys })
    }

    /// Requires nothing (`updates.require_signature = false`, `updates.require_checksum = false`).
    pub fn unchecked() -> Self {
        Self { require_signature: false, require_checksum: false, keys: Vec::new() }
    }

    /// Fails with [`UpdateError::SignatureInvalid`] unless `signature_text` (hex) is a valid
    /// signature of `message` by one of the trusted keys.
    pub fn verify(&self, message: &[u8], signature_text: &str) -> Result<(), UpdateError> {
        let bytes = decode_hex(signature_text.split_whitespace().next().unwrap_or_default())
            .ok_or_else(|| UpdateError::SignatureInvalid("the signature is not hex".into()))?;
        let signature = Signature::from_slice(&bytes)
            .map_err(|_| UpdateError::SignatureInvalid("the signature has the wrong length".into()))?;
        if self.keys.iter().any(|key| key.verify_strict(message, &signature).is_ok()) {
            Ok(())
        } else {
            Err(UpdateError::SignatureInvalid("it does not match the key built into Axion".into()))
        }
    }
}

fn parse_public_key(hex: &str) -> Result<VerifyingKey, UpdateError> {
    let bytes = decode_hex(hex.trim())
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .ok_or_else(|| UpdateError::SignatureInvalid("a public key is 32 bytes of hex".into()))?;
    VerifyingKey::from_bytes(&bytes)
        .map_err(|e| UpdateError::SignatureInvalid(format!("bad public key: {e}")))
}

/// The signing key of a key file: its 32-byte seed as hex (whitespace around it is ignored).
pub fn signing_key_from_hex(text: &str) -> Result<SigningKey, UpdateError> {
    let bytes = decode_hex(text.trim())
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
        .ok_or_else(|| UpdateError::SignatureInvalid("a signing key is 32 bytes of hex".into()))?;
    Ok(SigningKey::from_bytes(&bytes))
}

/// The public half of `key`, hex: what [`PINNED_PUBLIC_KEYS`] holds.
pub fn public_key_hex(key: &SigningKey) -> String {
    encode_hex(key.verifying_key().as_bytes())
}

/// The signature of `message` as the one hex line of a `.sig` file.
pub fn sign(key: &SigningKey, message: &[u8]) -> String {
    encode_hex(&key.sign(message).to_bytes())
}

fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A throwaway test key: its seed is a fixed pattern, never used for anything real.
    pub(crate) fn test_key(byte: u8) -> SigningKey {
        SigningKey::from_bytes(&[byte; 32])
    }

    #[test]
    fn the_placeholder_key_parses_but_matches_no_signature() {
        let v = Verification::from_updates(&axion_config::Updates::default());
        assert_eq!(v.keys.len(), PINNED_PUBLIC_KEYS.len());
        assert!(v.verify(b"x", &sign(&test_key(1), b"x")).is_err());
    }

    #[test]
    fn signs_and_verifies() {
        let key = test_key(7);
        let v = Verification::with_keys(true, true, &[&public_key_hex(&key)]).expect("keys");
        let sig = sign(&key, b"sums");
        assert!(v.verify(b"sums", &sig).is_ok());
        assert!(v.verify(b"sums", &format!("{sig}\n")).is_ok());
        assert!(v.verify(b"sumz", &sig).is_err());
        assert!(v.verify(b"sums", "zz").is_err());
        assert!(v.verify(b"sums", &sig[..100]).is_err());
        let other = Verification::with_keys(true, true, &[&public_key_hex(&test_key(8))]).expect("keys");
        assert!(other.verify(b"sums", &sig).is_err());
    }

    #[test]
    fn key_files_are_hex_seeds() {
        let key = signing_key_from_hex(&format!("{}\n", "07".repeat(32))).expect("key");
        assert_eq!(public_key_hex(&key), public_key_hex(&test_key(7)));
        assert!(signing_key_from_hex("07").is_err());
    }
}

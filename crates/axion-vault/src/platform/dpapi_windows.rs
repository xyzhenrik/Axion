//! The device key's sealer on Windows: DPAPI (`CryptProtectData`), user scope. The blob opens
//! only for this Windows user on this machine (DPAPI's master key is derived from the user's
//! logon secret and kept by Windows), so it may sit in a plain file (`device.dpapi`), like the
//! TPM-sealed blob on Linux. A fixed entropy string ties the blob to Axion: another program of
//! the same user calling `CryptUnprotectData` on the file without it gets nothing.
//!
//! The rest is `SystemDeviceKey`'s: a key file (`device.key`, from a build without this) moves
//! into DPAPI, same secret, and is wiped only after the sealed blob reads back equal.

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::{Zeroize, Zeroizing};

use crate::crypto::KEY_LEN;
use crate::device::{DeviceKeyError, DeviceSecret};

/// Mixed into the protection (DPAPI's "optional entropy"); never change it, or existing blobs
/// stop opening.
const ENTROPY: &[u8] = b"axion-vault device key v1";

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    // DPAPI takes the input as mutable but only reads it.
    CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() }
}

fn error(what: &str) -> DeviceKeyError {
    DeviceKeyError::Tpm(format!("DPAPI: {what} failed ({})", std::io::Error::last_os_error()))
}

/// Takes DPAPI's output buffer: copies it out, wipes it and frees it.
///
/// # Safety
/// `out` must be a blob DPAPI filled in (`pbData` from `LocalAlloc`, `cbData` bytes long).
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
    if out.pbData.is_null() {
        return Zeroizing::new(Vec::new());
    }
    // SAFETY: the caller's contract: `cbData` readable and writable bytes at `pbData`.
    let data = unsafe { std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize) };
    let copy = Zeroizing::new(data.to_vec());
    data.zeroize();
    // SAFETY: DPAPI allocated the buffer with LocalAlloc; freed once.
    unsafe { LocalFree(out.pbData.cast()) };
    copy
}

pub fn seal(secret: &DeviceSecret) -> Result<Vec<u8>, DeviceKeyError> {
    let input = blob(secret.as_ref());
    let entropy = blob(ENTROPY);
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let description: Vec<u16> = "Axion device key\0".encode_utf16().collect();
    // SAFETY: valid input and entropy blobs that outlive the call, a NUL-terminated
    // description, no prompt (UI forbidden); `out` receives a LocalAlloc'd buffer.
    let ok = unsafe {
        CryptProtectData(
            &input,
            description.as_ptr(),
            &entropy,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    } != 0;
    if !ok {
        return Err(error("CryptProtectData"));
    }
    // SAFETY: filled in by the successful call above.
    Ok(unsafe { take(out) }.to_vec())
}

pub fn unseal(sealed: &[u8]) -> Result<DeviceSecret, DeviceKeyError> {
    let input = blob(sealed);
    let entropy = blob(ENTROPY);
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: as in `seal`; no description is asked back.
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            &entropy,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    } != 0;
    if !ok {
        return Err(error("CryptUnprotectData"));
    }
    // SAFETY: filled in by the successful call above.
    let plain = unsafe { take(out) };
    let array: [u8; KEY_LEN] = plain.as_slice().try_into().map_err(|_| DeviceKeyError::Damaged)?;
    Ok(Zeroizing::new(array))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_key_opens_again_and_garbage_does_not() {
        let secret: DeviceSecret = Zeroizing::new([7u8; KEY_LEN]);
        let sealed = seal(&secret).expect("seal");
        assert_ne!(sealed.as_slice(), secret.as_ref());
        assert_eq!(*unseal(&sealed).expect("unseal"), *secret);
        assert!(unseal(b"not a dpapi blob").is_err());
    }
}

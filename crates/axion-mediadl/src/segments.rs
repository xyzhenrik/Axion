//! Fetching the pieces of a stream: in parallel, each retried, AES-128 decrypted, each kept as
//! a file of its own until the track is joined. A piece that is on disk already is not
//! fetched again, so a stopped stream download resumes where it was.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use aes::Aes128;
use cbc::Decryptor;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockDecryptMut, KeyIvInit};

use crate::error::Failure;
use crate::hls::{Key, Piece};
use crate::http::Http;

/// What all tracks of one download have done together.
pub struct Counter {
    pub total: usize,
    pub done: AtomicUsize,
    pub bytes: AtomicU64,
}

impl Counter {
    pub fn new(total: usize) -> Self {
        Self { total, done: AtomicUsize::new(0), bytes: AtomicU64::new(0) }
    }

    pub fn fraction(&self) -> f32 {
        self.done.load(Ordering::Relaxed) as f32 / self.total.max(1) as f32
    }
}

/// AES-128-CBC with PKCS#7 padding (what `METHOD=AES-128` is).
pub fn decrypt(data: &[u8], key: &[u8], iv: &[u8; 16]) -> Result<Vec<u8>, Failure> {
    let key: [u8; 16] = key
        .try_into()
        .map_err(|_| Failure::Invalid(format!("the stream's key is {} bytes, not 16", key.len())))?;
    Decryptor::<Aes128>::new(&key.into(), iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(data)
        .map_err(|_| Failure::Invalid("a segment could not be decrypted (wrong key?)".into()))
}

/// The IV of a piece: the playlist's, else its media sequence number as a 128-bit big-endian.
pub fn iv_of(key: &Key, sequence: u64) -> [u8; 16] {
    key.iv.unwrap_or_else(|| {
        let mut iv = [0u8; 16];
        iv[8..].copy_from_slice(&sequence.to_be_bytes());
        iv
    })
}

/// Keys fetched so far (a stream uses one key for many segments).
#[derive(Default)]
pub struct Keys(Mutex<HashMap<String, Vec<u8>>>);

impl Keys {
    fn get(&self, http: &Http, uri: &str) -> Result<Vec<u8>, Failure> {
        if let Some(key) = self.0.lock().unwrap_or_else(PoisonError::into_inner).get(uri) {
            return Ok(key.clone());
        }
        let key = http.bytes(uri, None)?;
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(uri.to_owned(), key.clone());
        Ok(key)
    }
}

fn fetch_piece(http: &Http, keys: &Keys, piece: &Piece, out: &Path) -> Result<u64, Failure> {
    if let Ok(meta) = std::fs::metadata(out)
        && meta.len() > 0
    {
        return Ok(meta.len());
    }
    let range = piece.range.map(|(a, b)| (a, Some(b)));
    let mut data = http.bytes(&piece.uri, range)?;
    if let Some(key) = &piece.key {
        let key_bytes = keys.get(http, &key.uri)?;
        data = decrypt(&data, &key_bytes, &iv_of(key, piece.sequence))?;
    }
    if data.is_empty() {
        return Err(Failure::Invalid("an empty segment".into()));
    }
    let tmp = out.with_extension("tmp");
    File::create(&tmp).and_then(|mut f| f.write_all(&data)).map_err(Failure::from)?;
    std::fs::rename(&tmp, out).map_err(Failure::from)?;
    Ok(data.len() as u64)
}

/// Everything the pieces of one download share.
pub struct Fetcher<'a> {
    pub http: &'a Http,
    pub keys: Keys,
    pub counter: Counter,
    pub parallel: usize,
    /// Runs after every piece.
    pub tick: &'a (dyn Fn(&Counter) + Sync),
}

impl Fetcher<'_> {
    /// Fetches `init` and `pieces` into `dir` (one file each), `parallel` at a time, and
    /// returns the files in playing order.
    pub fn all(&self, dir: &Path, init: Option<&Piece>, pieces: &[Piece]) -> Result<Vec<PathBuf>, Failure> {
        std::fs::create_dir_all(dir).map_err(Failure::from)?;
        let mut jobs: Vec<(&Piece, PathBuf)> = Vec::new();
        if let Some(init) = init {
            jobs.push((init, dir.join("init.seg")));
        }
        for (i, piece) in pieces.iter().enumerate() {
            jobs.push((piece, dir.join(format!("{i:06}.seg"))));
        }
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let error: Mutex<Option<Failure>> = Mutex::new(None);
        std::thread::scope(|scope| {
            for _ in 0..self.parallel.clamp(1, jobs.len().max(1)) {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= jobs.len() || failed.load(Ordering::Relaxed) {
                            return;
                        }
                        let (piece, path) = &jobs[i];
                        match fetch_piece(self.http, &self.keys, piece, path) {
                            Ok(n) => {
                                self.counter.bytes.fetch_add(n, Ordering::Relaxed);
                                self.counter.done.fetch_add(1, Ordering::Relaxed);
                                (self.tick)(&self.counter);
                            }
                            Err(f) => {
                                failed.store(true, Ordering::Relaxed);
                                let mut slot = error.lock().unwrap_or_else(PoisonError::into_inner);
                                // A real failure beats the cancellation it caused in the others.
                                if slot.is_none() || *slot == Some(Failure::Cancelled) {
                                    *slot = Some(f);
                                }
                                return;
                            }
                        }
                    }
                });
            }
        });
        if let Some(f) = error.into_inner().unwrap_or_else(PoisonError::into_inner) {
            return Err(f);
        }
        Ok(jobs.into_iter().map(|(_, p)| p).collect())
    }
}

/// Joins files into one (and removes them).
pub fn concat(parts: &[PathBuf], out: &Path) -> Result<u64, Failure> {
    let mut file = File::create(out).map_err(Failure::from)?;
    let mut total = 0;
    let mut buffer = vec![0u8; 256 * 1024];
    for part in parts {
        let mut src = File::open(part).map_err(Failure::from)?;
        loop {
            let n = src.read(&mut buffer).map_err(Failure::from)?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n]).map_err(Failure::from)?;
            total += n as u64;
        }
    }
    file.flush().map_err(Failure::from)?;
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cbc::Encryptor;
    use cbc::cipher::BlockEncryptMut;

    fn encrypt(data: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Vec<u8> {
        Encryptor::<Aes128>::new(key.into(), iv.into()).encrypt_padded_vec_mut::<Pkcs7>(data)
    }

    #[test]
    fn aes_128_segments_decrypt() {
        let key = *b"0123456789abcdef";
        let iv = [7u8; 16];
        let plain: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        let secret = encrypt(&plain, &key, &iv);
        assert_ne!(secret, plain);
        assert_eq!(decrypt(&secret, &key, &iv).unwrap(), plain);
        // The wrong key is an error, not garbage.
        assert!(decrypt(&secret, b"fedcba9876543210", &iv).is_err());
        assert!(decrypt(&secret, b"short", &iv).is_err());
    }

    #[test]
    fn the_default_iv_is_the_sequence_number() {
        let key = Key { uri: String::new(), iv: None };
        let iv = iv_of(&key, 0x0102);
        assert_eq!(&iv[..14], &[0u8; 14]);
        assert_eq!(&iv[14..], &[1, 2]);
        let fixed = Key { uri: String::new(), iv: Some([9; 16]) };
        assert_eq!(iv_of(&fixed, 5), [9; 16]);
    }
}

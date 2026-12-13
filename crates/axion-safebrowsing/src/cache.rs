//! The on-disk form of one downloaded list: the sorted entry hashes, nothing else (the list's
//! text is not kept, which is what makes a million entries 8 MB).
//!
//! ```text
//! magic "AXSB" | version u32 | kind u8 | fetched u64 | n_hosts u64 | n_urls u64
//! hosts: n_hosts x u64 | urls: n_urls x u64 | checksum u64 (hash of everything before)
//! ```
//! All integers are little endian. A file with another magic or version, a wrong size or a bad
//! checksum is unusable (the list is downloaded again); it is never an error for the browser.

use std::path::{Path, PathBuf};

use crate::Kind;
use crate::host::{hash_bytes, hash64};
use crate::parse::Parsed;

pub const MAGIC: &[u8; 4] = b"AXSB";
/// Bump when the file layout or [`hash64`] changes: old files are then ignored.
pub const VERSION: u32 = 1;
const HEADER: usize = 4 + 4 + 1 + 8 + 8 + 8;

/// A list as cached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListData {
    pub kind: Kind,
    /// When it was downloaded (unix seconds).
    pub fetched: u64,
    pub entries: Parsed,
}

impl ListData {
    pub fn bytes(&self) -> usize {
        self.entries.len() * 8
    }

    /// The file's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER + self.bytes() + 8);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.push(self.kind.to_u8());
        out.extend_from_slice(&self.fetched.to_le_bytes());
        out.extend_from_slice(&(self.entries.hosts.len() as u64).to_le_bytes());
        out.extend_from_slice(&(self.entries.urls.len() as u64).to_le_bytes());
        for h in self.entries.hosts.iter().chain(&self.entries.urls) {
            out.extend_from_slice(&h.to_le_bytes());
        }
        let sum = checksum(&out);
        out.extend_from_slice(&sum.to_le_bytes());
        out
    }

    /// Reads a file's bytes; `None` when they are not a current, intact list.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < HEADER + 8 || &bytes[..4] != MAGIC {
            return None;
        }
        let u64_at = |i: usize| -> Option<u64> { Some(u64::from_le_bytes(bytes[i..i + 8].try_into().ok()?)) };
        if u32::from_le_bytes(bytes[4..8].try_into().ok()?) != VERSION {
            return None;
        }
        let kind = Kind::from_u8(bytes[8])?;
        let fetched = u64_at(9)?;
        let n_hosts = usize::try_from(u64_at(17)?).ok()?;
        let n_urls = usize::try_from(u64_at(25)?).ok()?;
        let total = n_hosts.checked_add(n_urls)?;
        if bytes.len() != HEADER + total.checked_mul(8)? + 8 {
            return None;
        }
        let (body, sum) = bytes.split_at(bytes.len() - 8);
        if checksum(body) != u64::from_le_bytes(sum.try_into().ok()?) {
            return None;
        }
        let (chunks, _) = body[HEADER..].as_chunks::<8>();
        let words: Vec<u64> = chunks.iter().map(|c| u64::from_le_bytes(*c)).collect();
        let (hosts, urls) = words.split_at(n_hosts);
        // A file that is not sorted would silently miss entries: refuse it.
        if !hosts.is_sorted() || !urls.is_sorted() {
            return None;
        }
        Some(Self {
            kind,
            fetched,
            entries: Parsed { hosts: hosts.to_vec(), urls: urls.to_vec(), skipped: 0 },
        })
    }
}

/// Hash of the bytes before the checksum (it only has to catch damage).
fn checksum(bytes: &[u8]) -> u64 {
    hash_bytes(bytes)
}

/// Writes through a temp file so a crash never leaves half a file behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

/// The cache directory of a profile's lists.
#[derive(Clone, Debug)]
pub struct Cache {
    dir: PathBuf,
}

impl Cache {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where the list from `url` is kept.
    pub fn path_of(&self, url: &str) -> PathBuf {
        self.dir.join(format!("{:016x}.sbl", hash64(url)))
    }

    pub fn read(&self, url: &str) -> Option<ListData> {
        ListData::decode(&std::fs::read(self.path_of(url)).ok()?)
    }

    pub fn write(&self, url: &str, data: &ListData) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.path_of(url), &data.encode())
    }

    /// When any list was last downloaded (`downloaded.stamp`, unix seconds).
    pub fn downloaded_at(&self) -> Option<u64> {
        std::fs::read_to_string(self.dir.join("downloaded.stamp")).ok()?.trim().parse().ok()
    }

    pub fn stamp_downloaded(&self, at: u64) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.dir.join("downloaded.stamp"), format!("{at}\n").as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_list;

    fn sample() -> ListData {
        ListData {
            kind: Kind::Malware,
            fetched: 1_800_000_000,
            entries: parse_list("evil.example\nworse.example\nhttp://1.2.3.4/a.sh\n"),
        }
    }

    #[test]
    fn a_list_survives_the_round_trip() {
        let data = sample();
        let back = ListData::decode(&data.encode()).unwrap();
        assert_eq!(back, data);
        assert_eq!(back.bytes(), 24);
    }

    #[test]
    fn another_version_or_damage_is_refused() {
        let good = sample().encode();
        let mut other = good.clone();
        other[4..8].copy_from_slice(&(VERSION + 1).to_le_bytes());
        assert_eq!(ListData::decode(&other), None, "a newer version is not guessed at");
        let mut damaged = good.clone();
        let last = damaged.len() - 12;
        damaged[last] ^= 0xff;
        assert_eq!(ListData::decode(&damaged), None);
        assert_eq!(ListData::decode(&good[..good.len() - 1]), None);
        assert_eq!(ListData::decode(b"nope"), None);
        let mut magic = good;
        magic[0] = b'X';
        assert_eq!(ListData::decode(&magic), None);
    }

    #[test]
    fn the_cache_writes_and_reads_files() {
        let dir = std::env::temp_dir().join(format!("axion-sb-cache-{}", std::process::id()));
        let cache = Cache::new(dir.clone());
        assert_eq!(cache.read("https://x.example/list"), None);
        cache.write("https://x.example/list", &sample()).unwrap();
        assert_eq!(cache.read("https://x.example/list"), Some(sample()));
        assert_eq!(cache.downloaded_at(), None);
        cache.stamp_downloaded(42).unwrap();
        assert_eq!(cache.downloaded_at(), Some(42));
        // A truncated file on disk is just "not cached".
        std::fs::write(cache.path_of("https://x.example/list"), b"AXSB").unwrap();
        assert_eq!(cache.read("https://x.example/list"), None);
        std::fs::remove_dir_all(dir).ok();
    }
}

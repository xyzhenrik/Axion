//! One sync round against the folder: read every device's file, merge, write this device's
//! file, and report what to apply locally.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::folder::{self, FolderError};
use crate::format::{self, FormatError, Kdf, KeyCache, Passphrase};
use crate::replica::{Change, Replica, Scope};

#[derive(Clone, Copy, Debug)]
pub struct Options<'a> {
    pub dir: &'a Path,
    pub passphrase: &'a Passphrase,
    /// Cost for this device's file.
    pub kdf: Kdf,
    /// Files larger than this are ignored.
    pub max_file_bytes: u64,
    /// Deletions are remembered this long.
    pub tombstone_ms: u64,
    pub now_ms: u64,
    /// This device's file is written at most this often...
    pub min_write_gap_ms: u64,
    /// ...unless forced ("Sync Now").
    pub force: bool,
    /// Caps per namespace on records kept (`("hi", 20000)`).
    pub caps: &'a [(&'a str, usize)],
}

/// A file that could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub file: String,
    pub error: FormatError,
}

#[derive(Debug, Default)]
pub struct Outcome {
    /// To apply to the local data.
    pub changes: Vec<Change>,
    /// Records stamped from local edits this round.
    pub local_edits: usize,
    /// Other devices' files that were read.
    pub files_read: usize,
    /// This device's file was written.
    pub wrote: bool,
    /// Files that could not be opened (still arriving ones are not listed).
    pub problems: Vec<Problem>,
    /// Files still being written by the sync tool.
    pub partial: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("the sync folder is not available: {0}")]
    FolderUnavailable(String),
    /// Every file (or this device's own earlier file) failed to open with this passphrase.
    #[error("wrong passphrase")]
    WrongPassphrase,
    #[error("{0}")]
    Write(String),
}

impl From<FolderError> for SyncError {
    fn from(e: FolderError) -> Self {
        match e {
            FolderError::Unavailable(m) => SyncError::FolderUnavailable(m),
            e @ FolderError::Write { .. } => SyncError::Write(e.to_string()),
        }
    }
}

/// The files already merged, by name: (size, modified time). A file that has not changed is
/// not read again; a changed or new one is.
pub type Seen = BTreeMap<String, (u64, u64)>;

/// Runs one round. `local` is the current local data of the namespaces in `scope`.
pub fn sync(
    replica: &mut Replica,
    cache: &mut KeyCache,
    seen: &mut Seen,
    local: &BTreeMap<String, Value>,
    scope: &Scope,
    o: &Options<'_>,
) -> Result<Outcome, SyncError> {
    let files = folder::list(o.dir)?;
    let own_name = folder::file_name(&replica.device());
    let mut outcome = Outcome::default();
    let mut own_present = false;
    let mut opened = 0usize;
    let mut refused = 0usize;

    // This device's own earlier file first: when it does not open, the passphrase is wrong
    // (or the file was replaced) and nothing is read or written.
    let mut order: Vec<_> = files.iter().collect();
    order.sort_by_key(|(name, ..)| name != &own_name);
    let mut incoming: Vec<BTreeMap<String, crate::record::Record>> = Vec::new();
    let mut merged_now: Vec<(String, (u64, u64))> = Vec::new();
    for (name, path, size, modified) in order {
        let is_own = *name == own_name;
        own_present |= is_own;
        if seen.get(name) == Some(&(*size, *modified)) {
            opened += 1;
            continue;
        }
        let bytes = match folder::read_limited(path, o.max_file_bytes) {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(size)) => {
                outcome.problems.push(Problem {
                    file: name.clone(),
                    error: FormatError::TooLarge { size, limit: o.max_file_bytes },
                });
                continue;
            }
            // Vanished between listing and reading (the sync tool replaced it): next round.
            Err(_) => {
                outcome.partial += 1;
                continue;
            }
        };
        match format::decrypt(o.passphrase, cache, &bytes, o.max_file_bytes) {
            Ok((header, payload)) => {
                opened += 1;
                merged_now.push((name.clone(), (*size, *modified)));
                if is_own || header.device != replica.device() {
                    if !is_own {
                        outcome.files_read += 1;
                    }
                    incoming.push(payload.records);
                }
            }
            Err(FormatError::Truncated) => outcome.partial += 1,
            Err(error @ FormatError::Authentication) => {
                if is_own {
                    return Err(SyncError::WrongPassphrase);
                }
                refused += 1;
                outcome.problems.push(Problem { file: name.clone(), error });
            }
            Err(error) => outcome.problems.push(Problem { file: name.clone(), error }),
        }
    }
    if refused > 0 && opened == 0 {
        return Err(SyncError::WrongPassphrase);
    }

    seen.retain(|name, _| files.iter().any(|(n, ..)| n == name));
    seen.extend(merged_now);
    outcome.local_edits = replica.local_changes(local, scope, o.now_ms);
    for records in &incoming {
        replica.merge_remote(records, scope);
    }
    replica.collect_garbage(o.now_ms, o.tombstone_ms, o.caps);
    outcome.changes = replica.pending(local, scope);

    let due = o.force
        || replica.last_write_ms() == 0
        || o.now_ms.saturating_sub(replica.last_write_ms()) >= o.min_write_gap_ms;
    if (replica.is_dirty() || !own_present) && due {
        let payload = replica.payload(scope, o.now_ms);
        let bytes = format::encrypt(o.passphrase, cache, replica.device(), replica.salt(), o.kdf, &payload)
            .map_err(|e| SyncError::Write(e.to_string()))?;
        folder::write_atomically(o.dir, &own_name, &bytes)?;
        seen.remove(&own_name);
        replica.wrote(o.now_ms);
        outcome.wrote = true;
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    struct Device {
        replica: Replica,
        cache: KeyCache,
        seen: Seen,
        local: BTreeMap<String, Value>,
    }

    impl Device {
        fn new() -> Self {
            Device {
                replica: Replica::new(),
                cache: KeyCache::default(),
                seen: Seen::new(),
                local: BTreeMap::new(),
            }
        }

        fn round(&mut self, dir: &Path, pass: &str, now_ms: u64) -> Result<Outcome, SyncError> {
            let scope = Scope::new().with("bm", true);
            let pass = Passphrase::new(pass);
            let options = Options {
                dir,
                passphrase: &pass,
                kdf: Kdf::TEST,
                max_file_bytes: 1 << 20,
                tombstone_ms: 1 << 40,
                now_ms,
                min_write_gap_ms: 0,
                force: false,
                caps: &[],
            };
            let out =
                sync(&mut self.replica, &mut self.cache, &mut self.seen, &self.local, &scope, &options)?;
            for c in &out.changes {
                match c {
                    Change::Upsert { key, value } => {
                        self.local.insert(key.clone(), value.clone());
                    }
                    Change::Delete { key } => {
                        self.local.remove(key);
                    }
                }
            }
            Ok(out)
        }
    }

    #[test]
    fn two_devices_meet_through_a_folder() {
        let dir = tempfile::tempdir().expect("dir");
        let (mut a, mut b) = (Device::new(), Device::new());
        a.local.insert("bm:https://one/".into(), json!({"t": "One"}));
        a.local.insert("bm:https://two/".into(), json!({"t": "Two"}));
        let out = a.round(dir.path(), "pw", 1000).expect("a");
        assert!(out.wrote);
        b.local.insert("bm:https://three/".into(), json!({"t": "Three"}));
        let out = b.round(dir.path(), "pw", 2000).expect("b");
        assert_eq!(out.files_read, 1);
        assert_eq!(b.local.len(), 3);
        // a deletes one, b edits another; they meet again.
        a.round(dir.path(), "pw", 3000).expect("a");
        assert_eq!(a.local.len(), 3);
        a.local.remove("bm:https://one/");
        b.local.insert("bm:https://two/".into(), json!({"t": "Two, edited"}));
        b.round(dir.path(), "pw", 4000).expect("b");
        a.round(dir.path(), "pw", 5000).expect("a");
        b.round(dir.path(), "pw", 6000).expect("b");
        a.round(dir.path(), "pw", 7000).expect("a");
        assert_eq!(a.local, b.local);
        assert_eq!(a.local.len(), 2);
        assert_eq!(a.local["bm:https://two/"], json!({"t": "Two, edited"}));
        // Only the two device files are in the folder (no temporaries).
        assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 2);
    }

    #[test]
    fn unchanged_files_are_not_read_again_but_changed_ones_are() {
        let dir = tempfile::tempdir().expect("dir");
        let (mut a, mut b) = (Device::new(), Device::new());
        a.local.insert("bm:x".into(), json!(1));
        a.round(dir.path(), "pw", 1000).expect("a");
        assert_eq!(b.round(dir.path(), "pw", 2000).expect("b").files_read, 1);
        assert_eq!(b.round(dir.path(), "pw", 3000).expect("b").files_read, 0);
        a.local.insert("bm:y".into(), json!(2));
        a.round(dir.path(), "pw", 4000).expect("a");
        assert_eq!(b.round(dir.path(), "pw", 5000).expect("b").files_read, 1);
        assert_eq!(b.local.len(), 2);
    }

    #[test]
    fn nothing_is_rewritten_without_changes_and_writes_are_spaced() {
        let dir = tempfile::tempdir().expect("dir");
        let mut a = Device::new();
        a.local.insert("bm:x".into(), json!(1));
        assert!(a.round(dir.path(), "pw", 1000).expect("round").wrote);
        assert!(!a.round(dir.path(), "pw", 2000).expect("round").wrote);
        // With a 30 s gap a change waits, and goes out once the gap is over.
        a.local.insert("bm:y".into(), json!(2));
        let pass = Passphrase::new("pw");
        let scope = Scope::new().with("bm", true);
        let mut options = Options {
            dir: dir.path(),
            passphrase: &pass,
            kdf: Kdf::TEST,
            max_file_bytes: 1 << 20,
            tombstone_ms: 1 << 40,
            now_ms: 5000,
            min_write_gap_ms: 30_000,
            force: false,
            caps: &[],
        };
        assert!(
            !sync(&mut a.replica, &mut a.cache, &mut a.seen, &a.local, &scope, &options).expect("sync").wrote
        );
        options.now_ms = 40_000;
        assert!(
            sync(&mut a.replica, &mut a.cache, &mut a.seen, &a.local, &scope, &options).expect("sync").wrote
        );
        options.now_ms = 41_000;
        a.local.insert("bm:z".into(), json!(3));
        options.force = true;
        assert!(
            sync(&mut a.replica, &mut a.cache, &mut a.seen, &a.local, &scope, &options).expect("sync").wrote
        );
    }

    #[test]
    fn a_wrong_passphrase_is_reported_and_nothing_is_overwritten() {
        let dir = tempfile::tempdir().expect("dir");
        let (mut a, mut b) = (Device::new(), Device::new());
        a.local.insert("bm:x".into(), json!(1));
        a.round(dir.path(), "right", 1000).expect("a");
        let before = fs::read(dir.path().join(folder::file_name(&a.replica.device()))).expect("read");
        assert!(matches!(b.round(dir.path(), "wrong", 2000), Err(SyncError::WrongPassphrase)));
        assert!(b.local.is_empty());
        // The device that wrote the file does not overwrite it with another passphrase either.
        assert!(matches!(a.round(dir.path(), "wrong", 3000), Err(SyncError::WrongPassphrase)));
        let after = fs::read(dir.path().join(folder::file_name(&a.replica.device()))).expect("read");
        assert_eq!(before, after);
    }

    #[test]
    fn tampered_partial_and_foreign_files_are_ignored() {
        let dir = tempfile::tempdir().expect("dir");
        let (mut a, mut b, mut c) = (Device::new(), Device::new(), Device::new());
        a.local.insert("bm:good".into(), json!(1));
        a.round(dir.path(), "pw", 1000).expect("a");
        b.local.insert("bm:other".into(), json!(2));
        b.round(dir.path(), "pw", 1500).expect("b");
        // b's file is damaged in the middle; a partial file and a stray file lie around too.
        let b_path = dir.path().join(folder::file_name(&b.replica.device()));
        let mut bytes = fs::read(&b_path).expect("read");
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0x55;
        fs::write(&b_path, &bytes).expect("write");
        fs::write(dir.path().join(folder::file_name(&[9; 16])), &bytes[..40]).expect("partial");
        fs::write(dir.path().join("axion-sync-notes.txt"), "hello").expect("stray");
        fs::write(dir.path().join(".syncthing.x.tmp"), "half").expect("tmp");
        let out = c.round(dir.path(), "pw", 2000).expect("c");
        assert_eq!(c.local.keys().collect::<Vec<_>>(), vec!["bm:good"]);
        assert_eq!(out.files_read, 1);
        assert_eq!(out.partial, 1);
        assert_eq!(out.problems.len(), 1);
        assert_eq!(out.problems[0].error, FormatError::Authentication);
        assert!(out.wrote, "c still publishes its own file");
    }

    #[test]
    fn oversized_files_are_skipped_and_a_missing_folder_is_reported() {
        let dir = tempfile::tempdir().expect("dir");
        let mut a = Device::new();
        a.local.insert("bm:x".into(), json!("x".repeat(500)));
        a.round(dir.path(), "pw", 1000).expect("a");
        let mut b = Device::new();
        let pass = Passphrase::new("pw");
        let scope = Scope::new().with("bm", true);
        let options = Options {
            dir: dir.path(),
            passphrase: &pass,
            kdf: Kdf::TEST,
            max_file_bytes: 100,
            tombstone_ms: 1 << 40,
            now_ms: 2000,
            min_write_gap_ms: 0,
            force: false,
            caps: &[],
        };
        let out = sync(&mut b.replica, &mut b.cache, &mut b.seen, &b.local, &scope, &options).expect("sync");
        assert!(matches!(out.problems[0].error, FormatError::TooLarge { .. }));
        let gone = dir.path().join("unplugged");
        let options = Options { dir: &gone, ..options };
        assert!(matches!(
            sync(&mut b.replica, &mut b.cache, &mut b.seen, &b.local, &scope, &options),
            Err(SyncError::FolderUnavailable(_))
        ));
    }
}

//! The shared folder: one file per device, written atomically, read defensively.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::format::DEVICE_LEN;

/// The extension of a device's file.
pub const EXTENSION: &str = "axsync";

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn device_hex(device: &[u8; DEVICE_LEN]) -> String {
    hex(device)
}

/// `axion-sync-<32 hex digits>.axsync`
pub fn file_name(device: &[u8; DEVICE_LEN]) -> String {
    format!("axion-sync-{}.{EXTENSION}", device_hex(device))
}

/// Whether `name` is a device file (not a temporary file of this or another sync tool).
pub fn is_device_file(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("axion-sync-") else { return false };
    let Some(id) = rest.strip_suffix(&format!(".{EXTENSION}")) else { return false };
    id.len() == DEVICE_LEN * 2 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error("the sync folder is not available: {0}")]
    Unavailable(String),
    #[error("writing {path}: {source}")]
    Write { path: PathBuf, source: std::io::Error },
}

/// The device files in `dir` as (name, path, size, modified time in nanoseconds), sorted by name. A folder
/// that cannot be listed is `Unavailable` (unplugged stick, unmounted share).
pub fn list(dir: &Path) -> Result<Vec<(String, PathBuf, u64, u64)>, FolderError> {
    let entries = fs::read_dir(dir).map_err(|e| FolderError::Unavailable(e.to_string()))?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_device_file(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
        out.push((name, entry.path(), meta.len(), modified));
    }
    out.sort();
    Ok(out)
}

/// Reads a file at most `max` bytes long (larger ones are not read at all).
pub fn read_limited(path: &Path, max: u64) -> std::io::Result<Result<Vec<u8>, u64>> {
    let size = fs::metadata(path)?.len();
    if size > max {
        return Ok(Err(size));
    }
    Ok(Ok(fs::read(path)?))
}

/// Writes `bytes` as `dir/name` by writing a temporary file in the same folder (named so that
/// [`is_device_file`] rejects it and other devices ignore it), syncing it to disk and renaming
/// it over the target. A reader sees the old file or the new one, never half of one.
pub fn write_atomically(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), FolderError> {
    let target = dir.join(name);
    let tmp = dir.join(format!(
        ".{name}.{}.tmp",
        crate::format::random::<4>().iter().map(|b| format!("{b:02x}")).collect::<String>()
    ));
    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &target)
    })();
    if let Err(source) = result {
        let _ = fs::remove_file(&tmp);
        let missing = !dir.is_dir();
        return Err(if missing {
            FolderError::Unavailable(source.to_string())
        } else {
            FolderError::Write { path: target, source }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let name = file_name(&[0xab; 16]);
        assert!(is_device_file(&name));
        assert!(!is_device_file(&format!(".{name}.1234.tmp")));
        assert!(!is_device_file("axion-sync-xyz.axsync"));
        assert!(!is_device_file("notes.txt"));
        assert!(!is_device_file(&format!("{name}.sync-conflict")));
    }

    #[test]
    fn atomic_writes_replace_and_leave_no_temporaries() {
        let dir = tempfile::tempdir().expect("dir");
        let name = file_name(&[1; 16]);
        write_atomically(dir.path(), &name, b"first").expect("write");
        write_atomically(dir.path(), &name, b"second").expect("write");
        assert_eq!(fs::read(dir.path().join(&name)).expect("read"), b"second");
        let all: Vec<_> = fs::read_dir(dir.path()).expect("list").flatten().collect();
        assert_eq!(all.len(), 1);
        assert_eq!(list(dir.path()).expect("list").len(), 1);
    }

    #[test]
    fn a_missing_folder_is_unavailable_and_big_files_are_not_read() {
        let dir = tempfile::tempdir().expect("dir");
        let gone = dir.path().join("gone");
        assert!(matches!(list(&gone), Err(FolderError::Unavailable(_))));
        assert!(matches!(write_atomically(&gone, "x", b"y"), Err(FolderError::Unavailable(_))));
        let f = dir.path().join("f");
        fs::write(&f, [0u8; 100]).expect("write");
        assert_eq!(read_limited(&f, 10).expect("meta"), Err(100));
        assert_eq!(read_limited(&f, 1000).expect("read").expect("small").len(), 100);
    }
}

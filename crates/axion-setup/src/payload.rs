//! The app inside the setup: `axion-setup.exe` is the setup program, then the payload (a
//! gzip-compressed tar of the release folder), then a 16-byte trailer: the payload's length
//! (little-endian u64) and [`MAGIC`]. `tools/package-windows.sh` appends both.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Take};
use std::path::{Component, Path, PathBuf};

use crate::SetupError;

/// The trailer's last eight bytes.
pub const MAGIC: &[u8; 8] = b"AXSETUP1";
/// Trailer size: length + magic.
pub const TRAILER_LEN: u64 = 16;

/// The trailer for a payload of `len` bytes.
pub fn trailer(len: u64) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&len.to_le_bytes());
    out[8..].copy_from_slice(MAGIC);
    out
}

/// Where the payload lies in a file of `file_len` bytes ending with `tail` (its last 16
/// bytes): `(offset, len)`, or `None` when the file carries none.
pub fn locate(file_len: u64, tail: &[u8; 16]) -> Option<(u64, u64)> {
    if &tail[8..] != MAGIC {
        return None;
    }
    let mut len = [0u8; 8];
    len.copy_from_slice(&tail[..8]);
    let len = u64::from_le_bytes(len);
    let offset = file_len.checked_sub(TRAILER_LEN)?.checked_sub(len)?;
    Some((offset, len))
}

/// The payload of the setup file `exe`, and the length of the setup program before it.
pub fn open(exe: &Path) -> Result<(Take<File>, u64), SetupError> {
    let mut file = File::open(exe)?;
    let file_len = file.metadata()?.len();
    if file_len < TRAILER_LEN {
        return Err(SetupError::NoPayload);
    }
    file.seek(SeekFrom::End(-(TRAILER_LEN as i64)))?;
    let mut tail = [0u8; 16];
    file.read_exact(&mut tail)?;
    let (offset, len) = locate(file_len, &tail).ok_or(SetupError::NoPayload)?;
    file.seek(SeekFrom::Start(offset))?;
    Ok((file.take(len), offset))
}

/// Unpacks a payload into `dir`. The archive holds one top folder (`axion-X.Y.Z-windows-x86_64`),
/// which is dropped; an entry that would land outside `dir` (absolute, `..`) is refused.
/// Returns the bytes written.
pub fn unpack(payload: impl Read, dir: &Path) -> Result<u64, SetupError> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(payload));
    let mut written = 0;
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let Some(relative) = inner_path(&path) else { continue };
        let target = dir.join(&relative);
        if entry.header().entry_type().is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        written += std::io::copy(&mut entry, &mut out)?;
    }
    Ok(written)
}

/// An archive path without its top folder; `None` for the top folder itself and for anything
/// that is not a plain relative path.
fn inner_path(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    match parts.next()? {
        Component::Normal(_) => {}
        _ => return None,
    }
    let mut out = PathBuf::new();
    for part in parts {
        match part {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trailer_points_at_the_payload() {
        let t = trailer(1234);
        assert_eq!(locate(10_000, &t), Some((10_000 - 16 - 1234, 1234)));
        // A plain exe, a too long length.
        assert_eq!(locate(10_000, &[0u8; 16]), None);
        assert_eq!(locate(100, &trailer(1234)), None);
    }

    #[test]
    fn archive_paths_lose_their_top_folder_and_never_leave_the_target() {
        assert_eq!(inner_path(Path::new("axion-0.4.1/axion.exe")), Some(PathBuf::from("axion.exe")));
        assert_eq!(
            inner_path(Path::new("axion-0.4.1/locales/de.pak")),
            Some(PathBuf::from("locales/de.pak"))
        );
        assert_eq!(inner_path(Path::new("axion-0.4.1/")), None);
        assert_eq!(inner_path(Path::new("axion-0.4.1/../evil.dll")), None);
        assert_eq!(inner_path(Path::new("/abs/axion.exe")), None);
    }

    #[test]
    fn a_setup_file_round_trips() {
        let dir = std::env::temp_dir().join(format!("axion-setup-payload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        // The payload: a tar.gz with a top folder.
        let mut tar =
            tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (name, body) in [("axion-1.0.0/axion.exe", &b"exe"[..]), ("axion-1.0.0/locales/de.pak", b"pak")] {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, name, body).expect("append");
        }
        let payload = tar.into_inner().expect("tar").finish().expect("gz");
        let exe = dir.join("axion-setup.exe");
        let mut file = b"MZ setup program".to_vec();
        file.extend_from_slice(&payload);
        file.extend_from_slice(&trailer(payload.len() as u64));
        std::fs::write(&exe, &file).expect("write");

        let (reader, program_len) = open(&exe).expect("payload");
        assert_eq!(program_len, 16);
        let out = dir.join("out");
        assert_eq!(unpack(reader, &out).expect("unpack"), 6);
        assert_eq!(std::fs::read(out.join("axion.exe")).expect("exe"), b"exe");
        assert_eq!(std::fs::read(out.join("locales/de.pak")).expect("pak"), b"pak");

        std::fs::write(&exe, b"MZ no payload here at all").expect("write");
        assert!(matches!(open(&exe), Err(SetupError::NoPayload)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

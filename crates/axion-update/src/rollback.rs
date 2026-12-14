//! Going back to the version an update replaced.
//!
//! An AppImage update keeps the previous image as `<name>.old`; a tarball update keeps the
//! previous tree as `<dir>.old-<version>` (see [`crate::install::swap_in`] and
//! [`crate::tarball::apply_staged`]). Rolling back swaps the two: the bad version becomes the
//! backup, so a second rollback goes forward again. Nothing is downloaded and nothing but
//! the installation and its siblings is touched.

use std::path::{Path, PathBuf};

use crate::UpdateError;
use crate::install::{InstallKind, ensure_elf};
use crate::tarball::{self, file_safe, installed_version, is_tarball_dir, sibling};

/// The AppImage's backup: `<name>.old`.
fn appimage_backup(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(".old");
    PathBuf::from(name)
}

/// The newest `<dir>.old-*` that still looks like an installation.
fn tarball_backup(dir: &Path) -> Option<PathBuf> {
    let (parent, name) = (dir.parent()?, dir.file_name()?);
    let prefix = format!("{}.old-", name.to_string_lossy());
    std::fs::read_dir(parent)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix) && is_tarball_dir(&e.path()))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// Whether there is a previous version to go back to for this installation.
pub fn rollback_available(kind: &InstallKind) -> bool {
    match kind {
        InstallKind::AppImage { path } => appimage_backup(path).is_file(),
        InstallKind::Tarball { dir } => tarball_backup(dir).is_some(),
        InstallKind::SourceCheckout { .. } | InstallKind::Other => false,
    }
}

/// Restores the previous version; returns the path of the restored installation (the
/// AppImage file or the tarball folder). The version it replaces becomes the new backup.
pub fn rollback(kind: &InstallKind) -> Result<PathBuf, UpdateError> {
    match kind {
        InstallKind::AppImage { path } => rollback_appimage(path),
        InstallKind::Tarball { dir } => rollback_tarball(dir),
        InstallKind::SourceCheckout { .. } | InstallKind::Other => Err(UpdateError::NotSelfUpdating),
    }
}

fn rollback_appimage(target: &Path) -> Result<PathBuf, UpdateError> {
    let backup = appimage_backup(target);
    if !backup.is_file() {
        return Err(UpdateError::NoBackup);
    }
    // A damaged or foreign file must never replace the working image.
    ensure_elf(&backup)?;
    let mut tmp_name = target.as_os_str().to_owned();
    tmp_name.push(".rollback");
    let tmp = PathBuf::from(tmp_name);
    let _ = std::fs::remove_file(&tmp);
    std::fs::rename(target, &tmp).map_err(|e| UpdateError::io_path("moving aside", target, e))?;
    if let Err(e) = std::fs::rename(&backup, target) {
        if let Err(undo) = std::fs::rename(&tmp, target) {
            tracing::error!("could not restore {} from {}: {undo}", target.display(), tmp.display());
        }
        return Err(UpdateError::io_path("restoring", &backup, e));
    }
    std::fs::rename(&tmp, &backup).map_err(|e| UpdateError::io_path("keeping", &tmp, e))?;
    Ok(target.to_path_buf())
}

fn rollback_tarball(dir: &Path) -> Result<PathBuf, UpdateError> {
    tarball::check_writable(dir)?;
    let backup = tarball_backup(dir).ok_or(UpdateError::NoBackup)?;
    let current_version = installed_version(dir).unwrap_or_else(|| "previous".into());
    let keep = sibling(dir, &format!(".old-{}", file_safe(&current_version)))?;
    let tmp = sibling(dir, ".rollback")?;
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp).map_err(|e| UpdateError::io_path("removing", &tmp, e))?;
    }
    std::fs::rename(dir, &tmp).map_err(|e| UpdateError::io_path("moving aside", dir, e))?;
    if let Err(e) = std::fs::rename(&backup, dir) {
        if let Err(undo) = std::fs::rename(&tmp, dir) {
            tracing::error!("could not restore {} from {}: {undo}", dir.display(), tmp.display());
        }
        return Err(UpdateError::io_path("restoring", &backup, e));
    }
    // The same version twice: the stale backup of it makes room.
    if keep.exists() {
        let _ = std::fs::remove_dir_all(&keep);
    }
    std::fs::rename(&tmp, &keep).map_err(|e| UpdateError::io_path("keeping", &tmp, e))?;
    Ok(dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elf(tag: &str) -> Vec<u8> {
        let mut bytes = b"\x7fELF".to_vec();
        bytes.extend_from_slice(tag.as_bytes());
        bytes
    }

    fn install_tree(dir: &Path, version: &str) {
        std::fs::create_dir_all(dir.join("usr/bin")).expect("mkdir");
        std::fs::write(dir.join("usr/bin/axion"), version).expect("write");
        std::fs::write(
            dir.join("axion-install.json"),
            format!(r#"{{"kind":"tarball","version":"{version}"}}"#),
        )
        .expect("write");
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("read_dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_appimage_goes_back_and_forward() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("Axion.AppImage");
        std::fs::write(&target, elf("new")).expect("write");
        std::fs::write(dir.path().join("Axion.AppImage.old"), elf("old")).expect("write");
        let kind = InstallKind::AppImage { path: target.clone() };
        assert!(rollback_available(&kind));
        assert_eq!(rollback(&kind).expect("rolls back"), target);
        assert_eq!(std::fs::read(&target).expect("read"), elf("old"));
        assert_eq!(std::fs::read(dir.path().join("Axion.AppImage.old")).expect("read"), elf("new"));
        assert_eq!(names(dir.path()), ["Axion.AppImage", "Axion.AppImage.old"]);
        rollback(&kind).expect("and forward again");
        assert_eq!(std::fs::read(&target).expect("read"), elf("new"));
    }

    #[test]
    fn an_appimage_without_a_usable_backup_stays_as_it_is() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("Axion.AppImage");
        std::fs::write(&target, elf("current")).expect("write");
        let kind = InstallKind::AppImage { path: target.clone() };
        assert!(!rollback_available(&kind));
        assert!(matches!(rollback(&kind), Err(UpdateError::NoBackup)));
        std::fs::write(dir.path().join("Axion.AppImage.old"), b"an error page").expect("write");
        assert!(matches!(rollback(&kind), Err(UpdateError::Parse(_))));
        assert_eq!(std::fs::read(&target).expect("read"), elf("current"));
        assert_eq!(names(dir.path()), ["Axion.AppImage", "Axion.AppImage.old"]);
    }

    #[test]
    fn a_tarball_goes_back_and_keeps_the_newer_tree() {
        let root = tempfile::tempdir().expect("tempdir");
        let dir = root.path().join("axion");
        install_tree(&dir, "2.0.0");
        install_tree(&root.path().join("axion.old-1.0.0"), "1.0.0");
        let kind = InstallKind::Tarball { dir: dir.clone() };
        assert!(rollback_available(&kind));
        assert_eq!(rollback(&kind).expect("rolls back"), dir);
        assert_eq!(installed_version(&dir).as_deref(), Some("1.0.0"));
        assert_eq!(names(root.path()), ["axion", "axion.old-2.0.0"]);
        assert_eq!(installed_version(&root.path().join("axion.old-2.0.0")).as_deref(), Some("2.0.0"));
        // Forward again.
        rollback(&kind).expect("forward");
        assert_eq!(installed_version(&dir).as_deref(), Some("2.0.0"));
        assert_eq!(names(root.path()), ["axion", "axion.old-1.0.0"]);
    }

    #[test]
    fn a_tarball_without_a_backup_is_left_alone() {
        let root = tempfile::tempdir().expect("tempdir");
        let dir = root.path().join("axion");
        install_tree(&dir, "2.0.0");
        // A folder that only has the right name is not a backup.
        std::fs::create_dir(root.path().join("axion.old-0.1.0")).expect("mkdir");
        let kind = InstallKind::Tarball { dir: dir.clone() };
        assert!(!rollback_available(&kind));
        assert!(matches!(rollback(&kind), Err(UpdateError::NoBackup)));
        assert_eq!(installed_version(&dir).as_deref(), Some("2.0.0"));
        assert!(!rollback_available(&InstallKind::Other));
        assert!(matches!(rollback(&InstallKind::Other), Err(UpdateError::NotSelfUpdating)));
    }
}

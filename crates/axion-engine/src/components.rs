//! Chromium's components (Widevine, certificate lists, safe-browsing data ...): what the
//! component updater has put into the profile. Chromium downloads and updates them by itself;
//! this only reads what is there, for the `axion://components/` page.

use std::path::{Path, PathBuf};

/// One installed component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Component {
    /// The folder in the profile (`WidevineCdm`).
    pub folder: String,
    /// The manifest's `name`, or the folder name.
    pub name: String,
    /// The installed version (the newest folder with a manifest).
    pub version: String,
    /// The manifest's `description`.
    pub description: String,
}

/// What is known about the Widevine content decryption module (DRM for Netflix, Spotify ...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Widevine {
    /// Installed and its library is there.
    Ready { version: String, library: PathBuf },
    /// The component's folder exists but has no usable library (download unfinished, or an
    /// unsupported platform).
    Incomplete { version: String },
    /// Chromium has not downloaded it (yet). It does so on the first page that asks for DRM.
    Missing,
}

/// Folders of the profile that are not components even though they hold versioned folders.
const NOT_COMPONENTS: &[&str] = &["extensions", "extensions_crx_cache", "component_crx_cache", "accounts"];

/// The components in `profile`, sorted by name.
pub fn scan(profile: &Path) -> Vec<Component> {
    let Ok(entries) = std::fs::read_dir(profile) else { return Vec::new() };
    let mut out: Vec<Component> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let folder = e.file_name().to_string_lossy().into_owned();
            if NOT_COMPONENTS.contains(&folder.as_str()) {
                return None;
            }
            component_in(&e.path(), &folder)
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.folder.cmp(&b.folder)));
    out
}

fn component_in(dir: &Path, folder: &str) -> Option<Component> {
    let mut versions: Vec<(Vec<u64>, String, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().join("manifest.json").is_file())
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (version_key(&name), name, e.path())
        })
        .collect();
    versions.sort();
    let (_, version, path) = versions.pop()?;
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path.join("manifest.json")).ok()?).ok()?;
    let text = |key: &str| manifest.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
    let name = Some(text("name"))
        .filter(|n| !n.is_empty() && !n.starts_with("__MSG"))
        .unwrap_or_else(|| folder.to_owned());
    Some(Component { folder: folder.to_owned(), name, version, description: text("description") })
}

/// `4.10.3112.0` as numbers, so `4.10` sorts above `4.9`.
fn version_key(version: &str) -> Vec<u64> {
    version.split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

/// The Widevine module in `profile`.
pub fn widevine(profile: &Path) -> Widevine {
    let dir = profile.join("WidevineCdm");
    let Some(component) = component_in(&dir, "WidevineCdm") else { return Widevine::Missing };
    let library = dir
        .join(&component.version)
        .join("_platform_specific")
        .join(platform_folder())
        .join("libwidevinecdm.so");
    if library.is_file() {
        Widevine::Ready { version: component.version, library }
    } else {
        Widevine::Incomplete { version: component.version }
    }
}

fn platform_folder() -> &'static str {
    if cfg!(target_arch = "aarch64") { "linux_arm64" } else { "linux_x64" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }

    fn profile(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axion-components-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(version_key("4.10.1") > version_key("4.9.9"));
        assert!(version_key("2026.10.29.188") > version_key("2026.10.3.1"));
    }

    #[test]
    fn scans_components_and_takes_the_newest_version() {
        let dir = profile("scan");
        write(&dir.join("PKIMetadata/1820/manifest.json"), r#"{"name":"PKI Metadata","version":"1820"}"#);
        write(&dir.join("PKIMetadata/999/manifest.json"), r#"{"name":"PKI Metadata","version":"999"}"#);
        write(
            &dir.join("hyphen-data/120.0.6050.0/manifest.json"),
            r#"{"name":"__MSG_name__","description":"Hyphens"}"#,
        );
        write(&dir.join("extensions/abc/1.0/manifest.json"), "{}");
        write(&dir.join("Default/Cache/x"), "");
        let found = scan(&dir);
        assert_eq!(found.len(), 2);
        let hyphen = found.iter().find(|c| c.folder == "hyphen-data").expect("hyphen");
        assert_eq!(
            (hyphen.name.as_str(), hyphen.version.as_str(), hyphen.description.as_str()),
            ("hyphen-data", "120.0.6050.0", "Hyphens")
        );
        let pki = found.iter().find(|c| c.folder == "PKIMetadata").expect("pki");
        assert_eq!((pki.name.as_str(), pki.version.as_str()), ("PKI Metadata", "1820"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn widevine_states() {
        let dir = profile("widevine");
        assert_eq!(widevine(&dir), Widevine::Missing);
        write(&dir.join("WidevineCdm/4.10.3112.0/manifest.json"), r#"{"name":"WidevineCdm"}"#);
        assert_eq!(widevine(&dir), Widevine::Incomplete { version: "4.10.3112.0".into() });
        let lib = dir
            .join("WidevineCdm/4.10.3112.0/_platform_specific")
            .join(platform_folder())
            .join("libwidevinecdm.so");
        write(&lib, "elf");
        assert_eq!(widevine(&dir), Widevine::Ready { version: "4.10.3112.0".into(), library: lib });
        let _ = std::fs::remove_dir_all(&dir);
    }
}

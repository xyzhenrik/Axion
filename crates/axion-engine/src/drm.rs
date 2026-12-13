//! Protected video (DRM) and proprietary codecs: which Widevine content decryption module
//! (CDM) Axion's Chromium can use, and which codecs its build plays.
//!
//! Chromium (and so CEF) ships without Widevine. A Chromium that is not Chrome gets the module
//! from the component updater, or from a directory the *hint file* points to: on Linux
//! Chromium reads `<profile>/WidevineCdm/latest-component-updated-widevine-cdm`, a JSON file
//! `{"Path": "<folder>"}`, at startup and registers the module in that folder (the one with
//! `manifest.json` and `_platform_specific/linux_x64/libwidevinecdm.so`). Axion never downloads
//! the module itself (Google's licence does not allow redistributing it). It looks for one that
//! is already on this computer (Chrome, Chromium, Brave, Edge, Vivaldi, Opera, a distribution's
//! `chromium-widevine` package) and points the hint file at it, or at the folder the user chose.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// The hint file's name, inside the profile's `WidevineCdm` folder.
pub const HINT_FILE: &str = "latest-component-updated-widevine-cdm";

/// A Widevine module found on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cdm {
    /// What it belongs to ("Google Chrome", "Brave", ...).
    pub source: String,
    /// The folder with `manifest.json` (what the hint file points to).
    pub dir: PathBuf,
    pub version: String,
    pub library: PathBuf,
    /// The manifest has Chromium's `x-cdm-*` entries. Without them (Firefox's copy)
    /// Chromium cannot use the module, so Axion does not register it.
    pub chromium_manifest: bool,
}

/// What Axion did about the module at startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Registration {
    /// The profile has the module (Chromium's own download); nothing was changed.
    Own { version: String },
    /// The hint file points to this module of another browser (or the folder the user chose).
    Registered(Cdm),
    /// No usable module on this computer.
    NotFound { unusable: Vec<Cdm> },
    /// The user switched the automatic search off and set no folder.
    Disabled,
    /// The folder the user chose has no module.
    BadPath(PathBuf),
    /// The hint file could not be written.
    Failed { cdm: Cdm, reason: String },
}

/// What the settings say about the module (`media.widevine_auto_register`, `media.widevine_path`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrmOptions {
    pub auto_register: bool,
    pub path: Option<PathBuf>,
}

impl Default for DrmOptions {
    fn default() -> Self {
        Self { auto_register: true, path: None }
    }
}

static LAST: Mutex<Option<Registration>> = Mutex::new(None);

/// What startup did (`None` before the engine started).
pub fn registration() -> Option<Registration> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn platform_folder() -> &'static str {
    if cfg!(target_arch = "aarch64") { "linux_arm64" } else { "linux_x64" }
}

fn version_key(version: &str) -> Vec<u64> {
    version.split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

/// The places other browsers keep a Widevine module: (name, folder holding `manifest.json`
/// directly, or version folders each holding one).
pub fn candidate_roots(home: &Path) -> Vec<(String, PathBuf)> {
    let user = |name: &str, rel: &str| (name.to_owned(), home.join(rel));
    let system = |name: &str, path: &str| (name.to_owned(), PathBuf::from(path));
    vec![
        user("Google Chrome", ".config/google-chrome/WidevineCdm"),
        user("Google Chrome Beta", ".config/google-chrome-beta/WidevineCdm"),
        user("Google Chrome Dev", ".config/google-chrome-unstable/WidevineCdm"),
        user("Chromium", ".config/chromium/WidevineCdm"),
        user("Brave", ".config/BraveSoftware/Brave-Browser/WidevineCdm"),
        user("Microsoft Edge", ".config/microsoft-edge/WidevineCdm"),
        user("Vivaldi", ".config/vivaldi/WidevineCdm"),
        user("Opera", ".config/opera/WidevineCdm"),
        user("Google Chrome (Flatpak)", ".var/app/com.google.Chrome/config/google-chrome/WidevineCdm"),
        user("Chromium (Flatpak)", ".var/app/org.chromium.Chromium/config/chromium/WidevineCdm"),
        user("Brave (Flatpak)", ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser/WidevineCdm"),
        user("Chromium (Snap)", "snap/chromium/common/chromium/WidevineCdm"),
        system("Google Chrome", "/opt/google/chrome/WidevineCdm"),
        system("Google Chrome Beta", "/opt/google/chrome-beta/WidevineCdm"),
        system("Google Chrome Dev", "/opt/google/chrome-unstable/WidevineCdm"),
        system("Brave", "/opt/brave-bin/WidevineCdm"),
        system("Brave", "/opt/brave.com/brave/WidevineCdm"),
        system("Microsoft Edge", "/opt/microsoft/msedge/WidevineCdm"),
        system("Vivaldi", "/opt/vivaldi/WidevineCdm"),
        system("Opera", "/usr/lib/x86_64-linux-gnu/opera/WidevineCdm"),
        system("Chromium", "/usr/lib/chromium/WidevineCdm"),
        system("Chromium", "/usr/lib64/chromium/WidevineCdm"),
        system("Chromium", "/usr/lib/chromium-browser/WidevineCdm"),
        system("chromium-widevine", "/usr/lib/chromium-widevine"),
        system("chromium-widevine", "/usr/lib/chromium/WidevineCdm"),
        // Firefox downloads the same Google module, but its manifest lacks the entries
        // Chromium needs: listed as found, never registered.
        user("Firefox", ".mozilla/firefox/gmp-widevinecdm"),
        system("Firefox", "/usr/lib/firefox/gmp-widevinecdm"),
    ]
}

/// The module in `dir` (a folder with `manifest.json`), if its library is there.
pub fn cdm_in(source: &str, dir: &Path) -> Option<Cdm> {
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).ok()?).ok()?;
    let library = [
        dir.join("_platform_specific").join(platform_folder()).join("libwidevinecdm.so"),
        dir.join("libwidevinecdm.so"),
    ]
    .into_iter()
    .find(|p| p.is_file())?;
    let version = manifest.get("version").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
    let chromium_manifest = manifest.as_object().is_some_and(|m| m.keys().any(|k| k.starts_with("x-cdm-")));
    Some(Cdm { source: source.to_owned(), dir: dir.to_owned(), version, library, chromium_manifest })
}

/// Every module under `roots` (see [`candidate_roots`]), newest first; modules Chromium cannot
/// use (no `x-cdm-*` manifest entries) come last.
pub fn discover_in(roots: &[(String, PathBuf)]) -> Vec<Cdm> {
    let mut found: Vec<Cdm> = Vec::new();
    for (source, root) in roots {
        let mut dirs = vec![root.clone()];
        if let Ok(entries) = std::fs::read_dir(root) {
            dirs.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
        for dir in dirs {
            if let Some(cdm) = cdm_in(source, &dir)
                && !found.iter().any(|f| f.library == cdm.library)
            {
                found.push(cdm);
            }
        }
    }
    found.sort_by(|a, b| {
        b.chromium_manifest
            .cmp(&a.chromium_manifest)
            .then(version_key(&b.version).cmp(&version_key(&a.version)))
    });
    found
}

/// Every module on this computer.
pub fn discover(home: &Path) -> Vec<Cdm> {
    discover_in(&candidate_roots(home))
}

/// The hint file of `profile`.
pub fn hint_path(profile: &Path) -> PathBuf {
    profile.join("WidevineCdm").join(HINT_FILE)
}

/// The folder the profile's hint file points to.
pub fn read_hint(profile: &Path) -> Option<PathBuf> {
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(hint_path(profile)).ok()?).ok()?;
    value.get("Path").and_then(|p| p.as_str()).map(PathBuf::from)
}

/// Points the profile's hint file at `dir`; whether the file changed.
pub fn write_hint(profile: &Path, dir: &Path) -> std::io::Result<bool> {
    if read_hint(profile).as_deref() == Some(dir) {
        return Ok(false);
    }
    let path = hint_path(profile);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::json!({ "Path": dir }).to_string())?;
    Ok(true)
}

/// The module to register: the folder the user chose, else (when allowed) the newest usable
/// one in `roots`.
pub fn choose(roots: &[(String, PathBuf)], options: &DrmOptions) -> Registration {
    if let Some(dir) = &options.path {
        return match cdm_in("Custom folder", dir)
            .or_else(|| discover_in(&[("Custom folder".to_owned(), dir.clone())]).into_iter().next())
        {
            Some(cdm) => Registration::Registered(cdm),
            None => Registration::BadPath(dir.clone()),
        };
    }
    if !options.auto_register {
        return Registration::Disabled;
    }
    let (usable, unusable): (Vec<Cdm>, Vec<Cdm>) =
        discover_in(roots).into_iter().partition(|c| c.chromium_manifest);
    match usable.into_iter().next() {
        Some(cdm) => Registration::Registered(cdm),
        None => Registration::NotFound { unusable },
    }
}

/// Startup, before Chromium starts: keeps the module Chromium downloaded into the profile, or
/// registers one found elsewhere. Remembers the outcome for [`registration`].
pub fn prepare(profile: &Path, home: &Path, options: &DrmOptions) -> Registration {
    prepare_with(profile, &candidate_roots(home), options)
}

fn prepare_with(profile: &Path, roots: &[(String, PathBuf)], options: &DrmOptions) -> Registration {
    let result = match crate::components::widevine(profile) {
        // The user's own choice beats what Chromium downloaded.
        crate::components::Widevine::Ready { version, .. } if options.path.is_none() => {
            Registration::Own { version }
        }
        _ => match choose(roots, options) {
            Registration::Registered(cdm) => match write_hint(profile, &cdm.dir) {
                Ok(_) => Registration::Registered(cdm),
                Err(e) => Registration::Failed { cdm, reason: e.to_string() },
            },
            other => other,
        },
    };
    tracing::info!(?result, "Widevine");
    *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some(result.clone());
    result
}

/// Which proprietary codecs the Chromium build plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodecBuild {
    pub h264: bool,
    pub aac: bool,
}

impl CodecBuild {
    pub fn complete(self) -> bool {
        self.h264 && self.aac
    }
}

/// Looks into `libcef.so` for the ffmpeg decoders of the proprietary build. `None` when the
/// library cannot be read. Reads the whole file (hundreds of MB, a fraction of a second): call
/// it from a background thread, once (see [`codec_build`]).
pub fn scan_codecs(libcef: &Path) -> Option<CodecBuild> {
    use std::io::Read;
    const H264: &[u8] = b"ff_h264_decoder";
    const AAC: &[u8] = b"ff_aac_decoder";
    let mut file = std::fs::File::open(libcef).ok()?;
    let mut found = CodecBuild { h264: false, aac: false };
    let mut buf = vec![0u8; 8 << 20];
    let keep = H264.len().max(AAC.len());
    let mut filled = 0;
    loop {
        let n = file.read(&mut buf[filled..]).ok()?;
        if n == 0 {
            break;
        }
        let end = filled + n;
        let window = &buf[..end];
        found.h264 |= memchr::memmem::find(window, H264).is_some();
        found.aac |= memchr::memmem::find(window, AAC).is_some();
        if found.complete() {
            break;
        }
        // Keep the tail so a name cut at the chunk's end is found in the next round.
        let tail = keep - 1;
        if end > tail {
            buf.copy_within(end - tail..end, 0);
            filled = tail;
        } else {
            filled = end;
        }
    }
    Some(found)
}

static CODECS: Mutex<Option<Option<CodecBuild>>> = Mutex::new(None);

/// The codecs of the `libcef.so` next to the executable (scanned once, cached).
pub fn codec_build() -> Option<CodecBuild> {
    let mut cache = CODECS.lock().unwrap_or_else(PoisonError::into_inner);
    *cache.get_or_insert_with(|| {
        let exe = std::env::current_exe().ok()?;
        scan_codecs(&exe.parent()?.join("libcef.so"))
    })
}

/// The scan's result if it has finished (`None` while it is still running or not started;
/// `Some(None)`: the library could not be read). Never blocks.
pub fn codec_build_if_ready() -> Option<Option<CodecBuild>> {
    *CODECS.try_lock().ok()?
}

/// Starts the scan in the background so Settings and the diagnostics page find it done.
pub fn scan_codecs_in_background() {
    std::thread::spawn(|| {
        codec_build();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axion-drm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }

    /// A Chrome-style module folder.
    fn module(dir: &Path, version: &str, chromium: bool) {
        let manifest = if chromium {
            format!(r#"{{"name":"WidevineCdm","version":"{version}","x-cdm-module-versions":"4"}}"#)
        } else {
            format!(r#"{{"name":"Widevine","version":"{version}"}}"#)
        };
        write(&dir.join("manifest.json"), &manifest);
        write(&dir.join("_platform_specific").join(platform_folder()).join("libwidevinecdm.so"), "x");
    }

    #[test]
    fn finds_a_flat_install_and_versioned_folders() {
        let root = tree("find");
        module(&root.join("opt/WidevineCdm"), "4.10.2710.0", true);
        module(&root.join("cfg/WidevineCdm/4.10.2557.0"), "4.10.2557.0", true);
        module(&root.join("cfg/WidevineCdm/4.10.2891.0"), "4.10.2891.0", true);
        write(&root.join("cfg/WidevineCdm/latest-component-updated-widevine-cdm"), "{}");
        let found = discover_in(&[
            ("Chrome".to_owned(), root.join("opt/WidevineCdm")),
            ("Brave".to_owned(), root.join("cfg/WidevineCdm")),
            ("Nothing".to_owned(), root.join("missing")),
        ]);
        let versions: Vec<_> = found.iter().map(|c| c.version.as_str()).collect();
        assert_eq!(versions, ["4.10.2891.0", "4.10.2710.0", "4.10.2557.0"]);
        assert_eq!(found[1].source, "Chrome");
        assert_eq!(found[0].source, "Brave");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_without_the_library_is_no_module() {
        let root = tree("nolib");
        write(&root.join("WidevineCdm/1.0/manifest.json"), r#"{"version":"1.0"}"#);
        assert!(discover_in(&[("X".to_owned(), root.join("WidevineCdm"))]).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn firefox_copy_is_found_but_not_registered() {
        let root = tree("firefox");
        module(&root.join("gmp-widevinecdm/4.10.2710.0"), "4.10.2710.0", false);
        let roots = [("Firefox".to_owned(), root.join("gmp-widevinecdm"))];
        let found = discover_in(&roots);
        assert_eq!(found.len(), 1);
        assert!(!found[0].chromium_manifest);
        let Registration::NotFound { unusable } = choose(&roots, &DrmOptions::default()) else {
            panic!("a copy without Chromium's manifest entries must not be registered");
        };
        assert_eq!(unusable.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn usable_modules_come_before_unusable_ones_whatever_the_version() {
        let root = tree("order");
        module(&root.join("ff/9.9.9.9"), "9.9.9.9", false);
        module(&root.join("chrome/4.10.1.0"), "4.10.1.0", true);
        let found = discover_in(&[
            ("Firefox".to_owned(), root.join("ff")),
            ("Chrome".to_owned(), root.join("chrome")),
        ]);
        assert_eq!(found[0].source, "Chrome");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_hint_file_points_chromium_at_the_module() {
        let root = tree("hint");
        let profile = root.join("profile");
        module(&root.join("chrome/WidevineCdm"), "4.10.2710.0", true);
        let roots = [("Chrome".to_owned(), root.join("chrome/WidevineCdm"))];
        let result = prepare_with(&profile, &roots, &DrmOptions::default());
        assert!(matches!(&result, Registration::Registered(c) if c.version == "4.10.2710.0"), "{result:?}");
        assert_eq!(read_hint(&profile), Some(root.join("chrome/WidevineCdm")));
        let text = std::fs::read_to_string(hint_path(&profile)).expect("hint");
        assert!(text.contains("\"Path\""), "{text}");
        // Nothing to rewrite the second time.
        assert!(!write_hint(&profile, &root.join("chrome/WidevineCdm")).expect("write"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_profiles_own_module_is_left_alone() {
        let root = tree("own");
        let profile = root.join("profile");
        let own = profile.join("WidevineCdm/4.10.3000.0");
        write(&own.join("manifest.json"), r#"{"name":"WidevineCdm","version":"4.10.3000.0"}"#);
        write(&own.join("_platform_specific").join(platform_folder()).join("libwidevinecdm.so"), "x");
        module(&root.join("chrome/WidevineCdm"), "4.10.2710.0", true);
        let roots = [("Chrome".to_owned(), root.join("chrome/WidevineCdm"))];
        let result = prepare_with(&profile, &roots, &DrmOptions::default());
        assert_eq!(result, Registration::Own { version: "4.10.3000.0".into() });
        assert_eq!(read_hint(&profile), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_chosen_folder_beats_the_search_and_a_bad_one_is_reported() {
        let root = tree("custom");
        module(&root.join("mine"), "4.10.1.0", true);
        module(&root.join("chrome"), "4.10.9.0", true);
        let roots = [("Chrome".to_owned(), root.join("chrome"))];
        let options = DrmOptions { auto_register: false, path: Some(root.join("mine")) };
        let Registration::Registered(cdm) = choose(&roots, &options) else { panic!("not registered") };
        assert_eq!(cdm.version, "4.10.1.0");
        let bad = DrmOptions { auto_register: true, path: Some(root.join("nope")) };
        assert_eq!(choose(&roots, &bad), Registration::BadPath(root.join("nope")));
        assert_eq!(choose(&roots, &DrmOptions { auto_register: false, path: None }), Registration::Disabled);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn codec_scan_sees_names_across_chunk_borders() {
        let root = tree("codecs");
        let mut data = vec![0u8; (8 << 20) - 5];
        data.extend_from_slice(b"ff_h264_decoder");
        data.extend_from_slice(&[1u8; 100]);
        write(&root.join("a.so"), "");
        std::fs::write(root.join("a.so"), &data).expect("write");
        assert_eq!(scan_codecs(&root.join("a.so")), Some(CodecBuild { h264: true, aac: false }));
        std::fs::write(root.join("b.so"), b"nothing").expect("write");
        assert_eq!(scan_codecs(&root.join("b.so")), Some(CodecBuild { h264: false, aac: false }));
        assert_eq!(scan_codecs(&root.join("missing.so")), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}

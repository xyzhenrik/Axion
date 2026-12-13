//! `axion://about/` (version and where things live) and `axion://components/` (Widevine and the
//! other components Chromium keeps in the profile).

use std::path::PathBuf;

use axion_engine::components::{Component, Widevine};
use axion_engine::drm::{CodecBuild, Registration};
use axion_i18n::{tr, tr_fmt};

use super::Page;
use super::chrome_urls::DIAGNOSTIC_PAGES;

pub fn strings(page: Page) -> Vec<(&'static str, String)> {
    match page {
        Page::Components => vec![("__title", tr("Components").to_owned())],
        Page::Drm => vec![
            ("__title", tr("Protected Video (DRM)").to_owned()),
            ("Key systems", tr("Key systems").to_owned()),
            ("Codecs (this Chromium)", tr("Codecs (this Chromium)").to_owned()),
            ("Available", tr("Available").to_owned()),
            ("Not available", tr("Not available").to_owned()),
            ("Supported", tr("Supported").to_owned()),
            ("Not supported", tr("Not supported").to_owned()),
        ],
        _ => vec![("__title", tr("About Axion").to_owned())],
    }
}

/// What the About page shows.
pub struct AboutInfo {
    pub version: String,
    pub engine: String,
    pub os: String,
    pub executable: Option<PathBuf>,
    pub profile: PathBuf,
    pub config: PathBuf,
    /// The switches the flags page adds to Chromium's command line.
    pub flag_switches: Vec<String>,
    pub diagnostics: bool,
}

fn path_text(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

fn button(label: &str, action: &str, primary: bool) -> serde_json::Value {
    serde_json::json!({ "label": label, "action": action, "primary": primary })
}

pub fn about_json(info: &AboutInfo) -> String {
    let flags =
        if info.flag_switches.is_empty() { tr("None").to_owned() } else { info.flag_switches.join(" ") };
    let buttons = vec![
        button(tr("Components"), "components", false),
        button(tr("Flags"), "flags", false),
        button(tr("Task Manager"), "tasks", false),
        button(tr("Keyboard Shortcuts"), "shortcuts", false),
    ];
    let mut sections = vec![serde_json::json!({
        "title": null,
        "rows": [
            [tr("Version"), info.version, false],
            [tr("Engine"), info.engine, false],
            [tr("Operating system"), info.os, false],
            [tr("Executable path"), info.executable.as_deref().map_or_else(|| tr("Unknown").to_owned(), path_text), true],
            [tr("Profile path"), path_text(&info.profile), true],
            [tr("Settings path"), path_text(&info.config), true],
            [tr("Flags in use"), flags, true],
        ],
    })];
    if info.diagnostics {
        let pages: Vec<_> = DIAGNOSTIC_PAGES
            .iter()
            .map(|p| serde_json::json!({ "label": format!("chrome://{p}"), "action": "diag", "args": { "page": p } }))
            .collect();
        sections.push(serde_json::json!({
            "title": tr("Chromium diagnostic pages"),
            "rows": [],
            "buttons": pages,
        }));
    }
    serde_json::json!({
        "title": tr("About Axion"),
        "lead": tr("A web browser built on Chromium."),
        "buttons": buttons,
        "sections": sections,
    })
    .to_string()
}

pub fn components_json(widevine: &Widevine, components: &[Component]) -> String {
    let (status, detail): (serde_json::Value, String) = match widevine {
        Widevine::Ready { version, library } => (
            serde_json::json!({ "text": tr("Ready"), "tone": "ok" }),
            format!("{version}\n{}", path_text(library)),
        ),
        Widevine::Incomplete { version } => {
            (serde_json::json!({ "text": tr("Incomplete"), "tone": "warn" }), tr_version_incomplete(version))
        }
        Widevine::Missing => (
            serde_json::json!({ "text": tr("Not installed"), "tone": "warn" }),
            tr("Not found. Open axion://drm/ to see how to install it.").to_owned(),
        ),
    };
    let rows: Vec<_> = components
        .iter()
        .map(|c| {
            serde_json::json!([
                c.name,
                if c.version.is_empty() { "\u{2014}".to_owned() } else { c.version.clone() },
                false
            ])
        })
        .collect();
    serde_json::json!({
        "title": tr("Components"),
        "lead": tr("Chromium keeps these up to date by itself. Widevine plays protected video (Netflix, Spotify, Disney+)."),
        "buttons": [],
        "sections": [
            { "title": tr("Widevine Content Decryption Module"), "rows": [[tr("Status"), status, false], [tr("Details"), detail, true]] },
            { "title": tr("Installed components"), "rows": rows },
        ],
    })
    .to_string()
}

fn tr_version_incomplete(version: &str) -> String {
    format!("{version}\n{}", tr("The library is missing; Chromium downloads it again at the next start."))
}

/// What the DRM page shows besides the live probe of the page itself.
pub struct DrmInfo {
    pub registration: Option<Registration>,
    pub profile_widevine: Widevine,
    pub hint: Option<PathBuf>,
    /// `Some(None)`: `libcef.so` could not be read; `None`: still scanning.
    pub codecs: Option<Option<CodecBuild>>,
    pub libcef: Option<PathBuf>,
    pub auto_register: bool,
}

fn badge(text: &str, tone: &str) -> serde_json::Value {
    serde_json::json!({ "text": text, "tone": tone })
}

/// "H.264/AAC: supported" or what to do about it, for Settings and the DRM page.
pub fn codec_state(codecs: Option<Option<CodecBuild>>) -> (&'static str, &'static str) {
    match codecs {
        None => (tr("Checking…"), "none"),
        Some(None) => (tr("Unknown"), "warn"),
        Some(Some(c)) if c.complete() => (tr("Supported"), "ok"),
        Some(Some(c)) if c.h264 || c.aac => (tr("Partly supported"), "warn"),
        Some(Some(_)) => (tr("Needs the codec build"), "warn"),
    }
}

/// The module's state in a few words, for Settings and the DRM page.
pub fn widevine_state(registration: &Option<Registration>, own: &Widevine) -> (String, &'static str) {
    if let (None, Widevine::Ready { version, .. }) = (registration, own) {
        return (tr_fmt!("Installed ({version})", version = version), "ok");
    }
    match registration {
        Some(Registration::Own { version }) => (tr_fmt!("Installed ({version})", version = version), "ok"),
        Some(Registration::Registered(cdm)) => {
            (tr_fmt!("Using {version} from {source}", version = cdm.version, source = cdm.source), "ok")
        }
        Some(Registration::Failed { .. }) => (tr("Could not be registered").to_owned(), "warn"),
        Some(Registration::BadPath(_)) => (tr("The chosen folder has no module").to_owned(), "warn"),
        Some(Registration::Disabled) => (tr("Search is off").to_owned(), "warn"),
        _ => (tr("Not installed").to_owned(), "warn"),
    }
}

pub fn drm_json(info: &DrmInfo) -> String {
    let (state, tone) = widevine_state(&info.registration, &info.profile_widevine);
    let mut widevine: Vec<serde_json::Value> =
        vec![serde_json::json!([tr("Status"), badge(&state, tone), false])];
    match &info.registration {
        Some(Registration::Registered(cdm)) => {
            widevine.push(serde_json::json!([tr("Module"), path_text(&cdm.library), true]));
            widevine.push(serde_json::json!([tr("Taken from"), cdm.source, false]));
        }
        Some(Registration::Own { version }) => {
            widevine.push(serde_json::json!([tr("Version"), version, false]));
        }
        Some(Registration::Failed { reason, .. }) => {
            widevine.push(serde_json::json!([tr("Problem"), reason, true]))
        }
        Some(Registration::BadPath(path)) => {
            widevine.push(serde_json::json!([tr("Folder"), path_text(path), true]))
        }
        Some(Registration::NotFound { unusable }) if !unusable.is_empty() => {
            let list: Vec<String> =
                unusable.iter().map(|c| format!("{} {}", c.source, c.dir.display())).collect();
            widevine.push(serde_json::json!([
                tr("Found, but not usable"),
                format!("{}\n{}", list.join("\n"), tr("These copies lack Chromium's manifest entries.")),
                true
            ]));
        }
        _ => {}
    }
    if let Widevine::Ready { library, .. } = &info.profile_widevine {
        widevine.push(serde_json::json!([tr("Profile copy"), path_text(library), true]));
    }
    if let Some(hint) = &info.hint {
        widevine.push(serde_json::json!([tr("Registered folder"), path_text(hint), true]));
    }
    widevine.push(serde_json::json!([
        tr("Search other browsers"),
        if info.auto_register { tr("On") } else { tr("Off") },
        false
    ]));
    let (codec_text, codec_tone) = codec_state(info.codecs);
    let mut codec_rows = vec![serde_json::json!([tr("H.264 and AAC"), badge(codec_text, codec_tone), false])];
    if let Some(libcef) = &info.libcef {
        codec_rows.push(serde_json::json!([tr("Chromium library"), path_text(libcef), true]));
    }
    codec_rows.push(serde_json::json!([
        tr("HEVC (H.265)"),
        tr("Chromium plays HEVC only through the graphics card's video decoder (VA-API); the probe below shows what it reports here."),
        false
    ]));
    serde_json::json!({
        "title": tr("Protected Video (DRM)"),
        "lead": tr("Netflix, Disney+, Prime Video and Spotify need the Widevine module. The tables below the first two sections are asked live from this Chromium."),
        "buttons": [],
        "sections": [
            { "title": tr("Widevine module"), "rows": widevine },
            { "title": tr("How to install Widevine"), "rows": [
                [tr("Why"), tr("Axion cannot download the Widevine module itself: Google's licence only allows Chrome and Chromium's component updater to fetch it."), false],
                ["1", tr("Install Google Chrome, Chromium with the chromium-widevine package, or Brave, and play a Widevine video once so it downloads the module."), false],
                ["2", tr("Restart Axion. It finds the module by itself and registers it."), false],
                ["3", tr("Or set widevine_path under [media] in Axion's settings file to the folder with manifest.json and libwidevinecdm.so."), false],
            ] },
            { "title": tr("Codec build"), "rows": codec_rows },
        ],
    })
    .to_string()
}

/// What the pages ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Load,
    /// Open another of Axion's pages.
    Open(Page),
    /// Open Settings.
    Settings,
    /// Open one of Chromium's diagnostic pages.
    Diagnostic(String),
    /// The DRM page's live probe finished (the report is logged).
    DrmReport(String),
}

pub fn parse(message: &str) -> Option<Message> {
    let v: serde_json::Value = serde_json::from_str(message).ok()?;
    let action = v.get("action")?.as_str()?;
    Some(match action {
        "load" => Message::Load,
        "settings" => Message::Settings,
        "diag" => Message::Diagnostic(v.get("page")?.as_str()?.to_owned()),
        "drm-result" => Message::DrmReport(v.get("report")?.as_str()?.chars().take(4000).collect()),
        other => Message::Open(Page::from_host(other).filter(|p| *p != Page::About)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> AboutInfo {
        AboutInfo {
            version: "1.2.3".into(),
            engine: "Chromium 156".into(),
            os: "Linux".into(),
            executable: Some("/usr/bin/axion".into()),
            profile: "/home/u/.local/share/axion".into(),
            config: "/home/u/.config/axion".into(),
            flag_switches: vec!["--disable-quic".into()],
            diagnostics: true,
        }
    }

    #[test]
    fn about_lists_versions_paths_and_flags() {
        let v: serde_json::Value = serde_json::from_str(&about_json(&info())).expect("json");
        let rows = v["sections"][0]["rows"].as_array().expect("rows");
        assert_eq!(rows[0][1], "1.2.3");
        assert!(rows.iter().any(|r| r[1] == "--disable-quic"));
        // Diagnostics are only offered while they are allowed.
        assert_eq!(v["sections"].as_array().expect("sections").len(), 2);
        let v: serde_json::Value =
            serde_json::from_str(&about_json(&AboutInfo { diagnostics: false, ..info() })).expect("json");
        assert_eq!(v["sections"].as_array().expect("sections").len(), 1);
    }

    #[test]
    fn widevine_status_has_three_states() {
        let ready =
            components_json(&Widevine::Ready { version: "4.10".into(), library: "/x/lib.so".into() }, &[]);
        assert!(ready.contains("\"tone\":\"ok\"") && ready.contains("/x/lib.so"));
        assert!(components_json(&Widevine::Missing, &[]).contains("\"tone\":\"warn\""));
        let partial = components_json(&Widevine::Incomplete { version: "4.9".into() }, &[]);
        assert!(partial.contains("Incomplete") && partial.contains("4.9"));
        let list = components_json(
            &Widevine::Missing,
            &[Component {
                folder: "PKIMetadata".into(),
                name: "PKI Metadata".into(),
                version: "1820".into(),
                description: String::new(),
            }],
        );
        assert!(list.contains("PKI Metadata") && list.contains("1820"));
    }

    fn drm_info() -> DrmInfo {
        DrmInfo {
            registration: None,
            profile_widevine: Widevine::Missing,
            hint: None,
            codecs: Some(Some(CodecBuild { h264: true, aac: true })),
            libcef: Some("/x/libcef.so".into()),
            auto_register: true,
        }
    }

    #[test]
    fn drm_page_names_the_state_and_the_install_steps() {
        let json = drm_json(&drm_info());
        let v: serde_json::Value = serde_json::from_str(&json).expect("json");
        let sections = v["sections"].as_array().expect("sections");
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0]["rows"][0][1]["tone"], "warn", "no module: warning");
        assert_eq!(sections[2]["rows"][0][1]["tone"], "ok", "the codec build is complete");
        assert!(json.contains("widevine_path"));
        let cdm = axion_engine::drm::Cdm {
            source: "Brave".into(),
            dir: "/b/WidevineCdm".into(),
            version: "4.10.2710.0".into(),
            library: "/b/WidevineCdm/_platform_specific/linux_x64/libwidevinecdm.so".into(),
            chromium_manifest: true,
        };
        let json = drm_json(&DrmInfo { registration: Some(Registration::Registered(cdm)), ..drm_info() });
        assert!(json.contains("Brave") && json.contains("libwidevinecdm.so") && json.contains("4.10.2710.0"));
    }

    #[test]
    fn codec_and_widevine_states() {
        assert_eq!(codec_state(None).1, "none");
        assert_eq!(codec_state(Some(None)).1, "warn");
        assert_eq!(
            codec_state(Some(Some(CodecBuild { h264: false, aac: false }))).0,
            "Needs the codec build"
        );
        assert_eq!(codec_state(Some(Some(CodecBuild { h264: true, aac: false }))).0, "Partly supported");
        assert_eq!(widevine_state(&None, &Widevine::Missing).1, "warn");
        assert_eq!(
            widevine_state(&Some(Registration::Own { version: "4.10".into() }), &Widevine::Missing),
            ("Installed (4.10)".to_owned(), "ok")
        );
        assert_eq!(widevine_state(&Some(Registration::Disabled), &Widevine::Missing).1, "warn");
    }

    #[test]
    fn the_drm_probe_report_is_parsed() {
        assert_eq!(parse(r#"{"action":"drm-result","report":"{}"}"#), Some(Message::DrmReport("{}".into())));
        assert_eq!(parse(r#"{"action":"drm-result"}"#), None);
    }

    #[test]
    fn messages_parse() {
        assert_eq!(parse(r#"{"action":"components"}"#), Some(Message::Open(Page::Components)));
        assert_eq!(parse(r#"{"action":"tasks"}"#), Some(Message::Open(Page::Tasks)));
        assert_eq!(parse(r#"{"action":"about"}"#), None, "the page is already open");
        assert_eq!(parse(r#"{"action":"diag","page":"gpu"}"#), Some(Message::Diagnostic("gpu".into())));
        assert_eq!(parse(r#"{"action":"diag"}"#), None);
        assert_eq!(parse(r#"{"action":"settings"}"#), Some(Message::Settings));
        assert_eq!(parse(r#"{"action":"zzz"}"#), None);
    }
}

//! `axion://about/` (version and where things live) and `axion://components/` (Widevine and the
//! other components Chromium keeps in the profile).

use std::path::PathBuf;

use axion_engine::components::{Component, Widevine};
use axion_i18n::tr;

use super::Page;
use super::chrome_urls::DIAGNOSTIC_PAGES;

pub fn strings(page: Page) -> Vec<(&'static str, String)> {
    match page {
        Page::Components => vec![("__title", tr("Components").to_owned())],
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
        "lead": tr("A browser with Liquid Glass, built on Chromium."),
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
            tr("Chromium downloads it the first time a page needs DRM.").to_owned(),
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
}

pub fn parse(message: &str) -> Option<Message> {
    let v: serde_json::Value = serde_json::from_str(message).ok()?;
    let action = v.get("action")?.as_str()?;
    Some(match action {
        "load" => Message::Load,
        "settings" => Message::Settings,
        "diag" => Message::Diagnostic(v.get("page")?.as_str()?.to_owned()),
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

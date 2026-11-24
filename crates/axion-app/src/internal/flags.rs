//! `axion://flags/`: Chromium experiments (the curated list of `axion_config::FLAG_CATALOG`)
//! and a raw field for other switches. Changes are saved at once and apply after a restart.

use axion_config::{FLAG_CATALOG, FlagState, Internal, flag_switches, parse_raw_switches};
use axion_i18n::tr;

pub fn strings() -> Vec<(&'static str, String)> {
    let s = |k: &'static str, v: &str| (k, v.to_owned());
    vec![
        s("__title", tr("Flags")),
        s("Flags", tr("Flags")),
        s("Search flags", tr("Search flags")),
        s("Reset all", tr("Reset all")),
        s("Relaunch", tr("Relaunch")),
        s("Save", tr("Save")),
        s("No flags match.", tr("No flags match.")),
        s("Command-line switches", tr("Command-line switches")),
        s(
            "Experimental features of the browser engine. They can slow Axion down or break pages; changes apply after a restart.",
            tr(
                "Experimental features of the browser engine. They can slow Axion down or break pages; changes apply after a restart.",
            ),
        ),
        s(
            "Your changes take effect the next time Axion starts.",
            tr("Your changes take effect the next time Axion starts."),
        ),
        s(
            "Extra Chromium switches, separated by spaces. Switches that would weaken the sandbox, the profile or the network protection are ignored.",
            tr(
                "Extra Chromium switches, separated by spaces. Switches that would weaken the sandbox, the profile or the network protection are ignored.",
            ),
        ),
        s("Ignored: {names}", tr("Ignored: {names}")),
        s("flag.default", tr("Default")),
        s("flag.enabled", tr("Enabled")),
        s("flag.disabled", tr("Disabled")),
    ]
}

/// The name and description of a catalog flag, translated.
fn flag_text(id: &str) -> (String, String) {
    // The catalog is English source text; every entry is listed here so the extractor sees it.
    let (name, description) = match id {
        "parallel-downloading" => (
            tr("Parallel downloading"),
            tr("Speeds up downloads by splitting large files into several parallel requests."),
        ),
        "back-forward-cache" => (
            tr("Back/forward cache"),
            tr("Keeps pages you left in memory so Back and Forward show them instantly."),
        ),
        "overlay-scrollbars" => (
            tr("Overlay scrollbars"),
            tr("Scrollbars that float over the page and fade out, instead of taking space."),
        ),
        "smooth-scrolling" => {
            (tr("Smooth scrolling"), tr("Animates scrolling with the mouse wheel and keyboard."))
        }
        "quic" => (
            tr("QUIC protocol"),
            tr("Lets Chromium use QUIC (HTTP/3 over UDP). Turn off if a network drops UDP."),
        ),
        "gpu-rasterization" => (tr("GPU rasterization"), tr("Draws page content on the graphics card.")),
        "zero-copy" => (
            tr("Zero-copy rasterizer"),
            tr("Rasterizes straight into the memory the compositor reads, saving a copy."),
        ),
        "ignore-gpu-blocklist" => (
            tr("Override software rendering list"),
            tr("Uses the graphics card even where Chromium blocks it for known driver bugs."),
        ),
        "experimental-web-platform" => (
            tr("Experimental web platform features"),
            tr("Turns on web features that are still in development."),
        ),
        "webgpu" => (
            tr("Unsafe WebGPU"),
            tr("Exposes the WebGPU API to every site, also where Chromium has not cleared it."),
        ),
        "force-dark-pages" => {
            (tr("Dark mode for web contents"), tr("Darkens pages that have no dark theme of their own."))
        }
        "lazy-loading" => (
            tr("Lazy loading of frames and images"),
            tr("Loads images and frames only when they scroll near the screen."),
        ),
        other => (other, ""),
    };
    (name.to_owned(), description.to_owned())
}

/// The page's data: every flag with its state, the raw field, and whether the running Chromium
/// was started with something else (`started`).
pub fn data_json(current: &Internal, started: &Internal) -> String {
    let flags: Vec<_> = FLAG_CATALOG
        .iter()
        .map(|f| {
            let (name, description) = flag_text(f.id);
            serde_json::json!({
                "id": f.id,
                "name": name,
                "description": description,
                "state": current.flag_state(f.id).as_str(),
            })
        })
        .collect();
    let (_, refused) = parse_raw_switches(&current.flags_raw_switches);
    serde_json::json!({
        "flags": flags,
        "raw": current.flags_raw_switches,
        "refused": refused,
        "any": current.has_flags(),
        "changed": flag_switches(current) != flag_switches(started),
    })
    .to_string()
}

/// What the page asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Load,
    Set { id: String, state: FlagState },
    Raw(String),
    Reset,
    Relaunch,
}

pub fn parse(message: &str) -> Option<Message> {
    let v: serde_json::Value = serde_json::from_str(message).ok()?;
    Some(match v.get("action")?.as_str()? {
        "load" => Message::Load,
        "set" => Message::Set {
            id: v.get("id")?.as_str()?.to_owned(),
            state: FlagState::parse(v.get("state")?.as_str()?)?,
        },
        // A generous but bounded field: a megabyte of switches is not a use of it.
        "raw" => Message::Raw(v.get("text")?.as_str()?.chars().take(4096).collect()),
        "reset" => Message::Reset,
        "relaunch" => Message::Relaunch,
        _ => return None,
    })
}

/// Applies a message to the settings; whether they changed.
pub fn apply(settings: &mut Internal, message: &Message) -> bool {
    let before = settings.clone();
    match message {
        Message::Set { id, state } => settings.set_flag(id, *state),
        Message::Raw(text) => settings.flags_raw_switches = text.trim().to_owned(),
        Message::Reset => {
            settings.flags_enabled.clear();
            settings.flags_disabled.clear();
            settings.flags_raw_switches.clear();
        }
        Message::Load | Message::Relaunch => {}
    }
    *settings != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_flag_has_a_translatable_text() {
        for f in FLAG_CATALOG {
            let (name, description) = flag_text(f.id);
            assert_eq!(name, f.name, "{}", f.id);
            assert_eq!(description, f.description, "{}", f.id);
        }
    }

    #[test]
    fn the_page_reports_changes_against_the_start() {
        let started = Internal::default();
        let mut now = Internal::default();
        let v = |s: &str| serde_json::from_str::<serde_json::Value>(s).expect("json");
        assert_eq!(v(&data_json(&now, &started))["changed"], false);
        assert!(apply(&mut now, &Message::Set { id: "quic".into(), state: FlagState::Disabled }));
        let data = v(&data_json(&now, &started));
        assert_eq!(data["changed"], true);
        assert_eq!(data["any"], true);
        let quic = data["flags"]
            .as_array()
            .expect("flags")
            .iter()
            .find(|f| f["id"] == "quic")
            .expect("quic")
            .clone();
        assert_eq!(quic["state"], "disabled");
        // Back to what the browser started with: nothing to relaunch for.
        assert!(apply(&mut now, &Message::Set { id: "quic".into(), state: FlagState::Default }));
        assert_eq!(v(&data_json(&now, &started))["changed"], false);
    }

    #[test]
    fn raw_switches_show_what_was_refused() {
        let mut s = Internal::default();
        assert!(apply(&mut s, &Message::Raw("  --no-sandbox --v=1 ".into())));
        assert_eq!(s.flags_raw_switches, "--no-sandbox --v=1");
        let v: serde_json::Value = serde_json::from_str(&data_json(&s, &Internal::default())).expect("json");
        assert_eq!(v["refused"][0], "no-sandbox");
        assert!(apply(&mut s, &Message::Reset));
        assert_eq!(s, Internal::default());
        assert!(!apply(&mut s, &Message::Reset));
    }

    #[test]
    fn messages_parse() {
        assert_eq!(
            parse(r#"{"action":"set","id":"quic","state":"enabled"}"#),
            Some(Message::Set { id: "quic".into(), state: FlagState::Enabled })
        );
        assert_eq!(parse(r#"{"action":"set","id":"quic","state":"maybe"}"#), None);
        assert_eq!(parse(r#"{"action":"raw","text":"--a"}"#), Some(Message::Raw("--a".into())));
        assert_eq!(parse(r#"{"action":"relaunch"}"#), Some(Message::Relaunch));
        assert_eq!(parse(r#"{"action":"rm"}"#), None);
    }

    #[test]
    fn unknown_flags_are_ignored() {
        let mut s = Internal::default();
        assert!(!apply(&mut s, &Message::Set { id: "made-up".into(), state: FlagState::Enabled }));
    }
}

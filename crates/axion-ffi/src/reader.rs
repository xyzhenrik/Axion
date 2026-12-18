//! Reader view for the Apple apps: the same `reader.js` and protocol as the desktop browser
//! (`axion-reader`); WebKit runs the scripts and hands the page's console-style messages back
//! through a script message handler.

use axion_config::{Reader, ReaderFont, ReaderTheme};
use axion_reader::{Extras, Look, Message};

use crate::FfiError;
use crate::settings::Settings;

/// What Reader view looks like, in the words of `Look::encode` (`serif`, `sepia`...).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ReaderLookRecord {
    /// `system`, `serif`, `sans` or `mono`.
    pub font: String,
    pub size: f64,
    pub line_height: f64,
    pub width: f64,
    /// `auto`, `light`, `sepia`, `gray`, `dark` or `black`.
    pub theme: String,
}

impl ReaderLookRecord {
    fn from_config(config: &Reader) -> Self {
        let encoded = Look::from_config(config).encode();
        let mut parts = encoded.split(';');
        let mut next = || parts.next().unwrap_or_default().to_owned();
        let font = next();
        let size = next().parse().unwrap_or(f64::from(config.font_size));
        let line_height = next().parse().unwrap_or(f64::from(config.line_height));
        let width = next().parse().unwrap_or(f64::from(config.width));
        Self { font, size, line_height, width, theme: next() }
    }

    fn to_look(&self) -> Result<Look, FfiError> {
        let text = format!("{};{};{};{};{}", self.font, self.size, self.line_height, self.width, self.theme);
        Look::decode(&text)
            .ok_or_else(|| FfiError::InvalidInput { message: format!("not a reader look: {text}") })
    }
}

/// What the page told (`reader.js` console messages).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ReaderMessageRecord {
    /// `probe` (the page was checked) or `state` (Reader view opened or closed).
    pub kind: String,
    pub readable: bool,
    pub active: bool,
}

#[uniffi::export]
impl Settings {
    /// The script to inject into every top-level document (the limits come from `reader.*`).
    pub fn reader_page_script(&self) -> String {
        axion_reader::page_script(&self.config().reader)
    }

    /// The look `reader.*` describes.
    pub fn reader_look(&self) -> ReaderLookRecord {
        ReaderLookRecord::from_config(&self.config().reader)
    }

    /// Swaps the page for its article. `dark`: the app is dark (for the Auto theme);
    /// `read_label`: the reading time's text with `{n}` for the minutes (translated).
    pub fn reader_enter_script(
        &self,
        look: ReaderLookRecord,
        dark: bool,
        read_label: String,
    ) -> Result<String, FfiError> {
        let extras = Extras::from_config(&self.config().reader, &read_label);
        Ok(axion_reader::enter_script(&look.to_look()?, dark, &extras))
    }

    /// Changes the look of the open Reader view.
    pub fn reader_apply_script(
        &self,
        look: ReaderLookRecord,
        dark: bool,
        read_label: String,
    ) -> Result<String, FfiError> {
        let extras = Extras::from_config(&self.config().reader, &read_label);
        Ok(axion_reader::apply_script(&look.to_look()?, dark, &extras))
    }
}

/// Brings the original page back.
#[uniffi::export]
pub fn reader_exit_script() -> String {
    axion_reader::exit_script().to_owned()
}

/// Asks the page to check for an article again.
#[uniffi::export]
pub fn reader_probe_script() -> String {
    axion_reader::probe_script().to_owned()
}

/// Parses a message of the page (the text starts with the protocol's marker); `None` for any
/// other text.
#[uniffi::export]
pub fn reader_parse_message(text: String) -> Option<ReaderMessageRecord> {
    Some(match axion_reader::parse(&text)? {
        Message::Probe { readable, active } => ReaderMessageRecord { kind: "probe".into(), readable, active },
        Message::State { active } => ReaderMessageRecord { kind: "state".into(), readable: false, active },
    })
}

// `ReaderFont` and `ReaderTheme` are named here so a change of their variants breaks this file
// (the look strings above must follow).
const _: fn(ReaderFont, ReaderTheme) = |_, _| {};

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> std::sync::Arc<Settings> {
        let dir = std::env::temp_dir().join(format!("axion-ffi-reader-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Settings::open(dir.to_string_lossy().into_owned()).expect("open")
    }

    #[test]
    fn the_page_script_has_its_limits_filled_in() {
        let script = settings().reader_page_script();
        assert!(!script.contains("__AXION_"));
        assert!(script.contains("__axionReader"));
    }

    #[test]
    fn the_default_look_round_trips_into_scripts() {
        let settings = settings();
        let look = settings.reader_look();
        assert_eq!(look.theme, "auto");
        let enter = settings.reader_enter_script(look.clone(), true, "{n} min read".into()).unwrap();
        assert!(enter.contains(r#""theme":"dark""#), "{enter}");
        assert!(enter.contains("{n} min read"), "{enter}");
        let sepia = ReaderLookRecord { theme: "sepia".into(), ..look };
        let apply = settings.reader_apply_script(sepia, false, String::new()).unwrap();
        assert!(apply.contains(r#""theme":"sepia""#), "{apply}");
    }

    #[test]
    fn a_bad_look_is_refused() {
        let settings = settings();
        let bad = ReaderLookRecord { font: "comic".into(), ..settings.reader_look() };
        assert!(settings.reader_enter_script(bad, false, String::new()).is_err());
    }

    #[test]
    fn messages_parse() {
        let probe = format!(r#"{}{{"t":"probe","readable":true,"active":false}}"#, axion_reader::MARKER);
        assert_eq!(
            reader_parse_message(probe),
            Some(ReaderMessageRecord { kind: "probe".into(), readable: true, active: false })
        );
        let state = format!(r#"{}{{"t":"state","active":true}}"#, axion_reader::MARKER);
        assert_eq!(reader_parse_message(state).map(|m| (m.kind, m.active)), Some(("state".into(), true)));
        assert_eq!(reader_parse_message("hello".into()), None);
    }
}

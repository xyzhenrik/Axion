//! What the preference parts of Settings (Websites, Languages & Fonts, startup, search
//! engines, Memory Saver, Secure DNS) ask the browser to do. Their logic is in
//! `site_settings.rs`, `languages.rs`, `fonts.rs`, `startup.rs`, `search_engines.rs`,
//! `performance.rs` and `accessibility.rs`.

#![allow(dead_code)] // Logic of a pane E6b–d rebuild on the kit: unused until they do.

use axion_config::ShieldLevel;

use super::site_settings::SiteKind;

/// What the preference parts ask the browser to do (it owns the profile and the engine).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefsRequest {
    /// The Websites pane opened: send the sites with custom settings.
    Refresh,
    /// A site's own choice for `kind` (`None`: the default again).
    SetChoice {
        host: String,
        kind: SiteKind,
        allow: Option<bool>,
    },
    SetShields {
        host: String,
        level: Option<ShieldLevel>,
    },
    ForgetZoom(String),
    /// Forget everything this site has of its own (choices, Shields level, zoom, remembered
    /// permissions).
    ResetSite(String),
    /// Add a word to the spell checker's dictionary right now.
    AddWord(String),
    /// Reset the preferences, the search engine, startup and every site's own choices.
    ResetAll,
}

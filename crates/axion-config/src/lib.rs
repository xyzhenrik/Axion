//! Axion's settings.
//!
//! Everything user-facing is a key here, with defaults taken from the design system
//! (`docs/design/Main.dc.html`, "Foundations"). Each account has its own directory for them
//! (`~/.config/axion/accounts/<id>/`, see `axion-accounts`): `config.toml` for settings and
//! shortcuts (`[keymap]`; an older `keymap.toml` is moved in once). It is optional and partial
//! (anything missing falls back to the default) and reloaded live when edited.

mod color;
mod export;
mod flags;
mod keymap;
mod labels;
mod passkeys;
mod preferences;
mod safe_browsing;
mod schema;
mod search_engines;
mod security;
mod shortcuts;
mod store;
mod theme;
mod tokens;
mod toolbar;
mod watch;
mod window_state;

pub use color::{ACCENT_SWATCHES, Color};
pub use export::{
    SchemaEntry, SetError, ValueKind, categories_json, is_known_key, schema_entries, schema_json, value_at,
    with_value,
};
pub use flags::{CATALOG as FLAG_CATALOG, Change as FlagChange, Flag, FlagState, Internal};
pub use flags::{parse_raw_switches, raw_switch_allowed, switches as flag_switches};
pub use keymap::{
    Action, CaptureInput, Captured, Chord, Key, Keymap, KeymapConflict, Modifiers, REMOVED_ACTIONS,
    RESERVED_CHORDS, Refusal, capture, check_binding, default_chord,
};
pub use labels::{
    CATEGORIES, Category, Choice, ChoicesFrom, Editor, HIDDEN_SECTIONS, KeyLabel, SliderRange, key_label,
    key_labels, section_title,
};
pub use passkeys::Passkeys;
pub use preferences::*;
pub use safe_browsing::{SafeBrowsing, SafeKind, SafeList};
pub use schema::*;
pub use search_engines::{
    BUILTIN_KEYWORDS, BUILTIN_SEARCH_ENGINES, engine_problem, normalize_keyword, normalize_url,
};
pub use security::{HttpsMode, Security};
pub use shortcuts::{MacChord, mac_default_chord, mac_keymap};
pub use store::{
    ConfigPaths, LoadReport, load_config, load_config_report, load_keymap, merge_edits, migrate_keymap_file,
    save_config,
};
pub use theme::*;
pub use tokens::*;
pub use toolbar::{
    DropTarget as ToolbarDrop, Slot as ToolbarSlot, Toolbar, ToolbarEntry, ToolbarItem, Zone as ToolbarZone,
    toolbar_from_layout,
};
pub use watch::{Changed, ConfigWatcher};
pub use window_state::{
    FitRules, FittedPlacement, MonitorArea, MonitorRect, WINDOW_STATE_FILE, WindowState, fit_placement,
    is_visible,
};

/// Errors from reading, parsing or writing configuration files.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("reading {path}: {source}")]
    Read { path: std::path::PathBuf, source: std::io::Error },
    #[error("writing {path}: {source}")]
    Write { path: std::path::PathBuf, source: std::io::Error },
    #[error("{path} is not valid: {source}")]
    Parse { path: std::path::PathBuf, source: toml::de::Error },
    #[error("serializing settings: {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("invalid key binding {chord:?}: {reason}")]
    Chord { chord: String, reason: String },
    #[error("{path} has settings Axion does not know: {}", keys.join(", "))]
    UnknownKeys { path: std::path::PathBuf, keys: Vec<String> },
    #[error("unknown action {0:?} in keymap")]
    UnknownAction(String),
    #[error("watching configuration files: {0}")]
    Watch(#[from] notify::Error),
}

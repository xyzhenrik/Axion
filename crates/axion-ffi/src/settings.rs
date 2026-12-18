//! Reading and writing `config.toml` (the [`Settings`] object), the settings panes and the
//! keyboard shortcuts as data.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axion_config::{Action, Config, ConfigError, ConfigPaths, LoadReport, MacChord, SchemaEntry, ValueKind};
use serde_json::Value;

use crate::{FfiError, lock};

/// A settings value. `Json` carries everything that is not a plain scalar (lists, tables, an
/// unset optional key as `null`) as JSON text.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum SettingValue {
    Bool { value: bool },
    Int { value: i64 },
    Float { value: f64 },
    Text { value: String },
    Json { json: String },
}

impl SettingValue {
    /// The value of a key of `kind` (a float key always reads as `Float`).
    fn from_json(value: Value, kind: Option<ValueKind>) -> Self {
        match value {
            Value::Bool(value) => Self::Bool { value },
            Value::Number(n) if kind == Some(ValueKind::Float) || n.is_f64() => {
                Self::Float { value: n.as_f64().unwrap_or_default() }
            }
            Value::Number(n) => match n.as_i64() {
                Some(value) => Self::Int { value },
                None => Self::Float { value: n.as_f64().unwrap_or_default() },
            },
            Value::String(value) => Self::Text { value },
            other => Self::Json { json: other.to_string() },
        }
    }

    fn into_json(self) -> Result<Value, FfiError> {
        Ok(match self {
            Self::Bool { value } => Value::Bool(value),
            Self::Int { value } => Value::from(value),
            Self::Float { value } => serde_json::Number::from_f64(value)
                .map(Value::Number)
                .ok_or_else(|| FfiError::InvalidInput { message: format!("{value} is not a number") })?,
            Self::Text { value } => Value::String(value),
            Self::Json { json } => serde_json::from_str(&json)
                .map_err(|e| FfiError::InvalidInput { message: format!("not JSON: {e}") })?,
        })
    }
}

/// One key and its current value.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SettingPair {
    pub key: String,
    pub value: SettingValue,
}

/// What loading `config.toml` dropped (see `axion_config::LoadReport`).
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct LoadIssues {
    /// Settings that no longer exist: dropped, not written again.
    pub removed: Vec<String>,
    /// Unknown keys of the rendering-token sections: dropped.
    pub ignored: Vec<String>,
}

impl From<LoadReport> for LoadIssues {
    fn from(report: LoadReport) -> Self {
        Self { removed: report.removed, ignored: report.ignored }
    }
}

/// A chord in its Mac form.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MacChordRecord {
    /// A lower-case character (`t`, `[`) or a key name (`Left`, `Tab`, `Escape`, `Space`,
    /// `Enter`, `Backspace`, `Delete`, `Home`, `End`, `PageUp`, `PageDown`, `F1`...`F24`).
    pub key: String,
    pub command: bool,
    pub option: bool,
    pub control: bool,
    pub shift: bool,
    /// How menus show it: `⇧⌘T`.
    pub symbols: String,
}

impl From<MacChord> for MacChordRecord {
    fn from(chord: MacChord) -> Self {
        let symbols = chord.symbols();
        Self {
            key: chord.key,
            command: chord.command,
            option: chord.option,
            control: chord.control,
            shift: chord.shift,
            symbols,
        }
    }
}

/// One keyboard shortcut of the app.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ShortcutRecord {
    /// The action's id (`new_tab`, `select_tab_3`), as in `[keymap]`.
    pub action: String,
    /// The English name, a catalog key; `Select tab {n}` (with `number`) for the tab numbers.
    pub name: String,
    /// 1-8 for `select_tab_n`, else 0.
    pub number: u8,
    /// The English heading it is listed under (a catalog key).
    pub group: String,
    /// The chord in effect (the user's `[keymap]` over the Mac defaults); none: no shortcut.
    pub chord: Option<MacChordRecord>,
    /// The Mac default.
    pub default_chord: Option<MacChordRecord>,
    /// Shortcuts that only apply while a video plays fullscreen (plain keys such as Space).
    pub media_only: bool,
}

/// The app's shortcuts with the user's `[keymap]` applied, in Settings › Keyboard order.
fn shortcuts_for(overrides: &BTreeMap<String, String>) -> Vec<ShortcutRecord> {
    let keymap = axion_config::mac_keymap(overrides);
    Action::listed()
        .into_iter()
        .map(|action| {
            let (name, number) = match action {
                Action::SelectTab(n) => ("Select tab {n}", n),
                other => (other.name_source(), 0),
            };
            ShortcutRecord {
                action: action.to_string(),
                name: name.to_owned(),
                number,
                group: action.group_source().to_owned(),
                chord: keymap.chord_for(action).map(|c| MacChord::from_chord(c).into()),
                default_chord: axion_config::mac_default_chord(action)
                    .map(|c| MacChord::from_chord(&c).into()),
                media_only: action.is_media(),
            }
        })
        .collect()
}

/// The default shortcuts of the app (no `config.toml` read).
#[uniffi::export]
pub fn default_shortcuts() -> Vec<ShortcutRecord> {
    shortcuts_for(&BTreeMap::new())
}

/// The Settings panes as JSON: `[{id, title}]`, English titles, in sidebar order.
#[uniffi::export]
pub fn config_categories_json() -> String {
    axion_config::categories_json()
}

/// A search engine: Axion's own or one of the user's (`preferences.search_engines.custom`).
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct SearchEngineRecord {
    pub name: String,
    /// Typed before a query in the address field (`@wiki rust`).
    pub keyword: String,
    /// The search address; `{}` is where the query goes.
    pub url: String,
}

/// The outcome of checking an engine the user typed: why it cannot be added, or the engine as it
/// is stored (address and keyword cleaned up).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SearchEngineCheck {
    /// The English reason (a catalog key); none: the engine can be added.
    pub problem: Option<String>,
    pub engine: SearchEngineRecord,
}

/// Axion's own search engines with their keywords, in the order of the picker.
#[uniffi::export]
pub fn builtin_search_engines() -> Vec<SearchEngineRecord> {
    axion_config::BUILTIN_SEARCH_ENGINES
        .iter()
        .zip(axion_config::BUILTIN_KEYWORDS)
        .map(|((name, url), keyword)| SearchEngineRecord {
            name: (*name).to_owned(),
            keyword: keyword.to_owned(),
            url: (*url).to_owned(),
        })
        .collect()
}

/// Checks an engine typed by the user against the user's `existing` engines (`max` is
/// `preferences.search_engines.max_custom`): the same rules as the desktop's Add sheet.
#[uniffi::export]
pub fn check_search_engine(
    existing: Vec<SearchEngineRecord>,
    name: String,
    keyword: String,
    url: String,
    max: u32,
) -> SearchEngineCheck {
    let typed = axion_config::SearchEngine {
        name: name.trim().to_owned(),
        keyword: axion_config::normalize_keyword(&keyword).unwrap_or_else(|| keyword.trim().to_owned()),
        url: axion_config::normalize_url(&url).unwrap_or_else(|| url.trim().to_owned()),
    };
    let list: Vec<axion_config::SearchEngine> = existing
        .into_iter()
        .map(|e| axion_config::SearchEngine { name: e.name, keyword: e.keyword, url: e.url })
        .collect();
    let problem = axion_config::engine_problem(&list, max as usize, &typed).map(str::to_owned);
    SearchEngineCheck {
        problem,
        engine: SearchEngineRecord { name: typed.name, keyword: typed.keyword, url: typed.url },
    }
}

struct State {
    /// The settings as last loaded or saved: the base of the three-way merge on save.
    base: Config,
    /// With this object's changes.
    current: Config,
    issues: LoadIssues,
}

/// An account's `config.toml`: read, changed key by key, saved. Several writers of one file (the
/// desktop browser, another window) do not undo each other's changes: saving merges this
/// object's changes onto what the file holds now, key by key.
#[derive(uniffi::Object)]
pub struct Settings {
    paths: ConfigPaths,
    entries: Vec<SchemaEntry>,
    state: Mutex<State>,
}

fn load(paths: &ConfigPaths) -> Result<(Config, LoadIssues), FfiError> {
    match axion_config::load_config_report(paths) {
        Ok((config, report)) => Ok((config, report.into())),
        Err(ConfigError::UnknownKeys { keys, .. }) => Err(FfiError::UnknownSettings { keys }),
        Err(e) => Err(e.into()),
    }
}

#[uniffi::export]
impl Settings {
    /// Reads `config_dir/config.toml` (missing: the defaults). Fails when the file is not valid
    /// TOML, has a value of the wrong type, or has keys Axion does not know
    /// ([`FfiError::UnknownSettings`] lists them).
    #[uniffi::constructor]
    pub fn open(config_dir: String) -> Result<Arc<Self>, FfiError> {
        let paths = ConfigPaths::in_dir(config_dir.into());
        let (config, issues) = load(&paths)?;
        Ok(Arc::new(Self {
            paths,
            entries: axion_config::schema_entries(),
            state: Mutex::new(State { base: config.clone(), current: config, issues }),
        }))
    }

    /// The current value of `key`.
    pub fn get(&self, key: String) -> Result<SettingValue, FfiError> {
        let state = lock(&self.state);
        let value = axion_config::value_at(&state.current, &key)
            .ok_or_else(|| FfiError::InvalidInput { message: format!("unknown setting {key:?}") })?;
        Ok(SettingValue::from_json(value, self.kind(&key)))
    }

    /// Every settings key with its current value, sorted by key.
    pub fn values(&self) -> Vec<SettingPair> {
        let state = lock(&self.state);
        let Ok(root) = serde_json::to_value(&state.current) else { return Vec::new() };
        self.entries
            .iter()
            .map(|entry| {
                let value = entry
                    .key
                    .split('.')
                    .try_fold(&root, |at, part| at.get(part))
                    .cloned()
                    .unwrap_or(Value::Null);
                SettingPair {
                    key: entry.key.clone(),
                    value: SettingValue::from_json(value, Some(entry.kind)),
                }
            })
            .collect()
    }

    /// Sets `key` (in memory; [`Settings::save`] writes it). Refused: an unknown key, a value of
    /// the wrong type, a name an enumeration does not have.
    pub fn set(&self, key: String, value: SettingValue) -> Result<(), FfiError> {
        let value = value.into_json()?;
        let mut state = lock(&self.state);
        state.current = axion_config::with_value(&state.current, &key, value)
            .map_err(|e| FfiError::InvalidInput { message: e.to_string() })?;
        Ok(())
    }

    /// Puts `key` back to its default (in memory).
    pub fn reset(&self, key: String) -> Result<(), FfiError> {
        let mut state = lock(&self.state);
        state.current = axion_config::with_value(&state.current, &key, Value::Null)
            .map_err(|e| FfiError::InvalidInput { message: e.to_string() })?;
        Ok(())
    }

    /// Whether `key` holds its default.
    pub fn is_default(&self, key: String) -> bool {
        let state = lock(&self.state);
        axion_config::value_at(&state.current, &key) == axion_config::value_at(&Config::default(), &key)
    }

    /// Whether there are changes [`Settings::save`] has not written yet.
    pub fn has_changes(&self) -> bool {
        let state = lock(&self.state);
        state.current != state.base
    }

    /// Writes the changes atomically: the keys changed since the last load or save go onto what
    /// `config.toml` holds now (another writer's changes stay); only values that differ from the
    /// defaults are written.
    pub fn save(&self) -> Result<(), FfiError> {
        let mut state = lock(&self.state);
        let merged = match load(&self.paths) {
            Ok((theirs, _)) => axion_config::merge_edits(&state.base, &state.current, &theirs),
            // A file someone broke meanwhile is replaced by ours.
            Err(_) => state.current.clone(),
        };
        axion_config::save_config(&self.paths, &merged)?;
        state.base = merged.clone();
        state.current = merged;
        Ok(())
    }

    /// Reads `config.toml` again (an edit by another writer). Unsaved changes of this object are
    /// kept on top. Returns whether any value changed.
    pub fn reload(&self) -> Result<bool, FfiError> {
        let (theirs, issues) = load(&self.paths)?;
        let mut state = lock(&self.state);
        let merged = axion_config::merge_edits(&state.base, &state.current, &theirs);
        let changed = merged != state.current;
        state.base = theirs;
        state.current = merged;
        state.issues = issues;
        Ok(changed)
    }

    /// What loading dropped from the file.
    pub fn load_issues(&self) -> LoadIssues {
        lock(&self.state).issues.clone()
    }

    /// The `[toolbar]` layout as JSON (`left`, `right`, `always_show_downloads`; an entry is an
    /// item id or a list of ids, a capsule). It is not a flat settings key, so it has its own
    /// accessors; see `axion-config/src/toolbar.rs` for the model.
    pub fn toolbar_json(&self) -> Result<String, FfiError> {
        let state = lock(&self.state);
        serde_json::to_string(&state.current.toolbar)
            .map_err(|e| FfiError::InvalidInput { message: e.to_string() })
    }

    /// Sets the `[toolbar]` layout (in memory; [`Settings::save`] writes it) from the JSON
    /// [`Settings::toolbar_json`] gives. Unknown ids and repeated items are dropped, as when
    /// the file is read.
    pub fn set_toolbar_json(&self, json: String) -> Result<(), FfiError> {
        let toolbar: axion_config::Toolbar = serde_json::from_str(&json)
            .map_err(|e| FfiError::InvalidInput { message: format!("toolbar layout: {e}") })?;
        lock(&self.state).current.toolbar = toolbar;
        Ok(())
    }

    /// The default `[toolbar]` layout as JSON (what "Reset to Default" restores).
    pub fn default_toolbar_json(&self) -> Result<String, FfiError> {
        serde_json::to_string(&axion_config::Toolbar::default())
            .map_err(|e| FfiError::InvalidInput { message: e.to_string() })
    }

    /// The app's shortcuts with this file's `[keymap]`.
    pub fn shortcuts(&self) -> Vec<ShortcutRecord> {
        shortcuts_for(&lock(&self.state).current.keymap)
    }

    /// The action (id) that already has this chord, if it is not `action` itself (the Keyboard
    /// settings ask before taking a chord from another action).
    pub fn shortcut_conflict(
        &self,
        action: String,
        key: String,
        command: bool,
        option: bool,
        control: bool,
        shift: bool,
    ) -> Option<String> {
        let own: Action = action.parse().ok()?;
        let chord = chord_of(&key, command, option, control, shift)?;
        let keymap = axion_config::mac_keymap(&lock(&self.state).current.keymap);
        keymap.action_for(&chord).filter(|found| *found != own).map(|found| found.to_string())
    }

    /// Gives `action` this chord (in memory; [`Settings::save`] writes it). Refused: an unknown
    /// action, a chord that cannot be bound (see [`capture_shortcut`]).
    pub fn set_shortcut(
        &self,
        action: String,
        key: String,
        command: bool,
        option: bool,
        control: bool,
        shift: bool,
    ) -> Result<(), FfiError> {
        let bad = |message: String| FfiError::InvalidInput { message };
        let parsed: Action = action.parse().map_err(|_| bad(format!("unknown action {action:?}")))?;
        let chord = chord_of(&key, command, option, control, shift)
            .ok_or_else(|| bad(format!("unknown key {key:?}")))?;
        axion_config::check_binding(parsed, &chord).map_err(|r| bad(r.message().to_owned()))?;
        let mut state = lock(&self.state);
        if axion_config::mac_default_chord(parsed).as_ref() == Some(&chord) {
            state.current.keymap.remove(&action);
        } else {
            state.current.keymap.insert(action, chord.to_string());
        }
        Ok(())
    }

    /// Takes the shortcut of `action` away (`""` in `[keymap]`; an action without a Mac default
    /// just loses its entry).
    pub fn clear_shortcut(&self, action: String) -> Result<(), FfiError> {
        let parsed: Action = action
            .parse()
            .map_err(|_| FfiError::InvalidInput { message: format!("unknown action {action:?}") })?;
        let mut state = lock(&self.state);
        if axion_config::mac_default_chord(parsed).is_none() {
            state.current.keymap.remove(&action);
        } else {
            state.current.keymap.insert(action, String::new());
        }
        Ok(())
    }

    /// Puts the Mac default back.
    pub fn reset_shortcut(&self, action: String) {
        lock(&self.state).current.keymap.remove(&action);
    }
}

/// A chord in the keymap's form from the Mac's modifiers (Command is Ctrl, Option is Alt,
/// Control is Super).
fn chord_of(
    key: &str,
    command: bool,
    option: bool,
    control: bool,
    shift: bool,
) -> Option<axion_config::Chord> {
    Some(axion_config::Chord {
        modifiers: axion_config::Modifiers { ctrl: command, shift, alt: option, logo: control },
        key: axion_config::Key::parse(key)?,
    })
}

/// What a key event did to a shortcut being recorded.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ShortcutCapture {
    /// Esc: the binding stays as it was.
    Cancel,
    /// Backspace or Delete alone: the action gets no shortcut.
    Clear,
    /// This chord can be the new binding.
    Bind { chord: MacChordRecord },
    /// This chord cannot be bound; `message` says why (translated); recording goes on.
    Refused { message: String },
}

/// The core's rules of the Keyboard settings for one key event (Esc cancels, Backspace and
/// Delete alone clear, keys that type need a modifier, the reserved chords are refused). The
/// Mac reads Command as Ctrl, Option as Alt and Control as Super.
#[uniffi::export]
pub fn capture_shortcut(
    action: String,
    key: String,
    command: bool,
    option: bool,
    control: bool,
    shift: bool,
) -> Result<ShortcutCapture, FfiError> {
    let bad = |message: String| FfiError::InvalidInput { message };
    let parsed: Action = action.parse().map_err(|_| bad(format!("unknown action {action:?}")))?;
    let chord =
        chord_of(&key, command, option, control, shift).ok_or_else(|| bad(format!("unknown key {key:?}")))?;
    Ok(match axion_config::capture(parsed, &axion_config::CaptureInput::Key(chord)) {
        axion_config::Captured::Cancel | axion_config::Captured::Waiting => ShortcutCapture::Cancel,
        axion_config::Captured::Clear => ShortcutCapture::Clear,
        axion_config::Captured::Bind(chord) => {
            ShortcutCapture::Bind { chord: MacChord::from_chord(&chord).into() }
        }
        axion_config::Captured::Refused(refusal) => {
            ShortcutCapture::Refused { message: refusal.message().to_owned() }
        }
    })
}

impl Settings {
    /// The settings with this object's unsaved changes.
    pub(crate) fn config(&self) -> Config {
        lock(&self.state).current.clone()
    }

    fn kind(&self, key: &str) -> Option<ValueKind> {
        self.entries.iter().find(|e| e.key == key).map(|e| e.kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("axion-ffi-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn open(dir: &std::path::Path) -> Arc<Settings> {
        Settings::open(dir.to_string_lossy().into_owned()).expect("open")
    }

    #[test]
    fn the_toolbar_layout_round_trips_through_json_and_the_file() {
        let dir = temp("toolbar");
        let settings = open(&dir);
        let default = settings.toolbar_json().unwrap();
        assert_eq!(default, settings.default_toolbar_json().unwrap());
        assert!(default.contains("\"left\":[[\"sidebar\",\"tab_groups\"]"), "{default}");

        let custom = r#"{"left":[["back","forward"],"nope","flexible_space"],"right":["share","share","new_tab"],"always_show_downloads":true}"#;
        settings.set_toolbar_json(custom.into()).unwrap();
        assert!(settings.has_changes());
        settings.save().unwrap();
        let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
        assert!(text.contains("[toolbar]"), "{text}");

        let again = open(&dir);
        let json: Value = serde_json::from_str(&again.toolbar_json().unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "left": [["back", "forward"], "flexible_space"],
                "right": ["share", "new_tab"],
                "always_show_downloads": true
            })
        );
        assert!(again.set_toolbar_json("[1]".into()).is_err());

        // Back to the default: the file has no toolbar any more.
        again.set_toolbar_json(default).unwrap();
        again.save().unwrap();
        let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
        assert!(!text.contains("[toolbar]"), "{text}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_recorded_shortcut_is_saved_and_a_default_one_is_not() {
        let dir = temp("shortcut");
        let settings = open(&dir);
        // Command-Shift-K for Back: not the default, so it is written.
        settings.set_shortcut("back".into(), "k".into(), true, false, false, true).unwrap();
        let back = settings.shortcuts().into_iter().find(|s| s.action == "back").unwrap();
        assert_eq!(back.chord.map(|c| (c.key, c.command, c.shift)), Some(("k".into(), true, true)));
        // Another action asking for it learns who has it.
        assert_eq!(
            settings.shortcut_conflict("forward".into(), "k".into(), true, false, false, true),
            Some("back".into())
        );
        assert_eq!(settings.shortcut_conflict("back".into(), "k".into(), true, false, false, true), None);
        settings.save().unwrap();
        assert!(std::fs::read_to_string(dir.join("config.toml")).unwrap().contains("back"));
        // The default chord again: the entry goes away.
        settings.set_shortcut("back".into(), "[".into(), true, false, false, false).unwrap();
        settings.clear_shortcut("forward".into()).unwrap();
        let forward = settings.shortcuts().into_iter().find(|s| s.action == "forward").unwrap();
        assert!(forward.chord.is_none());
        settings.reset_shortcut("forward".into());
        let forward = settings.shortcuts().into_iter().find(|s| s.action == "forward").unwrap();
        assert!(forward.chord.is_some());
        // A plain letter cannot be bound; unknown actions are refused.
        assert!(settings.set_shortcut("back".into(), "k".into(), false, false, false, false).is_err());
        assert!(settings.set_shortcut("nope".into(), "k".into(), true, false, false, false).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn capturing_keys_follows_the_cores_rules() {
        let cap = |k: &str, c, o, ctl, s| capture_shortcut("back".into(), k.into(), c, o, ctl, s).unwrap();
        assert_eq!(cap("Escape", false, false, false, false), ShortcutCapture::Cancel);
        assert_eq!(cap("Backspace", false, false, false, false), ShortcutCapture::Clear);
        assert!(matches!(cap("k", false, false, false, false), ShortcutCapture::Refused { .. }));
        match cap("k", true, false, false, true) {
            ShortcutCapture::Bind { chord } => assert_eq!(chord.symbols, "\u{21e7}\u{2318}K"),
            other => panic!("{other:?}"),
        }
        assert!(capture_shortcut("nope".into(), "k".into(), true, false, false, false).is_err());
    }

    #[test]
    fn set_save_and_read_back() {
        let dir = temp("roundtrip");
        let settings = open(&dir);
        assert_eq!(settings.get("home.show_clock".into()).unwrap(), SettingValue::Bool { value: true });
        assert!(settings.is_default("home.show_clock".into()));
        settings.set("home.show_clock".into(), SettingValue::Bool { value: false }).unwrap();
        settings.set("appearance.theme".into(), SettingValue::Text { value: "dark".into() }).unwrap();
        settings.set("home.background_dim".into(), SettingValue::Int { value: 1 }).unwrap();
        settings.set("tabs.freeze_after_minutes".into(), SettingValue::Int { value: 42 }).unwrap();
        assert!(settings.has_changes());
        settings.save().unwrap();
        assert!(!settings.has_changes());

        let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
        assert!(text.contains("show_clock = false") && text.contains("theme = \"dark\""), "{text}");

        let again = open(&dir);
        assert_eq!(again.get("home.show_clock".into()).unwrap(), SettingValue::Bool { value: false });
        assert_eq!(again.get("home.background_dim".into()).unwrap(), SettingValue::Float { value: 1.0 });
        assert_eq!(
            again.get("tabs.freeze_after_minutes".into()).unwrap(),
            SettingValue::Float { value: 42.0 }
        );
        assert!(!again.is_default("home.show_clock".into()));
        let values = again.values();
        assert!(
            values.iter().any(
                |p| p.key == "appearance.theme" && p.value == SettingValue::Text { value: "dark".into() }
            )
        );

        // Back to the default: the key leaves the file.
        again.reset("home.show_clock".into()).unwrap();
        again.save().unwrap();
        let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
        assert!(!text.contains("show_clock"), "{text}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn invalid_values_are_refused() {
        let dir = temp("invalid");
        let settings = open(&dir);
        let refused = |key: &str, value: SettingValue| settings.set(key.into(), value).is_err();
        assert!(refused("home.show_clock", SettingValue::Text { value: "yes".into() }));
        assert!(refused("appearance.theme", SettingValue::Text { value: "purple".into() }));
        assert!(refused("home.top_sites_count", SettingValue::Int { value: -1 }));
        assert!(refused("no.such_key", SettingValue::Bool { value: true }));
        assert!(refused("home.show_clock", SettingValue::Json { json: "{".into() }));
        assert!(!settings.has_changes());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn saving_keeps_another_writers_changes() {
        let dir = temp("merge");
        let ours = open(&dir);
        let theirs = open(&dir);
        theirs.set("tabs.limit_memory".into(), SettingValue::Bool { value: true }).unwrap();
        theirs.save().unwrap();
        ours.set("home.show_clock".into(), SettingValue::Bool { value: false }).unwrap();
        ours.save().unwrap();
        let after = open(&dir);
        assert_eq!(after.get("tabs.limit_memory".into()).unwrap(), SettingValue::Bool { value: true });
        assert_eq!(after.get("home.show_clock".into()).unwrap(), SettingValue::Bool { value: false });
        // A reload brings the other writer's change in.
        assert!(theirs.reload().unwrap());
        assert_eq!(theirs.get("home.show_clock".into()).unwrap(), SettingValue::Bool { value: false });
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn unknown_and_removed_keys_are_reported() {
        let dir = temp("report");
        std::fs::write(dir.join("config.toml"), "[ui]\ntooltip_delay_ms = 3\n").unwrap();
        let settings = open(&dir);
        assert_eq!(settings.load_issues().removed, ["ui.tooltip_delay_ms"]);
        std::fs::write(dir.join("config.toml"), "[tabs]\nnope = 1\n").unwrap();
        match Settings::open(dir.to_string_lossy().into_owned()) {
            Err(FfiError::UnknownSettings { keys }) => assert_eq!(keys, ["tabs.nope"]),
            Err(other) => panic!("expected unknown settings, got {other:?}"),
            Ok(_) => panic!("expected unknown settings, got settings"),
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn shortcuts_follow_the_keymap() {
        let dir = temp("shortcuts");
        let settings = open(&dir);
        let find = |list: &[ShortcutRecord], action: &str| {
            list.iter().find(|s| s.action == action).cloned().expect("action listed")
        };
        let focus = find(&settings.shortcuts(), "focus_address_bar");
        let chord = focus.chord.expect("a chord");
        assert_eq!((chord.key.as_str(), chord.command, chord.symbols.as_str()), ("l", true, "⌘L"));
        assert_eq!(focus.group, "Navigation");
        let tab3 = find(&settings.shortcuts(), "select_tab_3");
        assert_eq!((tab3.name.as_str(), tab3.number), ("Select tab {n}", 3));
        settings
            .set("keymap.focus_address_bar".into(), SettingValue::Text { value: "Ctrl+Shift+E".into() })
            .unwrap();
        let focus = find(&settings.shortcuts(), "focus_address_bar");
        assert_eq!(focus.chord.map(|c| c.symbols).as_deref(), Some("⇧⌘E"));
        assert_eq!(focus.default_chord.map(|c| c.symbols).as_deref(), Some("⌘L"));
        assert!(default_shortcuts().iter().any(|s| s.media_only && s.action == "media_play_pause"));
        assert!(config_categories_json().contains("\"general\""));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn search_engines_are_checked_by_the_core_and_saved_as_a_list() {
        let builtin = builtin_search_engines();
        assert_eq!(builtin.len(), 5);
        assert_eq!((builtin[0].name.as_str(), builtin[0].keyword.as_str()), ("Google", "@google"));

        let wiki = SearchEngineRecord {
            name: "Wikipedia".into(),
            keyword: "@wiki".into(),
            url: "https://w.org/?q={}".into(),
        };
        let ok = check_search_engine(
            vec![wiki.clone()],
            " Maps ".into(),
            "@Maps".into(),
            "https://maps.org/?q=%s".into(),
            20,
        );
        assert_eq!(ok.problem, None);
        assert_eq!(ok.engine.url, "https://maps.org/?q={}");
        assert_eq!(ok.engine.keyword, "@maps");
        assert_eq!(ok.engine.name, "Maps");
        let taken =
            check_search_engine(vec![wiki], "W".into(), "@WIKI".into(), "https://x.org/?q=%s".into(), 20);
        assert_eq!(taken.problem.as_deref(), Some("Another engine has that keyword."));
        let bad = check_search_engine(vec![], "W".into(), "@w".into(), "x.org".into(), 20);
        assert!(bad.problem.is_some());

        // The list is a settings value of its own: saved and read back; the schema says how it
        // is edited and where the picker finds the engines.
        let dir = temp("engines");
        let settings = open(&dir);
        let json = r#"[{"name":"Wikipedia","keyword":"@wiki","url":"https://w.org/?q={}"}]"#;
        settings
            .set("preferences.search_engines.custom".into(), SettingValue::Json { json: json.into() })
            .unwrap();
        settings.save().unwrap();
        let again = open(&dir);
        match again.get("preferences.search_engines.custom".into()).unwrap() {
            SettingValue::Json { json } => assert!(json.contains("Wikipedia")),
            other => panic!("expected a list, got {other:?}"),
        }
        let schema = crate::config_schema_json();
        assert!(schema.contains("\"choices_from\":{\"key\":\"preferences.search_engines.custom\""));
        assert!(schema.contains("\"editor\":\"search-engines\""));
        std::fs::remove_dir_all(dir).ok();
    }
}

//! The settings schema as data: every key with its type, default, label and category, so
//! frontends that are not written in Rust (the SwiftUI apps, through `axion-ffi`) render the same
//! keys from one source. The list is derived from [`Config::default()`], so it can never drift
//! from the schema; the human names come from [`crate::labels`].
//!
//! [`value_at`] and [`with_value`] read and change one key of a [`Config`] by its dotted path,
//! with the same validation as loading `config.toml` (wrong types and unknown values are
//! refused).

use serde::Serialize;
use serde_json::Value;

use crate::Config;
use crate::labels::{self, Choice, ChoicesFrom, Editor, SliderRange};

/// The kind of value a key holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    Bool,
    Int,
    Float,
    String,
    List,
    /// A table whose entries are not fixed by the schema (empty by default).
    Map,
    /// A key without a default value (unset until the user chooses one).
    Optional,
}

/// One settings key.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SchemaEntry {
    /// The dotted path in `config.toml` (`tabs.freeze_after_minutes`).
    pub key: String,
    /// The section: the first path segment.
    pub section: String,
    pub kind: ValueKind,
    /// The default as JSON (`null` for [`ValueKind::Optional`]).
    pub default: Value,
    /// The English label (a catalog key when `labeled`, else made from the key's name);
    /// frontends run it through their translation.
    pub label: String,
    /// Whether `label` is a written name (a row of a Settings pane) rather than the key's name.
    pub labeled: bool,
    /// The Settings pane ([`labels::CATEGORIES`]); empty for rendering tokens and internals.
    pub category: String,
    /// The English title of the box the key sits in (a catalog key; empty: the pane's first box).
    pub group: String,
    /// The values a picker offers, with English names (empty: the kind decides the control).
    pub choices: Vec<Choice>,
    /// A slider's range.
    pub range: Option<SliderRange>,
    /// More picker choices, read from a list in the user's settings (after `choices`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices_from: Option<ChoicesFrom>,
    /// The editor of a list key (`strings`, `search-engines`); none: the kind decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<Editor>,
    /// The key only matters to the desktop (wgpu) interface or the Chromium engine.
    pub desktop_only: bool,
    /// The key only matters to the iPhone and iPad apps.
    pub mobile_only: bool,
    /// The key is not used by the iPhone and iPad apps.
    pub not_on_mobile: bool,
}

/// `freeze_after_minutes` becomes `Freeze after minutes`.
pub fn humanize(segment: &str) -> String {
    let text = segment.replace('_', " ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => text,
    }
}

fn kind_of(value: &Value) -> ValueKind {
    match value {
        Value::Bool(_) => ValueKind::Bool,
        Value::Number(n) if n.is_f64() => ValueKind::Float,
        Value::Number(_) => ValueKind::Int,
        Value::String(_) => ValueKind::String,
        Value::Array(_) => ValueKind::List,
        Value::Object(_) => ValueKind::Map,
        Value::Null => ValueKind::Optional,
    }
}

fn entry(path: &str, leaf: &Value) -> SchemaEntry {
    let section = path.split('.').next().unwrap_or(path);
    let last = path.rsplit('.').next().unwrap_or(path);
    match labels::key_label(path) {
        Some(row) => SchemaEntry {
            key: path.to_owned(),
            section: section.to_owned(),
            kind: kind_of(leaf),
            default: leaf.clone(),
            label: row.label.to_owned(),
            labeled: true,
            category: row.category.to_owned(),
            group: row.group.to_owned(),
            choices: row.choices.clone(),
            range: row.range,
            choices_from: row.choices_from,
            editor: row.editor.or_else(|| labels::default_editor(path)),
            desktop_only: row.desktop_only,
            mobile_only: row.mobile_only,
            not_on_mobile: row.not_on_mobile,
        },
        None => SchemaEntry {
            key: path.to_owned(),
            section: section.to_owned(),
            kind: kind_of(leaf),
            default: leaf.clone(),
            label: humanize(last),
            labeled: false,
            category: labels::fallback_category(section).to_owned(),
            group: labels::section_title(section).unwrap_or_default().to_owned(),
            choices: Vec::new(),
            range: None,
            choices_from: None,
            editor: labels::default_editor(path),
            // The Apple apps apply a few of the keys that have no row; the others only matter
            // to the desktop.
            desktop_only: !labels::apple_raw_key(path),
            mobile_only: false,
            not_on_mobile: false,
        },
    }
}

fn walk(path: &str, value: &Value, out: &mut Vec<SchemaEntry>) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (name, child) in map {
                let child_path = if path.is_empty() { name.clone() } else { format!("{path}.{name}") };
                walk(&child_path, child, out);
            }
        }
        leaf => out.push(entry(path, leaf)),
    }
}

/// Every settings key of the default [`Config`], sorted by path.
pub fn schema_entries() -> Vec<SchemaEntry> {
    let mut out = Vec::new();
    // A `Config` always serializes; an (impossible) failure yields an empty schema.
    if let Ok(value) = serde_json::to_value(Config::default()) {
        walk("", &value, &mut out);
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

/// The schema as a JSON array of [`SchemaEntry`].
pub fn schema_json() -> String {
    serde_json::to_string(&schema_entries()).unwrap_or_else(|_| "[]".to_owned())
}

/// The Settings panes as a JSON array of `{id, title}` (English titles), in sidebar order.
pub fn categories_json() -> String {
    serde_json::to_string(labels::CATEGORIES).unwrap_or_else(|_| "[]".to_owned())
}

/// Why a value could not be set.
#[derive(Debug, thiserror::Error)]
pub enum SetError {
    /// The path names no settings key.
    #[error("unknown setting {0:?}")]
    UnknownKey(String),
    /// The value has the wrong type or is not one the key accepts.
    #[error("{key}: {reason}")]
    Invalid { key: String, reason: String },
}

/// Whether `key` is a settings key a value can be set for: a leaf of the schema, or a path
/// inside a key that holds a table of its own (`keymap.new_tab`).
pub fn is_known_key(key: &str) -> bool {
    schema_entries().iter().any(|e| {
        e.key == key
            || (matches!(e.kind, ValueKind::Map | ValueKind::Optional)
                && key.strip_prefix(e.key.as_str()).is_some_and(|rest| rest.starts_with('.')))
    })
}

/// The current value of `key` in `config` as JSON (`null` for an unset optional key), or
/// `None` when `key` is no settings key.
pub fn value_at(config: &Config, key: &str) -> Option<Value> {
    if !is_known_key(key) {
        return None;
    }
    let root = serde_json::to_value(config).ok()?;
    let mut at = &root;
    for part in key.split('.') {
        match at.get(part) {
            Some(next) => at = next,
            None => return Some(Value::Null),
        }
    }
    Some(at.clone())
}

/// `config` with `key` set to `value` (JSON; `null` resets the key to its default). The result
/// is checked like a loaded `config.toml`: a value of the wrong type, out of the type's range or
/// not one of an enumeration's names is refused. An integer is accepted for a float key.
pub fn with_value(config: &Config, key: &str, value: Value) -> Result<Config, SetError> {
    let entries = schema_entries();
    let entry = entries.iter().find(|e| e.key == key);
    if entry.is_none() && !is_known_key(key) {
        return Err(SetError::UnknownKey(key.to_owned()));
    }
    let invalid = |reason: String| SetError::Invalid { key: key.to_owned(), reason };
    let mut value = value;
    if let Some(entry) = entry {
        if let (ValueKind::Float, Some(n)) = (entry.kind, value.as_f64())
            && !value.is_f64()
        {
            value = Value::from(n);
        }
        let fits = match (entry.kind, &value) {
            (_, Value::Null) => true,
            (ValueKind::Bool, Value::Bool(_)) => true,
            (ValueKind::Int, Value::Number(n)) => n.is_i64() || n.is_u64(),
            (ValueKind::Float, Value::Number(_)) => true,
            (ValueKind::String, Value::String(_)) => true,
            (ValueKind::List, Value::Array(_)) => true,
            (ValueKind::Map, Value::Object(_)) => true,
            (ValueKind::Optional, _) => true,
            _ => false,
        };
        if !fits {
            return Err(invalid(format!("expected a {:?} value, got {value}", entry.kind)));
        }
    }
    let mut root = toml::Table::try_from(config).map_err(|e| invalid(e.to_string()))?;
    let parts: Vec<&str> = key.split('.').collect();
    let Some((last, parents)) = parts.split_last() else {
        return Err(SetError::UnknownKey(key.to_owned()));
    };
    let mut at = &mut root;
    for part in parents {
        let next = at.entry(part.to_string()).or_insert_with(|| toml::Value::Table(toml::Table::new()));
        at = next.as_table_mut().ok_or_else(|| invalid(format!("{part} is not a table")))?;
    }
    if value.is_null() {
        at.remove(*last);
    } else {
        let value: toml::Value = serde_json::from_value(value).map_err(|e| invalid(e.to_string()))?;
        at.insert(last.to_string(), value);
    }
    // Round-trip through text, as loading does, so the checks are the same.
    let text = toml::to_string(&root).map_err(|e| invalid(e.to_string()))?;
    toml::from_str(&text).map_err(|e| invalid(e.to_string().trim().to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_typed_keys_with_defaults() {
        let entries = schema_entries();
        assert!(entries.len() > 100);
        assert!(entries.windows(2).all(|w| w[0].key < w[1].key));
        assert!(entries.iter().all(|e| e.key.starts_with(&e.section)));
        let any_bool = entries.iter().find(|e| e.kind == ValueKind::Bool).expect("a bool key");
        assert!(any_bool.default.is_boolean());
        assert!(schema_json().starts_with("[{"));
        assert!(categories_json().contains("\"id\":\"start-page\""));
    }

    #[test]
    fn labels_are_readable() {
        assert_eq!(humanize("freeze_after_minutes"), "Freeze after minutes");
        assert_eq!(humanize(""), "");
        let entries = schema_entries();
        let pause = entries.iter().find(|e| e.key == "tabs.freeze_after_minutes").expect("key");
        assert_eq!(
            (pause.label.as_str(), pause.category.as_str(), pause.labeled),
            ("Pause tabs after", "tabs", true)
        );
        let token = entries.iter().find(|e| e.section == "radii").expect("a token");
        assert!(token.category.is_empty() && !token.labeled);
        let theme = entries.iter().find(|e| e.key == "appearance.theme").expect("key");
        assert_eq!(theme.choices.len(), 3);
    }

    #[test]
    fn values_read_and_write_by_path() {
        let config = Config::default();
        assert_eq!(value_at(&config, "tabs.limit_memory"), Some(Value::Bool(config.tabs.limit_memory)));
        assert_eq!(value_at(&config, "no.such_key"), None);
        let changed = with_value(&config, "home.show_clock", Value::Bool(false)).expect("set");
        assert!(!changed.home.show_clock);
        let changed = with_value(&changed, "appearance.theme", Value::String("dark".into())).expect("set");
        assert_eq!(changed.appearance.theme, crate::ThemeMode::Dark);
        // An integer for a float key.
        let changed = with_value(&changed, "home.background_dim", serde_json::json!(1)).expect("set");
        assert!((changed.home.background_dim - 1.0).abs() < f32::EPSILON);
        // Reset to the default.
        let reset = with_value(&changed, "home.show_clock", Value::Null).expect("reset");
        assert!(reset.home.show_clock);
        // Refused: unknown keys, wrong types, unknown enum names, negative unsigned numbers.
        assert!(matches!(with_value(&config, "home.nope", Value::Bool(true)), Err(SetError::UnknownKey(_))));
        assert!(with_value(&config, "home.show_clock", Value::String("yes".into())).is_err());
        assert!(with_value(&config, "appearance.theme", Value::String("purple".into())).is_err());
        assert!(with_value(&config, "home.top_sites_count", serde_json::json!(-1)).is_err());
        assert!(with_value(&config, "home.top_sites_count", serde_json::json!(1.5)).is_err());
        // A path inside a map key.
        let bound = with_value(&config, "keymap.new_tab", Value::String("Ctrl+Alt+T".into())).expect("set");
        assert_eq!(bound.keymap.get("new_tab").map(String::as_str), Some("Ctrl+Alt+T"));
    }
}

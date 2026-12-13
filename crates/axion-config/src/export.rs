//! The settings schema as data: every key with its type, default and label, so frontends that
//! are not written in Rust (the SwiftUI apps, through `axion-ffi`) render the same keys from one
//! source. The list is derived from [`Config::default()`], so it can never drift from the schema.

use serde::Serialize;
use serde_json::Value;

use crate::Config;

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
    /// An English label made from the key's name; frontends run it through their translation.
    pub label: String,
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

fn walk(path: &str, value: &Value, out: &mut Vec<SchemaEntry>) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (name, child) in map {
                let child_path = if path.is_empty() { name.clone() } else { format!("{path}.{name}") };
                walk(&child_path, child, out);
            }
        }
        leaf => {
            let kind = match leaf {
                Value::Bool(_) => ValueKind::Bool,
                Value::Number(n) if n.is_f64() => ValueKind::Float,
                Value::Number(_) => ValueKind::Int,
                Value::String(_) => ValueKind::String,
                Value::Array(_) => ValueKind::List,
                Value::Object(_) => ValueKind::Map,
                Value::Null => ValueKind::Optional,
            };
            let section = path.split('.').next().unwrap_or(path);
            let last = path.rsplit('.').next().unwrap_or(path);
            out.push(SchemaEntry {
                key: path.to_owned(),
                section: section.to_owned(),
                kind,
                default: leaf.clone(),
                label: humanize(last),
            });
        }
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
    }

    #[test]
    fn labels_are_readable() {
        assert_eq!(humanize("freeze_after_minutes"), "Freeze after minutes");
        assert_eq!(humanize(""), "");
    }
}

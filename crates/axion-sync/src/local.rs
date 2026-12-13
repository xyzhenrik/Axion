//! What is synced, and how it is read from and written to the local data.
//!
//! | namespace | key | value |
//! |---|---|---|
//! | `bm` | `bm:<url>` | `{t: title, f: "Folder / Sub"}` |
//! | `hi` | `hi:<url>` | `{t: title, c: visit count, l: last visit (unix s)}` |
//! | `ss` | `ss:<host>\u{1f}<key>` | the per-site setting's text |
//! | `se` | `se:<keyword or name>` | `{name, keyword, url}` |
//! | `set` | `set:<section.key...>` | the setting, only where it differs from the default |
//! | `tb` | `tb:<key>` | the toolbar layout's entries, same rule |
//! | `pw` | `pw:<id>` | an entry of the vault, exactly as stored (already encrypted) |
//!
//! Cookies, sessions, downloads, open tabs and anything of the network, hardware, update or
//! account sections never take part. The password vault is not read here at all: `pw` records
//! are only passed through when the app hands them in.

use std::collections::BTreeMap;

use axion_config::Config;
use axion_store::{NewBookmark, NewHistory, Store};
use serde_json::{Value, json};

use crate::replica::{Change, Scope};

/// Which kinds of data take part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kinds {
    pub bookmarks: bool,
    pub history: bool,
    /// Settings, search engines, per-site settings and the toolbar layout.
    pub settings: bool,
    pub passwords: bool,
}

impl Kinds {
    pub fn from_config(c: &axion_config::SyncSettings) -> Self {
        Kinds {
            bookmarks: c.bookmarks,
            history: c.history,
            settings: c.settings,
            passwords: c.include_passwords,
        }
    }

    /// The namespaces taking part. History is incomplete when it was cut to `history_cap`.
    pub fn scope(self, history_complete: bool) -> Scope {
        let mut scope = Scope::new();
        if self.bookmarks {
            scope = scope.with("bm", true);
        }
        if self.history {
            scope = scope.with("hi", history_complete);
        }
        if self.settings {
            scope = scope.with("ss", true).with("se", true).with("set", true).with("tb", true);
        }
        if self.passwords {
            scope = scope.with("pw", true);
        }
        scope
    }
}

/// Sections of `config.toml` that are synced as `set:` records. Everything else (the network,
/// hardware, downloads' folders, updates, accounts, the sync section itself, translation
/// endpoints, the vault's section, window state) stays on the device.
pub const SETTINGS_SECTIONS: &[&str] = &[
    "general",
    "home",
    "appearance",
    "privacy",
    "permissions",
    "shields",
    "tabs",
    "links",
    "media",
    "reader",
    "zoom",
    "find",
    "command_palette",
    "sidebar",
    "history",
    "lists",
    "ui",
    "preferences",
    "keymap",
];

/// A setting whose name suggests a secret is never synced, whatever section it is in.
fn secret_name(path: &str) -> bool {
    let last = path.rsplit('.').next().unwrap_or(path).to_ascii_lowercase();
    ["password", "passphrase", "token", "secret", "api_key", "apikey", "credential", "cookie", "session"]
        .iter()
        .any(|w| last.contains(w))
}

const SEARCH_ENGINES_CUSTOM: &str = "preferences.search_engines.custom";

fn to_json(value: &toml::Value) -> Option<Value> {
    serde_json::to_value(value).ok()
}

fn flatten(path: &str, now: &toml::Value, default: Option<&toml::Value>, out: &mut BTreeMap<String, Value>) {
    if path == SEARCH_ENGINES_CUSTOM || secret_name(path) {
        return;
    }
    match now {
        toml::Value::Table(table) => {
            for (key, value) in table {
                let child = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                let default_child = default.and_then(|d| d.get(key));
                flatten(&child, value, default_child, out);
            }
        }
        leaf => {
            if default != Some(leaf)
                && let Some(json) = to_json(leaf)
            {
                out.insert(path.to_owned(), json);
            }
        }
    }
}

/// The synced settings of `config`: `set:`, `tb:` and `se:` records.
pub fn settings_view(config: &Config) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let (Ok(now), Ok(default)) = (toml::Value::try_from(config), toml::Value::try_from(Config::default()))
    else {
        return out;
    };
    let mut leaves = BTreeMap::new();
    for section in SETTINGS_SECTIONS {
        if let Some(value) = now.get(section) {
            flatten(section, value, default.get(section), &mut leaves);
        }
    }
    if let Some(value) = now.get("toolbar") {
        let mut toolbar = BTreeMap::new();
        flatten("toolbar", value, default.get("toolbar"), &mut toolbar);
        for (path, value) in toolbar {
            out.insert(format!("tb:{path}"), value);
        }
    }
    for (path, value) in leaves {
        out.insert(format!("set:{path}"), value);
    }
    for engine in &config.preferences.search_engines.custom {
        if let Some(key) = engine_key(&engine.keyword, &engine.name) {
            out.insert(key, json!({"name": engine.name, "keyword": engine.keyword, "url": engine.url}));
        }
    }
    out
}

fn engine_key(keyword: &str, name: &str) -> Option<String> {
    let id = if keyword.trim().is_empty() { name.trim() } else { keyword.trim() };
    (!id.is_empty()).then(|| format!("se:{}", id.to_lowercase()))
}

fn set_path(table: &mut toml::Table, path: &str, value: Option<toml::Value>) {
    let mut parts: Vec<&str> = path.split('.').collect();
    let Some(last) = parts.pop() else { return };
    let mut here = table;
    for part in parts {
        let entry = here.entry(part.to_owned()).or_insert_with(|| toml::Value::Table(toml::Table::new()));
        match entry {
            toml::Value::Table(t) => here = t,
            _ => return,
        }
    }
    match value {
        Some(v) => {
            here.insert(last.to_owned(), v);
        }
        None => {
            here.remove(last);
        }
    }
}

fn default_leaf(default: &toml::Table, path: &str) -> Option<toml::Value> {
    let mut here: &toml::Value = &toml::Value::Table(default.clone());
    let mut found = None;
    for part in path.split('.') {
        found = here.get(part);
        here = found?;
    }
    found.cloned()
}

fn allowed_path(path: &str) -> bool {
    let section = path.split('.').next().unwrap_or_default();
    let ok_section = SETTINGS_SECTIONS.contains(&section) || section == "toolbar";
    ok_section && !secret_name(path) && path != SEARCH_ENGINES_CUSTOM
}

/// Applies `set:`, `tb:` and `se:` changes to `config`; a change that would make the
/// configuration invalid (or touches something that is not synced) is skipped. Returns how many
/// were applied.
pub fn apply_settings(config: &mut Config, changes: &[Change]) -> Applied {
    let Ok(default) = toml::Table::try_from(Config::default()) else { return Applied::default() };
    let mut applied = 0;
    let mut rejected = Vec::new();
    for change in changes {
        let key = change.key();
        let Some((ns, rest)) = key.split_once(':') else { continue };
        match ns {
            "set" | "tb" => {
                if !allowed_path(rest) {
                    rejected.push(key.to_owned());
                    continue;
                }
                let new = match change {
                    Change::Upsert { value, .. } => toml::Value::try_from(value).ok(),
                    Change::Delete { .. } => default_leaf(&default, rest),
                };
                let Ok(mut table) = toml::Table::try_from(&*config) else { continue };
                set_path(&mut table, rest, new);
                if let Ok(next) = toml::Value::Table(table).try_into::<Config>() {
                    *config = next;
                    applied += 1;
                } else {
                    tracing::warn!("sync: ignoring the invalid setting {rest}");
                    rejected.push(key.to_owned());
                }
            }
            "se" => {
                let engines = &mut config.preferences.search_engines.custom;
                let at = engines.iter().position(|e| engine_key(&e.keyword, &e.name).as_deref() == Some(key));
                match change {
                    Change::Upsert { value, .. } => {
                        let text =
                            |k: &str| value.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
                        let engine = axion_config::SearchEngine {
                            name: text("name"),
                            keyword: text("keyword"),
                            url: text("url"),
                        };
                        if engine.url.is_empty() {
                            rejected.push(key.to_owned());
                            continue;
                        }
                        match at {
                            Some(i) => engines[i] = engine,
                            None if engines.len() < config.preferences.search_engines.max_custom as usize => {
                                engines.push(engine);
                            }
                            None => {
                                rejected.push(key.to_owned());
                                continue;
                            }
                        }
                        applied += 1;
                    }
                    Change::Delete { .. } => {
                        if let Some(i) = at {
                            engines.remove(i);
                            applied += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Applied { applied, rejected }
}

/// What [`apply_settings`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub applied: usize,
    /// Keys that were refused (invalid here, or not synced by this version). The replica must
    /// [`forget`](crate::Replica::forget) them, or their absence would look like a deletion.
    pub rejected: Vec<String>,
}

/// The synced data of the store. History is cut to the `history_cap` most recent entries; the
/// second value tells whether it was cut (then it is not "complete").
pub fn store_view(
    store: &Store,
    kinds: Kinds,
    history_cap: usize,
) -> axion_store::Result<(BTreeMap<String, Value>, bool)> {
    let mut out = BTreeMap::new();
    let mut complete = true;
    if kinds.bookmarks {
        for b in store.export_bookmarks()? {
            out.insert(format!("bm:{}", b.url), json!({"t": b.title, "f": b.folder_path}));
        }
    }
    if kinds.history {
        let mut count = 0usize;
        store.for_each_history(history_cap.saturating_add(1), |e| {
            count += 1;
            if count > history_cap {
                complete = false;
                return false;
            }
            out.insert(format!("hi:{}", e.url), json!({"t": e.title, "c": e.visit_count, "l": e.last_visit}));
            true
        })?;
    }
    if kinds.settings {
        for (host, key, value) in store.site_settings_prefixed("")? {
            out.insert(format!("ss:{host}\u{1f}{key}"), Value::String(value));
        }
    }
    Ok((out, complete))
}

/// Applies `bm:`, `hi:` and `ss:` changes to the store. Returns how many were applied.
pub fn apply_to_store(store: &Store, changes: &[Change], now: i64) -> axion_store::Result<usize> {
    let mut applied = 0;
    let mut history = Vec::new();
    for change in changes {
        let key = change.key();
        let Some((ns, rest)) = key.split_once(':') else { continue };
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        match (ns, change) {
            ("bm", Change::Upsert { value, .. }) => {
                let (title, folder) = (text(value, "t"), text(value, "f"));
                match store.bookmark_for(rest)? {
                    Some(id) => {
                        store.update_bookmark(id, &title, rest, &folder)?;
                    }
                    None => {
                        store.import_bookmarks(
                            &[NewBookmark { url: rest.to_owned(), title, folder_path: folder, created: now }],
                            now,
                        )?;
                    }
                }
                applied += 1;
            }
            ("bm", Change::Delete { .. }) => applied += store.remove_bookmark_url(rest)?.min(1),
            ("hi", Change::Upsert { value, .. }) => {
                history.push(NewHistory {
                    url: rest.to_owned(),
                    title: text(value, "t"),
                    visit_count: value
                        .get("c")
                        .and_then(Value::as_u64)
                        .map_or(1, |n| u32::try_from(n).unwrap_or(u32::MAX)),
                    last_visit: value.get("l").and_then(Value::as_i64).unwrap_or(0),
                });
            }
            ("hi", Change::Delete { .. }) => {
                store.delete_history_url(rest)?;
                applied += 1;
            }
            ("ss", change) => {
                let Some((host, setting)) = rest.split_once('\u{1f}') else { continue };
                match change {
                    Change::Upsert { value: Value::String(v), .. } => {
                        store.set_site_setting(host, setting, Some(v))?
                    }
                    Change::Delete { .. } => store.set_site_setting(host, setting, None)?,
                    Change::Upsert { .. } => continue,
                }
                applied += 1;
            }
            _ => {}
        }
    }
    if !history.is_empty() {
        let counts = store.merge_history(&history)?;
        applied += counts.added + counts.existing;
    }
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_settings_of_synced_sections_are_listed() {
        let mut config = Config::default();
        assert!(settings_view(&config).is_empty());
        config.general.homepage = "https://example.org/".into();
        config.downloads.ask_where_to_save = !config.downloads.ask_where_to_save;
        config.sync.folder = "/secret/place".into();
        let view = settings_view(&config);
        assert_eq!(view["set:general.homepage"], json!("https://example.org/"));
        assert!(
            view.keys().all(|k| !k.contains("downloads") && !k.contains("sync") && !k.contains("network")),
            "{view:?}"
        );
    }

    #[test]
    fn settings_apply_back_and_deletes_reset_to_the_default() {
        let mut a = Config::default();
        a.general.homepage = "https://example.org/".into();
        a.preferences.search_engines.custom.push(axion_config::SearchEngine {
            name: "Wiki".into(),
            keyword: "@wiki".into(),
            url: "https://w.example/?q={}".into(),
        });
        let view = settings_view(&a);
        let changes: Vec<Change> =
            view.iter().map(|(k, v)| Change::Upsert { key: k.clone(), value: v.clone() }).collect();
        let mut b = Config::default();
        assert_eq!(apply_settings(&mut b, &changes).applied, view.len());
        assert_eq!(b.general.homepage, "https://example.org/");
        assert_eq!(b.preferences.search_engines.custom, a.preferences.search_engines.custom);
        let reset = [
            Change::Delete { key: "set:general.homepage".into() },
            Change::Delete { key: "se:@wiki".into() },
        ];
        apply_settings(&mut b, &reset);
        assert_eq!(b.general.homepage, Config::default().general.homepage);
        assert!(b.preferences.search_engines.custom.is_empty());
    }

    #[test]
    fn invalid_or_foreign_settings_are_refused() {
        let mut config = Config::default();
        let bad = [
            Change::Upsert { key: "set:general.homepage".into(), value: json!(42) },
            Change::Upsert { key: "set:general.no_such_key".into(), value: json!(1) },
            Change::Upsert { key: "set:network.proxy".into(), value: json!("x") },
            Change::Upsert { key: "set:sync.enabled".into(), value: json!(true) },
            Change::Upsert { key: "set:passwords.token".into(), value: json!("x") },
        ];
        let done = apply_settings(&mut config, &bad);
        assert_eq!((done.applied, done.rejected.len()), (0, bad.len()));
        assert_eq!(config, Config::default());
    }

    #[test]
    fn the_store_round_trips() {
        let a = Store::in_memory().expect("store");
        a.add_bookmark("https://a.example/", "A", 1).expect("add");
        a.merge_history(&[NewHistory {
            url: "https://h.example/".into(),
            title: "H".into(),
            visit_count: 4,
            last_visit: 50,
        }])
        .expect("history");
        a.set_site_setting("a.example", "zoom", Some("1.5")).expect("setting");
        let kinds = Kinds { bookmarks: true, history: true, settings: true, passwords: false };
        let (view, complete) = store_view(&a, kinds, 10).expect("view");
        assert!(complete);
        let changes: Vec<Change> =
            view.iter().map(|(k, v)| Change::Upsert { key: k.clone(), value: v.clone() }).collect();
        let b = Store::in_memory().expect("store");
        apply_to_store(&b, &changes, 99).expect("apply");
        assert_eq!(store_view(&b, kinds, 10).expect("view").0, view);
        apply_to_store(
            &b,
            &[
                Change::Delete { key: "bm:https://a.example/".into() },
                Change::Delete { key: "ss:a.example\u{1f}zoom".into() },
            ],
            1,
        )
        .expect("apply");
        assert_eq!(store_view(&b, kinds, 10).expect("view").0.len(), 1);
        let (cut, complete) = store_view(&a, kinds, 0).expect("view");
        assert!(!complete && !cut.keys().any(|k| k.starts_with("hi:")));
    }
}

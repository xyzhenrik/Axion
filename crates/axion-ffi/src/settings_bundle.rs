//! The iOS/iPadOS `Settings.bundle`: the browser settings that the system Settings app can show
//! (Settings > Apps > Axion), generated from the settings schema (`axion-config`'s labels and
//! defaults) so it never drifts from the desktop's keys.
//!
//! Which keys: every key with a written label in a Settings pane that is not desktop-only and
//! whose value fits one of the Settings app's controls:
//! - a boolean: a switch (`PSToggleSwitchSpecifier`),
//! - a key with choices: a list (`PSMultiValueSpecifier`, the real `config.toml` values),
//! - a number with a slider range: a list of steps (the Settings app's slider shows neither a
//!   title nor its value, so a list of values reads better); at most [`MAX_STEPS`] steps, the
//!   default always among them,
//! - any other number or text: a text field (`PSTextFieldSpecifier`; numbers are stored as text
//!   there, the app parses them).
//!
//! Lists, tables and keys without a default are left to the app's own Settings screen.
//!
//! Each Settings pane becomes a child pane (`PSChildPaneSpecifier`, file `<pane id>.plist`), each
//! box of the pane a group (`PSGroupSpecifier`). The specifier `Key` is the dotted `config.toml`
//! path: the Settings app writes the value into the app's user defaults under that name, and the
//! app copies changed values into `config.toml` (one direction: system → user defaults → core).
//! Texts are English; `<lang>.lproj/<table>.strings` holds the catalog's translations.

use std::fmt::Write as _;
use std::path::Path;

use axion_config::{CATEGORIES, SchemaEntry, SliderRange, ValueKind, key_labels, schema_entries};
use axion_i18n::{Language, tr_mark};
use serde::Serialize;
use serde_json::Value;

/// The most entries a list made from a slider range gets (the step is widened to stay below).
pub const MAX_STEPS: usize = 25;

/// The strings table of `Root.plist`.
const ROOT_TABLE: &str = "Root";

/// The footer under the panes on the bundle's first page.
const ROOT_FOOTER: &str =
    tr_mark("Keyboard shortcuts, website lists and settings with lists are in Axion, under Settings.");

/// How the Settings app shows a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    /// `PSToggleSwitchSpecifier`: a boolean.
    Toggle,
    /// `PSMultiValueSpecifier`: one of a list of values (numbers or text, as in `config.toml`).
    MultiValue,
    /// `PSTextFieldSpecifier`: text; numbers are stored as text and parsed by the app.
    TextField,
}

/// One key the Settings app shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BundleKey {
    /// The dotted `config.toml` path, also the user defaults key.
    pub key: String,
    pub control: Control,
    /// The Settings pane ([`CATEGORIES`] id).
    #[serde(skip)]
    pub category: &'static str,
    /// The English box title (empty: the pane's first box).
    #[serde(skip)]
    pub group: &'static str,
    /// The English label.
    #[serde(skip)]
    pub label: &'static str,
    #[serde(skip)]
    pub kind: ValueKind,
    #[serde(skip)]
    pub default: Value,
    /// For [`Control::MultiValue`]: the values and their English names.
    #[serde(skip)]
    pub choices: Vec<(Value, String)>,
}

fn control_of(entry: &SchemaEntry) -> Option<Control> {
    if !entry.choices.is_empty() || entry.range.is_some() {
        return matches!(entry.kind, ValueKind::Bool | ValueKind::Int | ValueKind::Float | ValueKind::String)
            .then_some(Control::MultiValue);
    }
    match entry.kind {
        ValueKind::Bool => Some(Control::Toggle),
        ValueKind::Int | ValueKind::Float | ValueKind::String => Some(Control::TextField),
        ValueKind::List | ValueKind::Map | ValueKind::Optional => None,
    }
}

/// Rounds away float noise (`0.15000000000000002`).
fn tidy(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}

/// A step's name: `5`, `0.25`.
fn number_title(value: f64) -> String {
    if value.fract().abs() < 1e-9 {
        format!("{value:.0}")
    } else {
        let text = format!("{value:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// The values of a slider range as list steps: the range's own step, widened so there are at
/// most [`MAX_STEPS`], both ends and the default included.
pub fn range_steps(range: SliderRange, default: f64) -> Vec<f64> {
    // Defaults of `f32` keys carry float noise (`0.3499999940395355`).
    let default = tidy(default);
    let step = if range.step > 0.0 { range.step } else { 1.0 };
    let count = ((range.max - range.min) / step).round().max(0.0) as usize + 1;
    let step = step * count.div_ceil(MAX_STEPS).max(1) as f64;
    let mut values = Vec::new();
    let mut i = 0.0;
    loop {
        let value = tidy(range.min + i * step);
        if value > range.max + 1e-9 {
            break;
        }
        values.push(value);
        i += 1.0;
    }
    if values.last().is_none_or(|last| (last - range.max).abs() > 1e-9) {
        values.push(tidy(range.max));
    }
    if !values.iter().any(|v| (v - default).abs() < 1e-9) {
        values.push(default);
    }
    values.sort_by(|a, b| a.total_cmp(b));
    values.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    values
}

fn number_value(value: f64, kind: ValueKind) -> Value {
    if kind == ValueKind::Int {
        Value::from(value.round() as i64)
    } else {
        serde_json::Number::from_f64(value).map(Value::Number).unwrap_or(Value::Null)
    }
}

/// The keys the Settings app shows, in the panes' order (the desktop's Settings order).
pub fn bundle_keys() -> Vec<BundleKey> {
    let entries = schema_entries();
    key_labels()
        .iter()
        .filter(|label| !label.desktop_only)
        // Updates come from the App Store on iOS: the desktop updater's keys do not apply.
        .filter(|label| !label.key.starts_with("updates."))
        .filter_map(|label| {
            let entry = entries.iter().find(|e| e.key == label.key)?;
            let control = control_of(entry)?;
            let choices = if !entry.choices.is_empty() {
                entry.choices.iter().map(|c| (c.value.clone(), c.label.to_owned())).collect()
            } else if let Some(range) = entry.range {
                let default = entry.default.as_f64().unwrap_or(range.min);
                range_steps(range, default)
                    .into_iter()
                    .map(|v| (number_value(v, entry.kind), number_title(v)))
                    .collect()
            } else {
                Vec::new()
            };
            Some(BundleKey {
                key: entry.key.clone(),
                control,
                category: label.category,
                group: label.group,
                label: label.label,
                kind: entry.kind,
                default: entry.default.clone(),
                choices,
            })
        })
        .collect()
}

/// The keys of the bundle and their controls as JSON (`[{key, control}]`), for the app's sync.
pub fn bundle_keys_json() -> String {
    serde_json::to_string(&bundle_keys()).unwrap_or_else(|_| "[]".to_owned())
}

/// A property list value.
#[derive(Clone, Debug, PartialEq)]
enum Plist {
    String(String),
    Integer(i64),
    Real(f64),
    Bool(bool),
    Array(Vec<Plist>),
    Dict(Vec<(&'static str, Plist)>),
}

impl Plist {
    fn text(text: &str) -> Self {
        Self::String(text.to_owned())
    }

    /// A JSON scalar (`null` and containers become an empty string; they are never exported).
    fn from_json(value: &Value) -> Self {
        match value {
            Value::Bool(b) => Self::Bool(*b),
            Value::Number(n) => match n.as_i64() {
                Some(i) if !n.is_f64() => Self::Integer(i),
                _ => Self::Real(n.as_f64().unwrap_or_default()),
            },
            Value::String(s) => Self::String(s.clone()),
            _ => Self::String(String::new()),
        }
    }

    /// The value as the text a text field stores.
    fn as_field_text(value: &Value) -> Self {
        match value {
            Value::String(s) => Self::String(s.clone()),
            Value::Null => Self::String(String::new()),
            Value::Number(n) => Self::String(n.as_f64().map(|f| number_title(tidy(f))).unwrap_or_default()),
            other => Self::String(other.to_string()),
        }
    }

    fn write(&self, out: &mut String, depth: usize) {
        let pad = "\t".repeat(depth);
        match self {
            Self::String(s) => {
                let _ = writeln!(out, "{pad}<string>{}</string>", escape_xml(s));
            }
            Self::Integer(i) => {
                let _ = writeln!(out, "{pad}<integer>{i}</integer>");
            }
            Self::Real(r) => {
                let _ = writeln!(out, "{pad}<real>{r}</real>");
            }
            Self::Bool(b) => {
                let _ = writeln!(out, "{pad}<{}/>", if *b { "true" } else { "false" });
            }
            Self::Array(items) => {
                let _ = writeln!(out, "{pad}<array>");
                for item in items {
                    item.write(out, depth + 1);
                }
                let _ = writeln!(out, "{pad}</array>");
            }
            Self::Dict(entries) => {
                let _ = writeln!(out, "{pad}<dict>");
                for (key, value) in entries {
                    let _ = writeln!(out, "{pad}\t<key>{}</key>", escape_xml(key));
                    value.write(out, depth + 1);
                }
                let _ = writeln!(out, "{pad}</dict>");
            }
        }
    }

    fn document(&self) -> String {
        let mut out = String::from(concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" ",
            "\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
            "<plist version=\"1.0\">\n"
        ));
        self.write(&mut out, 0);
        out.push_str("</plist>\n");
        out
    }
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A `.strings` file line: `"key" = "value";`.
fn escape_strings(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

fn group(title: &str) -> Plist {
    Plist::Dict(vec![("Type", Plist::text("PSGroupSpecifier")), ("Title", Plist::text(title))])
}

fn specifier(key: &BundleKey) -> Plist {
    let mut dict = vec![("Title", Plist::text(key.label)), ("Key", Plist::String(key.key.clone()))];
    match key.control {
        Control::Toggle => {
            dict.insert(0, ("Type", Plist::text("PSToggleSwitchSpecifier")));
            dict.push(("DefaultValue", Plist::from_json(&key.default)));
        }
        Control::MultiValue => {
            dict.insert(0, ("Type", Plist::text("PSMultiValueSpecifier")));
            // The default as one of the values' own JSON form (a float key's `1` is `1.0`).
            let default = key
                .choices
                .iter()
                .find(|(value, _)| same_value(value, &key.default))
                .map(|(value, _)| value.clone())
                .unwrap_or_else(|| key.default.clone());
            dict.push(("DefaultValue", Plist::from_json(&default)));
            dict.push((
                "Values",
                Plist::Array(key.choices.iter().map(|(v, _)| Plist::from_json(v)).collect()),
            ));
            dict.push(("Titles", Plist::Array(key.choices.iter().map(|(_, t)| Plist::text(t)).collect())));
        }
        Control::TextField => {
            dict.insert(0, ("Type", Plist::text("PSTextFieldSpecifier")));
            dict.push(("DefaultValue", Plist::as_field_text(&key.default)));
            let keyboard = match key.kind {
                ValueKind::Int => "NumberPad",
                ValueKind::Float => "NumbersAndPunctuation",
                _ if key.key.ends_with("url") || key.key.ends_with("homepage") => "URL",
                _ => "Alphabet",
            };
            dict.push(("KeyboardType", Plist::text(keyboard)));
            dict.push(("AutocapitalizationType", Plist::text("None")));
            dict.push(("AutocorrectionType", Plist::text("No")));
            dict.push(("IsSecure", Plist::Bool(false)));
        }
    }
    Plist::Dict(dict)
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        // `f32` values carry float noise once they are JSON (`0.3499999940395355`).
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) => (x - y).abs() < 1e-6,
            _ => false,
        },
        _ => a == b,
    }
}

/// One page of the bundle: its file stem, plist and the English texts its strings table needs.
struct Page {
    table: String,
    plist: Plist,
    texts: Vec<String>,
}

fn page(table: &str, title: &str, specifiers: Vec<Plist>, texts: Vec<String>) -> Page {
    let mut all = vec![title.to_owned()];
    all.extend(texts);
    all.sort();
    all.dedup();
    all.retain(|t| !t.is_empty());
    Page {
        table: table.to_owned(),
        plist: Plist::Dict(vec![
            ("Title", Plist::text(title)),
            ("StringsTable", Plist::text(table)),
            ("PreferenceSpecifiers", Plist::Array(specifiers)),
        ]),
        texts: all,
    }
}

fn pages() -> Vec<Page> {
    let keys = bundle_keys();
    let mut out = Vec::new();
    let mut panes = Vec::new();
    for category in CATEGORIES {
        let rows: Vec<&BundleKey> = keys.iter().filter(|k| k.category == category.id).collect();
        if rows.is_empty() {
            continue;
        }
        // Boxes as the app's panes order them: the untitled box first, then by first use.
        let mut groups: Vec<&str> = Vec::new();
        for row in &rows {
            if !groups.contains(&row.group) {
                groups.push(row.group);
            }
        }
        if let Some(untitled) = groups.iter().position(|g| g.is_empty()) {
            let first = groups.remove(untitled);
            groups.insert(0, first);
        }
        let mut specifiers = Vec::new();
        let mut texts = Vec::new();
        for title in groups {
            specifiers.push(group(title));
            texts.push(title.to_owned());
            for row in rows.iter().filter(|r| r.group == title) {
                specifiers.push(specifier(row));
                texts.push(row.label.to_owned());
                if row.control == Control::MultiValue && !row.choices.is_empty() && row.has_named_choices() {
                    texts.extend(row.choices.iter().map(|(_, t)| t.clone()));
                }
            }
        }
        out.push(page(category.id, category.title, specifiers, texts));
        panes.push(Plist::Dict(vec![
            ("Type", Plist::text("PSChildPaneSpecifier")),
            ("Title", Plist::text(category.title)),
            ("File", Plist::text(category.id)),
        ]));
    }
    let mut root = vec![Plist::Dict(vec![
        ("Type", Plist::text("PSGroupSpecifier")),
        ("Title", Plist::text("")),
        ("FooterText", Plist::text(ROOT_FOOTER)),
    ])];
    root.extend(panes);
    let titles = CATEGORIES.iter().map(|c| c.title.to_owned()).chain([ROOT_FOOTER.to_owned()]).collect();
    out.insert(0, page(ROOT_TABLE, "Axion", root, titles));
    out
}

impl BundleKey {
    /// Choices with written names (a range's steps are numbers and need no translation).
    fn has_named_choices(&self) -> bool {
        self.choices.iter().any(|(_, t)| t.parse::<f64>().is_err())
    }
}

/// The `.strings` text of `texts` in `language` (English: the texts themselves; other languages:
/// only what the catalog translates, the rest falls back to the English title).
fn strings_file(texts: &[String], language: Language) -> String {
    let mut out = String::new();
    for text in texts {
        let translated = match language {
            Language::English => Some(text.as_str()),
            other => axion_i18n::translation(other, text),
        };
        if let Some(translated) = translated {
            let _ = writeln!(out, "\"{}\" = \"{}\";", escape_strings(text), escape_strings(translated));
        }
    }
    out
}

/// Writes the bundle into `dir` (made if missing; the files it writes are replaced):
/// `Root.plist`, one `<pane id>.plist` per pane and `<lang>.lproj/<table>.strings` for English
/// and every language with a catalog.
pub fn write_bundle(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let pages = pages();
    let languages: Vec<Language> =
        Language::all().filter(|l| *l == Language::English || l.catalog_source().is_some()).collect();
    for page in &pages {
        std::fs::write(dir.join(format!("{}.plist", page.table)), page.plist.document())?;
        for language in &languages {
            let lproj = dir.join(format!("{}.lproj", language.info().code));
            std::fs::create_dir_all(&lproj)?;
            std::fs::write(
                lproj.join(format!("{}.strings", page.table)),
                strings_file(&page.texts, *language),
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("axion-ffi-bundle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn find<'a>(keys: &'a [BundleKey], key: &str) -> Option<&'a BundleKey> {
        keys.iter().find(|k| k.key == key)
    }

    #[test]
    fn picks_the_keys_the_settings_app_can_show() {
        let keys = bundle_keys();
        assert!(keys.len() > 50, "{}", keys.len());
        assert_eq!(find(&keys, "home.show_clock").map(|k| k.control), Some(Control::Toggle));
        let shields = find(&keys, "shields.default_level").expect("shields");
        assert_eq!(shields.control, Control::MultiValue);
        assert_eq!(
            shields.choices.iter().map(|(v, _)| v.as_str().unwrap_or_default()).collect::<Vec<_>>(),
            ["off", "standard", "aggressive"]
        );
        assert_eq!(find(&keys, "general.search_url").map(|k| k.control), Some(Control::TextField));
        // Desktop-only keys, unlabeled keys and lists stay out.
        assert!(find(&keys, "window.decorations").is_none());
        assert!(find(&keys, "appearance.text_scale").is_none());
        assert!(find(&keys, "radii.window").is_none());
        assert!(keys.iter().all(|k| !k.key.starts_with("updates.")));
        let entries = schema_entries();
        for key in &keys {
            let entry = entries.iter().find(|e| e.key == key.key).expect("a schema key");
            assert!(entry.labeled && !entry.desktop_only, "{}", key.key);
            assert!(
                !matches!(entry.kind, ValueKind::List | ValueKind::Map | ValueKind::Optional),
                "{}",
                key.key
            );
        }
        let json = bundle_keys_json();
        assert!(json.contains(r#"{"key":"home.show_clock","control":"toggle"}"#), "{json}");
    }

    #[test]
    fn ranges_become_steps_with_the_default() {
        let steps = range_steps(SliderRange { min: 0.0, max: 120.0, step: 1.0 }, 7.0);
        assert!(steps.len() <= MAX_STEPS + 1, "{steps:?}");
        assert_eq!((steps[0], steps[steps.len() - 1]), (0.0, 120.0));
        assert!(steps.contains(&7.0) && steps.contains(&5.0));
        let fine = range_steps(SliderRange { min: 0.0, max: 1.0, step: 0.05 }, 0.35);
        assert_eq!(fine.len(), 21);
        assert!(fine.contains(&0.15) && fine.contains(&0.35));
        assert_eq!(number_title(0.15), "0.15");
        assert_eq!(number_title(40.0), "40");
        // Every range key's default is one of its values.
        for key in bundle_keys().iter().filter(|k| k.control == Control::MultiValue) {
            assert!(key.choices.iter().any(|(v, _)| same_value(v, &key.default)), "{}", key.key);
        }
    }

    #[test]
    fn writes_plists_and_strings() {
        let dir = temp("write");
        write_bundle(&dir).expect("write");
        let root: plist::Dictionary = plist::from_file(dir.join("Root.plist")).expect("Root.plist parses");
        assert_eq!(root.get("StringsTable").and_then(|v| v.as_string()), Some("Root"));
        let specifiers = root.get("PreferenceSpecifiers").and_then(|v| v.as_array()).expect("specifiers");
        let files: Vec<&str> = specifiers
            .iter()
            .filter_map(|s| s.as_dictionary())
            .filter(|s| s.get("Type").and_then(|t| t.as_string()) == Some("PSChildPaneSpecifier"))
            .filter_map(|s| s.get("File").and_then(|f| f.as_string()))
            .collect();
        assert!(files.contains(&"general") && files.contains(&"privacy"), "{files:?}");
        let known = bundle_keys();
        let mut seen = 0;
        for file in &files {
            let pane: plist::Dictionary =
                plist::from_file(dir.join(format!("{file}.plist"))).expect("pane parses");
            assert_eq!(pane.get("StringsTable").and_then(|v| v.as_string()), Some(*file));
            for item in pane.get("PreferenceSpecifiers").and_then(|v| v.as_array()).expect("specifiers") {
                let item = item.as_dictionary().expect("a dictionary");
                let kind = item.get("Type").and_then(|t| t.as_string()).expect("a type");
                if kind == "PSGroupSpecifier" {
                    continue;
                }
                seen += 1;
                let key = item.get("Key").and_then(|k| k.as_string()).expect("a key");
                assert!(find(&known, key).is_some(), "{key}");
                assert!(item.get("DefaultValue").is_some(), "{key} has no default");
                if kind == "PSMultiValueSpecifier" {
                    let values = item.get("Values").and_then(|v| v.as_array()).expect("values");
                    let titles = item.get("Titles").and_then(|v| v.as_array()).expect("titles");
                    assert_eq!(values.len(), titles.len(), "{key}");
                    assert!(
                        values.contains(item.get("DefaultValue").expect("default")),
                        "{key}: default not listed"
                    );
                }
            }
        }
        assert_eq!(seen, known.len());
        let german = std::fs::read_to_string(dir.join("de.lproj/privacy.strings")).expect("German strings");
        assert!(german.contains("\"Block pop-ups\" = "), "{german}");
        let english = std::fs::read_to_string(dir.join("en.lproj/Root.strings")).expect("English strings");
        assert!(english.contains("\"Privacy & Shields\" = \"Privacy & Shields\";"), "{english}");
        for line in german.lines() {
            assert!(line.starts_with('"') && line.ends_with("\";") && line.contains("\" = \""), "{line}");
        }
        std::fs::remove_dir_all(dir).ok();
    }
}

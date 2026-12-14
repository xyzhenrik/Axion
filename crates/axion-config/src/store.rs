use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::{Config, ConfigError, Keymap};

/// Where the configuration files live.
#[derive(Clone, Debug)]
pub struct ConfigPaths {
    pub dir: PathBuf,
    pub config: PathBuf,
    pub keymap: PathBuf,
}

impl ConfigPaths {
    /// The files in `dir` (an account's configuration directory, see `axion-accounts`).
    pub fn in_dir(dir: PathBuf) -> Self {
        Self { config: dir.join("config.toml"), keymap: dir.join("keymap.toml"), dir }
    }
}

/// Reads a file, treating "not found" as empty.
fn read_optional(path: &Path) -> Result<String, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(source) => Err(ConfigError::Read { path: path.to_owned(), source }),
    }
}

/// Loads `config.toml` over the defaults; a missing file yields the defaults. Partial
/// sections keep every other default.
pub fn load_config(paths: &ConfigPaths) -> Result<Config, ConfigError> {
    load(paths, &mut LoadReport::default(), false)
}

/// What loading `config.toml` left out (see [`load_config_report`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    /// Settings that no longer exist (removed or replaced in a newer version): dropped, and no
    /// longer written by the next save. Dotted paths.
    pub removed: Vec<String>,
    /// Unknown keys in the rendering-token sections, which are dropped instead of refusing the
    /// file. Dotted paths.
    pub ignored: Vec<String>,
}

/// [`load_config`], also saying which keys were dropped. Keys the schema does not know outside
/// the token sections make the file invalid, as with [`load_config`], but the error lists all of
/// them ([`ConfigError::UnknownKeys`]) instead of only the first.
pub fn load_config_report(paths: &ConfigPaths) -> Result<(Config, LoadReport), ConfigError> {
    let mut report = LoadReport::default();
    let config = load(paths, &mut report, true)?;
    Ok((config, report))
}

/// The dotted paths of `user` that name no settings key (and lie inside none that holds a table
/// of its own, such as `[keymap]`).
fn unknown_keys(user: &toml::Table) -> Vec<String> {
    fn walk(table: &toml::Table, path: &str, keys: &[String], out: &mut Vec<String>) {
        for (name, value) in table {
            let at = if path.is_empty() { name.clone() } else { format!("{path}.{name}") };
            let prefix = format!("{at}.");
            let has_children = keys.iter().any(|k| k.starts_with(&prefix));
            match value {
                toml::Value::Table(t) if has_children => walk(t, &at, keys, out),
                _ if has_children || crate::export::is_known_key(&at) => {}
                _ => out.push(at),
            }
        }
    }
    let keys: Vec<String> = crate::schema_entries().into_iter().map(|e| e.key).collect();
    let mut out = Vec::new();
    walk(user, "", &keys, &mut out);
    out
}

fn load(paths: &ConfigPaths, report: &mut LoadReport, list_unknown: bool) -> Result<Config, ConfigError> {
    let text = read_optional(&paths.config)?;
    let parse_err = |source| ConfigError::Parse { path: paths.config.clone(), source };
    let user: toml::Table = toml::from_str(&text).map_err(parse_err)?;
    let has_weight_keys = user
        .get("appearance")
        .and_then(toml::Value::as_table)
        .is_some_and(|a| a.contains_key("icon_weight_light") || a.contains_key("icon_weight_dark"));
    let mut user = user;
    drop_removed_keys(&mut user, report)?;
    // Older keys a section still accepts (and never writes) are not in the schema: they count as
    // removed when the file loads, and only a file that fails names its unknown keys.
    let candidates = if list_unknown { unknown_keys(&user) } else { Vec::new() };
    let mut merged = toml::Table::try_from(Config::default())?;
    merge(&mut merged, user);
    // Round-trip through text so errors (wrong types, unknown keys) carry the file's name.
    let parsed: Result<Config, _> = toml::from_str(&toml::to_string(&merged)?);
    let mut config = match parsed {
        Ok(config) => {
            report.removed.extend(candidates);
            config
        }
        Err(source) if !candidates.is_empty() && source.to_string().contains("unknown field") => {
            return Err(ConfigError::UnknownKeys { path: paths.config.clone(), keys: candidates });
        }
        Err(source) => return Err(parse_err(source)),
    };
    config.general.upgrade_homepage();
    config.reader.clamp();
    config.appearance.migrate_legacy(has_weight_keys);
    config.network = config.network.without_session_state();
    Ok(config)
}

/// Token sections whose unknown keys are dropped with a warning instead of refusing the file:
/// the old effects and animation settings lived under some of these names, and tokens come and
/// go while the interface is rebuilt. The next save no longer writes them.
const TOKEN_SECTIONS: &[&str] = &["glass", "motion", "theme", "controls"];

/// Old `[glass]` switches that live on under `[preferences.accessibility]`.
const MOVED_TO_ACCESSIBILITY: &[&str] = &["reduce_transparency", "reduce_motion", "increase_contrast"];

/// Single keys that no longer exist, as `(section, key)`.
const REMOVED_KEYS: &[(&str, &str)] = &[
    // Every tooltip waits `motion.tooltip.delay`.
    ("ui", "tooltip_delay_ms"),
    // Replaced by `glass.colour_transmission` (colour passes through glass instead of grey).
    ("glass", "backdrop_saturation_light"),
    ("glass", "backdrop_saturation_dark"),
    // The flat hover is a fill now (`controls.hover_fill`), not a shine.
    ("controls.hover_shine", "flat_opacity"),
    ("controls.hover_shine", "flat_reach"),
    // Split by scheme (`opacity_light`, `opacity_dark`).
    ("controls.hover_shine", "opacity"),
    // The fullscreen timeline is a glass capsule again; no dark gradient behind it.
    ("controls.media", "shade_height"),
    ("controls.media", "shade_opacity"),
    ("layout", "sidebar_slide_resize"),
    ("layout", "sidebar_slide_resize_step"),
    ("layout", "sidebar_slide_lead"),
    // The toolbar's capsule shows the tab group, not the account (it is in the sidebar).
    ("layout", "show_profile_button"),
    // The bookmarks bar under the toolbar is gone (bookmarks live in the sidebar and the start page).
    ("layout", "bookmarks_bar"),
    ("layout", "profile_avatar_size"),
    ("layout", "profile_name_max_width"),
    ("tabs", "close_animation"),
    ("home", "live_wallpapers_ignore_reduce_motion"),
    // The start page's cards are kit glass now (its face follows the wallpaper).
    ("home", "light_card_opacity"),
    ("media", "now_playing_marquee"),
    ("media", "now_playing_marquee_speed"),
    ("appearance", "accent_tint"),
    ("updates", "desktop_notification_when_focused"),
    // Tab search is the overview's Search Tabs field (open tabs only).
    ("tabs", "tab_search_history_results"),
    // The toolbar's buttons are `[toolbar]` now (`migrate_toolbar` carries these over).
    ("layout", "home_button"),
    ("layout", "hidden_toolbar_buttons"),
    // "Do Not Track" is deprecated and a fingerprinting bit; GPC stays (docs/macos plan §6.3).
    ("security", "send_dnt"),
    // The slider's knob is the regular switch's knob (`controls.switch.*`).
    ("controls.slider", "knob_width"),
    ("controls.slider", "knob_height"),
    ("controls.slider", "knob_radius"),
    ("controls.slider", "knob_shadow"),
    ("controls.slider", "press_darken"),
    ("controls.slider", "press_scale"),
    // The Shields pill's stat colours are `stat_*_light/dark` now.
    ("controls.start_page", "bandwidth_dark"),
    ("controls.start_page", "bandwidth_light"),
    // Routine events are not announced: no closed-tab notification (Ctrl+Shift+T reopens) and
    // clearing data happens at once, without an "Undo" to wait for.
    ("notifications", "closed_tab"),
    ("notifications", "undo_seconds"),
    // The toolbar's edit mode shows a breathing outline instead of wiggling buttons.
    ("controls.toolbar_edit", "wiggle_amplitude"),
    ("controls.toolbar_edit", "wiggle_period"),
    ("controls.toolbar_edit", "wiggle_rate"),
    // The welcome tour is a modal panel now (`controls.onboarding`), not a veiled sheet.
    ("ui", "onboarding_max_width"),
    ("ui", "onboarding_max_height"),
    ("ui", "onboarding_dim"),
    // No notifications, toasts, hint pills or banners: see `REMOVED_TABLES`.
    ("general", "restart_hint_pill"),
    ("general", "default_browser_hint"),
    ("updates", "desktop_notification"),
    ("updates", "notified_version"),
    ("network", "notify_changes"),
    // The translate offer no longer opens by itself: the address field's button is the way in.
    ("translation", "prompt"),
    ("translation", "offer_once_per_page"),
    // The settings header is an opaque strip with a hairline, not a frost over the content.
    ("controls.settings", "header_opacity"),
    ("controls.settings", "header_fade"),
    ("controls.settings", "header_fade_steps"),
    ("controls.settings", "header_blur_max"),
    ("controls.settings", "header_veil_max"),
    ("controls.settings", "header_blur_ramp"),
    // The History sheet is the Downloads sheet's size with its rows (`controls.downloads`).
    ("controls.dialogs", "list_width"),
    ("controls.dialogs", "list_height"),
    ("controls.dialogs", "list_row_height"),
    // Dragging a tab out of the window (tear-off, drop on another window, system drag of its
    // link) is gone: a dragged tab only reorders within its own tab bar or sidebar list.
    ("tabs", "drag_out_links"),
    ("tabs", "drag_out_new_window"),
    ("tabs", "drag_handoff_ack_ms"),
    ("tabs", "drag_out_distance"),
    ("tabs", "tear_off_distance"),
    ("tabs", "tear_off_hysteresis"),
    ("tabs", "drag_tear_window"),
    ("tabs", "drag_prewarm_window"),
    ("tabs", "tear_reveal_settle_ms"),
    ("tabs", "tear_poll_ms"),
    ("tabs", "tear_hold_limit_s"),
    ("tabs", "drop_on_other_windows"),
    ("tabs", "window_geometry_ms"),
    ("tabs", "merge_hover_ms"),
    ("tabs", "merge_hover_timeout_ms"),
    ("tabs", "merge_ready_wait_ms"),
    ("tabs", "drag_out_image"),
    ("tabs", "drag_out_image_width"),
    // Every window of an account is in its one process (multi-window plan step 7): no window
    // processes, no tab hand-off records, no cookie sync between windows.
    ("window", "in_process"),
    ("general", "window_cookie_sync"),
    ("general", "window_cookie_sync_ms"),
    ("general", "window_cookie_wait_ms"),
    ("tabs", "drag_handoff"),
    ("tabs", "drag_handoff_history"),
    ("tabs", "drag_handoff_history_max"),
    ("tabs", "drag_handoff_cookies"),
    ("tabs", "drag_handoff_cookies_max"),
    ("tabs", "drag_handoff_private"),
    ("tabs", "drag_handoff_new_window_ack_ms"),
    ("tabs", "new_window_state_wait_ms"),
    ("tabs", "new_window_reveal_timeout_ms"),
    ("tabs", "new_window_reveal_settle_ms"),
];

/// Whole tables that no longer exist (dotted paths for nested ones): Axion shows no
/// notifications of its own, so `[notifications]` and `[toast]` are gone with their tokens.
const REMOVED_TABLES: &[&str] = &["notifications", "toast", "controls.toast"];

/// Renamed keys, as `(section, old, new)`.
const RENAMED_KEYS: &[(&str, &str, &str)] = &[("home", "glass_ground", "neutral_ground")];

/// Drops removed keys, moves moved ones and renames renamed ones.
fn drop_removed_keys(user: &mut toml::Table, report: &mut LoadReport) -> Result<(), ConfigError> {
    move_accessibility_switches(user);
    migrate_toolbar(user)?;
    let defaults = toml::Table::try_from(Config::default())?;
    for section in TOKEN_SECTIONS {
        if let Some(table) = user.get_mut(*section).and_then(toml::Value::as_table_mut)
            && let Some(known) = defaults.get(*section).and_then(toml::Value::as_table)
        {
            drop_unknown_keys(table, known, section, &mut report.ignored);
        }
    }
    for (section, key) in REMOVED_KEYS {
        // A dotted section names a nested table (`controls.hover_shine`).
        let mut table = Some(&mut *user);
        for part in section.split('.') {
            table = table.and_then(|t| t.get_mut(part)).and_then(toml::Value::as_table_mut);
        }
        if let Some(table) = table
            && table.remove(*key).is_some()
        {
            tracing::warn!("ignoring the removed setting {section}.{key}");
            report.removed.push(format!("{section}.{key}"));
        }
    }
    for path in REMOVED_TABLES {
        let mut parts: Vec<&str> = path.split('.').collect();
        let last = parts.pop().unwrap_or_default();
        let mut table = Some(&mut *user);
        for part in parts {
            table = table.and_then(|t| t.get_mut(part)).and_then(toml::Value::as_table_mut);
        }
        if let Some(table) = table
            && table.remove(last).is_some()
        {
            tracing::warn!("ignoring the removed settings table {path}");
            report.removed.push((*path).to_owned());
        }
    }
    for (section, old, new) in RENAMED_KEYS {
        if let Some(table) = user.get_mut(*section).and_then(toml::Value::as_table_mut)
            && let Some(value) = table.remove(*old)
        {
            table.entry(*new).or_insert(value);
        }
    }
    Ok(())
}

/// A file from before `[toolbar]` that hid toolbar buttons (`layout.home_button = false`,
/// `layout.hidden_toolbar_buttons`) gets the default toolbar without them.
fn migrate_toolbar(user: &mut toml::Table) -> Result<(), ConfigError> {
    if user.contains_key("toolbar") {
        return Ok(());
    }
    let Some(layout) = user.get("layout").and_then(toml::Value::as_table) else { return Ok(()) };
    let home = layout.get("home_button").and_then(toml::Value::as_bool).unwrap_or(true);
    let hidden: Vec<String> = layout
        .get("hidden_toolbar_buttons")
        .and_then(toml::Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    if home && hidden.is_empty() {
        return Ok(());
    }
    let toolbar = crate::toolbar_from_layout(home, &hidden);
    user.insert("toolbar".into(), toml::Value::Table(toml::Table::try_from(&toolbar)?));
    Ok(())
}

/// Removes (and reports) every key of `user` that the defaults don't have.
fn drop_unknown_keys(user: &mut toml::Table, known: &toml::Table, path: &str, dropped: &mut Vec<String>) {
    user.retain(|key, value| {
        let Some(default) = known.get(key) else {
            tracing::warn!("ignoring the unknown setting {path}.{key}");
            dropped.push(format!("{path}.{key}"));
            return false;
        };
        if let (toml::Value::Table(value), toml::Value::Table(default)) = (value, default) {
            drop_unknown_keys(value, default, &format!("{path}.{key}"), dropped);
        }
        true
    });
}

/// The table `name` inside `parent`, created if missing; `None` if the key holds something else.
fn subtable<'a>(parent: &'a mut toml::Table, name: &str) -> Option<&'a mut toml::Table> {
    parent.entry(name).or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut()
}

/// Moves the old accessibility switches of `[glass]` to `[preferences.accessibility]`, unless
/// the file already sets them there.
fn move_accessibility_switches(user: &mut toml::Table) {
    let Some(glass) = user.get_mut("glass").and_then(toml::Value::as_table_mut) else { return };
    // Only switches that were on matter; off is the default.
    let on: Vec<&str> = MOVED_TO_ACCESSIBILITY
        .iter()
        .copied()
        .filter(|key| glass.remove(*key).and_then(|v| v.as_bool()) == Some(true))
        .collect();
    if on.is_empty() {
        return;
    }
    let Some(preferences) = subtable(user, "preferences") else { return };
    let Some(accessibility) = subtable(preferences, "accessibility") else { return };
    for key in on {
        accessibility.entry(key).or_insert(toml::Value::Boolean(true));
    }
}

/// Deep-merges `over` into `base`: tables merge key by key, everything else replaces.
fn merge(base: &mut toml::Table, over: toml::Table) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(b)), toml::Value::Table(o)) => merge(b, o),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

/// The effective shortcuts of `config`: its `[keymap]` over the default shortcuts.
pub fn load_keymap(config: &Config) -> Keymap {
    Keymap::with_overrides(&config.keymap)
}

/// Moves an older `keymap.toml` (`action = ["Chord", …]`, before the shortcuts moved into
/// `config.toml`) into `config.keymap`: each action keeps its first chord (none for an empty
/// list), unless `[keymap]` already names the action; removed and unknown actions are
/// dropped. The file is renamed to `keymap.toml.migrated`. Returns whether `config` changed
/// (then the caller saves it).
pub fn migrate_keymap_file(paths: &ConfigPaths, config: &mut Config) -> Result<bool, ConfigError> {
    let text = read_optional(&paths.keymap)?;
    if text.trim().is_empty() {
        return Ok(false);
    }
    let old: BTreeMap<String, toml::Value> =
        toml::from_str(&text).map_err(|source| ConfigError::Parse { path: paths.keymap.clone(), source })?;
    let mut changed = false;
    for (name, value) in old {
        if crate::keymap::REMOVED_ACTIONS.contains(&name.as_str()) || name.parse::<crate::Action>().is_err() {
            tracing::warn!("dropping the shortcut of the removed action {name:?} from keymap.toml");
            continue;
        }
        let chord = match &value {
            toml::Value::String(s) => s.clone(),
            toml::Value::Array(list) => list.iter().find_map(toml::Value::as_str).unwrap_or("").to_owned(),
            _ => continue,
        };
        if let std::collections::btree_map::Entry::Vacant(entry) = config.keymap.entry(name) {
            entry.insert(chord);
            changed = true;
        }
    }
    let target = paths.keymap.with_extension("toml.migrated");
    std::fs::rename(&paths.keymap, &target)
        .map_err(|source| ConfigError::Write { path: paths.keymap.clone(), source })?;
    tracing::info!("moved the shortcuts of keymap.toml into config.toml");
    Ok(changed)
}

/// Writes `config.toml` atomically (temp file + rename), creating the directory if needed.
/// Only settings that differ from the defaults are written, so improved defaults in later
/// versions still reach the user.
pub fn save_config(paths: &ConfigPaths, config: &Config) -> Result<(), ConfigError> {
    let text = toml::to_string_pretty(&changed_settings(config)?)?;
    let write_err = |source| ConfigError::Write { path: paths.config.clone(), source };
    std::fs::create_dir_all(&paths.dir).map_err(write_err)?;
    let tmp = paths.config.with_extension("toml.tmp");
    std::fs::write(&tmp, text).map_err(write_err)?;
    std::fs::rename(&tmp, &paths.config).map_err(write_err)
}

/// `ours` with only the keys it changed against `base` applied onto `theirs` (a three-way
/// merge by key; lists and other values are taken whole). If the result is not valid
/// settings, `ours`. Two writers of one `config.toml` (windows, the native apps) use it so that
/// neither undoes the other's changes: `base` is what the writer last loaded or saved, `theirs`
/// what the file holds now.
pub fn merge_edits(base: &Config, ours: &Config, theirs: &Config) -> Config {
    fn table(config: &Config) -> Option<toml::Table> {
        toml::Table::try_from(config).inspect_err(|e| tracing::warn!("settings as TOML failed: {e}")).ok()
    }
    /// The changes from `base` to `ours`: `Some` sets a key, `None` removes it.
    fn diff(
        base: &toml::Table,
        ours: &toml::Table,
        path: &mut Vec<String>,
        out: &mut Vec<(Vec<String>, Option<toml::Value>)>,
    ) {
        for (key, value) in ours {
            path.push(key.clone());
            match (base.get(key), value) {
                (Some(toml::Value::Table(b)), toml::Value::Table(o)) => diff(b, o, path, out),
                (Some(b), o) if b == o => {}
                (_, o) => out.push((path.clone(), Some(o.clone()))),
            }
            path.pop();
        }
        for key in base.keys().filter(|k| !ours.contains_key(*k)) {
            path.push(key.clone());
            out.push((path.clone(), None));
            path.pop();
        }
    }
    fn apply(target: &mut toml::Table, path: &[String], value: Option<toml::Value>) {
        let Some((last, parents)) = path.split_last() else { return };
        let mut at = target;
        for key in parents {
            let entry = at.entry(key.clone()).or_insert_with(|| toml::Value::Table(toml::Table::new()));
            if !entry.is_table() {
                *entry = toml::Value::Table(toml::Table::new());
            }
            let Some(next) = entry.as_table_mut() else { return };
            at = next;
        }
        match value {
            Some(value) => {
                at.insert(last.clone(), value);
            }
            None => {
                at.remove(last);
            }
        }
    }
    let (Some(base), Some(ours_table), Some(mut merged)) = (table(base), table(ours), table(theirs)) else {
        return ours.clone();
    };
    let mut changes = Vec::new();
    diff(&base, &ours_table, &mut Vec::new(), &mut changes);
    for (path, value) in changes {
        apply(&mut merged, &path, value);
    }
    match toml::Value::Table(merged).try_into::<Config>() {
        Ok(config) => config,
        Err(e) => {
            tracing::warn!("merging two writers' settings failed ({e}); the later one wins");
            ours.clone()
        }
    }
}

/// `config` as a TOML table without the values that equal the defaults.
fn changed_settings(config: &Config) -> Result<toml::Table, ConfigError> {
    fn diff(value: &mut toml::Table, default: &toml::Table) {
        value.retain(|key, v| match (v, default.get(key)) {
            (toml::Value::Table(t), Some(toml::Value::Table(d))) => {
                diff(t, d);
                !t.is_empty()
            }
            (v, Some(d)) => v != d,
            (_, None) => true,
        });
    }
    let mut config = config.clone();
    config.network = config.network.without_session_state();
    let mut table = toml::Table::try_from(&config)?;
    diff(&mut table, &toml::Table::try_from(Config::default())?);
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Appearance;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axion-config-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_load_report_names_dropped_and_unknown_keys() {
        let paths = ConfigPaths::in_dir(temp_dir("load-report"));
        std::fs::create_dir_all(&paths.dir).expect("dir");
        std::fs::write(
            &paths.config,
            "[ui]\ntooltip_delay_ms = 3\n[home]\ntop_sites_pages = 2\nshow_clock = false\n[glass]\nnope = 1\n",
        )
        .expect("write");
        let (config, report) = load_config_report(&paths).expect("loads");
        assert!(!config.home.show_clock);
        assert_eq!(report.removed, ["ui.tooltip_delay_ms", "home.top_sites_pages"]);
        assert_eq!(report.ignored, ["glass.nope"]);
        assert_eq!(load_config(&paths).expect("loads"), config);

        std::fs::write(&paths.config, "[tabs]\nnope = 1\n[keymap]\nnew_tab = \"Ctrl+T\"\n[foo]\nbar = 2\n")
            .expect("write");
        match load_config_report(&paths) {
            Err(ConfigError::UnknownKeys { keys, .. }) => assert_eq!(keys, ["foo", "tabs.nope"]),
            other => panic!("expected unknown keys, got {other:?}"),
        }
        assert!(matches!(load_config(&paths), Err(ConfigError::Parse { .. })));
        let _ = std::fs::remove_dir_all(&paths.dir);
    }

    #[test]
    fn hidden_toolbar_buttons_move_into_the_toolbar() {
        let paths = ConfigPaths::in_dir(temp_dir("toolbar-migration"));
        std::fs::create_dir_all(&paths.dir).expect("dir");
        std::fs::write(
            &paths.config,
            "[layout]\nhome_button = false\nhidden_toolbar_buttons = [\"share\"]\n",
        )
        .expect("write");
        let config = load_config(&paths).expect("loads");
        assert!(!config.toolbar.contains(crate::ToolbarItem::Home));
        assert!(!config.toolbar.contains(crate::ToolbarItem::Share));
        assert!(config.toolbar.contains(crate::ToolbarItem::NewTab));
        save_config(&paths, &config).expect("saves");
        let again = load_config(&paths).expect("loads again");
        assert_eq!(again.toolbar, config.toolbar);
        let text = std::fs::read_to_string(&paths.config).expect("read");
        assert!(!text.contains("home_button") && text.contains("[toolbar]"), "{text}");
        let _ = std::fs::remove_dir_all(&paths.dir);
    }

    #[test]
    fn a_custom_toolbar_round_trips() {
        let paths = ConfigPaths::in_dir(temp_dir("toolbar-round-trip"));
        let mut config = Config::default();
        config.toolbar.add(
            crate::ToolbarZone::Right,
            crate::ToolbarEntry::Pill(vec![crate::ToolbarItem::ZoomOut, crate::ToolbarItem::ZoomIn]),
        );
        config.toolbar.remove_item(crate::ToolbarItem::Home);
        save_config(&paths, &config).expect("saves");
        assert_eq!(load_config(&paths).expect("loads").toolbar, config.toolbar);
        save_config(&paths, &Config::default()).expect("saves");
        assert!(!std::fs::read_to_string(&paths.config).expect("read").contains("toolbar"));
        let _ = std::fs::remove_dir_all(&paths.dir);
    }

    #[test]
    fn missing_files_give_defaults() {
        let paths = ConfigPaths::in_dir(temp_dir("missing"));
        assert_eq!(load_config(&paths).unwrap(), Config::default());
        assert_eq!(load_keymap(&load_config(&paths).unwrap()), Keymap::default());
    }

    #[test]
    fn shortcuts_are_saved_in_config_toml() {
        let paths = ConfigPaths::in_dir(temp_dir("keymap-save"));
        let mut config = Config::default();
        config.keymap.insert("new_tab".into(), "Ctrl+Alt+T".into());
        config.keymap.insert("tab_overview".into(), String::new());
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(text.contains("[keymap]") && text.contains("new_tab = \"Ctrl+Alt+T\""), "{text}");
        let loaded = load_config(&paths).unwrap();
        assert_eq!(loaded, config);
        let keymap = load_keymap(&loaded);
        assert_eq!(keymap.action_for(&"Ctrl+Alt+T".parse().unwrap()), Some(crate::Action::NewTab));
        assert!(keymap.chords_for(crate::Action::TabOverview).is_empty());
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn an_old_keymap_toml_moves_into_the_config() {
        let paths = ConfigPaths::in_dir(temp_dir("keymap-migrate"));
        std::fs::create_dir_all(&paths.dir).unwrap();
        std::fs::write(
            &paths.keymap,
            "find = [\"Alt+T\", \"Ctrl+F\"]\ntab_overview = []\nno_longer_there = [\"Ctrl+J\"]\nreload = [\"F5\"]\n",
        )
        .unwrap();
        let mut config = Config::default();
        // An entry already in config.toml wins over the old file.
        config.keymap.insert("reload".into(), "Ctrl+R".into());
        assert!(migrate_keymap_file(&paths, &mut config).unwrap());
        assert_eq!(config.keymap.get("find").map(String::as_str), Some("Alt+T"));
        assert_eq!(config.keymap.get("tab_overview").map(String::as_str), Some(""));
        assert_eq!(config.keymap.get("reload").map(String::as_str), Some("Ctrl+R"));
        assert!(!config.keymap.contains_key("no_longer_there"));
        assert!(!paths.keymap.exists() && paths.keymap.with_extension("toml.migrated").exists());
        // Kept actions stay valid: Alt+T finds, and the default Ctrl+T still opens a tab.
        let keymap = load_keymap(&config);
        assert_eq!(keymap.action_for(&"Alt+T".parse().unwrap()), Some(crate::Action::Find));
        assert_eq!(keymap.action_for(&"Ctrl+T".parse().unwrap()), Some(crate::Action::NewTab));
        // Once moved, nothing happens again.
        assert!(!migrate_keymap_file(&paths, &mut config).unwrap());
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn empty_or_old_homepage_becomes_the_start_page() {
        for old in ["", "https://duckduckgo.com/"] {
            let paths = ConfigPaths::in_dir(temp_dir("homepage"));
            std::fs::create_dir_all(&paths.dir).unwrap();
            std::fs::write(&paths.config, format!("[general]\nhomepage = \"{old}\"\n")).unwrap();
            assert_eq!(load_config(&paths).unwrap().general.homepage, crate::START_PAGE_URL);
            std::fs::remove_dir_all(&paths.dir).unwrap();
        }
    }

    fn load_appearance(name: &str, appearance: &str) -> Appearance {
        let paths = ConfigPaths::in_dir(temp_dir(name));
        std::fs::create_dir_all(&paths.dir).unwrap();
        std::fs::write(&paths.config, format!("[appearance]\n{appearance}")).unwrap();
        let loaded = load_config(&paths).unwrap().appearance;
        std::fs::remove_dir_all(&paths.dir).unwrap();
        loaded
    }

    #[test]
    fn old_icon_stroke_keys_load_and_migrate() {
        use crate::ChromeIconWeight::{Bold, Regular};
        // The old defaults keep the new defaults (regular light, bold dark).
        let a = load_appearance("stroke-default", "icon_stroke_light = 1.2\nicon_stroke_dark = 1.0\n");
        assert_eq!((a.icon_weight_light, a.icon_weight_dark), (Regular, Bold));
        // The old Bold preset (1.4 / 1.15) and Regular preset (1.0 / 1.0).
        let a = load_appearance("stroke-bold", "icon_stroke_light = 1.4\nicon_stroke_dark = 1.4\n");
        assert_eq!((a.icon_weight_light, a.icon_weight_dark), (Bold, Bold));
        let a = load_appearance("stroke-regular", "icon_stroke_light = 1.0\nicon_stroke_dark = 0.8\n");
        assert_eq!((a.icon_weight_light, a.icon_weight_dark), (Regular, Regular));
        // New keys win over old ones, and the old ones are never written back.
        let a = load_appearance("stroke-new", "icon_stroke_light = 1.4\nicon_weight_light = \"regular\"\n");
        assert_eq!(a.icon_weight_light, Regular);
        let text = toml::to_string(&a).unwrap();
        assert!(!text.contains("icon_stroke") && text.contains("icon_weight_light"), "{text}");
    }

    #[test]
    fn save_then_load() {
        let paths = ConfigPaths::in_dir(temp_dir("save"));
        let mut config = Config::default();
        config.layout.sidebar_width = 280.0;
        save_config(&paths, &config).unwrap();
        assert_eq!(load_config(&paths).unwrap(), config);
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn the_playlist_volume_is_saved_and_loaded() {
        let paths = ConfigPaths::in_dir(temp_dir("playlist-volume"));
        let mut config = Config::default();
        assert_eq!(config.playlist.volume, 1.0);
        assert!(!config.playlist.muted);
        config.playlist.volume = 0.3;
        config.playlist.muted = true;
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(text.contains("volume") && text.contains("muted"), "{text}");
        let loaded = load_config(&paths).unwrap();
        assert!((loaded.playlist.volume - 0.3).abs() < 1e-6 && loaded.playlist.muted);
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    fn with_connection(config: &mut Config) {
        config.network.connections.push(axion_net_types::Connection {
            id: "c-1".into(),
            name: "VPN".into(),
            kind: axion_net_types::ConnectionKind::Tor(Default::default()),
        });
        config.network.session_route = Some(axion_net_types::Target::Connection("c-1".into()));
    }

    #[test]
    fn network_sections_keep_their_toml_format() {
        let text = r#"
[network]
default_connection = "c-1"
private_connection = "c-2"
kill_switch = false

[[network.connections]]
id = "c-1"
name = "Proxy"
type = "proxy"
scheme = "socks5"
host = "p.example"
port = 1080

[[network.connections]]
id = "c-2"
name = "Tor"
type = "tor"
exit_country = "de"

[[network.site_rules]]
host = "example.org"
connection = "direct"
"#;
        let paths = ConfigPaths::in_dir(temp_dir("network-format"));
        std::fs::create_dir_all(&paths.dir).unwrap();
        std::fs::write(&paths.config, text).unwrap();
        let loaded = load_config(&paths).unwrap();
        assert_eq!(loaded.network.connections.len(), 2);
        assert_eq!(loaded.network.site_rules.len(), 1);
        assert!(!loaded.network.kill_switch);
        assert_eq!(
            loaded.network.private_connection,
            Some(axion_net_types::Target::Connection("c-2".into()))
        );
        save_config(&paths, &loaded).unwrap();
        assert_eq!(load_config(&paths).unwrap().network, loaded.network);
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn the_session_route_is_not_saved_unless_persist_is_on() {
        let paths = ConfigPaths::in_dir(temp_dir("session-route"));
        let mut config = Config::default();
        with_connection(&mut config);
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(!text.contains("session_route"), "{text}");
        assert_eq!(load_config(&paths).unwrap().network.session_route, None);

        config.network.session_route_persist = true;
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(
            text.contains("session_route_persist = true") && text.contains("session_route = \"c-1\""),
            "{text}"
        );
        let loaded = load_config(&paths).unwrap();
        assert_eq!(loaded.network.session_route, Some(axion_net_types::Target::Connection("c-1".into())));
        assert!(loaded.network.session_target().is_some());

        // A hand-edited route is ignored while persistence is off.
        std::fs::write(
            &paths.config,
            text.replace("session_route_persist = true", "session_route_persist = false"),
        )
        .unwrap();
        assert_eq!(load_config(&paths).unwrap().network.session_route, None);
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn a_session_route_to_a_removed_connection_is_ignored() {
        let mut config = Config::default();
        with_connection(&mut config);
        assert!(config.network.session_target().is_some());
        config.network.connections.clear();
        assert_eq!(config.network.session_target(), None);
        assert_eq!(config.network.effective_routing(), config.network.routing());
    }

    #[test]
    fn a_file_with_removed_sections_and_keys_still_loads() {
        let paths = ConfigPaths::in_dir(temp_dir("removed-keys"));
        std::fs::create_dir_all(&paths.dir).unwrap();
        std::fs::write(
            &paths.config,
            "[glass]\nstyle = \"liquid\"\nreduce_motion = true\n[glass.material]\nfrost = 1.0\n\
             [motion]\nspeed = 2.0\n[motion.snappy]\nresponse = 0.5\ndamping = 0.8\n\
             [layout]\nsidebar_slide_lead = 0.1\n[tabs]\nclose_animation = false\n\
             [media]\nnow_playing_marquee = true\n[appearance]\naccent_tint = 0.1\n\
             [home]\nglass_ground = false\nlive_wallpapers_ignore_reduce_motion = true\n\
             [controls.hover_shine]\nflat_opacity = 0.2\nflat_reach = 1.0\nopacity = 0.3\n",
        )
        .unwrap();
        let config = load_config(&paths).unwrap();
        assert!(!config.home.neutral_ground, "the renamed key keeps its value");
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(!text.contains("[glass") && !text.contains("[motion"), "{text}");
        assert!(config.preferences.accessibility.reduce_motion, "the old switch moved");
        assert_eq!(config.glass, crate::Glass::default());
        assert_eq!(config.motion, crate::Motion::default());
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn a_file_with_the_removed_bookmarks_bar_key_still_loads() {
        let paths = ConfigPaths::in_dir(temp_dir("bookmarks-bar"));
        std::fs::create_dir_all(&paths.dir).unwrap();
        std::fs::write(&paths.config, "[layout]\nbookmarks_bar = \"home\"\ntab_bar = \"compact\"\n").unwrap();
        let config = load_config(&paths).unwrap();
        assert_eq!(config.layout.tab_bar, crate::TabBarStyle::Compact);
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(!text.contains("bookmarks_bar"), "{text}");
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn a_file_with_the_removed_tab_drag_out_keys_still_loads() {
        let paths = ConfigPaths::in_dir(temp_dir("tab-drag-out"));
        std::fs::create_dir_all(&paths.dir).unwrap();
        std::fs::write(
            &paths.config,
            "[tabs]\ndrag_tear_window = false\ndrag_out_links = true\ndrag_out_new_window = false\n\
             tear_off_distance = 30.0\ndrop_on_other_windows = false\nmerge_hover_ms = 10\n\
             drag_out_image = false\ndrag_threshold = 9.0\n",
        )
        .unwrap();
        let config = load_config(&paths).unwrap();
        assert_eq!(config.tabs.drag_threshold, 9.0, "the other keys still count");
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(!text.contains("tear") && !text.contains("merge_hover"), "{text}");
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn a_file_with_the_removed_window_process_keys_still_loads() {
        let paths = ConfigPaths::in_dir(temp_dir("window-process"));
        std::fs::create_dir_all(&paths.dir).unwrap();
        std::fs::write(
            &paths.config,
            "[general]\nwindow_cookie_sync = false\nwindow_cookie_wait_ms = 10\n\
             [window]\nin_process = false\nrestore_windows = false\n\
             [tabs]\ndrag_handoff = false\nnew_window_reveal_settle_ms = 5\nnew_window_offset = 12.0\n",
        )
        .unwrap();
        let config = load_config(&paths).unwrap();
        assert!(!config.window.restore_windows, "the other keys still count");
        assert_eq!(config.tabs.new_window_offset, 12.0);
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(
            !text.contains("in_process") && !text.contains("handoff") && !text.contains("cookie_sync"),
            "{text}"
        );
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn new_tokens_save_and_load_and_unknown_ones_are_ignored() {
        let paths = ConfigPaths::in_dir(temp_dir("tokens"));
        let mut config = Config::default();
        config.glass.style = crate::GlassStyle::Flat;
        config.glass.amount = 1.0;
        config.motion.press.bounce = 0.1;
        config.theme.dark.hues.blue = crate::Color::rgb(0x123456);
        config.controls.menu.row_height = 26.0;
        save_config(&paths, &config).unwrap();
        assert_eq!(load_config(&paths).unwrap(), config);
        std::fs::write(
            &paths.config,
            "[glass]\nrefraction = 2.0\nblur = 3\ndispersion_old = 1\nmerge_distance = 4\n\
             bridge_fillet = 4\namount = 0.25\n[controls.menu]\nnot_a_token = 1\n\
             [theme.dark]\nnot_a_colour = \"#000000\"\n",
        )
        .unwrap();
        let loaded = load_config(&paths).unwrap();
        assert_eq!(loaded.glass.amount, 0.25);
        assert_eq!(loaded.theme, Config::default().theme);
        assert_eq!(loaded.controls, Config::default().controls);
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn saves_only_changes() {
        let paths = ConfigPaths::in_dir(temp_dir("diff"));
        let mut config = Config::default();
        config.appearance.accent = crate::Color::rgb(0xE2457A);
        config.appearance.text_scale = 1.25;
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(text.contains("accent") && text.contains("text_scale"), "{text}");
        assert!(!text.contains("homepage") && !text.contains("font_family"), "{text}");
        assert_eq!(load_config(&paths).unwrap(), config);
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn the_default_repository_is_never_stored() {
        use crate::DEFAULT_REPOSITORY;
        let paths = ConfigPaths::in_dir(temp_dir("repository"));
        let mut config = Config::default();
        assert_eq!(config.updates.effective_repository(), DEFAULT_REPOSITORY);
        assert_eq!(config.updates.repository_field_text(), "");

        config.updates.set_repository("  me/fork ");
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(text.contains("repository = \"me/fork\""), "{text}");
        let loaded = load_config(&paths).unwrap();
        assert_eq!(loaded.updates.effective_repository(), "me/fork");
        assert_eq!(loaded.updates.repository_field_text(), "me/fork");

        // Clearing returns to the default and stores nothing.
        config.updates.set_repository("   ");
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap_or_default();
        assert!(!text.contains("repository"), "{text}");
        assert_eq!(load_config(&paths).unwrap().updates.effective_repository(), DEFAULT_REPOSITORY);

        // Typing the default itself is the same as clearing.
        config.updates.set_repository(DEFAULT_REPOSITORY);
        assert_eq!(config.updates.repository, "");
        // A config that still carries the default explicitly reads as "default" too.
        config.updates.repository = DEFAULT_REPOSITORY.into();
        assert_eq!(config.updates.repository_field_text(), "");
        // The default can be replaced for a build without one.
        let mut other = Config::default();
        assert_eq!(other.updates.effective_repository_or(""), "");
        assert!(!other.updates.has_source_or(""));
        other.updates.manifest_url = "https://example.org/latest.json".into();
        assert!(other.updates.has_source_or(""));
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn parse_errors_name_the_file() {
        let paths = ConfigPaths::in_dir(temp_dir("bad"));
        std::fs::create_dir_all(&paths.dir).unwrap();
        std::fs::write(&paths.config, "[layout]\nmargin = \"wide\"").unwrap();
        let err = load_config(&paths).unwrap_err().to_string();
        assert!(err.contains("config.toml"), "{err}");
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }
}

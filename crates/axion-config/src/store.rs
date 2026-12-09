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
/// sections (even one key of `[glass.material]`) keep every other default.
pub fn load_config(paths: &ConfigPaths) -> Result<Config, ConfigError> {
    let text = read_optional(&paths.config)?;
    let parse_err = |source| ConfigError::Parse { path: paths.config.clone(), source };
    let user: toml::Table = toml::from_str(&text).map_err(parse_err)?;
    let has_weight_keys = user
        .get("appearance")
        .and_then(toml::Value::as_table)
        .is_some_and(|a| a.contains_key("icon_weight_light") || a.contains_key("icon_weight_dark"));
    let mut user = user;
    migrate_legacy_glass(&mut user);
    let mut merged = toml::Table::try_from(Config::default())?;
    merge(&mut merged, user);
    // Round-trip through text so errors (wrong types, unknown keys) carry the file's name.
    let mut config: Config = toml::from_str(&toml::to_string(&merged)?).map_err(parse_err)?;
    config.general.upgrade_homepage();
    config.appearance.migrate_legacy(has_weight_keys);
    config.network = config.network.without_session_state();
    Ok(config)
}

/// `[glass]` keys of the old home-made glass engine. The glass is now the kit's material
/// (`[glass.material]`, `glass.transparency`), so these have no meaning any more: a file that
/// still has them keeps loading and the keys are dropped (the next save no longer writes them).
const REMOVED_GLASS_KEYS: &[&str] = &[
    "light",
    "dark",
    "bezel_width",
    "merge_distance",
    "drag_resistance",
    "button_opacity",
    "button_tinted_opacity",
    "tinted_rim",
    "adaptive_opacity",
    "transparent_opacity",
    "transparent_blur",
    "transparent_refraction",
    "transparent_rim",
    "hairline_light",
    "hairline_dark",
    "shadow_dy",
    // Glass never stretches, squashes or skews under a drag any more.
    "squash",
    "drag_stretch_max",
    "drag_range_min",
    "rubber_band_c",
];

/// `[motion]` keys of the old drip (a spring and an overshoot clamp per edge, a neck lead): the
/// launched springs `motion.emerge` / `motion.recede` replace them.
const REMOVED_MOTION_KEYS: &[&str] = &[
    "liquid_open",
    "liquid_close",
    "liquid_small",
    "liquid_small_close",
    "liquid_neck_lead",
    "max_overshoot_px",
];

/// `[motion.feel]` keys nothing read any more.
const REMOVED_FEEL_KEYS: &[&str] = &[
    "menu_open_ms",
    "menu_close_ms",
    "morph_open_ms",
    "morph_close_ms",
    "sheet_up_ms",
    "sheet_down_ms",
    "press_in_ms",
    "press_out_ms",
    "lens_in_ms",
    "lens_out_ms",
    // The knob's lens is the kit's now (`Scene::pointer_down` / `pointer_up`: LIFT, KNOB_SETTLE).
    "lens_form",
    "lens_settle",
    // A dragged glass no longer stretches, so nothing settles on the jelly spring.
    "jelly",
];

/// Drops the removed glass keys; `tint_amount` (the old Transparent <-> Tinted slider) becomes
/// `transparency`, which is the same control on iOS 27's scale.
fn migrate_legacy_glass(user: &mut toml::Table) {
    if let Some(motion) = user.get_mut("motion").and_then(toml::Value::as_table_mut) {
        for key in REMOVED_MOTION_KEYS {
            motion.remove(*key);
        }
        if let Some(feel) = motion.get_mut("feel").and_then(toml::Value::as_table_mut) {
            for key in REMOVED_FEEL_KEYS {
                feel.remove(*key);
            }
        }
    }
    let Some(glass) = user.get_mut("glass").and_then(toml::Value::as_table_mut) else { return };
    if let Some(amount) = glass.remove("tint_amount") {
        glass.entry("transparency").or_insert(amount);
    }
    for key in REMOVED_GLASS_KEYS {
        glass.remove(*key);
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

/// Loads `keymap.toml` merged over the default shortcuts.
pub fn load_keymap(paths: &ConfigPaths) -> Result<Keymap, ConfigError> {
    let text = read_optional(&paths.keymap)?;
    let overrides: BTreeMap<String, Vec<String>> =
        toml::from_str(&text).map_err(|source| ConfigError::Parse { path: paths.keymap.clone(), source })?;
    Keymap::with_overrides(&overrides)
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
    fn missing_files_give_defaults() {
        let paths = ConfigPaths::in_dir(temp_dir("missing"));
        assert_eq!(load_config(&paths).unwrap(), Config::default());
        assert_eq!(load_keymap(&paths).unwrap(), Keymap::default());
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
        config.network.connections.push(axion_net::Connection {
            id: "c-1".into(),
            name: "VPN".into(),
            kind: axion_net::ConnectionKind::Tor(Default::default()),
        });
        config.network.session_route = Some(axion_net::Target::Connection("c-1".into()));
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
        assert_eq!(loaded.network.session_route, Some(axion_net::Target::Connection("c-1".into())));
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
    fn a_file_with_the_old_glass_keys_still_loads() {
        let paths = ConfigPaths::in_dir(temp_dir("legacy-glass"));
        std::fs::create_dir_all(&paths.dir).unwrap();
        std::fs::write(
            &paths.config,
            "[glass]\nsquash = 0.0\ndrag_stretch_max = 0.2\nrubber_band_c = 0.5\nbezel_width = 22.0\ntint_amount = 0.3\nshadow_dy = 6.0\n\
             [glass.light]\nrefraction = 0.5\n[glass.dark.blur]\nthin = 20.0\n",
        )
        .unwrap();
        let config = load_config(&paths).unwrap();
        assert_eq!(config.glass.transparency, 0.3);
        assert_eq!(config.glass.transparency, 0.3, "the old slider is the new one");
        assert_eq!(config.glass.material, crate::GlassMaterial::default());
        std::fs::remove_dir_all(&paths.dir).unwrap();
    }

    #[test]
    fn saves_only_changes() {
        let paths = ConfigPaths::in_dir(temp_dir("diff"));
        let mut config = Config::default();
        config.appearance.accent = crate::Color::rgb(0xE2457A);
        config.glass.material.dispersion = 0.3;
        save_config(&paths, &config).unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(text.contains("accent") && text.contains("dispersion"), "{text}");
        assert!(!text.contains("homepage") && !text.contains("refraction"), "{text}");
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

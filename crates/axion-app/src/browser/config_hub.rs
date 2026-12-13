//! The account's settings as the process holds them, and how they reach its windows.
//!
//! Each window keeps its own copy (`Browser::config`): it reads it everywhere and changes it
//! in place (Settings, the start page, the toolbar editor ...), then marks it dirty
//! (`config_dirty_since`). The [`ConfigHub`] is the single writer of `config.toml`:
//!
//! - a window's dirty copy is published to the hub when it is saved ([`ConfigHub::publish`]),
//!   which bumps the hub's generation, and written once ([`ConfigHub::save`]);
//! - the file watcher is polled once per loop iteration by the process work
//!   ([`ConfigHub::poll`]): a hand edit of `config.toml` is loaded (unless a window has unsaved
//!   changes, which win), an old `keymap.toml` is moved in, and the generation goes up;
//! - every window compares the generation with the one it last applied and applies what changed
//!   ([`ConfigHub::changes_since`]), through the same path a reload always used. A change made
//!   in one window therefore reaches the others at their next frame; the window that made it
//!   has applied it already.
//! - windows' edits are merged by key: a window publishes its copy together with the settings
//!   it started from (its base), and only the keys it changed against that base go onto the
//!   process's settings ([`merge_edits`]); a window with unsaved edits that sees another
//!   window's change rebases its edits onto it the same way. Two windows editing different
//!   keys at once keep both changes; the same key edited in both: the later save wins.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use axion_config::{Config, ConfigError, ConfigPaths, ConfigWatcher};

use super::migrate_keymap;
use super::shared::Handle;

/// What the newest change of the process's settings was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// A window changed its settings (Settings, the start page ...).
    Edited,
    /// `config.toml` was edited outside Axion and loaded again.
    Reloaded,
    /// Shortcuts of an old `keymap.toml` were moved into the settings.
    Keymap,
}

struct State {
    config: Config,
    generation: u64,
    /// The newest change, and the newest full change (`Edited`/`Reloaded`) by generation: a
    /// window behind by more than one change applies the full one.
    change: Change,
    full_generation: u64,
    /// What we last wrote to config.toml, so the file watcher can ignore our own writes.
    last_saved: Option<String>,
}

pub(crate) struct ConfigHub {
    paths: Handle<ConfigPaths>,
    watcher: Option<ConfigWatcher>,
    state: RefCell<State>,
    /// The process changed the settings itself (a migration at the start) and has not written
    /// them yet, since this time.
    dirty_since: Cell<Option<Instant>>,
}

impl ConfigHub {
    pub(crate) fn new(paths: Handle<ConfigPaths>, config: Config, watcher: Option<ConfigWatcher>) -> Self {
        Self {
            paths,
            watcher,
            state: RefCell::new(State {
                config,
                generation: 0,
                change: Change::Edited,
                full_generation: 0,
                last_saved: None,
            }),
            dirty_since: Cell::new(None),
        }
    }

    /// The process changed its settings itself: they are written a moment later
    /// ([`ConfigHub::save_if_due`]).
    pub(crate) fn mark_dirty(&self) {
        if self.dirty_since.get().is_none() {
            self.dirty_since.set(Some(Instant::now()));
        }
    }

    /// Writes the process's own unsaved changes once they are `delay` old (`ZERO`: now, if any).
    pub(crate) fn save_if_due(&self, delay: Duration) {
        if self.dirty_since.get().is_some_and(|t| t.elapsed() >= delay) {
            self.dirty_since.set(None);
            if let Err(e) = self.save(true) {
                tracing::error!("saving settings failed: {e}");
            }
        }
    }

    /// Whether the process has unsaved changes of its own.
    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty_since.get().is_some()
    }

    pub(crate) fn paths(&self) -> &Handle<ConfigPaths> {
        &self.paths
    }

    /// The process's settings now (a new window starts with a copy).
    pub(crate) fn config(&self) -> Config {
        self.state.borrow().config.clone()
    }

    pub(crate) fn generation(&self) -> u64 {
        self.state.borrow().generation
    }

    /// A window's settings changed: `config` is its copy, `base` the process's settings its
    /// edits started from. The keys it changed go onto the process's settings (the others
    /// keep what other windows saved meanwhile). Returns the new generation and the process's
    /// settings now (the window applies them if they differ from its copy).
    pub(crate) fn publish(&self, config: &Config, base: &Config) -> (u64, Config) {
        let mut state = self.state.borrow_mut();
        let merged =
            if state.config == *base { config.clone() } else { merge_edits(base, config, &state.config) };
        state.config = merged.clone();
        state.generation += 1;
        state.change = Change::Edited;
        state.full_generation = state.generation;
        (state.generation, merged)
    }

    /// Writes the process's settings to `config.toml` now; `remember`: the watcher is told to
    /// ignore this write (not needed once quitting).
    pub(crate) fn save(&self, remember: bool) -> Result<(), ConfigError> {
        // (Everything the process holds is written: nothing of its own is pending after this.)
        self.dirty_since.set(None);
        let mut state = self.state.borrow_mut();
        axion_config::save_config(&self.paths, &state.config)?;
        if remember {
            state.last_saved = std::fs::read_to_string(&self.paths.config).ok();
        }
        Ok(())
    }

    /// Takes what the watcher saw: a `config.toml` edited outside Axion is loaded, unless a
    /// window has unsaved changes (`pending_edits`; they are written soon and win); an old
    /// `keymap.toml` put back into the folder moves into the settings. Call once per loop
    /// iteration.
    pub(crate) fn poll(&self, pending_edits: bool) {
        let Some(watcher) = &self.watcher else { return };
        let changed = watcher.poll();
        let mut state = self.state.borrow_mut();
        // Only read the file when it changed: this runs on every loop iteration.
        let own_write = changed.config
            && state.last_saved.is_some()
            && std::fs::read_to_string(&self.paths.config).ok() == state.last_saved;
        if changed.config && !own_write && !pending_edits && !self.is_dirty() {
            match axion_config::load_config(&self.paths) {
                Ok(config) => {
                    tracing::info!("settings reloaded");
                    state.config = config;
                    state.generation += 1;
                    state.change = Change::Reloaded;
                    state.full_generation = state.generation;
                }
                Err(e) => tracing::error!("{e}; keeping the previous settings"),
            }
        }
        if changed.keymap && self.paths.keymap.exists() {
            migrate_keymap(&self.paths, &mut state.config);
            state.generation += 1;
            state.change = Change::Keymap;
        }
    }

    /// The process's settings and what changed, if they changed since generation `seen`.
    /// A window that missed a full change gets `Reloaded` (it applies everything).
    pub(crate) fn changes_since(&self, seen: u64) -> Option<(u64, Config, Change)> {
        let state = self.state.borrow();
        if state.generation == seen {
            return None;
        }
        let change = if state.full_generation > seen && state.change == Change::Keymap {
            Change::Reloaded
        } else {
            state.change
        };
        Some((state.generation, state.config.clone(), change))
    }
}

/// `ours` with only the keys it changed against `base` applied onto `theirs` (a three-way
/// merge by key; lists and other values are taken whole). If the result is not valid
/// settings, `ours` (as before the merge existed).
pub(crate) fn merge_edits(base: &Config, ours: &Config, theirs: &Config) -> Config {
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
            tracing::warn!("merging the settings of two windows failed ({e}); the later window's win");
            ours.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub() -> (tempfile::TempDir, ConfigHub) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Handle::new(ConfigPaths::in_dir(dir.path().to_path_buf()));
        (dir, ConfigHub::new(paths, Config::default(), None))
    }

    #[test]
    fn a_published_change_reaches_the_other_windows_once() {
        let (_dir, hub) = hub();
        let window_b = hub.generation();
        let base = hub.config();
        let mut config = base.clone();
        config.general.homepage = "https://example.org/".into();
        let (window_a, _) = hub.publish(&config, &base);
        // Window A applied its own change; B sees it once.
        assert!(hub.changes_since(window_a).is_none());
        let (generation, seen, change) = hub.changes_since(window_b).unwrap();
        assert_eq!(seen.general.homepage, "https://example.org/");
        assert_eq!(change, Change::Edited);
        assert!(hub.changes_since(generation).is_none());
    }

    #[test]
    fn two_windows_editing_at_once_keep_both_changes() {
        let (_dir, hub) = hub();
        // Both windows start from the same settings and change different keys.
        let base = hub.config();
        let mut a = base.clone();
        a.tabs.open_links_in_background = !base.tabs.open_links_in_background;
        let mut b = base.clone();
        b.general.homepage = "https://b.example/".into();
        b.keymap.insert("new_tab".into(), "Ctrl+Alt+T".into());
        let (_, after_a) = hub.publish(&a, &base);
        assert_eq!(after_a, a);
        // B saves later: A's change is not undone.
        let (_, after_b) = hub.publish(&b, &base);
        assert_eq!(after_b.tabs.open_links_in_background, a.tabs.open_links_in_background);
        assert_eq!(after_b.general.homepage, "https://b.example/");
        assert!(after_b.keymap.contains_key("new_tab"));
        assert_eq!(hub.config(), after_b);
    }

    #[test]
    fn a_removed_key_and_the_same_key_merge_as_expected() {
        let mut base = Config::default();
        base.keymap.insert("new_tab".into(), "Ctrl+Alt+T".into());
        // Ours removed the shortcut and set the homepage; theirs set the homepage too.
        let mut ours = base.clone();
        ours.keymap.clear();
        ours.general.homepage = "https://ours.example/".into();
        let mut theirs = base.clone();
        theirs.general.homepage = "https://theirs.example/".into();
        theirs.tabs.open_links_in_background = !base.tabs.open_links_in_background;
        let merged = merge_edits(&base, &ours, &theirs);
        assert!(merged.keymap.is_empty(), "our removal goes through");
        assert_eq!(merged.general.homepage, "https://ours.example/", "the same key: ours (the later save)");
        assert_eq!(
            merged.tabs.open_links_in_background, theirs.tabs.open_links_in_background,
            "theirs stays"
        );
        // Nothing changed on our side: theirs as it is.
        assert_eq!(merge_edits(&base, &base, &theirs), theirs);
    }

    #[test]
    fn the_process_writes_its_own_changes_when_due() {
        let (_dir, hub) = hub();
        hub.mark_dirty();
        assert!(hub.is_dirty());
        hub.save_if_due(Duration::from_secs(3600));
        assert!(hub.is_dirty(), "not due yet");
        hub.save_if_due(Duration::ZERO);
        assert!(!hub.is_dirty());
        assert!(hub.paths().config.exists());
    }

    #[test]
    fn saving_writes_the_published_settings() {
        let (_dir, hub) = hub();
        let base = hub.config();
        let mut config = base.clone();
        config.general.homepage = "https://example.net/".into();
        hub.publish(&config, &base);
        hub.save(true).unwrap();
        let loaded = axion_config::load_config(hub.paths()).unwrap();
        assert_eq!(loaded.general.homepage, "https://example.net/");
    }
}

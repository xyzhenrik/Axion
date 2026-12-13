//! The browser's side of spell checking: which dictionaries Chromium may use, getting a
//! dictionary on request (copy from an installed Chromium or Chrome, or download it when the
//! user clicked Download), the custom words, and what the spelling rows of a text field's
//! context menu do. The pure parts are in `crate::spellcheck` and `crate::page_menu`.

use std::collections::HashMap;
use std::sync::mpsc;

use super::*;
use crate::page_menu::{PageCommand, SpellLanguage, SpellMenu};
use crate::settings::{DICTIONARIES, spell_dictionaries};
use crate::spellcheck::{self, DictRow, DictState};

/// A finished copy or download: the dictionary and where it came from, or why not.
type JobDone = (String, Result<String, String>);

/// A field of [`site_settings::SitePrefs`]: what the spelling parts know.
#[derive(Default)]
pub(super) struct SpellState {
    /// The dictionaries in the profile (`None`: not looked at yet).
    installed: Option<Vec<String>>,
    /// Copies and downloads: running (`None`) or failed (why), by dictionary.
    jobs: HashMap<String, Option<String>>,
    channel: Option<(mpsc::Sender<JobDone>, mpsc::Receiver<JobDone>)>,
    /// Words for this run only (added in a private tab, or ignored).
    session_words: Vec<String>,
}

impl Browser {
    /// The folder Chromium keeps this window's dictionaries in.
    fn spell_profile(&self) -> PathBuf {
        self.window_profile.clone().unwrap_or_else(|| self.profile_dir.clone())
    }

    /// The dictionaries Chromium may be given: wanted and installed (never a missing one:
    /// Chromium would download it by itself).
    pub(super) fn usable_dictionaries(&mut self) -> Vec<String> {
        let wanted = spell_dictionaries(&self.config.preferences.languages, axion_i18n::language().tag());
        let installed = self.installed_dictionaries();
        spellcheck::usable(&wanted, &installed)
    }

    fn installed_dictionaries(&mut self) -> Vec<String> {
        if self.site_prefs.spell.installed.is_none() {
            let profile = self.spell_profile();
            if let Some(main) = self.window_profile.as_ref().map(|_| self.profile_dir.clone()) {
                spellcheck::share_with_window(&main, &profile);
            }
            self.site_prefs.spell.installed = Some(spellcheck::installed(&profile));
        }
        self.site_prefs.spell.installed.clone().unwrap_or_default()
    }

    /// The preferences Chromium is given: with only the dictionaries that are there.
    pub(super) fn spell_filter(&mut self, prefs: &mut [(String, String)]) {
        let usable = self.usable_dictionaries();
        for (name, json) in prefs.iter_mut() {
            if name == "spellcheck.dictionaries" {
                *json = serde_json::Value::from(usable.clone()).to_string();
            }
        }
    }

    /// The rows of Settings' dictionary list.
    pub(super) fn publish_dictionary_rows(&mut self) {
        let installed = self.installed_dictionaries();
        let rows: Vec<DictRow> = DICTIONARIES
            .iter()
            .map(|(code, _)| DictRow {
                code: (*code).to_owned(),
                state: match self.site_prefs.spell.jobs.get(*code) {
                    Some(None) => DictState::Working,
                    Some(Some(why)) => DictState::Failed(why.clone()),
                    None if installed.iter().any(|i| i == code) => DictState::Installed,
                    None => DictState::Missing,
                },
            })
            .collect();
        self.settings.set_dictionaries(rows);
        self.refresh_settings();
    }

    /// The user asked for a dictionary (Download or Install in Settings): a Chromium or Chrome
    /// on this computer is asked first, then (if `spellcheck.download_dictionaries` allows) the
    /// dictionary host. This is the only place anything is fetched.
    pub(super) fn get_dictionary(&mut self, code: &str) {
        if self.site_prefs.spell.jobs.get(code).is_some_and(Option::is_none)
            || self.installed_dictionaries().iter().any(|i| i == code)
        {
            return;
        }
        let (tx, _) = self.site_prefs.spell.channel.get_or_insert_with(mpsc::channel);
        let tx = tx.clone();
        let (code, config, profile) = (code.to_owned(), self.config.spellcheck.clone(), self.spell_profile());
        self.site_prefs.spell.jobs.insert(code.clone(), None);
        std::thread::spawn(move || {
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
            let result = match spellcheck::import_local(&home, &config.local_sources, &code, &profile) {
                Ok(from) => Ok(from),
                Err(_) => spellcheck::download(&config, &code, &profile)
                    .map(|()| config.dictionary_url.clone())
                    .map_err(|e| e.to_string()),
            };
            let _ = tx.send((code, result));
        });
        self.publish_dictionary_rows();
    }

    /// A copy or download finished: Chromium gets the language now.
    pub(super) fn spell_pump(&mut self) {
        let done: Vec<_> =
            self.site_prefs.spell.channel.as_ref().map(|(_, rx)| rx.try_iter().collect()).unwrap_or_default();
        if done.is_empty() {
            return;
        }
        for (code, result) in done {
            match result {
                Ok(from) => {
                    tracing::info!(%code, %from, "dictionary installed");
                    self.site_prefs.spell.jobs.remove(&code);
                }
                Err(why) => {
                    tracing::warn!(%code, %why, "dictionary not installed");
                    self.site_prefs.spell.jobs.insert(code, Some(why));
                }
            }
        }
        self.site_prefs.spell.installed = None;
        // The preferences are made again, now with the new file.
        self.site_prefs.forget_applied();
        self.publish_dictionary_rows();
    }

    /// The Languages submenu: the installed dictionaries, checked when in use.
    fn spell_languages(&mut self) -> Vec<SpellLanguage> {
        let wanted = spell_dictionaries(&self.config.preferences.languages, axion_i18n::language().tag());
        self.installed_dictionaries()
            .into_iter()
            .map(|code| {
                let label = DICTIONARIES
                    .iter()
                    .find(|(c, _)| *c == code)
                    .map_or(code.clone(), |(_, l)| (*l).to_owned());
                SpellLanguage { checked: wanted.contains(&code), label, code }
            })
            .collect()
    }

    /// What the text field's menu shows of the spell checker.
    pub(super) fn spell_menu(&mut self, _private_tab: bool) -> SpellMenu {
        SpellMenu {
            shown: true,
            enabled: self.config.preferences.languages.spellcheck,
            max_suggestions: self.config.spellcheck.max_suggestions as usize,
            languages: self.spell_languages(),
        }
    }

    /// A word the user added: kept in the settings (a normal tab), or for this run only.
    fn add_custom_word(&mut self, word: &str, private: bool) {
        let word = word.trim().to_owned();
        if !spellcheck::valid_word(&word) {
            return;
        }
        self.engine.add_dictionary_word(&word);
        if private {
            self.site_prefs.spell.session_words.push(word);
            return;
        }
        let langs = &mut self.config.preferences.languages;
        if !langs.custom_words.contains(&word) && langs.custom_words.len() < langs.max_custom_words as usize {
            langs.custom_words.push(word);
            self.config_dirty_since.get_or_insert(Instant::now());
            self.settings.invalidate();
        }
    }

    /// A row of the spelling part of a text field's menu.
    pub(super) fn spell_command(
        &mut self,
        view: ViewId,
        command: PageCommand,
        word: &str,
        suggestions: &[String],
    ) {
        let private = find_tab(&self.tabs, &self.parked, view).is_some_and(|t| t.private);
        match command {
            PageCommand::SpellSuggestion(i) => {
                if let Some(suggestion) = suggestions.get(i) {
                    self.engine.replace_misspelling(view, suggestion);
                }
            }
            PageCommand::SpellAdd => self.add_custom_word(word, private),
            // Chromium has no "ignore": the word goes in for this run, and Axion writes the
            // custom dictionary file again from its own list at the next start.
            PageCommand::SpellIgnore => {
                if spellcheck::valid_word(word.trim()) {
                    self.engine.add_dictionary_word(word.trim());
                    self.site_prefs.spell.session_words.push(word.trim().to_owned());
                }
            }
            PageCommand::SpellToggle => {
                let langs = &mut self.config.preferences.languages;
                langs.spellcheck = !langs.spellcheck;
                self.config_dirty_since.get_or_insert(Instant::now());
                self.settings.invalidate();
            }
            PageCommand::SpellLanguage(i) => {
                let languages = self.spell_languages();
                let Some(language) = languages.get(i) else { return };
                // The list starts from what is in use now (an empty one means "by default").
                let mut chosen: Vec<String> =
                    languages.iter().filter(|l| l.checked).map(|l| l.code.clone()).collect();
                if language.checked {
                    chosen.retain(|c| *c != language.code);
                } else {
                    chosen.push(language.code.clone());
                }
                if !chosen.is_empty() {
                    self.config.preferences.languages.spellcheck_languages = chosen;
                    self.config_dirty_since.get_or_insert(Instant::now());
                    self.settings.invalidate();
                }
            }
            PageCommand::SpellMoreLanguages => self.open_settings_place("advanced/languages"),
            _ => {}
        }
    }

    /// Capture aid (`--open=menu-pick:LABEL`): chooses the open menu's row with that label
    /// (a prefix of it, also in a submenu).
    pub(super) fn menu_pick_for_test(&mut self, label: &str) {
        fn find(items: &[crate::menu::MenuItem], label: &str) -> Option<crate::menu::MenuAction> {
            items.iter().find_map(|i| {
                if i.label.starts_with(label) && i.submenu.is_empty() {
                    return Some(i.action);
                }
                find(&i.submenu, label)
            })
        }
        let action = self.context_menus.shown().and_then(|m| find(&m.items, label));
        match action {
            Some(action) => {
                self.context_menus.close();
                self.menu_action(action);
            }
            None => tracing::warn!(label, "no such menu row"),
        }
    }
}

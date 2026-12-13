//! The command palette (Ctrl+K): a panel under the address field with a search field and a list of every
//! browser action, fuzzy-filtered as you type, each with the shortcut it is bound to. Up/Down
//! move the selection, Enter runs it, Escape closes.
//!
//! The commands come from one registry: [`Action::all`] (the keymap's actions) named and
//! grouped by the Keyboard settings page (`settings::shortcut_name` / `shortcut_group`, whose
//! exhaustive matches make a new action fail to compile until it has a name). So a new action
//! shows up here by itself, with its shortcut, and runs through `Browser::run`.

use axion_config::{Action, Config, Keymap};

/// The rows a palette shows at most and at least (`command_palette.max_rows` is clamped).
const MAX_ROWS: usize = 24;
const MIN_ROWS: usize = 3;

/// One thing the palette can run.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub action: Action,
    pub name: String,
    pub group: String,
    pub shortcut: Option<axion_config::Chord>,
}

/// Every command, in the registry's order. Media keys (only meaningful in fullscreen video) and
/// the palette itself are left out.
pub fn commands(keymap: &Keymap) -> Vec<Command> {
    Action::all()
        .filter(|a| !a.is_media() && !matches!(a, Action::CommandPalette | Action::SearchEverything))
        .map(|action| Command {
            action,
            name: crate::settings::shortcut_name(action).to_owned(),
            group: crate::settings::shortcut_group(action).to_owned(),
            shortcut: keymap.chords_for(action).first().cloned(),
        })
        .collect()
}

/// How well `query` matches `text`: `None` unless all of the query's characters occur in
/// `text` in order (ignoring case and spaces); higher is better. Consecutive characters, word
/// starts and an early first match score more.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let query: Vec<char> =
        query.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return Some(0);
    }
    let text: Vec<char> = text.chars().collect();
    let mut score = 0;
    let mut qi = 0;
    let mut last: Option<usize> = None;
    for (i, c) in text.iter().enumerate() {
        if qi == query.len() {
            break;
        }
        if c.to_lowercase().next() != Some(query[qi]) {
            continue;
        }
        score += 10;
        if last.is_some_and(|l| l + 1 == i) {
            score += 15;
        }
        if i == 0 || !text[i - 1].is_alphanumeric() {
            score += 12;
        }
        if qi == 0 {
            score -= i.min(20) as i32;
        }
        last = Some(i);
        qi += 1;
    }
    (qi == query.len()).then_some(score)
}

/// The commands matching `query`, best first (registry order among equals); all of them for an
/// empty query. The group name matches too ("tab close").
pub fn filter(all: &[Command], query: &str) -> Vec<usize> {
    let mut scored: Vec<(i32, usize)> = all
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let own = fuzzy_score(query, &c.name);
            let grouped = fuzzy_score(query, &format!("{} {}", c.group, c.name)).map(|s| s - 8);
            own.into_iter().chain(grouped).max().map(|s| (s, i))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// The palette's state; the kit draws it (`browser/screens/palette.rs`).
#[derive(Default)]
pub struct CommandPalette {
    open: bool,
    commands: Vec<Command>,
    /// Indices into `commands`, best first.
    shown: Vec<usize>,
    /// Position in `shown` of the selected row.
    selected: usize,
    /// First visible position in `shown`.
    offset: usize,
    /// What the search field holds (the kit edits it).
    query: String,
    max_rows: usize,
    show_shortcuts: bool,
}

impl CommandPalette {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens with an empty search.
    pub fn open(&mut self, config: &Config, keymap: &Keymap) {
        self.open = true;
        self.max_rows = (config.command_palette.max_rows as usize).clamp(MIN_ROWS, MAX_ROWS);
        self.show_shortcuts = config.command_palette.show_shortcuts;
        self.commands = commands(keymap);
        self.query.clear();
        self.refilter();
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// What the field holds now (filters when it changed).
    pub fn set_query(&mut self, text: &str) {
        if text != self.query {
            text.clone_into(&mut self.query);
            self.refilter();
        }
    }

    pub fn show_shortcuts(&self) -> bool {
        self.show_shortcuts
    }

    /// Moves the selection by `delta` rows (wrapping), keeping it in view.
    pub fn move_selection(&mut self, delta: isize) {
        let n = self.shown.len() as isize;
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
        let rows = self.visible_rows();
        if self.selected < self.offset {
            self.offset = self.selected;
        } else if self.selected >= self.offset + rows {
            self.offset = self.selected + 1 - rows;
        }
    }

    /// The command at `position` in the filtered list, or the selected one.
    pub fn command_at(&self, position: Option<usize>) -> Option<&Command> {
        self.shown.get(position.unwrap_or(self.selected)).and_then(|&i| self.commands.get(i))
    }

    /// The rows in view: (position in the filtered list, command, selected).
    pub fn visible(&self) -> impl Iterator<Item = (usize, &Command, bool)> {
        let rows = self.visible_rows();
        self.shown
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(rows)
            .filter_map(|(p, &i)| self.commands.get(i).map(|c| (p, c, p == self.selected)))
    }

    fn refilter(&mut self) {
        self.shown = filter(&self.commands, &self.query);
        self.selected = 0;
        self.offset = 0;
    }

    fn visible_rows(&self) -> usize {
        self.shown.len().min(self.max_rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_needs_the_characters_in_order() {
        assert!(fuzzy_score("rld", "Reload").is_some());
        assert!(fuzzy_score("dlr", "Reload").is_none());
        assert_eq!(fuzzy_score("", "anything"), Some(0));
        assert_eq!(fuzzy_score("  ", "anything"), Some(0));
        assert!(fuzzy_score("NEW TAB", "New tab").is_some());
    }

    #[test]
    fn better_matches_score_higher() {
        let prefix = fuzzy_score("tab", "Tab overview").unwrap();
        let scattered = fuzzy_score("tab", "Hard reload tab").unwrap();
        assert!(prefix > scattered);
        let word_start = fuzzy_score("ct", "Close tab").unwrap();
        let inside = fuzzy_score("ct", "Hard reload").unwrap_or(i32::MIN);
        assert!(word_start > inside);
    }

    #[test]
    fn registry_lists_actions_with_names_and_shortcuts() {
        let keymap = Keymap::default();
        let all = commands(&keymap);
        let find = |name: &str| all.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(find("Zoom in").action, Action::ZoomIn);
        assert_eq!(find("Reload").shortcut.as_ref().map(ToString::to_string).as_deref(), Some("Ctrl+R"));
        assert!(all.iter().all(|c| !c.action.is_media()
            && !matches!(c.action, Action::CommandPalette | Action::SearchEverything)));
        // Every other keymap action is in there.
        let expected = Action::all()
            .filter(|a| !a.is_media() && !matches!(a, Action::CommandPalette | Action::SearchEverything))
            .count();
        assert_eq!(all.len(), expected);
        assert!(all.iter().all(|c| !c.name.is_empty() && !c.group.is_empty()));
    }

    #[test]
    fn filter_ranks_and_empty_query_lists_everything() {
        let all = commands(&Keymap::default());
        assert_eq!(filter(&all, "").len(), all.len());
        let hits = filter(&all, "zoom");
        assert!(hits.len() >= 3);
        assert!(all[hits[0]].name.starts_with("Zoom"));
        assert!(filter(&all, "qqqqzz").is_empty());
        let reload = filter(&all, "reload");
        assert_eq!(all[reload[0]].action, Action::Reload);
    }
}

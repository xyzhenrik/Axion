//! Settings › Startup & Search › Search engine: the default engine (Axion's built-in ones and
//! the user's own), and keywords that search one engine from the address field
//! (`@wiki rust`).

use axion_config::SearchEngine;

use super::prefs::{PrefAction, PrefToggle};
use super::*;

/// The keywords of the built-in engines, in the order of `SEARCH_ENGINES`.
pub const BUILTIN_KEYWORDS: [&str; 5] = ["@duckduckgo", "@google", "@brave", "@startpage", "@ecosia"];

/// A search address with `{}` where the query goes: `%s` is accepted too. Must be http(s) and
/// have exactly one place for the query.
pub fn normalize_url(input: &str) -> Option<String> {
    let url = input.trim().replace("%s", "{}");
    let lower = url.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"))?;
    let valid = !rest.is_empty()
        && !url.contains(char::is_whitespace)
        && url.matches("{}").count() == 1
        && !rest.starts_with(['/', '{']);
    valid.then_some(url)
}

/// A keyword as it is stored: lower case, no spaces, `@` allowed in front.
pub fn normalize_keyword(input: &str) -> Option<String> {
    let keyword = input.trim().to_lowercase();
    let body = keyword.strip_prefix('@').unwrap_or(&keyword);
    let valid = !body.is_empty()
        && keyword.chars().count() <= 24
        && body.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'));
    valid.then_some(keyword)
}

/// Why an engine can't be added (`None`: it can).
pub fn engine_problem(list: &[SearchEngine], max: usize, engine: &SearchEngine) -> Option<&'static str> {
    if list.len() >= max {
        return Some(tr("There are as many engines as can be kept."));
    }
    if engine.name.trim().is_empty() {
        return Some(tr("Give the engine a name."));
    }
    if normalize_url(&engine.url).is_none() {
        return Some(tr("The address needs https:// and %s where the search words go."));
    }
    if normalize_keyword(&engine.keyword).is_none() {
        return Some(tr("A keyword is one word, like @wiki."));
    }
    let keyword = engine.keyword.trim().to_lowercase();
    let taken = BUILTIN_KEYWORDS.contains(&keyword.as_str())
        || list.iter().any(|e| e.keyword.trim().to_lowercase() == keyword);
    taken.then_some(tr("Another engine has that keyword."))
}

/// The search address a keyword in front of the query selects (`@google cats` → Google's
/// address with `cats`). `None` when the first word is no keyword, or no query follows.
pub fn keyword_url(input: &str, config: &Config) -> Option<String> {
    let engines = &config.preferences.search_engines;
    if !engines.keywords {
        return None;
    }
    let input = input.trim();
    let (word, query) = input.split_once(char::is_whitespace)?;
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let word = word.to_lowercase();
    let template =
        BUILTIN_KEYWORDS.iter().position(|k| *k == word).map(|i| SEARCH_ENGINES[i].1.to_owned()).or_else(
            || {
                engines
                    .custom
                    .iter()
                    .find(|e| e.keyword.trim().to_lowercase() == word)
                    .and_then(|e| normalize_url(&e.url))
            },
        )?;
    Some(template.replace("{}", &crate::url::encode_query(query)))
}

impl SettingsSheet {
    /// The "Search engine" section.
    pub(super) fn search_engines_section(&mut self, ui: &mut Ui, config: &Config) {
        self.section(ui, tr("Search engine"));
        let current = &config.general.search_url;
        for (i, (name, url)) in SEARCH_ENGINES.iter().enumerate() {
            let row_node = self.row(ui, &format!("{name}  ·  {}", BUILTIN_KEYWORDS[i]));
            if url == current {
                self.pref_caption(ui, row_node, tr("Default"));
            } else {
                action_pill(
                    ui,
                    row_node,
                    tr("Make Default"),
                    SettingsAction::Prefs(PrefAction::UseDefaultEngine(i)),
                );
            }
        }
        let engines = &config.preferences.search_engines;
        for (i, engine) in engines.custom.iter().enumerate() {
            let row_node = self.row_with_height(ui, &format!("{}  ·  {}", engine.name, engine.keyword), 44.0);
            let url = normalize_url(&engine.url).unwrap_or_default();
            if !url.is_empty() && url == *current {
                self.pref_caption(ui, row_node, tr("Default"));
            } else if !url.is_empty() {
                action_pill(
                    ui,
                    row_node,
                    tr("Make Default"),
                    SettingsAction::Prefs(PrefAction::UseCustomEngine(i)),
                );
            }
            self.remove_button(ui, row_node, PrefAction::RemoveEngine(i));
        }
        self.pref_toggle(ui, config, PrefToggle::SearchKeywords);

        self.section(ui, tr("Add a search engine"));
        for (i, (label, placeholder, width)) in [
            (tr("Name"), "Wikipedia", 180.0),
            (tr("Keyword"), "@wiki", 120.0),
            (tr("Address"), "https://en.wikipedia.org/w/index.php?search=%s", 300.0),
        ]
        .into_iter()
        .enumerate()
        {
            let row_node = self.row(ui, label);
            self.prefs.fields.engine[i] = Some(text_field(ui, row_node, placeholder, width, false));
        }
        let row_node = self.button_row(ui);
        pill_button(ui, row_node, tr("Add Engine"), SettingsAction::Prefs(PrefAction::AddEngine), false);
        self.pref_status(ui);
        self.note(
            ui,
            tr("In the address, %s stands for what you search for. Type the keyword, a space and your words in the address field to search with that engine once."),
        );
    }

    pub(super) fn engine_action(&mut self, ui: &mut Ui, action: PrefAction, config: &mut Config) -> Outcome {
        match action {
            PrefAction::UseDefaultEngine(i) => match SEARCH_ENGINES.get(i) {
                Some((_, url)) => {
                    config.general.search_url = (*url).to_owned();
                    Outcome::Changed
                }
                None => Outcome::Nothing,
            },
            PrefAction::UseCustomEngine(i) => {
                match config.preferences.search_engines.custom.get(i).and_then(|e| normalize_url(&e.url)) {
                    Some(url) => {
                        config.general.search_url = url;
                        Outcome::Changed
                    }
                    None => Outcome::Nothing,
                }
            }
            PrefAction::AddEngine => {
                let f = &self.prefs.fields.engine;
                let engine = SearchEngine {
                    name: self.pref_text(ui, f[0]),
                    keyword: self.pref_text(ui, f[1]),
                    url: self.pref_text(ui, f[2]),
                };
                let engines = &mut config.preferences.search_engines;
                if let Some(problem) = engine_problem(&engines.custom, engines.max_custom as usize, &engine) {
                    self.prefs.status = Some(problem.to_owned());
                    return Outcome::Nothing;
                }
                engines.custom.push(SearchEngine {
                    name: engine.name,
                    keyword: normalize_keyword(&engine.keyword).unwrap_or_default(),
                    url: normalize_url(&engine.url).unwrap_or_default(),
                });
                Outcome::Changed
            }
            PrefAction::RemoveEngine(i) => {
                let engines = &mut config.preferences.search_engines;
                if i < engines.custom.len() {
                    let gone = engines.custom.remove(i);
                    // The default engine going away leaves the built-in default.
                    if normalize_url(&gone.url).as_deref() == Some(config.general.search_url.as_str()) {
                        config.general.search_url = axion_config::Config::default().general.search_url;
                    }
                }
                Outcome::Changed
            }
            _ => Outcome::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(name: &str, keyword: &str, url: &str) -> SearchEngine {
        SearchEngine { name: name.into(), keyword: keyword.into(), url: url.into() }
    }

    #[test]
    fn urls_need_one_query_place() {
        assert_eq!(
            normalize_url("https://en.wikipedia.org/w/index.php?search=%s").as_deref(),
            Some("https://en.wikipedia.org/w/index.php?search={}")
        );
        assert!(normalize_url("http://x.org/?q={}").is_some());
        assert_eq!(normalize_url("https://x.org/?q="), None);
        assert_eq!(normalize_url("https://x.org/?q=%s&r=%s"), None);
        assert_eq!(normalize_url("ftp://x.org/%s"), None);
        assert_eq!(normalize_url("javascript:%s"), None);
        assert_eq!(normalize_url("https://x.org/a b?%s"), None);
        assert_eq!(normalize_url("https://%s"), None);
    }

    #[test]
    fn keywords() {
        assert_eq!(normalize_keyword(" @Wiki ").as_deref(), Some("@wiki"));
        assert_eq!(normalize_keyword("w").as_deref(), Some("w"));
        assert_eq!(normalize_keyword("@"), None);
        assert_eq!(normalize_keyword("two words"), None);
        assert_eq!(normalize_keyword(""), None);
    }

    #[test]
    fn adding_checks_everything() {
        let list = vec![engine("Wiki", "@wiki", "https://w.org/?q=%s")];
        let ok = engine("Docs", "@docs", "https://d.org/?q=%s");
        assert_eq!(engine_problem(&list, 5, &ok), None);
        assert!(engine_problem(&list, 1, &ok).is_some(), "full");
        assert!(engine_problem(&list, 5, &engine("", "@docs", "https://d.org/?q=%s")).is_some());
        assert!(engine_problem(&list, 5, &engine("Docs", "@docs", "d.org/?q=%s")).is_some());
        assert!(engine_problem(&list, 5, &engine("Docs", "@WIKI", "https://d.org/?q=%s")).is_some());
        assert!(engine_problem(&list, 5, &engine("Docs", "@google", "https://d.org/?q=%s")).is_some());
    }

    #[test]
    fn a_keyword_selects_the_engine() {
        let mut config = Config::default();
        config.preferences.search_engines.custom = vec![engine("Wiki", "@Wiki", "https://w.org/?q=%s")];
        assert_eq!(keyword_url("@wiki rust lang", &config).as_deref(), Some("https://w.org/?q=rust+lang"));
        assert_eq!(
            keyword_url("@Google cats", &config).as_deref(),
            Some("https://www.google.com/search?q=cats")
        );
        assert_eq!(keyword_url("@wiki", &config), None, "no query");
        assert_eq!(keyword_url("@wiki   ", &config), None);
        assert_eq!(keyword_url("wiki rust", &config), None, "not a keyword");
        config.preferences.search_engines.keywords = false;
        assert_eq!(keyword_url("@wiki rust", &config), None);
    }

    #[test]
    fn builtin_keywords_cover_the_builtin_engines() {
        assert_eq!(BUILTIN_KEYWORDS.len(), SEARCH_ENGINES.len());
    }
}

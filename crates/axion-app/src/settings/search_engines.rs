//! Settings › Startup & Search › Search engine: the default engine (Axion's built-in ones and
//! the user's own), and keywords that search one engine from the address field
//! (`@wiki rust`).

#![allow(dead_code)] // Logic of a pane E6b–d rebuild on the kit: unused until they do.

use axion_config::SearchEngine;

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

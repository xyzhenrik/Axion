//! The search engines: Axion's built-in ones and the checks for the user's own
//! (`preferences.search_engines.custom`). The desktop's Settings > Search and the SwiftUI apps
//! (through `axion-ffi`) use the same rules, so an engine is accepted or refused the same way
//! everywhere.

use axion_i18n::tr_mark;

use crate::SearchEngine;

/// Axion's own engines: name and search address (`{}` is where the query goes). The first one
/// is the default (`general.search_url`).
pub const BUILTIN_SEARCH_ENGINES: [(&str, &str); 5] = [
    ("Google", "https://www.google.com/search?q={}"),
    ("DuckDuckGo", "https://duckduckgo.com/?q={}"),
    ("Brave", "https://search.brave.com/search?q={}"),
    ("Startpage", "https://www.startpage.com/sp/search?query={}"),
    ("Ecosia", "https://www.ecosia.org/search?q={}"),
];

/// The keywords of the built-in engines, in the order of [`BUILTIN_SEARCH_ENGINES`].
pub const BUILTIN_KEYWORDS: [&str; 5] = ["@google", "@duckduckgo", "@brave", "@startpage", "@ecosia"];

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

/// Why an engine can't be added (`None`: it can). The texts are English catalog keys.
pub fn engine_problem(list: &[SearchEngine], max: usize, engine: &SearchEngine) -> Option<&'static str> {
    if list.len() >= max {
        return Some(tr_mark("There are as many engines as can be kept."));
    }
    if engine.name.trim().is_empty() {
        return Some(tr_mark("Give the engine a name."));
    }
    if normalize_url(&engine.url).is_none() {
        return Some(tr_mark("The address needs https:// and %s where the search words go."));
    }
    if normalize_keyword(&engine.keyword).is_none() {
        return Some(tr_mark("A keyword is one word, like @wiki."));
    }
    let keyword = engine.keyword.trim().to_lowercase();
    let taken = BUILTIN_KEYWORDS.contains(&keyword.as_str())
        || list.iter().any(|e| e.keyword.trim().to_lowercase() == keyword);
    taken.then_some(tr_mark("Another engine has that keyword."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(name: &str, keyword: &str, url: &str) -> SearchEngine {
        SearchEngine { name: name.into(), keyword: keyword.into(), url: url.into() }
    }

    #[test]
    fn addresses_need_one_place_for_the_query() {
        assert_eq!(
            normalize_url(" https://example.org/?q=%s ").as_deref(),
            Some("https://example.org/?q={}")
        );
        assert!(normalize_url("example.org/?q={}").is_none());
        assert!(normalize_url("https://example.org/").is_none());
        assert!(normalize_url("https://example.org/?q={}&r={}").is_none());
        assert!(normalize_url("https://exa mple.org/?q={}").is_none());
    }

    #[test]
    fn keywords_are_one_lower_case_word() {
        assert_eq!(normalize_keyword(" @Wiki ").as_deref(), Some("@wiki"));
        assert!(normalize_keyword("@").is_none());
        assert!(normalize_keyword("two words").is_none());
    }

    #[test]
    fn problems_come_in_the_order_the_form_is_filled() {
        let own = vec![engine("Wiki", "@wiki", "https://w.org/?q={}")];
        let ok = engine("Maps", "@maps", "https://maps.org/?q=%s");
        assert_eq!(engine_problem(&own, 20, &ok), None);
        assert_eq!(engine_problem(&own, 1, &ok), Some("There are as many engines as can be kept."));
        assert_eq!(engine_problem(&own, 20, &engine(" ", "@maps", &ok.url)), Some("Give the engine a name."));
        assert!(engine_problem(&own, 20, &engine("M", "@maps", "nope")).is_some());
        assert_eq!(
            engine_problem(&own, 20, &engine("M", "@WIKI", &ok.url)),
            Some("Another engine has that keyword.")
        );
        assert_eq!(
            engine_problem(&own, 20, &engine("M", "@google", &ok.url)),
            Some("Another engine has that keyword.")
        );
    }

    #[test]
    fn the_default_search_address_is_the_first_builtin_engine() {
        assert_eq!(crate::General::default().search_url, BUILTIN_SEARCH_ENGINES[0].1);
    }
}

//! Settings › Languages & Fonts: the languages sites are asked for (`Accept-Language`), the
//! spell checker (dictionaries, custom words) and, in `fonts.rs`, the fonts of web pages.

#![allow(dead_code)] // Logic of a pane E6b–d rebuild on the kit: unused until they do.

use axion_config::Languages;

/// Languages the page offers (tag, name in that language).
pub const LANGUAGES: [(&str, &str); 28] = [
    ("en-US", "English (US)"),
    ("en-GB", "English (UK)"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("pt-BR", "Português (Brasil)"),
    ("pt-PT", "Português (Portugal)"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("cs", "Čeština"),
    ("sv", "Svenska"),
    ("da", "Dansk"),
    ("nb", "Norsk bokmål"),
    ("fi", "Suomi"),
    ("hu", "Magyar"),
    ("ro", "Română"),
    ("el", "Ελληνικά"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("tr", "Türkçe"),
    ("ar", "العربية"),
    ("he", "עברית"),
    ("hi", "हिन्दी"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("zh-CN", "中文 (简体)"),
    ("zh-TW", "中文 (繁體)"),
];

/// Dictionaries Chromium has for spell checking (its names).
pub const DICTIONARIES: [(&str, &str); 16] = [
    ("en-US", "English (US)"),
    ("en-GB", "English (UK)"),
    ("de-DE", "Deutsch"),
    ("fr-FR", "Français"),
    ("es-ES", "Español"),
    ("it-IT", "Italiano"),
    ("pt-BR", "Português (Brasil)"),
    ("pt-PT", "Português (Portugal)"),
    ("nl-NL", "Nederlands"),
    ("pl-PL", "Polski"),
    ("cs-CZ", "Čeština"),
    ("sv-SE", "Svenska"),
    ("da-DK", "Dansk"),
    ("ru-RU", "Русский"),
    ("uk-UA", "Українська"),
    ("tr-TR", "Türkçe"),
];

/// A language tag in its usual form: `en_us` → `en-US`, `DE` → `de`, `zh-hant` → `zh-Hant`.
pub fn normalize_tag(input: &str) -> Option<String> {
    let input = input.trim().replace('_', "-");
    let mut parts = input.split('-');
    let language = parts.next()?;
    if !(2..=3).contains(&language.len()) || !language.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut out = language.to_ascii_lowercase();
    for part in parts {
        let alpha = part.chars().all(|c| c.is_ascii_alphabetic());
        let formed = match part.len() {
            4 if alpha => {
                let mut c = part.to_ascii_lowercase();
                c[..1].make_ascii_uppercase();
                c
            }
            2 if alpha => part.to_ascii_uppercase(),
            3 if part.chars().all(|c| c.is_ascii_digit()) => part.to_owned(),
            _ => return None,
        };
        out.push('-');
        out.push_str(&formed);
    }
    Some(out)
}

/// The dictionary Chromium names for a language tag (`de` → `de-DE`), if it has one.
pub fn dictionary_for(tag: &str) -> Option<&'static str> {
    let tag = normalize_tag(tag)?;
    if let Some((name, _)) = DICTIONARIES.iter().find(|(name, _)| name.eq_ignore_ascii_case(&tag)) {
        return Some(name);
    }
    let language = tag.split('-').next()?;
    // A tag with another region (`de-AT`) uses the language's dictionary, English its US one.
    DICTIONARIES.iter().map(|(name, _)| *name).find(|name| name.split('-').next() == Some(language))
}

/// The value of Chromium's `intl.accept_languages`: the tags in order, with each region's
/// bare language after it (`en-GB` → `en-GB,en`), like the default Chrome writes.
pub fn accept_languages(languages: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    for tag in languages {
        let Some(tag) = normalize_tag(tag) else { continue };
        if !out.contains(&tag) {
            out.push(tag.clone());
        }
        if let Some((base, _)) = tag.split_once('-')
            && !languages.iter().any(|l| normalize_tag(l).as_deref() == Some(base))
        {
            // The bare language comes once, after the last tag of the same language.
            let base = base.to_owned();
            if !out.contains(&base) {
                let after = out
                    .iter()
                    .rposition(|t| t.split('-').next() == Some(base.as_str()))
                    .map_or(out.len(), |p| p + 1);
                out.insert(after, base);
            }
        }
    }
    out.join(",")
}

/// The dictionaries to check with: the chosen ones, else those of the preferred languages,
/// else the interface language's, else US English.
pub fn spell_dictionaries(languages: &Languages, interface: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let sources: [&[String]; 2] = [&languages.spellcheck_languages, &languages.accept];
    for source in sources {
        for tag in source {
            if let Some(name) = dictionary_for(tag)
                && !out.iter().any(|n| n == name)
            {
                out.push(name.to_owned());
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    vec![dictionary_for(interface).unwrap_or("en-US").to_owned()]
}

/// Whether `word` can go in the custom dictionary.
pub fn valid_word(word: &str) -> bool {
    let len = word.chars().count();
    (1..=64).contains(&len) && word.chars().all(|c| c.is_alphabetic() || matches!(c, '\'' | '’' | '-'))
}

/// Adds `tag` to a language list (no duplicates, at most `max`); returns whether it was added.
pub fn add_language(list: &mut Vec<String>, tag: &str, max: usize) -> bool {
    let Some(tag) = normalize_tag(tag) else { return false };
    if list.len() >= max || list.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
        return false;
    }
    list.push(tag);
    true
}

/// Moves the entry at `i` one place up.
pub fn move_up(list: &mut [String], i: usize) {
    if i > 0 && i < list.len() {
        list.swap(i - 1, i);
    }
}

/// The name a language tag is shown with.
pub fn language_label(tag: &str) -> String {
    LANGUAGES
        .iter()
        .find(|(t, _)| t.eq_ignore_ascii_case(tag))
        .map_or_else(|| tag.to_owned(), |(t, name)| format!("{name}  ·  {t}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_normalized() {
        assert_eq!(normalize_tag("en_us").as_deref(), Some("en-US"));
        assert_eq!(normalize_tag(" DE ").as_deref(), Some("de"));
        assert_eq!(normalize_tag("zh-hant-tw").as_deref(), Some("zh-Hant-TW"));
        assert_eq!(normalize_tag("es-419").as_deref(), Some("es-419"));
        assert_eq!(normalize_tag("e"), None);
        assert_eq!(normalize_tag("english"), None);
        assert_eq!(normalize_tag("en-"), None);
        assert_eq!(normalize_tag("en-U1"), None);
    }

    #[test]
    fn accept_language_value_adds_bare_languages() {
        let list = |tags: &[&str]| tags.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
        assert_eq!(accept_languages(&list(&["en-US", "de"])), "en-US,en,de");
        assert_eq!(accept_languages(&list(&["de", "en-GB", "en"])), "de,en-GB,en");
        assert_eq!(accept_languages(&list(&["fr_CA", "bogus!"])), "fr-CA,fr");
        assert_eq!(accept_languages(&[]), "");
    }

    #[test]
    fn dictionaries_follow_languages() {
        assert_eq!(dictionary_for("de"), Some("de-DE"));
        assert_eq!(dictionary_for("de-AT"), Some("de-DE"));
        assert_eq!(dictionary_for("en-GB"), Some("en-GB"));
        assert_eq!(dictionary_for("en"), Some("en-US"));
        assert_eq!(dictionary_for("ja"), None);
        let mut l = Languages::default();
        assert_eq!(spell_dictionaries(&l, "de"), ["de-DE"]);
        assert_eq!(spell_dictionaries(&l, "ja"), ["en-US"]);
        l.accept = vec!["fr".into(), "ja".into(), "en-GB".into()];
        assert_eq!(spell_dictionaries(&l, "de"), ["fr-FR", "en-GB"]);
        l.spellcheck_languages = vec!["it".into()];
        assert_eq!(spell_dictionaries(&l, "de"), ["it-IT"]);
    }

    #[test]
    fn language_list_edits() {
        let mut list = Vec::new();
        assert!(add_language(&mut list, "en_us", 3));
        assert!(!add_language(&mut list, "EN-us", 3));
        assert!(add_language(&mut list, "de", 3));
        assert!(add_language(&mut list, "fr", 3));
        assert!(!add_language(&mut list, "it", 3), "the list is full");
        move_up(&mut list, 2);
        assert_eq!(list, ["en-US", "fr", "de"]);
        move_up(&mut list, 0);
        move_up(&mut list, 9);
        assert_eq!(list[0], "en-US");
    }

    #[test]
    fn custom_words_are_words() {
        assert!(valid_word("Axion"));
        assert!(valid_word("don't"));
        assert!(valid_word("Straße"));
        assert!(!valid_word(""));
        assert!(!valid_word("two words"));
        assert!(!valid_word("a1"));
        assert!(!valid_word(&"x".repeat(65)));
    }

    #[test]
    fn offered_languages_are_valid_tags() {
        for (tag, _) in LANGUAGES {
            assert_eq!(normalize_tag(tag).as_deref(), Some(tag));
        }
        for (name, _) in DICTIONARIES {
            assert_eq!(dictionary_for(name), Some(name));
        }
    }
}

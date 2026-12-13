//! Settings › Languages & Fonts: the languages sites are asked for (`Accept-Language`), the
//! spell checker (dictionaries, custom words) and, in `fonts.rs`, the fonts of web pages.

use axion_config::Languages;
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::Ui;

use super::advanced::LANGUAGES_PAGE;
use super::schema::{Ctx, Section, bind, custom, row_link, section, switch, value_label};
use super::{Msg, Outcome, PrefsRequest};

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

// ---------------------------------------------------------------------------------------------
// The page

/// The sections of Advanced › Languages.
pub fn sections() -> Vec<Section> {
    vec![
        section(
            "preferred",
            tr_mark("Preferred Languages"),
            vec![custom("preferences.languages.accept", "", preferred).words("accept language sprache")],
        )
        .note(tr_mark(
            "Sites show their content in the first of these they have. Empty: the language of Axion.",
        ))
        .page(LANGUAGES_PAGE),
        section(
            "spelling",
            "",
            vec![
                switch(tr_mark("Check spelling"), bind!(preferences.languages.spellcheck))
                    .words("spellcheck rechtschreibung"),
                custom("preferences.languages.spellcheck_languages", "", dictionaries)
                    .when(|c, _| c.preferences.languages.spellcheck)
                    .words("dictionary wörterbuch"),
            ],
        )
        .note(tr_mark(
            "Dictionaries are not part of Axion. Download copies one from a Chrome or Chromium on this computer, else fetches it from the dictionary host. Nothing is fetched without a click here.",
        ))
        .page(LANGUAGES_PAGE),
        section(
            "words",
            tr_mark("Words Added to the Dictionary"),
            vec![custom("preferences.languages.custom_words", "", words).words("custom words dictionary")],
        )
        .page(LANGUAGES_PAGE),
    ]
}

/// The drafts of the page.
const LANGUAGE_PICK: &str = "languages-pick";
const DICTIONARY_PICK: &str = "dictionaries-pick";
const WORD_DRAFT: &str = "languages-word";

/// A list of entries with Move Up (`reorder`) and Remove; returns whether it changed.
fn entry_rows(
    ui: &mut Ui<Msg>,
    key: &'static str,
    list: &mut Vec<String>,
    reorder: bool,
    label: fn(&str) -> String,
) -> bool {
    let (mut up, mut remove) = (None, None);
    for (i, entry) in list.iter().enumerate() {
        ui.form_row((key, i), &label(entry), |ui| {
            if reorder && i > 0 && row_link(ui, "up", tr("Move Up")) {
                up = Some(i);
            }
            if row_link(ui, "remove", tr("Remove")) {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = up {
        move_up(list, i);
    }
    if let Some(i) = remove {
        list.remove(i);
    }
    up.is_some() || remove.is_some()
}

/// A row with a popup of `options` (by index, kept in the draft `pick`) and Add; returns the
/// option added.
fn add_row(
    ui: &mut Ui<Msg>,
    ctx: &mut Ctx<'_>,
    pick: &'static str,
    title: &str,
    options: &[&str],
) -> Option<usize> {
    let mut i: usize = ctx.drafts.get(pick).and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut add = false;
    ui.form_row("add", title, |ui| {
        ui.popup("popup", &mut i, options).plain(super::schema::VALUE_ROLE);
        add = row_link(ui, "add", tr("Add"));
    });
    ctx.drafts.insert(pick, i.to_string());
    add.then_some(i)
}

fn preferred(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let langs = &mut ctx.config.preferences.languages;
    if langs.accept.is_empty() {
        ui.form_row("none", tr("Language of Axion"), |_| {});
    }
    let mut changed = entry_rows(ui, "language", &mut langs.accept, true, language_label);
    let max = langs.max_languages as usize;
    if langs.accept.len() < max {
        let names: Vec<&str> = LANGUAGES.iter().map(|(_, name)| *name).collect();
        if let Some(i) = add_row(ui, ctx, LANGUAGE_PICK, tr("Add a language"), &names) {
            let langs = &mut ctx.config.preferences.languages;
            changed |= add_language(&mut langs.accept, LANGUAGES[i].0, max);
        }
    }
    if changed {
        ui.mark_changed();
    }
}

fn dictionary_label(name: &str) -> String {
    DICTIONARIES
        .iter()
        .find(|(n, _)| *n == name)
        .map_or_else(|| name.to_owned(), |(_, label)| (*label).to_owned())
}

fn dictionaries(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    use crate::spellcheck::DictState;
    let langs = &ctx.config.preferences.languages;
    let explicit = !langs.spellcheck_languages.is_empty();
    let shown: Vec<String> = if explicit {
        langs.spellcheck_languages.clone()
    } else {
        spell_dictionaries(langs, axion_i18n::language().tag())
    };
    let download = ctx.config.spellcheck.download_dictionaries == axion_config::DictionaryDownload::Ask;
    let (mut remove, mut get) = (None, None);
    for (i, entry) in shown.iter().enumerate() {
        let code = dictionary_for(entry).unwrap_or(entry.as_str());
        let state = ctx
            .data
            .dictionaries
            .iter()
            .find(|d| d.code == code)
            .map_or(DictState::Missing, |d| d.state.clone());
        ui.form_row(("dictionary", i), &dictionary_label(code), |ui| {
            match &state {
                DictState::Installed => value_label(ui, tr("Installed")),
                DictState::Working => value_label(ui, tr("Getting the dictionary…")),
                DictState::Missing | DictState::Failed(_) => {
                    if let DictState::Failed(why) = &state {
                        value_label(ui, &shorten_reason(why));
                    } else {
                        value_label(ui, tr("Not installed"));
                    }
                    let text = if download { tr("Download") } else { tr("Install from Chrome") };
                    if row_link(ui, "get", text) {
                        get = Some(code.to_owned());
                    }
                }
            }
            if explicit && row_link(ui, "remove", tr("Remove")) {
                remove = Some(i);
            }
        });
    }
    let mut changed = false;
    if let Some(i) = remove {
        ctx.config.preferences.languages.spellcheck_languages.remove(i);
        changed = true;
    }
    if let Some(code) = get {
        ui.send(Msg::Run(Outcome::Prefs(PrefsRequest::GetDictionary(code))));
    }
    let langs = &mut ctx.config.preferences.languages;
    let max = langs.max_languages as usize;
    if langs.spellcheck_languages.len() < max {
        let names: Vec<&str> = DICTIONARIES.iter().map(|(_, name)| *name).collect();
        if let Some(i) = add_row(ui, ctx, DICTIONARY_PICK, tr("Add a dictionary"), &names) {
            let list = &mut ctx.config.preferences.languages.spellcheck_languages;
            let name = DICTIONARIES[i].0;
            if !shown.iter().any(|n| dictionary_for(n) == Some(name)) && shown.len() < max {
                // Starting a list replaces the default: keep what was in use.
                if list.is_empty() {
                    *list = shown.clone();
                }
                list.push(name.to_owned());
                changed = true;
            }
        }
    }
    if changed {
        ui.mark_changed();
    }
}

/// A download problem as one short line.
fn shorten_reason(why: &str) -> String {
    let line = why.lines().next().unwrap_or_default();
    let cut: String = line.chars().take(48).collect();
    if cut.len() < line.len() { format!("{cut}…") } else { cut }
}

fn words(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let langs = &mut ctx.config.preferences.languages;
    if langs.custom_words.is_empty() {
        ui.form_row("none", tr("No words"), |_| {});
    }
    if !langs.custom_words.is_empty() {
        let count = langs.custom_words.len();
        ui.form_row("count", &tr_fmt!("{count} words", count = count), |_| {});
    }
    if entry_rows(ui, "word", &mut langs.custom_words, false, str::to_owned) {
        ui.mark_changed();
    }
    if langs.custom_words.len() >= langs.max_custom_words as usize {
        return;
    }
    let field_width = ui.theme().theme.controls.settings.field_width;
    let draft = ctx.drafts.entry(WORD_DRAFT).or_default();
    let mut add = false;
    ui.form_row("add", tr("Add a word"), |ui| {
        ui.text_field("field", draft).width(field_width).on_submit(Msg::Submit(WORD_DRAFT));
        add = row_link(ui, "add", tr("Add"));
    });
    if (add || ctx.submitted == Some(WORD_DRAFT)) && valid_word(draft.trim()) {
        let word = draft.trim().to_owned();
        ctx.drafts.remove(WORD_DRAFT);
        let list = &mut ctx.config.preferences.languages.custom_words;
        if !list.contains(&word) {
            list.push(word.clone());
            ui.mark_changed();
            // The running spell checker learns it at once.
            ui.send(Msg::Run(Outcome::Prefs(PrefsRequest::AddWord(word))));
        }
    }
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

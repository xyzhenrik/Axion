//! Page translation for the Apple apps: the desktop's `page.js` and its protocol
//! (`axion-translate`), driven by WebKit. The page script finds the text in batches and puts the
//! translations back; the app translates each batch with the system's Translation framework
//! (on this device) instead of the Bergamot models.

use axion_translate::page::{self, Message};

use crate::settings::Settings;

/// What the page told (`page.js` console messages).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct TranslateMessageRecord {
    /// `lang`, `batch`, `progress`, `state` or `log`.
    pub kind: String,
    /// `lang`: the page's language as declared or guessed (empty: unknown).
    pub lang: String,
    /// `lang`: the language was declared by the page.
    pub declared: bool,
    /// `batch`: the batch's id.
    pub id: u32,
    /// `batch`: the texts to translate.
    pub texts: Vec<String>,
    /// `progress`: pieces translated and found so far.
    pub done: u32,
    pub total: u32,
    /// `state`: translation started (true) or the original was restored (false).
    pub active: bool,
}

impl TranslateMessageRecord {
    fn of(kind: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            lang: String::new(),
            declared: false,
            id: 0,
            texts: Vec::new(),
            done: 0,
            total: 0,
            active: false,
        }
    }
}

#[uniffi::export]
impl Settings {
    /// The script to inject into every top-level document (`translation.detect_min_chars`
    /// filled in).
    pub fn translate_page_script(&self) -> String {
        page::page_script(&self.config().translation)
    }

    /// Starts translating the page into `target` (a language code) with the batch sizes,
    /// scope and `translation.translate_changes` of the settings.
    pub fn translate_start_script(&self, target: String) -> String {
        page::start_script(&self.config().translation, &target)
    }
}

/// Puts the translations of batch `id` into the page.
#[uniffi::export]
pub fn translate_apply_script(id: u32, texts: Vec<String>) -> String {
    page::apply_script(id, &texts)
}

/// Tells the page that batch `id` could not be translated.
#[uniffi::export]
pub fn translate_fail_script(id: u32) -> String {
    page::fail_script(id)
}

/// Puts the original text back.
#[uniffi::export]
pub fn translate_stop_script() -> String {
    page::stop_script().to_owned()
}

/// Asks the page to report its language again.
#[uniffi::export]
pub fn translate_report_script() -> String {
    page::report_script().to_owned()
}

/// The language code a tag stands for (`"de-AT"` is `"de"`, `"zh-TW"` is `"zht"`); `None` for
/// an empty or malformed tag.
#[uniffi::export]
pub fn translate_normalize_language(tag: String) -> Option<String> {
    axion_translate::lang::normalize(&tag)
}

/// Parses a message of the page (the text starts with the protocol's marker); `None` for any
/// other text.
#[uniffi::export]
pub fn translate_parse_message(text: String) -> Option<TranslateMessageRecord> {
    Some(match page::parse(&text)? {
        Message::Lang { lang, declared } => {
            TranslateMessageRecord { lang, declared, ..TranslateMessageRecord::of("lang") }
        }
        Message::Batch { id, texts } => {
            TranslateMessageRecord { id, texts, ..TranslateMessageRecord::of("batch") }
        }
        Message::Progress { done, total } => {
            TranslateMessageRecord { done, total, ..TranslateMessageRecord::of("progress") }
        }
        Message::State { active } => TranslateMessageRecord { active, ..TranslateMessageRecord::of("state") },
        Message::Log { .. } => TranslateMessageRecord::of("log"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> std::sync::Arc<Settings> {
        let dir = std::env::temp_dir().join(format!("axion-ffi-translate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Settings::open(dir.to_string_lossy().into_owned()).expect("open")
    }

    #[test]
    fn the_page_script_is_filled_in_and_the_start_script_has_the_target() {
        let settings = settings();
        let script = settings.translate_page_script();
        assert!(!script.contains("__AXION_") && script.contains("__axionTr"));
        assert!(settings.translate_start_script("de".into()).contains(r#""target":"de""#));
    }

    #[test]
    fn messages_parse_into_records() {
        let batch = format!("{}{}", page::MARKER, r#"{"t":"batch","id":4,"texts":["a","b"]}"#);
        let record = translate_parse_message(batch).expect("a batch");
        assert_eq!((record.kind.as_str(), record.id, record.texts.len()), ("batch", 4, 2));
        let lang = format!("{}{}", page::MARKER, r#"{"t":"lang","lang":"fr","declared":true}"#);
        let record = translate_parse_message(lang).expect("a language");
        assert_eq!((record.kind.as_str(), record.lang.as_str(), record.declared), ("lang", "fr", true));
        assert_eq!(translate_parse_message("hello".into()), None);
    }

    #[test]
    fn scripts_and_codes() {
        assert!(translate_apply_script(2, vec!["x".into()]).contains("apply(2"));
        assert!(translate_fail_script(2).contains("fail(2"));
        assert_eq!(translate_normalize_language("zh-TW".into()).as_deref(), Some("zht"));
        assert_eq!(translate_normalize_language(String::new()), None);
    }
}

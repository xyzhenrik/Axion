//! The spell checker's dictionaries and custom words, apart from Chromium itself.
//!
//! Chromium checks with Hunspell `.bdic` files it finds in `<profile>/Dictionaries`. CEF ships
//! none, and Chromium fetches a missing one from Google's dictionary host the moment a
//! language is listed in `spellcheck.dictionaries`. Axion never lets that happen: only
//! languages whose file is already there are handed to Chromium ([`usable`]). A file comes
//! from a Chromium or Chrome installed on this computer ([`import_local`]) or, when the user
//! clicks Download and `spellcheck.download_dictionaries` is `ask`, from the configured
//! dictionary host ([`download`]).
//!
//! Custom words (`preferences.languages.custom_words`) are Axion's own list. Chromium keeps
//! its own copy in `Custom Dictionary.txt`; [`custom_dictionary_file`] writes Axion's list
//! there before Chromium starts, so removing a word in Settings, or a session-only word,
//! really is gone at the next start.

use std::path::{Path, PathBuf};
use std::time::Duration;

use axion_config::{DictionaryDownload, Spellcheck};

/// The version suffixes of dictionary files, by language: the file is `<code>-<major>-<minor>.bdic`
/// and Chromium wants exactly the version it was built with.
const VERSIONS: [(&str, &str); 16] = [
    ("en-US", "-10-2"),
    ("en-GB", "-10-2"),
    ("de-DE", "-3-0"),
    ("fr-FR", "-3-0"),
    ("es-ES", "-3-0"),
    ("it-IT", "-3-0"),
    ("pt-BR", "-3-0"),
    ("pt-PT", "-3-0"),
    ("nl-NL", "-3-0"),
    ("pl-PL", "-3-0"),
    ("cs-CZ", "-3-0"),
    ("sv-SE", "-3-0"),
    ("da-DK", "-3-0"),
    ("ru-RU", "-3-0"),
    ("uk-UA", "-5-0"),
    ("tr-TR", "-4-0"),
];

/// The file name Chromium expects for a dictionary (`en-US` → `en-US-10-2.bdic`).
pub fn file_name(code: &str) -> Option<String> {
    let (name, version) = VERSIONS.iter().find(|(c, _)| c.eq_ignore_ascii_case(code))?;
    Some(format!("{name}{version}.bdic"))
}

/// Chromium's folder for dictionaries.
pub fn dictionaries_dir(profile: &Path) -> PathBuf {
    profile.join("Dictionaries")
}

/// Whether `bytes` start like a `.bdic` file (Chromium's "BDic" signature).
pub fn is_bdic(bytes: &[u8]) -> bool {
    bytes.len() > 16 && bytes.starts_with(b"BDic")
}

/// The dictionaries (codes) whose file is in the profile.
pub fn installed(profile: &Path) -> Vec<String> {
    let dir = dictionaries_dir(profile);
    VERSIONS
        .iter()
        .filter(|(code, _)| file_name(code).is_some_and(|f| dir.join(f).is_file()))
        .map(|(code, _)| (*code).to_owned())
        .collect()
}

/// What Chromium may be given: the wanted dictionaries that are installed. Everything else
/// would make Chromium download it by itself.
pub fn usable(wanted: &[String], installed: &[String]) -> Vec<String> {
    wanted.iter().filter(|w| installed.iter().any(|i| i == *w)).cloned().collect()
}

/// A dictionary file from an installed Chromium or Chrome (`sources` are folders relative to
/// `home`); returns the folder it came from.
pub fn import_local(home: &Path, sources: &[String], code: &str, profile: &Path) -> Result<String, String> {
    let file = file_name(code).ok_or_else(|| format!("no dictionary for {code}"))?;
    for source in sources {
        let from = home.join(source).join(&file);
        let Ok(bytes) = std::fs::read(&from) else { continue };
        if !is_bdic(&bytes) {
            continue;
        }
        store(profile, &file, &bytes)?;
        return Ok(source.clone());
    }
    Err(format!("no installed Chromium or Chrome has {file}"))
}

/// Why a download did not happen.
#[derive(Debug, PartialEq, Eq)]
pub enum DownloadError {
    /// `spellcheck.download_dictionaries` is `never`.
    Disabled,
    Failed(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => f.write_str("downloads are switched off (spellcheck.download_dictionaries)"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

/// The address of a dictionary file: the host's folder and the file name in lower case.
pub fn download_url(base: &str, file: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), file.to_ascii_lowercase())
}

/// Downloads the dictionary `code` into the profile. Only ever called for a click on a
/// Download button. Blocking: run it on a thread.
pub fn download(config: &Spellcheck, code: &str, profile: &Path) -> Result<(), DownloadError> {
    if config.download_dictionaries == DictionaryDownload::Never {
        return Err(DownloadError::Disabled);
    }
    let file = file_name(code).ok_or_else(|| DownloadError::Failed(format!("no dictionary for {code}")))?;
    let url = download_url(&config.dictionary_url, &file);
    if !url.starts_with("https://") && !is_local(&url) {
        return Err(DownloadError::Failed("dictionaries are only fetched over https".into()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(u64::from(config.download_timeout_secs.max(1)))))
        .user_agent(concat!("Axion/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent.get(&url).call().map_err(|e| DownloadError::Failed(e.to_string()))?;
    let limit = u64::from(config.max_dictionary_kb) * 1024;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| DownloadError::Failed(e.to_string()))?;
    if !is_bdic(&bytes) {
        return Err(DownloadError::Failed(format!("{file} is not a dictionary")));
    }
    store(profile, &file, &bytes).map_err(DownloadError::Failed)
}

/// A plain-http address on this computer (a test host; `dictionary_url` may point there).
fn is_local(url: &str) -> bool {
    ["http://127.0.0.1", "http://localhost", "http://[::1]"].iter().any(|p| url.starts_with(p))
}

/// Writes a dictionary file (through a temporary file: Chromium never sees half of it).
fn store(profile: &Path, file: &str, bytes: &[u8]) -> Result<(), String> {
    let dir = dictionaries_dir(profile);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("{file}.part"));
    std::fs::write(&part, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&part, dir.join(file)).map_err(|e| e.to_string())
}

/// Copies the dictionaries of the main profile into the profile of an extra window.
pub fn share_with_window(main: &Path, window: &Path) {
    let from = dictionaries_dir(main);
    let to = dictionaries_dir(window);
    let Ok(entries) = std::fs::read_dir(&from) else { return };
    let _ = std::fs::create_dir_all(&to);
    for entry in entries.flatten() {
        let target = to.join(entry.file_name());
        if !target.exists() {
            let _ = std::fs::copy(entry.path(), target);
        }
    }
}

/// What the dictionary rows of Settings show for a language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DictState {
    Installed,
    Missing,
    /// A download or copy is running.
    Working,
    /// The last try failed (why).
    Failed(String),
}

/// A language of the dictionary list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictRow {
    pub code: String,
    pub state: DictState,
}

/// A word the custom dictionary takes (letters, apostrophes, hyphens; at most 64 characters).
pub fn valid_word(word: &str) -> bool {
    crate::settings::valid_word(word)
}

/// The words of Chromium's `Custom Dictionary.txt` for `words`, with its checksum line.
/// Chromium reads the file at start; a file whose checksum does not match is thrown away.
pub fn custom_dictionary_file(words: &[String]) -> String {
    let mut out = String::new();
    let mut sum_of = Vec::new();
    // Sorted, like Chromium keeps (and writes) them; the checksum covers each word and its newline.
    let words: std::collections::BTreeSet<&String> = words.iter().filter(|w| valid_word(w)).collect();
    for word in words {
        sum_of.extend_from_slice(word.as_bytes());
        sum_of.push(b'\n');
        out.push_str(word);
        out.push('\n');
    }
    let sum: String = md5(&sum_of).iter().map(|b| format!("{b:02x}")).collect();
    out.push_str(&format!("checksum_v1 = {sum}\n"));
    out
}

/// Writes Chromium's `Custom Dictionary.txt` from Axion's own list of words (in a profile's
/// `Default` folder). Chromium reads it when it starts; whatever it added by itself during the
/// last run (words ignored for the session, words of a private tab) is gone.
pub fn write_custom_dictionary(profile: &Path, words: &[String]) {
    let dir = profile.join("Default");
    let file = dir.join("Custom Dictionary.txt");
    let text = custom_dictionary_file(words);
    let text = text.trim_end();
    if std::fs::read_to_string(&file).is_ok_and(|old| old.trim_end() == text) {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, text)) {
        tracing::warn!("writing the custom dictionary failed: {e}");
    }
}

/// MD5 (RFC 1321): the only digest Chromium's custom dictionary file uses.
#[allow(clippy::chunks_exact_to_as_chunks)] // plain slices keep the RFC 1321 steps readable
fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 16] = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
    let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
    let mut state: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend((data.len() as u64).wrapping_mul(8).to_le_bytes());
    for block in message.chunks_exact(64) {
        let m: Vec<u32> =
            block.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let rotated =
                a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]).rotate_left(S[(i / 16) * 4 + i % 4]);
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(rotated);
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }
    let mut out = [0u8; 16];
    for (chunk, word) in out.chunks_exact_mut(4).zip(state) {
        chunk.copy_from_slice(&word.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_carry_chromiums_version() {
        assert_eq!(file_name("en-US").as_deref(), Some("en-US-10-2.bdic"));
        assert_eq!(file_name("de-de").as_deref(), Some("de-DE-3-0.bdic"));
        assert_eq!(file_name("xx-XX"), None);
    }

    #[test]
    fn only_installed_dictionaries_reach_chromium() {
        let wanted = vec!["de-DE".to_owned(), "fr-FR".to_owned()];
        let installed = vec!["fr-FR".to_owned(), "en-US".to_owned()];
        assert_eq!(usable(&wanted, &installed), ["fr-FR"]);
        assert!(usable(&wanted, &[]).is_empty());
    }

    #[test]
    fn urls_use_lower_case_file_names() {
        assert_eq!(
            download_url("https://host/dict/", "en-US-10-2.bdic"),
            "https://host/dict/en-us-10-2.bdic"
        );
    }

    #[test]
    fn a_dictionary_must_look_like_one() {
        assert!(!is_bdic(b"<html>not found</html>"));
        let mut file = b"BDic".to_vec();
        file.extend([0u8; 32]);
        assert!(is_bdic(&file));
    }

    #[test]
    fn import_finds_the_file_in_a_source_and_installs_it() {
        let home = tempfile::tempdir().unwrap();
        let profile = tempfile::tempdir().unwrap();
        let source = home.path().join(".config/chromium/Dictionaries");
        std::fs::create_dir_all(&source).unwrap();
        let mut file = b"BDic".to_vec();
        file.extend([1u8; 40]);
        std::fs::write(source.join("de-DE-3-0.bdic"), &file).unwrap();
        let sources =
            vec![".config/google-chrome/Dictionaries".to_owned(), ".config/chromium/Dictionaries".to_owned()];
        assert!(import_local(home.path(), &sources, "en-US", profile.path()).is_err());
        assert_eq!(import_local(home.path(), &sources, "de-DE", profile.path()).unwrap(), sources[1]);
        assert_eq!(installed(profile.path()), ["de-DE"]);
    }

    #[test]
    fn downloads_can_be_switched_off() {
        let config = Spellcheck { download_dictionaries: DictionaryDownload::Never, ..Spellcheck::default() };
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(download(&config, "en-US", dir.path()), Err(DownloadError::Disabled));
    }

    #[test]
    fn md5_matches_the_reference_values() {
        let hex = |d: &[u8]| md5(d).iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        // The checksum Chromium wrote for the one word "teh" (and its newline).
        assert_eq!(hex(b"teh\n"), "8572165aa79055917ba1d2ddfbed2f6e");
        assert_eq!(hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn the_custom_dictionary_file_is_written_from_the_list() {
        let dir = tempfile::tempdir().unwrap();
        write_custom_dictionary(dir.path(), &["teh".to_owned()]);
        let text = std::fs::read_to_string(dir.path().join("Default/Custom Dictionary.txt")).unwrap();
        assert_eq!(text, "teh\nchecksum_v1 = 8572165aa79055917ba1d2ddfbed2f6e");
        // A word taken out of the list is gone from the file.
        write_custom_dictionary(dir.path(), &[]);
        let text = std::fs::read_to_string(dir.path().join("Default/Custom Dictionary.txt")).unwrap();
        assert!(text.starts_with("checksum_v1 = ") && !text.contains("teh"));
    }

    #[test]
    fn the_custom_dictionary_has_a_checksum_of_its_words() {
        let text =
            custom_dictionary_file(&["Axion".to_owned(), "bad word!".to_owned(), "Kubernetes".to_owned()]);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(&lines[..2], ["Axion", "Kubernetes"]);
        // Order and duplicates do not matter.
        assert_eq!(text, custom_dictionary_file(&["Kubernetes".into(), "Axion".into(), "Axion".into()]));
        assert!(lines[2].starts_with("checksum_v1 = ") && lines[2].len() == "checksum_v1 = ".len() + 32);
        assert_eq!(custom_dictionary_file(&[]).lines().count(), 1);
    }
}

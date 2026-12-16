//! The desktop's file chooser for pages' `<input type=file>` and save dialogs: the XDG desktop
//! portal's `FileChooser` (it also works for sandboxed and Wayland apps, and looks like every
//! other app's chooser). The portal call blocks until the user decides, so it runs on a thread;
//! the answer is polled from the browser's frame loop.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use axion_engine::dialogs::{FileChooserMode, FileChooserRequest, describe_accept};
use axion_i18n::{tr, tr_fmt};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedValue, Value};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";

/// What the chooser answered.
pub type Chosen = Option<Vec<PathBuf>>;

/// The chooser's answer to the browser.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub chosen: Chosen,
    /// There is no file dialog on this system and the file goes to the suggested path instead
    /// (`downloads.save_without_dialog`): the browser tells the user where it went.
    pub fallback: bool,
}

/// Opens the chooser for `request` on a thread of its own; the answer arrives on the returned
/// receiver. `wake` rouses the event loop when it does. `save_without_dialog` lets a save
/// request that cannot be asked (no portal, no native dialog) use its suggested path.
pub fn spawn(
    request: FileChooserRequest,
    save_without_dialog: bool,
    wake: Option<axion_engine::cef::Waker>,
) -> Receiver<Answer> {
    let (send, receive) = channel();
    let started = std::thread::Builder::new()
        .name("file-chooser".into())
        .spawn(move || respond(&send, wake.as_ref(), &request, save_without_dialog));
    if let Err(e) = started {
        tracing::warn!("file chooser thread failed: {e}");
    }
    receive
}

fn respond(
    send: &Sender<Answer>,
    wake: Option<&axion_engine::cef::Waker>,
    request: &FileChooserRequest,
    save_without_dialog: bool,
) {
    // Test aid: `AXION_FILE_CHOOSER_ANSWER=/path` answers every chooser with that path, so a
    // capture run can save a file without a desktop dialog.
    // `AXION_FILE_CHOOSER_DELAY_MS=N` waits first, like a user typing a name.
    if let Some(ms) = std::env::var("AXION_FILE_CHOOSER_DELAY_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    let answer = if let Some(path) = std::env::var_os("AXION_FILE_CHOOSER_ANSWER") {
        Answer { chosen: Some(vec![PathBuf::from(path)]), fallback: false }
    } else if std::env::var_os("AXION_FILE_CHOOSER_UNAVAILABLE").is_some() {
        // Test aid: behave as on a system without any file dialog.
        tracing::warn!("no file chooser is available: AXION_FILE_CHOOSER_UNAVAILABLE is set");
        unavailable(request, save_without_dialog)
    } else {
        match ask(request) {
            Ok(chosen) => Answer { chosen, fallback: false },
            Err(e) => {
                tracing::warn!("no file chooser is available: {e}");
                unavailable(request, save_without_dialog)
            }
        }
    };
    let _ = send.send(answer);
    if let Some(wake) = wake {
        wake.wake();
    }
}

/// What a request gets when it cannot be asked: a save goes to its suggested path (when the
/// setting allows), everything else is cancelled.
fn unavailable(request: &FileChooserRequest, save_without_dialog: bool) -> Answer {
    let suggested = request.default_path.trim();
    if save_without_dialog && request.mode == FileChooserMode::Save && !suggested.is_empty() {
        tracing::info!(path = suggested, "saving without a file dialog");
        return Answer { chosen: Some(vec![PathBuf::from(suggested)]), fallback: true };
    }
    Answer { chosen: None, fallback: false }
}

#[cfg(not(windows))]
fn ask(request: &FileChooserRequest) -> Result<Chosen, String> {
    portal(request).map_err(|e| e.to_string())
}

/// Windows: the Common Item Dialog (`platform::filedialog`).
#[cfg(windows)]
fn ask(request: &FileChooserRequest) -> Result<Chosen, String> {
    use crate::platform::filedialog::{Filter, Kind, Spec, run};
    let suggested = std::path::Path::new(&request.default_path);
    let name = suggested.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = match request.mode {
        FileChooserMode::Save => suggested.parent().map(PathBuf::from).filter(|f| f.is_dir()),
        _ => None,
    };
    let spec = Spec {
        kind: match request.mode {
            FileChooserMode::Save => Kind::Save,
            FileChooserMode::OpenFolder => Kind::Folder,
            FileChooserMode::OpenMultiple => Kind::OpenMultiple,
            FileChooserMode::Open => Kind::Open,
        },
        title: if request.title.is_empty() {
            match request.mode {
                FileChooserMode::Save => tr("Save File"),
                FileChooserMode::OpenFolder => tr("Choose Folder"),
                _ => tr("Choose File"),
            }
            .to_owned()
        } else {
            request.title.clone()
        },
        filters: windows_filters(&request.accept, &name)
            .into_iter()
            .map(|(label, globs)| Filter { label, globs })
            .collect(),
        name,
        folder,
        all_files: tr("All files").to_owned(),
    };
    let paths = run(&spec)?;
    Ok((!paths.is_empty()).then_some(paths))
}

/// The extensions a MIME type stands for (the page's `accept="image/*"` becomes a filter).
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn mime_extensions(mime: &str) -> &'static [&'static str] {
    match mime {
        "image/*" => &["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "svg", "ico"],
        "video/*" => &["mp4", "webm", "mkv", "mov", "avi", "m4v", "ogv"],
        "audio/*" => &["mp3", "ogg", "oga", "wav", "flac", "m4a", "opus", "aac"],
        "text/*" => &["txt", "csv", "md", "html", "htm", "css", "js", "json", "xml"],
        "image/png" => &["png"],
        "image/jpeg" => &["jpg", "jpeg"],
        "image/gif" => &["gif"],
        "image/webp" => &["webp"],
        "image/svg+xml" => &["svg"],
        "application/pdf" => &["pdf"],
        "application/json" => &["json"],
        "application/zip" => &["zip"],
        "text/plain" => &["txt"],
        "text/html" => &["html", "htm"],
        "text/csv" => &["csv"],
        "video/mp4" => &["mp4"],
        "video/webm" => &["webm"],
        "audio/mpeg" => &["mp3"],
        _ => &[],
    }
}

/// The file type list of a native dialog for an accept list: one entry for the whole list
/// (labelled like the portal's) or, for a save without an accept list, one for the suggested
/// name's extension. Entries are `(label, globs)`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn windows_filters(accept: &[String], name: &str) -> Vec<(String, Vec<String>)> {
    let mut globs: Vec<String> = Vec::new();
    for entry in accept.iter().map(|a| a.trim()).filter(|a| !a.is_empty()) {
        let found: Vec<String> = match entry.strip_prefix('.') {
            Some(ext) => vec![format!("*.{ext}")],
            None => mime_extensions(entry).iter().map(|e| format!("*.{e}")).collect(),
        };
        for glob in found {
            if !globs.contains(&glob) {
                globs.push(glob);
            }
        }
    }
    if globs.is_empty() {
        let ext = name.rsplit_once('.').filter(|(stem, e)| !stem.is_empty() && !e.is_empty()).map(|(_, e)| e);
        let Some(ext) = ext else { return Vec::new() };
        return vec![(tr_fmt!("{ext} file", ext = ext.to_ascii_uppercase()), vec![format!("*.{ext}")])];
    }
    let label = describe_accept(accept);
    let label = if label.is_empty() { tr("Supported files").to_owned() } else { label };
    vec![(label, globs)]
}

/// The portal's name filter for an accept list: `(label, [(0 = glob, 1 = MIME type), pattern])`.
pub fn filter_of(accept: &[String]) -> Option<(String, Vec<(u32, String)>)> {
    let patterns: Vec<(u32, String)> = accept
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .map(|a| match a.strip_prefix('.') {
            Some(ext) => (0, format!("*.{ext}")),
            None => (1, a.to_owned()),
        })
        .collect();
    if patterns.is_empty() {
        return None;
    }
    let label = describe_accept(accept);
    let label = if label.is_empty() { tr("Supported files").to_owned() } else { label };
    Some((label, patterns))
}

/// `file:///a%20b` -> `/a b`.
#[cfg_attr(windows, allow(dead_code))]
fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = rest.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8_lossy(&out).into_owned()))
}

#[cfg_attr(windows, allow(dead_code))]
fn portal(request: &FileChooserRequest) -> zbus::Result<Chosen> {
    let connection = Connection::session()?;
    let millis = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis());
    let token = format!("axion_page_{}_{millis}", std::process::id());
    let sender =
        connection.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let handle = format!("{PORTAL_PATH}/request/{sender}/{token}");
    // Subscribe before asking, so the answer can't be missed.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")?
        .member("Response")?
        .path(handle.as_str())?
        .build();
    let mut responses = MessageIterator::for_match_rule(rule, &connection, Some(1))?;
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("modal", Value::from(true));
    let title = if request.title.is_empty() {
        match request.mode {
            FileChooserMode::Save => tr("Save File"),
            FileChooserMode::OpenFolder => tr("Choose Folder"),
            _ => tr("Choose File"),
        }
        .to_owned()
    } else {
        request.title.clone()
    };
    let method = match request.mode {
        FileChooserMode::Save => {
            let name = std::path::Path::new(&request.default_path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            options.insert("current_name", Value::from(name));
            "SaveFile"
        }
        FileChooserMode::OpenFolder => {
            options.insert("directory", Value::from(true));
            "OpenFile"
        }
        FileChooserMode::OpenMultiple => {
            options.insert("multiple", Value::from(true));
            "OpenFile"
        }
        FileChooserMode::Open => "OpenFile",
    };
    if request.mode != FileChooserMode::OpenFolder
        && request.mode != FileChooserMode::Save
        && let Some(filter) = filter_of(&request.accept)
    {
        options.insert("filters", Value::from(vec![filter]));
    }
    connection.call_method(
        Some(PORTAL),
        PORTAL_PATH,
        Some("org.freedesktop.portal.FileChooser"),
        method,
        &("", title.as_str(), options),
    )?;
    // The first (only) answer: 0 = chosen, otherwise cancelled.
    let Some(message) = responses.next() else { return Ok(None) };
    let (code, results): (u32, HashMap<String, OwnedValue>) = message?.body().deserialize()?;
    if code != 0 {
        return Ok(None);
    }
    let Some(uris) = results.get("uris") else { return Ok(None) };
    let Value::Array(uris) = &**uris else { return Ok(None) };
    let paths: Vec<PathBuf> = uris
        .iter()
        .filter_map(|uri| match uri {
            Value::Str(uri) => uri_path(uri.as_str()),
            _ => None,
        })
        .collect();
    Ok((!paths.is_empty()).then_some(paths))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_decode() {
        assert_eq!(uri_path("file:///home/a%20b/c.txt"), Some(PathBuf::from("/home/a b/c.txt")));
        assert_eq!(uri_path("https://x"), None);
    }

    fn request(mode: FileChooserMode, default_path: &str) -> FileChooserRequest {
        FileChooserRequest {
            mode,
            title: String::new(),
            default_path: default_path.into(),
            accept: Vec::new(),
        }
    }

    #[test]
    fn a_save_without_a_dialog_uses_the_suggested_path() {
        let save = request(FileChooserMode::Save, "/home/a/Downloads/x.zip");
        let answer = unavailable(&save, true);
        assert_eq!(answer.chosen, Some(vec![PathBuf::from("/home/a/Downloads/x.zip")]));
        assert!(answer.fallback);
        // Switched off, nothing suggested, or not a save: cancelled as before.
        assert_eq!(unavailable(&save, false), Answer { chosen: None, fallback: false });
        assert_eq!(unavailable(&request(FileChooserMode::Save, " "), true).chosen, None);
        assert_eq!(unavailable(&request(FileChooserMode::Open, "/x"), true).chosen, None);
    }

    #[test]
    fn native_dialog_filters() {
        let (label, globs) = windows_filters(&[".png".into(), "image/webp".into()], "")[0].clone();
        assert_eq!(label, "PNG, WEBP");
        assert_eq!(globs, ["*.png", "*.webp"]);
        let images = &windows_filters(&["image/*".into()], "")[0].1;
        assert!(images.contains(&"*.jpg".to_owned()) && images.len() > 5);
        // A save with no accept list filters on the suggested name's extension.
        let by_name = windows_filters(&[], "report.pdf");
        assert_eq!(by_name[0].1, ["*.pdf"]);
        assert!(windows_filters(&[], "README").is_empty());
        assert!(windows_filters(&[], ".hidden").is_empty());
    }

    #[test]
    fn accept_lists_become_portal_filters() {
        assert_eq!(filter_of(&[]), None);
        assert_eq!(filter_of(&["".into()]), None);
        let (label, patterns) = filter_of(&[".png".into(), "image/webp".into()]).unwrap();
        assert_eq!(label, "PNG, WEBP");
        assert_eq!(patterns, vec![(0, "*.png".to_owned()), (1, "image/webp".to_owned())]);
    }
}

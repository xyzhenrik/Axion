//! The desktop's file chooser for pages' `<input type=file>` and save dialogs: the XDG desktop
//! portal's `FileChooser` (it also works for sandboxed and Wayland apps, and looks like every
//! other app's chooser). The portal call blocks until the user decides, so it runs on a thread;
//! the answer is polled from the browser's frame loop.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use axion_engine::dialogs::{FileChooserMode, FileChooserRequest, describe_accept};
use axion_i18n::tr;
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedValue, Value};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";

/// What the chooser answered.
pub type Chosen = Option<Vec<PathBuf>>;

/// Opens the chooser for `request` on a thread of its own; the answer arrives on the returned
/// receiver (`None`: cancelled or no portal). `wake` rouses the event loop when it does.
pub fn spawn(request: FileChooserRequest, wake: Option<axion_engine::cef::Waker>) -> Receiver<Chosen> {
    let (send, receive) = channel();
    let started = std::thread::Builder::new()
        .name("file-chooser".into())
        .spawn(move || respond(&send, wake.as_ref(), &request));
    if let Err(e) = started {
        tracing::warn!("file chooser thread failed: {e}");
    }
    receive
}

fn respond(send: &Sender<Chosen>, wake: Option<&axion_engine::cef::Waker>, request: &FileChooserRequest) {
    // Test aid: `AXION_FILE_CHOOSER_ANSWER=/path` answers every chooser with that path, so a
    // capture run can save a file without a desktop dialog.
    let chosen = if let Some(path) = std::env::var_os("AXION_FILE_CHOOSER_ANSWER") {
        Some(vec![PathBuf::from(path)])
    } else {
        match portal(request) {
            Ok(chosen) => chosen,
            Err(e) => {
                tracing::warn!("the file chooser portal is unavailable: {e}");
                None
            }
        }
    };
    let _ = send.send(chosen);
    if let Some(wake) = wake {
        wake.wake();
    }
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

    #[test]
    fn accept_lists_become_portal_filters() {
        assert_eq!(filter_of(&[]), None);
        assert_eq!(filter_of(&["".into()]), None);
        let (label, patterns) = filter_of(&[".png".into(), "image/webp".into()]).unwrap();
        assert_eq!(label, "PNG, WEBP");
        assert_eq!(patterns, vec![(0, "*.png".to_owned()), (1, "image/webp".to_owned())]);
    }
}

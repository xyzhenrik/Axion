//! Chromium's questions to the user (JavaScript dialogs, "leave this page?", file choosers)
//! and the store that keeps every waiting callback (also of the request handler's logins and
//! certificate errors, see `request.rs`) until the browser answers.
//!
//! Off-screen browsers have no dialogs of their own: Alloy's default would open a native
//! window that has no parent here, so every one of these handlers reports the question as an
//! [`EngineEvent::Dialog`] and returns "handled". All of it runs on the browser process's UI
//! thread (our main thread), so plain thread-local state is enough.

use std::cell::RefCell;
use std::collections::HashMap;

use cef::sys::{cef_file_dialog_mode_t as file_mode, cef_jsdialog_type_t as js_type};
use cef::*;

use super::client::ViewContext;
use crate::dialogs::{
    DialogAnswer, DialogId, DialogRequest, FileChooserMode, FileChooserRequest, JsDialogKind,
};
use crate::{EngineEvent, ViewId};

/// A callback waiting for the browser's answer.
pub(super) enum Waiting {
    Js(JsdialogCallback),
    File(FileDialogCallback),
    Auth(AuthCallback),
    Certificate(Callback),
    ClientCertificate { callback: SelectClientCertificateCallback, certs: Vec<X509Certificate> },
}

struct Entry {
    view: ViewId,
    /// CEF's identifier of the browser that asked (to withdraw a view's questions together).
    browser_id: i32,
    waiting: Waiting,
}

#[derive(Default)]
struct Store {
    entries: RefCell<HashMap<u64, Entry>>,
}

/// Question ids: shared with the network thread (see `request::challenge`).
static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(super) fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

thread_local! {
    static STORE: Store = Store::default();
}

/// Keeps `waiting` and returns the event that reports `request` (the caller queues it).
pub(super) fn raise(
    view: ViewId,
    browser_id: i32,
    request: DialogRequest,
    waiting: Waiting,
) -> (i32, EngineEvent) {
    let id = next_id();
    STORE.with(|s| s.entries.borrow_mut().insert(id, Entry { view, browser_id, waiting }));
    (browser_id, EngineEvent::Dialog { view, id: DialogId(id), request })
}

/// Answers a waiting question (nothing happens for one that is gone, of another view, or
/// answered with the wrong kind of answer, which counts as a refusal).
///
/// Returns an address to load again (a login the site asked for was given).
pub(super) fn answer(view: ViewId, id: DialogId, answer: DialogAnswer) -> Option<String> {
    if let Some(url) = super::request::answer_challenge(view, id, &answer) {
        return url;
    }
    let entry = STORE.with(|s| {
        let mut entries = s.entries.borrow_mut();
        match entries.get(&id.0) {
            Some(e) if e.view == view => entries.remove(&id.0),
            _ => None,
        }
    });
    // Called with the store released: continuing can make Chromium ask again.
    let entry = entry?;
    match (entry.waiting, answer) {
        (Waiting::Js(callback), DialogAnswer::Js { ok, text }) => {
            callback.cont(ok.into(), Some(&text.as_str().into()));
        }
        (Waiting::Js(callback), _) => callback.cont(0, Some(&"".into())),
        (Waiting::File(callback), DialogAnswer::Files(Some(paths))) if !paths.is_empty() => {
            let mut list = CefStringList::new();
            for path in paths {
                list.append(&path.to_string_lossy());
            }
            callback.cont(Some(&mut list));
        }
        (Waiting::File(callback), _) => callback.cancel(),
        (Waiting::Auth(callback), DialogAnswer::Auth(Some((user, password)))) => {
            callback.cont(Some(&user.as_str().into()), Some(&password.as_str().into()));
        }
        (Waiting::Auth(callback), _) => callback.cancel(),
        (Waiting::Certificate(callback), DialogAnswer::Proceed(true)) => callback.cont(),
        (Waiting::Certificate(callback), _) => callback.cancel(),
        (Waiting::ClientCertificate { callback, mut certs }, DialogAnswer::ClientCertificate(Some(i)))
            if i < certs.len() =>
        {
            callback.select(Some(&mut certs[i]));
        }
        (Waiting::ClientCertificate { callback, .. }, _) => callback.select(None),
    }
    None
}

/// The browser's questions of `view` are void (the page closed or was discarded): dropped
/// without an answer (Chromium cancels what it still waits for itself).
///
/// A file chooser is cancelled explicitly: a download's "save as" waits on it, and Chromium
/// does not always notice that the page went away, which left the download open forever.
pub(super) fn drop_view(view: ViewId) {
    let gone = STORE.with(|s| take_where(&mut s.entries.borrow_mut(), |e| e.view == view));
    // Called with the store released: cancelling can make Chromium answer at once.
    cancel_files(gone.into_iter().map(|(_, e)| e.waiting));
}

/// Removes the entries `pick` selects and returns them.
fn take_where(entries: &mut HashMap<u64, Entry>, pick: impl Fn(&Entry) -> bool) -> Vec<(u64, Entry)> {
    let ids: Vec<u64> = entries.iter().filter(|(_, e)| pick(e)).map(|(id, _)| *id).collect();
    ids.into_iter().filter_map(|id| entries.remove(&id).map(|e| (id, e))).collect()
}

fn cancel_files(waiting: impl Iterator<Item = Waiting>) {
    for w in waiting {
        if let Waiting::File(callback) = w {
            tracing::debug!("a file chooser's page went away: cancelling its callback");
            callback.cancel();
        }
    }
}

/// Withdraws the JavaScript dialogs and file choosers of a browser (its page navigated).
fn withdraw(browser_id: i32, view: ViewId) -> Vec<(i32, EngineEvent)> {
    let gone = STORE.with(|s| {
        take_where(&mut s.entries.borrow_mut(), |e| {
            e.browser_id == browser_id && matches!(e.waiting, Waiting::Js(_) | Waiting::File(_))
        })
    });
    let mut events = Vec::new();
    let mut files = Vec::new();
    for (id, entry) in gone {
        events.push((browser_id, EngineEvent::DialogCancelled { view, id: DialogId(id) }));
        files.push(entry.waiting);
    }
    cancel_files(files.into_iter());
    events
}

wrap_jsdialog_handler! {
    pub(super) struct JsDialogHandlerBuilder {
        ctx: ViewContext,
    }

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            _suppress_message: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let (Some(browser), Some(callback)) = (browser, callback) else { return 0 };
            if self.ctx.devtools {
                return 0;
            }
            let kind = match *dialog_type.as_ref() {
                js_type::JSDIALOGTYPE_ALERT => JsDialogKind::Alert,
                js_type::JSDIALOGTYPE_CONFIRM => JsDialogKind::Confirm,
                _ => JsDialogKind::Prompt,
            };
            let text = |s: Option<&CefString>| s.map(ToString::to_string).unwrap_or_default();
            let request = DialogRequest::Js {
                origin: text(origin_url),
                kind,
                message: text(message_text),
                default_text: text(default_prompt_text),
            };
            let event = raise(self.ctx.view, browser.identifier(), request, Waiting::Js(callback.clone()));
            self.ctx.shared.events.borrow_mut().push(event);
            1
        }

        fn on_before_unload_dialog(
            &self,
            browser: Option<&mut Browser>,
            message_text: Option<&CefString>,
            is_reload: ::std::os::raw::c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> ::std::os::raw::c_int {
            let (Some(browser), Some(callback)) = (browser, callback) else { return 0 };
            let request = DialogRequest::Js {
                origin: String::new(),
                kind: JsDialogKind::BeforeUnload { reload: is_reload != 0 },
                message: message_text.map(ToString::to_string).unwrap_or_default(),
                default_text: String::new(),
            };
            let event = raise(self.ctx.view, browser.identifier(), request, Waiting::Js(callback.clone()));
            self.ctx.shared.events.borrow_mut().push(event);
            1
        }

        fn on_reset_dialog_state(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let events = withdraw(browser.identifier(), self.ctx.view);
            self.ctx.shared.events.borrow_mut().extend(events);
        }
    }
}

wrap_dialog_handler! {
    pub(super) struct FileDialogHandlerBuilder {
        ctx: ViewContext,
    }

    impl DialogHandler {
        fn on_file_dialog(
            &self,
            browser: Option<&mut Browser>,
            mode: FileDialogMode,
            title: Option<&CefString>,
            default_file_path: Option<&CefString>,
            accept_filters: Option<&mut CefStringList>,
            accept_extensions: Option<&mut CefStringList>,
            _accept_descriptions: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> ::std::os::raw::c_int {
            let (Some(browser), Some(callback)) = (browser, callback) else { return 0 };
            // The type is the low byte; the rest are flags (overwrite prompt, read only ...).
            let kind = match *mode.as_ref() as u32 & 0xff {
                x if x == file_mode::FILE_DIALOG_OPEN_MULTIPLE as u32 => FileChooserMode::OpenMultiple,
                x if x == file_mode::FILE_DIALOG_OPEN_FOLDER as u32 => FileChooserMode::OpenFolder,
                x if x == file_mode::FILE_DIALOG_SAVE as u32 => FileChooserMode::Save,
                _ => FileChooserMode::Open,
            };
            let mut accept = accept_filters.map(super::client::string_list).unwrap_or_default();
            for extension in accept_extensions.map(super::client::string_list).unwrap_or_default() {
                if !accept.contains(&extension) {
                    accept.push(extension);
                }
            }
            let request = DialogRequest::FileChooser(FileChooserRequest {
                mode: kind,
                title: title.map(ToString::to_string).unwrap_or_default(),
                default_path: default_file_path.map(ToString::to_string).unwrap_or_default(),
                accept,
            });
            let event = raise(self.ctx.view, browser.identifier(), request, Waiting::File(callback.clone()));
            self.ctx.shared.events.borrow_mut().push(event);
            1
        }
    }
}

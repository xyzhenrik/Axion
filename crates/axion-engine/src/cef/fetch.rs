//! Requests through Chromium's own network stack (`CefURLRequest` on the profile's request
//! context), for the Playlist's downloads and its media view. They carry the browser's TLS
//! handshake, user agent, client hints, proxy settings and the profile's cookies (with the
//! `SameSite` rules), exactly like a request of a page; only the headers [`FetchRequest`] names
//! are added.
//!
//! Callable from any thread: the request is started on CEF's UI thread, and the response comes
//! back over a channel ([`crate::fetch::Fetch`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};

use cef::sys::{cef_referrer_policy_t, cef_thread_id_t, cef_urlrequest_flags_t, cef_urlrequest_status_t};
use cef::*;

use crate::fetch::{Fetch, FetchError, FetchEvent, FetchRequest};

/// Set once CEF is initialised (before that nothing can be posted).
static READY: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn ready() -> bool {
    READY.load(Ordering::Acquire)
}

pub(super) fn set_ready(ready: bool) {
    READY.store(ready, Ordering::Release);
}

thread_local! {
    /// The running requests (on the UI thread): a request is cancelled when its stream is dropped.
    static ACTIVE: RefCell<HashMap<u64, Urlrequest>> = RefCell::new(HashMap::new());
}

fn ui() -> ThreadId {
    ThreadId::from(cef_thread_id_t::TID_UI)
}

/// Starts `request` on the UI thread.
pub fn start(request: FetchRequest) -> Result<Fetch, FetchError> {
    if !READY.load(Ordering::Acquire) {
        return Err(FetchError::Unavailable);
    }
    let (tx, rx) = channel();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let cancel = Arc::new(AtomicBool::new(false));
    let mut task = StartTask::new(id, request, tx.clone(), Arc::clone(&cancel));
    if post_task(ui(), Some(&mut task)) != 1 {
        return Err(FetchError::Unavailable);
    }
    Ok(Fetch::new(
        rx,
        cancel,
        Box::new(move || {
            let mut task = CancelTask::new(id);
            let _ = post_task(ui(), Some(&mut task));
        }),
    ))
}

wrap_task! {
    struct StartTask {
        id: u64,
        request: FetchRequest,
        tx: Sender<FetchEvent>,
        cancel: Arc<AtomicBool>,
    }

    impl Task {
        fn execute(&self) {
            if self.cancel.load(Ordering::Relaxed) {
                let _ = self.tx.send(FetchEvent::Done(Err("cancelled".into())));
                return;
            }
            let Some(mut request) = request_create() else {
                let _ = self.tx.send(FetchEvent::Done(Err("no request".into())));
                return;
            };
            request.set_url(Some(&self.request.url.as_str().into()));
            request.set_method(Some(&"GET".into()));
            let mut map = CefStringMultimap::new();
            for (name, value) in &self.request.headers {
                if name.eq_ignore_ascii_case("referer") {
                    let policy = cef_referrer_policy_t::REFERRER_POLICY_NEVER_CLEAR_REFERRER.into();
                    request.set_referrer(Some(&value.as_str().into()), policy);
                } else {
                    map.append(name, value);
                }
            }
            request.set_header_map(Some(&mut map));
            let mut flags = cef_urlrequest_flags_t::UR_FLAG_STOP_ON_REDIRECT.0;
            if self.request.cookies {
                flags |= cef_urlrequest_flags_t::UR_FLAG_ALLOW_STORED_CREDENTIALS.0;
            }
            // CEF's flag enums are `u32` on Linux and `i32` on Windows.
            #[allow(clippy::unnecessary_cast)]
            request.set_flags(flags as i32);
            let mut client = FetchClient::new(
                self.id,
                self.tx.clone(),
                Arc::clone(&self.cancel),
                Arc::new(AtomicBool::new(false)),
            );
            let mut context = request_context_get_global_context();
            match urlrequest_create(Some(&mut request), Some(&mut client), context.as_mut()) {
                Some(running) => ACTIVE.with(|a| {
                    a.borrow_mut().insert(self.id, running);
                }),
                None => {
                    let _ = self.tx.send(FetchEvent::Done(Err("the request could not start".into())));
                }
            }
        }
    }
}

wrap_task! {
    struct CancelTask {
        id: u64,
    }

    impl Task {
        fn execute(&self) {
            ACTIVE.with(|a| {
                if let Some(running) = a.borrow().get(&self.id) {
                    running.cancel();
                }
            });
        }
    }
}

/// The head of the response: status and headers (also for a redirect that was not followed).
fn head_of(request: &Urlrequest) -> Option<FetchEvent> {
    let response = request.response()?;
    let mut map = CefStringMultimap::new();
    response.header_map(Some(&mut map));
    let mut headers = Vec::new();
    for (name, values) in map {
        for value in values {
            headers.push((name.to_ascii_lowercase(), value));
        }
    }
    if let Some(mime) = Some(CefString::from(&response.mime_type()).to_string()).filter(|m| !m.is_empty())
        && !headers.iter().any(|(k, _)| k == "content-type")
    {
        headers.push(("content-type".into(), mime));
    }
    let status = u16::try_from(response.status()).unwrap_or(0);
    Some(FetchEvent::Head { status, headers })
}

wrap_urlrequest_client! {
    struct FetchClient {
        id: u64,
        tx: Sender<FetchEvent>,
        cancel: Arc<AtomicBool>,
        head_sent: Arc<AtomicBool>,
    }

    impl UrlrequestClient {
        fn on_download_data(&self, request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            let Some(request) = request else { return };
            if self.cancel.load(Ordering::Relaxed) {
                request.cancel();
                return;
            }
            if !self.head_sent.swap(true, Ordering::Relaxed)
                && let Some(head) = head_of(request)
            {
                let _ = self.tx.send(head);
            }
            if data.is_null() || data_length == 0 {
                return;
            }
            // SAFETY: CEF passes `data_length` readable bytes at `data` for the duration of the
            // call; they are copied before it returns.
            let bytes = unsafe { std::slice::from_raw_parts(data, data_length) }.to_vec();
            if self.tx.send(FetchEvent::Data(bytes)).is_err() {
                // Nobody reads any more.
                request.cancel();
            }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let id = self.id;
            let Some(request) = request else { return };
            if !self.head_sent.swap(true, Ordering::Relaxed)
                && request.request_status().as_ref() == &cef_urlrequest_status_t::UR_SUCCESS
                && let Some(head) = head_of(request)
            {
                let _ = self.tx.send(head);
            }
            let outcome = if request.request_status().as_ref() == &cef_urlrequest_status_t::UR_SUCCESS {
                Ok(())
            } else {
                Err(format!("{:?}", request.request_error()))
            };
            let _ = self.tx.send(FetchEvent::Done(outcome));
            ACTIVE.with(|a| {
                a.borrow_mut().remove(&id);
            });
        }
    }
}

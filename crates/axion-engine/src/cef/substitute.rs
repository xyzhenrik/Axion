//! The answer to a request a `$redirect=` rule replaced: a stand-in for the blocked ad script,
//! image or video, made up here instead of fetched. It is a plain `200` with the stand-in's type
//! and the headers that let any page use it (the real ad server would have answered the
//! page's CORS and resource-policy checks the same way), and nothing is cached.

use std::sync::{Arc, Mutex, PoisonError};

use cef::*;

use crate::Substitute;

/// What the request said that the answer depends on.
pub(super) struct Asked {
    /// The `Origin` header (cross-origin `fetch`/XHR send it).
    pub origin: String,
    pub method: String,
}

pub(super) fn handler(substitute: Substitute, asked: Asked) -> ResourceHandler {
    SubstituteBuilder::new(substitute, asked.origin, asked.method, Arc::new(Mutex::new(0)))
}

wrap_resource_handler! {
    struct SubstituteBuilder {
        substitute: Substitute,
        origin: String,
        method: String,
        // Bytes of the body already read.
        offset: Arc<Mutex<usize>>,
    }

    impl ResourceHandler {
        fn open(
            &self,
            _request: Option<&mut Request>,
            handle_request: Option<&mut ::std::os::raw::c_int>,
            _callback: Option<&mut Callback>,
        ) -> ::std::os::raw::c_int {
            // Everything is ready: continue at once.
            if let Some(handle_request) = handle_request {
                *handle_request = 1;
            }
            1
        }

        fn response_headers(
            &self,
            response: Option<&mut Response>,
            response_length: Option<&mut i64>,
            _redirect_url: Option<&mut CefString>,
        ) {
            let Some(response) = response else { return };
            let mime = self.substitute.mime.as_str();
            response.set_status(200);
            response.set_mime_type(Some(&mime.into()));
            if mime.starts_with("text/") || mime == "application/json" || mime.ends_with("javascript") {
                response.set_charset(Some(&"utf-8".into()));
            }
            let set = |name: &str, value: &str| {
                response.set_header_by_name(Some(&name.into()), Some(&value.into()), 1);
            };
            // Readable by whoever asked: a credentialed request needs the origin named, not `*`.
            if self.origin.is_empty() || self.origin == "null" {
                set("Access-Control-Allow-Origin", "*");
            } else {
                set("Access-Control-Allow-Origin", &self.origin);
                set("Access-Control-Allow-Credentials", "true");
                set("Vary", "Origin");
            }
            if self.method.eq_ignore_ascii_case("OPTIONS") {
                set("Access-Control-Allow-Methods", "GET, POST, HEAD, OPTIONS");
                set("Access-Control-Allow-Headers", "*");
            }
            set("Access-Control-Expose-Headers", "*");
            set("Timing-Allow-Origin", "*");
            set("Cross-Origin-Resource-Policy", "cross-origin");
            set("Cache-Control", "no-store");
            if let Some(length) = response_length {
                *length = self.substitute.body.len() as i64;
            }
        }

        fn read(
            &self,
            data_out: *mut u8,
            bytes_to_read: ::std::os::raw::c_int,
            bytes_read: Option<&mut ::std::os::raw::c_int>,
            _callback: Option<&mut ResourceReadCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(bytes_read) = bytes_read else { return 0 };
            *bytes_read = 0;
            let Ok(capacity) = usize::try_from(bytes_to_read) else { return 0 };
            if data_out.is_null() || capacity == 0 {
                return 0;
            }
            let mut offset = self.offset.lock().unwrap_or_else(PoisonError::into_inner);
            let body = &self.substitute.body;
            let n = capacity.min(body.len().saturating_sub(*offset));
            if n == 0 {
                // Done.
                return 0;
            }
            // SAFETY: CEF passes a writable buffer of `bytes_to_read` bytes that lives for this
            // call; `n` is at most that, and the source range is inside `body`.
            unsafe { std::ptr::copy_nonoverlapping(body.as_ptr().add(*offset), data_out, n) };
            *offset += n;
            *bytes_read = n as ::std::os::raw::c_int;
            1
        }
    }
}

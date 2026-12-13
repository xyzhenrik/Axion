//! DevTools protocol commands for the browser ([`crate::Engine::devtools_call`]), with their
//! answers reported back as [`EngineEvent::DevToolsResult`]. Used for the WebAuthn virtual
//! authenticator that backs Axion's passkeys (the browser drives it; the engine only carries
//! the messages). Events are not reported: the WebAuthn ones carry private keys, and the
//! browser reads what it needs with commands.
//!
//! One observer per view stays registered from the first command until the view closes. CEF
//! gives every command its id (`execute_dev_tools_method` with id 0), so these never collide
//! with the engine's other DevTools commands; only answers to commands sent here are reported.
//! Chromium may answer while `execute_dev_tools_method` still runs (before its id is known):
//! such answers are kept until it returns. Everything runs on the main thread.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use cef::*;

use super::client::ViewContext;
use crate::{EngineEvent, ViewId};

#[derive(Default)]
struct Pending {
    /// Ids of the commands sent through [`call`] whose answer is still to come.
    ids: HashSet<i32>,
    /// A command is being sent: answers to unknown ids may be its.
    sending: bool,
    /// Answers that came while sending (id, success, result).
    early: Vec<(i32, bool, String)>,
}

/// What a view's observer needs.
#[derive(Clone)]
struct Calls {
    ctx: ViewContext,
    browser_id: i32,
    pending: Rc<RefCell<Pending>>,
}

impl Calls {
    fn report(&self, message_id: i32, ok: bool, result: String) {
        let Ok(id) = u32::try_from(message_id) else { return };
        let event = EngineEvent::DevToolsResult { view: self.ctx.view, id, ok, result };
        self.ctx.shared.events.borrow_mut().push((self.browser_id, event));
    }
}

wrap_dev_tools_message_observer! {
    struct CallObserverBuilder {
        calls: Calls,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            message_id: ::std::os::raw::c_int,
            success: ::std::os::raw::c_int,
            result: Option<&[u8]>,
        ) {
            let result = || String::from_utf8_lossy(result.unwrap_or_default()).into_owned();
            let mut pending = self.calls.pending.borrow_mut();
            if pending.ids.remove(&message_id) {
                drop(pending);
                self.calls.report(message_id, success != 0, result());
            } else if pending.sending {
                pending.early.push((message_id, success != 0, result()));
            }
        }
    }
}

struct Observed {
    calls: Calls,
    /// Keeps the observer registered.
    _registration: Registration,
}

thread_local! {
    /// The observer of each view that has sent a command (main thread only).
    static OBSERVED: RefCell<HashMap<ViewId, Observed>> = RefCell::new(HashMap::new());
}

/// Sends `method` with `params` (a JSON object, `""` for none) to `host`'s page. Returns the
/// command's id, 0 if it could not be sent.
pub(super) fn call(
    host: &BrowserHost,
    ctx: &ViewContext,
    browser_id: i32,
    method: &str,
    params: &str,
) -> u32 {
    let mut dict = if params.trim().is_empty() {
        dictionary_value_create()
    } else {
        parse_json(Some(&params.into()), JsonParserOptions::default()).and_then(|v| v.dictionary())
    };
    let Some(dict) = dict.as_mut() else {
        tracing::warn!(method, "DevTools call: parameters are not a JSON object");
        return 0;
    };
    let calls = OBSERVED.with(|observed| {
        let mut observed = observed.borrow_mut();
        if let Some(o) = observed.get(&ctx.view) {
            return Some(o.calls.clone());
        }
        let calls = Calls { ctx: ctx.clone(), browser_id, pending: Rc::default() };
        let mut observer = CallObserverBuilder::new(calls.clone());
        let registration = host.add_dev_tools_message_observer(Some(&mut observer))?;
        observed.insert(ctx.view, Observed { calls: calls.clone(), _registration: registration });
        Some(calls)
    });
    let Some(calls) = calls else {
        tracing::warn!(method, "DevTools call: no observer");
        return 0;
    };
    calls.pending.borrow_mut().sending = true;
    let id = host.execute_dev_tools_method(0, Some(&method.into()), Some(dict));
    let early = {
        let mut pending = calls.pending.borrow_mut();
        pending.sending = false;
        std::mem::take(&mut pending.early)
    };
    if id <= 0 {
        return 0;
    }
    match early.into_iter().find(|(m, _, _)| *m == id) {
        Some((_, ok, result)) => calls.report(id, ok, result),
        None => {
            calls.pending.borrow_mut().ids.insert(id);
        }
    }
    u32::try_from(id).unwrap_or(0)
}

/// The view closed: its observer goes.
pub(super) fn forget(view: ViewId) {
    OBSERVED.with(|observed| observed.borrow_mut().remove(&view));
}

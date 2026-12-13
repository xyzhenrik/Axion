//! The browser's side of the passkeys (`crate::passkeys`): bridge messages in, answers and
//! DevTools commands out, the prompt's clicks, timeouts.

use std::time::Instant;

use axion_engine::{Engine as _, ViewId};
use zeroize::Zeroizing;

use super::{Browser, find_tab};
use crate::passkeys::{Out, PromptAction};

impl Browser {
    /// A message of the passkey bridge from `view`'s page.
    pub(super) fn passkeys_message(&mut self, view: ViewId, message: &str) {
        let Some((url, private)) =
            find_tab(&self.tabs, &self.parked, view).map(|t| (t.url.clone(), t.private))
        else {
            return;
        };
        self.passkeys.borrow_mut().message(
            &self.config,
            &self.passwords.borrow(),
            view,
            (&url, private),
            message,
        );
        self.passkeys_after();
    }

    /// The answer to one of the passkeys' DevTools commands (may hold private keys).
    pub(super) fn passkeys_devtools_result(&mut self, view: ViewId, id: u32, ok: bool, result: String) {
        let result = Zeroizing::new(result);
        self.passkeys.borrow_mut().devtools_result(&mut self.passwords.borrow_mut(), view, id, ok, &result);
        self.passkeys_after();
    }

    /// A click in the passkey prompt of the active tab.
    pub(super) fn passkeys_prompt_action(&mut self, action: PromptAction) {
        let Some(view) = self.tabs.active().map(|t| t.view) else { return };
        self.passkeys.borrow_mut().prompt_action(
            &self.config,
            &mut self.passwords.borrow_mut(),
            view,
            action,
        );
        self.passkeys_after();
    }

    /// Every frame: timeouts, test answers, and what the passkeys want done.
    pub(super) fn passkeys_tick(&mut self) {
        if !self.passkeys.borrow().busy() {
            return;
        }
        if self.passkeys.borrow_mut().tick(Instant::now()) {
            self.kit.invalidate();
        }
        self.passkeys.borrow_mut().auto_answer(&self.config, &mut self.passwords.borrow_mut());
        self.passkeys_after();
    }

    /// Runs what the passkeys asked for, until they ask nothing more.
    fn passkeys_after(&mut self) {
        loop {
            let out = self.passkeys.borrow_mut().take_out();
            if out.is_empty() {
                break;
            }
            for o in out {
                match o {
                    Out::Script { view, script } => self.engine.run_script(view, &script, false),
                    Out::Cdp { view, method, params } => {
                        let id = self.engine.devtools_call(view, method, &params);
                        tracing::debug!(?view, method, id, "passkeys: DevTools command");
                        self.passkeys.borrow_mut().sent(view, id);
                    }
                }
            }
        }
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }
}

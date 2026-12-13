//! Input methods for the text fields of pages (see `crate::page_ime`): winit's `Ime` events go
//! to Chromium as a composition, and the desktop's candidate window follows the caret.

use axion_engine::{Engine as _, EngineEvent, InputEvent, ViewId};
use glam::Vec2;
use winit::event::Ime;

use super::Browser;

impl Browser {
    /// The page that takes input-method text right now with its origin in the window: the view
    /// that gets the keys, while the chrome has none of them and a text field has the focus.
    fn page_ime_target(&self) -> Option<(ViewId, Vec2)> {
        if !self.config.input.page_ime
            || self.ui.focused().is_some()
            || self.kit_modal()
            || self.is_locked()
            || self.overview.is_open()
        {
            return None;
        }
        let view = self.key_view()?;
        if !self.page_ime.editable(view) {
            return None;
        }
        Some((view, self.view_origin(view)))
    }

    /// Where `view` is shown in the window (logical px).
    fn view_rect(&self, view: ViewId) -> axion_compositor::Rect {
        if self.ext_popup.as_ref().is_some_and(|p| p.view == view)
            && let Some(page) = self.ext_popup_page()
        {
            return page;
        }
        self.page_rect()
    }

    /// Where `view`'s top-left corner is in the window (logical px).
    fn view_origin(&self, view: ViewId) -> Vec2 {
        self.view_rect(view).origin
    }

    /// An input-method event while no field of the chrome has the focus.
    pub(super) fn page_ime_event(&mut self, event: &Ime) {
        let Some((view, _)) = self.page_ime_target() else {
            // A composition outlived its field: nothing to type into any more.
            if matches!(event, Ime::Disabled) {
                self.page_ime_cancel();
            }
            return;
        };
        match event {
            Ime::Enabled => {}
            Ime::Preedit(text, cursor) => {
                if text.is_empty() {
                    // Wayland empties the preedit right before it commits: that ends the
                    // composition with the commit's text, so nothing is sent yet.
                    if self.page_ime.composing().is_some() {
                        self.page_ime.set_clear_pending(true);
                    }
                    return;
                }
                self.page_ime.set_clear_pending(false);
                let unit = axion_engine::ime_composition(text, *cursor).selection.0;
                self.page_ime.set_composing(Some(view), unit);
                self.engine.send_input(view, &InputEvent::ImePreedit { text: text.clone(), cursor: *cursor });
            }
            Ime::Commit(text) => {
                self.page_ime.set_clear_pending(false);
                self.page_ime.set_composing(None, 0);
                self.engine.send_input(view, &InputEvent::ImeCommit { text: text.clone() });
            }
            Ime::Disabled => self.page_ime_cancel(),
        }
    }

    /// Drops an unfinished composition (the input method went away, or the field did).
    pub(super) fn page_ime_cancel(&mut self) {
        self.page_ime.set_clear_pending(false);
        if let Some(view) = self.page_ime.composing() {
            self.page_ime.set_composing(None, 0);
            self.engine.send_input(view, &InputEvent::ImeCancel);
        }
    }

    /// Chromium's news about the focused field and the composition's bounds.
    pub(super) fn page_ime_engine_event(&mut self, event: &EngineEvent) {
        match event {
            EngineEvent::TextInputChanged { view, editable } => {
                let rect = self.view_rect(*view);
                // Only a pointer over the page says where the field is.
                let hint = self.pointer.filter(|p| rect.contains(*p)).map(|p| p - rect.origin);
                self.page_ime.set_editable(*view, *editable, hint);
                if !editable && self.page_ime.composing() == Some(*view) {
                    self.page_ime_cancel();
                }
            }
            EngineEvent::ImeBoundsChanged { view, chars } => self.page_ime.set_bounds(*view, chars.clone()),
            _ => {}
        }
    }

    /// The input method's wish for this frame: whether it is on and where its candidate window
    /// goes (logical window coordinates). `None` leaves it to the chrome's own fields.
    pub(super) fn page_ime_wish(&mut self) -> Option<(Vec2, Vec2)> {
        let target = self.page_ime_target();
        if self.page_ime.clear_pending() {
            // An emptied preedit that no commit followed: the composition was abandoned.
            self.page_ime_cancel();
        }
        if let Some(composing) = self.page_ime.composing()
            && target.is_none_or(|(view, _)| view != composing)
        {
            // The keys went elsewhere (another tab, a menu, the address bar).
            self.page_ime_cancel();
        }
        let (view, origin) = target?;
        self.page_ime.window_area(view, origin).or(Some((origin, Vec2::new(1.0, 18.0))))
    }

    /// Capture aids for `--open=`: `ime:preedit:TEXT:CURSOR` (CURSOR: a character index, or
    /// `A-B` for a selected clause, or `none`) and `ime:commit:TEXT` take the way winit's input
    /// method events do, `ime:cancel` is the input method going away.
    pub(super) fn page_ime_aid(&mut self, aid: &str) {
        let Some(rest) = aid.strip_prefix("ime:") else { return };
        // Test windows are never in front, so the page would ignore composition (Chromium
        // only handles it while its widget has the focus).
        if let Some(view) = self.key_view() {
            self.engine.set_focus(view, true);
        }
        let event = if let Some(args) = rest.strip_prefix("preedit:") {
            let (text, cursor) = args.rsplit_once(':').unwrap_or((args, "none"));
            let cursor = match cursor.split_once('-') {
                Some((a, b)) => a.parse().ok().zip(b.parse().ok()),
                None => cursor.parse().ok().map(|n| (n, n)),
            }
            .map(|range| crate::page_ime::byte_range(text, range));
            Ime::Preedit(text.to_owned(), cursor)
        } else if let Some(text) = rest.strip_prefix("commit:") {
            // As on Wayland: an empty preedit first, then the commit.
            self.page_ime_event(&Ime::Preedit(String::new(), None));
            Ime::Commit(text.to_owned())
        } else if rest == "cancel" {
            Ime::Disabled
        } else {
            return;
        };
        tracing::info!(?event, target = ?self.page_ime_target().map(|t| t.0), "page IME test aid");
        self.page_ime_event(&event);
    }
}

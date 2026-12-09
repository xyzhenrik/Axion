//! The glass list of a web page's `<select>` (see `crate::web_select`): opening it from the
//! page's report, its keyboard, choosing, and closing.

use super::*;
use crate::web_select as protocol;

impl Browser {
    /// What `web_select.js` reported.
    pub(super) fn web_select_message(&mut self, view: ViewId, message: &str) {
        match protocol::parse(message) {
            Some(protocol::Event::Open(open)) => self.web_select_open(view, open),
            Some(protocol::Event::Close { token })
                if self.web_select.as_ref().is_some_and(|(_, open)| open.token == token) =>
            {
                self.close_web_select();
            }
            Some(protocol::Event::Close { .. }) => {}
            None => {}
        }
    }

    fn web_select_open(&mut self, view: ViewId, open: protocol::Open) {
        // Only the tab in front can have a list; nothing opens under a sheet or a dialog.
        let Some(zoom) = self.tabs.active().filter(|t| t.view == view).map(|t| t.zoom) else { return };
        if self.dialogs.is_open() || self.onboarding.is_open() {
            return;
        }
        let factor = 1.2_f32.powf(zoom as f32);
        let anchor = protocol::anchor(&open, self.page_rect().origin, factor, self.pointer);
        let items = protocol::items(&open);
        let window = self.logical_size();
        self.select_list.raise(&mut self.ui);
        self.select_list.open_select(&mut self.ui, &self.config, anchor, window, items);
        self.web_select = Some((view, open));
    }

    /// Puts the list away without a choice.
    pub(super) fn close_web_select(&mut self) {
        self.web_select = None;
        self.select_list.close(&mut self.ui, &self.config);
    }

    /// A row was clicked (or Enter took the highlighted one): the page gets the choice.
    pub(super) fn web_select_choose(&mut self, action: axion_ui::ActionId) {
        let Some((view, open)) = self.web_select.take() else { return };
        self.select_list.close(&mut self.ui, &self.config);
        if let Some(index) = protocol::option_of(&open, action) {
            self.engine.run_script(view, &protocol::choose_script(&open.token, index), true);
        }
    }

    /// Keys while the list is open: Up / Down / Home / End move, Enter and Space choose,
    /// Escape and Tab close, other characters jump to the option that starts with them.
    /// Shortcuts with Ctrl, Alt or Super pass. Returns whether the key was taken.
    pub(super) fn web_select_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        if self.modifiers.ctrl || self.modifiers.logo {
            return false;
        }
        match input::key(event) {
            Some(Key::Named(name)) => match name.as_str() {
                "Escape" | "Tab" => self.close_web_select(),
                "Up" => self.select_list.move_highlight(&mut self.ui, -1),
                "Down" => self.select_list.move_highlight(&mut self.ui, 1),
                "PageUp" => self
                    .select_list
                    .move_highlight(&mut self.ui, -(self.config.ui.dropdown_visible_rows as isize)),
                "PageDown" => self
                    .select_list
                    .move_highlight(&mut self.ui, self.config.ui.dropdown_visible_rows as isize),
                "Home" => self.select_list.highlight_edge(&mut self.ui, false),
                "End" => self.select_list.highlight_edge(&mut self.ui, true),
                "Enter" => self.web_select_enter(),
                "Space" if !self.select_list.is_typing() => self.web_select_enter(),
                "Space" => {
                    self.select_list.type_ahead(&mut self.ui, " ");
                }
                _ => {}
            },
            _ => {
                if let Some(text) = event.text.as_ref() {
                    self.select_list.type_ahead(&mut self.ui, text);
                }
            }
        }
        true
    }

    fn web_select_enter(&mut self) {
        match self.select_list.chosen() {
            Some(action) => self.web_select_choose(action),
            None => self.close_web_select(),
        }
    }

    /// Every frame: the list goes when its tab is no longer in front.
    pub(super) fn web_select_follow(&mut self) {
        if self.web_select.as_ref().is_some_and(|(view, _)| Some(*view) != self.active_view()) {
            self.close_web_select();
        }
    }
}

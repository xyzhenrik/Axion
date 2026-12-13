//! Input methods in the text fields of pages: what Chromium told us about the focused field,
//! and where the desktop's candidate window belongs.
//!
//! Chromium (off-screen) reports two things: whether an editable element has the focus
//! (`TextInputChanged`) and the bounds of the characters being composed (`ImeBoundsChanged`,
//! view coordinates in logical pixels, zoom already applied). The browser forwards winit's
//! `Ime` events to the page while a field has the focus and places the candidate window with
//! `Window::set_ime_cursor_area`, which takes logical window coordinates: the view's origin in
//! the window plus the caret rectangle.

use std::collections::HashMap;

use axion_engine::ViewId;
use glam::Vec2;

/// A rectangle as `[x, y, width, height]`.
pub type Area = [f32; 4];

/// The height of the caret guess used before Chromium reports real bounds (logical px).
const HINT_HEIGHT: f32 = 18.0;

#[derive(Default)]
struct ViewIme {
    /// A text field has the focus.
    editable: bool,
    /// Bounds of the characters of the composition (empty while nothing is composed).
    chars: Vec<Area>,
    /// The last caret rectangle known (kept when the composition ends and `chars` empties).
    caret: Option<Area>,
}

/// Per view: whether it takes text input and where its caret is.
#[derive(Default)]
pub struct PageIme {
    views: HashMap<ViewId, ViewIme>,
    /// The view that has an unfinished composition.
    composing: Option<ViewId>,
    /// Where in the composition the cursor is (UTF-16 units): the character the candidate
    /// window hangs under.
    cursor_unit: u32,
    /// The input method emptied the preedit: the composition ends with the commit that follows
    /// (Chromium then reports the committed text as the composition's result), or, when none
    /// comes in this frame, is dropped.
    clear_pending: bool,
}

impl PageIme {
    /// `view` moves to another window (`to`): its text field state goes with it (an
    /// unfinished composition ends here).
    pub fn move_view(&mut self, view: ViewId, to: &mut Self) {
        if self.composing == Some(view) {
            self.composing = None;
            self.clear_pending = false;
        }
        if let Some(state) = self.views.remove(&view) {
            to.views.insert(view, state);
        }
    }

    pub fn editable(&self, view: ViewId) -> bool {
        self.views.get(&view).is_some_and(|v| v.editable)
    }

    /// A field gained or lost the focus. `hint` is where the pointer is in the view: the first
    /// guess of the caret until Chromium reports bounds.
    pub fn set_editable(&mut self, view: ViewId, editable: bool, hint: Option<Vec2>) {
        if !editable {
            self.views.remove(&view);
            return;
        }
        let entry = self.views.entry(view).or_default();
        if !entry.editable {
            entry.caret = hint.map(|p| [p.x, p.y - HINT_HEIGHT / 2.0, 1.0, HINT_HEIGHT]);
        }
        entry.editable = true;
    }

    pub fn set_bounds(&mut self, view: ViewId, chars: Vec<Area>) {
        let entry = self.views.entry(view).or_default();
        entry.chars = chars;
        if let Some(caret) = caret_area(&entry.chars, self.cursor_unit as usize) {
            entry.caret = Some(caret);
        }
    }

    pub fn clear_pending(&self) -> bool {
        self.clear_pending
    }

    pub fn set_clear_pending(&mut self, pending: bool) {
        self.clear_pending = pending;
    }

    pub fn composing(&self) -> Option<ViewId> {
        self.composing
    }

    pub fn set_composing(&mut self, view: Option<ViewId>, cursor_unit: u32) {
        self.composing = view;
        self.cursor_unit = cursor_unit;
        if let Some(entry) = view.and_then(|v| self.views.get_mut(&v))
            && let Some(caret) = caret_area(&entry.chars, cursor_unit as usize)
        {
            entry.caret = Some(caret);
        }
    }

    /// The caret rectangle of `view` in window coordinates, given the view's `origin` there.
    pub fn window_area(&self, view: ViewId, origin: Vec2) -> Option<(Vec2, Vec2)> {
        let caret = self.views.get(&view)?.caret?;
        Some(to_window(caret, origin))
    }
}

/// The rectangle of the composition character at UTF-16 offset `unit`; at or past the end, the
/// right edge of the last character (zero width). `None` without bounds.
pub fn caret_area(chars: &[Area], unit: usize) -> Option<Area> {
    let last = chars.last()?;
    Some(match chars.get(unit) {
        Some(c) => *c,
        None => [last[0] + last[2], last[1], 0.0, last[3]],
    })
}

/// A view rectangle in window coordinates: `origin` is the view's top-left in the window.
pub fn to_window(area: Area, origin: Vec2) -> (Vec2, Vec2) {
    (origin + Vec2::new(area[0], area[1]), Vec2::new(area[2], area[3]))
}

/// The byte range winit wants for a character range of `text` (capture aid parsing).
pub fn byte_range(text: &str, chars: (usize, usize)) -> (usize, usize) {
    let at = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    (at(chars.0), at(chars.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: ViewId = ViewId(7);

    #[test]
    fn caret_follows_the_cursor_character() {
        let chars = [[10.0, 20.0, 8.0, 16.0], [18.0, 20.0, 8.0, 16.0], [26.0, 20.0, 8.0, 16.0]];
        assert_eq!(caret_area(&chars, 1), Some(chars[1]));
        // At the end: the right edge of the last character.
        assert_eq!(caret_area(&chars, 3), Some([34.0, 20.0, 0.0, 16.0]));
        assert_eq!(caret_area(&chars, 99), Some([34.0, 20.0, 0.0, 16.0]));
        assert_eq!(caret_area(&[], 0), None);
    }

    #[test]
    fn view_rectangles_move_by_the_views_origin() {
        let (pos, size) = to_window([10.0, 20.0, 8.0, 16.0], Vec2::new(240.0, 96.0));
        assert_eq!(pos, Vec2::new(250.0, 116.0));
        assert_eq!(size, Vec2::new(8.0, 16.0));
    }

    #[test]
    fn the_pointer_is_the_first_caret_guess() {
        let mut ime = PageIme::default();
        ime.set_editable(V, true, Some(Vec2::new(100.0, 50.0)));
        assert!(ime.editable(V));
        let (pos, size) = ime.window_area(V, Vec2::new(10.0, 80.0)).unwrap();
        assert_eq!(pos, Vec2::new(110.0, 121.0));
        assert_eq!(size.x, 1.0);
    }

    #[test]
    fn real_bounds_replace_the_guess_and_outlive_the_composition() {
        let mut ime = PageIme::default();
        ime.set_editable(V, true, Some(Vec2::new(100.0, 50.0)));
        ime.set_composing(Some(V), 1);
        ime.set_bounds(V, vec![[10.0, 20.0, 8.0, 16.0], [18.0, 20.0, 8.0, 16.0]]);
        assert_eq!(ime.window_area(V, Vec2::ZERO).unwrap().0, Vec2::new(18.0, 20.0));
        // The composition ended: the last caret stays for the next one.
        ime.set_composing(None, 0);
        ime.set_bounds(V, Vec::new());
        assert_eq!(ime.window_area(V, Vec2::ZERO).unwrap().0, Vec2::new(18.0, 20.0));
    }

    #[test]
    fn losing_the_field_forgets_the_view() {
        let mut ime = PageIme::default();
        ime.set_editable(V, true, None);
        ime.set_editable(V, false, None);
        assert!(!ime.editable(V));
        assert_eq!(ime.window_area(V, Vec2::ZERO), None);
    }

    #[test]
    fn character_ranges_become_byte_ranges() {
        assert_eq!(byte_range("にほん", (1, 2)), (3, 6));
        assert_eq!(byte_range("abc", (3, 9)), (3, 3));
    }
}

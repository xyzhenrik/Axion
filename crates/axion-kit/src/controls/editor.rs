//! The text editing model the text, secure, search and address fields share (WP-C4):
//! selection, word motion, the clipboard, undo, and input-method composition.
//!
//! - [`Editor`] is the single-line model (text, caret, selection), independent of drawing.
//! - [`EditKeys`] are the editing chords (the platform's defaults; the app may fill them from its
//!   keymap with [`set_edit_keys`]). Tab, Shift-Tab and Esc stay with the kit's focus handling.
//! - While a field is edited, its session (editor, undo history, the composition in progress,
//!   the scroll offset) lives in a small per-thread table keyed by the field's [`KeyId`]; only
//!   the bound `String` is the app's. Undo history is dropped with the session (the least
//!   recently edited of `SESSION_LIMIT` fields), like a field editor that ends editing.
//!
//! **Input methods.** The app forwards winit's `Ime` events: `Preedit(text, cursor)` as
//! [`crate::InputEvent::Preedit`] and `Commit(text)` as [`crate::InputEvent::Text`], and allows
//! IME (`Window::set_ime_allowed`) only while [`crate::Ui::ime_area`] is set, placing the
//! candidate window there (`set_ime_cursor_area`). On Wayland (text-input-v3) a commit arrives
//! as `Preedit("", None)` then `Commit(text)`; both orders work here. The composed text is
//! drawn at the caret, underlined, with its own caret; a selection is replaced when composing
//! starts.

use std::cell::RefCell;
use std::ops::Range;

use axion_config::{Chord, Modifiers};
use axion_glass::Rect;
use taffy::{Dimension, LengthPercentage, LengthPercentageAuto, Position};

use crate::key::KeyId;
use crate::node::{Corner, Ink, NodeId, PaintOp, TextAlign};
use crate::response::Response;
use crate::theme::{ColorRole, TextRole};
use crate::ui::{CursorShape, Ui};

// ---------------------------------------------------------------------------------------------
// The model

/// Single-line text with a caret and an optional selection. Indices are bytes on char
/// boundaries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Editor {
    text: String,
    /// Byte index of the caret; always on a char boundary.
    cursor: usize,
    /// Other end of the selection, if any.
    anchor: Option<usize>,
}

impl Editor {
    /// An editor holding `text`, the caret at the end.
    pub fn new(text: &str) -> Self {
        let mut e = Self::default();
        e.set_text(text);
        e
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    /// Replaces the content and puts the caret at the end.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.replace(['\n', '\r'], " ");
        self.cursor = self.text.len();
        self.anchor = None;
    }

    /// Selects `anchor..cursor` (either order; clamped to char boundaries).
    pub fn set_selection(&mut self, anchor: usize, cursor: usize) {
        self.anchor = Some(self.boundary(anchor));
        self.cursor = self.boundary(cursor);
    }

    /// Selects the word around byte index `at` (letters and digits; URL punctuation such as
    /// `/`, `.`, `:` and `?` ends a word, so a double click picks one part of an address).
    pub fn select_word_at(&mut self, at: usize) {
        let (start, end) = self.word_at(at);
        self.anchor = Some(start);
        self.cursor = end;
    }

    /// The word around byte index `at` (start, end), as [`Editor::select_word_at`] sees words.
    pub fn word_at(&self, at: usize) -> (usize, usize) {
        let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
        let at = self.boundary(at);
        let start = self.text[..at]
            .char_indices()
            .rev()
            .find(|&(_, c)| !is_word(c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let end = self.text[at..]
            .char_indices()
            .find(|&(_, c)| !is_word(c))
            .map_or(self.text.len(), |(i, _)| at + i);
        (start, end.max(start))
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.text.len();
    }

    pub fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor?;
        (anchor != self.cursor).then(|| anchor.min(self.cursor)..anchor.max(self.cursor))
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selection().map(|r| &self.text[r])
    }

    /// Deletes the selection; false if there was none.
    pub fn delete_selection(&mut self) -> bool {
        match self.selection() {
            Some(range) => {
                self.cursor = range.start;
                self.text.replace_range(range, "");
                self.anchor = None;
                true
            }
            None => {
                self.anchor = None;
                false
            }
        }
    }

    /// Types `s` over the selection. Line breaks become spaces and other control characters
    /// are dropped (a single-line field).
    pub fn insert(&mut self, s: &str) {
        self.delete_selection();
        let clean: String = s
            .chars()
            .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
            .filter(|c| !c.is_control())
            .collect();
        self.text.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
    }

    pub fn backspace(&mut self) {
        if !self.delete_selection()
            && let Some(prev) = self.prev_boundary(self.cursor)
        {
            self.text.replace_range(prev..self.cursor, "");
            self.cursor = prev;
        }
    }

    pub fn delete(&mut self) {
        if !self.delete_selection()
            && let Some(next) = self.next_boundary(self.cursor)
        {
            self.text.replace_range(self.cursor..next, "");
        }
    }

    /// Deletes the word before the caret.
    pub fn backspace_word(&mut self) {
        if !self.delete_selection() {
            let start = self.word_start(self.cursor);
            self.text.replace_range(start..self.cursor, "");
            self.cursor = start;
        }
    }

    /// Deletes the word after the caret.
    pub fn delete_word(&mut self) {
        if !self.delete_selection() {
            let end = self.word_end(self.cursor);
            self.text.replace_range(self.cursor..end, "");
        }
    }

    pub fn move_left(&mut self, select: bool, by_word: bool) {
        let target =
            if by_word { Some(self.word_start(self.cursor)) } else { self.prev_boundary(self.cursor) };
        match (self.selection(), select) {
            // Collapsing a selection goes to its start.
            (Some(range), false) => self.move_to(range.start, false),
            _ => self.move_to(target.unwrap_or(0), select),
        }
    }

    pub fn move_right(&mut self, select: bool, by_word: bool) {
        let target = if by_word { Some(self.word_end(self.cursor)) } else { self.next_boundary(self.cursor) };
        match (self.selection(), select) {
            (Some(range), false) => self.move_to(range.end, false),
            _ => self.move_to(target.unwrap_or(self.text.len()), select),
        }
    }

    pub fn home(&mut self, select: bool) {
        self.move_to(0, select);
    }

    pub fn end(&mut self, select: bool) {
        self.move_to(self.text.len(), select);
    }

    /// Moves the caret to byte index `to` (clamped to a char boundary).
    pub fn move_to(&mut self, to: usize, select: bool) {
        let to = self.boundary(to);
        if select {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = to;
    }

    /// `i` clamped to the text and moved back to a char boundary.
    fn boundary(&self, i: usize) -> usize {
        let mut i = i.min(self.text.len());
        while !self.text.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    fn prev_boundary(&self, i: usize) -> Option<usize> {
        self.text[..i].char_indices().next_back().map(|(j, _)| j)
    }

    fn next_boundary(&self, i: usize) -> Option<usize> {
        self.text[i..].chars().next().map(|c| i + c.len_utf8())
    }

    fn word_start(&self, i: usize) -> usize {
        let before = &self.text[..i];
        let trimmed = before.trim_end_matches(|c: char| !c.is_alphanumeric());
        trimmed
            .rfind(|c: char| !c.is_alphanumeric())
            .map_or(0, |j| j + trimmed[j..].chars().next().map_or(1, char::len_utf8))
    }

    fn word_end(&self, i: usize) -> usize {
        let after = &self.text[i..];
        let skip = after.len() - after.trim_start_matches(|c: char| !c.is_alphanumeric()).len();
        let rest = &after[skip..];
        i + skip + rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len())
    }
}

/// What kind of change an undo step holds: typing (and deleting) runs merge into one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Deleting,
    /// Paste, cut, clearing: always a step of its own.
    Other,
}

/// Undo and redo of an [`Editor`].
#[derive(Clone, Debug, Default)]
pub struct History {
    undo: Vec<Editor>,
    redo: Vec<Editor>,
    /// The kind and time of the last recorded change, while a run may continue.
    last: Option<(EditKind, f32)>,
}

impl History {
    /// Records `before` (the editor before a change of `kind` at `now`), unless it continues a
    /// run of the same kind within `pause` seconds. Keeps at most `limit` steps.
    pub fn record(&mut self, before: &Editor, kind: EditKind, now: f32, pause: f32, limit: usize) {
        let continues =
            kind != EditKind::Other && self.last.is_some_and(|(last, at)| last == kind && now - at <= pause);
        if !continues {
            self.undo.push(before.clone());
            if self.undo.len() > limit {
                let extra = self.undo.len() - limit;
                self.undo.drain(..extra);
            }
        }
        self.redo.clear();
        self.last = (kind != EditKind::Other).then_some((kind, now));
    }

    /// A caret move ends the current typing run.
    pub fn break_run(&mut self) {
        self.last = None;
    }

    pub fn undo(&mut self, editor: &mut Editor) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(editor, prev));
        self.last = None;
        true
    }

    pub fn redo(&mut self, editor: &mut Editor) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(editor, next));
        self.last = None;
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
}

// ---------------------------------------------------------------------------------------------
// Keys

/// The text-editing chords. A motion or deletion chord with Shift added extends the selection.
#[derive(Clone, Debug, PartialEq)]
pub struct EditKeys {
    pub left: Vec<Chord>,
    pub right: Vec<Chord>,
    pub word_left: Vec<Chord>,
    pub word_right: Vec<Chord>,
    /// To the start of the line (single-line fields: Up too).
    pub line_start: Vec<Chord>,
    pub line_end: Vec<Chord>,
    pub delete_back: Vec<Chord>,
    pub delete_forward: Vec<Chord>,
    pub delete_word_back: Vec<Chord>,
    pub delete_word_forward: Vec<Chord>,
    pub select_all: Vec<Chord>,
    pub copy: Vec<Chord>,
    pub cut: Vec<Chord>,
    pub paste: Vec<Chord>,
    pub undo: Vec<Chord>,
    pub redo: Vec<Chord>,
    /// Ends the entry (the field's `on_submit`).
    pub submit: Vec<Chord>,
}

impl Default for EditKeys {
    fn default() -> Self {
        let parse = |chords: &[&str]| chords.iter().filter_map(|c| c.parse().ok()).collect();
        Self {
            left: parse(&["Left"]),
            right: parse(&["Right"]),
            word_left: parse(&["Ctrl+Left", "Alt+Left"]),
            word_right: parse(&["Ctrl+Right", "Alt+Right"]),
            line_start: parse(&["Home", "Up", "Ctrl+Home"]),
            line_end: parse(&["End", "Down", "Ctrl+End"]),
            delete_back: parse(&["Backspace"]),
            delete_forward: parse(&["Delete"]),
            delete_word_back: parse(&["Ctrl+Backspace", "Alt+Backspace"]),
            delete_word_forward: parse(&["Ctrl+Delete", "Alt+Delete"]),
            select_all: parse(&["Ctrl+A"]),
            copy: parse(&["Ctrl+C", "Ctrl+Insert"]),
            cut: parse(&["Ctrl+X", "Shift+Delete"]),
            paste: parse(&["Ctrl+V", "Shift+Insert"]),
            undo: parse(&["Ctrl+Z"]),
            redo: parse(&["Ctrl+Shift+Z", "Ctrl+Y"]),
            submit: parse(&["Enter"]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    DeleteBack,
    DeleteForward,
    DeleteWordBack,
    DeleteWordForward,
    SelectAll,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    Submit,
}

impl EditKeys {
    /// The action of `chord`, and whether it extends the selection (Shift added to a motion).
    fn action(&self, chord: &Chord) -> Option<(Action, bool)> {
        let lists: [(&[Chord], Action); 17] = [
            (&self.select_all, Action::SelectAll),
            (&self.copy, Action::Copy),
            (&self.cut, Action::Cut),
            (&self.paste, Action::Paste),
            (&self.undo, Action::Undo),
            (&self.redo, Action::Redo),
            (&self.submit, Action::Submit),
            (&self.left, Action::Left),
            (&self.right, Action::Right),
            (&self.word_left, Action::WordLeft),
            (&self.word_right, Action::WordRight),
            (&self.line_start, Action::LineStart),
            (&self.line_end, Action::LineEnd),
            (&self.delete_back, Action::DeleteBack),
            (&self.delete_forward, Action::DeleteForward),
            (&self.delete_word_back, Action::DeleteWordBack),
            (&self.delete_word_forward, Action::DeleteWordForward),
        ];
        if let Some((_, action)) = lists.iter().find(|(list, _)| list.contains(chord)) {
            return Some((*action, false));
        }
        if !chord.modifiers.shift {
            return None;
        }
        let plain =
            Chord { modifiers: Modifiers { shift: false, ..chord.modifiers }, key: chord.key.clone() };
        lists[7..].iter().find(|(list, _)| list.contains(&plain)).map(|(_, action)| (*action, true))
    }
}

thread_local! {
    // (The editing chords come from the app's keymap: the same for every window.)
    static EDIT_KEYS: RefCell<EditKeys> = RefCell::new(EditKeys::default());
}

/// Replaces the editing chords of this thread's fields (from the app's keymap).
pub fn set_edit_keys(keys: EditKeys) {
    EDIT_KEYS.with(|k| *k.borrow_mut() = keys);
}

// ---------------------------------------------------------------------------------------------
// Sessions

/// Fields remembered while edited (the least recently used one is dropped past this).
const SESSION_LIMIT: usize = 8;

/// The composition an input method shows: text and the selection inside it (bytes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preedit {
    pub text: String,
    pub cursor: Option<(usize, usize)>,
}

#[derive(Clone, Debug, Default)]
struct Session {
    key: KeyId,
    editor: Editor,
    history: History,
    preedit: Option<Preedit>,
    /// Horizontal scroll of the text (pt).
    scroll: f32,
    /// When the caret last moved (it blinks only after `caret_blink_delay`).
    blink_from: f32,
    /// When the last double click was (a click soon after selects everything).
    last_double: f32,
    /// The press that focused the field selected everything: its drag selects nothing.
    swallow_drag: bool,
}

/// The fields being edited in one `Ui` (one window), least recently used first.
#[derive(Default)]
pub(crate) struct Sessions(Vec<Session>);

impl Sessions {
    fn take(&mut self, key: KeyId) -> Option<Session> {
        let i = self.0.iter().position(|x| x.key == key)?;
        Some(self.0.remove(i))
    }

    fn put(&mut self, session: Session) {
        self.0.retain(|x| x.key != session.key);
        self.0.push(session);
        if self.0.len() > SESSION_LIMIT {
            self.0.remove(0);
        }
    }

    fn get(&self, key: KeyId) -> Option<&Session> {
        self.0.iter().find(|x| x.key == key)
    }
}

fn take_session<M>(ui: &mut Ui<M>, key: KeyId) -> Option<Session> {
    ui.context.edit_sessions.take(key)
}

fn put_session<M>(ui: &mut Ui<M>, session: Session) {
    ui.context.edit_sessions.put(session);
}

/// The composition shown in the field `key` of `ui` (tests, the app's IME bookkeeping).
pub fn preedit_of<M>(ui: &Ui<M>, key: KeyId) -> Option<Preedit> {
    ui.context.edit_sessions.get(key).and_then(|x| x.preedit.clone())
}

/// The caret and selection anchor of the field `key` of `ui` while it is edited.
pub fn selection_of<M>(ui: &Ui<M>, key: KeyId) -> Option<(usize, Option<usize>)> {
    ui.context.edit_sessions.get(key).map(|x| (x.editor.cursor(), x.editor.anchor()))
}

/// Puts `text` into the field `key` of `ui` with `selection` selected (the caret at its end),
/// as the app's inline completion does; the app sets its bound `String` to the same text.
/// Starts a session when the field has none yet.
pub fn set_text_selecting<M>(ui: &mut Ui<M>, key: KeyId, text: &str, selection: Range<usize>) {
    let mut s = take_session(ui, key).unwrap_or_else(|| Session { key, ..Session::default() });
    s.editor.set_text(text);
    s.editor.set_selection(selection.start.min(text.len()), selection.end.min(text.len()));
    s.preedit = None;
    put_session(ui, s);
}

// ---------------------------------------------------------------------------------------------
// The field core

/// How a field edits and draws its text.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FieldConfig {
    /// Shows bullets; copy and cut do nothing; words are the whole text.
    pub secure: bool,
    pub role: TextRole,
    /// A click that focuses the field selects everything (the address field).
    pub select_all_on_click: bool,
    /// Grey text shown while the field is empty.
    pub placeholder: Option<(u32, u32)>,
    pub placeholder_color: ColorRole,
    /// Horizontal placement of the text while not edited.
    pub idle_align: TextAlign,
    /// What a secure field shows per character (`controls.text_field.secure_bullet`).
    pub bullet: char,
    /// Plain Up and Down are not the field's (they move the app's suggestions).
    pub vertical_to_app: bool,
}

/// What happened in a field this build.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FieldEvents {
    pub focused: bool,
    pub focus_gained: bool,
    pub focus_lost: bool,
    pub changed: bool,
    pub submitted: bool,
}

/// Slot of the field node's widget state: 1 while the field is edited (focus changes made
/// during a build reach no events, so the field tracks them itself).
pub(crate) const EDITING: usize = 0;

/// Whether the field `node` was edited in the previous build.
pub(crate) fn was_editing<M>(ui: &mut Ui<M>, node: NodeId) -> bool {
    ui.node_state(node).slots[EDITING] > 0.0
}

/// Ends editing of a field that lost focus without [`field`] running (the address field draws
/// its idle look itself). True if it was being edited.
pub(crate) fn stop_editing<M>(ui: &mut Ui<M>, node: NodeId) -> bool {
    let key = ui.node_key(node);
    let state = ui.node_state(node);
    let was = state.slots[EDITING] > 0.0;
    state.slots[EDITING] = 0.0;
    if was && let Some(mut s) = take_session(ui, key) {
        s.preedit = None;
        s.scroll = 0.0;
        s.history.break_run();
        put_session(ui, s);
    }
    was
}

/// Builds the text area `area` (a clipping, relatively positioned child of `field` that the
/// caller sized) and edits `text` with this build's input.
pub(crate) fn field<M>(
    ui: &mut Ui<M>,
    field: NodeId,
    area: NodeId,
    response: &Response,
    text: &mut String,
    cfg: &FieldConfig,
) -> FieldEvents {
    let key = response.key;
    let focused = ui.focused() == Some(key) && response.enabled;
    // For assistive technologies: the text (never a password's) and the placeholder.
    if cfg.secure {
        ui.a11y_mut(field).secure = true;
    } else {
        ui.set_a11y_value(field, text);
    }
    if let Some(range) = cfg.placeholder {
        let a = ui.a11y_mut(field);
        a.placeholder = Some(range);
        if a.name.is_none() {
            a.name = Some(range);
        }
    }
    let state = ui.node_state(field);
    let was = state.slots[EDITING] > 0.0;
    state.slots[EDITING] = f32::from(u8::from(focused));
    let mut out = FieldEvents {
        focused,
        focus_gained: focused && !was,
        focus_lost: !focused && was,
        ..Default::default()
    };
    if response.hovered {
        ui.set_cursor(CursorShape::Text);
    }
    if !focused {
        if out.focus_lost
            && let Some(mut s) = take_session(ui, key)
        {
            s.preedit = None;
            s.scroll = 0.0;
            s.history.break_run();
            put_session(ui, s);
        }
        let shown = shown_text(text, cfg, None, 0);
        paint(ui, area, cfg, &shown, None, 0.0);
        return out;
    }

    let now = ui.time();
    let tokens = ui.theme().theme.controls.text_field.clone();
    let mut s = take_session(ui, key).unwrap_or_else(|| Session {
        key,
        editor: Editor::new(text),
        ..Session::default()
    });
    if s.editor.text() != text.as_str() {
        // The app changed the text: start over at the end.
        s.editor.set_text(text);
        s.history = History::default();
        s.preedit = None;
    }
    let before = (s.editor.cursor(), s.editor.anchor());
    let events = &response.events;
    let area_rect = ui.rect_of(ui.node_key(area)).unwrap_or_default();
    let index_at = |ui: &mut Ui<M>, s: &Session, x: f32| -> usize {
        index_at_x(ui, s.editor.text(), cfg, x - area_rect.x + s.scroll)
    };

    if out.focus_gained {
        s.blink_from = now;
        if !events.pressed || cfg.select_all_on_click {
            s.editor.select_all();
            s.swallow_drag = events.pressed;
        }
    }
    if events.pressed && !(out.focus_gained && cfg.select_all_on_click) {
        let p = ui.node_state(field).press_point();
        let at = index_at(ui, &s, p[0]);
        s.editor.move_to(at, ui.modifiers().shift);
        s.swallow_drag = false;
        s.preedit = None;
    }
    if let Some(drag) = events.drag {
        if !s.swallow_drag && s.preedit.is_none() {
            let at = index_at(ui, &s, drag.pos[0]);
            s.editor.move_to(at, true);
        }
        if drag.released {
            s.swallow_drag = false;
        }
    }
    if events.double_clicked && !s.swallow_drag {
        if cfg.secure {
            s.editor.select_all();
        } else {
            let p = ui.node_state(field).press_point();
            let at = index_at(ui, &s, p[0]);
            s.editor.select_word_at(at);
        }
        s.last_double = now;
    } else if events.clicks > 0 && now - s.last_double <= ui.tuning().double_click && s.last_double > 0.0 {
        // A third click.
        s.editor.select_all();
        s.last_double = 0.0;
    }

    if let Some((t, c)) = &events.preedit {
        if t.is_empty() {
            s.preedit = None;
        } else {
            if s.preedit.is_none() && s.editor.selection().is_some() {
                let prev = s.editor.clone();
                s.editor.delete_selection();
                s.history.record(
                    &prev,
                    EditKind::Other,
                    now,
                    tokens.undo_group_pause,
                    tokens.undo_limit as usize,
                );
            }
            s.preedit = Some(Preedit { text: t.clone(), cursor: *c });
        }
    }

    let keys = EDIT_KEYS.with(|k| k.borrow().clone());
    for chord in &events.keys {
        // The address field leaves plain Up and Down to the app (its suggestions list).
        let plain = chord.modifiers == axion_config::Modifiers::default();
        if cfg.vertical_to_app
            && plain
            && matches!(&chord.key, axion_config::Key::Named(n) if n == "Up" || n == "Down")
        {
            continue;
        }
        let Some((action, select)) = keys.action(chord) else {
            // Typed characters reach the field as text: keep them from the app's shortcuts.
            let m = chord.modifiers;
            if !(m.ctrl || m.alt || m.logo) {
                ui.consume_key(chord);
            }
            continue;
        };
        ui.consume_key(chord);
        if s.preedit.is_some() {
            continue;
        }
        let prev = s.editor.clone();
        let e = &mut s.editor;
        let word = !cfg.secure;
        let mut kind = None;
        match action {
            Action::Left => e.move_left(select, false),
            Action::Right => e.move_right(select, false),
            Action::WordLeft if word => e.move_left(select, true),
            Action::WordRight if word => e.move_right(select, true),
            Action::LineStart | Action::WordLeft => e.home(select),
            Action::LineEnd | Action::WordRight => e.end(select),
            Action::DeleteBack => {
                e.backspace();
                kind = Some(EditKind::Deleting);
            }
            Action::DeleteForward => {
                e.delete();
                kind = Some(EditKind::Deleting);
            }
            Action::DeleteWordBack => {
                if word {
                    e.backspace_word();
                } else {
                    e.move_to(0, true);
                    e.delete_selection();
                }
                kind = Some(EditKind::Other);
            }
            Action::DeleteWordForward => {
                if word {
                    e.delete_word();
                } else {
                    let end = e.text().len();
                    e.move_to(end, true);
                    e.delete_selection();
                }
                kind = Some(EditKind::Other);
            }
            Action::SelectAll => e.select_all(),
            Action::Copy => {
                if !cfg.secure
                    && let Some(sel) = e.selected_text()
                {
                    let sel = sel.to_owned();
                    ui.set_clipboard_text(&sel);
                }
            }
            Action::Cut => {
                if !cfg.secure
                    && let Some(sel) = e.selected_text()
                {
                    let sel = sel.to_owned();
                    ui.set_clipboard_text(&sel);
                    s.editor.delete_selection();
                    kind = Some(EditKind::Other);
                }
            }
            Action::Paste => {
                if let Some(clip) = ui.clipboard_text() {
                    s.editor.insert(&clip);
                    kind = Some(EditKind::Other);
                }
            }
            Action::Undo => {
                s.history.undo(&mut s.editor);
            }
            Action::Redo => {
                s.history.redo(&mut s.editor);
            }
            Action::Submit => out.submitted = true,
        }
        match kind {
            Some(kind) if s.editor.text() != prev.text() => {
                s.history.record(&prev, kind, now, tokens.undo_group_pause, tokens.undo_limit as usize);
            }
            Some(_) => {}
            None if !matches!(action, Action::Undo | Action::Redo | Action::Submit) => s.history.break_run(),
            None => {}
        }
    }

    if let Some(value) = &events.set_value {
        // An assistive technology replaced the text.
        s.preedit = None;
        let prev = s.editor.clone();
        s.editor.set_text(value);
        s.history.record(&prev, EditKind::Other, now, tokens.undo_group_pause, tokens.undo_limit as usize);
    }
    let typed: String = events.text.chars().filter(|c| !c.is_control()).collect();
    if !typed.is_empty() {
        s.preedit = None;
        let prev = s.editor.clone();
        s.editor.insert(&typed);
        s.history.record(&prev, EditKind::Typing, now, tokens.undo_group_pause, tokens.undo_limit as usize);
    }

    if s.editor.selection().is_none() {
        // A selection that shrank to nothing is none (the next Shift motion starts afresh).
        let cursor = s.editor.cursor();
        s.editor.move_to(cursor, false);
    }
    if s.editor.text() != text.as_str() {
        text.clear();
        text.push_str(s.editor.text());
        ui.mark_changed();
        out.changed = true;
        if !cfg.secure {
            ui.set_a11y_value(field, text);
        }
    }
    if out.changed || before != (s.editor.cursor(), s.editor.anchor()) || events.preedit.is_some() {
        s.blink_from = now;
    }

    // Drawing: the composition goes in at the caret.
    let shown = shown_text(s.editor.text(), cfg, s.preedit.as_ref(), s.editor.cursor());
    let caret_x = match &s.preedit {
        Some(p) => {
            let inside = p.cursor.map_or(p.text.len(), |c| c.1.min(p.text.len()));
            text_width(ui, &shown[..shown.caret + inside], cfg.role)
        }
        None => text_width(ui, &shown[..shown.caret], cfg.role),
    };
    let text_w = text_width(ui, &shown.text, cfg.role);
    let caret_w = tokens.caret_width;
    // Keep the caret in view.
    if area_rect.w > 0.0 {
        let max = (text_w + caret_w - area_rect.w).max(0.0);
        if caret_x - s.scroll > area_rect.w - caret_w {
            s.scroll = caret_x - area_rect.w + caret_w;
        }
        if caret_x < s.scroll {
            s.scroll = caret_x;
        }
        s.scroll = s.scroll.clamp(0.0, max);
    } else {
        s.scroll = 0.0;
    }

    let period = tokens.caret_blink_period;
    let since = now - s.blink_from;
    let visible = if period <= 0.0 || since < tokens.caret_blink_delay {
        if period > 0.0 {
            ui.request_wake(s.blink_from + tokens.caret_blink_delay + 0.5 * period);
        }
        true
    } else {
        let phase = (since - tokens.caret_blink_delay) % period;
        let on = phase < 0.5 * period;
        let next = if on { 0.5 * period - phase } else { period - phase };
        ui.request_wake(now + next);
        on
    };

    let selection = if s.preedit.is_none() {
        s.editor.selection().map(|r| {
            let a = shown.map(s.editor.text(), r.start);
            let b = shown.map(s.editor.text(), r.end);
            (text_width(ui, &shown.text[..a], cfg.role), text_width(ui, &shown.text[..b], cfg.role))
        })
    } else {
        None
    };
    let preedit_span = s.preedit.as_ref().map(|p| {
        let x0 = text_width(ui, &shown.text[..shown.caret], cfg.role);
        let x1 = text_width(ui, &shown.text[..shown.caret + p.text.len()], cfg.role);
        (x0, x1)
    });
    let edit = Editing {
        scroll: s.scroll,
        selection,
        caret: (visible && (selection.is_none() || s.preedit.is_some())).then_some(caret_x),
        preedit: preedit_span,
    };
    paint(ui, area, cfg, &shown, Some(edit), text_w);

    // The input method goes where the caret is.
    let leading = ui.theme().text_style(cfg.role).leading;
    if area_rect.w > 0.0 {
        let x = area_rect.x + (caret_x - s.scroll).clamp(0.0, area_rect.w);
        let y = area_rect.y + 0.5 * (area_rect.h - leading);
        ui.set_ime_area(Rect::new(x, y, caret_w, leading));
    }
    put_session(ui, s);
    out
}

/// The text a field shows: bullets for a secure field, the composition at the caret.
struct Shown {
    text: String,
    /// Byte index in `text` of the caret (the start of the composition).
    caret: usize,
    /// Bytes per bullet of secure text (0: the text as it is).
    bullet: usize,
    /// Where the composition went and how long it is.
    inserted: Option<(usize, usize)>,
}

impl Shown {
    /// Maps a byte index of the field's `original` text to one of the shown text.
    fn map(&self, original: &str, i: usize) -> usize {
        let i =
            if self.bullet > 0 { original[..i.min(original.len())].chars().count() * self.bullet } else { i };
        match self.inserted {
            Some((at, len)) if i >= at => i + len,
            _ => i,
        }
    }
}

impl std::ops::Deref for Shown {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

fn shown_text(text: &str, cfg: &FieldConfig, preedit: Option<&Preedit>, cursor: usize) -> Shown {
    let (mut shown, mut caret, bullet) = if cfg.secure {
        let bullet = cfg.bullet;
        let count = text.chars().count();
        let before = text[..cursor.min(text.len())].chars().count();
        (bullet.to_string().repeat(count), before * bullet.len_utf8(), bullet.len_utf8())
    } else {
        (text.to_owned(), cursor.min(text.len()), 0)
    };
    caret = caret.min(shown.len());
    let mut inserted = None;
    if let Some(p) = preedit {
        shown.insert_str(caret, &p.text);
        inserted = Some((caret, p.text.len()));
    }
    Shown { text: shown, caret, bullet, inserted }
}

/// Width (pt) of `text` in `role`.
pub(crate) fn text_width<M>(ui: &mut Ui<M>, text: &str, role: TextRole) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    ui.measure_text(text, role, false, None)[0]
}

/// The caret index (bytes of `text`) closest to `x` (pt from the text's start).
fn index_at_x<M>(ui: &mut Ui<M>, text: &str, cfg: &FieldConfig, x: f32) -> usize {
    if x <= 0.0 || text.is_empty() {
        return 0;
    }
    let bounds: Vec<usize> = text.char_indices().map(|(i, _)| i).chain(std::iter::once(text.len())).collect();
    let bullet = cfg.bullet.to_string();
    let width = |ui: &mut Ui<M>, n: usize| -> f32 {
        let i = bounds[n];
        if cfg.secure {
            text_width(ui, &bullet.repeat(n), cfg.role)
        } else {
            text_width(ui, &text[..i], cfg.role)
        }
    };
    // The first boundary at or past x, then the nearer of it and the one before.
    let (mut lo, mut hi) = (0, bounds.len() - 1);
    if width(ui, hi) <= x {
        return text.len();
    }
    while lo < hi {
        let mid = (lo + hi) / 2;
        if width(ui, mid) < x {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo > 0 {
        let (a, b) = (width(ui, lo - 1), width(ui, lo));
        if x - a < b - x {
            return bounds[lo - 1];
        }
    }
    bounds[lo]
}

/// What the edited field adds to its text: scroll, selection, caret and composition (x in pt
/// from the text's start).
#[derive(Clone, Copy, Debug)]
struct Editing {
    scroll: f32,
    selection: Option<(f32, f32)>,
    caret: Option<f32>,
    preedit: Option<(f32, f32)>,
}

/// Fills `area` with the selection, the text (or the placeholder), the composition underline
/// and the caret.
fn paint<M>(
    ui: &mut Ui<M>,
    area: NodeId,
    cfg: &FieldConfig,
    shown: &Shown,
    edit: Option<Editing>,
    text_w: f32,
) {
    let style = ui.theme().text_style(cfg.role);
    let tokens = ui.theme().theme.controls.text_field.clone();
    let dark = ui.theme().theme.scheme == axion_config::Scheme::Dark;
    let scroll = edit.map_or(0.0, |e| e.scroll);
    ui.with_parent(area, |ui| {
        if let Some((x0, x1)) = edit.and_then(|e| e.selection) {
            let opacity = if dark { tokens.selection_opacity_dark } else { tokens.selection_opacity_light };
            let n = line_node(ui, "selection", x0 - scroll, x1 - x0, style.leading);
            ui.paint(n, PaintOp::Fill { color: Ink::from(ColorRole::Accent).opacity(opacity), inset: 0.0 });
        }
        if shown.is_empty() {
            if let Some((start, end)) = cfg.placeholder {
                let n = ui.add_node(&"placeholder");
                let s = ui.style_mut(n);
                s.position = Position::Absolute;
                s.inset = taffy::Rect {
                    left: LengthPercentageAuto::length(0.0),
                    right: LengthPercentageAuto::length(0.0),
                    top: LengthPercentageAuto::length(0.0),
                    bottom: LengthPercentageAuto::length(0.0),
                };
                let align = if edit.is_some() { TextAlign::Start } else { cfg.idle_align };
                let color = cfg.placeholder_color.into();
                ui.paint(n, PaintOp::Text { start, end, role: cfg.role, emphasized: false, color, align });
            }
        } else {
            let text_w = if text_w > 0.0 { text_w } else { text_width(ui, shown, cfg.role) };
            let range = ui.push_text(shown);
            let n = ui.add_node(&"text");
            let s = ui.style_mut(n);
            s.position = Position::Absolute;
            // Slack so the drawn text never wraps.
            let slack = style.size;
            match (edit.is_some(), cfg.idle_align) {
                (false, TextAlign::Center) => {
                    s.inset.left = LengthPercentageAuto::length(0.0);
                    s.inset.right = LengthPercentageAuto::length(0.0);
                }
                _ => {
                    s.inset.left = LengthPercentageAuto::length(-scroll);
                    s.size.width = Dimension::length(text_w + slack);
                }
            }
            s.inset.top = LengthPercentageAuto::length(0.0);
            s.size.height = Dimension::percent(1.0);
            let align = if edit.is_some() { TextAlign::Start } else { cfg.idle_align };
            ui.paint(
                n,
                PaintOp::Text {
                    start: range.0,
                    end: range.1,
                    role: cfg.role,
                    emphasized: false,
                    color: ColorRole::Label.into(),
                    align,
                },
            );
        }
        if let Some((x0, x1)) = edit.and_then(|e| e.preedit) {
            let n = ui.add_node(&"preedit");
            let s = ui.style_mut(n);
            s.position = Position::Absolute;
            s.inset.left = LengthPercentageAuto::length(x0 - scroll);
            s.inset.top = LengthPercentageAuto::percent(0.5);
            s.margin.top = LengthPercentageAuto::length(0.5 * style.leading - tokens.preedit_underline);
            s.size.width = Dimension::length(x1 - x0);
            s.size.height = Dimension::length(tokens.preedit_underline);
            ui.paint(n, PaintOp::Fill { color: ColorRole::Label.into(), inset: 0.0 });
        }
        if let Some(x) = edit.and_then(|e| e.caret) {
            let w = tokens.caret_width;
            let n = line_node(ui, "caret", x - scroll - 0.5 * w, w, style.leading);
            ui.node_mut(n).corner = Corner::Capsule;
            ui.paint(n, PaintOp::Fill { color: ColorRole::Accent.into(), inset: 0.0 });
        }
    });
}

/// An absolute node one text line tall, centred vertically, from `x` (pt) `w` wide.
fn line_node<M>(ui: &mut Ui<M>, key: &'static str, x: f32, w: f32, leading: f32) -> NodeId {
    let n = ui.add_node(&key);
    let s = ui.style_mut(n);
    s.position = Position::Absolute;
    s.inset.left = LengthPercentageAuto::length(x);
    s.inset.top = LengthPercentageAuto::percent(0.5);
    s.margin.top = LengthPercentageAuto::length(-0.5 * leading);
    s.size.width = Dimension::length(w.max(0.0));
    s.size.height = Dimension::length(leading);
    n
}

/// Adds the text area under `field`: grows, clips, holds the text.
pub(crate) fn text_area<M>(ui: &mut Ui<M>, field: NodeId) -> NodeId {
    ui.with_parent(field, |ui| {
        let n = ui.add_node(&"area");
        ui.node_mut(n).clip = true;
        let s = ui.style_mut(n);
        s.position = Position::Relative;
        s.flex_grow = 1.0;
        s.flex_shrink = 1.0;
        s.min_size.width = LengthPercentageAuto::length(0.0);
        s.size.height = Dimension::percent(1.0);
        s.flex_basis = Dimension::length(0.0);
        n
    })
}

/// Draws the focus ring around a field that has focus without the kit's keyboard ring
/// (text fields show their ring however they got focus). `corner` is the field's outline.
pub(crate) fn focus_ring<M>(ui: &mut Ui<M>, field: NodeId, corner: Corner, focused: bool) {
    let show = focused && !ui.focus_visible();
    let amount = ui.with_parent(field, |ui| {
        ui.animated("ring-amount", if show { 1.0 } else { 0.0 }, axion_anim::MotionToken::HoverIn)
    });
    if amount <= 0.0 {
        return;
    }
    let ring = ui.theme().theme.controls.focus_ring.clone();
    let out = ring.gap + 0.5 * ring.width;
    ui.with_parent(field, |ui| {
        let n = ui.add_node(&"ring");
        ui.node_mut(n).corner = match corner {
            Corner::Radius(r) => Corner::Radius(r + out),
            other => other,
        };
        let s = ui.style_mut(n);
        s.position = Position::Absolute;
        let o = LengthPercentageAuto::length(-out);
        s.inset = taffy::Rect { left: o, right: o, top: o, bottom: o };
        let color = Ink::from(ColorRole::Accent).opacity(ring.opacity * amount.clamp(0.0, 1.0));
        ui.paint(n, PaintOp::Stroke { color, width: ring.width, inset: 0.0 });
    });
}

/// Horizontal padding of a node (pt).
pub(crate) fn padding_x<M>(ui: &mut Ui<M>, node: NodeId, left: f32, right: f32) {
    let s = ui.style_mut(node);
    s.padding.left = LengthPercentage::length(left);
    s.padding.right = LengthPercentage::length(right);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(text: &str) -> Editor {
        Editor::new(text)
    }

    #[test]
    fn typing_replaces_selection() {
        let mut e = editor("https://example.com");
        e.select_all();
        e.insert("rust lang");
        assert_eq!(e.text(), "rust lang");
        assert_eq!(e.cursor(), 9);
    }

    #[test]
    fn backspace_and_delete_handle_multibyte() {
        let mut e = editor("añb");
        e.move_left(false, false);
        e.backspace();
        assert_eq!(e.text(), "ab");
        e.home(false);
        e.delete();
        assert_eq!(e.text(), "b");
    }

    #[test]
    fn word_motion_and_deletion() {
        let mut e = editor("hello wide world");
        e.backspace_word();
        assert_eq!(e.text(), "hello wide ");
        e.move_left(false, true);
        assert_eq!(e.cursor(), 6);
        e.move_right(true, true);
        assert_eq!(e.selected_text(), Some("wide"));
        e.move_left(false, false);
        e.delete_word();
        assert_eq!(e.text(), "hello  ");
    }

    #[test]
    fn arrows_collapse_selection() {
        let mut e = editor("abcdef");
        e.select_all();
        e.move_left(false, false);
        assert_eq!((e.cursor(), e.selection()), (0, None));
        e.end(true);
        e.move_right(false, false);
        assert_eq!(e.cursor(), 6);
    }

    #[test]
    fn control_characters_never_get_in() {
        let mut e = editor("");
        e.insert("a\nb\tc");
        assert_eq!(e.text(), "a bc");
    }

    #[test]
    fn double_click_selects_one_part_of_an_address() {
        let mut e = editor("https://www.rust-lang.org/learn");
        e.select_word_at(14);
        assert_eq!(e.selected_text(), Some("rust-lang"));
        e.select_word_at(28);
        assert_eq!(e.selected_text(), Some("learn"));
    }

    #[test]
    fn typing_runs_undo_as_one_step_and_redo_comes_back() {
        let mut e = editor("");
        let mut h = History::default();
        for (i, c) in "abc".chars().enumerate() {
            let prev = e.clone();
            e.insert(&c.to_string());
            h.record(&prev, EditKind::Typing, i as f32 * 0.1, 1.0, 10);
        }
        // A pause starts a new step.
        let prev = e.clone();
        e.insert("d");
        h.record(&prev, EditKind::Typing, 5.0, 1.0, 10);
        assert!(h.undo(&mut e));
        assert_eq!(e.text(), "abc");
        assert!(h.undo(&mut e));
        assert_eq!(e.text(), "");
        assert!(!h.undo(&mut e));
        assert!(h.redo(&mut e));
        assert_eq!(e.text(), "abc");
        // A new edit drops the redo.
        let prev = e.clone();
        e.insert("x");
        h.record(&prev, EditKind::Other, 6.0, 1.0, 10);
        assert!(!h.redo(&mut e));
    }

    #[test]
    fn the_history_keeps_its_limit() {
        let mut e = editor("");
        let mut h = History::default();
        for i in 0..20 {
            let prev = e.clone();
            e.insert("x");
            h.record(&prev, EditKind::Other, i as f32, 1.0, 5);
        }
        let mut n = 0;
        while h.undo(&mut e) {
            n += 1;
        }
        assert_eq!(n, 5);
        assert_eq!(e.text().len(), 15);
    }

    #[test]
    fn shift_extends_motions_and_commands_match_exactly() {
        let keys = EditKeys::default();
        let chord = |s: &str| s.parse::<Chord>().expect("chord");
        assert_eq!(keys.action(&chord("Shift+Left")), Some((Action::Left, true)));
        assert_eq!(keys.action(&chord("Ctrl+Shift+Right")), Some((Action::WordRight, true)));
        assert_eq!(keys.action(&chord("Shift+Delete")), Some((Action::Cut, false)));
        assert_eq!(keys.action(&chord("Ctrl+Shift+Z")), Some((Action::Redo, false)));
        assert_eq!(keys.action(&chord("Ctrl+Shift+C")), None);
        assert_eq!(keys.action(&chord("Enter")), Some((Action::Submit, false)));
    }

    #[test]
    fn secure_text_shows_bullets_and_maps_the_caret() {
        let cfg = FieldConfig {
            vertical_to_app: false,
            secure: true,
            role: TextRole::Body,
            select_all_on_click: false,
            placeholder: None,
            placeholder_color: ColorRole::TertiaryLabel,
            idle_align: TextAlign::Start,
            bullet: '\u{2022}',
        };
        let shown = shown_text("pä", &cfg, None, 3);
        assert_eq!(shown.text, "\u{2022}\u{2022}");
        assert_eq!(shown.caret, 6);
        let pre = Preedit { text: "日本".into(), cursor: Some((6, 6)) };
        let plain = FieldConfig { secure: false, ..cfg };
        let shown = shown_text("ab", &plain, Some(&pre), 1);
        assert_eq!(shown.text, "a日本b");
        assert_eq!(shown.map("ab", 2), 2 + "日本".len());
    }
}

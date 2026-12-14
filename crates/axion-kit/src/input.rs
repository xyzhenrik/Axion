//! Input: events from the window, hit-tested against the previous frame's layout and queued per
//! key until that key's builder finishes.

use axion_config::{Chord, Modifiers};
use axion_glass::Rect;

use crate::focus::{FocusEntry, KitKeys};
use crate::key::KeyId;
use crate::node::{NIL, Sense};
use crate::theme::Tuning;

/// A pointer button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
}

/// Input in window coordinates (pt), converted from the windowing system by the app.
#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    PointerMoved([f32; 2]),
    PointerLeft,
    PointerButton {
        button: PointerButton,
        pressed: bool,
    },
    /// Scroll distance in pt (positive y scrolls content up, like a touchpad swipe up).
    Scroll([f32; 2]),
    /// The fingers left the touchpad (rubber bands spring back).
    ScrollEnd,
    /// A key with the modifiers held (the same chords as `axion-config`'s keymap).
    Key {
        chord: Chord,
        pressed: bool,
    },
    /// Typed text (after the keyboard layout and IME).
    Text(String),
    /// The IME's text in progress and the selection inside it (byte offsets); an empty text
    /// ends the composition.
    Preedit {
        text: String,
        cursor: Option<(usize, usize)>,
    },
    Modifiers(Modifiers),
    /// The window became active or inactive.
    WindowFocused(bool),
    /// An assistive technology clicked this widget (as the activate keys would).
    Activate(KeyId),
    /// An assistive technology replaced the whole text of this text field.
    SetText(KeyId, String),
    /// An assistive technology typed this text into this text field (at its selection).
    InsertText(KeyId, String),
}

/// A drag of a pressed widget (pt, window coordinates).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drag {
    pub start: [f32; 2],
    pub pos: [f32; 2],
    /// Movement since the previous frame.
    pub delta: [f32; 2],
    /// Moved past `Tuning::drag_threshold` (a click no longer counts).
    pub active: bool,
    /// The button went up this frame.
    pub released: bool,
}

/// What happened to one key since its previous build.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Events {
    pub clicks: u8,
    pub double_clicked: bool,
    pub pressed: bool,
    pub released: bool,
    pub long_pressed: bool,
    /// Secondary click at this point.
    pub context_click: Option<[f32; 2]>,
    /// Middle-button press at this point.
    pub middle_click: Option<[f32; 2]>,
    /// Esc on the topmost dismissable layer.
    pub dismissed: bool,
    /// The dismissal came from a press outside the layer, not from Esc.
    pub dismissed_by_press: bool,
    pub drag: Option<Drag>,
    pub scroll: [f32; 2],
    /// A touchpad scroll gesture ended.
    pub scroll_end: bool,
    /// The IME composition changed (see [`InputEvent::Preedit`]).
    pub preedit: Option<(String, Option<(usize, usize)>)>,
    /// Keys pressed while the widget had focus (not the ones the kit used itself).
    pub keys: Vec<Chord>,
    pub text: String,
    pub focus_gained: bool,
    pub focus_lost: bool,
    /// Activated from the keyboard (counts as a click too).
    pub activated: bool,
    /// An assistive technology set the whole text of this text field.
    pub set_value: Option<String>,
}

/// A node that takes input, as it was drawn in the previous frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hit {
    pub key: KeyId,
    /// Visual rect (pt).
    pub rect: Rect,
    /// Clipped to this (pt).
    pub clip: Rect,
    pub sense: Sense,
    /// Index of the nearest ancestor hit (hover goes up this chain), or NIL.
    pub parent: u32,
    /// Index of the nearest ancestor hit in the build tree, floating nodes included (a
    /// field's suggestions panel lies inside the field), or NIL.
    pub tree_parent: u32,
    /// Layer index: higher layers win.
    pub rank: u8,
    /// The innermost dismissable layer this lies in (itself included), or [`KeyId::NONE`].
    pub scope: KeyId,
}

impl Hit {
    fn contains(&self, p: [f32; 2]) -> bool {
        let inside = |r: &Rect| p[0] >= r.x && p[1] >= r.y && p[0] < r.right() && p[1] < r.bottom();
        inside(&self.rect) && inside(&self.clip)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Press {
    pub key: KeyId,
    pub button: PointerButton,
    pub start: [f32; 2],
    pub last: [f32; 2],
    pub time: f32,
    pub dragging: bool,
    pub long_fired: bool,
    pub drag_sense: bool,
}

/// Pointer, keyboard and focus state between frames.
#[derive(Default)]
pub(crate) struct InputState {
    pub queue: Vec<InputEvent>,
    pub pointer: Option<[f32; 2]>,
    pub modifiers: Modifiers,
    pub window_active: bool,
    pub press: Option<Press>,
    pub last_click: Option<(KeyId, f32)>,
    pub focus: Option<KeyId>,
    pub focus_visible: bool,
    /// From the previous frame.
    pub hits: Vec<Hit>,
    pub focus_chain: Vec<FocusEntry>,
    /// Dismissable layers in build order (the last is on top), and whether a press outside
    /// dismisses it.
    pub layers: Vec<(KeyId, bool)>,
    pub pending: Vec<(KeyId, Events)>,
    /// Hovered keys, innermost first.
    pub hover_chain: Vec<KeyId>,
    pub unhandled: Vec<Chord>,
    /// The time a long press would fire, while one is possible.
    pub long_press_at: Option<f32>,
    /// A scroll event came in with the latest input (tooltips hide on it).
    pub scrolled: bool,
}

impl InputState {
    pub fn new() -> Self {
        Self { window_active: true, ..Self::default() }
    }

    pub fn events_mut(&mut self, key: KeyId) -> &mut Events {
        let i = match self.pending.iter().position(|(k, _)| *k == key) {
            Some(i) => i,
            None => {
                self.pending.push((key, Events::default()));
                self.pending.len() - 1
            }
        };
        &mut self.pending[i].1
    }

    pub fn take_events(&mut self, key: KeyId) -> Option<Events> {
        let i = self.pending.iter().position(|(k, _)| *k == key)?;
        Some(self.pending.swap_remove(i).1)
    }

    /// The topmost hit at `p`.
    pub fn hit_at(&self, p: [f32; 2]) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, hit) in self.hits.iter().enumerate() {
            if hit.contains(p) && best.is_none_or(|b| hit.rank >= self.hits[b].rank) {
                best = Some(i);
            }
        }
        best
    }

    fn hit_of(&self, key: KeyId) -> Option<&Hit> {
        self.hits.iter().find(|h| h.key == key)
    }

    /// Recomputes the hover chain from the pointer; returns whether it changed.
    pub fn update_hover(&mut self) -> bool {
        let old_len = self.hover_chain.len();
        let old_first = self.hover_chain.first().copied();
        let old_hash = self.hover_chain.iter().fold(0u64, |h, k| h.rotate_left(7) ^ k.0);
        self.hover_chain.clear();
        if let Some(p) = self.pointer {
            if let Some(press) = self.press {
                // While pressed, only the pressed widget shows hover (and only inside it), with
                // the hover-only parts of it under the pointer (a row's cell keeps its shine).
                if self.hit_of(press.key).is_some_and(|h| h.contains(p)) {
                    let mut at = self.hit_at(p);
                    let mut inside = false;
                    while let Some(i) = at {
                        let hit = self.hits[i];
                        if hit.key == press.key {
                            inside = true;
                            break;
                        }
                        if !hit.sense.contains(Sense::CLICK) {
                            self.hover_chain.push(hit.key);
                        }
                        at = (hit.parent != NIL).then_some(hit.parent as usize);
                    }
                    if !inside {
                        self.hover_chain.clear();
                    }
                    self.hover_chain.push(press.key);
                }
            } else if let Some(mut i) = self.hit_at(p) {
                loop {
                    let hit = self.hits[i];
                    self.hover_chain.push(hit.key);
                    if hit.parent == NIL {
                        break;
                    }
                    i = hit.parent as usize;
                }
            }
        }
        let new_hash = self.hover_chain.iter().fold(0u64, |h, k| h.rotate_left(7) ^ k.0);
        old_len != self.hover_chain.len()
            || old_first != self.hover_chain.first().copied()
            || old_hash != new_hash
    }

    /// Whether the press is inside its widget.
    pub fn press_inside(&self) -> Option<KeyId> {
        let press = self.press?;
        let p = self.pointer?;
        self.hit_of(press.key).filter(|h| h.contains(p)).map(|h| h.key)
    }

    /// Works through the queued events. `now` is the frame time in seconds.
    pub fn process(&mut self, now: f32, tuning: &Tuning, keys: &KitKeys) {
        let mut queue = std::mem::take(&mut self.queue);
        self.scrolled = false;
        for event in queue.drain(..) {
            match event {
                InputEvent::PointerMoved(p) => self.pointer_moved(p, tuning),
                InputEvent::PointerLeft => self.pointer = None,
                InputEvent::PointerButton { button, pressed: true } => self.button_down(button, now),
                InputEvent::PointerButton { button, pressed: false } => self.button_up(button, now, tuning),
                InputEvent::Scroll(delta) => {
                    self.scrolled = true;
                    self.scroll(delta)
                }
                InputEvent::Key { chord, pressed: true } => self.key(chord, keys),
                InputEvent::Key { pressed: false, .. } => {}
                InputEvent::Text(text) => {
                    if let Some(focus) = self.focus {
                        self.events_mut(focus).text.push_str(&text);
                    }
                }
                InputEvent::Preedit { text, cursor } => {
                    if let Some(focus) = self.focus {
                        self.events_mut(focus).preedit = Some((text, cursor));
                    }
                }
                InputEvent::ScrollEnd => self.scroll_end(),
                InputEvent::Activate(key) => {
                    let events = self.events_mut(key);
                    events.clicks = events.clicks.saturating_add(1);
                    events.activated = true;
                }
                InputEvent::SetText(key, text) => self.events_mut(key).set_value = Some(text),
                InputEvent::InsertText(key, text) => self.events_mut(key).text.push_str(&text),
                InputEvent::Modifiers(m) => self.modifiers = m,
                InputEvent::WindowFocused(active) => {
                    self.window_active = active;
                    if !active {
                        self.press = None;
                        // The window went to the back: no field keeps editing.
                        self.set_focus(None);
                    }
                }
            }
        }
        // Give the (empty) buffer back so its capacity is reused.
        self.queue = queue;

        self.long_press_at = None;
        if let Some(press) = &mut self.press
            && !press.dragging
            && !press.long_fired
        {
            let at = press.time + tuning.long_press;
            if now >= at {
                press.long_fired = true;
                let key = press.key;
                self.events_mut(key).long_pressed = true;
            } else {
                self.long_press_at = Some(at);
            }
        }
    }

    fn pointer_moved(&mut self, p: [f32; 2], tuning: &Tuning) {
        self.pointer = Some(p);
        let Some(press) = &mut self.press else { return };
        let (dx, dy) = (p[0] - press.start[0], p[1] - press.start[1]);
        if !press.dragging && dx.hypot(dy) > tuning.drag_threshold {
            press.dragging = true;
        }
        let delta = [p[0] - press.last[0], p[1] - press.last[1]];
        press.last = p;
        if press.drag_sense {
            let (key, start, active) = (press.key, press.start, press.dragging);
            let events = self.events_mut(key);
            let drag = events.drag.get_or_insert(Drag { start, ..Drag::default() });
            drag.pos = p;
            drag.delta = [drag.delta[0] + delta[0], drag.delta[1] + delta[1]];
            drag.active = active;
        }
    }

    fn button_down(&mut self, button: PointerButton, now: f32) {
        let Some(p) = self.pointer else { return };
        self.focus_visible = false;
        let target = self.hit_at(p);
        if let Some(&(layer, true)) = self.layers.last()
            && target.is_none_or(|i| self.hits[i].scope != layer)
        {
            let events = self.events_mut(layer);
            events.dismissed = true;
            events.dismissed_by_press = true;
            return;
        }
        // A press that does not land on the focused widget (or something inside it, such as a
        // search field's clear button) takes the keyboard focus away, wherever it lands: on
        // other widgets, on empty space, with any button.
        let inside = target.is_some_and(|i| self.inside_focused(i));
        if !inside {
            self.set_focus(None);
        }
        let Some(i) = target else { return };
        // The innermost widget that takes clicks.
        let mut i = i;
        while !self.hits[i].sense.contains(Sense::CLICK) {
            match self.hits[i].parent {
                NIL => return,
                parent => i = parent as usize,
            }
        }
        let hit = self.hits[i];
        match button {
            PointerButton::Primary => {
                self.press = Some(Press {
                    key: hit.key,
                    button,
                    start: p,
                    last: p,
                    time: now,
                    dragging: false,
                    long_fired: false,
                    drag_sense: hit.sense.contains(Sense::DRAG),
                });
                self.events_mut(hit.key).pressed = true;
                if self.focus_chain.iter().any(|f| f.key == hit.key) {
                    self.set_focus(Some(hit.key));
                }
            }
            PointerButton::Secondary => self.events_mut(hit.key).context_click = Some(p),
            PointerButton::Middle => self.events_mut(hit.key).middle_click = Some(p),
        }
    }

    fn button_up(&mut self, button: PointerButton, now: f32, tuning: &Tuning) {
        let Some(press) = self.press else { return };
        if press.button != button {
            return;
        }
        let inside = self.press_inside().is_some();
        self.press = None;
        let click = inside && !press.dragging && !press.long_fired;
        let double = click
            && self.last_click.is_some_and(|(key, at)| key == press.key && now - at <= tuning.double_click);
        self.last_click = if click && !double { Some((press.key, now)) } else { None };
        let events = self.events_mut(press.key);
        events.released = true;
        if let Some(drag) = &mut events.drag {
            drag.released = true;
        } else if press.drag_sense {
            // A release without a move in its frame still ends a drag that was on.
            events.drag = Some(Drag {
                start: press.start,
                pos: press.last,
                released: true,
                active: press.dragging,
                ..Drag::default()
            });
        }
        if click {
            events.clicks = events.clicks.saturating_add(1);
            events.double_clicked = double;
        }
    }

    fn scroll(&mut self, delta: [f32; 2]) {
        let Some(p) = self.pointer else { return };
        let Some(mut i) = self.hit_at(p) else { return };
        loop {
            let hit = self.hits[i];
            if hit.sense.contains(Sense::SCROLL) {
                let events = self.events_mut(hit.key);
                events.scroll = [events.scroll[0] + delta[0], events.scroll[1] + delta[1]];
                return;
            }
            match hit.parent {
                NIL => return,
                parent => i = parent as usize,
            }
        }
    }

    fn scroll_end(&mut self) {
        let Some(p) = self.pointer else { return };
        let Some(mut i) = self.hit_at(p) else { return };
        loop {
            let hit = self.hits[i];
            if hit.sense.contains(Sense::SCROLL) {
                self.events_mut(hit.key).scroll_end = true;
                return;
            }
            match hit.parent {
                NIL => return,
                parent => i = parent as usize,
            }
        }
    }

    fn key(&mut self, chord: Chord, keys: &KitKeys) {
        if KitKeys::matches(&keys.next, &chord) {
            self.step_focus(true);
        } else if KitKeys::matches(&keys.previous, &chord) {
            self.step_focus(false);
        } else if KitKeys::matches(&keys.dismiss, &chord) {
            if let Some(&(layer, _)) = self.layers.last() {
                self.events_mut(layer).dismissed = true;
            } else if self.focus.is_some() {
                self.set_focus(None);
            } else {
                self.unhandled.push(chord);
            }
        } else if KitKeys::matches(&keys.activate, &chord)
            && let Some(focus) = self.focus
            && self.focus_chain.iter().any(|f| f.key == focus && f.clickable)
        {
            let events = self.events_mut(focus);
            events.clicks = events.clicks.saturating_add(1);
            events.activated = true;
        } else {
            if let Some(focus) = self.focus {
                self.events_mut(focus).keys.push(chord.clone());
            }
            self.unhandled.push(chord);
        }
    }

    /// Whether the hit `i` is the focused widget or lies inside it (floating children such as
    /// an address field's suggestions panel included).
    fn inside_focused(&self, i: usize) -> bool {
        let Some(focus) = self.focus else { return false };
        let mut at = Some(i);
        while let Some(i) = at {
            let hit = &self.hits[i];
            if hit.key == focus {
                return true;
            }
            at = (hit.tree_parent != NIL).then_some(hit.tree_parent as usize);
        }
        false
    }

    pub fn set_focus(&mut self, key: Option<KeyId>) {
        if self.focus == key {
            return;
        }
        if let Some(old) = self.focus {
            self.events_mut(old).focus_lost = true;
        }
        if let Some(new) = key {
            self.events_mut(new).focus_gained = true;
        }
        self.focus = key;
    }

    /// Tab / Shift-Tab: moves focus within the topmost dismissable layer (or the whole window).
    fn step_focus(&mut self, forward: bool) {
        let trap = self.layers.last().map(|&(key, _)| key);
        let in_scope = |f: &FocusEntry| trap.is_none_or(|t| f.layer == t);
        let count = self.focus_chain.iter().filter(|f| in_scope(f)).count();
        if count == 0 {
            return;
        }
        let current = self
            .focus
            .and_then(|key| self.focus_chain.iter().filter(|f| in_scope(f)).position(|f| f.key == key));
        let index = match (current, forward) {
            (Some(i), true) => (i + 1) % count,
            (Some(i), false) => (i + count - 1) % count,
            (None, true) => 0,
            (None, false) => count - 1,
        };
        let key = self.focus_chain.iter().filter(|f| in_scope(f)).nth(index).map(|f| f.key);
        self.focus_visible = true;
        self.set_focus(key);
    }
}

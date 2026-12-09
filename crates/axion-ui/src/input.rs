//! Hit testing, pointer and keyboard input.

use super::*;

impl Ui {
    // ---- hit testing & input ----

    /// The topmost visible node under `p` that paints something or reacts to input.
    pub fn hit(&self, p: Vec2) -> Option<NodeId> {
        self.hit_in(self.root, p)
    }

    pub(crate) fn hit_in(&self, node: NodeId, p: Vec2) -> Option<NodeId> {
        if !self.is_visible(node) {
            return None;
        }
        let widget = self.widget(node)?;
        if widget.passthrough || widget.clip && !widget.frame.contains(p) {
            return None;
        }
        // A segmented control takes the pointer itself (its segments may carry actions).
        if !matches!(widget.kind, WidgetKind::Segmented { .. }) {
            for child in self.child_ids(node).rev() {
                if let Some(hit) = self.hit_in(child, p) {
                    return Some(hit);
                }
            }
        }
        let solid = !widget.bridge && widget.background != Background::None
            || widget.action.is_some()
            || matches!(
                widget.kind,
                WidgetKind::TextField(_)
                    | WidgetKind::Toggle { .. }
                    | WidgetKind::Slider { .. }
                    | WidgetKind::Segmented { .. }
            );
        (solid && node != self.root && rounded_contains(widget.frame, widget.radius, p)).then_some(node)
    }

    /// The nearest node at or above `node` with an action.
    pub(crate) fn actionable(&self, mut node: NodeId) -> Option<NodeId> {
        loop {
            let widget = self.widget(node)?;
            if widget.action.is_some() && widget.enabled {
                return Some(node);
            }
            node = self.tree.parent(node)?;
        }
    }

    /// The button being held down, if any.
    pub fn pressed_action(&self) -> Option<NodeId> {
        self.pressed
    }

    /// Ends whatever the pointer holds without a click: a slider/toggle drag (it settles where
    /// it is, springing back), a held button (its glass springs back), a text selection.
    /// For a button-up that never reached the UI: pointer outside the window, focus lost, Esc,
    /// the held control hidden or removed. Returns the events of the settled drag.
    pub fn end_interaction(&mut self) -> Vec<UiEvent> {
        let mut events = Vec::new();
        self.field_select = None;
        if let Some(node) = self.dragging.take() {
            events.extend(self.release_knob(node));
        }
        self.pressed = None;
        if let Some((held, _)) = self.press_anchor.take() {
            self.release_press(held);
        }
        events
    }

    /// Whether the pointer holds something (a drag or a pressed button).
    pub fn is_holding(&self) -> bool {
        self.dragging.is_some() || self.pressed.is_some() || self.press_anchor.is_some()
    }

    /// Lets go of the held button without a click (the press became a drag of it).
    /// The held glass (or lens) springs back.
    pub fn cancel_press(&mut self) {
        self.pressed = None;
        if let Some((held, _)) = self.press_anchor.take() {
            self.release_press(held);
        }
    }

    /// The button under the pointer, if any.
    pub fn hovered(&self) -> Option<NodeId> {
        self.hover
    }

    /// The hovered button with a tooltip: its node, its frame and the tooltip.
    pub fn hovered_tooltip(&self) -> Option<(NodeId, Rect, &Tooltip)> {
        let node = self.hover?;
        let widget = self.widget(node)?;
        Some((node, widget.frame, widget.tooltip.as_ref()?))
    }

    /// The clickable node at `p`, if any.
    pub fn hit_action(&self, p: Vec2) -> Option<NodeId> {
        self.hit(p).and_then(|n| self.actionable(n))
    }

    /// Whether the UI covers `p` (so pointer input there must not reach the page).
    pub fn covers(&self, p: Vec2) -> bool {
        self.hit(p).is_some()
    }

    pub fn cursor(&self) -> Option<UiCursor> {
        let node = self.hit(self.pointer?)?;
        let widget = self.widget(node)?;
        Some(if matches!(widget.kind, WidgetKind::TextField(_)) {
            UiCursor::Text
        } else if self.actionable(node).is_some()
            || matches!(
                widget.kind,
                WidgetKind::Toggle { .. } | WidgetKind::Slider { .. } | WidgetKind::Segmented { .. }
            )
        {
            UiCursor::Pointer
        } else {
            UiCursor::Default
        })
    }

    /// Feeds input in. Returns whether the UI consumed it, and what happened.
    pub fn handle(&mut self, input: UiInput) -> (bool, Vec<UiEvent>) {
        let mut events = Vec::new();
        let consumed = match input {
            UiInput::PointerMove(p) => {
                self.pointer = Some(p);
                if let Some(node) = self.dragging {
                    if self.is_toggle(node) || self.is_segmented(node) {
                        let travel = if self.is_toggle(node) {
                            self.toggle_travel(node)
                        } else {
                            self.segment_travel(node)
                        };
                        if let Some(knob) = self.knobs.get_mut(&node) {
                            knob.drag_to(p.x, travel);
                        }
                    } else {
                        events.extend(self.slide_to(node, p));
                        // Dragged: the knob is under the pointer, not on its way there.
                        if let Some(value) = self.slider_value(node)
                            && let Some(knob) = self.knobs.get_mut(&node)
                        {
                            knob.follow = true;
                            knob.pos.snap(value);
                        }
                    }
                    return (true, events);
                }
                if let Some((node, word)) = self.field_select
                    && let Some(index) = self.field_index_at(node, p)
                {
                    match word {
                        Some((start, end)) => self.edit_field(node, |e| e.extend_by_words(start, end, index)),
                        None => self.edit_field(node, |e| e.move_to(index, true)),
                    }
                    return (true, events);
                }
                self.pull_glass(p);
                let hit = self.hit(p);
                let before = self.hover;
                self.hover = hit.and_then(|n| self.actionable(n));
                if self.hover != before && self.pressed.is_none() {
                    if let Some(old) = before {
                        self.unhover_glass(old);
                    }
                    if let Some(new) = self.hover {
                        self.hover_glass(new);
                    }
                }
                hit.is_some() || self.pressed.is_some()
            }
            UiInput::PointerLeave => {
                self.pointer = None;
                if let Some(old) = self.hover.take() {
                    self.unhover_glass(old);
                }
                false
            }
            UiInput::PointerDown => self.pointer_down(&mut events),
            UiInput::PointerUp => {
                self.field_select = None;
                if let Some(node) = self.dragging.take() {
                    events.extend(self.release_knob(node));
                    return (true, events);
                }
                let pressed = self.pressed.take();
                if let Some((held, _)) = self.press_anchor.take() {
                    self.release_press(held);
                }
                if let (Some(node), Some(p)) = (pressed, self.pointer)
                    && self.hit(p).and_then(|n| self.actionable(n)) == Some(node)
                    && let Some(action) = self.widget(node).and_then(|w| w.action)
                {
                    events.push(UiEvent::Clicked { action, node });
                }
                pressed.is_some() || self.pointer.is_some_and(|p| self.covers(p))
            }
            UiInput::Key { key, modifiers } => match self.focus {
                Some(node) => {
                    self.field_key(node, &key, modifiers, &mut events);
                    true
                }
                None => false,
            },
            UiInput::Text(text) => match self.focus {
                Some(node) => {
                    self.edit_field(node, |e| e.insert(&text));
                    true
                }
                None => false,
            },
        };
        (consumed, events)
    }

    pub(crate) fn pointer_down(&mut self, events: &mut Vec<UiEvent>) -> bool {
        let Some(p) = self.pointer else { return false };
        let Some(hit) = self.hit(p) else {
            // Clicking the page takes focus away from the UI.
            events.extend(self.blur());
            return false;
        };
        match self.widget(hit).map(|w| &w.kind) {
            Some(WidgetKind::Toggle { on }) => {
                // Decided on release: a tap flips it, a drag puts it where the knob is let go.
                let pos = if *on { 1.0 } else { 0.0 };
                events.extend(self.blur());
                self.knob(hit, pos).press(p.x);
                self.dragging = Some(hit);
                return true;
            }
            Some(WidgetKind::Segmented { selected }) => {
                let pos = self.segment_pos(hit, *selected);
                events.extend(self.blur());
                self.knob(hit, pos).press(p.x);
                self.dragging = Some(hit);
                return true;
            }
            Some(WidgetKind::Slider { value, .. }) => {
                let value = *value;
                events.extend(self.blur());
                self.knob(hit, value).press(p.x);
                self.dragging = Some(hit);
                events.extend(self.slide_to(hit, p));
                return true;
            }
            _ => {}
        }
        let is_field = self.widget(hit).is_some_and(Widget::is_focusable);
        if is_field {
            if self.focus == Some(hit) {
                // One click places the caret (and dragging selects), two select a word, three
                // everything.
                let now = Instant::now();
                let count = match self.last_click {
                    Some((at, q, n))
                        if now.duration_since(at) < MULTI_CLICK_TIME
                            && q.distance(p) < MULTI_CLICK_DISTANCE =>
                    {
                        n % 3 + 1
                    }
                    _ => 1,
                };
                self.last_click = Some((now, p, count));
                if let Some(index) = self.field_index_at(hit, p) {
                    match count {
                        1 => {
                            self.edit_field(hit, |e| e.move_to(index, false));
                            self.field_select = Some((hit, None));
                        }
                        2 => {
                            self.edit_field(hit, |e| e.select_word_at(index));
                            let word = self.field_editor(hit).map(|e| e.word_at(index));
                            self.field_select = word.map(|w| (hit, Some(w)));
                        }
                        _ => self.edit_field(hit, Editor::select_all),
                    }
                }
            } else {
                events.extend(self.focus(hit));
            }
        } else if !self.actionable(hit).and_then(|n| self.widget(n)).is_some_and(|w| w.keeps_focus) {
            events.extend(self.blur());
        }
        self.pressed = self.actionable(hit);
        // A field takes the press for its caret and selection: its glass stays put.
        if let Some((held, lens)) = self.pressed.filter(|_| !is_field).and_then(|n| self.press_target(n)) {
            self.press_glass(held, lens);
            self.press_anchor = Some((held, p));
        }
        true
    }

    pub(crate) fn field_editor(&self, node: NodeId) -> Option<&Editor> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(field) => Some(&field.editor),
            _ => None,
        }
    }

    /// The text index under `p` (logical px) in text field `node`.
    pub(crate) fn field_index_at(&self, node: NodeId, p: Vec2) -> Option<usize> {
        let Some(Widget { kind: WidgetKind::TextField(field), frame, .. }) = self.widget(node) else {
            return None;
        };
        let x = (p.x - frame.origin.x + field.scroll_x) * self.scale;
        Some(field.real_index(index_at(&field.buffer, x)))
    }

    pub(crate) fn field_key(&mut self, node: NodeId, key: &Key, m: Modifiers, events: &mut Vec<UiEvent>) {
        let word = m.ctrl;
        match key {
            Key::Named(name) => match name.as_str() {
                "Left" => self.edit_field(node, |e| e.move_left(m.shift, word)),
                "Right" => self.edit_field(node, |e| e.move_right(m.shift, word)),
                "Home" => self.edit_field(node, |e| e.home(m.shift)),
                "End" => self.edit_field(node, |e| e.end(m.shift)),
                "Backspace" if word => self.edit_field(node, Editor::backspace_word),
                "Backspace" => self.edit_field(node, Editor::backspace),
                "Delete" => self.edit_field(node, Editor::delete),
                "Enter" => {
                    let text = self.field_text(node).unwrap_or_default().to_owned();
                    events.push(UiEvent::Submitted { node, text });
                }
                "Escape" => {
                    events.push(UiEvent::Cancelled { node });
                    events.extend(self.blur());
                }
                _ => {}
            },
            Key::Char(c) if m.ctrl && !m.alt => {
                let selected = |ui: &Self| match ui.widget(node).map(|w| &w.kind) {
                    // Passwords never leave the field.
                    Some(WidgetKind::TextField(f)) if !f.secure => {
                        f.editor.selected_text().map(str::to_owned)
                    }
                    _ => None,
                };
                match c {
                    'a' => self.edit_field(node, Editor::select_all),
                    'c' => events.extend(selected(self).map(UiEvent::Copy)),
                    'x' => {
                        if let Some(text) = selected(self) {
                            events.push(UiEvent::Copy(text));
                            self.edit_field(node, Editor::backspace);
                        }
                    }
                    'v' => events.push(UiEvent::PasteRequested { node }),
                    _ => {}
                }
            }
            Key::Char(_) => {}
        }
    }
}

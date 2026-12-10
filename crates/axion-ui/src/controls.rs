//! Switch, segmented-control and slider behaviour. Controls have no motion of their own: they
//! are drawn at their value, and follow the pointer while dragged.

use super::*;

/// Pointer movement (logical px) that turns a press on a control into a drag.
const DRAG_SLOP: f32 = 3.0;

/// The switch or segmented control being held: its position follows a drag.
#[derive(Clone, Copy)]
pub(crate) struct Held {
    start_x: f32,
    start_pos: f32,
    /// Position along the travel (0 start, 1 end).
    pub(crate) pos: f32,
    moved: bool,
}

impl Ui {
    pub(crate) fn is_toggle(&self, node: NodeId) -> bool {
        matches!(self.widget(node).map(|w| &w.kind), Some(WidgetKind::Toggle { .. }))
    }

    pub(crate) fn is_segmented(&self, node: NodeId) -> bool {
        matches!(self.widget(node).map(|w| &w.kind), Some(WidgetKind::Segmented { .. }))
    }

    /// Starts holding the switch or segmented control at `pos`, pointer at `x` (logical px).
    pub(crate) fn hold(&mut self, node: NodeId, pos: f32, x: f32) {
        self.dragging = Some(node);
        self.held = Some(Held { start_x: x, start_pos: pos, pos, moved: false });
    }

    /// The held control follows the pointer.
    pub(crate) fn drag_held(&mut self, node: NodeId, x: f32) {
        let travel = if self.is_toggle(node) { toggle_travel() } else { self.segment_travel(node) };
        let Some(held) = &mut self.held else { return };
        if (x - held.start_x).abs() > DRAG_SLOP {
            held.moved = true;
        }
        if held.moved {
            held.pos = (held.start_pos + (x - held.start_x) / travel.max(1.0)).clamp(0.0, 1.0);
        }
    }

    /// The position of `node` while it is being dragged.
    pub(crate) fn held_pos(&self, node: NodeId) -> Option<f32> {
        self.held.filter(|_| self.dragging == Some(node)).map(|h| h.pos)
    }

    /// The knob position (0–1) of segment `index` of a segmented control.
    pub(crate) fn segment_pos(&self, node: NodeId, index: usize) -> f32 {
        let count = self.tree.children(node).map_or(1, |c| c.len());
        if count < 2 { 0.0 } else { index.min(count - 1) as f32 / (count - 1) as f32 }
    }

    /// Distance between the first and the last segment's centres (logical px).
    pub(crate) fn segment_travel(&self, node: NodeId) -> f32 {
        let children = self.tree.children(node).unwrap_or_default();
        match (children.first(), children.last()) {
            (Some(&a), Some(&b)) => (self.frame(b).center().x - self.frame(a).center().x).abs(),
            _ => 1.0,
        }
    }

    /// The selection pill of a segmented control at position `pos` (logical px): between two
    /// segments it takes the in-between position and width.
    pub(crate) fn segment_pill(&self, node: NodeId, pos: f32) -> Option<Rect> {
        let children = self.tree.children(node).unwrap_or_default();
        let n = children.len();
        if n == 0 {
            return None;
        }
        let f = pos.clamp(0.0, 1.0) * (n - 1) as f32;
        let i = (f.floor() as usize).min(n - 1);
        let j = (i + 1).min(n - 1);
        let t = f - i as f32;
        let (a, b) = (self.frame(children[i]), self.frame(children[j]));
        let width = a.size.x + (b.size.x - a.size.x) * t;
        let centre = a.center() + (b.center() - a.center()) * t;
        Some(Rect { origin: centre - Vec2::new(width, a.size.y) / 2.0, size: Vec2::new(width, a.size.y) })
    }

    /// Lets go of a held segmented control: a drag snaps to the nearest segment, a tap selects
    /// the segment under the pointer.
    fn release_segmented(&mut self, node: NodeId, held: Held) -> Option<UiEvent> {
        let selected = match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Segmented { selected }) => *selected,
            _ => return None,
        };
        let children = self.tree.children(node).unwrap_or_default();
        let n = children.len().max(1);
        let index = if held.moved {
            ((held.pos * (n - 1) as f32).round() as usize).min(n - 1)
        } else {
            self.pointer
                .and_then(|p| children.iter().position(|&c| self.frame(c).contains(p)))
                .unwrap_or(selected)
        };
        if index == selected {
            return None;
        }
        self.set_value(node, index as f32);
        // A segment with an action reports that (settings rows); else the new index.
        match children.get(index).and_then(|&c| self.widget(c).and_then(|w| w.action.map(|a| (a, c)))) {
            Some((action, child)) => Some(UiEvent::Clicked { action, node: child }),
            None => Some(UiEvent::ValueChanged { node, value: index as f32 }),
        }
    }

    /// Lets go of a held control (`node` was `dragging`). A tap flips a switch; a drag leaves it
    /// where it was let go. Sliders report their changes while dragged.
    pub(crate) fn release_control(&mut self, node: NodeId) -> Option<UiEvent> {
        let held = self.held.take()?;
        if self.is_segmented(node) {
            return self.release_segmented(node, held);
        }
        let on = match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Toggle { on }) => *on,
            _ => return None,
        };
        let now_on = if held.moved { held.pos > 0.5 } else { !on };
        if now_on == on {
            return None;
        }
        let value = f32::from(u8::from(now_on));
        self.set_value(node, value);
        Some(UiEvent::ValueChanged { node, value })
    }

    /// Moves a slider's value under the pointer.
    pub(crate) fn slide_to(&mut self, slider: NodeId, p: Vec2) -> Option<UiEvent> {
        let frame = self.frame(slider);
        let line =
            matches!(self.widget(slider).map(|w| &w.kind), Some(WidgetKind::Slider { line: true, .. }));
        let inset = if line { 0.0 } else { SLIDER_KNOB / 2.0 };
        let span = (frame.size.x - 2.0 * inset).max(1.0);
        let value = ((p.x - frame.origin.x - inset) / span).clamp(0.0, 1.0);
        match self.widget(slider).map(|w| &w.kind) {
            Some(WidgetKind::Slider { value: v, .. }) if (*v - value).abs() > f32::EPSILON => {
                self.set_value(slider, value);
                Some(UiEvent::ValueChanged { node: slider, value })
            }
            _ => None,
        }
    }

    /// Swaps an icon widget's glyph.
    pub fn set_icon(&mut self, node: NodeId, icon: axion_compositor::Icon) {
        if let Some(WidgetKind::Icon { icon: i, .. }) =
            self.tree.get_node_context_mut(node).map(|w| &mut w.kind)
        {
            *i = icon;
        }
    }

    /// Resizes an icon widget's glyph (logical px).
    pub fn set_icon_size(&mut self, node: NodeId, side: f32) {
        if let Some(WidgetKind::Icon { size, .. }) = self.tree.get_node_context_mut(node).map(|w| &mut w.kind)
            && (*size - side).abs() > f32::EPSILON
        {
            *size = side;
            let _ = self.tree.mark_dirty(node);
            self.needs_layout = true;
        }
    }

    /// The control being dragged, if any.
    pub fn dragging(&self) -> Option<NodeId> {
        self.dragging
    }

    /// Sets a toggle (> 0.5 is on), segment (index) or slider (0–1) without emitting an event.
    pub fn set_value(&mut self, node: NodeId, value: f32) {
        match self.tree.get_node_context_mut(node).map(|w| &mut w.kind) {
            Some(WidgetKind::Toggle { on }) => *on = value > 0.5,
            Some(WidgetKind::Segmented { selected }) => *selected = value.max(0.0).round() as usize,
            Some(WidgetKind::Slider { value: v, .. }) => *v = value.clamp(0.0, 1.0),
            _ => {}
        }
    }
}

/// (track size, knob size) of a switch, logical px.
pub(crate) fn toggle_geometry() -> (Vec2, Vec2) {
    let knob_h = TOGGLE_SIZE.y - 2.0 * TOGGLE_INSET;
    (TOGGLE_SIZE, Vec2::new(knob_h * TOGGLE_KNOB_ASPECT, knob_h))
}

fn toggle_travel() -> f32 {
    let (track, knob) = toggle_geometry();
    track.x - 2.0 * TOGGLE_INSET - knob.x
}

//! Switch, segmented-control and slider knobs.

use super::*;

impl Ui {
    pub(crate) fn is_toggle(&self, node: NodeId) -> bool {
        matches!(self.widget(node).map(|w| &w.kind), Some(WidgetKind::Toggle { .. }))
    }

    /// Which kind of knob control `node` is: 0 switch, 1 segmented control, 2 slider.
    pub(crate) fn knob_kind(&self, node: NodeId) -> Option<u8> {
        match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Toggle { .. }) => Some(0),
            Some(WidgetKind::Segmented { .. }) => Some(1),
            Some(WidgetKind::Slider { .. }) => Some(2),
            _ => None,
        }
    }

    /// Where the knob of `node` rests (its value): 0–1 along the travel.
    pub(crate) fn knob_rest(&self, node: NodeId) -> f32 {
        match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Toggle { on }) => f32::from(u8::from(*on)),
            Some(WidgetKind::Segmented { selected }) => self.segment_pos(node, *selected),
            Some(WidgetKind::Slider { value, .. }) => *value,
            _ => 0.0,
        }
    }

    /// A control about to be removed keeps its moving knob for a rebuilt twin.
    pub(crate) fn retire_knob(&mut self, node: NodeId, knob: Knob) {
        if self.theme.config().glass.reduce_motion || knob.is_settled() {
            return;
        }
        if let Some(kind) = self.knob_kind(node) {
            self.retired_knobs.push(RetiredKnob { kind, center: self.frame(node).center(), knob });
        }
    }

    /// After a rebuild: a new control of the same kind at (nearly) the place of a retired one
    /// continues its knob, which now springs to the new value from where it was.
    pub(crate) fn adopt_retired_knobs(&mut self) {
        if self.retired_knobs.is_empty() {
            return;
        }
        let mut retired = std::mem::take(&mut self.retired_knobs);
        let mut stack = vec![self.root];
        while let Some(node) = stack.pop() {
            stack.extend(self.tree.children(node).unwrap_or_default());
            let Some(kind) = self.knob_kind(node) else { continue };
            if self.knobs.contains_key(&node) {
                continue;
            }
            let at = self.frame(node).center();
            let best = retired
                .iter()
                .enumerate()
                .filter(|(_, r)| r.kind == kind && r.center.distance(at) < KNOB_ADOPT_DISTANCE)
                .min_by(|a, b| a.1.center.distance(at).total_cmp(&b.1.center.distance(at)))
                .map(|(i, _)| i);
            if let Some(i) = best {
                let mut knob = retired.swap_remove(i).knob;
                let rest = self.knob_rest(node);
                if knob.is_held() {
                    knob.release(rest);
                } else {
                    knob.go(rest);
                }
                self.knobs.insert(node, knob);
            }
        }
    }

    /// The knob state of a switch or slider, created at `pos` if it isn't animating yet.
    pub(crate) fn knob(&mut self, node: NodeId, pos: f32) -> &mut Knob {
        let spring = self.knob_spring();
        let reduce_motion = self.theme.config().glass.reduce_motion;
        let knob = self.knobs.entry(node).or_insert_with(|| Knob::new(pos, spring, reduce_motion));
        knob.configure(spring, reduce_motion);
        knob
    }

    /// The spring a knob travels on (`motion.switch`, in the kit's duration and bounce).
    pub(crate) fn knob_spring(&self) -> KitSpring {
        let motion = &self.theme.config().motion;
        if self.theme.config().glass.reduce_motion {
            KitSpring::new(0.15, 0.0)
        } else {
            let damping = self.theme.config().glass.damping(motion.switch.damping);
            let bounce = if damping <= 1.0 { 1.0 - damping } else { 1.0 / damping - 1.0 };
            KitSpring::new(motion.switch.response * motion.speed, bounce)
        }
    }

    /// (track size, knob size) of a switch, logical px.
    pub(crate) fn toggle_geometry() -> (Vec2, Vec2) {
        let knob_h = TOGGLE_SIZE.y - 2.0 * TOGGLE_INSET;
        (TOGGLE_SIZE, Vec2::new(knob_h * TOGGLE_KNOB_ASPECT, knob_h))
    }

    pub(crate) fn toggle_travel(&self, _node: NodeId) -> f32 {
        let (track, knob) = Self::toggle_geometry();
        track.x - 2.0 * TOGGLE_INSET - knob.x
    }

    pub(crate) fn is_segmented(&self, node: NodeId) -> bool {
        matches!(self.widget(node).map(|w| &w.kind), Some(WidgetKind::Segmented { .. }))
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

    /// The selection pill of a segmented control at knob position `pos` (logical px):
    /// between two segments it takes the in-between position and width.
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
        let mut centre = a.center() + (b.center() - a.center()) * t;
        // Pulled past an end: the pill follows a little (the knob is rubber-banded).
        if pos < 0.0 || pos > 1.0 {
            let over = if pos < 0.0 { pos } else { pos - 1.0 };
            centre.x += over * self.segment_travel(node).max(width);
        }
        Some(Rect { origin: centre - Vec2::new(width, a.size.y) / 2.0, size: Vec2::new(width, a.size.y) })
    }

    /// Lets go of a held segmented control: a drag snaps to the nearest segment, a tap selects
    /// the segment under the pointer.
    pub(crate) fn release_segmented(&mut self, node: NodeId) -> Option<UiEvent> {
        let selected = match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Segmented { selected }) => *selected,
            _ => return None,
        };
        let children = self.tree.children(node).unwrap_or_default();
        let n = children.len().max(1);
        let tapped = self.pointer.and_then(|p| children.iter().position(|&c| self.frame(c).contains(p)));
        let knob = self.knobs.get_mut(&node)?;
        let moved = knob.release(0.0);
        let dragged_to = knob.projected;
        let index = if moved {
            ((dragged_to.clamp(0.0, 1.0) * (n - 1) as f32).round() as usize).min(n - 1)
        } else {
            tapped.unwrap_or(selected)
        };
        let target = if n < 2 { 0.0 } else { index as f32 / (n - 1) as f32 };
        if let Some(knob) = self.knobs.get_mut(&node) {
            knob.go(target);
        }
        if index == selected {
            return None;
        }
        if let Some(WidgetKind::Segmented { selected }) =
            self.tree.get_node_context_mut(node).map(|w| &mut w.kind)
        {
            *selected = index;
        }
        // A segment with an action reports that (settings rows); else the new index.
        match children.get(index).and_then(|&c| self.widget(c).and_then(|w| w.action.map(|a| (a, c)))) {
            Some((action, child)) => Some(UiEvent::Clicked { action, node: child }),
            None => Some(UiEvent::ValueChanged { node, value: index as f32 }),
        }
    }

    /// Lets go of a held switch or slider.
    pub(crate) fn release_knob(&mut self, node: NodeId) -> Option<UiEvent> {
        if self.is_segmented(node) {
            return self.release_segmented(node);
        }
        let on = match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Toggle { on }) => Some(*on),
            Some(WidgetKind::Slider { value, .. }) => {
                let value = *value;
                if let Some(knob) = self.knobs.get_mut(&node) {
                    knob.release(value);
                }
                return None;
            }
            _ => None,
        }?;
        let knob = self.knobs.get_mut(&node)?;
        let moved = knob.release(0.0);
        let dragged_to = knob.projected;
        let now_on = if moved { dragged_to > 0.5 } else { !on };
        knob.go(if now_on { 1.0 } else { 0.0 });
        if now_on == on {
            return None;
        }
        let value = if now_on { 1.0 } else { 0.0 };
        if let Some(WidgetKind::Toggle { on }) = self.tree.get_node_context_mut(node).map(|w| &mut w.kind) {
            *on = now_on;
        }
        Some(UiEvent::ValueChanged { node, value })
    }

    /// The value of `node` if it is a slider.
    pub(crate) fn slider_value(&self, node: NodeId) -> Option<f32> {
        match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Slider { value, .. }) => Some(*value),
            _ => None,
        }
    }

    /// Moves a slider's knob under the pointer.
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

    /// Sets a toggle (> 0.5 is on) or slider (0–1) without emitting an event.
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

    /// The slider being dragged, if any.
    pub fn dragging(&self) -> Option<NodeId> {
        self.dragging
    }

    pub fn set_value(&mut self, node: NodeId, value: f32) {
        let target = if self.is_toggle(node) {
            (value > 0.5) as u8 as f32
        } else if self.is_segmented(node) {
            self.segment_pos(node, value.max(0.0).round() as usize)
        } else {
            value.clamp(0.0, 1.0)
        };
        if let Some(knob) = self.knobs.get_mut(&node) {
            knob.set(target);
        }
        match self.tree.get_node_context_mut(node).map(|w| &mut w.kind) {
            Some(WidgetKind::Toggle { on }) => *on = value > 0.5,
            Some(WidgetKind::Segmented { selected }) => *selected = value.max(0.0).round() as usize,
            Some(WidgetKind::Slider { value: v, .. }) => *v = value.clamp(0.0, 1.0),
            _ => {}
        }
    }
}

/// The press glow of a held knob's lens.
pub(crate) fn glow_of(knob: Option<&Knob>) -> f32 {
    knob.map_or(0.0, Knob::glow)
}

/// A moving knob whose control was removed (see `Ui::retire_knob`).
pub(crate) struct RetiredKnob {
    pub(crate) kind: u8,
    pub(crate) center: Vec2,
    pub(crate) knob: Knob,
}

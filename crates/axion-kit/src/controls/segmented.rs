//! Segmented control (spec §3.5): a row of mutually exclusive segments.
//!
//! ```ignore
//! // In a form: a track with a white raised pill on the selected segment.
//! ui.segmented("view", &mut state.view, &["Day", "Week", "Month"]);
//!
//! // In the toolbar: its own glass capsule with a fill on the selected segment.
//! ui.segmented("layout", &mut state.layout, &[]).icons(&[Icon::SquaresFour, Icon::List]).toolbar();
//! ```
//!
//! A click selects a segment; the selection slides there (`motion.selection`). The selection
//! can also be dragged. Pressed and held, or dragged, it grows (`controls.segmented.drag_scale`)
//! and turns into the clear thumb lens like a switch knob: no blur, the segments under it look
//! a little smaller and bend at its rim; on release it settles on the nearest segment and turns
//! solid again. With keyboard focus, Left and Right select the neighbouring segment. Forms use
//! `controls.segmented.height`; `.size(ControlSize::Large)` picks a control size instead (large
//! and extra large are capsules).

use axion_config::{Chord, Key};
use axion_icons::{Icon, Weight};
use taffy::{Dimension, LengthPercentageAuto, Position};

use crate::controls::common::{center, shine};
use crate::controls::switch::{held, knob_level};
use crate::draw::{Level, MAX_GLASS_LEVEL};
use crate::key::IntoKey;
use crate::node::{Corner, GlassSpec, Ink, NodeId, PaintOp, Role, Sense, Shine};
use crate::response::{Builder, Label, Response, Widget};
use crate::theme::{ColorRole, TextRole};
use crate::ui::Ui;
use crate::{MotionToken, rgba};

/// Slot of the track's state: 1 while the selection itself is being dragged.
const SLOT_DRAGGING: usize = 0;

/// A segmented control bound to the index of the selected segment (see the module docs).
pub struct Segmented<'a> {
    value: &'a mut usize,
    labels: &'a [&'a str],
    icons: &'a [Icon],
}

impl<M> Ui<M> {
    /// A segmented control: `value` is the selected segment, `labels` the segments' titles
    /// (add `.icons(..)` for symbol segments). Form style; `.toolbar()` for the toolbar.
    pub fn segmented<'a>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut usize,
        labels: &'a [&'a str],
    ) -> Builder<'_, M, Segmented<'a>> {
        let node = self.add_node(&key);
        self.node_mut(node).role = Role::RadioGroup;
        self.node_mut(node).sense |= Sense::DRAG | Sense::FOCUS;
        let tokens = &self.theme().theme.controls.segmented;
        let (height, radius) = (tokens.height, tokens.radius);
        self.node_mut(node).corner = Corner::Radius(radius);
        self.style_mut(node).size.height = Dimension::length(height);
        Builder::new(self, node, Segmented { value, labels, icons: &[] })
    }
}

impl<'a, M> Builder<'_, M, Segmented<'a>> {
    /// Symbols for the segments (with or without titles).
    pub fn icons(mut self, icons: &'a [Icon]) -> Self {
        self.widget_mut().icons = icons;
        self
    }

    /// The toolbar look: its own glass capsule, as tall as the toolbar's button groups.
    pub fn toolbar(mut self) -> Self {
        let height = self.ui().theme().layout.capsule_height;
        self.glass(Level::CHROME).bounce().capsule().height(height)
    }
}

/// Geometry of one build.
struct Geometry {
    count: usize,
    inset: f32,
    segment: f32,
    height: f32,
    corner: Corner,
}

impl Geometry {
    /// The segment under `x` (window pt) in a track at `left`.
    fn index_at(&self, left: f32, x: f32) -> usize {
        let i = ((x - left - self.inset) / self.segment).floor();
        i.clamp(0.0, (self.count - 1) as f32) as usize
    }

    /// Fractional position of a selection centred on `x`.
    fn position_at(&self, left: f32, x: f32) -> f32 {
        ((x - left - self.inset) / self.segment - 0.5).clamp(0.0, (self.count - 1) as f32)
    }

    fn inner_corner(&self) -> Corner {
        match self.corner {
            Corner::Radius(r) => Corner::Radius((r - self.inset).max(0.0)),
            Corner::Capsule | Corner::Circle => Corner::Capsule,
            other => other,
        }
    }
}

/// Whether `p` lies in `r`.
pub(crate) fn inside(r: axion_glass::Rect, p: [f32; 2]) -> bool {
    p[0] >= r.x && p[1] >= r.y && p[0] < r.right() && p[1] < r.bottom()
}

/// Whether `chord` is the unmodified named key `name` (`Left`, `Down`, `Enter` …).
pub(crate) fn named(chord: &Chord, name: &str) -> bool {
    chord.modifiers == Default::default() && matches!(&chord.key, Key::Named(n) if n == name)
}

impl<M> Widget<M> for Segmented<'_> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let count = self.labels.len().max(self.icons.len());
        if count == 0 {
            return;
        }
        *self.value = (*self.value).min(count - 1);
        if let Some(label) = self.labels.get(*self.value) {
            ui.set_a11y_value(node, label);
        }
        let theme = ui.theme();
        let tokens = theme.theme.controls.segmented.clone();
        let body = theme.text_style(TextRole::Body);
        let glyph = theme.theme.controls.toolbar.glyph_size;
        let cell = theme.layout.toolbar_cell_width;
        let glass = ui.node(node).glass;
        let toolbar = glass.is_some();
        let height = ui.style_mut(node).size.height.into_option().unwrap_or(tokens.height);
        let corner = match ui.node(node).corner {
            Corner::Square | Corner::Radius(_) => Corner::Radius(tokens.radius.min(0.5 * height)),
            c => c,
        };
        ui.node_mut(node).corner = corner;

        // Equal segments, as wide as the widest title (emphasized: the selected one is).
        let pad = 0.5 * height;
        let mut content: f32 = 0.0;
        for i in 0..count {
            let mut w = 0.0;
            if let Some(label) = self.labels.get(i).filter(|l| !l.is_empty()) {
                w += ui.measure_text(label, TextRole::Body, true, None)[0];
            }
            if self.icons.get(i).is_some() {
                w += body.size + if w > 0.0 { tokens.inset * 2.0 } else { 0.0 };
            }
            content = content.max(w);
        }
        let icon_size = if toolbar { glyph } else { body.size };
        let mut segment = content + 2.0 * pad;
        if toolbar && self.labels.iter().all(|l| l.is_empty()) {
            // Symbol segments are toolbar cells.
            segment = cell + 2.0 * tokens.inset;
        }
        let natural = count as f32 * segment + 2.0 * tokens.inset;
        let style_width = ui.style_mut(node).size.width;
        let width = if style_width.is_auto() {
            ui.style_mut(node).size.width = Dimension::length(natural);
            natural
        } else if let Some(w) = style_width.into_option() {
            w
        } else if response.rect.w > 0.0 {
            response.rect.w
        } else {
            natural
        };
        let g = Geometry {
            count,
            inset: tokens.inset,
            segment: ((width - 2.0 * tokens.inset) / count as f32).max(0.0),
            height,
            corner,
        };

        // Input: click, drag the selection, arrows.
        let press_point = ui.node_state(node).press_point();
        let old = *self.value;
        // Held on the selection: it lifts into the lens (also before the pointer moves).
        let on_selection = held(ui, response.key) && g.index_at(response.rect.x, press_point[0]) == old;
        let mut dragging = ui.node_state(node).slots[SLOT_DRAGGING] > 0.5;
        let rect = response.rect;
        if let Some(drag) = response.events.drag {
            let started_on_selection = g.index_at(rect.x, drag.start[0]) == *self.value;
            if drag.active && (dragging || started_on_selection) {
                dragging = true;
                ui.node_state(node).value.set(g.position_at(rect.x, drag.pos[0]));
            }
            if drag.released {
                if dragging {
                    let at = ui.node_state(node).value.value();
                    *self.value = (at.round() as usize).min(count - 1);
                } else if drag.active && inside(rect, drag.pos) {
                    *self.value = g.index_at(rect.x, drag.pos[0]);
                }
                dragging = false;
            }
        }
        if response.clicked() && !response.events.activated {
            *self.value = g.index_at(rect.x, press_point[0]);
        }
        let mut used = Vec::new();
        for chord in &response.events.keys {
            if named(chord, "Left") && *self.value > 0 {
                *self.value -= 1;
                used.push(chord.clone());
            } else if named(chord, "Right") && *self.value + 1 < count {
                *self.value += 1;
                used.push(chord.clone());
            }
        }
        for chord in &used {
            ui.consume_key(chord);
        }
        if *self.value != old {
            ui.mark_changed();
        }
        let motion = ui.motion(MotionToken::Selection);
        let target = *self.value as f32;
        let s = ui.node_state(node);
        s.slots[SLOT_DRAGGING] = if dragging { 1.0 } else { 0.0 };
        if s.is_new() {
            s.value.set(target);
        } else if !dragging {
            s.value.animate_to(target, motion);
        }
        let at = s.value.value();
        if s.value.is_animating() {
            ui.mark_animating();
        }

        // The track.
        let style = ui.style_mut(node);
        style.flex_direction = taffy::FlexDirection::Row;
        style.align_items = taffy::AlignItems::CENTER;
        let p = taffy::LengthPercentage::length(g.inset);
        style.padding = taffy::Rect { left: p, right: p, top: p, bottom: p };
        style.flex_shrink = 0.0;
        if !toolbar {
            let track = rgba(ui.theme().theme.colors.segment_track);
            ui.paint(node, PaintOp::Fill { color: Ink::Rgba(track), inset: 0.0 });
        }

        ui.with_parent(node, |ui| {
            selection(ui, node, &g, at, dragging || on_selection, glass);
            dividers(ui, &g, at);
            for i in 0..count {
                let seg = ui.add_node(&("segment", i as u32));
                let style = ui.style_mut(seg);
                style.size.width = Dimension::length(g.segment);
                style.size.height = Dimension::length(g.height - 2.0 * g.inset);
                style.flex_shrink = 0.0;
                style.gap.width = taffy::LengthPercentage::length(g.inset * 2.0);
                center(ui, seg);
                ui.node_mut(seg).sense |= Sense::HOVER;
                ui.node_mut(seg).corner = g.inner_corner();
                // The hover shine on segments that are not selected: on the toolbar the glass
                // lights up around the pointer.
                let selected = i == *self.value;
                if !selected && !dragging {
                    shine(ui, seg, if toolbar { Shine::Container } else { Shine::Own });
                }
                let (icon, label) = (self.icons.get(i).copied(), self.labels.get(i).copied());
                ui.with_parent(seg, |ui| segment_content(ui, icon, label, icon_size, selected));
            }
        });
    }
}

/// The selection: a raised pill in forms, a fill in the toolbar. Lifted (pressed or dragged) it
/// grows (`controls.segmented.drag_scale`, `motion.knob_lift`) and turns into the clear thumb
/// lens one glass level above the track (frosted glass under Reduce Transparency; Flat mode
/// keeps the solid pill, which still grows).
fn selection<M>(
    ui: &mut Ui<M>,
    track: NodeId,
    g: &Geometry,
    at: f32,
    lifted: bool,
    glass: Option<GlassSpec>,
) {
    let theme = ui.theme();
    let liquid = theme.liquid();
    let frosted = theme.theme.reduce_transparency;
    let grow = theme.motion.scale(theme.theme.controls.segmented.drag_scale);
    let lift = ui.animated("lift", if lifted { 1.0 } else { 0.0 }, MotionToken::KnobLift);
    let scale = 1.0 + (grow - 1.0) * lift;
    let level = match glass {
        Some(track) => Some((track.level + 1).min(MAX_GLASS_LEVEL)),
        None => knob_level(ui, track),
    }
    .filter(|_| liquid);
    let lens = level.map_or(0.0, |_| lift.clamp(0.0, 1.0));
    let (w, h) = (g.segment, g.height - 2.0 * g.inset);
    let (sw, sh) = (w * scale, h * scale);
    let x = g.inset + at * g.segment - 0.5 * (sw - w);
    let y = g.inset - 0.5 * (sh - h);
    let place = |ui: &mut Ui<M>, key: &str| {
        let node = ui.add_node(&key);
        let style = ui.style_mut(node);
        style.position = Position::Absolute;
        style.inset = taffy::Rect {
            left: LengthPercentageAuto::length(x),
            top: LengthPercentageAuto::length(y),
            right: LengthPercentageAuto::auto(),
            bottom: LengthPercentageAuto::auto(),
        };
        style.size = taffy::Size::from_lengths(sw, sh);
        ui.node_mut(node).corner = g.inner_corner();
        node
    };
    let pill = place(ui, "selection");
    ui.node_mut(pill).opacity = 1.0 - lens;
    if let Some(level) = level
        && lens > 0.0
    {
        // The lens shows the segments under it (minified): nothing is drawn on it.
        let glass = place(ui, "selection-lens");
        let mut spec = GlassSpec::new(level);
        spec.variant = if frosted { axion_glass::Variant::Regular } else { axion_glass::Variant::Lens };
        let n = ui.node_mut(glass);
        n.glass = Some(spec);
        n.opacity = lens;
    }
    match glass {
        Some(_) => ui.paint(pill, PaintOp::Fill { color: ColorRole::Fill1.into(), inset: 0.0 }),
        None => {
            let theme = &ui.theme().theme;
            let knob = &theme.controls.switch;
            let (contact, ambient) = (knob.contact_shadow, knob.ambient_shadow);
            let fill = rgba(theme.colors.segment_selection);
            for shadow in [ambient, contact] {
                let color = Ink::Rgba([0.0, 0.0, 0.0, shadow.opacity]);
                ui.paint(pill, PaintOp::Shadow { offset_y: shadow.offset_y, blur: shadow.blur, color });
            }
            ui.paint(pill, PaintOp::Fill { color: Ink::Rgba(fill), inset: 0.0 });
            crate::controls::switch::paint_rim(ui, pill);
        }
    }
}

/// A segment's symbol and title.
fn segment_content<M>(
    ui: &mut Ui<M>,
    icon: Option<Icon>,
    label: Option<&str>,
    icon_size: f32,
    selected: bool,
) {
    if let Some(icon) = icon {
        let n = ui.add_auto_node("icon");
        ui.style_mut(n).size = taffy::Size::from_lengths(icon_size, icon_size);
        let weight = if selected { Weight::Bold } else { Weight::Regular };
        ui.paint(n, PaintOp::Icon { icon, weight, size: icon_size, color: ColorRole::Label.into() });
    }
    if let Some(label) = label.filter(|l| !l.is_empty()) {
        let n = ui.add_auto_node("label");
        let text = ui.push_text(label);
        Builder::new(
            ui,
            n,
            Label {
                text,
                role: TextRole::Body,
                color: ColorRole::Label,
                emphasized: selected,
                align: crate::node::TextAlign::Center,
                ink: None,
            },
        );
    }
}

/// Hairlines between segments, hidden next to the selection.
fn dividers<M>(ui: &mut Ui<M>, g: &Geometry, at: f32) {
    let theme = ui.theme();
    let width = theme.theme.controls.toolbar.divider_width;
    let line = theme.text_style(TextRole::Body).leading.min(g.height - 2.0 * g.inset);
    for i in 0..g.count.saturating_sub(1) {
        let alpha = ((at - (i as f32 + 0.5)).abs() - 0.5).clamp(0.0, 1.0);
        let n = ui.add_node(&("divider", i as u32));
        let style = ui.style_mut(n);
        style.position = Position::Absolute;
        style.inset = taffy::Rect {
            left: LengthPercentageAuto::length(g.inset + (i + 1) as f32 * g.segment - 0.5 * width),
            top: LengthPercentageAuto::length(0.5 * (g.height - line)),
            right: LengthPercentageAuto::auto(),
            bottom: LengthPercentageAuto::auto(),
        };
        style.size = taffy::Size::from_lengths(width, line);
        if alpha > 0.0 {
            ui.paint(n, PaintOp::Fill { color: Ink::from(ColorRole::Separator).opacity(alpha), inset: 0.0 });
        }
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use crate::draw::Prim;
    use crate::input::{InputEvent, PointerButton};
    use crate::theme::KitTheme;
    use crate::ui::FrameInfo;

    use super::*;

    struct Run {
        ui: Ui<()>,
        value: usize,
        t: f32,
        toolbar: bool,
    }

    impl Run {
        fn new(toolbar: bool) -> Self {
            let ui = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
            let mut run = Run { ui, value: 0, t: 0.0, toolbar };
            run.frames(1);
            run
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                let (value, toolbar) = (&mut self.value, self.toolbar);
                let info = FrameInfo { viewport: [800.0, 600.0], scale: 2.0, time: self.t };
                self.ui.frame(info, |ui| {
                    let s = ui.segmented("view", value, &["Day", "Week", "Month"]);
                    if toolbar {
                        s.toolbar();
                    }
                });
                self.t += 1.0 / 120.0;
            }
        }

        fn rect(&self, path: &str) -> axion_glass::Rect {
            self.ui.rect_of(Ui::<()>::key_for(path)).unwrap_or_default()
        }

        fn pointer(&mut self, p: [f32; 2], button: Option<bool>) {
            self.ui.push_input(InputEvent::PointerMoved(p));
            if let Some(pressed) = button {
                self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
            }
            self.frames(1);
        }
    }

    #[test]
    fn segments_are_equal_and_the_selection_is_inset() {
        let mut run = Run::new(false);
        run.frames(1);
        let track = run.rect("view");
        assert_eq!(track.h, 32.0, "controls.segmented.height");
        let segs: Vec<_> = (0..3).map(|i| run.rect(&format!("view/segment-{i}"))).collect();
        assert!(segs.iter().all(|s| (s.w - segs[0].w).abs() < 1e-3));
        let pill = run.rect("view/selection");
        assert_eq!((pill.x - track.x, pill.y - track.y, pill.h), (2.0, 2.0, 28.0));
        let pills: Vec<f32> = run
            .ui
            .draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Rect { rect, radius, .. } if (rect.h - 56.0).abs() < 1e-3 => Some(*radius),
                _ => None,
            })
            .collect();
        assert!(pills.contains(&28.0), "selection is a capsule (radius 14 pt = 28 px): {pills:?}");
    }

    #[test]
    fn a_held_selection_grows_into_the_lens_and_settles_back() {
        let mut run = Run::new(false);
        run.frames(1);
        let rest = run.rect("view/selection");
        let day = run.rect("view/segment-0").center();
        run.pointer(day, Some(true));
        run.frames(60);
        let glass = &run.ui.draw_list().layer(Level::CHROME).glass.shapes;
        assert_eq!(glass.len(), 1, "a lens while held");
        assert_eq!(glass[0].variant, axion_glass::Variant::Lens);
        let lens = run.rect("view/selection-lens");
        assert!(lens.w > rest.w * 1.1 && lens.h > rest.h * 1.1, "it grows: {lens:?} from {rest:?}");
        run.pointer(day, Some(false));
        run.frames(60);
        assert_eq!(run.value, 0);
        assert!(run.ui.draw_list().layer(Level::CHROME).glass.shapes.is_empty(), "solid again");
        assert_eq!(run.rect("view/selection"), rest);
    }

    #[test]
    fn a_click_selects_and_the_selection_slides() {
        let mut run = Run::new(false);
        run.frames(1);
        let month = run.rect("view/segment-2").center();
        run.pointer(month, Some(true));
        run.pointer(month, Some(false));
        assert_eq!(run.value, 2);
        assert!(run.ui.take_changed());
        let start = run.rect("view/selection").x;
        run.frames(4);
        let moving = run.rect("view/selection").x;
        run.frames(120);
        let end = run.rect("view/selection").x;
        assert!(start < moving && moving < end, "{start} {moving} {end}");
        assert_eq!(end, run.rect("view/segment-2").x);
    }

    #[test]
    fn arrows_select_neighbours() {
        let mut run = Run::new(false);
        run.ui.push_input(InputEvent::Key { chord: "Tab".parse().expect("chord"), pressed: true });
        run.frames(1);
        for (key, want) in [("Right", 1), ("Right", 2), ("Right", 2), ("Left", 1)] {
            run.ui.push_input(InputEvent::Key { chord: key.parse().expect("chord"), pressed: true });
            run.frames(1);
            assert_eq!(run.value, want, "{key}");
        }
        assert!(run.ui.drain_unhandled_keys().all(|c| c != "Left".parse().expect("chord")));
    }

    #[test]
    fn the_selection_can_be_dragged_and_turns_to_glass_in_the_toolbar() {
        let mut run = Run::new(true);
        run.frames(1);
        let day = run.rect("view/segment-0").center();
        let year = run.rect("view/segment-2").center();
        run.pointer(day, Some(true));
        run.pointer([day[0] + 20.0, day[1]], None);
        run.pointer([year[0] - 10.0, year[1]], None);
        run.frames(20);
        let lens = run.ui.draw_list().layer(Level::FLOATING).glass.shapes.len();
        assert_eq!(lens, 1, "a glass lens while dragged");
        run.pointer([year[0] - 10.0, year[1]], Some(false));
        assert_eq!(run.value, 2);
        run.frames(60);
        assert_eq!(run.ui.draw_list().layer(Level::FLOATING).glass.shapes.len(), 0);
    }
}

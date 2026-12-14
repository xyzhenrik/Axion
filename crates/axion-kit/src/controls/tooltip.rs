//! Tooltips (spec §3.9). (WP-C5)
//!
//! ```ignore
//! ui.button("sidebar").icon(Icon::Sidebar).tooltip("Show Sidebar").on_click(Msg::ToggleSidebar);
//! ```
//!
//! `.tooltip(text)` works on every builder. Like macOS:
//! - It appears when the pointer has rested on the widget for `motion.tooltip.delay` (0.6 s);
//!   moving on to another widget with a tooltip right after one was shown switches at once
//!   (`motion.tooltip.repeat_delay`, within `motion.tooltip.warm_window`).
//! - It sits centred under the pointer's x, `controls.tooltip.offset_y` below the widget's
//!   bottom edge (so it never covers the widget it describes), flips above the widget at the
//!   window's bottom edge, stays put while the pointer moves inside the widget, and keeps
//!   inside the window.
//! - Only one tooltip exists at a time: it vanishes at once (no fade-out) when the pointer
//!   leaves, the widget is pressed, the content scrolls or another widget takes the hover.
//!   Pressing the widget hides it until the pointer leaves and comes back.
//! - It fades in (`motion.tooltip.fade`). A small capsule of regular glass (the top level, the standard rim; its text follows the glass face), 11 pt text (`controls.tooltip`),
//!   at most `max_chars` characters. Flat mode: a solid card (`radius`) with a hairline and a
//!   small shadow.

use axion_anim::MotionToken;
use taffy::{FlexDirection, LengthPercentage};

use crate::draw::Level;
use crate::key::KeyId;
use crate::node::{Corner, GlassSpec, Ink, NodeId, PaintOp, Role, Sense};
use crate::response::{Builder, Label, Widget};
use crate::theme::{ColorRole, KitTheme, TextRole};
use crate::ui::Ui;

// Slots of a widget's tooltip state.
/// 1 while the tooltip is up.
const SHOWN: usize = 0;
/// Where it is pinned (pt).
const AT_X: usize = 1;
const AT_Y: usize = 2;
/// 1 after a press while hovered: hidden until the pointer leaves.
const PRESSED: usize = 3;

/// Slot of the shared state: frame time a tooltip was last up.
const LAST_SHOWN: usize = 0;

impl<M, W: Widget<M>> Builder<'_, M, W> {
    /// Shows `text` in a tooltip when the pointer rests on the widget (see the module docs).
    pub fn tooltip(mut self, text: &str) -> Self {
        let node = self.node();
        let key = self.id();
        let ui = self.ui();
        ui.node_mut(node).sense |= Sense::HOVER;
        tooltip(ui, node, key, text);
        self
    }

    /// Marks an icon-only button that deliberately has no tooltip (a decorative preview, a
    /// button whose label sits right beside it). Every other icon-only button needs one:
    /// a test in `axion-app` reads the sources for it.
    pub fn no_tooltip(self) -> Self {
        self
    }
}

/// The text role closest to `controls.tooltip.font_size`.
fn tooltip_role(theme: &KitTheme) -> TextRole {
    let size = theme.theme.controls.tooltip.font_size;
    [TextRole::Subheadline, TextRole::Footnote, TextRole::Callout, TextRole::Body]
        .into_iter()
        .min_by(|a, b| {
            let d = |r: &TextRole| (theme.text_style(*r).size - size).abs();
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(TextRole::Subheadline)
}

fn tooltip<M>(ui: &mut Ui<M>, owner: NodeId, key: KeyId, text: &str) {
    // Screen readers: the tooltip names an icon-only widget and describes any other.
    if !text.is_empty() {
        let range = ui.push_text(text);
        ui.a11y_mut(owner).description = Some(range);
    }
    let now = ui.time();
    let timing = ui.theme().theme.motion.tooltip.clone();
    let t = ui.theme().theme.controls.tooltip.clone();
    let (hovered, pressed, since, rect) =
        ui.state(key).map_or((false, false, None, Default::default()), |s| {
            (s.is_hovered(), s.is_pressed(), s.hover_since(), s.visual_rect())
        });

    // Shared across all tooltips: when one was last up.
    let root = NodeId(0);
    let shared = ui.with_parent(root, |ui| {
        let _ = ui.animated("#tooltips", 0.0, MotionToken::TooltipFade);
        ui.parent_key().child(&"#tooltips")
    });
    if let Some(s) = ui.state_mut(shared)
        && s.is_new()
    {
        s.slots[LAST_SHOWN] = f32::NEG_INFINITY;
    }
    let last_shown = ui.state(shared).map_or(f32::NEG_INFINITY, |s| s.slots[LAST_SHOWN]);

    let own = key.child(&"#tooltip-state");
    let mut slots = ui.state(own).map_or([0.0; 4], |s| s.slots);
    // A press (or a click that came and went within one frame) hides it until the pointer
    // leaves; so does a held button anywhere.
    let clicked =
        ui.input.pending.iter().any(|(k, e)| *k == key && (e.pressed || e.clicks > 0)) || ui.input.scrolled;
    // Leaving means the pointer left the widget's box (a panel growing over it does not count).
    let inside = ui
        .pointer()
        .is_some_and(|p| p[0] >= rect.x && p[0] < rect.right() && p[1] >= rect.y && p[1] < rect.bottom());
    if !inside {
        slots[PRESSED] = 0.0;
    } else if pressed || clicked {
        slots[PRESSED] = 1.0;
    }
    let holding = ui.input.press.is_some();
    let warm = now - last_shown <= timing.warm_window;
    let delay = if warm { timing.repeat_delay } else { timing.delay };
    let wanted = hovered && slots[PRESSED] < 0.5 && !holding;
    let due = wanted && since.is_some_and(|t0| now - t0 >= delay);
    if wanted
        && !due
        && let Some(t0) = since
    {
        ui.request_wake(t0 + delay);
    }
    if due && slots[SHOWN] < 0.5 {
        let p = ui.pointer().unwrap_or([rect.center()[0], rect.bottom()]);
        slots[AT_X] = p[0];
        slots[AT_Y] = rect.bottom() + t.offset_y;
    }
    slots[SHOWN] = if due { 1.0 } else { 0.0 };
    let shown = ui.with_parent(owner, |ui| {
        ui.animated("#tooltip-state", if due { 1.0 } else { 0.0 }, MotionToken::TooltipFade)
    });
    if let Some(s) = ui.state_mut(own) {
        s.slots = slots;
        if !due {
            // Hiding is instant: two tooltips never overlap in a cross-fade.
            s.value.set(0.0);
        }
    }
    let shown = if due { shown } else { 0.0 };
    if due && let Some(s) = ui.state_mut(shared) {
        s.slots[LAST_SHOWN] = now;
    }
    if shown <= 0.0 {
        return;
    }

    // The tip: text cut to `max_chars`.
    let max = t.max_chars as usize;
    let cut: String;
    let text = if text.chars().count() > max {
        cut = text.chars().take(max.saturating_sub(1)).chain(['…']).collect();
        cut.as_str()
    } else {
        text
    };
    let role = tooltip_role(ui.theme());
    let size = ui.measure_text(text, role, false, None);
    let w = size[0] + 2.0 * t.padding_x;
    let h = size[1] + 2.0 * t.padding_y;
    let view = ui.frame_info().viewport;
    let margin = ui.theme().layout.margin;
    let mut pos = [slots[AT_X] - w / 2.0, slots[AT_Y]];
    if pos[1] + h > view[1] - margin {
        // Flip above the widget (never over it).
        pos[1] = rect.y - t.offset_y - h;
    }
    pos[0] = pos[0].min(view[0] - margin - w).max(margin);
    pos[1] = pos[1].max(margin);

    let shadow = ui.theme().theme.glass.optics.shadow_small;
    let line_width = ui.theme().theme.controls.menu.separator_width;
    let border = ui.theme().theme.border.map(crate::rgba);
    let liquid = ui.theme().liquid();
    ui.with_parent(owner, |ui| {
        let tip = ui.add_node(&"#tooltip");
        {
            let n = ui.node_mut(tip);
            n.floating = Some(pos);
            n.opacity = shown.clamp(0.0, 1.0);
            n.corner = if liquid { Corner::Capsule } else { Corner::Radius(t.radius) };
            n.role = Role::Label;
            // Its text is the widget's description already.
            n.a11y.hidden = true;
            // Glass above everything floating (a tooltip in a popover too); Flat mode draws
            // the glass's solid card.
            let mut spec = GlassSpec::new(Level::TOOLTIP.index() as u8);
            spec.flat = ColorRole::ContentBackground;
            n.glass = Some(spec);
            n.no_shine = true;
        }
        let style = ui.style_mut(tip);
        style.flex_direction = FlexDirection::Row;
        style.padding = taffy::Rect {
            left: LengthPercentage::length(t.padding_x),
            right: LengthPercentage::length(t.padding_x),
            top: LengthPercentage::length(t.padding_y),
            bottom: LengthPercentage::length(t.padding_y),
        };
        if !liquid {
            let color = Ink::Rgba([0.0, 0.0, 0.0, shadow.opacity]);
            ui.paint(tip, PaintOp::Shadow { offset_y: shadow.offset_y, blur: shadow.blur, color });
            let line = border.map_or(Ink::from(ColorRole::Separator), Ink::Rgba);
            ui.paint(tip, PaintOp::Stroke { color: line, width: line_width, inset: 0.0 });
        }
        let range = ui.push_text(text);
        ui.with_parent(tip, |ui| {
            let n = ui.add_node(&"text");
            let label = Label {
                text: range,
                role,
                color: ColorRole::Label,
                emphasized: false,
                align: Default::default(),
                ink: None,
            };
            drop(Builder::new(ui, n, label));
        });
    });
}

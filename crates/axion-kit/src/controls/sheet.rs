//! Sheets (spec §3.8). (WP-C5)
//!
//! ```ignore
//! ui.sheet("clear-data", &mut state.clear_open, |ui| {
//!     ui.label("Clear Browsing Data").text_role(TextRole::Headline);
//!     // the form …
//!     ui.row("buttons", |ui| {
//!         ui.spacer();
//!         if ui.button("cancel").label("Cancel").clicked() { state.clear_open = false; }
//!         ui.button("clear").label("Clear").default_button().on_click(Msg::Clear);
//!     });
//! });
//! ```
//!
//! - A glass card on the parent window (or the [modal panel](crate::controls::modal) it is
//!   opened in), centred, `controls.sheet.inset` below the window's top
//!   edge, so its corners (`controls.sheet.radius`) are concentric with the window's.
//! - It drops in from the top with `motion.sheet` and goes back up when closed; the window
//!   behind it dims to black at `motion.sheet_dim` and takes no clicks. Reduce Motion: it
//!   cross-fades in place.
//! - Esc closes it, and so does a press outside it on the dimmed window
//!   (`dismiss_on_outside_press`, on by default; [`Ui::sheet_with`] turns it off for a sheet
//!   that needs an answer, like an alert). That press does nothing else. Tab stays inside.
//! - Not draggable.

use axion_anim::MotionToken;
use taffy::{FlexDirection, LengthPercentageAuto};

use crate::controls::menu::Tagged;
use crate::controls::popover::{floating_level, size_or, sized, uniform};
use crate::draw::{Level, MAX_GLASS_LEVEL};
use crate::key::IntoKey;
use crate::node::{Ink, NodeId, PaintOp, Role, Sense};
use crate::ui::Ui;

impl<M> Ui<M> {
    /// A sheet whose open flag the app owns: shown while `*open` (and while it leaves); Esc
    /// sets it to false.
    pub fn sheet(&mut self, key: impl IntoKey, open: &mut bool, content: impl FnOnce(&mut Ui<M>)) {
        self.sheet_with(key, open, true, content);
    }

    /// [`Ui::sheet`] with `dismiss_on_outside_press` chosen.
    pub fn sheet_with(
        &mut self,
        key: impl IntoKey,
        open: &mut bool,
        dismiss_on_outside_press: bool,
        content: impl FnOnce(&mut Ui<M>),
    ) {
        let panel_key = self.parent_key().child(&key);
        if self.take_events(panel_key).dismissed {
            *open = false;
        }
        let moves = self.theme().motion.moves();
        // Reduce Motion: the morph token resolves to the cross-fade.
        let token = if moves { MotionToken::Sheet } else { MotionToken::MorphOpen };
        let shown = crate::controls::popover::drive(self, &key, "drop", if *open { 1.0 } else { 0.0 }, token);
        if !*open && shown <= 0.0 {
            return;
        }
        let presence = shown.clamp(0.0, 1.0);
        let level = stacked_level(self);
        let _ = dim(self, &Tagged(&key, "dim"), level, presence, *open);

        let s = self.theme().theme.controls.sheet.clone();
        let panel = self.add_node(&key);
        {
            let n = self.node_mut(panel);
            n.role = Role::Dialog;
            n.sense |= Sense::HOVER;
            n.dismissable = *open;
            n.light_dismiss = *open && dismiss_on_outside_press;
            if !moves {
                n.opacity = presence;
            }
        }
        // The window, or the modal panel it is opened in.
        let area = sheet_area(self);
        let style = self.style_mut(panel);
        style.flex_direction = FlexDirection::Column;
        style.padding = uniform(s.padding);
        style.min_size.width = LengthPercentageAuto::length(s.min_width);
        style.max_size.width = LengthPercentageAuto::length(area.w - 2.0 * s.inset);
        crate::controls::modal::sheet_surface(self, panel, level, s.radius);
        // A form in the sheet sits on the sheet's own card, not on a grouped background.
        let inset = std::mem::replace(&mut self.inset_form, false);
        self.with_parent(panel, content);
        self.inset_form = inset;

        let size = size_or(self, panel_key, [s.min_width, 0.0]);
        let x = area.x + (0.5 * (area.w - size[0])).max(s.inset);
        // Drops from above the area's top edge.
        let y = area.y + if moves { s.inset - (1.0 - shown) * (size[1] + s.inset) } else { s.inset };
        self.node_mut(panel).floating = Some([x, y]);
    }
}

/// The lowest glass level of a window sheet or alert: above everything the chrome floats
/// (the overlay sidebar, [`Level::FLOATING_TOP`]) and below the tooltips.
pub const SHEET_LEVEL: u8 = 4;

/// The glass level of a sheet or alert opened here: [`floating_level`], and above every sheet
/// or alert built before it in this frame. A confirmation opened from a sheet is built after it
/// as its sibling; on the same level its dim (one level below) would lie under the sheet's glass
/// and the two cards would share one glass pass.
///
/// Never below [`SHEET_LEVEL`]: the floating sidebar's card lies on [`Level::FLOATING`] and its
/// header buttons on [`Level::FLOATING_TOP`], and a sheet (with the dim one level below it) has
/// to cover those too, the way a macOS sheet covers the whole window.
pub(crate) fn stacked_level<M>(ui: &mut Ui<M>) -> u8 {
    let level = floating_level(ui).max(SHEET_LEVEL).max(ui.sheet_floor + 1).min(MAX_GLASS_LEVEL - 1);
    ui.sheet_floor = level;
    level
}

/// Where sheets and alerts go (pt): the modal panel being built ([`Ui::modal_panel`]), else
/// the window.
pub(crate) fn sheet_area<M>(ui: &Ui<M>) -> axion_glass::Rect {
    let view = ui.frame_info().viewport;
    ui.sheet_area.map_or(axion_glass::Rect::new(0.0, 0.0, view[0], view[1]), |(area, _)| area)
}

/// Dims the window (or the modal panel it lies in) behind a modal panel at `level` (`motion.sheet_dim` × `amount`); while
/// `blocking`, it takes the clicks meant for what is under it.
pub(crate) fn dim<M>(ui: &mut Ui<M>, key: &impl IntoKey, level: u8, amount: f32, blocking: bool) -> NodeId {
    let alpha = ui.theme().theme.motion.sheet_dim * amount;
    let area = sheet_area(ui);
    let node = ui.add_node(key);
    sized(ui.style_mut(node), area.w, area.h);
    // Inside a modal panel: its rounded corners.
    let corner = ui.sheet_area.map(|(_, radius)| crate::node::Corner::Radius(radius));
    let n = ui.node_mut(node);
    n.floating = Some([area.x, area.y]);
    if let Some(corner) = corner {
        n.corner = corner;
    }
    // Drawn over everything below the panel's level, under the panel's glass. Inside a modal
    // panel the sheet is an opaque card on the level itself (drawn after the dim, which was
    // built first), and the dim reaches over everything the panel built before it, header
    // controls included: those are below `level`.
    let layer = if ui.sheet_area.is_some() { level } else { level.saturating_sub(1).max(1) };
    ui.node_mut(node).layer = Some(Level::Glass(layer));
    if blocking {
        ui.node_mut(node).sense |= Sense::CLICK;
        // The shade only catches presses: nothing for screen readers (Esc closes the sheet).
        ui.node_mut(node).a11y.hidden = true;
    }
    ui.paint(node, PaintOp::Fill { color: Ink::Rgba([0.0, 0.0, 0.0, alpha]), inset: 0.0 });
    node
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use super::*;
    use crate::{FrameInfo, InputEvent, KitTheme, PointerButton};

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Sheet,
        SheetNoDismiss,
        Alert,
        AlertDismiss,
    }

    fn frame(ui: &mut Ui<()>, kind: Kind, open: &mut bool, time: f32) {
        let info = FrameInfo { viewport: [1200.0, 800.0], scale: 1.0, time };
        ui.frame(info, |ui| match kind {
            Kind::Sheet => ui.sheet("s", open, |ui| {
                ui.label("Sheet");
            }),
            Kind::SheetNoDismiss => ui.sheet_with("s", open, false, |ui| {
                ui.label("Sheet");
            }),
            Kind::Alert | Kind::AlertDismiss => ui.alert("s", open, |a| {
                if kind == Kind::AlertDismiss {
                    a.dismiss_on_outside_press();
                }
                a.title("Title");
                a.button("OK");
            }),
        });
    }

    fn click(ui: &mut Ui<()>, at: [f32; 2]) {
        ui.push_input(InputEvent::PointerMoved(at));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
    }

    /// After a press on the dim and one on the card: whether it is still open.
    fn survives(kind: Kind) -> (bool, bool) {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.set_strict(false);
        let mut open = true;
        for t in 0..3 {
            frame(&mut ui, kind, &mut open, t as f32);
        }
        let card = ui.rect_of(Ui::<()>::key_for("s")).expect("laid out");
        click(&mut ui, [card.x + card.w / 2.0, card.y + card.h / 2.0]);
        frame(&mut ui, kind, &mut open, 3.0);
        let inside = open;
        click(&mut ui, [5.0, 790.0]);
        frame(&mut ui, kind, &mut open, 4.0);
        frame(&mut ui, kind, &mut open, 5.0);
        (inside, open)
    }

    #[test]
    fn a_sheet_closes_on_a_press_outside_not_inside() {
        assert_eq!(survives(Kind::Sheet), (true, false));
    }

    #[test]
    fn a_sheet_can_opt_out_of_outside_dismissal() {
        assert_eq!(survives(Kind::SheetNoDismiss), (true, true));
    }

    #[test]
    fn an_alert_ignores_a_press_outside_unless_it_asks() {
        assert_eq!(survives(Kind::Alert), (true, true));
        assert_eq!(survives(Kind::AlertDismiss), (true, false));
    }

    /// A confirmation built after a sheet as its sibling (the History sheet's "Delete N
    /// entries?") lies on a glass level above the sheet's, so the sheet keeps its glass pass.
    #[test]
    fn an_alert_after_a_sheet_goes_above_it() {
        for liquid in [true, false] {
            let mut config = Config::default();
            if !liquid {
                config.glass.style = axion_config::GlassStyle::Flat;
            }
            let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&config, Scheme::Dark));
            ui.set_strict(false);
            for t in 0..4 {
                ui.frame(FrameInfo { viewport: [1200.0, 800.0], scale: 1.0, time: t as f32 }, |ui| {
                    let mut open = true;
                    ui.sheet("history", &mut open, |ui| {
                        ui.label("History");
                    });
                    let mut ask = true;
                    ui.alert("confirm", &mut ask, |a| {
                        a.title("Delete?");
                        a.button("Delete");
                    });
                });
            }
            let list = ui.draw_list();
            let sheet = ui.rect_of(Ui::<()>::key_for("history")).expect("sheet laid out");
            let alert = ui.rect_of(Ui::<()>::key_for("confirm")).expect("alert laid out");
            // Each card owns a level of its own: the sheet's is below the alert's.
            if liquid {
                let on = |l: usize, r: axion_glass::Rect| {
                    list.layers()[l].glass.shapes.iter().any(|g| g.rect.contains(&r))
                };
                let l = SHEET_LEVEL as usize;
                assert!(on(l, sheet) && !on(l + 1, sheet), "sheet on its level");
                assert!(on(l + 1, alert), "alert one level above");
            } else {
                let _ = (sheet, alert);
                assert!(!list.layers()[SHEET_LEVEL as usize].prims.is_empty(), "flat sheet");
                assert!(!list.layers()[SHEET_LEVEL as usize + 1].prims.is_empty(), "flat alert");
            }
        }
    }

    /// The overlay sidebar floats on `FLOATING` (card) and `FLOATING_TOP` (header buttons): a
    /// sheet and its dim lie above both, so the scrim covers the sidebar too.
    #[test]
    fn a_sheet_and_its_dim_cover_the_floating_sidebar() {
        use crate::draw::Prim;
        assert!(SHEET_LEVEL > Level::FLOATING_TOP.index() as u8);
        assert!(SHEET_LEVEL < Level::TOOLTIP.index() as u8);
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Dark));
        ui.set_strict(false);
        for t in 0..4 {
            ui.frame(FrameInfo { viewport: [990.0, 650.0], scale: 1.0, time: t as f32 }, |ui| {
                // Like the sidebar: a card on FLOATING, built before the sheet.
                ui.element("card").at([10.0, 10.0]).width(280.0).height(630.0).layer(Level::FLOATING);
                let mut open = true;
                ui.sheet("s", &mut open, |ui| {
                    ui.label("Sheet");
                });
            });
        }
        let list = ui.draw_list();
        let dim_level = (0..crate::draw::LAYER_COUNT).find(|&l| {
            list.layers()[l].prims.iter().any(|p| {
                matches!(p, Prim::Rect { rect, color, .. } if color[0] == 0.0 && color[3] > 0.0 && rect.w >= 989.0)
            })
        });
        let dim_level = dim_level.expect("a window-wide dim");
        // Not below the sidebar's header buttons (`FLOATING_TOP`): built after them, it draws over.
        assert!(dim_level >= Level::FLOATING_TOP.index(), "the dim is below the sidebar: {dim_level}");
    }

    /// Centred in the window at any size: inside it, never offset by a sidebar.
    #[test]
    fn a_sheet_is_centred_in_the_window_and_inside_it() {
        for viewport in [[990.0, 650.0], [640.0, 480.0], [400.0, 300.0]] {
            let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
            ui.set_strict(false);
            for t in 0..4 {
                ui.frame(FrameInfo { viewport, scale: 1.0, time: t as f32 }, |ui| {
                    let mut open = true;
                    ui.sheet("s", &mut open, |ui| {
                        ui.label("Sheet");
                    });
                });
            }
            let r = ui.rect_of(Ui::<()>::key_for("s")).expect("laid out");
            assert!(r.x >= 0.0 && r.x + r.w <= viewport[0] + 0.5, "{viewport:?} {r:?}");
            assert!(r.y >= 0.0 && r.y + r.h <= viewport[1] + 0.5, "{viewport:?} {r:?}");
            let centre = r.x + 0.5 * r.w;
            assert!((centre - 0.5 * viewport[0]).abs() <= 1.0, "{viewport:?} centre {centre}");
        }
    }
}

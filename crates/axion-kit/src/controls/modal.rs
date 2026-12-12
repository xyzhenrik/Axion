//! Modal panels: a large card centred in the window with the window dimmed behind it, like a
//! macOS app's big modal panel (Axion's Settings).
//!
//! ```ignore
//! let frame = Rect::new(x, y, w, h);              // the app sizes and centres it
//! ui.modal_panel("settings-panel", &mut state.settings_open, frame, 26.0, |ui| {
//!     ui.split_view("settings", |ui| sidebar(ui, s)).trailing(|ui| pane(ui, s)).grow(1.0);
//! });
//! ```
//!
//! - An opaque card (the sidebar background, the large shadow and a hairline rim) in the
//!   chrome's layer, in Liquid and Flat mode alike: it hosts a whole screen, whose own glass
//!   (toolbar buttons) goes one level up ([`crate::Level::FLOATING`]) so it sees the card.
//!   Its content is clipped to its rounded corners.
//! - The window behind it dims like behind a sheet and takes no clicks. Esc closes it (after
//!   any sheet or menu inside it), and so does a press on the dim (`dismiss_on_outside_press`,
//!   on by default: [`Ui::modal_panel_with`] turns it off); that press does nothing else.
//!   Tab stays inside.
//! - Sheets and alerts opened inside it drop from its top edge (are centred in it) and dim only
//!   the panel; they are opaque cards there, also in Liquid mode.
//! - It appears and leaves like a popover (a quick fade and a tiny scale, about its centre);
//!   the dim fades.
//! - Not draggable.

use taffy::{Dimension, FlexDirection};

use crate::controls::menu::Tagged;
use crate::controls::sheet::dim;
use crate::draw::Level;
use crate::key::IntoKey;
use crate::node::{Corner, Ink, PaintOp, Role, Sense};
use crate::theme::ColorRole;
use crate::transition::Transition;
use crate::ui::Ui;
use axion_glass::Rect;

/// An opaque card's shadow and fill (`fill`) on `node`; the rim's colour comes back.
fn card<M>(ui: &mut Ui<M>, node: crate::node::NodeId, fill: ColorRole) -> Ink {
    let theme = &ui.theme().theme;
    let shadow = theme.glass.optics.shadow_large;
    let rim = theme.border.map(crate::rgba).map_or(Ink::from(ColorRole::Separator), Ink::Rgba);
    let color = Ink::Rgba([0.0, 0.0, 0.0, shadow.opacity]);
    ui.paint(node, PaintOp::Shadow { offset_y: shadow.offset_y, blur: shadow.blur, color });
    ui.paint(node, PaintOp::Fill { color: fill.into(), inset: 0.0 });
    rim
}

/// The surface of a sheet or alert: glass at `level`, or inside a modal panel an opaque card
/// as Flat mode draws it (the panel's own glass buttons lie at that level too, and glass of
/// one level does not cover glass of the same level).
pub(crate) fn sheet_surface<M>(ui: &mut Ui<M>, node: crate::node::NodeId, level: u8, radius: f32) {
    if ui.sheet_area.is_none() {
        crate::controls::popover::floating_surface(ui, node, level, radius);
        return;
    }
    ui.node_mut(node).corner = Corner::Radius(radius);
    ui.node_mut(node).layer = Some(Level::Glass(level));
    let rim = card(ui, node, ColorRole::ContentBackground);
    let width = ui.theme().theme.controls.menu.separator_width;
    ui.paint(node, PaintOp::Stroke { color: rim, width, inset: 0.0 });
}

impl<M> Ui<M> {
    /// A modal panel at `frame` (pt) whose open flag the app owns: built while `*open`; Esc
    /// sets it to false. See [`crate::controls::modal`].
    pub fn modal_panel(
        &mut self,
        key: impl IntoKey,
        open: &mut bool,
        frame: Rect,
        radius: f32,
        content: impl FnOnce(&mut Ui<M>),
    ) {
        self.modal_panel_with(key, open, frame, radius, true, content);
    }

    /// [`Ui::modal_panel`] with `dismiss_on_outside_press` chosen: whether a press outside the
    /// card (on the dimmed window) closes it like Esc. Returns whether such a press closed it
    /// just now (an app may end an edit on Esc but just drop it then).
    pub fn modal_panel_with(
        &mut self,
        key: impl IntoKey,
        open: &mut bool,
        frame: Rect,
        radius: f32,
        dismiss_on_outside_press: bool,
        content: impl FnOnce(&mut Ui<M>),
    ) -> bool {
        if !*open {
            return false;
        }
        let panel_key = self.parent_key().child(&key);
        let events = self.take_events(panel_key);
        if events.dismissed {
            *open = false;
            return events.dismissed_by_press;
        }
        let shade = dim(self, &Tagged(&key, "dim"), Level::CHROME.index() as u8, 1.0, true);
        self.set_transition(shade, Transition::Fade);

        let panel = self.add_node(&key);
        // It pops in like a popover (a quick fade, a tiny scale), about its centre.
        let origin = [frame.x + 0.5 * frame.w, frame.y + 0.5 * frame.h];
        self.set_transition(panel, Transition::Pop { origin });
        {
            let n = self.node_mut(panel);
            n.role = Role::Dialog;
            n.sense |= Sense::HOVER;
            n.dismissable = true;
            n.light_dismiss = dismiss_on_outside_press;
            n.clip = true;
            n.corner = Corner::Radius(radius);
            n.layer = Some(Level::CHROME);
            n.floating = Some([frame.x, frame.y]);
        }
        let style = self.style_mut(panel);
        style.flex_direction = FlexDirection::Column;
        style.size = taffy::Size { width: Dimension::length(frame.w), height: Dimension::length(frame.h) };
        // The sidebar's colour: where the content's own backgrounds leave a gap (a sidebar's
        // clip rounded like the panel's corner), it continues the sidebar.
        let rim = card(self, panel, ColorRole::SidebarBackground);
        let rim_width = self.theme().theme.controls.menu.separator_width;

        let outer = self.sheet_area.replace((frame, radius));
        self.with_parent(panel, |ui| {
            content(ui);
            // The rim goes over the content's own backgrounds.
            let n = ui.add_node(&"rim");
            ui.node_mut(n).corner = Corner::Radius(radius);
            let style = ui.style_mut(n);
            style.position = taffy::Position::Absolute;
            style.size = taffy::Size { width: Dimension::percent(1.0), height: Dimension::percent(1.0) };
            ui.paint(n, PaintOp::Stroke { color: rim, width: rim_width, inset: 0.0 });
        });
        self.sheet_area = outer;
        false
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Chord, Config, Key, Scheme};

    use super::*;
    use crate::{FrameInfo, InputEvent, KitTheme, PointerButton};

    fn frame(ui: &mut Ui<()>, open: &mut bool, sheet: &mut bool, time: f32) {
        let info = FrameInfo { viewport: [1200.0, 800.0], scale: 1.0, time };
        ui.frame(info, |ui| {
            ui.modal_panel("panel", open, Rect::new(100.0, 50.0, 1000.0, 700.0), 26.0, |ui| {
                ui.sheet("inner", sheet, |ui| {
                    ui.label("Sheet");
                });
            });
        });
    }

    #[test]
    fn esc_closes_the_inner_sheet_first_and_a_click_outside_the_panel_closes_it() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.set_strict(false);
        let (mut open, mut sheet) = (true, true);
        frame(&mut ui, &mut open, &mut sheet, 0.0);
        frame(&mut ui, &mut open, &mut sheet, 1.0);
        let panel = ui.rect_of(Ui::<()>::key_for("panel")).expect("laid out");
        assert_eq!((panel.x, panel.y, panel.w, panel.h), (100.0, 50.0, 1000.0, 700.0));
        // The sheet lies inside the panel.
        let inner = ui.rect_of(Ui::<()>::key_for("panel/inner")).expect("sheet");
        assert!(inner.y >= panel.y && inner.x > panel.x, "{inner:?}");

        // A click inside the panel (outside the sheet) closes only the sheet; one on the dim
        // closes the panel after it.
        click(&mut ui, [150.0, 100.0]);
        frame(&mut ui, &mut open, &mut sheet, 2.0);
        assert!(open && !sheet, "the sheet's own dim is inside the panel");
        sheet = true;
        frame(&mut ui, &mut open, &mut sheet, 2.5);

        let esc = Chord { modifiers: Default::default(), key: Key::Named("Escape".into()) };
        for expected in [(true, false), (false, false)] {
            ui.push_input(InputEvent::Key { chord: esc.clone(), pressed: true });
            ui.push_input(InputEvent::Key { chord: esc.clone(), pressed: false });
            frame(&mut ui, &mut open, &mut sheet, 3.0);
            frame(&mut ui, &mut open, &mut sheet, 4.0);
            assert_eq!((open, sheet), expected);
        }
    }

    fn click(ui: &mut Ui<()>, at: [f32; 2]) {
        ui.push_input(InputEvent::PointerMoved(at));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
    }

    fn only_panel(ui: &mut Ui<()>, open: &mut bool, dismiss: bool, time: f32) {
        let info = FrameInfo { viewport: [1200.0, 800.0], scale: 1.0, time };
        ui.frame(info, |ui| {
            ui.modal_panel_with("panel", open, Rect::new(100.0, 50.0, 1000.0, 700.0), 26.0, dismiss, |ui| {
                ui.label("Panel");
            });
        });
    }

    #[test]
    fn a_press_outside_closes_the_panel_and_one_inside_does_not() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.set_strict(false);
        let mut open = true;
        only_panel(&mut ui, &mut open, true, 0.0);
        only_panel(&mut ui, &mut open, true, 1.0);
        click(&mut ui, [600.0, 400.0]);
        only_panel(&mut ui, &mut open, true, 2.0);
        assert!(open, "inside");
        click(&mut ui, [20.0, 20.0]);
        only_panel(&mut ui, &mut open, true, 3.0);
        assert!(!open, "outside");
    }

    /// While the panel leaves, what it holds stays clipped to its rounded card: no square
    /// backgrounds at its corners in the middle of the animation.
    #[test]
    fn a_leaving_panel_keeps_its_content_in_its_rounded_shape() {
        use crate::draw::Prim;
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.set_strict(false);
        let build = |ui: &mut Ui<()>, open: &mut bool, time: f32| {
            let info = FrameInfo { viewport: [1200.0, 800.0], scale: 1.0, time };
            ui.frame(info, |ui| {
                ui.modal_panel("panel", open, Rect::new(100.0, 50.0, 1000.0, 700.0), 26.0, |ui| {
                    ui.element("side").width(300.0).fill_height().fill(ColorRole::SidebarBackground);
                });
            });
        };
        let mut open = true;
        build(&mut ui, &mut open, 0.0);
        build(&mut ui, &mut open, 2.0);
        open = false;
        build(&mut ui, &mut open, 2.01);
        build(&mut ui, &mut open, 2.06);
        for layer in ui.draw_list().layers() {
            let mut depth = 0i32;
            for prim in &layer.prims {
                match prim {
                    Prim::PushClip { radius, .. } => {
                        assert!(*radius > 0.0, "the card's clip is rounded");
                        depth += 1;
                    }
                    Prim::PopClip => depth -= 1,
                    // The side's square fill (the dim, the card's own fill and its shadow are
                    // rounded or cover the window).
                    Prim::Rect { radius, rect, .. } if *radius == 0.0 && rect.w < 1100.0 => {
                        assert!(depth > 0, "a square fill outside the card's clip: {rect:?}");
                    }
                    _ => {}
                }
                assert!(depth >= 0, "clips stay balanced");
            }
            assert_eq!(depth, 0, "clips stay balanced");
        }
    }

    /// Levels inside a modal panel: content < header controls < sheets < popups < tooltips,
    /// whatever the build order (a sheet built before the header still covers it).
    #[test]
    fn sheets_and_popups_lie_above_the_panels_header_controls() {
        use crate::draw::Prim;
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.set_strict(false);
        let build = |ui: &mut Ui<()>, time: f32| {
            let info = FrameInfo { viewport: [1200.0, 800.0], scale: 1.0, time };
            ui.frame(info, |ui| {
                ui.modal_panel("panel", &mut true, Rect::new(100.0, 50.0, 1000.0, 700.0), 26.0, |ui| {
                    // The content (with a sheet) first, the header over it.
                    ui.column("content", |ui| {
                        ui.sheet("sheet", &mut true, |ui| {
                            ui.label("Sheet");
                        });
                    })
                    .grow(1.0);
                    ui.button("back").icon(axion_icons::Icon::ChevronLeft).glass(Level::FLOATING_TOP);
                });
            });
        };
        build(&mut ui, 0.0);
        build(&mut ui, 1.0);
        build(&mut ui, 2.0);
        let back = ui.rect_of(Ui::<()>::key_for("panel/back")).expect("button");
        let list = ui.draw_list();
        let sheet = Level::Glass(4);
        assert!(
            list.layer(sheet).prims.iter().any(|p| matches!(p, Prim::Rect { color, rect, .. }
                if color[3] > 0.0 && rect.w >= 1000.0 * list.scale - 1.0)),
            "the sheet's dim covers the panel above the header's level"
        );
        assert!(
            Level::FLOATING_TOP.index() < sheet.index() && sheet.index() < Level::TOOLTIP.index(),
            "header controls < sheets < tooltips"
        );
        ui.push_input(InputEvent::PointerMoved(back.center()));
        build(&mut ui, 3.0);
        build(&mut ui, 3.5);
        assert!(
            !ui.state(Ui::<()>::key_for("panel/back")).is_some_and(|s| s.is_hovered()),
            "the header's button is inert under the sheet"
        );
    }

    #[test]
    fn a_panel_without_dismiss_on_outside_press_stays() {
        let mut ui: Ui<()> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        ui.set_strict(false);
        let mut open = true;
        only_panel(&mut ui, &mut open, false, 0.0);
        only_panel(&mut ui, &mut open, false, 1.0);
        click(&mut ui, [20.0, 20.0]);
        only_panel(&mut ui, &mut open, false, 2.0);
        assert!(open);
    }

    #[test]
    fn a_screen_with_its_own_messages_is_hosted() {
        let mut ui: Ui<&str> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let info = FrameInfo { viewport: [400.0, 300.0], scale: 1.0, time: 0.0 };
        ui.frame(info, |ui| {
            ui.send("outer");
            let (built, inner) = ui.with_own_messages(|ui: &mut Ui<u8>| {
                ui.send(7);
                ui.label("inner");
                true
            });
            assert!(built);
            assert_eq!(inner, [7]);
        });
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), ["outer"]);
        assert!(!ui.key_paths().is_empty(), "the inner build's widgets stay");
    }
}

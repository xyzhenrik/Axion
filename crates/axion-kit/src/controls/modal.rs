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
//! - An opaque card (the content background, the large shadow and a hairline rim) in the
//!   chrome's layer, in Liquid and Flat mode alike: it hosts a whole screen, whose own glass
//!   (toolbar buttons) goes one level up ([`crate::Level::FLOATING`]) so it sees the card.
//!   Its content is clipped to its rounded corners.
//! - The window behind it dims like behind a sheet and takes no clicks; a click on the dim
//!   does nothing. Esc closes it (after any sheet or menu inside it). Tab stays inside.
//! - Sheets and alerts opened inside it drop from its top edge and dim only the panel.
//! - It appears and leaves like a popover without a glass anchor (a short fade).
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

/// How a modal panel appears: as a popover with a plain anchor does.
const APPEARANCE: Transition = Transition::Fade;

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
        if !*open {
            return;
        }
        let panel_key = self.parent_key().child(&key);
        if self.take_events(panel_key).dismissed {
            *open = false;
            return;
        }
        let shade = dim(self, &Tagged(&key, "dim"), Level::CHROME.index() as u8, 1.0, true);
        self.set_transition(shade, APPEARANCE);

        let panel = self.add_node(&key);
        self.set_transition(panel, APPEARANCE);
        {
            let n = self.node_mut(panel);
            n.role = Role::Dialog;
            n.sense |= Sense::HOVER;
            n.dismissable = true;
            n.clip = true;
            n.corner = Corner::Radius(radius);
            n.layer = Some(Level::CHROME);
            n.floating = Some([frame.x, frame.y]);
        }
        let style = self.style_mut(panel);
        style.flex_direction = FlexDirection::Column;
        style.size = taffy::Size { width: Dimension::length(frame.w), height: Dimension::length(frame.h) };
        let theme = &self.theme().theme;
        let shadow = theme.glass.optics.shadow_large;
        let rim = theme.border.map(crate::rgba).map_or(Ink::from(ColorRole::Separator), Ink::Rgba);
        let rim_width = theme.controls.menu.separator_width;
        let color = Ink::Rgba([0.0, 0.0, 0.0, shadow.opacity]);
        self.paint(panel, PaintOp::Shadow { offset_y: shadow.offset_y, blur: shadow.blur, color });
        self.paint(panel, PaintOp::Fill { color: ColorRole::ContentBackground.into(), inset: 0.0 });

        let outer = self.sheet_area.replace(frame);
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
    fn esc_closes_the_inner_sheet_first_and_a_click_outside_nothing() {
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

        // A click on the dim does nothing.
        ui.push_input(InputEvent::PointerMoved([20.0, 20.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        frame(&mut ui, &mut open, &mut sheet, 2.0);
        assert!(open && sheet);

        let esc = Chord { modifiers: Default::default(), key: Key::Named("Escape".into()) };
        for expected in [(true, false), (false, false)] {
            ui.push_input(InputEvent::Key { chord: esc.clone(), pressed: true });
            ui.push_input(InputEvent::Key { chord: esc.clone(), pressed: false });
            frame(&mut ui, &mut open, &mut sheet, 3.0);
            frame(&mut ui, &mut open, &mut sheet, 4.0);
            assert_eq!((open, sheet), expected);
        }
    }

    #[test]
    fn a_screen_with_its_own_messages_is_hosted() {
        #[derive(Debug, PartialEq)]
        enum Outer {
            Inner(u8),
        }
        let mut ui: Ui<Outer> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let info = FrameInfo { viewport: [400.0, 300.0], scale: 1.0, time: 0.0 };
        ui.frame(info, |ui| {
            let wrote = ui.map_messages(Outer::Inner, |ui: &mut Ui<u8>| {
                ui.send(7);
                ui.label("inner");
                true
            });
            assert!(wrote);
        });
        assert_eq!(ui.drain_messages().collect::<Vec<_>>(), [Outer::Inner(7)]);
        assert!(!ui.key_paths().is_empty(), "the inner build's widgets stay");
    }
}

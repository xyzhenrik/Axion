//! Alerts (spec §3.8). (WP-C5)
//!
//! ```ignore
//! ui.alert("quit", &mut state.quit_open, |a| {
//!     a.icon(Icon::Warning);
//!     a.title("Quit Axion?");
//!     a.message("You have 3 windows with 12 tabs open.");
//!     a.button("Quit").on_click(Msg::Quit);          // the first button: accent, Return
//!     a.button("Cancel").cancel();                   // grey, Esc
//! });
//! ```
//!
//! - A narrow glass card in the middle of the window (`controls.alert`: 260 wide, radius 20),
//!   with an optional icon at the top left, a bold title and a message, and full-width buttons
//!   stacked below: the first is the primary one (accent, on top; `.destructive()` makes it
//!   red), the others are grey.
//! - Return chooses the primary button, Esc the `.cancel()` one (or just closes). Choosing any
//!   button closes the alert. Tab stays inside it; a click outside does nothing, unless the
//!   alert asks for [`Alert::dismiss_on_outside_press`] (a form in an alert card).
//! - The window behind it dims like behind a sheet. It enters and leaves with a small scale and
//!   fade (`motion.morph_open` / `morph_close`); Reduce Motion: a cross-fade.

use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto};

use crate::controls::common::{interaction, prominent_color, shine};
use crate::controls::menu::Tagged;
use crate::controls::popover::size_or;
use crate::controls::sheet::{dim, sheet_area, stacked_level};
use crate::key::IntoKey;
use crate::node::{Corner, NodeId, PaintOp, Role, Sense, Shine, TextAlign};
use crate::response::{Builder, Label, Response, Widget};
use crate::theme::{ColorRole, TextRole};
use crate::transition::Transition;
use crate::ui::Ui;

/// The content of an open alert (see the module docs).
pub struct Alert<'u, M> {
    ui: &'u mut Ui<M>,
    /// The card.
    panel: NodeId,
    /// The text column (icon, title, message).
    text: NodeId,
    /// The button column.
    buttons: NodeId,
    count: u32,
    /// Something chose a button: the alert closes.
    close: bool,
    /// Esc / Return arrived this frame.
    escape: bool,
    enter: bool,
}

/// A button of an alert (built with [`Alert::button`]).
pub struct AlertButton<'a> {
    text: (u32, u32),
    primary: bool,
    destructive: bool,
    cancel: bool,
    close: &'a mut bool,
    escape: bool,
    enter: bool,
}

impl<M> Ui<M> {
    /// An alert whose open flag the app owns: built while `*open`; choosing a button or Esc sets
    /// it to false.
    pub fn alert(&mut self, key: impl IntoKey, open: &mut bool, content: impl FnOnce(&mut Alert<'_, M>)) {
        if !*open {
            return;
        }
        let panel_key = self.parent_key().child(&key);
        let escape = self.take_events(panel_key).dismissed;
        let enter = take_return(self);
        let level = stacked_level(self);
        let a = self.theme().theme.controls.alert.clone();
        // The window, or the modal panel it is opened in.
        let area = sheet_area(self);

        let shade = dim(self, &Tagged(&key, "dim"), level, 1.0, true);
        self.set_transition(shade, Transition::Fade);

        let panel = self.add_node(&key);
        self.set_transition(panel, Transition::Scale);
        {
            let n = self.node_mut(panel);
            n.role = Role::Dialog;
            n.sense |= Sense::HOVER;
            n.dismissable = true;
        }
        let style = self.style_mut(panel);
        style.flex_direction = FlexDirection::Column;
        style.size.width = Dimension::length(a.width);
        let p = LengthPercentage::length(a.button_inset);
        style.padding = taffy::Rect { left: p, right: p, top: p, bottom: p };
        style.gap = taffy::Size { width: p, height: LengthPercentage::length(a.content_gap) };
        crate::controls::modal::sheet_surface(self, panel, level, a.radius);

        let (text, buttons) = self.with_parent(panel, |ui| {
            let text = ui.add_node(&"text");
            let inner = a.text_inset - a.button_inset;
            let style = ui.style_mut(text);
            style.flex_direction = FlexDirection::Column;
            style.align_items = AlignItems::FLEX_START;
            style.padding = taffy::Rect {
                left: LengthPercentage::length(inner),
                right: LengthPercentage::length(inner),
                top: LengthPercentage::length(inner),
                bottom: LengthPercentage::length(0.0),
            };
            style.gap = taffy::Size {
                width: LengthPercentage::length(0.0),
                height: LengthPercentage::length(a.text_gap),
            };
            let buttons = ui.add_node(&"buttons");
            let style = ui.style_mut(buttons);
            style.flex_direction = FlexDirection::Column;
            let g = LengthPercentage::length(a.button_gap);
            style.gap = taffy::Size { width: g, height: g };
            (text, buttons)
        });
        let mut alert = Alert { ui: self, panel, text, buttons, count: 0, close: false, escape, enter };
        content(&mut alert);
        let close = alert.close || escape;

        let size = size_or(self, panel_key, [a.width, 0.0]);
        let x = area.x + 0.5 * (area.w - size[0]);
        let y = area.y + (0.5 * (area.h - size[1])).max(0.0);
        self.node_mut(panel).floating = Some([x, y]);
        if close {
            *open = false;
        }
    }
}

/// Takes an unmodified Return from the keys no widget used.
fn take_return<M>(ui: &mut Ui<M>) -> bool {
    let i = ui.input.unhandled.iter().position(|c| {
        let m = c.modifiers;
        !(m.ctrl || m.shift || m.alt || m.logo)
            && matches!(&c.key, axion_config::Key::Named(n) if n == "Enter")
    });
    if let Some(i) = i {
        ui.input.unhandled.remove(i);
    }
    i.is_some()
}

impl<'u, M> Alert<'u, M> {
    /// The `Ui` (custom content goes into the text column: an accessory view).
    pub fn ui(&mut self) -> &mut Ui<M> {
        self.ui
    }

    /// Custom content in the text column, below what is there so far (an accessory view: text
    /// fields, a check box). It is `controls.alert.width - 2 × text_inset` wide.
    pub fn accessory(&mut self, content: impl FnOnce(&mut Ui<M>)) {
        self.ui.with_parent(self.text, content);
    }

    /// The symbol at the top left (`controls.alert.icon_size`).
    pub fn icon(&mut self, icon: Icon) {
        self.icon_colored(icon, ColorRole::Label);
    }

    /// The symbol at the top left in `color` (a warning's red).
    pub fn icon_colored(&mut self, icon: Icon, color: ColorRole) {
        let a = self.ui.theme().theme.controls.alert.clone();
        self.ui.with_parent(self.text, |ui| {
            let n = ui.add_node(&"icon");
            let style = ui.style_mut(n);
            style.size = taffy::Size::from_lengths(a.icon_size, a.icon_size);
            style.flex_shrink = 0.0;
            style.margin.bottom = LengthPercentageAuto::length(a.icon_gap - a.text_gap);
            ui.node_mut(n).role = Role::Image;
            let color = color.into();
            ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size: a.icon_size, color });
        });
    }

    /// Closes the alert like Esc when a press lands outside the card, on the dimmed window.
    /// Off by default: an alert asks something that needs an answer.
    pub fn dismiss_on_outside_press(&mut self) {
        self.ui.node_mut(self.panel).light_dismiss = true;
    }

    /// The bold title.
    pub fn title(&mut self, text: &str) {
        self.text_line("title", text, TextRole::Headline, true);
    }

    /// The message under the title.
    pub fn message(&mut self, text: &str) {
        self.text_line("message", text, TextRole::Subheadline, false);
    }

    fn text_line(&mut self, key: &'static str, text: &str, role: TextRole, emphasized: bool) {
        let a = self.ui.theme().theme.controls.alert.clone();
        let width = a.width - 2.0 * a.text_inset;
        self.ui.with_parent(self.text, |ui| {
            let n = ui.add_node(&key);
            ui.style_mut(n).max_size.width = LengthPercentageAuto::length(width);
            let range = ui.push_text(text);
            let color = ColorRole::Label;
            let widget = Label { text: range, role, color, emphasized, align: TextAlign::Start, ink: None };
            drop(Builder::new(ui, n, widget));
        });
    }

    /// A button: the first one is the primary (accent) button. `.cancel()` makes it the Esc
    /// button, `.destructive()` red; `.on_click(msg)` or `.clicked()` as usual.
    pub fn button(&mut self, text: &str) -> Builder<'_, M, AlertButton<'_>> {
        let index = self.count;
        self.count += 1;
        let range = self.ui.push_text(text);
        let node = self.ui.with_parent(self.buttons, |ui| ui.add_node(&("button", index)));
        Builder::new(
            self.ui,
            node,
            AlertButton {
                text: range,
                primary: index == 0,
                destructive: false,
                cancel: false,
                close: &mut self.close,
                escape: self.escape,
                enter: self.enter && index == 0,
            },
        )
    }
}

impl<M> Builder<'_, M, AlertButton<'_>> {
    /// Esc chooses this button.
    pub fn cancel(mut self) -> Self {
        self.widget_mut().cancel = true;
        self
    }

    /// Red: the primary button is filled red, the others get red text.
    pub fn destructive(mut self) -> Self {
        self.widget_mut().destructive = true;
        self
    }
}

impl<M> Widget<M> for AlertButton<'_> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let a = ui.theme().theme.controls.alert.clone();
        if response.enabled && ((self.cancel && self.escape) || self.enter) {
            response.events.clicks = response.events.clicks.saturating_add(1);
            response.events.activated = true;
        }
        if response.clicked() {
            *self.close = true;
        }
        {
            let n = ui.node_mut(node);
            n.sense |= Sense::CLICK | Sense::FOCUS;
            n.role = Role::Button;
            n.corner = Corner::Capsule;
        }
        let style = ui.style_mut(node);
        style.size.height = Dimension::length(a.button_height);
        style.flex_shrink = 0.0;
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.justify_content = JustifyContent::CENTER;
        let state = interaction(ui, node);
        let accent = if self.destructive { ColorRole::Destructive } else { ColorRole::Accent };
        let ink = if self.primary {
            let color = prominent_color(ui, accent, state);
            ui.paint(node, PaintOp::Fill { color, inset: 0.0 });
            ColorRole::OnAccent
        } else {
            ui.paint(node, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });
            shine(ui, node, Shine::Own);
            if self.destructive { ColorRole::Destructive } else { ColorRole::Label }
        };
        let text = self.text;
        ui.with_parent(node, |ui| {
            let n = ui.add_node(&"label");
            let widget = Label {
                text,
                role: TextRole::Body,
                color: ink,
                emphasized: false,
                align: TextAlign::Center,
                ink: None,
            };
            drop(Builder::new(ui, n, widget));
        });
    }
}

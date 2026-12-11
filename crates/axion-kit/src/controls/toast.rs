//! The toast: an in-window glass banner, **only the fallback** for when no notification server
//! answers (plan §7.1: async events go to system notifications, micro confirmations stay
//! inline). (WP-C5)
//!
//! ```ignore
//! // `state.toast: Option<ToastMessage<Msg>>`, set when a notification could not be sent.
//! ui.toast("toast", &mut state.toast);
//! state.toast = Some(ToastMessage::new("Download finished").icon(Icon::DownloadCircle)
//!     .action("Show", Msg::ShowDownloads));
//! ```
//!
//! - A glass capsule at the bottom centre (`controls.toast`); it scales and fades in and out.
//! - It goes away after `controls.toast.duration` seconds (the pointer resting on it pauses the
//!   clock), or when its action is clicked; then the binding is set to `None`.

use axion_icons::{Icon, Weight};
use taffy::{AlignItems, FlexDirection, LengthPercentage};

use crate::controls::common::interaction;
use crate::controls::popover::{floating_level, surface};
use crate::key::IntoKey;
use crate::node::{Corner, PaintOp, Role, Sense, TextAlign};
use crate::response::{Builder, Label};
use crate::theme::{ColorRole, TextRole};
use crate::transition::Transition;
use crate::ui::Ui;

/// What a toast says.
#[derive(Clone, Debug, PartialEq)]
pub struct ToastMessage<M> {
    pub text: String,
    pub icon: Option<Icon>,
    /// A text button at the end and the message it sends.
    pub action: Option<(String, M)>,
}

impl<M> ToastMessage<M> {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), icon: None, action: None }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn action(mut self, label: impl Into<String>, msg: M) -> Self {
        self.action = Some((label.into(), msg));
        self
    }
}

// Slots of the toast's state.
/// Seconds it has been shown (without the time the pointer rested on it).
const SHOWN_FOR: usize = 0;
/// Frame time of the last build.
const LAST: usize = 1;

impl<M> Ui<M> {
    /// Shows `toast` while it is `Some` (see the module docs); sets it to `None` when it is done.
    pub fn toast(&mut self, key: impl IntoKey, toast: &mut Option<ToastMessage<M>>) {
        let Some(message) = toast.as_ref() else { return };
        let t = self.theme().theme.controls.toast.clone();
        let now = self.time();
        let level = floating_level(self);
        let body = self.theme().text_style(TextRole::Body).size;

        // Its width from the text, so it is centred from the first frame.
        let text_w = self.measure_text(&message.text, TextRole::Body, false, None)[0];
        let action_w =
            message.action.as_ref().map(|(label, _)| self.measure_text(label, TextRole::Body, true, None)[0]);
        let mut width = 2.0 * t.padding_x + text_w;
        if message.icon.is_some() {
            width += body + t.gap;
        }
        if let Some(w) = action_w {
            width += t.gap + w;
        }
        let view = self.frame_info().viewport;
        let pos = [0.5 * (view[0] - width), view[1] - t.margin - t.height];

        // A toast shown again while the last one was still leaving starts a new clock.
        let panel_key = self.parent_key().child(&key);
        let again = self.state(panel_key).is_some_and(|s| s.ghost.is_some());
        let panel = self.add_node(&key);
        self.set_transition(panel, Transition::Scale);
        {
            let n = self.node_mut(panel);
            n.floating = Some(pos);
            n.role = Role::Group;
            n.sense |= Sense::HOVER;
        }
        let style = self.style_mut(panel);
        style.size = taffy::Size::from_lengths(width, t.height);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.padding.left = LengthPercentage::length(t.padding_x);
        style.padding.right = LengthPercentage::length(t.padding_x);
        style.gap =
            taffy::Size { width: LengthPercentage::length(t.gap), height: LengthPercentage::length(0.0) };
        surface(self, panel, level, Corner::Capsule);

        // The clock (paused while the pointer rests on it).
        let hovered = interaction(self, panel).hovered;
        let state = self.node_state(panel);
        if state.is_new() || again {
            state.slots = [0.0, now, 0.0, 0.0];
        }
        if !hovered {
            state.slots[SHOWN_FOR] += now - state.slots[LAST];
        }
        state.slots[LAST] = now;
        let shown_for = state.slots[SHOWN_FOR];
        let mut done = shown_for >= t.duration;
        if !done && !hovered {
            self.request_wake(now + t.duration - shown_for);
        }

        let icon = message.icon;
        let text = self.push_text(&message.text);
        let action = message.action.as_ref().map(|(label, _)| label.clone());
        let clicked = self.with_parent(panel, |ui| {
            if let Some(icon) = icon {
                let n = ui.add_node(&"icon");
                ui.style_mut(n).size = taffy::Size::from_lengths(body, body);
                ui.paint(
                    n,
                    PaintOp::Icon {
                        icon,
                        weight: Weight::Regular,
                        size: body,
                        color: ColorRole::Label.into(),
                    },
                );
            }
            let n = ui.add_node(&"text");
            let label = Label {
                text,
                role: TextRole::Body,
                color: ColorRole::Label,
                emphasized: false,
                align: TextAlign::Start,
            };
            drop(Builder::new(ui, n, label));
            let label = action?;
            let range = ui.push_text(&label);
            let n = ui.add_node(&"action");
            ui.node_mut(n).sense |= Sense::CLICK | Sense::FOCUS;
            ui.node_mut(n).role = Role::Button;
            let state = interaction(ui, n);
            let color = if state.pressed { ColorRole::SecondaryLabel } else { ColorRole::Accent };
            let label =
                Label { text: range, role: TextRole::Body, color, emphasized: true, align: TextAlign::Start };
            Some(Builder::new(ui, n, label).clicked())
        });
        if clicked == Some(true) {
            done = true;
            if let Some(ToastMessage { action: Some((_, msg)), .. }) = toast.take() {
                self.send(msg);
            }
        }
        if done {
            *toast = None;
        }
    }
}

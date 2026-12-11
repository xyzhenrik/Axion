//! Pop-up button (spec §3.1, §3.6): shows the chosen option; a press opens a menu of all
//! options with the chosen one checked and lying exactly over the button, like macOS.
//!
//! ```ignore
//! // In a form (the button is as wide as its widest option).
//! ui.popup("engine", &mut state.engine, &["Google", "DuckDuckGo", "Kagi"]);
//!
//! // In the toolbar: a glass capsule; the menu grows out of it, below.
//! ui.popup("zoom", &mut state.zoom, &["75 %", "100 %", "125 %"]).toolbar();
//! ```
//!
//! Like macOS: the menu opens on press, so press–drag–release picks an option in one go; a
//! click leaves it open. With keyboard focus, Space, Return, Up or Down open it, and typing
//! picks the first option starting with what was typed without opening it (type-select).
//! `.size(ControlSize::Small)` and the other sizes work as for buttons.

use axion_icons::{Icon, Weight};
use taffy::{Dimension, LengthPercentage};

use crate::controls::common::{glass_feedback, interaction, wash};
use crate::controls::menu::{MenuPlacement, MenuSpec, run_menu};
use crate::controls::segmented::{inside, named};
use crate::draw::Level;
use crate::key::IntoKey;
use crate::node::{Corner, Ink, NodeId, PaintOp, Role, Sense, TextAlign};
use crate::response::{Builder, Label, Response, Widget};
use crate::rgba;
use crate::theme::{ColorRole, ControlSize, TextRole};
use crate::ui::Ui;

// Slots of the button's state.
const OPEN: usize = 0;
/// Opened from the keyboard: focus comes back to the button when the menu closes.
const BY_KEYBOARD: usize = 1;
const TS_LEN: usize = 2;
const TS_TIME: usize = 3;

/// Type-select on a closed pop-up starts over after this pause (seconds; as in menus).
const TYPE_SELECT_PAUSE: f32 = 1.0;

/// A pop-up button bound to the index of the chosen option (see the module docs).
pub struct Popup<'a> {
    value: &'a mut usize,
    options: &'a [&'a str],
}

impl<M> Ui<M> {
    /// A pop-up button: `value` is the chosen entry of `options`. Form style; `.toolbar()` for
    /// the toolbar.
    pub fn popup<'a>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut usize,
        options: &'a [&'a str],
    ) -> Builder<'_, M, Popup<'a>> {
        let node = self.add_node(&key);
        self.node_mut(node).role = Role::Button;
        self.node_mut(node).sense |= Sense::CLICK | Sense::FOCUS;
        Builder::new(self, node, Popup { value, options }).size(ControlSize::Medium)
    }
}

impl<M> Builder<'_, M, Popup<'_>> {
    /// The toolbar look: a glass capsule as tall as the toolbar's button groups.
    pub fn toolbar(mut self) -> Self {
        let height = self.ui().theme().layout.capsule_height;
        self.glass(Level::CHROME).bounce().capsule().height(height)
    }
}

/// Case-insensitive: does `text` start with `prefix`?
fn starts_with(text: &str, prefix: &str) -> bool {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    prefix.chars().flat_map(char::to_lowercase).all(|p| chars.next() == Some(p))
}

impl<M> Widget<M> for Popup<'_> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let count = self.options.len();
        if count == 0 {
            return;
        }
        *self.value = (*self.value).min(count - 1);
        let theme = ui.theme();
        let body = theme.text_style(TextRole::Body);
        let medium = theme.size(ControlSize::Medium);
        let press_fill = theme.theme.controls.toolbar.press_fill;
        let raised = rgba(theme.theme.colors.segment_selection);
        let contact = theme.theme.controls.switch.contact_shadow;
        let glyph = theme.text_style(TextRole::Footnote).size;
        let toolbar = ui.node(node).glass.is_some();
        let height = ui.style_mut(node).size.height.into_option().unwrap_or(medium.height);
        let radius = match ui.node(node).corner {
            Corner::Radius(r) => r,
            Corner::Square => medium.radius,
            _ => 0.5 * height,
        };
        let pad = 0.5 * radius + 0.5 * (height - body.leading).max(0.0);
        let gap = 0.5 * pad;

        // As wide as the widest option, so choosing never moves anything.
        let widest = self
            .options
            .iter()
            .map(|o| ui.measure_text(o, TextRole::Body, false, None)[0])
            .fold(0.0f32, f32::max);
        let style = ui.style_mut(node);
        if style.size.width.is_auto() {
            style.size.width = Dimension::length(pad + widest + gap + glyph + pad);
        }
        style.flex_shrink = 0.0;
        style.flex_direction = taffy::FlexDirection::Row;
        style.align_items = taffy::AlignItems::CENTER.into();
        style.padding.left = LengthPercentage::length(pad);
        style.padding.right = LengthPercentage::length(pad);
        style.gap.width = LengthPercentage::length(gap);

        // Opening.
        let key = response.key;
        let mut slots = ui.node_state(node).slots;
        let mut open = slots[OPEN] > 0.5;
        let mut keyboard = false;
        if !open && response.enabled {
            let mut used = Vec::new();
            for chord in &response.events.keys {
                if named(chord, "Up") || named(chord, "Down") {
                    keyboard = true;
                    used.push(chord.clone());
                }
            }
            for chord in &used {
                ui.consume_key(chord);
            }
            keyboard |= response.events.activated;
            if response.events.pressed || keyboard {
                open = true;
                slots[BY_KEYBOARD] = if keyboard { 1.0 } else { 0.0 };
            }
            // Type-select without opening.
            let now = ui.time();
            if !response.events.text.is_empty() && !open {
                let mut len = if now - slots[TS_TIME] < TYPE_SELECT_PAUSE { slots[TS_LEN] as usize } else { 0 };
                for c in response.events.text.chars().filter(|c| !c.is_control()) {
                    if len == 0 && c.is_whitespace() {
                        continue;
                    }
                    let current: String = self.options[*self.value].chars().take(len).chain([c]).collect();
                    if let Some(i) = self.options.iter().position(|o| starts_with(o, &current)) {
                        if i != *self.value {
                            *self.value = i;
                            ui.mark_changed();
                        }
                        len += 1;
                    }
                }
                slots[TS_LEN] = len as f32;
                slots[TS_TIME] = now;
            }
        }

        // The button.
        let state = interaction(ui, node);
        if toolbar {
            glass_feedback(ui, node, state);
        } else {
            let color = Ink::Rgba([0.0, 0.0, 0.0, contact.opacity]);
            ui.paint(node, PaintOp::Shadow { offset_y: contact.offset_y, blur: contact.blur, color });
            ui.paint(node, PaintOp::Fill { color: Ink::Rgba(raised), inset: 0.0 });
            let mut pressed = state;
            pressed.hover = 0.0;
            if open {
                pressed.press = pressed.press.max(1.0);
            }
            wash(ui, node, pressed, 0.0, press_fill);
        }
        let title = self.options[*self.value];
        let range = ui.push_text(title);
        ui.with_parent(node, |ui| {
            let label = ui.add_node(&"title");
            ui.style_mut(label).flex_grow = 1.0;
            Builder::new(
                ui,
                label,
                Label { text: range, role: TextRole::Body, color: ColorRole::Label, emphasized: false, align: TextAlign::Start },
            );
            let chevron = ui.add_node(&"chevron");
            let style = ui.style_mut(chevron);
            style.size = taffy::Size::from_lengths(glyph, glyph);
            style.flex_shrink = 0.0;
            let icon = if toolbar { Icon::CaretDown } else { Icon::CaretUpDown };
            let color = ColorRole::Label.into();
            ui.paint(chevron, PaintOp::Icon { icon, weight: Weight::Bold, size: glyph, color });
        });

        // The menu.
        if open {
            let place = if toolbar {
                MenuPlacement::Below(key)
            } else {
                MenuPlacement::Over { anchor: key, row: *self.value, text_x: pad }
            };
            let mut spec = MenuSpec::new(place);
            spec.highlight = *self.value as i32;
            spec.keyboard = keyboard || slots[BY_KEYBOARD] > 0.5;
            // Releasing the opening press over an option picks it; released elsewhere after
            // dragging away, the menu closes.
            let pointer = ui.pointer();
            let start = ui.node_state(node).press_point();
            let threshold = ui.tuning().drag_threshold;
            let dragged = pointer.is_some_and(|p| (p[0] - start[0]).hypot(p[1] - start[1]) > threshold);
            spec.release_activates = response.events.released && dragged;
            let menu_key = key.child(&"menu");
            let outside = pointer.is_some_and(|p| {
                !inside(response.rect, p) && !ui.rect_of(menu_key).is_some_and(|r| inside(r, p))
            });
            if response.events.released && dragged && outside {
                open = false;
            }
            let options = self.options;
            let value = &mut *self.value;
            let mut chosen = None;
            ui.with_parent(node, |ui| {
                run_menu(ui, &"menu", &mut open, spec, |m| {
                    for (i, option) in options.iter().enumerate() {
                        if m.item(option).checked(i == *value).clicked() {
                            chosen = Some(i);
                        }
                    }
                });
            });
            if let Some(i) = chosen
                && i != *self.value
            {
                *self.value = i;
                ui.mark_changed();
            }
            if !open {
                // Focus comes back to the button (the menu had it).
                ui.set_focus(Some(key));
            }
        }
        slots[OPEN] = if open { 1.0 } else { 0.0 };
        ui.node_state(node).slots = slots;
    }
}

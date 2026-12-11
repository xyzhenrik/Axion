//! Radio buttons.
//!
//! ```ignore
//! ui.radio("light", &mut theme, Theme::Light, "Light");
//! ui.radio_group("theme", &mut theme, &[(Theme::Light, "Light"), (Theme::Dark, "Dark")]);
//! ```
//!
//! A 14 pt circle (`controls.checkbox.size`) with a label; selected, it fills with the accent and
//! shows a white dot (`controls.checkbox.dot_share`) that springs in with `motion.toggle`. In a
//! [`Ui::radio_group`] the arrow keys move the selection and the focus to the neighbour.

use crate::controls::checkbox::{BoxShape, toggle_box, toggle_row};
use crate::controls::switch::plain_key;
use crate::key::{IntoKey, KeyId};
use crate::node::NodeId;
use crate::response::{Builder, Container, Response, Widget};
use crate::ui::Ui;

/// A radio button that writes its option into a shared value (see [`Ui::radio`]).
pub struct Radio<'a, T, M> {
    value: &'a mut T,
    option: T,
    label: (u32, u32),
    /// In a group: the previous and next options and their focus keys.
    neighbours: Option<[(T, KeyId); 2]>,
    on_change: Option<M>,
}

impl<M> Ui<M> {
    /// A radio button showing `label`: selected while `*value == option`; a click sets it.
    pub fn radio<'a, T: PartialEq + Copy>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut T,
        option: T,
        label: &str,
    ) -> Builder<'_, M, Radio<'a, T, M>> {
        let node = toggle_row(self, &key);
        let label = self.push_text(label);
        Builder::new(self, node, Radio { value, option, label, neighbours: None, on_change: None })
    }

    /// A column of radio buttons, one per `(option, label)`: arrow keys move the selection
    /// (and the focus) to the previous or next one, wrapping around.
    pub fn radio_group<T: PartialEq + Copy>(
        &mut self,
        key: impl IntoKey,
        value: &mut T,
        options: &[(T, &str)],
    ) -> Builder<'_, M, Container> {
        let gap = self.theme().theme.controls.checkbox.label_gap;
        self.column(key, |ui| {
            let group = ui.parent_key();
            let n = options.len();
            let focus_key = |i: usize| group.child(&("option", i)).child(&"box");
            for (i, (option, label)) in options.iter().enumerate() {
                let prev = (i + n - 1) % n;
                let next = (i + 1) % n;
                ui.radio(("option", i), value, *option, label)
                    .neighbours([(options[prev].0, focus_key(prev)), (options[next].0, focus_key(next))]);
            }
        })
        .gap(gap)
    }
}

impl<M, T: PartialEq + Copy> Builder<'_, M, Radio<'_, T, M>> {
    /// The options the arrow keys move to (radio groups set it).
    pub fn neighbours(mut self, neighbours: [(T, KeyId); 2]) -> Self {
        self.widget_mut().neighbours = Some(neighbours);
        self
    }

    /// Pushes `msg` when the user selects this option.
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }
}

impl<M, T: PartialEq + Copy> Widget<M> for Radio<'_, T, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let box_key = ui.node_key(node).child(&"box");
        let mut chosen = None;
        // Arrow keys reach the focused box: take them before the box takes its clicks.
        if let Some([prev, next]) = self.neighbours
            && ui.focused() == Some(box_key)
            && let Some(events) = ui.input.pending.iter_mut().find(|(k, _)| *k == box_key)
        {
            let keys = std::mem::take(&mut events.1.keys);
            for chord in &keys {
                chosen = match plain_key(chord) {
                    Some("Up" | "Left") => Some(prev),
                    Some("Down" | "Right") => Some(next),
                    _ => continue,
                };
                ui.consume_key(chord);
            }
        }
        let selected = *self.value == self.option;
        let clicked = toggle_box(ui, node, response, BoxShape::Radio, selected, self.label);
        if clicked && !selected {
            chosen = Some((self.option, box_key));
        }
        if let Some((option, focus)) = chosen
            && *self.value != option
        {
            *self.value = option;
            ui.mark_changed();
            ui.invalidate();
            if focus != box_key {
                ui.set_focus(Some(focus));
            }
            if let Some(msg) = self.on_change.take() {
                ui.send(msg);
            }
        }
    }
}

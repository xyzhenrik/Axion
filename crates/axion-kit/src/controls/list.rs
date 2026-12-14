//! Plain lists: rows with a hover shine, a grey selection, actions that show on hover and a drag
//! source hook (spec §3.14, §4.6). Never glass. (WP-C6)
//!
//! ```ignore
//! ui.list("downloads", |ui| {
//!     for d in &downloads {
//!         ui.list_row(("file", d.id), |ui| {
//!             ui.icon(Icon::File);
//!             ui.label(&d.name);
//!         })
//!         .selected(selection == Some(d.id))
//!         .hover_actions(|ui| {
//!             ui.button("show").icon(Icon::MagnifyingGlass).borderless().on_click(Msg::Show(d.id));
//!         })
//!         .on_drag_start(Msg::DragOut(d.id))      // the app starts the platform drag
//!         .on_double_click(Msg::Open(d.id))
//!         .on_click(Msg::Select(d.id));
//!     }
//! });
//! ```
//!
//! - **Rows** are at least `controls.list.row_height` tall (`.height(..)` for taller ones),
//!   inset `row_inset` from the list's sides with radius `row_radius`; their content is a row
//!   (`content_gap`) that takes the free width.
//! - **Hover:** the shine (`controls.hover_shine`), a soft light under the pointer; a press adds
//!   nothing.
//!   Hover actions are built only while the row is hovered or focused (so they are never
//!   clicked unseen) and fade with `motion.hover`.
//! - **Selection:** `.selected(true)` fills the row with the grey selection (`Fill2`).
//! - **Drag source:** with `.on_drag_start(msg)` the row takes drags; once the pointer moved
//!   past `controls.interaction.drag_threshold` the message is sent (once per gesture) and the
//!   row dims to `drag_opacity` until the button goes up. The row itself never moves: the
//!   platform drag image does (rows are *things*, panels are not draggable).

use taffy::{AlignItems, FlexDirection, LengthPercentage, LengthPercentageAuto};

use crate::controls::common::{interaction, shine};
use crate::key::IntoKey;
use crate::node::{Corner, NodeId, PaintOp, Role, Sense, Shine};
use crate::response::{Builder, Response, Widget};
use crate::theme::ColorRole;
use crate::ui::Ui;

/// Slot of the row's widget state: 1 while a drag that started here is under way.
const DRAGGING: usize = 0;

/// A list: a column of rows (see [`Ui::list`]).
pub struct List;

/// One row of a list (see [`Ui::list_row`]).
pub struct ListRow<M> {
    selected: bool,
    on_drag_start: Option<M>,
}

impl<M> Ui<M> {
    /// A list of rows; see [`crate::controls::list`].
    pub fn list(&mut self, key: impl IntoKey, rows: impl FnOnce(&mut Ui<M>)) -> Builder<'_, M, List> {
        let node = self.add_node(&key);
        self.node_mut(node).role = Role::List;
        let inset = self.theme().theme.controls.list.row_inset;
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Column;
        style.align_items = AlignItems::STRETCH;
        let pad = LengthPercentage::length(inset);
        style.padding = taffy::Rect { left: pad, right: pad, top: pad, bottom: pad };
        self.with_parent(node, rows);
        Builder::new(self, node, List)
    }

    /// A row of a list with `content` laid out left to right.
    pub fn list_row(
        &mut self,
        key: impl IntoKey,
        content: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, ListRow<M>> {
        let node = self.add_node(&key);
        let tokens = self.theme().theme.controls.list.clone();
        let n = self.node_mut(node);
        n.sense |= Sense::CLICK | Sense::FOCUS;
        n.role = Role::ListItem;
        n.corner = Corner::Radius(tokens.row_radius);
        let style = self.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.min_size.height = LengthPercentageAuto::length(tokens.row_height);
        style.flex_shrink = 0.0;
        let pad = LengthPercentage::length(tokens.row_padding_x);
        style.padding.left = pad;
        style.padding.right = pad;
        let gap = LengthPercentage::length(tokens.content_gap);
        style.gap = taffy::Size { width: gap, height: gap };
        self.with_parent(node, |ui| {
            let body = ui.add_node(&"content");
            let style = ui.style_mut(body);
            style.flex_direction = FlexDirection::Row;
            style.align_items = AlignItems::CENTER;
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            style.min_size.width = LengthPercentageAuto::length(0.0);
            style.gap = taffy::Size { width: gap, height: gap };
            ui.with_parent(body, content);
        });
        Builder::new(self, node, ListRow { selected: false, on_drag_start: None })
    }
}

impl<M> Widget<M> for List {}

impl<M> Builder<'_, M, ListRow<M>> {
    /// Shows the row as selected (grey fill).
    pub fn selected(mut self, selected: bool) -> Self {
        self.widget_mut().selected = selected;
        self
    }

    /// Buttons at the right that show while the row is hovered (or has keyboard focus).
    pub fn hover_actions(mut self, actions: impl FnOnce(&mut Ui<M>)) -> Self {
        let node = self.node();
        let gap = self.ui().theme().theme.controls.list.action_gap;
        let look = interaction(self.ui(), node);
        let reveal = look.hover.max(look.focus);
        if look.hovered || reveal > 0.0 {
            self.ui().with_parent(node, |ui| {
                let row = ui.add_node(&"actions");
                ui.node_mut(row).opacity = reveal;
                let style = ui.style_mut(row);
                style.flex_direction = FlexDirection::Row;
                style.align_items = AlignItems::CENTER;
                style.flex_shrink = 0.0;
                let g = LengthPercentage::length(gap);
                style.gap = taffy::Size { width: g, height: g };
                ui.with_parent(row, actions);
            });
        }
        self
    }

    /// Makes the row a drag source: `msg` is sent once when a drag starts on it.
    pub fn on_drag_start(mut self, msg: M) -> Self {
        let node = self.node();
        self.ui().node_mut(node).sense |= Sense::DRAG;
        self.widget_mut().on_drag_start = Some(msg);
        self
    }
}

impl<M> Widget<M> for ListRow<M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        if self.selected {
            ui.set_a11y_selected(node, true);
        }
        let tokens = ui.theme().theme.controls.list.clone();

        // Drag source: one message per gesture, the row dimmed while it lasts.
        let state = ui.node_state(node);
        let mut dragging = state.slots[DRAGGING] > 0.0;
        if let Some(drag) = response.events.drag {
            if drag.active && !dragging && !drag.released {
                dragging = true;
                if let Some(msg) = self.on_drag_start.take() {
                    ui.send(msg);
                }
            }
            if drag.released {
                dragging = false;
            }
        }
        if dragging && ui.input.press.is_none() {
            dragging = false;
        }
        ui.node_state(node).slots[DRAGGING] = f32::from(u8::from(dragging));
        if dragging {
            ui.node_mut(node).opacity *= tokens.drag_opacity;
            // A drag is not a click.
            response.events.clicks = 0;
        }

        if self.selected {
            ui.paint(node, PaintOp::Fill { color: ColorRole::Fill2.into(), inset: 0.0 });
        }
        shine(ui, node, Shine::Own);
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use crate::{FrameInfo, InputEvent, KitTheme, PointerButton, Ui};

    #[derive(Debug, PartialEq)]
    enum Msg {
        Drag(u32),
        Act(u32),
    }

    fn screen(ui: &mut Ui<Msg>) {
        ui.list("l", |ui| {
            for i in 0..3u32 {
                ui.list_row(("row", i), |ui| {
                    ui.label("File");
                })
                .hover_actions(|ui| {
                    ui.button("act").label("Go").on_click(Msg::Act(i));
                })
                .on_drag_start(Msg::Drag(i));
            }
        })
        .width(300.0);
    }

    fn run(ui: &mut Ui<Msg>, t: &mut f32) -> Vec<Msg> {
        *t += 1.0 / 120.0;
        ui.frame(FrameInfo { viewport: [300.0, 200.0], scale: 1.0, time: *t }, screen);
        ui.drain_messages().collect()
    }

    #[test]
    fn actions_show_on_hover_and_drags_send_once() {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut t = 0.0;
        run(&mut ui, &mut t);
        run(&mut ui, &mut t);
        let row = ui.rect_of(Ui::<Msg>::key_for("l/row-1")).expect("row");
        assert_eq!(row.h, 28.0);
        assert!(ui.rect_of(Ui::<Msg>::key_for("l/row-1/actions")).is_none(), "hidden until hovered");
        ui.push_input(InputEvent::PointerMoved(row.center()));
        run(&mut ui, &mut t);
        run(&mut ui, &mut t);
        assert!(ui.rect_of(Ui::<Msg>::key_for("l/row-1/actions")).is_some(), "shown on hover");
        assert!(ui.rect_of(Ui::<Msg>::key_for("l/row-0/actions")).is_none());

        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        run(&mut ui, &mut t);
        let mut sent = Vec::new();
        for i in 1..=10 {
            ui.push_input(InputEvent::PointerMoved([row.center()[0] + 3.0 * i as f32, row.center()[1]]));
            sent.extend(run(&mut ui, &mut t));
        }
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        sent.extend(run(&mut ui, &mut t));
        assert_eq!(sent, vec![Msg::Drag(1)]);
    }
}

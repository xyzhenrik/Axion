//! Text and secure fields (spec §3.1: 24 tall, radius 5). (WP-C4)
//!
//! ```ignore
//! ui.text_field("name", &mut form.name).placeholder(tr("Name")).on_submit(Msg::Save);
//! ui.secure_field("password", &mut form.password).placeholder(tr("Password"));
//! ```
//!
//! A white (content background) rounded rectangle with a 1 pt separator border. A click puts
//! the caret where it lands and focuses the field (Tab focuses it with everything selected);
//! a focused field always shows the accent focus ring. Editing, selection, the clipboard, undo
//! and input methods are [`crate::controls::editor`]'s. A secure field shows bullets, never
//! copies, and moves by the whole text where others move by words.

use taffy::{AlignItems, Dimension, FlexDirection};

use crate::controls::editor::{self, FieldConfig};
use crate::key::IntoKey;
use crate::node::{Corner, NodeId, PaintOp, Role, Sense, TextAlign};
use crate::response::{Builder, Response, Widget};
use crate::theme::{ColorRole, ControlSize, TextRole};
use crate::ui::Ui;

/// A single-line text field bound to a `String` (see [`Ui::text_field`]).
pub struct TextField<'a, M> {
    text: &'a mut String,
    secure: bool,
    placeholder: Option<(u32, u32)>,
    size: ControlSize,
    inline: Option<TextRole>,
    vertical_to_app: bool,
    on_submit: Option<M>,
    on_change: Option<M>,
}

impl<M> Ui<M> {
    /// A text field editing `text`.
    pub fn text_field<'a>(
        &mut self,
        key: impl IntoKey,
        text: &'a mut String,
    ) -> Builder<'_, M, TextField<'a, M>> {
        field(self, key, text, false)
    }

    /// A password field editing `text`: shows bullets and never copies.
    pub fn secure_field<'a>(
        &mut self,
        key: impl IntoKey,
        text: &'a mut String,
    ) -> Builder<'_, M, TextField<'a, M>> {
        field(self, key, text, true)
    }
}

fn field<'u, 'a, M>(
    ui: &'u mut Ui<M>,
    key: impl IntoKey,
    text: &'a mut String,
    secure: bool,
) -> Builder<'u, M, TextField<'a, M>> {
    let node = ui.add_node(&key);
    let n = ui.node_mut(node);
    n.sense |= Sense::TEXT | Sense::DRAG;
    n.role = Role::TextInput;
    let widget = TextField {
        text,
        secure,
        placeholder: None,
        size: ControlSize::Medium,
        inline: None,
        vertical_to_app: false,
        on_submit: None,
        on_change: None,
    };
    Builder::new(ui, node, widget)
}

impl<M> Builder<'_, M, TextField<'_, M>> {
    /// Grey text shown while the field is empty.
    pub fn placeholder(mut self, text: &str) -> Self {
        let range = self.ui().push_text(text);
        self.widget_mut().placeholder = Some(range);
        self
    }

    /// Small (20), regular (24, the default) or large (28).
    pub fn control_size(mut self, size: ControlSize) -> Self {
        self.widget_mut().size = size;
        self
    }

    /// The row look of Settings forms: no box, the text right-aligned in `role` (like the grey
    /// value of a pop-up row); the placeholder reads as the value while empty. Editing is left
    /// aligned, with the focus ring.
    pub fn inline(mut self, role: TextRole) -> Self {
        self.widget_mut().inline = Some(role);
        self
    }

    /// Plain Up and Down are not the field's (they would jump to the start and end of the text):
    /// they reach the app, which moves a list of suggestions under the field with them.
    pub fn vertical_to_app(mut self) -> Self {
        self.widget_mut().vertical_to_app = true;
        self
    }

    /// Pushes `msg` when Return is pressed in the field.
    pub fn on_submit(mut self, msg: M) -> Self {
        self.widget_mut().on_submit = Some(msg);
        self
    }

    /// Pushes `msg` whenever the text changes.
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }
}

/// Height and radius of a field of `size` (medium: `controls.text_field`).
pub(crate) fn field_metrics<M>(ui: &Ui<M>, size: ControlSize) -> (f32, f32) {
    let t = &ui.theme().theme.controls.text_field;
    match size {
        ControlSize::Medium => (t.height, t.radius),
        other => {
            let s = ui.theme().size(other);
            (s.height, s.radius.min(t.radius))
        }
    }
}

/// The text style of a field of `size`.
pub(crate) fn field_text_role(size: ControlSize) -> TextRole {
    match size {
        ControlSize::Mini | ControlSize::Small => TextRole::Subheadline,
        _ => TextRole::Body,
    }
}

impl<M> Widget<M> for TextField<'_, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let tokens = ui.theme().theme.controls.text_field.clone();
        let (height, radius) = field_metrics(ui, self.size);
        let corner = Corner::Radius(radius);
        ui.node_mut(node).corner = corner;
        let style = ui.style_mut(node);
        style.flex_direction = FlexDirection::Row;
        style.align_items = AlignItems::CENTER;
        style.position = taffy::Position::Relative;
        style.size.height = Dimension::length(height);
        // A field keeps its width, unless it was given a smallest width: then it may shrink to
        // it in a narrow row (`.min_width(..)`).
        if style.min_size.width == taffy::LengthPercentageAuto::auto() {
            style.flex_shrink = 0.0;
        }
        if style.size.width == Dimension::auto() && style.flex_grow == 0.0 {
            style.size.width = Dimension::length(tokens.default_width);
        }
        editor::padding_x(ui, node, tokens.padding_x, tokens.padding_x);
        if self.inline.is_none() {
            ui.paint(node, PaintOp::Fill { color: ColorRole::ContentBackground.into(), inset: 0.0 });
            ui.paint(
                node,
                PaintOp::Stroke {
                    color: ColorRole::Separator.into(),
                    width: tokens.border_width,
                    inset: 0.5 * tokens.border_width,
                },
            );
        }

        let area = editor::text_area(ui, node);
        let cfg = FieldConfig {
            vertical_to_app: self.vertical_to_app,
            secure: self.secure,
            role: self.inline.unwrap_or_else(|| field_text_role(self.size)),
            select_all_on_click: false,
            placeholder: self.placeholder,
            placeholder_color: ColorRole::TertiaryLabel,
            idle_align: if self.inline.is_some() { TextAlign::End } else { TextAlign::Start },
            bullet: tokens.secure_bullet,
        };
        let events = editor::field(ui, node, area, response, self.text, &cfg);
        editor::focus_ring(ui, node, corner, events.focused);
        if events.changed
            && let Some(msg) = self.on_change.take()
        {
            ui.send(msg);
        }
        if events.submitted
            && let Some(msg) = self.on_submit.take()
        {
            ui.send(msg);
        }
    }
}

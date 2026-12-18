//! Search fields: a capsule with a magnifier, the text, and a clear button while it holds
//! text. (WP-C4)
//!
//! ```ignore
//! ui.search_field("find", &mut state.query).placeholder(tr("Search")).on_change(Msg::Filter);
//! ui.search_field("tabs", &mut state.tab_query).toolbar();   // a glass capsule in a toolbar
//! ```
//!
//! In panels the capsule is a grey fill (`fill3`) of a control size (regular by default); with
//! `.toolbar()` it is chrome glass `layout.capsule_height` tall that tints on hover. The clear
//! button is a filled circle (`controls.text_field.search.clear_size`) with a cross: it empties
//! the field and keeps it focused. Editing is [`crate::controls::editor`]'s.

use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, JustifyContent};

use crate::controls::common::{glass_feedback, interaction};
use crate::controls::editor::{self, FieldConfig};
use crate::controls::text_field::{field_metrics, field_text_role};
use crate::key::IntoKey;
use crate::node::{Corner, GlassSpec, Ink, NodeId, PaintOp, Role, Sense, TextAlign};
use crate::response::{Builder, Response, Widget};
use crate::theme::{ColorRole, ControlSize};
use crate::ui::{CursorShape, Ui};

/// A search field bound to a `String` (see [`Ui::search_field`]).
pub struct SearchField<'a, M> {
    text: &'a mut String,
    placeholder: Option<(u32, u32)>,
    size: ControlSize,
    toolbar: bool,
    /// A glass capsule of this height without the hover shine (`glass_capsule`).
    glass: Option<f32>,
    magnifier: bool,
    on_submit: Option<M>,
    on_change: Option<M>,
    /// The microphone button at the end: (listening, tooltip, click).
    voice: Option<crate::controls::address_field::VoiceButton<M>>,
}

impl<M> Ui<M> {
    /// A search field editing `text`.
    pub fn search_field<'a>(
        &mut self,
        key: impl IntoKey,
        text: &'a mut String,
    ) -> Builder<'_, M, SearchField<'a, M>> {
        let node = self.add_node(&key);
        let n = self.node_mut(node);
        n.sense |= Sense::TEXT | Sense::DRAG;
        n.role = Role::TextInput;
        n.corner = Corner::Capsule;
        // A field: its glass keeps the plain rim on hover, no shine.
        n.no_shine = true;
        let widget = SearchField {
            text,
            placeholder: None,
            size: ControlSize::Medium,
            toolbar: false,
            glass: None,
            magnifier: true,
            on_submit: None,
            on_change: None,
            voice: None,
        };
        Builder::new(self, node, widget)
    }
}

impl<M> Builder<'_, M, SearchField<'_, M>> {
    /// Grey text shown while the field is empty ("Search").
    pub fn placeholder(mut self, text: &str) -> Self {
        let range = self.ui().push_text(text);
        self.widget_mut().placeholder = Some(range);
        self
    }

    /// Small, regular (default) or large.
    pub fn control_size(mut self, size: ControlSize) -> Self {
        self.widget_mut().size = size;
        self
    }

    /// A glass capsule for a toolbar.
    pub fn toolbar(mut self) -> Self {
        self.widget_mut().toolbar = true;
        self
    }

    /// A chrome glass capsule `height` pt tall that shows its rim and no hover shine (a long
    /// field over a picture, like the start page's).
    pub fn glass_capsule(mut self, height: f32) -> Self {
        self.widget_mut().glass = Some(height);
        self
    }

    /// No magnifier: the app puts a control of its own at the start (added with
    /// `.children(..)`, before the text).
    pub fn no_magnifier(mut self) -> Self {
        self.widget_mut().magnifier = false;
        self
    }

    /// Pushes `msg` when Return is pressed in the field.
    pub fn on_submit(mut self, msg: M) -> Self {
        self.widget_mut().on_submit = Some(msg);
        self
    }

    /// Pushes `msg` whenever the text changes (the clear button too).
    pub fn on_change(mut self, msg: M) -> Self {
        self.widget_mut().on_change = Some(msg);
        self
    }

    /// A microphone button at the field's end (voice search); while `listening` it is accent
    /// coloured and pulses.
    pub fn voice(mut self, listening: bool, tip: &str, msg: M) -> Self {
        let tip = (!tip.is_empty()).then(|| self.ui().push_text(tip));
        self.widget_mut().voice = Some((listening, tip, Some(msg)));
        self
    }
}

impl<M> Widget<M> for SearchField<'_, M> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let tokens = ui.theme().theme.controls.text_field.clone();
        let search = tokens.search.clone();
        let height = match self.glass {
            Some(height) => height,
            None if self.toolbar => ui.theme().layout.capsule_height,
            None => field_metrics(ui, self.size).0,
        };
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
        // The magnifier and the clear button sit as far from the ends as the cap is round.
        let inset = search.padding_x.max(0.5 * (height - search.clear_size));
        editor::padding_x(ui, node, inset, inset);
        if self.glass.is_some() {
            ui.node_mut(node).glass = Some(GlassSpec::new(1));
        } else if self.toolbar {
            let n = ui.node_mut(node);
            n.glass = Some(GlassSpec::new(1));
            let look = interaction(ui, node);
            glass_feedback(ui, node, look);
        } else {
            ui.paint(node, PaintOp::Fill { color: ColorRole::Fill3.into(), inset: 0.0 });
        }

        let icon_size = search.icon_size;
        let magnifier = self.magnifier;
        ui.with_parent(node, |ui| {
            if !magnifier {
                return;
            }
            let n = ui.add_node(&"magnifier");
            let s = ui.style_mut(n);
            s.size =
                taffy::Size { width: Dimension::length(icon_size), height: Dimension::length(icon_size) };
            s.flex_shrink = 0.0;
            s.margin.right = taffy::LengthPercentageAuto::length(search.icon_gap);
            ui.paint(
                n,
                PaintOp::Icon {
                    icon: Icon::MagnifyingGlass,
                    weight: Weight::Regular,
                    size: icon_size,
                    color: ColorRole::SecondaryLabel.into(),
                },
            );
        });
        let area = editor::text_area(ui, node);
        let cfg = FieldConfig {
            vertical_to_app: false,
            secure: false,
            role: field_text_role(self.size),
            select_all_on_click: false,
            placeholder: self.placeholder,
            placeholder_color: ColorRole::SecondaryLabel,
            idle_align: TextAlign::Start,
            bullet: tokens.secure_bullet,
        };
        let mut events = editor::field(ui, node, area, response, self.text, &cfg);
        if !self.text.is_empty() && clear_button(ui, node, &search) {
            self.text.clear();
            ui.mark_changed();
            events.changed = true;
            ui.set_focus(Some(response.key));
        }
        if let Some((listening, tip, msg)) = self.voice.take() {
            crate::controls::address_field::voice_cell(ui, node, listening, tip, msg);
        }
        editor::focus_ring(ui, node, Corner::Capsule, events.focused);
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

/// The clear button (a filled circle with a cross) as the last child of `field`; true when
/// clicked.
pub(crate) fn clear_button<M>(ui: &mut Ui<M>, field: NodeId, search: &axion_config::SearchField) -> bool {
    let size = search.clear_size;
    let glyph = size * search.clear_glyph_share;
    ui.with_parent(field, |ui| {
        let n = ui.add_node(&"clear");
        ui.node_mut(n).sense |= Sense::CLICK;
        ui.node_mut(n).corner = Corner::Circle;
        ui.node_mut(n).role = Role::Button;
        // A button inside the field: it swells when pressed (the field does not).
        ui.node_mut(n).bounce = true;
        let s = ui.style_mut(n);
        s.size = taffy::Size { width: Dimension::length(size), height: Dimension::length(size) };
        s.flex_shrink = 0.0;
        s.justify_content = JustifyContent::CENTER;
        s.align_items = AlignItems::CENTER;
        let key = ui.node_key(n);
        let events = ui.take_events(key);
        if events.pressed || events.activated {
            crate::controls::button::bounce(ui, n);
        }
        let look = interaction(ui, n);
        if look.hovered {
            ui.set_cursor(CursorShape::Default);
        }
        // Darker while pressed.
        let fill = Ink::from(ColorRole::TertiaryLabel).opacity(1.0 + look.press.clamp(0.0, 1.0));
        ui.paint(n, PaintOp::Fill { color: fill, inset: 0.0 });
        ui.paint(
            n,
            PaintOp::Icon {
                icon: Icon::X,
                weight: Weight::Bold,
                size: glyph,
                color: ColorRole::ContentBackground.into(),
            },
        );
        events.clicks > 0
    })
}

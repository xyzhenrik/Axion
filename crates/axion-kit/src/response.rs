//! Builders: what `ui.row(..)`, `ui.label(..)` and every control return.
//!
//! A [`Builder`] is finished when it is dropped (end of the statement) or by a terminal method
//! such as [`Builder::clicked`]. Finishing takes the key's input events, lets the widget react
//! (flip a bound `&mut bool`, paint itself) and pushes the messages given with `.on_click(msg)`.
//!
//! Controls are a [`Widget`] type plus methods on `Builder<'_, M, ThatWidget>`; the methods
//! here work on every widget.

use axion_anim::{Motion, MotionToken};
use axion_glass::{Rect, Variant};
use axion_icons::{Icon, Weight};
use taffy::{AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto};

use crate::draw::Level;
use crate::input::{Drag, Events};
use crate::key::KeyId;
use crate::node::{Corner, GlassSpec, Ink, NodeId, PaintOp, Role, Sense, TextAlign};
use crate::theme::{ColorRole, ControlSize, TextRole};
use crate::transition::Transition;
use crate::ui::Ui;

/// What a widget saw this frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Response {
    pub key: KeyId,
    /// The widget's layout rect from the previous frame (absolute, pt).
    pub rect: Rect,
    pub hovered: bool,
    /// Held down with the pointer inside.
    pub pressed: bool,
    pub focused: bool,
    pub enabled: bool,
    pub events: Events,
}

impl Response {
    /// Clicked with the pointer, or activated from the keyboard.
    pub fn clicked(&self) -> bool {
        self.events.clicks > 0
    }

    /// A press began on it this frame (or the keyboard activated it): when a button's click
    /// feedback starts.
    pub fn press_began(&self) -> bool {
        self.events.pressed || self.events.activated
    }

    pub fn double_clicked(&self) -> bool {
        self.events.double_clicked
    }

    pub fn long_pressed(&self) -> bool {
        self.events.long_pressed
    }

    /// Secondary click (open a context menu here).
    pub fn context_click(&self) -> Option<[f32; 2]> {
        self.events.context_click
    }

    /// Middle click (closes a tab).
    pub fn middle_click(&self) -> Option<[f32; 2]> {
        self.events.middle_click
    }

    /// Esc closed this layer.
    pub fn dismissed(&self) -> bool {
        self.events.dismissed
    }

    pub fn drag(&self) -> Option<Drag> {
        self.events.drag
    }
}

/// A kind of widget: decides what happens when its builder finishes.
pub trait Widget<M>: Sized {
    /// Reacts to `response` (bindings, state) and paints `node`. Runs once per build.
    fn finish(&mut self, _ui: &mut Ui<M>, _node: NodeId, _response: &mut Response) {}
}

/// A plain node: a box with layout, optional fill, glass and input.
#[derive(Default)]
pub struct Element;

impl<M> Widget<M> for Element {}

/// A container made with a closure of children (`row`, `column`, `glass_container`).
#[derive(Default)]
pub struct Container;

impl<M> Widget<M> for Container {}

/// Text (see [`Ui::label`]).
pub struct Label {
    pub(crate) text: (u32, u32),
    pub(crate) role: TextRole,
    pub(crate) color: ColorRole,
    pub(crate) emphasized: bool,
    pub(crate) align: TextAlign,
}

impl<M> Widget<M> for Label {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let color = self.color.into();
        let text = ui.arena.text(self.text.0, self.text.1);
        let mut hash = crate::key::KeyHasher::default_hasher();
        hash.bytes(text.as_bytes());
        hash.bytes(&[self.role as u8, u8::from(self.emphasized)]);
        let hash = hash.value();
        let n = ui.node_mut(node);
        n.measure = crate::node::Measure::Text {
            start: self.text.0,
            end: self.text.1,
            role: self.role,
            emphasized: self.emphasized,
            hash,
        };
        n.role = Role::Label;
        let _ = response;
        ui.paint(
            node,
            PaintOp::Text {
                start: self.text.0,
                end: self.text.1,
                role: self.role,
                emphasized: self.emphasized,
                color,
                align: self.align,
            },
        );
    }
}

/// How large an icon is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconSize {
    /// As tall as body text.
    #[default]
    Body,
    /// Toolbar glyph (`controls.toolbar.glyph_size`).
    Toolbar,
}

/// An icon (see [`Ui::icon`]).
pub struct IconWidget {
    pub(crate) icon: Icon,
    pub(crate) weight: Weight,
    pub(crate) size: IconSize,
    pub(crate) color: ColorRole,
}

impl<M> Widget<M> for IconWidget {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, _response: &mut Response) {
        let theme = ui.theme();
        let size = match self.size {
            IconSize::Body => theme.text_style(TextRole::Body).size,
            IconSize::Toolbar => theme.theme.controls.toolbar.glyph_size,
        };
        let color = self.color.into();
        let style = ui.style_mut(node);
        if style.size.width == Dimension::auto() {
            style.size.width = Dimension::length(size);
        }
        if style.size.height == Dimension::auto() {
            style.size.height = Dimension::length(size);
        }
        style.flex_shrink = 0.0;
        ui.node_mut(node).role = Role::Image;
        ui.paint(node, PaintOp::Icon { icon: self.icon, weight: self.weight, size, color });
    }
}

/// Cross-axis alignment of children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

/// Main-axis distribution of children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

/// The builder of one widget. See the module docs.
pub struct Builder<'u, M, W: Widget<M> = Element> {
    ui: &'u mut Ui<M>,
    node: NodeId,
    widget: W,
    on_click: Option<M>,
    on_long_press: Option<M>,
    on_double_click: Option<M>,
    on_dismiss: Option<M>,
    response: Option<Response>,
    done: bool,
}

impl<'u, M, W: Widget<M>> Builder<'u, M, W> {
    /// Wraps a node made with [`Ui::add_node`] (for control authors).
    pub fn new(ui: &'u mut Ui<M>, node: NodeId, widget: W) -> Self {
        Self {
            ui,
            node,
            widget,
            on_click: None,
            on_long_press: None,
            on_double_click: None,
            on_dismiss: None,
            response: None,
            done: false,
        }
    }

    /// The widget's key (its path id).
    pub fn id(&self) -> KeyId {
        self.ui.node_key(self.node)
    }

    pub fn node(&self) -> NodeId {
        self.node
    }

    /// The `Ui`, for control authors.
    pub fn ui(&mut self) -> &mut Ui<M> {
        self.ui
    }

    /// The widget, for control authors.
    pub fn widget_mut(&mut self) -> &mut W {
        &mut self.widget
    }

    fn style(&mut self) -> &mut taffy::Style {
        self.ui.style_mut(self.node)
    }

    fn finish(&mut self) {
        if self.done {
            return;
        }
        self.done = true;
        let key = self.ui.node_key(self.node);
        let node = self.ui.node(self.node);
        let enabled = node.enabled;
        let bounce = node.bounce;
        let mut events = self.ui.take_events(key);
        if !enabled {
            events = Events::default();
        }
        let focused = self.ui.focused() == Some(key);
        let (rect, hovered, pressed) = match self.ui.state(key) {
            Some(s) => (s.rect(), s.is_hovered(), s.is_pressed()),
            None => (Rect::default(), false, false),
        };
        let mut response = Response { key, rect, hovered, pressed, focused, enabled, events };
        self.widget.finish(self.ui, self.node, &mut response);

        if response.press_began() && bounce && self.ui.theme().theme.controls.buttons.click_bounce {
            let bounce_motion = self.ui.motion(MotionToken::BounceClick);
            let peak = self.ui.theme().motion.bounce_scale - 1.0;
            if let Motion::Spring(spring) = bounce_motion
                && peak > 0.0
            {
                let state = self.ui.node_state(self.node);
                state.bounce.fling(spring.velocity_for_peak(peak), spring);
                self.ui.mark_animating();
            }
        }
        if response.clicked()
            && let Some(msg) = self.on_click.take()
        {
            self.ui.send(msg);
        }
        if response.long_pressed()
            && let Some(msg) = self.on_long_press.take()
        {
            self.ui.send(msg);
        }
        if response.double_clicked()
            && let Some(msg) = self.on_double_click.take()
        {
            self.ui.send(msg);
        }
        if response.dismissed()
            && let Some(msg) = self.on_dismiss.take()
        {
            self.ui.send(msg);
        }
        self.response = Some(response);
    }

    // -------------------------------------------------------------------------------------------
    // Terminal methods

    /// Finishes the widget; true if it was clicked (or activated from the keyboard).
    pub fn clicked(mut self) -> bool {
        self.finish();
        self.response.as_ref().is_some_and(Response::clicked)
    }

    /// Finishes the widget and returns everything it saw.
    pub fn response(mut self) -> Response {
        self.finish();
        self.response.take().unwrap_or_default()
    }

    // -------------------------------------------------------------------------------------------
    // Messages

    /// Pushes `msg` when clicked.
    pub fn on_click(mut self, msg: M) -> Self {
        self.on_click = Some(msg);
        self.ui.node_mut(self.node).sense |= Sense::CLICK | Sense::FOCUS;
        self
    }

    /// Pushes `msg` on a long press (the click is then skipped).
    pub fn on_long_press(mut self, msg: M) -> Self {
        self.on_long_press = Some(msg);
        self.ui.node_mut(self.node).sense |= Sense::CLICK;
        self
    }

    pub fn on_double_click(mut self, msg: M) -> Self {
        self.on_double_click = Some(msg);
        self.ui.node_mut(self.node).sense |= Sense::CLICK;
        self
    }

    /// Makes this a dismissable layer (popover, sheet, menu): Esc sends `msg` and Tab stays
    /// inside it while it is the topmost one.
    pub fn on_dismiss(mut self, msg: M) -> Self {
        self.on_dismiss = Some(msg);
        self.ui.node_mut(self.node).dismissable = true;
        self
    }

    // -------------------------------------------------------------------------------------------
    // Behaviour

    /// Which input the widget takes.
    pub fn sense(self, sense: Sense) -> Self {
        self.ui.node_mut(self.node).sense |= sense;
        self
    }

    /// Takes keyboard focus with Tab.
    pub fn focusable(self) -> Self {
        self.sense(Sense::FOCUS)
    }

    /// A disabled widget takes no input and is dimmed (`controls.buttons.disabled_opacity`).
    pub fn enabled(self, enabled: bool) -> Self {
        let dim = self.ui.theme().theme.controls.buttons.disabled_opacity;
        let n = self.ui.node_mut(self.node);
        n.enabled = enabled;
        if !enabled {
            n.opacity = dim;
        }
        self
    }

    /// Draws the widget and its content at `opacity` (0 to 1) of their own.
    pub fn opacity(self, opacity: f32) -> Self {
        self.ui.node_mut(self.node).opacity = opacity.clamp(0.0, 1.0);
        self
    }

    /// Makes this a dismissable layer without a message (check [`Response::dismissed`]).
    pub fn dismissable(self) -> Self {
        self.ui.node_mut(self.node).dismissable = true;
        self
    }

    /// Makes this a dismissable layer that a press outside it also dismisses (menus,
    /// popovers; not sheets or alerts). The press that dismisses it does nothing else.
    pub fn light_dismiss(self) -> Self {
        let node = self.ui.node_mut(self.node);
        node.dismissable = true;
        node.light_dismiss = true;
        node.sense |= Sense::HOVER;
        self
    }

    /// The hover shine (`controls.hover_shine`, see [`crate::Shine`]).
    pub fn shine(self, mode: crate::node::Shine) -> Self {
        self.ui.node_mut(self.node).shine = Some(mode);
        self
    }

    /// No glass shine on hover (address and search fields, long pills): the glass keeps its
    /// plain rim. Glass wider than `controls.hover_shine.max_width` never shines anyway; in
    /// Flat mode the ordinary hover fill stays.
    pub fn no_shine(self) -> Self {
        self.ui.node_mut(self.node).no_shine = true;
        self
    }

    /// Swells briefly (`motion.bounce_click`) when pressed: buttons.
    pub fn bounce(self) -> Self {
        self.ui.node_mut(self.node).bounce = true;
        self
    }

    /// How the widget enters and leaves the build.
    pub fn transition(self, transition: Transition) -> Self {
        let node = self.node;
        self.ui.set_transition(node, transition);
        self
    }

    /// Its children split off each other like glass: a new child emerges from its neighbour
    /// (and a removed one slides back into it); the others and the container's own frame
    /// follow (`motion.split`). For a row of glass buttons in a glass container (`.container`)
    /// where one button turning into two should look like one shape splitting. Glass groups do
    /// this by themselves. Reduce Motion: at once.
    pub fn splits(self) -> Self {
        crate::controls::common::split_children(self.ui, self.node);
        self
    }

    /// Children of this container slide to their new places with `motion.layout`.
    pub fn animate_layout(self) -> Self {
        self.ui.node_mut(self.node).animate_layout = true;
        self
    }

    /// Like [`Self::animate_layout`], with `motion` instead of `motion.layout`.
    pub fn animate_layout_with(self, motion: MotionToken) -> Self {
        let node = self.ui.node_mut(self.node);
        node.animate_layout = true;
        node.layout_motion = Some(motion);
        self
    }

    /// In an `animate_layout` container: at its place at once this frame (it follows the
    /// pointer while dragged); without the flag it slides on from there.
    pub fn snap_layout(self) -> Self {
        self.ui.node_mut(self.node).snap_layout = true;
        self
    }

    /// Clips children to the outline.
    pub fn clip(self) -> Self {
        self.ui.node_mut(self.node).clip = true;
        self
    }

    pub fn role(self, role: Role) -> Self {
        self.ui.node_mut(self.node).role = role;
        self
    }

    /// Adds children (for widgets that hold content, like a button with a label).
    pub fn children(self, f: impl FnOnce(&mut Ui<M>)) -> Self {
        let node = self.node;
        self.ui.with_parent(node, f);
        self
    }

    // -------------------------------------------------------------------------------------------
    // Look

    /// Draws the widget as glass at `level` ([`Level::CHROME`] or [`Level::FLOATING`]).
    pub fn glass(self, level: Level) -> Self {
        let n = match level {
            Level::Glass(n) => n,
            Level::Content => 1,
            Level::Overlay => crate::draw::MAX_GLASS_LEVEL,
        };
        let spec = self.ui.node(self.node).glass.unwrap_or_else(|| GlassSpec::new(n));
        self.ui.node_mut(self.node).glass = Some(GlassSpec { level: n, ..spec });
        self
    }

    /// Content over media (captions on a video, a cover on black): it and its children take the
    /// dark face's colours (light text), whatever the appearance.
    pub fn over_media(self) -> Self {
        self.ui.node_mut(self.node).over_media = true;
        self
    }

    /// Its small glass does not flip light or dark with the backdrop: it keeps the face of the
    /// app's appearance (light glass in light mode, dark in dark mode) and what is drawn on it
    /// takes that face's colours.
    pub fn glass_appearance(self) -> Self {
        self.ui.node_mut(self.node).glass_appearance = true;
        self
    }

    /// Its glass shows the light (`true`) or dark face whatever the app's scheme: a private
    /// start page in a dark-forced window keeps its search field in the user's appearance.
    pub fn fixed_face(self, light: bool) -> Self {
        self.ui.node_mut(self.node).glass_face = Some(light);
        self
    }

    /// The glass inside this node (its own included) samples only what lies inside its area:
    /// the blur and the refraction repeat its edge instead of reaching past it. For bars beside
    /// the page (toolbar, tab bar, docked sidebar): their glass shows the bar, never the page.
    /// Floating glass (popovers, menus) is not affected.
    pub fn backdrop_clip(self) -> Self {
        self.ui.node_mut(self.node).backdrop_clip = true;
        self
    }

    /// Clear glass (only over media).
    pub fn clear_glass(self) -> Self {
        if let Some(g) = &mut self.ui.node_mut(self.node).glass {
            g.variant = Variant::Clear;
        }
        self
    }

    /// A progressive blur instead of glass ([`Variant::Frost`]): a flat strip with no rim,
    /// edge or shadow whose blur is full at its top and gone at its bottom edge; its corner
    /// radius rounds the right corners only. Call after [`Builder::glass`].
    pub fn frost(self) -> Self {
        if let Some(g) = &mut self.ui.node_mut(self.node).glass {
            g.variant = Variant::Frost;
        }
        self
    }

    /// Tints the glass with a colour (prominent buttons: the accent). Call after
    /// [`Builder::glass`]. Flat mode fills with the tint instead.
    pub fn glass_tint(self, color: ColorRole) -> Self {
        if let Some(glass) = &mut self.ui.node_mut(self.node).glass {
            glass.tint = Some((color.into(), 1.0));
        }
        self
    }

    /// Tints the glass with any ink at `prominence` (0-1), e.g. black glass. Call after
    /// [`Builder::glass`].
    pub fn glass_tint_ink(self, ink: impl Into<Ink>, prominence: f32) -> Self {
        if let Some(glass) = &mut self.ui.node_mut(self.node).glass {
            glass.tint = Some((ink.into(), prominence.clamp(0.0, 1.0)));
        }
        self
    }

    /// The fill used for the glass in Flat mode.
    pub fn flat_fill(self, color: ColorRole) -> Self {
        if let Some(glass) = &mut self.ui.node_mut(self.node).glass {
            glass.flat = color;
        }
        self
    }

    /// Draws a layer above the content (popovers, tooltips) without glass.
    pub fn layer(self, level: Level) -> Self {
        self.ui.node_mut(self.node).layer = Some(level);
        self
    }

    /// Fills the outline.
    pub fn fill(self, color: ColorRole) -> Self {
        let color = color.into();
        let node = self.node;
        self.ui.paint(node, PaintOp::Fill { color, inset: 0.0 });
        self
    }

    /// Height and corner shape of a control size (spec §3.1).
    pub fn size(mut self, size: ControlSize) -> Self {
        let token = self.ui.theme().size(size);
        let corner = match size {
            ControlSize::Large | ControlSize::ExtraLarge => Corner::Capsule,
            _ => Corner::Radius(token.radius),
        };
        self.style().size.height = Dimension::length(token.height);
        self.ui.node_mut(self.node).corner = corner;
        self
    }

    /// The outline (what fills, glass and the focus ring follow).
    pub fn corner(self, corner: Corner) -> Self {
        self.ui.node_mut(self.node).corner = corner;
        self
    }

    pub fn capsule(self) -> Self {
        self.corner(Corner::Capsule)
    }

    pub fn circle(self) -> Self {
        self.corner(Corner::Circle)
    }

    // -------------------------------------------------------------------------------------------
    // Layout (raw numbers allowed here: pt)

    /// Takes a share of the free space.
    pub fn grow(mut self, share: f32) -> Self {
        self.style().flex_grow = share;
        self
    }

    pub fn shrink(mut self, share: f32) -> Self {
        self.style().flex_shrink = share;
        self
    }

    pub fn width(mut self, pt: f32) -> Self {
        self.style().size.width = Dimension::length(pt);
        self
    }

    pub fn height(mut self, pt: f32) -> Self {
        self.style().size.height = Dimension::length(pt);
        self
    }

    pub fn min_width(mut self, pt: f32) -> Self {
        self.style().min_size.width = LengthPercentageAuto::length(pt);
        self
    }

    pub fn max_width(mut self, pt: f32) -> Self {
        self.style().max_size.width = LengthPercentageAuto::length(pt);
        self
    }

    pub fn min_height(mut self, pt: f32) -> Self {
        self.style().min_size.height = LengthPercentageAuto::length(pt);
        self
    }

    pub fn max_height(mut self, pt: f32) -> Self {
        self.style().max_size.height = LengthPercentageAuto::length(pt);
        self
    }

    /// As wide as the parent.
    pub fn fill_width(mut self) -> Self {
        self.style().size.width = Dimension::percent(1.0);
        self
    }

    /// As tall as the parent.
    pub fn fill_height(mut self) -> Self {
        self.style().size.height = Dimension::percent(1.0);
        self
    }

    /// Space between children.
    pub fn gap(mut self, pt: f32) -> Self {
        self.style().gap =
            taffy::Size { width: LengthPercentage::length(pt), height: LengthPercentage::length(pt) };
        self
    }

    /// Space inside the edges.
    pub fn padding(mut self, pt: f32) -> Self {
        let p = LengthPercentage::length(pt);
        self.style().padding = taffy::Rect { left: p, right: p, top: p, bottom: p };
        self
    }

    pub fn padding_x(mut self, pt: f32) -> Self {
        let p = LengthPercentage::length(pt);
        let style = self.style();
        style.padding.left = p;
        style.padding.right = p;
        self
    }

    pub fn padding_y(mut self, pt: f32) -> Self {
        let p = LengthPercentage::length(pt);
        let style = self.style();
        style.padding.top = p;
        style.padding.bottom = p;
        self
    }

    /// Lays children out left to right.
    pub fn horizontal(mut self) -> Self {
        self.style().flex_direction = FlexDirection::Row;
        self
    }

    /// Lays children out top to bottom.
    pub fn vertical(mut self) -> Self {
        self.style().flex_direction = FlexDirection::Column;
        self
    }

    /// Cross-axis alignment of the children.
    pub fn align(mut self, align: Align) -> Self {
        self.style().align_items = match align {
            Align::Start => AlignItems::FLEX_START,
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::FLEX_END,
            Align::Stretch => AlignItems::STRETCH,
        };
        self
    }

    /// Main-axis distribution of the children.
    pub fn justify(mut self, justify: Justify) -> Self {
        self.style().justify_content = match justify {
            Justify::Start => JustifyContent::FLEX_START,
            Justify::Center => JustifyContent::CENTER,
            Justify::End => JustifyContent::FLEX_END,
            Justify::SpaceBetween => JustifyContent::SPACE_BETWEEN,
            Justify::SpaceAround => JustifyContent::SPACE_AROUND,
        };
        self
    }

    /// Lays the widget out on its own, with its top left at `pos` (window pt): popovers, menus.
    pub fn at(self, pos: [f32; 2]) -> Self {
        self.ui.node_mut(self.node).floating = Some(pos);
        self
    }

    /// Shifts the children (scroll views).
    pub fn scroll_offset(self, offset: [f32; 2]) -> Self {
        self.ui.node_mut(self.node).content_offset = [-offset[0], -offset[1]];
        self
    }
}

impl<M> Builder<'_, M, Label> {
    pub fn text_role(mut self, role: TextRole) -> Self {
        self.widget.role = role;
        self
    }

    pub fn color(mut self, color: ColorRole) -> Self {
        self.widget.color = color;
        self
    }

    pub fn secondary(self) -> Self {
        self.color(ColorRole::SecondaryLabel)
    }

    pub fn emphasized(mut self) -> Self {
        self.widget.emphasized = true;
        self
    }

    pub fn align_text(mut self, align: TextAlign) -> Self {
        self.widget.align = align;
        self
    }
}

impl<M> Builder<'_, M, IconWidget> {
    pub fn weight(mut self, weight: Weight) -> Self {
        self.widget.weight = weight;
        self
    }

    pub fn icon_size(mut self, size: IconSize) -> Self {
        self.widget.size = size;
        self
    }

    pub fn color(mut self, color: ColorRole) -> Self {
        self.widget.color = color;
        self
    }
}

impl<M, W: Widget<M>> Drop for Builder<'_, M, W> {
    fn drop(&mut self) {
        self.finish();
    }
}

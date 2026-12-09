//! Widget data stored in each layout node.

use axion_compositor::glyphon::{self, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight};
use axion_compositor::{Icon, IconWeight, Rect};

use crate::editor::Editor;
use crate::theme::{GlassLevel, Paint, TextStyle};
use axion_motion::{Animation, Transaction};
use glam::Vec2;

/// Identifies what a clickable widget does; the app decides what the ids mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActionId(pub u32);

/// Corner radius that makes a capsule or circle, whatever the size.
pub const CAPSULE: f32 = f32::INFINITY;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Background {
    None,
    Glass(GlassLevel),
    /// Glass tinted strongly with a colour (a primary button: still refracts and catches light).
    TintedGlass(GlassLevel, Paint),
    /// A solid fill with an opacity multiplier.
    Fill(Paint, f32),
    /// A fill with soft edges (blur radius in logical px) at an opacity: it is full over its
    /// inside and fades out over its edge. Menus use it as a plate on their glass, so the rows
    /// read cleanly while the glass at the edges still refracts.
    Soft(Paint, f32, f32),
}

/// A drop shadow below a filled widget (black, CSS-like offset and blur).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub offset_y: f32,
    pub blur: f32,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
}

pub struct Label {
    pub(crate) text: String,
    pub(crate) buffer: Buffer,
    pub style: TextStyle,
    pub paint: Paint,
    pub align: Align,
    /// How many lines the text may wrap onto (1 = never wraps; what does not fit ends in an
    /// ellipsis).
    pub(crate) max_lines: usize,
}

impl Label {
    /// The text shown.
    pub fn text(&self) -> &str {
        &self.text
    }
}

pub struct TextField {
    pub(crate) editor: Editor,
    pub(crate) buffer: Buffer,
    pub(crate) placeholder: Buffer,
    pub(crate) placeholder_text: String,
    pub style: TextStyle,
    pub paint: Paint,
    /// Horizontal scroll so the caret stays visible (logical px).
    pub(crate) scroll_x: f32,
    /// Shows bullets instead of the text and refuses copy/cut (passwords).
    pub(crate) secure: bool,
}

/// The bullet shown for each character of a secure field.
pub(crate) const BULLET: char = '•';

impl TextField {
    /// The text as displayed (bullets for secure fields).
    pub(crate) fn display_text(&self) -> String {
        if self.secure {
            BULLET.to_string().repeat(self.editor.text().chars().count())
        } else {
            self.editor.text().to_owned()
        }
    }

    /// Byte index in the displayed text for a byte index in the real text.
    pub(crate) fn display_index(&self, index: usize) -> usize {
        if self.secure { self.editor.text()[..index].chars().count() * BULLET.len_utf8() } else { index }
    }

    /// Byte index in the real text for a byte index in the displayed text.
    pub(crate) fn real_index(&self, index: usize) -> usize {
        if !self.secure {
            return index;
        }
        let chars = index / BULLET.len_utf8();
        self.editor.text().char_indices().nth(chars).map_or(self.editor.text().len(), |(i, _)| i)
    }
}

pub enum WidgetKind {
    Container,
    Label(Label),
    Icon {
        icon: Icon,
        weight: IconWeight,
        size: f32,
        paint: Paint,
    },
    TextField(TextField),
    /// A thin bar filled to `value` (0–1), e.g. page load progress.
    Progress {
        value: f32,
        paint: Paint,
    },
    /// An on/off switch (51×31, like iOS).
    Toggle {
        on: bool,
    },
    /// A horizontal slider with a value in 0–1. A `line` slider has no knob: a thin track
    /// that fills with the label colour and thickens while dragged (media progress, volume).
    Slider {
        value: f32,
        line: bool,
    },
    /// A segmented control: its children are the segments; the `selected` one sits on a pill
    /// that turns into a glass lens while held and can be slid to another segment.
    Segmented {
        selected: usize,
    },
    /// A texture scaled to cover the frame, cropped from the top (tab thumbnails, favicons).
    Image {
        view: Option<wgpu::TextureView>,
        size: (u32, u32),
        /// Only this part of the texture (0–1 coordinates), stretched over the frame.
        crop: Option<axion_compositor::Rect>,
    },
}

/// A button's hover label: what it does, plus the keymap action whose shortcut is appended
/// (resolved when the tooltip is shown, so remapped keys show up).
#[derive(Clone, Debug, PartialEq)]
pub struct Tooltip {
    pub label: String,
    pub action: Option<axion_config::Action>,
}

/// How a glass background is drawn without glass (flat mode). By default a card at the top
/// level and an inset inside another card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlatRole {
    #[default]
    Auto,
    /// Nothing: the widget only groups content that lies on the toolbar's surface.
    Bare,
    /// A field sunk into the surface it lies on (the address field on the toolbar).
    Field,
    /// A pill raised from a tinted strip (the open tab on the tab strip).
    Raised,
}

/// A plate that backs a glass widget (a [`Surface`](Widget::backing)): painted by the glass's own
/// node under the same transform as its glass, so it stays glued to the glass's edge through
/// swell, stretch, drag and drip growth. There is no way to add a plate as a *sibling* of
/// glass that moves with it; use this (or a plate child inside the glass).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Backing {
    /// A soft-edged plate under text (a menu's), `blur` logical px of softness.
    Soft { paint: Paint, opacity: f32, blur: f32 },
    /// A solid card with the glass's shape (a sheet under a popup, a calm card behind glass).
    Card { paint: Paint, opacity: f32 },
}

/// How far apart the members of a merge group still connect (logical px, from the config).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fillet {
    /// `glass.group_fillet`: buttons and tabs declared a group.
    Group,
    /// `glass.bridge_fillet`: a popover and the glass it flows out of.
    Bridge,
    /// `glass.lens_fillet`: a held knob's lens and its track.
    Lens,
    /// An explicit radius (tests and examples; app code uses the config keys).
    Px(f32),
}

/// A set of glass shapes that are allowed to flow into each other: popover and anchor, a
/// sheet and the glass it opens from, a knob lens and its track, a dragged tab and its bar.
/// Everything not in one group stays separate. Made by `Ui::new_merge_group`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MergeGroup {
    pub id: u32,
    pub fillet: Fillet,
}

pub struct Widget {
    pub kind: WidgetKind,
    pub background: Background,
    /// Logical pixels; [`CAPSULE`] for fully rounded ends.
    pub radius: f32,
    pub shadow: Option<Shadow>,
    /// Makes the widget clickable.
    pub action: Option<ActionId>,
    pub enabled: bool,
    /// Shows the hover/press highlight over the widget. Off for backdrops (a modal sheet's
    /// dimmed window): their highlight would cover the whole window and flash it whenever the
    /// pointer crosses a gap between the sheet's rows.
    pub feedback: bool,
    /// Draws the widget in its "on" state (e.g. the sidebar toggle while the sidebar is open).
    pub selected: bool,
    /// Fades the widget and everything inside it (0–1); glass loses blur, tint and light.
    pub opacity: f32,
    /// An icon's clockwise rotation in degrees (a chevron turning as a section folds).
    pub rotation: f32,
    /// Effect: scales the widget and everything in it about its centre (SwiftUI `scaleEffect`).
    /// Animated like the other effects when the widget [`participates`](Widget::participates).
    pub scale: f32,
    /// Effect: moves the widget and everything in it (logical px, SwiftUI `offset`).
    pub offset: Vec2,
    /// Effect: turns the positions of everything in the widget about its centre (degrees,
    /// clockwise; SwiftUI `rotationEffect`). Boxes stay axis-aligned: the compositor has no
    /// rotated quads.
    pub spin: f32,
    /// Implicit animation (SwiftUI `.animation(_, value:)`): the animation and the hash of the
    /// value; the widget's effects, layout frame and background paint animate with it when the
    /// hash differs from the one the node last saw.
    pub(crate) implicit: Option<(Animation, u64)>,
    /// Takes part in animation under the ambient transaction (`Ui::with_animation`) without an
    /// implicit animation of its own.
    pub(crate) animates: bool,
    /// The ambient transaction when the widget was added, kept until the next layout applies it.
    pub(crate) tx: Option<Transaction>,
    /// Draws the widget's own background (glass, fill, shadow) in this rectangle (absolute,
    /// logical px) instead of its layout frame — for animating glass without relayout.
    pub visual_frame: Option<Rect>,
    /// Glass drawn in its own level's pass (so it flows into that level's glass) but tinted
    /// as densely as this level: popovers that grow out of thin bar glass and carry text.
    pub glass_density: Option<GlassLevel>,
    /// A glass control without an action of its own (the pill around a slider) that is tinted
    /// like the glass buttons beside it, so a row of controls over a video reads as one.
    pub button_tint: bool,
    /// Pressing this glass (a long element: the address field, a tab) only grows it a little
    /// where it stands: it does not follow the pointer or stretch (iPadOS long press).
    pub press_in_place: bool,
    /// A backing plate glued to this glass (see [`Backing`]); drawn in glass mode only (flat
    /// mode paints the card itself).
    pub backing: Option<Backing>,
    /// The merge group of this glass (see [`MergeGroup`]). Glass only ever connects with the
    /// other members of its own group; with `None` it is a drop of its own, however close its
    /// neighbours are. Groups are declared with `Ui::new_merge_group`.
    pub merge_group: Option<MergeGroup>,
    /// Glass that only joins the other members of its group (a popover's bridge to its bar):
    /// it lies over their buttons, so the pointer passes through it (its children are still
    /// hit); it is no surface of its own (see `Ui::glass_at`); and it has no tint of its own,
    /// so across it the tint blends from the glass it joins.
    pub bridge: bool,
    /// How a glass background is drawn in flat mode (see [`FlatRole`]); ignored with glass.
    pub flat_role: FlatRole,
    /// Glass that is one element (the toolbar's nav capsule, the address field): pressing any
    /// button in it turns the whole glass into one lens that swells, follows the pointer and
    /// stretches, carrying all its content along, instead of the button becoming a lens of
    /// its own.
    pub press_whole: bool,
    /// Lights up under the pointer. Off for glass buttons that are pure glass (the media
    /// player's circles): their only feedback is their lens when pressed.
    pub hover_fill: bool,
    /// Children are drawn only inside this widget's frame (scrolling lists).
    pub clip: bool,
    /// A line slider's track thickness at rest (logical px); `None` is the default thin line.
    /// The widget's own frame (its height) is what grabs the pointer, not the track.
    pub track: Option<f32>,
    /// Shown in a glass label after the pointer rests on the widget (see `Ui::hovered_tooltip`).
    pub tooltip: Option<Tooltip>,
    /// The pointer passes through this widget and everything inside it (a tab that is closing).
    pub passthrough: bool,
    /// This widget is a popup layer (a menu, a popover, a dropdown, a dialog): while it is open
    /// it covers the glass sheets painted before it (see [`Widget::popup_cover`]). Toasts and
    /// tooltips are not popups.
    pub popup: Popup,
    /// A glass sheet (History, Settings…): while a popup is open over it, it turns into a calm
    /// solid card (or dims, or stays, by `glass.sheet_under_popup`), and so does the glass
    /// inside it.
    pub popup_cover: bool,
    /// Pressing it leaves the keyboard focus where it is (a row of the list under a text field:
    /// the field keeps its caret and the list, which closes with the focus, stays until the click
    /// is done).
    pub keeps_focus: bool,
    /// Floats above the bars (a popover's card): never part of the window's own chrome, so a press
    /// on it is never the start of a window move.
    pub overlay: bool,
    /// Explicit identity (see [`Widget::id`]).
    pub(crate) state_id: Option<u64>,
    /// Absolute frame in logical pixels, updated by layout.
    pub(crate) frame: Rect,
}

/// Whether a widget is a popup layer, and if so whether it still counts as open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Popup {
    /// Not a popup.
    #[default]
    None,
    /// A popup: it covers the sheets below it while it is shown.
    Open,
    /// A popup on its way out: shown still, but the sheets below it already come back.
    Closing,
}

impl Widget {
    fn new(kind: WidgetKind) -> Self {
        Self {
            kind,
            background: Background::None,
            radius: 0.0,
            shadow: None,
            action: None,
            enabled: true,
            feedback: true,
            selected: false,
            opacity: 1.0,
            rotation: 0.0,
            scale: 1.0,
            offset: Vec2::ZERO,
            spin: 0.0,
            implicit: None,
            animates: false,
            tx: None,
            visual_frame: None,
            glass_density: None,
            button_tint: false,
            press_in_place: false,
            backing: None,
            merge_group: None,
            bridge: false,
            flat_role: FlatRole::Auto,
            press_whole: false,
            hover_fill: true,
            clip: false,
            track: None,
            tooltip: None,
            passthrough: false,
            popup: Popup::None,
            popup_cover: false,
            keeps_focus: false,
            overlay: false,
            state_id: None,
            frame: Rect::default(),
        }
    }

    /// Gives the widget an identity (SwiftUI's `.id`): the animation and gesture state kept for
    /// it (see [`StateKey`]) follows it across rebuilds of the tree, whatever its position among
    /// its siblings. Without one, the position among the siblings that have no id is the identity.
    pub fn id(mut self, key: impl std::hash::Hash) -> Self {
        let mut h = std::hash::DefaultHasher::new();
        key.hash(&mut h);
        self.state_id = Some(std::hash::Hasher::finish(&h));
        self
    }

    /// SwiftUI's `.animation(_, value:)`: while `value` is unchanged between rebuilds the widget
    /// follows the ambient transaction; when it changes, the widget's animatable properties
    /// (opacity, scale, offset, rotation, layout frame, background paint) and those of its
    /// subtree that take part animate with `animation`, from where they are, keeping their
    /// velocity if they were already moving. Needs [`Widget::id`] (or a stable position) so the
    /// running animation is found again after a rebuild.
    pub fn animation(mut self, animation: Animation, value: impl std::hash::Hash) -> Self {
        let mut h = std::hash::DefaultHasher::new();
        value.hash(&mut h);
        self.implicit = Some((animation, std::hash::Hasher::finish(&h)));
        self
    }

    /// The widget's effect properties animate under the ambient transaction (`Ui::with_animation`),
    /// as every SwiftUI view's do, without an implicit animation of their own.
    pub fn animates(mut self) -> Self {
        self.animates = true;
        self
    }

    /// Whether the widget's effect properties are animated (they have a record in the state store).
    pub fn participates(&self) -> bool {
        self.implicit.is_some() || self.animates
    }

    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    pub fn with_scale_effect(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub fn with_offset_effect(mut self, offset: Vec2) -> Self {
        self.offset = offset;
        self
    }

    pub fn with_rotation_effect(mut self, degrees: f32) -> Self {
        self.spin = degrees;
        self
    }

    pub fn container() -> Self {
        Self::new(WidgetKind::Container)
    }

    pub fn icon(icon: Icon, size: f32) -> Self {
        Self::new(WidgetKind::Icon { icon, weight: IconWeight::Regular, size, paint: Paint::Label })
    }

    pub fn toggle(on: bool) -> Self {
        Self::new(WidgetKind::Toggle { on })
    }

    /// A segmented control (see [`WidgetKind::Segmented`]); add the segments as children.
    pub fn segmented(selected: usize) -> Self {
        Self::new(WidgetKind::Segmented { selected })
    }

    pub fn slider(value: f32) -> Self {
        Self::new(WidgetKind::Slider { value: value.clamp(0.0, 1.0), line: false })
    }

    /// A knobless line slider (see [`WidgetKind::Slider`]).
    pub fn line_slider(value: f32) -> Self {
        Self::new(WidgetKind::Slider { value: value.clamp(0.0, 1.0), line: true })
    }

    pub fn image() -> Self {
        Self::new(WidgetKind::Image { view: None, size: (1, 1), crop: None })
    }

    pub fn progress(paint: Paint) -> Self {
        Self::new(WidgetKind::Progress { value: 0.0, paint })
    }

    pub(crate) fn label(
        fonts: &mut FontSystem,
        family: &str,
        scale: f32,
        text: &str,
        style: TextStyle,
    ) -> Self {
        let mut buffer = new_buffer(fonts, style, scale);
        buffer.set_ellipsize(glyphon::cosmic_text::Ellipsize::End(
            glyphon::cosmic_text::EllipsizeHeightLimit::Lines(1),
        ));
        set_buffer_text(&mut buffer, fonts, family, text, style, Align::Start);
        Self::new(WidgetKind::Label(Label {
            max_lines: 1,
            text: text.to_owned(),
            buffer,
            style,
            paint: Paint::Label,
            align: Align::Start,
        }))
    }

    pub(crate) fn text_field(
        fonts: &mut FontSystem,
        family: &str,
        scale: f32,
        placeholder: &str,
        style: TextStyle,
    ) -> Self {
        let buffer = new_buffer(fonts, style, scale);
        let mut placeholder_buffer = new_buffer(fonts, style, scale);
        set_buffer_text(&mut placeholder_buffer, fonts, family, placeholder, style, Align::Start);
        Self::new(WidgetKind::TextField(TextField {
            editor: Editor::default(),
            buffer,
            placeholder: placeholder_buffer,
            placeholder_text: placeholder.to_owned(),
            style,
            paint: Paint::Label,
            scroll_x: 0.0,
            secure: false,
        }))
    }

    pub fn with_background(mut self, background: Background) -> Self {
        self.background = background;
        self
    }

    /// See [`Widget::popup`].
    pub fn as_popup(mut self) -> Self {
        self.popup = Popup::Open;
        self
    }

    /// See [`Widget::popup_cover`].
    pub fn with_popup_cover(mut self) -> Self {
        self.popup_cover = true;
        self
    }

    /// See [`Widget::button_tint`].
    pub fn with_button_tint(mut self) -> Self {
        self.button_tint = true;
        self
    }

    /// See [`Widget::glass_density`].
    pub fn with_glass_density(mut self, level: GlassLevel) -> Self {
        self.glass_density = Some(level);
        self
    }

    /// See [`Widget::press_in_place`].
    pub fn pressing_in_place(mut self) -> Self {
        self.press_in_place = true;
        self
    }

    /// See [`Widget::backing`].
    pub fn with_backing(mut self, backing: Backing) -> Self {
        self.backing = Some(backing);
        self
    }

    /// See [`Widget::merge_group`].
    pub fn with_merge_group(mut self, group: MergeGroup) -> Self {
        self.merge_group = Some(group);
        self
    }

    /// See [`Widget::flat_role`].
    pub fn with_flat_role(mut self, role: FlatRole) -> Self {
        self.flat_role = role;
        self
    }

    /// See [`Widget::overlay`].
    pub fn as_overlay(mut self) -> Self {
        self.overlay = true;
        self
    }

    /// See [`Widget::keeps_focus`].
    pub fn keeping_focus(mut self) -> Self {
        self.keeps_focus = true;
        self
    }

    /// See [`Widget::bridge`].
    pub fn as_bridge(mut self) -> Self {
        self.bridge = true;
        self
    }

    /// See [`Widget::press_whole`].
    pub fn pressed_whole(mut self) -> Self {
        self.press_whole = true;
        self
    }

    /// See [`Widget::tooltip`].
    pub fn with_tooltip(mut self, label: &str, action: Option<axion_config::Action>) -> Self {
        self.tooltip = Some(Tooltip { label: label.to_owned(), action });
        self
    }

    /// See [`Widget::hover_fill`].
    pub fn without_hover_fill(mut self) -> Self {
        self.hover_fill = false;
        self
    }

    /// A line slider's track thickness at rest (logical px); it swells while dragged.
    pub fn with_track(mut self, thickness: f32) -> Self {
        self.track = Some(thickness.max(1.0));
        self
    }

    pub fn with_clip(mut self) -> Self {
        self.clip = true;
        self
    }

    pub fn with_radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub fn with_shadow(mut self, shadow: Shadow) -> Self {
        self.shadow = Some(shadow);
        self
    }

    pub fn with_action(mut self, action: ActionId) -> Self {
        self.action = Some(action);
        self
    }

    /// Clickable without a hover/press highlight (see [`Widget::feedback`]).
    pub fn without_feedback(mut self) -> Self {
        self.feedback = false;
        self
    }

    pub fn with_paint(mut self, paint: Paint) -> Self {
        self.set_paint(paint);
        self
    }

    /// Recolours text, icons and progress bars.
    pub fn set_paint(&mut self, paint: Paint) {
        match &mut self.kind {
            WidgetKind::Label(l) => l.paint = paint,
            WidgetKind::Icon { paint: p, .. } | WidgetKind::Progress { paint: p, .. } => *p = paint,
            WidgetKind::TextField(f) => f.paint = paint,
            WidgetKind::Container
            | WidgetKind::Image { .. }
            | WidgetKind::Toggle { .. }
            | WidgetKind::Segmented { .. }
            | WidgetKind::Slider { .. } => {}
        }
    }

    /// Swaps the icon of an icon widget (e.g. reload ↔ stop).
    pub fn set_icon(&mut self, new: Icon) {
        if let WidgetKind::Icon { icon, .. } = &mut self.kind {
            *icon = new;
        }
    }

    /// The icon in the weight a player's transport buttons use: play, pause, previous and next
    /// are solid shapes, every other icon keeps the theme's weight.
    pub fn with_transport_weight(self) -> Self {
        let solid = matches!(&self.kind, WidgetKind::Icon { icon, .. } if matches!(*icon, Icon::Play | Icon::Pause | Icon::Previous | Icon::Next));
        if solid { self.with_icon_weight(IconWeight::Fill) } else { self }
    }

    pub fn with_icon_weight(mut self, weight: IconWeight) -> Self {
        if let WidgetKind::Icon { weight: w, .. } = &mut self.kind {
            *w = weight;
        }
        self
    }

    /// The widget's absolute frame in logical pixels, as of the last layout.
    pub fn frame(&self) -> Rect {
        self.frame
    }

    pub(crate) fn is_focusable(&self) -> bool {
        self.enabled && matches!(self.kind, WidgetKind::TextField(_))
    }
}

pub(crate) fn new_buffer(fonts: &mut FontSystem, style: TextStyle, scale: f32) -> Buffer {
    let (size, line, _) = style.metrics();
    let mut buffer = Buffer::new(fonts, Metrics::new(size * scale, line * scale));
    buffer.set_wrap(glyphon::Wrap::None);
    buffer
}

pub(crate) fn set_buffer_text(
    buffer: &mut Buffer,
    fonts: &mut FontSystem,
    family: &str,
    text: &str,
    style: TextStyle,
    align: Align,
) {
    let (_, _, weight) = style.metrics();
    let text = if style == TextStyle::Caption { text.to_uppercase() } else { text.to_owned() };
    let family = if style == TextStyle::Mono { Family::Monospace } else { Family::Name(family) };
    let attrs = Attrs::new().family(family).weight(Weight(weight));
    let align = match align {
        Align::Start => None,
        Align::Center => Some(glyphon::cosmic_text::Align::Center),
    };
    buffer.set_text(&text, &attrs, Shaping::Advanced, align);
    buffer.shape_until_scroll(fonts, false);
}

/// The lines a label's text breaks into at `width` (physical px): greedy, at spaces. A word
/// wider than the width stays on its own line (and is clipped). `buffer` is used for measuring
/// and left holding some line.
pub(crate) fn break_lines(
    buffer: &mut Buffer,
    fonts: &mut FontSystem,
    family: &str,
    label: (&str, TextStyle, Align),
    width: f32,
) -> Vec<String> {
    let (text, style, align) = label;
    let mut fits = |candidate: &str| {
        set_buffer_text(buffer, fonts, family, candidate, style, align);
        measure(buffer).0 <= width
    };
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current = word.to_owned();
            continue;
        }
        let candidate = format!("{current} {word}");
        if fits(&candidate) {
            current = candidate;
        } else {
            lines.push(std::mem::replace(&mut current, word.to_owned()));
        }
    }
    lines.push(current);
    lines
}

/// Shows a wrapping label's text broken to `width` (physical px) over at most its `max_lines`
/// (the last ends in an ellipsis when text is left over). Returns the text's size and whether
/// it all fit.
pub(crate) fn layout_wrapped(
    label: &mut Label,
    fonts: &mut FontSystem,
    family: &str,
    width: Option<f32>,
) -> ((f32, f32), bool) {
    let (style, align) = (label.style, label.align);
    set_buffer_text(&mut label.buffer, fonts, family, &label.text, style, align);
    let natural = measure(&label.buffer);
    let Some(width) = width.filter(|w| natural.0 > *w) else { return (natural, true) };
    let mut lines = break_lines(&mut label.buffer, fonts, family, (&label.text, style, align), width);
    let fit = lines.len() <= label.max_lines;
    if !fit {
        let mut rest = lines.split_off(label.max_lines - 1).join(" ");
        loop {
            set_buffer_text(&mut label.buffer, fonts, family, &format!("{rest}…"), style, align);
            if measure(&label.buffer).0 <= width || rest.is_empty() {
                break;
            }
            rest.pop();
            rest = rest.trim_end().to_owned();
        }
        lines.push(format!("{rest}…"));
    }
    set_buffer_text(&mut label.buffer, fonts, family, &lines.join("\n"), style, align);
    (measure(&label.buffer), fit)
}

/// Width and height of shaped text, in the buffer's (physical) units.
pub(crate) fn measure(buffer: &Buffer) -> (f32, f32) {
    let mut width: f32 = 0.0;
    let mut height: f32 = 0.0;
    for run in buffer.layout_runs() {
        width = width.max(run.line_w);
        height = height.max(run.line_top + run.line_height);
    }
    (width, height.max(buffer.metrics().line_height))
}

/// x position (buffer units) of the caret before byte `index`.
pub(crate) fn caret_x(buffer: &Buffer, index: usize) -> f32 {
    let Some(run) = buffer.layout_runs().next() else { return 0.0 };
    for glyph in run.glyphs {
        if glyph.start >= index {
            return glyph.x;
        }
    }
    run.line_w
}

/// Byte index closest to x (buffer units).
pub(crate) fn index_at(buffer: &Buffer, x: f32) -> usize {
    let Some(run) = buffer.layout_runs().next() else { return 0 };
    for glyph in run.glyphs {
        if x < glyph.x + glyph.w / 2.0 {
            return glyph.start;
        }
    }
    run.text.len()
}

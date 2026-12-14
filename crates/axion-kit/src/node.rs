//! The tree of one build: an arena of [`Node`]s linked as first child / next sibling, plus the
//! paint ops and text they refer to. Everything is cleared (not freed) before each build, so a
//! steady-state rebuild allocates nothing.

use axion_glass::{Arrow, Rect, Variant};
use axion_icons::{Icon, Weight};

use crate::draw::Level;
use crate::key::KeyId;
use crate::theme::{ColorRole, TextRole};
use crate::transition::Transition;

/// "No node" in the arena's links.
pub(crate) const NIL: u32 = u32::MAX;

/// A node of the current build (an index into the arena).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub(crate) u32);

/// What input a node takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Sense(u8);

impl Sense {
    pub const NONE: Sense = Sense(0);
    /// Gets hover state (also while a descendant is hovered).
    pub const HOVER: Sense = Sense(1);
    /// Gets presses and clicks (implies hover).
    pub const CLICK: Sense = Sense(1 | 2);
    /// Takes keyboard focus (Tab) and is activated by the activate keys.
    pub const FOCUS: Sense = Sense(4);
    /// Gets drag movement while pressed.
    pub const DRAG: Sense = Sense(1 | 2 | 8);
    /// Gets scroll-wheel and touchpad scrolling.
    pub const SCROLL: Sense = Sense(1 | 16);
    /// A text input: focusable and clickable, and the activate keys (Space, Enter) reach it as
    /// keys instead of clicking it.
    pub const TEXT: Sense = Sense(1 | 2 | 4 | 32);

    pub const fn contains(self, other: Sense) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub(crate) const fn hits(self) -> bool {
        self.0 & (1 | 2 | 8 | 16) != 0
    }
}

impl std::ops::BitOr for Sense {
    type Output = Sense;
    fn bitor(self, rhs: Sense) -> Sense {
        Sense(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for Sense {
    fn bitor_assign(&mut self, rhs: Sense) {
        self.0 |= rhs.0;
    }
}

/// The outline of a node: what fills, glass, clipping and the focus ring follow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Corner {
    #[default]
    Square,
    /// Continuous corners of this radius (pt).
    Radius(f32),
    /// Fully rounded short sides.
    Capsule,
    /// A circle in the shorter side.
    Circle,
}

impl Corner {
    /// The radius for a box of `w` × `h`, in the box's units.
    pub fn radius(self, w: f32, h: f32) -> f32 {
        let half = 0.5 * w.min(h).max(0.0);
        match self {
            Corner::Square => 0.0,
            Corner::Radius(r) => r.clamp(0.0, half),
            Corner::Capsule | Corner::Circle => half,
        }
    }
}

/// A paint colour. A [`ColorRole`] is resolved when the draw list is made, against the surface
/// it lands on: content on small glass that flipped light or dark takes the colours of that face
/// (see [`crate::Ui::sync_glass_faces`]). A raw colour is drawn as given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    /// A theme colour with its alpha multiplied by the factor.
    Role(ColorRole, f32),
    /// Straight sRGB.
    Rgba([f32; 4]),
}

impl Ink {
    /// The ink at `opacity` times its own alpha.
    pub fn opacity(self, opacity: f32) -> Ink {
        match self {
            Ink::Role(role, a) => Ink::Role(role, a * opacity),
            Ink::Rgba([r, g, b, a]) => Ink::Rgba([r, g, b, a * opacity]),
        }
    }
}

impl From<ColorRole> for Ink {
    fn from(role: ColorRole) -> Self {
        Ink::Role(role, 1.0)
    }
}

impl From<[f32; 4]> for Ink {
    fn from(color: [f32; 4]) -> Self {
        Ink::Rgba(color)
    }
}

/// A node drawn as glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassSpec {
    /// The glass level (1: toolbar and other chrome; 2: popovers, menus, sheets).
    pub level: u8,
    pub variant: Variant,
    /// Tint (its alpha is ignored) and prominence. Flat mode mixes the fill toward it by the
    /// prominence.
    pub tint: Option<(Ink, f32)>,
    /// The solid fill used instead in Flat mode.
    pub flat: ColorRole,
}

impl GlassSpec {
    pub fn new(level: u8) -> Self {
        let flat = if level <= 1 { ColorRole::Fill2 } else { ColorRole::ContentBackground };
        Self { level, variant: Variant::Regular, tint: None, flat }
    }
}

/// The hover feedback of a control: on glass the shine (`controls.hover_shine`, a soft light
/// under the pointer that follows it); without glass, and in Flat mode, a soft fill in its shape
/// (`controls.hover_fill`). Fades in on enter and out on leave, stays as it is while pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shine {
    /// On the node's own shape: its glass lights up around the pointer (Liquid Glass);
    /// otherwise the ordinary hover fill.
    Own,
    /// A cell lying on glass (toolbar group cells, segments): the glass it lies on lights up
    /// around the pointer; without glass (Flat mode) the hover fill of the cell.
    Container,
}

/// Horizontal placement of text in its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
}

/// One thing a node draws, relative to its box. Colours are [`Ink`]s; the node's opacity
/// is applied when the [`crate::DrawList`] is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaintOp {
    /// Fills the node's outline, shrunk by `inset` (pt).
    Fill { color: Ink, inset: f32 },
    /// Strokes the outline (centred on it after shrinking by `inset`).
    Stroke { color: Ink, width: f32, inset: f32 },
    /// The node's text (see [`crate::Ui::label`]): a range of the arena's text.
    Text { start: u32, end: u32, role: TextRole, emphasized: bool, color: Ink, align: TextAlign },
    /// An icon centred in the node, `size` pt square.
    Icon { icon: Icon, weight: Weight, size: f32, color: Ink },
    /// An icon like `Icon`, turned `degrees` clockwise about its centre (quantized).
    IconTurned { icon: Icon, weight: Weight, size: f32, color: Ink, degrees: f32 },
    /// An image registered with the compositor (favicons, thumbnails), filling the outline.
    Image { id: u64, opacity: f32 },
    /// Part of a registered image filling the outline: `uv` is that part, in 0–1 of the image
    /// (see `controls::picture` for cover-fitted thumbnails and letterboxed video).
    ImagePart { id: u64, opacity: f32, uv: Rect },
    /// A soft shadow under the outline.
    Shadow { offset_y: f32, blur: f32, color: Ink },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct OpSlot {
    pub op: PaintOp,
    pub next: u32,
}

/// What decides a leaf's size besides its style.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Measure {
    #[default]
    None,
    Text {
        start: u32,
        end: u32,
        role: TextRole,
        emphasized: bool,
        hash: u64,
    },
}

/// Accessibility role (see [`crate::a11y`]: the tree for screen readers is built from it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Role {
    /// A layout box: left out of the accessibility tree unless it is named, takes input or is
    /// a dismissable layer (then a button or a dialog).
    #[default]
    Group,
    Button,
    Label,
    Image,
    /// A switch (on or off).
    Toggle,
    CheckBox,
    /// One choice of a group (a picture card, a segment): chosen or not.
    Radio,
    RadioGroup,
    Slider,
    TextInput,
    Menu,
    MenuItem,
    Dialog,
    /// A dialog that asks for a decision (alerts).
    Alert,
    Toolbar,
    TabList,
    Tab,
    List,
    ListItem,
    Link,
    Heading,
    /// A live status line (see [`crate::Ui::announcement`]).
    Status,
    Progress,
    Custom,
}

#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub key: KeyId,
    /// This node's own key segment in the arena's key text.
    pub key_seg: (u32, u32),
    pub parent: u32,
    pub first_child: u32,
    pub last_child: u32,
    pub next_sibling: u32,
    /// Running number for auto keys among the children.
    pub auto_count: u32,
    pub role: Role,
    /// Name, value and states for assistive technologies.
    pub a11y: crate::a11y::A11y,
    pub style: taffy::Style,
    pub sense: Sense,
    pub enabled: bool,
    pub corner: Corner,
    pub glass: Option<GlassSpec>,
    /// Glass merge container: children's glass within this spacing (pt) merges.
    pub container: Option<f32>,
    /// Explicit layer (popovers, tooltips); otherwise inherited.
    pub layer: Option<Level>,
    pub first_op: u32,
    pub last_op: u32,
    pub measure: Measure,
    pub opacity: f32,
    pub clip: bool,
    pub animate_layout: bool,
    /// The motion of `animate_layout` (`None`: `motion.layout`).
    pub layout_motion: Option<axion_anim::MotionToken>,
    /// Under an `animate_layout` parent: jumps to its place this frame (a dragged item that
    /// follows the pointer), and slides from there once the flag is off.
    pub snap_layout: bool,
    /// Its children split off each other (`motion.split`): a new child emerges from its
    /// neighbour, a removed one slides back into it, and its own frame follows (glass groups,
    /// `.splits()`).
    pub split: bool,
    /// Extra scale about its centre (a glyph swap's swell; 1 at rest).
    pub swell: f32,
    pub transition: Transition,
    pub dismissable: bool,
    /// A press outside this dismissable layer dismisses it.
    pub light_dismiss: bool,
    /// Laid out on its own at this window position (pt) instead of in its parent.
    pub floating: Option<[f32; 2]>,
    /// Children are shifted by this (scroll views).
    pub content_offset: [f32; 2],
    /// Glass bounce on click.
    pub bounce: bool,
    /// Hover shine.
    pub shine: Option<Shine>,
    /// Its glass never shines on hover (fields and other long glass: the rim alone); in Flat
    /// mode the ordinary hover fill stays (`Builder::no_shine`).
    pub no_shine: bool,
    /// A popover's arrow (pt; its `x` is the tip's offset from the node's left edge): part of
    /// the surface's outline, glass or the Flat card alike.
    pub arrow: Option<Arrow>,
    /// What it and its children draw is on media (video): the dark face, whatever the
    /// appearance (`Builder::over_media`).
    pub over_media: bool,
    /// Its small glass keeps the face of the app's light/dark appearance instead of flipping
    /// with the backdrop (`Builder::glass_appearance`).
    pub glass_appearance: bool,
    /// Glass inside it samples only its area (`Builder::backdrop_clip`): the bars' glass never
    /// takes on what lies beside them (the page).
    pub backdrop_clip: bool,
    /// Its glass shows this face (`Some(true)`: light) whatever the app's scheme and the
    /// backdrop, and content on it takes that face's colours (`Builder::fixed_face`).
    pub glass_face: Option<bool>,
    /// Absolute layout rect in pt (after layout).
    pub rect: Rect,
}

impl Node {
    pub fn new(key: KeyId, key_seg: (u32, u32), parent: u32) -> Self {
        Self {
            key,
            key_seg,
            parent,
            first_child: NIL,
            last_child: NIL,
            next_sibling: NIL,
            auto_count: 0,
            role: Role::Group,
            a11y: crate::a11y::A11y::default(),
            style: taffy::Style::DEFAULT,
            sense: Sense::NONE,
            enabled: true,
            corner: Corner::Square,
            glass: None,
            container: None,
            layer: None,
            first_op: NIL,
            last_op: NIL,
            measure: Measure::None,
            opacity: 1.0,
            clip: false,
            animate_layout: false,
            layout_motion: None,
            snap_layout: false,
            split: false,
            swell: 1.0,
            transition: Transition::None,
            dismissable: false,
            light_dismiss: false,
            floating: None,
            content_offset: [0.0, 0.0],
            bounce: false,
            shine: None,
            no_shine: false,
            arrow: None,
            over_media: false,
            glass_appearance: false,
            backdrop_clip: false,
            glass_face: None,
            rect: Rect::default(),
        }
    }
}

/// The nodes, ops and strings of one build.
#[derive(Default)]
pub(crate) struct Arena {
    pub nodes: Vec<Node>,
    pub ops: Vec<OpSlot>,
    /// Label text.
    pub text: String,
    /// Key segments (readable ids).
    pub keys: String,
}

impl Arena {
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.ops.clear();
        self.text.clear();
        self.keys.clear();
    }

    pub fn node(&self, id: u32) -> &Node {
        &self.nodes[id as usize]
    }

    pub fn node_mut(&mut self, id: u32) -> &mut Node {
        &mut self.nodes[id as usize]
    }

    /// Appends a node as the last child of `parent` (or as the root for `NIL`).
    pub fn push(&mut self, node: Node) -> u32 {
        let id = self.nodes.len() as u32;
        let parent = node.parent;
        self.nodes.push(node);
        if parent != NIL {
            let p = &mut self.nodes[parent as usize];
            let last = p.last_child;
            p.last_child = id;
            if last == NIL {
                p.first_child = id;
            } else {
                self.nodes[last as usize].next_sibling = id;
            }
        }
        id
    }

    pub fn push_op(&mut self, node: u32, op: PaintOp) {
        let slot = self.ops.len() as u32;
        self.ops.push(OpSlot { op, next: NIL });
        let n = &mut self.nodes[node as usize];
        let last = n.last_op;
        n.last_op = slot;
        if last == NIL {
            n.first_op = slot;
        } else {
            self.ops[last as usize].next = slot;
        }
    }

    pub fn children(&self, id: u32) -> Children<'_> {
        Children { arena: self, next: self.nodes[id as usize].first_child }
    }

    pub fn ops(&self, id: u32) -> Ops<'_> {
        Ops { arena: self, next: self.nodes[id as usize].first_op }
    }

    pub fn text(&self, start: u32, end: u32) -> &str {
        &self.text[start as usize..end as usize]
    }
}

pub(crate) struct Children<'a> {
    arena: &'a Arena,
    next: u32,
}

impl Iterator for Children<'_> {
    type Item = u32;
    fn next(&mut self) -> Option<u32> {
        if self.next == NIL {
            return None;
        }
        let id = self.next;
        self.next = self.arena.nodes[id as usize].next_sibling;
        Some(id)
    }
}

pub(crate) struct Ops<'a> {
    arena: &'a Arena,
    next: u32,
}

impl Iterator for Ops<'_> {
    type Item = PaintOp;
    fn next(&mut self) -> Option<PaintOp> {
        if self.next == NIL {
            return None;
        }
        let slot = self.arena.ops[self.next as usize];
        self.next = slot.next;
        Some(slot.op)
    }
}

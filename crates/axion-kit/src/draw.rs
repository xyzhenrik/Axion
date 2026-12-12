//! The kit's output: a [`DrawList`] of layers in compositing order (plan §4.4), in physical
//! pixels.
//!
//! # Contract for the compositor (WP-B2)
//!
//! Draw [`DrawList::layers`] in order over the frame (page cards first, which the kit does not
//! know about). For each [`Layer`]:
//! 1. if its level is [`Level::Glass`] and [`Layer::glass`] is not empty, call
//!    `axion_glass::Glass::draw_level` with [`Level::glass_id`], the layer's scene and the
//!    [`DrawList::glass_style`]: the glass samples everything composed so far;
//! 2. then draw [`Layer::prims`] in order (fills, strokes, text, icons, images, shadows, clips).
//!
//! Each glass level appears once per list, so it is drawn at most once per queue submission;
//! call `Glass::after_submit` after the submission. In Flat mode every glass scene is empty
//! (the kit emits solid fills instead), so the glass renderer is never built.
//!
//! [`Layer::changed`] and [`Layer::dirty`] tell what moved since the previous list: a glass
//! level's backdrop only needs recapturing when a layer below it changed (or a page frame
//! arrived).

use axion_anim::MotionToken;
use axion_glass::{
    Arrow, Face, GlassContainer, GlassScene, GlassShape, LevelId, Morph, MorphFrame, Rect, ShapeKind, Variant,
};
use axion_icons::{Icon, Weight};

use crate::input::Hit;
use crate::key::{KeyId, KeyMap};
use crate::node::{Arena, Corner, Ink, NIL, PaintOp, Shine, TextAlign};
use crate::store::StateStore;
use crate::theme::{ColorRole, KitTheme, TextRole, Tuning};
use crate::transition::{GhostItem, Look, Transition, fade, scale_arrow, scale_rect, transform_prim};
use crate::ui::Violation;

/// Highest glass level (1: chrome, 2: popovers/menus/sheets, 3: menus over popovers).
pub const MAX_GLASS_LEVEL: u8 = 3;
/// Content, the glass levels, and the overlay.
pub const LAYER_COUNT: usize = MAX_GLASS_LEVEL as usize + 2;

/// Where something is composited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// Level 0: fills, text, icons and images on the window background.
    #[default]
    Content,
    /// Glass of stacking level n (1..=[`MAX_GLASS_LEVEL`]) plus the content on it.
    Glass(u8),
    /// Above everything: tooltips, drag images.
    Overlay,
}

impl Level {
    /// Glass of the window chrome: toolbar groups, address field, tab track, sidebar controls.
    pub const CHROME: Level = Level::Glass(1);
    /// Floating glass: popovers, menus, sheets, the overlay sidebar.
    pub const FLOATING: Level = Level::Glass(2);
    /// Floating glass above floating glass (a menu out of a popover).
    pub const FLOATING_TOP: Level = Level::Glass(3);

    /// Position in [`DrawList::layers`].
    pub fn index(self) -> usize {
        match self {
            Level::Content => 0,
            Level::Glass(n) => n.clamp(1, MAX_GLASS_LEVEL) as usize,
            Level::Overlay => LAYER_COUNT - 1,
        }
    }

    pub fn from_index(index: usize) -> Level {
        match index {
            0 => Level::Content,
            i if i < LAYER_COUNT - 1 => Level::Glass(i as u8),
            _ => Level::Overlay,
        }
    }

    /// The glass renderer's level id (None for content and overlay).
    pub fn glass_id(self) -> Option<LevelId> {
        match self {
            Level::Glass(n) => Some(LevelId(n.clamp(1, MAX_GLASS_LEVEL))),
            _ => None,
        }
    }
}

/// A slice of [`DrawList`]'s text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextRef {
    pub start: u32,
    pub end: u32,
}

/// One drawing primitive, in physical pixels. Colours are straight sRGB with the widget's
/// opacity already multiplied into alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prim {
    /// A filled (continuous-corner) rounded rectangle.
    Rect {
        rect: Rect,
        radius: f32,
        color: [f32; 4],
    },
    /// A rounded-rectangle outline, centred on the rectangle's edge.
    Stroke {
        rect: Rect,
        radius: f32,
        width: f32,
        color: [f32; 4],
    },
    /// Text laid out in `rect`: `size`/`line_height` in px, the style's tracking comes from
    /// `role` (spec §3.11 table).
    Text {
        rect: Rect,
        text: TextRef,
        role: TextRole,
        emphasized: bool,
        size: f32,
        line_height: f32,
        color: [f32; 4],
        align: TextAlign,
    },
    /// An icon filling `rect` (square).
    Icon {
        rect: Rect,
        icon: Icon,
        weight: Weight,
        color: [f32; 4],
    },
    /// An image the app registered with the compositor under `id`.
    Image {
        rect: Rect,
        radius: f32,
        id: u64,
        opacity: f32,
        /// The part of the image drawn (0–1); the whole image is `(0, 0, 1, 1)`.
        uv: Rect,
    },
    /// A soft shadow under a rounded rectangle.
    Shadow {
        rect: Rect,
        radius: f32,
        offset_y: f32,
        blur: f32,
        color: [f32; 4],
    },
    /// A rounded rectangle with an arrow on its top or bottom edge (a popover's surface in
    /// Flat mode): filled, stroked or as a soft shadow.
    Callout {
        rect: Rect,
        radius: f32,
        arrow: Arrow,
        paint: CalloutPaint,
        color: [f32; 4],
    },
    /// Clips the following prims of this layer to a rounded rectangle (nested clips intersect).
    PushClip {
        rect: Rect,
        radius: f32,
    },
    PopClip,
}

/// How a [`Prim::Callout`] is painted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CalloutPaint {
    Fill,
    /// An outline of this width (px), centred on the edge.
    Stroke {
        width: f32,
    },
    /// A soft shadow, moved down by `offset_y` (px).
    Shadow {
        offset_y: f32,
        blur: f32,
    },
}

impl CalloutPaint {
    /// Scaled by `k`.
    pub fn scaled(self, k: f32) -> Self {
        match self {
            CalloutPaint::Fill => CalloutPaint::Fill,
            CalloutPaint::Stroke { width } => CalloutPaint::Stroke { width: width * k },
            CalloutPaint::Shadow { offset_y, blur } => {
                CalloutPaint::Shadow { offset_y: offset_y * k, blur: blur * k }
            }
        }
    }
}

impl Prim {
    /// The area the prim touches (clips touch nothing).
    pub fn bounds(&self) -> Rect {
        match *self {
            Prim::Rect { rect, .. }
            | Prim::Text { rect, .. }
            | Prim::Icon { rect, .. }
            | Prim::Image { rect, .. } => rect,
            Prim::Stroke { rect, width, .. } => rect.outset(0.5 * width),
            Prim::Shadow { rect, offset_y, blur, .. } => {
                let mut r = rect.outset(blur);
                r.y += offset_y;
                r
            }
            Prim::Callout { rect, arrow, paint, .. } => {
                let r = rect.union(&arrow.bounds(rect));
                match paint {
                    CalloutPaint::Fill => r,
                    CalloutPaint::Stroke { width } => r.outset(0.5 * width),
                    CalloutPaint::Shadow { offset_y, blur } => {
                        let mut r = r.outset(blur);
                        r.y += offset_y;
                        r
                    }
                }
            }
            Prim::PushClip { .. } | Prim::PopClip => Rect::default(),
        }
    }
}

/// Which transition root a prim belongs to (for exit ghosts).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Owner {
    pub key: KeyId,
    pub parent: u32,
}

/// Everything at one level.
#[derive(Clone, Debug, Default)]
pub struct Layer {
    pub level: Level,
    /// The level's glass (empty for content, overlay and in Flat mode).
    pub glass: GlassScene,
    /// Drawn after the glass.
    pub prims: Vec<Prim>,
    /// Union of everything drawn (px).
    pub bounds: Rect,
    /// Something differs from the previous list.
    pub changed: bool,
    /// Area that needs redrawing: old and new bounds when changed, else empty.
    pub dirty: Rect,
    pub(crate) prim_owner: Vec<u32>,
    pub(crate) glass_owner: Vec<u32>,
    /// Container keys, parallel to `glass.containers`.
    pub(crate) container_keys: Vec<KeyId>,
}

impl Layer {
    fn clear(&mut self) {
        self.glass.containers.clear();
        self.glass.shapes.clear();
        self.prims.clear();
        self.prim_owner.clear();
        self.glass_owner.clear();
        self.container_keys.clear();
        self.bounds = Rect::default();
        self.changed = false;
        self.dirty = Rect::default();
    }

    pub fn is_empty(&self) -> bool {
        self.prims.is_empty() && self.glass.shapes.is_empty()
    }

    pub(crate) fn push(&mut self, prim: Prim, owner: u32) {
        self.bounds = self.bounds.union(&prim.bounds());
        self.prims.push(prim);
        self.prim_owner.push(owner);
    }

    /// The container for `key` (added with `make` when new); returns its index.
    pub(crate) fn container(&mut self, key: KeyId, make: impl FnOnce() -> GlassContainer) -> usize {
        if let Some(i) = self.container_keys.iter().position(|k| *k == key) {
            return i;
        }
        self.container_keys.push(key);
        self.glass.container(make())
    }

    pub(crate) fn push_glass(&mut self, shape: GlassShape, owner: u32) {
        self.bounds = self.bounds.union(&shape.rect);
        self.glass.add(shape);
        self.glass_owner.push(owner);
    }
}

/// One frame of the kit, ready for the compositor.
#[derive(Clone, Debug)]
pub struct DrawList {
    /// Frame size in physical pixels.
    pub size: [u32; 2],
    /// Physical pixels per pt.
    pub scale: f32,
    /// The window background (straight sRGB), under everything.
    pub background: [f32; 4],
    /// Liquid or Flat.
    pub glass_style: axion_glass::Style,
    /// Counts lists made by this `Ui`.
    pub frame: u64,
    pub(crate) layers: Vec<Layer>,
    pub(crate) text: String,
    pub(crate) owners: Vec<Owner>,
}

impl Default for DrawList {
    fn default() -> Self {
        Self {
            size: [0, 0],
            scale: 1.0,
            background: [0.0; 4],
            glass_style: axion_glass::Style::Liquid,
            frame: 0,
            layers: (0..LAYER_COUNT)
                .map(|i| Layer { level: Level::from_index(i), ..Layer::default() })
                .collect(),
            text: String::new(),
            owners: Vec::new(),
        }
    }
}

impl DrawList {
    /// The layers in compositing order (always [`LAYER_COUNT`], empty ones included).
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    pub fn layer(&self, level: Level) -> &Layer {
        &self.layers[level.index()]
    }

    pub(crate) fn layer_mut(&mut self, index: usize) -> &mut Layer {
        &mut self.layers[index]
    }

    /// The text of a [`Prim::Text`].
    pub fn text(&self, text: TextRef) -> &str {
        self.text.get(text.start as usize..text.end as usize).unwrap_or("")
    }

    /// Whether any layer changed since the previous list.
    pub fn changed(&self) -> bool {
        self.layers.iter().any(|l| l.changed)
    }

    /// Union of every layer's dirty area.
    pub fn dirty(&self) -> Rect {
        self.layers.iter().fold(Rect::default(), |acc, l| acc.union(&l.dirty))
    }

    /// Prims over all layers (tests and debugging).
    pub fn prims(&self) -> impl Iterator<Item = &Prim> {
        self.layers.iter().flat_map(|l| l.prims.iter())
    }

    pub(crate) fn clear(&mut self) {
        for layer in &mut self.layers {
            layer.clear();
        }
        self.text.clear();
        self.owners.clear();
    }

    pub(crate) fn push_text(&mut self, s: &str) -> TextRef {
        let start = self.text.len() as u32;
        self.text.push_str(s);
        TextRef { start, end: self.text.len() as u32 }
    }

    pub(crate) fn push_owner(&mut self, key: KeyId, parent: u32) -> u32 {
        self.owners.push(Owner { key, parent });
        (self.owners.len() - 1) as u32
    }

    /// Whether `owner` is `key` or lies inside it.
    pub(crate) fn owned_by(&self, mut owner: u32, key: KeyId) -> bool {
        while owner != NIL {
            let Some(o) = self.owners.get(owner as usize) else { return false };
            if o.key == key {
                return true;
            }
            owner = o.parent;
        }
        false
    }

    /// Compares with the list before and sets [`Layer::changed`] / [`Layer::dirty`].
    pub(crate) fn diff(&mut self, prev: &DrawList) {
        let size_changed = self.size != prev.size || self.scale != prev.scale;
        for (layer, old) in self.layers.iter_mut().zip(&prev.layers) {
            let same = !size_changed
                && layer.prims == old.prims
                && layer.glass.shapes == old.glass.shapes
                && layer.glass.containers == old.glass.containers
                && layer.prims.iter().all(|p| match p {
                    Prim::Text { text, .. } => {
                        self.text.get(text.start as usize..text.end as usize)
                            == prev.text.get(text.start as usize..text.end as usize)
                    }
                    _ => true,
                });
            layer.changed = !same;
            layer.dirty = if same { Rect::default() } else { layer.bounds.union(&old.bounds) };
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Making the list from a laid-out build.

/// Scale and translation of a subtree (pt → pt): `p' = k·p + t`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Xform {
    k: f32,
    t: [f32; 2],
}

impl Xform {
    const IDENTITY: Xform = Xform { k: 1.0, t: [0.0, 0.0] };

    /// This after scaling by `s` about `c`.
    fn then_scale(self, s: f32, c: [f32; 2]) -> Xform {
        if s == 1.0 {
            return self;
        }
        Xform {
            k: self.k * s,
            t: [self.k * (1.0 - s) * c[0] + self.t[0], self.k * (1.0 - s) * c[1] + self.t[1]],
        }
    }

    /// This after moving by `d`.
    fn then_translate(self, d: [f32; 2]) -> Xform {
        Xform { k: self.k, t: [self.t[0] + self.k * d[0], self.t[1] + self.k * d[1]] }
    }

    fn rect(self, r: Rect) -> Rect {
        Rect::new(self.k * r.x + self.t[0], self.k * r.y + self.t[1], self.k * r.w, self.k * r.h)
    }
}

/// What a node passes on to its children.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ctx {
    xf: Xform,
    opacity: f32,
    layer: usize,
    /// Highest glass level among the ancestors (0: none).
    glass_above: u8,
    container: KeyId,
    spacing: f32,
    owner: u32,
    hit_parent: u32,
    /// Hit clip (pt).
    clip: Rect,
    /// Translation of animate_layout ancestors (pt).
    delta: [f32; 2],
    /// The face (light: true) of the glass this lies on; None: the appearance.
    face: Option<bool>,
    /// Innermost dismissable layer around.
    scope: KeyId,
    /// The glass (layer, container) this lies on, if any: a morph out of a cell of a glass
    /// group or field merges with that glass.
    glass_at: Option<(u8, KeyId)>,
    /// The Liquid Glass shape this lies on (layer, index): what a cell's hover shine lights.
    lit: Option<(usize, usize)>,
}

pub(crate) struct Emitter<'a> {
    pub arena: &'a Arena,
    pub store: &'a mut StateStore,
    pub theme: &'a KitTheme,
    pub tuning: &'a Tuning,
    pub draw: &'a mut DrawList,
    pub hits: &'a mut Vec<Hit>,
    /// The key showing the focus ring.
    pub focus: Option<KeyId>,
    pub scale: f32,
    pub viewport: [f32; 2],
    pub violations: &'a mut Vec<Violation>,
    pub deferred: &'a mut Vec<(u32, Ctx)>,
    /// Faces of small glass containers.
    pub faces: &'a KeyMap<bool>,
}

fn px(r: Rect, s: f32) -> Rect {
    Rect::new(r.x * s, r.y * s, r.w * s, r.h * s)
}

fn to_anim(r: Rect) -> axion_anim::Rect {
    axion_anim::Rect::new(r.x, r.y, r.w, r.h)
}

fn from_anim(r: axion_anim::Rect) -> Rect {
    Rect::new(r.x, r.y, r.w, r.h)
}

impl Emitter<'_> {
    pub fn run(&mut self) {
        let s = self.scale;
        self.draw.size = [(self.viewport[0] * s).round() as u32, (self.viewport[1] * s).round() as u32];
        self.draw.scale = s;
        self.draw.background = self.theme.color(ColorRole::WindowBackground);
        self.draw.glass_style = self.theme.glass_style();
        if self.arena.nodes.is_empty() {
            return;
        }
        let window = Rect::new(0.0, 0.0, self.viewport[0], self.viewport[1]);
        let root = Ctx {
            xf: Xform::IDENTITY,
            opacity: 1.0,
            layer: 0,
            glass_above: 0,
            container: KeyId::NONE,
            spacing: 0.0,
            owner: NIL,
            hit_parent: NIL,
            clip: window,
            delta: [0.0, 0.0],
            face: None,
            scope: KeyId::NONE,
            glass_at: None,
            lit: None,
        };
        self.deferred.clear();
        self.node(0, root);
        let mut i = 0;
        while i < self.deferred.len() {
            let (node, ctx) = self.deferred[i];
            self.node(node, ctx);
            i += 1;
        }
        self.deferred.clear();
        self.ghosts();
    }

    fn node(&mut self, index: u32, ctx: Ctx) {
        let arena = self.arena;
        let node = arena.node(index);
        let key = node.key;
        let moves = self.theme.motion.moves();
        let layout_motion = self.theme.motion.resolve(MotionToken::Layout);
        let morph_motion = self.theme.motion.resolve(MotionToken::MorphOpen);
        let (anchor, anchor_glass) = match node.transition {
            Transition::MorphFrom(anchor) => {
                self.store.get(anchor).map_or((None, None), |s| (Some(s.rect), s.glass_at))
            }
            _ => (None, None),
        };
        let parent_animates = node.parent != NIL && arena.node(node.parent).animate_layout;
        let Some(state) = self.store.get_mut(key) else { return };

        let presence = state.presence.value();
        state.glass_at = ctx.glass_at;
        let look = Look::at(
            node.transition,
            presence,
            moves,
            self.theme.theme.motion.morph_content_from,
            self.tuning.scale_from,
        );

        // Layout animation and morphs move the node's own shape.
        let target =
            Rect::new(node.rect.x + ctx.delta[0], node.rect.y + ctx.delta[1], node.rect.w, node.rect.h);
        let mut shape = target;
        let mut delta = ctx.delta;
        let morph = matches!(node.transition, Transition::MorphFrom(_));
        if moves && (parent_animates || morph) {
            let goal = to_anim(node.rect);
            if !state.rect_anim_on {
                state.rect_anim_on = true;
                let start = match anchor {
                    Some(a) if morph && state.presence.value() < 1.0 => to_anim(a),
                    _ => goal,
                };
                state.rect_anim.set(start);
            }
            state.rect_anim.animate_to(goal, if morph { morph_motion } else { layout_motion });
            let a = from_anim(state.rect_anim.value());
            shape = Rect::new(a.x + ctx.delta[0], a.y + ctx.delta[1], a.w, a.h);
            if parent_animates {
                delta = [delta[0] + a.x - node.rect.x, delta[1] + a.y - node.rect.y];
            }
        } else {
            state.rect_anim_on = false;
        }

        let bounce = if node.bounce { state.bounce.value() } else { 1.0 };
        let k = look.scale * bounce;
        let xf = ctx.xf.then_scale(k, shape.center());
        let visual = xf.rect(shape);
        let focus_amount = state.focus.value();
        let (shine_amount, shine_at) = state.shine();
        let shine = node.shine.filter(|_| shine_amount > 0.0);

        let base = ctx.opacity * node.opacity;
        let shape_alpha = base * look.shape_alpha;
        let content_alpha = base * look.content_alpha;

        // Level.
        let mut layer = node.layer.map_or(ctx.layer, |l| l.index().max(ctx.layer));
        let mut glass_level = 0;
        if let Some(glass) = node.glass {
            let level = glass.level.clamp(1, MAX_GLASS_LEVEL);
            if ctx.glass_above >= level {
                self.violations.push(Violation::GlassInGlass(key));
            } else {
                glass_level = level;
                layer = layer.max(level as usize);
            }
        }

        let owner = if node.transition != Transition::None {
            self.draw.push_owner(key, ctx.owner)
        } else {
            ctx.owner
        };

        // What is drawn on glass contrasts with the face that glass shows.
        let (container_key, spacing) =
            if ctx.container != KeyId::NONE { (ctx.container, ctx.spacing) } else { (key, 0.0) };
        // Clear glass lies only over media and never adapts (spec §1): its face is dark.
        let clear = glass_level > 0 && node.glass.is_some_and(|g| g.variant == Variant::Clear);
        let face = match glass_level {
            0 if node.over_media => Some(false),
            0 => ctx.face,
            _ if clear => Some(false),
            1 if self.theme.liquid() => self.faces.get(&container_key).copied(),
            _ => None,
        };
        let scope = if node.dismissable { key } else { ctx.scope };

        let mut hit_parent = ctx.hit_parent;
        if node.enabled && node.sense.hits() {
            self.hits.push(Hit {
                key,
                rect: visual,
                clip: ctx.clip,
                sense: node.sense,
                parent: ctx.hit_parent,
                rank: layer as u8,
                scope,
            });
            hit_parent = (self.hits.len() - 1) as u32;
        }

        let s = self.scale;
        let radius = node.corner.radius(visual.w, visual.h);
        let rect_px = px(visual, s);
        // A popover's arrow (px): its tip stays on the anchor's centre while the shape moves;
        // during a morph it grows with the panel. It keeps to the straight part of the edge.
        let arrow_px = node.arrow.filter(Arrow::is_visible).map(|a| {
            let grow = if moves && anchor.is_some() { presence.clamp(0.0, 1.0) } else { 1.0 };
            let x = xf.k * (target.x + a.x) + xf.t[0];
            let rest = node.corner.radius(target.w, target.h) * xf.k;
            Arrow { x: x * s, ..a.scaled(xf.k * grow * s) }.clamped(rect_px, rest * s)
        });

        // The surface: glass, or its flat stand-in.
        let mut lit = ctx.lit;
        let mut shine_drawn = false;
        if glass_level > 0
            && let Some(glass) = node.glass
        {
            if self.theme.liquid() {
                let mut kind = match node.corner {
                    Corner::Square => ShapeKind::RoundedRect { radius: 0.0 },
                    Corner::Radius(_) => ShapeKind::RoundedRect { radius: radius * s },
                    Corner::Capsule => ShapeKind::Capsule,
                    Corner::Circle => ShapeKind::Circle,
                };
                let (mut glass_layer, mut glass_container, mut glass_spacing) =
                    (layer, container_key, spacing * s);
                let mut lensing = shape_alpha;
                // A morph: a round blob that starts merged with its anchor (plan §4.3).
                if moves && let Some(a) = anchor {
                    let rest = node.corner.radius(target.w, target.h) * s;
                    let (frame, merged) = morph_frame(self.theme, s, px(a, s), rect_px, rest, presence);
                    kind =
                        ShapeKind::RoundedRect { radius: frame.radius.min(0.5 * rect_px.w.min(rect_px.h)) };
                    lensing = base * frame.lensing;
                    if merged && let Some((l, key)) = anchor_glass {
                        (glass_layer, glass_container, glass_spacing) = (l as usize, key, frame.spacing);
                    }
                }
                state.glass_at = Some((glass_layer as u8, glass_container));
                let glass_face = match glass_layer {
                    _ if clear => Face::Fixed(0.0),
                    1 => Face::Auto,
                    _ => Face::Appearance,
                };
                let l = self.draw.layer_mut(glass_layer);
                let container = l.container(glass_container, || {
                    GlassContainer::new(glass_container.0, glass_spacing).face(glass_face)
                });
                let c = &mut l.glass.containers[container];
                c.spacing = c.spacing.max(glass_spacing);
                let mut shape =
                    GlassShape::new(rect_px, kind, container).variant(glass.variant).lensing(lensing);
                if let Some(a) = arrow_px {
                    shape = shape.arrow(a);
                }
                if let Some((ink, prominence)) = glass.tint {
                    let [r, g, b, _] = self.theme.ink(ink, face);
                    shape = shape.tint([r, g, b], prominence);
                }
                // Hovered glass lights up around the pointer (the renderer's press glow).
                if shine.is_some() {
                    shape = shape.press([shine_at[0] * s, shine_at[1] * s], shine_amount * shape_alpha);
                    shine_drawn = true;
                }
                let l = self.draw.layer_mut(glass_layer);
                l.push_glass(shape, owner);
                lit = Some((glass_layer, l.glass.shapes.len() - 1));
            } else {
                // Opaque, so content on it stays readable over anything: a translucent fill
                // role is composited over the window background.
                let fill = self.theme.color(glass.flat);
                let mut color = if clear {
                    // Over media: a dark veil the picture shows through (`controls.media`).
                    [0.0, 0.0, 0.0, self.theme.theme.controls.media.flat_opacity]
                } else {
                    tinted_fill(self.theme.color(ColorRole::WindowBackground), fill, fill[3])
                };
                if let Some((ink, prominence)) = glass.tint {
                    let on = if clear { face } else { None };
                    color = tinted_fill(color, self.theme.ink(ink, on), prominence);
                }
                let color = fade(color, shape_alpha);
                let prim = match arrow_px {
                    Some(arrow) => Prim::Callout {
                        rect: rect_px,
                        radius: radius * s,
                        arrow,
                        paint: CalloutPaint::Fill,
                        color,
                    },
                    None => Prim::Rect { rect: rect_px, radius: radius * s, color },
                };
                self.draw.layer_mut(layer).push(prim, owner);
            }
            if let Some(border) = self.theme.theme.border {
                let color = fade(crate::theme::rgba(border), shape_alpha);
                let prim = match arrow_px {
                    Some(arrow) => Prim::Callout {
                        rect: rect_px,
                        radius: radius * s,
                        arrow,
                        paint: CalloutPaint::Stroke { width: s },
                        color,
                    },
                    None => Prim::Stroke { rect: rect_px, radius: radius * s, width: s, color },
                };
                self.draw.layer_mut(layer).push(prim, owner);
            }
        }

        // The hover shine of a cell lights the glass it lies on.
        if shine == Some(Shine::Container)
            && !shine_drawn
            && let Some((l, i)) = ctx.lit
            && let Some(glass) = self.draw.layer_mut(l).glass.shapes.get_mut(i)
        {
            let strength = shine_amount * shape_alpha;
            if glass.press.is_none_or(|p| p.strength < strength) {
                *glass = glass.press([shine_at[0] * s, shine_at[1] * s], strength);
            }
            shine_drawn = true;
        }
        // Elsewhere (and in Flat mode) a soft radial highlight in the label colour, clipped to
        // the control's shape.
        if shine.is_some() && !shine_drawn {
            let tokens = &self.theme.theme.controls.hover_shine;
            let reach = tokens.flat_reach * 0.5 * visual.w.min(visual.h);
            let core = 0.25 * reach;
            let dot = Rect::new(shine_at[0] - core, shine_at[1] - core, 2.0 * core, 2.0 * core);
            let ink = Ink::from(ColorRole::Label).opacity(tokens.flat_opacity * shine_amount);
            let color = fade(self.theme.ink(ink, face), content_alpha);
            let l = self.draw.layer_mut(layer);
            l.push(Prim::PushClip { rect: rect_px, radius: radius * s }, owner);
            l.push(
                Prim::Shadow { rect: px(dot, s), radius: core * s, offset_y: 0.0, blur: reach * s, color },
                owner,
            );
            l.push(Prim::PopClip, owner);
        }

        // What the node draws on it.
        let theme = self.theme;
        let paint = |ink: Ink, alpha: f32| fade(theme.ink(ink, face), alpha);
        for op in arena.ops(index) {
            // The surface of a node with an arrow takes the arrow along (Flat popovers).
            let callout = arrow_px.and_then(|arrow| match op {
                PaintOp::Fill { color, inset: 0.0 } => Some((arrow, CalloutPaint::Fill, color)),
                PaintOp::Stroke { color, width, inset: 0.0 } => {
                    Some((arrow, CalloutPaint::Stroke { width: width * xf.k * s }, color))
                }
                PaintOp::Shadow { offset_y, blur, color } => Some((
                    arrow,
                    CalloutPaint::Shadow { offset_y: offset_y * xf.k * s, blur: blur * xf.k * s },
                    color,
                )),
                _ => None,
            });
            if let Some((arrow, kind, color)) = callout {
                let prim = Prim::Callout {
                    rect: rect_px,
                    radius: radius * s,
                    arrow,
                    paint: kind,
                    color: paint(color, content_alpha),
                };
                self.draw.layer_mut(layer).push(prim, owner);
                continue;
            }
            let prim = match op {
                PaintOp::Fill { color, inset } => {
                    let r = visual.outset(-inset * xf.k);
                    Prim::Rect {
                        rect: px(r, s),
                        radius: node.corner.radius(r.w, r.h) * s,
                        color: paint(color, content_alpha),
                    }
                }
                PaintOp::Stroke { color, width, inset } => {
                    let r = visual.outset(-inset * xf.k);
                    Prim::Stroke {
                        rect: px(r, s),
                        radius: node.corner.radius(r.w, r.h) * s,
                        width: width * xf.k * s,
                        color: paint(color, content_alpha),
                    }
                }
                PaintOp::Text { start, end, role, emphasized, color, align } => {
                    let style = self.theme.text_style(role);
                    let text = self.draw.push_text(arena.text(start, end));
                    Prim::Text {
                        rect: rect_px,
                        text,
                        role,
                        emphasized,
                        size: style.size * xf.k * s,
                        line_height: style.leading * xf.k * s,
                        color: paint(color, content_alpha),
                        align,
                    }
                }
                PaintOp::Icon { icon, weight, size, color } => {
                    let side = size * xf.k;
                    let [cx, cy] = visual.center();
                    let r = Rect::new(cx - 0.5 * side, cy - 0.5 * side, side, side);
                    Prim::Icon { rect: px(r, s), icon, weight, color: paint(color, content_alpha) }
                }
                PaintOp::Image { id, opacity } => Prim::Image {
                    rect: rect_px,
                    radius: radius * s,
                    id,
                    opacity: opacity * content_alpha,
                    uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                },
                PaintOp::ImagePart { id, opacity, uv } => Prim::Image {
                    rect: rect_px,
                    radius: radius * s,
                    id,
                    opacity: opacity * content_alpha,
                    uv,
                },
                PaintOp::Shadow { offset_y, blur, color } => Prim::Shadow {
                    rect: rect_px,
                    radius: radius * s,
                    offset_y: offset_y * xf.k * s,
                    blur: blur * xf.k * s,
                    color: paint(color, content_alpha),
                },
            };
            self.draw.layer_mut(layer).push(prim, owner);
        }

        // Keyboard focus ring: accent, outside the outline with a gap.
        if self.focus == Some(key) && focus_amount > 0.0 {
            let ring = &self.theme.theme.controls.focus_ring;
            let out = (ring.gap + 0.5 * ring.width) * xf.k;
            let r = visual.outset(out);
            let accent = self.theme.color(ColorRole::Accent);
            let prim = Prim::Stroke {
                rect: px(r, s),
                radius: (radius + out) * s,
                width: ring.width * xf.k * s,
                color: fade(accent, ring.opacity * focus_amount * content_alpha),
            };
            self.draw.layer_mut(layer).push(prim, owner);
        }

        // Children.
        let glass_at = self.store.get(key).and_then(|s| s.glass_at);
        let clip = if node.clip { ctx.clip.intersect(&visual) } else { ctx.clip };
        let (container, spacing) = match node.container {
            Some(spacing) => (key, spacing),
            None => (ctx.container, ctx.spacing),
        };
        let child = Ctx {
            xf: xf.then_translate(node.content_offset),
            opacity: content_alpha,
            layer,
            glass_above: ctx.glass_above.max(glass_level),
            container,
            spacing,
            owner,
            hit_parent,
            clip,
            delta,
            face,
            scope,
            glass_at,
            lit,
        };
        if node.clip {
            for l in layer..LAYER_COUNT - 1 {
                self.draw.layer_mut(l).push(Prim::PushClip { rect: rect_px, radius: radius * s }, owner);
            }
        }
        for c in arena.children(index) {
            if arena.node(c).floating.is_some() {
                let window = Rect::new(0.0, 0.0, self.viewport[0], self.viewport[1]);
                let float = Ctx {
                    xf: Xform::IDENTITY,
                    container: KeyId::NONE,
                    spacing: 0.0,
                    hit_parent: NIL,
                    clip: window,
                    delta: [0.0, 0.0],
                    face: None,
                    glass_at: None,
                    lit: None,
                    ..child
                };
                self.deferred.push((c, float));
            } else {
                self.node(c, child);
            }
        }
        if node.clip {
            for l in layer..LAYER_COUNT - 1 {
                self.draw.layer_mut(l).push(Prim::PopClip, owner);
            }
        }
    }

    /// Keys that left, drawn from their copies while they animate out.
    fn ghosts(&mut self) {
        let moves = self.theme.motion.moves();
        let content_from = self.theme.theme.motion.morph_content_from;
        let s = self.scale;
        for state in self.store.map.values() {
            let Some(ghost) = &state.ghost else { continue };
            let p = state.presence.value();
            let look = Look::at(ghost.transition, p, moves, content_from, self.tuning.scale_from);
            let [cx, cy] = ghost.bounds.center();
            let owner = self.draw.push_owner(ghost.key, NIL);
            let anchor = match ghost.transition {
                Transition::MorphFrom(anchor) if moves => {
                    self.store.get(anchor).map(|a| (px(a.rect, s), a.glass_at))
                }
                _ => None,
            };
            // A morph's content stays inside the shrinking shape.
            let mut clip = None;
            let mut clipped_layer: Option<usize> = None;
            for item in &ghost.items {
                match item {
                    GhostItem::Glass { layer, shape, container } => {
                        let mut shape = *shape;
                        let mut target = (*layer as usize, KeyId(container.id.0), *container);
                        match anchor {
                            // The morph backwards: shrinks into a blob and drips back into the
                            // anchor.
                            Some((a, anchor_glass)) => {
                                let rest = match shape.kind {
                                    ShapeKind::RoundedRect { radius } => radius,
                                    _ => 0.5 * shape.rect.w.min(shape.rect.h),
                                };
                                let (frame, merged) = morph_frame(self.theme, s, a, shape.rect, rest, p);
                                shape.arrow = shape
                                    .arrow
                                    .map(|a| a.scaled(p.clamp(0.0, 1.0)).clamped(frame.rect, rest));
                                shape.rect = frame.rect;
                                shape.kind = ShapeKind::RoundedRect { radius: frame.radius };
                                shape.lensing *= frame.lensing;
                                if merged && let Some((l, key)) = anchor_glass {
                                    let face = if l == 1 { Face::Auto } else { Face::Appearance };
                                    target = (
                                        l as usize,
                                        key,
                                        GlassContainer::new(key.0, frame.spacing).face(face),
                                    );
                                }
                            }
                            None => {
                                shape.rect = scale_rect(shape.rect, look.scale, cx, cy);
                                shape.arrow = shape.arrow.map(|a| scale_arrow(a, look.scale, cx));
                                shape.lensing *= look.shape_alpha;
                            }
                        }
                        if clip.is_none() && anchor.is_some() {
                            let radius = match shape.kind {
                                ShapeKind::RoundedRect { radius } => radius,
                                _ => 0.5 * shape.rect.w.min(shape.rect.h),
                            };
                            clip = Some(Prim::PushClip { rect: shape.rect, radius });
                        }
                        let (index, key, copy) = target;
                        let l = self.draw.layer_mut(index);
                        shape.container = l.container(key, || copy);
                        let c = &mut l.glass.containers[shape.container];
                        c.spacing = c.spacing.max(copy.spacing);
                        l.push_glass(shape, owner);
                    }
                    GhostItem::Prim { layer, prim } => {
                        let index = *layer as usize;
                        if let Some(push) = clip
                            && clipped_layer != Some(index)
                        {
                            if let Some(open) = clipped_layer {
                                self.draw.layer_mut(open).push(Prim::PopClip, owner);
                            }
                            self.draw.layer_mut(index).push(push, owner);
                            clipped_layer = Some(index);
                        }
                        let mut prim = transform_prim(*prim, look.content_alpha, look.scale, cx, cy);
                        if let Prim::Text { text, .. } = &mut prim {
                            let slice = ghost.text.get(text.start as usize..text.end as usize).unwrap_or("");
                            *text = self.draw.push_text(slice);
                        }
                        self.draw.layer_mut(index).push(prim, owner);
                    }
                }
            }
            if let Some(open) = clipped_layer {
                self.draw.layer_mut(open).push(Prim::PopClip, owner);
            }
        }
    }
}

/// The morph from `anchor` to `panel` (px) at `progress`, with the motion tokens; it merges
/// with the anchor across `glass.container_spacing`.
fn morph_frame(
    theme: &KitTheme,
    scale: f32,
    anchor: Rect,
    panel: Rect,
    radius: f32,
    progress: f32,
) -> (MorphFrame, bool) {
    let motion = &theme.theme.motion;
    let spacing = theme.theme.glass.optics.container_spacing * scale;
    let mut morph = Morph::new(anchor, 0.0, panel, radius, spacing);
    morph.merge_until = motion.morph_merge_until;
    morph.content_from = motion.morph_content_from;
    let mut frame = morph.frame(progress, false);
    // At the very start (and end) the blob lies on the anchor: the smooth union of two equal
    // shapes would swell it and their shadows would add up, so the merge and the blob's glass
    // ease in (`motion.morph_merge_ease`).
    let t = (progress / (motion.morph_merge_ease * morph.merge_until).max(f32::EPSILON)).clamp(0.0, 1.0);
    let ease_in = t * t * (3.0 - 2.0 * t);
    frame.spacing *= ease_in;
    frame.lensing *= ease_in;
    (frame, progress < morph.merge_until)
}

/// `fill` mixed toward the opaque `tint` by `prominence` (premultiplied, so a translucent fill
/// does not darken the tint): the Flat-mode stand-ins of glass.
fn tinted_fill(fill: [f32; 4], tint: [f32; 4], prominence: f32) -> [f32; 4] {
    let p = prominence.clamp(0.0, 1.0);
    let alpha = fill[3] * (1.0 - p) + p;
    if alpha <= 0.0 {
        return fill;
    }
    let mix = |f: f32, t: f32| (f * fill[3] * (1.0 - p) + t * p) / alpha;
    [mix(fill[0], tint[0]), mix(fill[1], tint[1]), mix(fill[2], tint[2]), alpha]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_index_in_compositing_order() {
        let order = [Level::Content, Level::Glass(1), Level::Glass(2), Level::Glass(3), Level::Overlay];
        for (i, level) in order.iter().enumerate() {
            assert_eq!(level.index(), i);
            assert_eq!(Level::from_index(i), *level);
        }
        assert_eq!(Level::Glass(2).glass_id(), Some(LevelId(2)));
        assert_eq!(Level::Overlay.glass_id(), None);
        assert!(Level::Glass(1) < Level::Glass(2) && Level::Glass(3) < Level::Overlay);
    }
}

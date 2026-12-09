//! Effect transforms (a node's scale, offset, rotation, press swell and animated frame) and the glass lints.

use super::*;

/// The transform of a node's whole subtree, glass included (physical px): what a node's effect record
/// (see `effect.rs`: its own scale, offset and rotation, the press swell and pull, an animated frame)
/// composes into.
pub(crate) struct Xf {
    pub(crate) scale: f32,
    pub(crate) offset: Vec2,
    pub(crate) stretch: Vec2,
    pub(crate) angle: f32,
    /// The glass's own linear transform (swell × stretch along its pull axis), also applied to
    /// everything inside it about the glass's centre: positions map exactly, sizes by the
    /// matrix's diagonal (exact for pulls along an axis).
    pub(crate) lin: Mat2,
    /// How a box is resized: per axis, the diagonal of `lin` without any rotation (boxes stay
    /// axis-aligned: the compositor has no rotated quads, rotation only moves positions).
    pub(crate) size: Vec2,
    /// The per-axis resize of an animated frame alone (the node's own glass shape takes it).
    pub(crate) ratio: Vec2,
    /// Text can only scale uniformly: it follows the horizontal scale, so a line of text
    /// grows and shrinks in width with the glass.
    pub(crate) text_scale: f32,
    /// Set for an animated frame (popover growing): the whole subtree is mapped from the
    /// layout frame onto the visual one, so items move with it instead of staying put.
    pub(crate) carry: Option<Carry>,
}

/// The shared stretch transform of glass and its content: `e` along the unit direction `dir`
/// (the glass's own shader: `(1 + e, 1 / (1 + e))` along/across, area preserving) after the
/// uniform `swell`. Returns the stretch angle and the full 2×2 matrix `swell · R·diag·Rᵀ`
/// the glass applies to its own points about its centre.
pub(crate) fn stretch_matrix(dir: Vec2, e: f32, swell: f32) -> (f32, Mat2) {
    let (along, across) = (1.0 + e, 1.0 / (1.0 + e));
    let (c, s) = (dir.x, dir.y);
    let m = Mat2::from_cols(
        Vec2::new(along * c * c + across * s * s, (along - across) * c * s),
        Vec2::new((along - across) * c * s, along * s * s + across * c * c),
    );
    (dir.y.atan2(dir.x), m * swell)
}

/// Maps the layout frame's centre onto the visual frame's.
pub(crate) struct Carry {
    pub(crate) from: Vec2,
    pub(crate) to: Vec2,
}

impl Xf {
    /// Where an item centred at `c` ends up (the glass's transform about its centre).
    pub(crate) fn place(&self, c: Vec2) -> Vec2 {
        match &self.carry {
            Some(carry) => carry.to + self.lin * (c - carry.from),
            None => c,
        }
    }

    /// Per-axis scale of a box.
    pub(crate) fn diag(&self) -> Vec2 {
        self.size
    }

    pub(crate) fn rect(&self, r: Rect) -> Rect {
        let size = r.size * self.diag();
        Rect { origin: self.place(r.center()) - size / 2.0, size }
    }

    /// For corner radii: the smaller scale.
    pub(crate) fn uniform(&self) -> f32 {
        self.diag().min_element()
    }
}

/// How much each stack held before a subtree was painted.
pub(crate) struct Mark {
    pub(crate) quads: usize,
    pub(crate) images: usize,
    pub(crate) icons: usize,
    pub(crate) text: usize,
    /// Layers of clipped subtrees.
    pub(crate) after: usize,
    /// Glass shapes of the pass (see `glass_marks`: taken after the node's own shape).
    pub(crate) glass: usize,
    /// Icons and text already in the stack's light-ink and dark-ink contents.
    pub(crate) light: (usize, usize),
    pub(crate) dark: (usize, usize),
}

impl Mark {
    const NONE: Mark =
        Mark { quads: 0, images: 0, icons: 0, text: 0, after: 0, glass: 0, light: (0, 0), dark: (0, 0) };

    /// The mark of a light-ink or dark-ink content: only icons and text.
    pub(crate) fn ink((icons, text): (usize, usize)) -> Mark {
        Mark { icons, text, ..Mark::NONE }
    }
}

pub(crate) fn marks(stacks: &[Stack<'_>]) -> Vec<Mark> {
    stacks
        .iter()
        .map(|s| Mark {
            quads: s.content.quads.len(),
            images: s.content.images.len(),
            icons: s.content.icons.len(),
            text: s.content.text.len(),
            after: s.after.len(),
            glass: s.glass.len(),
            light: (s.light_ink.icons.len(), s.light_ink.text.len()),
            dark: (s.dark_ink.icons.len(), s.dark_ink.text.len()),
        })
        .collect()
}

/// Moves what a held glass's subtree painted (from `from_depth` on) along with the glass,
/// clipped lists (a sheet's scrolled page) and their clip included.
pub(crate) fn transform_since(
    stacks: &mut [Stack<'_>],
    mark: &[Mark],
    glass_mark: Option<&[Mark]>,
    xf: &Xf,
    from_depth: usize,
) {
    for (d, stack) in stacks.iter_mut().enumerate().skip(from_depth) {
        let m = mark.get(d).unwrap_or(&Mark::NONE);
        // Glass nested in the subtree is deformed like everything else on the held glass.
        if let Some(gm) = glass_mark {
            let from = gm.get(d).map_or(0, |g| g.glass);
            for item in stack.glass.iter_mut().skip(from) {
                let shape = &mut item.shape;
                shape.center = xf.place(shape.center);
                shape.half_size *= xf.diag();
                shape.corner_radius *= xf.uniform();
            }
        }
        transform_content(&mut stack.content, m, xf);
        transform_content(&mut stack.light_ink, &Mark::ink(m.light), xf);
        transform_content(&mut stack.dark_ink, &Mark::ink(m.dark), xf);
        for layer in stack.after.iter_mut().skip(m.after) {
            match layer {
                Layer::Content(c) => {
                    transform_content(c, &Mark::NONE, xf);
                    c.clip = c.clip.map(|r| xf.rect(r));
                }
                Layer::Glass { shapes, .. } if glass_mark.is_some() => {
                    for shape in shapes {
                        shape.center = xf.place(shape.center);
                        shape.half_size *= xf.diag();
                        shape.corner_radius *= xf.uniform();
                    }
                }
                _ => {}
            }
        }
    }
}

pub(crate) fn transform_content(c: &mut Content<'_>, m: &Mark, xf: &Xf) {
    for q in c.quads.iter_mut().skip(m.quads) {
        q.rect = xf.rect(q.rect);
        q.radius *= xf.uniform();
    }
    for i in c.images.iter_mut().skip(m.images) {
        i.rect = xf.rect(i.rect);
    }
    for i in c.icons.iter_mut().skip(m.icons) {
        i.rect = xf.rect(i.rect);
    }
    for t in c.text.iter_mut().skip(m.text) {
        // Text scales uniformly about the centre of its box.
        let b = &mut t.bounds;
        let center = Vec2::new(b.left as f32 + b.right as f32, b.top as f32 + b.bottom as f32) / 2.0;
        let u = xf.text_scale;
        let placed = xf.place(center);
        let about = |p: Vec2| placed + (p - center) * u;
        let p = about(Vec2::new(t.left, t.top));
        t.left = p.x;
        t.top = p.y;
        t.scale *= u;
        let tl = about(Vec2::new(b.left as f32, b.top as f32));
        let br = about(Vec2::new(b.right as f32, b.bottom as f32));
        *b = glyphon::TextBounds {
            left: tl.x.floor() as i32,
            top: tl.y.floor() as i32,
            right: br.x.ceil() as i32,
            bottom: br.y.ceil() as i32,
        };
    }
}

/// How much of the pass's drop shadow a glass widget's shape casts: all of it for a panel, only
/// `glass.button_shadow` (none by default) for a button (a widget with an action, or a tinted
/// primary button), so nothing dark hangs around a button.
pub(crate) fn glass_shadow(widget: &Widget, theme: &Theme) -> f32 {
    if widget.action.is_some() || widget.button_tint { theme.glass_button_shadow() } else { 1.0 }
}

/// Merge audit: the members of one merge group only connect when they are drawn in the same
/// glass pass. A group whose members ended up in different layers (another plane, nesting
/// depth, level or fade) silently stays unmerged: this finds it. One line per violation.
pub fn merge_violations(layers: &[Layer<'_>]) -> Vec<String> {
    let mut seen: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, layer) in layers.iter().enumerate() {
        if let Layer::Glass { shapes, .. } = layer {
            for g in shapes.iter().filter_map(|s| s.group) {
                let at = seen.entry(g.id).or_default();
                if !at.contains(&i) {
                    at.push(i);
                }
            }
        }
    }
    let mut out: Vec<String> = seen
        .into_iter()
        .filter(|(_, at)| at.len() > 1)
        .map(|(id, at)| {
            format!("merge group {id} is split over glass layers {at:?}: its members cannot connect")
        })
        .collect();
    out.sort();
    out
}

/// Backing audit: every plate that backs glass (`Quad::backing`: a menu's soft plate, the card
/// a sheet turns into under a popup, a veil) must lie within the bounds of some glass shape (grown
/// by `tol` physical px). A plate that stayed behind when its glass was dragged, pressed or
/// swollen pokes out of the glass it belongs to, which is what this finds. One line per
/// violation (empty: clean).
pub fn backing_violations(layers: &[Layer<'_>], tol: f32) -> Vec<String> {
    let shapes: Vec<&GlassShape> = layers
        .iter()
        .filter_map(|l| match l {
            Layer::Glass { shapes, .. } => Some(shapes.iter()),
            _ => None,
        })
        .flatten()
        .collect();
    let inside = |q: &Quad| {
        shapes.iter().any(|g| {
            // A stretched shape reaches `stretch` times further along its pull axis.
            let reach = g.half_size * g.stretch.max_element().max(1.0);
            let (lo, hi) = (g.center - reach - Vec2::splat(tol), g.center + reach + Vec2::splat(tol));
            let (qlo, qhi) = (q.rect.origin, q.rect.origin + q.rect.size);
            // Soft plates blur past their rect by their softness; only the rect has to fit.
            qlo.x >= lo.x && qlo.y >= lo.y && qhi.x <= hi.x && qhi.y <= hi.y
        })
    };
    let mut out = Vec::new();
    for (i, layer) in layers.iter().enumerate() {
        let Layer::Content(content) = layer else { continue };
        for q in content.quads.iter().filter(|q| q.backing) {
            if !inside(q) {
                out.push(format!(
                    "layer {i}: a backing plate at ({:.0}, {:.0}) {:.0}x{:.0} sticks out of its glass",
                    q.rect.origin.x, q.rect.origin.y, q.rect.size.x, q.rect.size.y
                ));
            }
        }
    }
    out
}

/// Flat mode audit: what in a painted frame is glass or imitates it. Flat mode draws solid
/// cards with a hairline border and a subtle shadow, nothing else: no glass pass, no ring
/// thicker than the border (a rim), no knocked-out shadow (it leaves a bright crescent) and no
/// shadow heavier than the heaviest flat card. One line per violation (empty: clean).
pub fn flat_violations(layers: &[Layer<'_>], scale: f32) -> Vec<String> {
    let (_, max_blur, strength) = theme::FLAT_SHADOW[2];
    // The darkest chrome (the player's, dark in every scheme) has the strongest shadows.
    let max_alpha = strength[0].max(strength[1]);
    let mut out = Vec::new();
    for (i, layer) in layers.iter().enumerate() {
        match layer {
            Layer::Glass { shapes, .. } => {
                out.push(format!("layer {i}: a glass pass of {} shapes", shapes.len()));
            }
            Layer::Content(content) => {
                for q in &content.quads {
                    let at = format!(
                        "layer {i} quad at ({:.0}, {:.0}) {:.0}x{:.0}",
                        q.rect.origin.x, q.rect.origin.y, q.rect.size.x, q.rect.size.y
                    );
                    if q.ring > FLAT_BORDER * scale * 1.5 + 0.5 {
                        out.push(format!("{at}: a {:.1}px ring (rim)", q.ring));
                    }
                    if q.knockout {
                        out.push(format!("{at}: a knockout shadow"));
                    }
                    if q.softness > max_blur * scale + 0.5
                        || (q.softness > 0.0 && q.color[3] > max_alpha + 0.01)
                    {
                        out.push(format!(
                            "{at}: a heavy shadow (blur {:.0}, alpha {:.2})",
                            q.softness, q.color[3]
                        ));
                    }
                }
            }
            Layer::Image(_) => {}
        }
    }
    out
}

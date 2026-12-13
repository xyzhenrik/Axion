//! What glass to draw: shapes, their containers, and the scene of one glass level.

/// A rectangle in physical pixels of the frame (origin top left).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center(&self) -> [f32; 2] {
        [self.x + 0.5 * self.w, self.y + 0.5 * self.h]
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    /// The rectangle grown by `d` on every side (shrunk for negative `d`).
    pub fn outset(&self, d: f32) -> Self {
        Self::new(self.x - d, self.y - d, (self.w + 2.0 * d).max(0.0), (self.h + 2.0 * d).max(0.0))
    }

    /// The smallest rectangle holding both (an empty one is ignored).
    pub fn union(&self, o: &Self) -> Self {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Self::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }

    /// The overlap, or an empty rectangle.
    pub fn intersect(&self, o: &Self) -> Self {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = (self.right().min(o.right()), self.bottom().min(o.bottom()));
        if r <= x || b <= y { Self::default() } else { Self::new(x, y, r - x, b - y) }
    }

    pub fn intersects(&self, o: &Self) -> bool {
        !self.intersect(o).is_empty()
    }

    /// Whether `o` lies completely inside.
    pub fn contains(&self, o: &Self) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }

    /// Linear interpolation between two rectangles.
    pub fn lerp(&self, o: &Self, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Self::new(m(self.x, o.x), m(self.y, o.y), m(self.w, o.w), m(self.h, o.h))
    }
}

/// The outline of a glass shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeKind {
    /// Rounded rectangle with continuous (squircle-like) corners; `radius` in px.
    RoundedRect { radius: f32 },
    /// Fully rounded short sides: Apple's default glass shape.
    Capsule,
    /// A circle inscribed in the rectangle's shorter side.
    Circle,
}

/// The edge of a shape an [`Arrow`] sits on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArrowEdge {
    /// On the top edge, pointing up (a popover below its anchor).
    #[default]
    Top,
    /// On the bottom edge, pointing down (a popover above its anchor).
    Bottom,
}

/// A popover's arrow: a small rounded triangle on the top or bottom edge of a rounded
/// rectangle, part of the same outline (smooth union, so rim, shadow and refraction run around
/// it without a seam). All lengths in the shape's units (px for glass).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrow {
    /// The tip's x.
    pub x: f32,
    pub edge: ArrowEdge,
    /// Width at the edge and height past it.
    pub width: f32,
    pub height: f32,
    /// Rounding of the tip.
    pub tip_radius: f32,
    /// Fillet where the arrow meets the edge (the smooth-union radius).
    pub base_radius: f32,
}

impl Arrow {
    /// Whether it draws anything.
    pub fn is_visible(&self) -> bool {
        self.width > 0.0 && self.height > 0.0
    }

    /// The tip's point for a shape of `rect`.
    pub fn tip(&self, rect: Rect) -> [f32; 2] {
        match self.edge {
            ArrowEdge::Top => [self.x, rect.y - self.height],
            ArrowEdge::Bottom => [self.x, rect.bottom() + self.height],
        }
    }

    /// The area the arrow adds outside `rect`.
    pub fn bounds(&self, rect: Rect) -> Rect {
        if !self.is_visible() {
            return Rect::default();
        }
        let y = match self.edge {
            ArrowEdge::Top => rect.y - self.height,
            ArrowEdge::Bottom => rect.bottom(),
        };
        Rect::new(self.x - 0.5 * self.width, y, self.width, self.height)
    }

    /// How far from a side edge the tip must stay for the whole arrow to sit on the straight
    /// part of the edge: past the corner's `extent` (where its curve ends: for continuous
    /// corners longer than the radius, see [`continuous_corner`]), the fillet and half the width.
    pub fn edge_inset(&self, extent: f32) -> f32 {
        extent + self.base_radius + 0.5 * self.width
    }

    /// The arrow with its tip moved onto the straight part of `rect`'s edge (`extent`: where
    /// the corner's curve ends, see [`Arrow::edge_inset`]), or as close to the middle as the edge
    /// allows.
    pub fn clamped(mut self, rect: Rect, extent: f32) -> Self {
        let inset = self.edge_inset(extent);
        let (lo, hi) = (rect.x + inset, rect.right() - inset);
        self.x = if lo <= hi { self.x.clamp(lo, hi) } else { rect.center()[0] };
        self
    }

    /// Scaled by `k` about its tip (the tip stays where it points).
    pub fn scaled(mut self, k: f32) -> Self {
        let k = k.max(0.0);
        self.width *= k;
        self.height *= k;
        self.tip_radius *= k;
        self.base_radius *= k;
        self
    }

    /// The arrow for a shape scaled by `k` (all lengths, positions in the scaled space).
    pub fn to_scale(mut self, k: f32) -> Self {
        self.x *= k;
        self.scaled(k)
    }

    /// What the shaders take for a shape of `rect`: the apex of the inner (unrounded)
    /// triangle, `tan` of its half angle, the signed depth to its base (positive: the base lies
    /// below the apex), then the tip radius and the fillet. Rounding the inner triangle by the
    /// tip radius gives the arrow's outline; its base reaches into the rectangle so the union
    /// has no gap.
    pub fn gpu(&self, rect: Rect) -> ([f32; 4], [f32; 2]) {
        if !self.is_visible() {
            return ([0.0; 4], [0.0; 2]);
        }
        let half = 0.5 * self.width;
        let tan = half / self.height;
        let sin = half / half.hypot(self.height);
        let r = self.tip_radius.clamp(0.0, 0.5 * half.min(self.height));
        // The rounded tip's circle touches both sides: its centre lies r / sin below the tip.
        let shift = r / sin.max(1e-3);
        let [tx, ty] = self.tip(rect);
        // Deep enough that the triangle's base (not part of the outline) lies past the refraction
        // band: nearer the edge its distance would bend the band's normals into a visible seam
        // under the arrow.
        let into = (2.0 * self.height + r).min(0.5 * rect.h);
        let (sign, apex) = match self.edge {
            ArrowEdge::Top => (1.0, ty + shift),
            ArrowEdge::Bottom => (-1.0, ty - shift),
        };
        let depth = (self.height - shift + into).max(0.0);
        ([tx, apex, tan, sign * depth], [r, self.base_radius.max(0.0)])
    }
}

/// Apple's two glass variants. Never mix them inside one container (spec §1.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    /// Blur plus luminosity adjustment; used almost everywhere.
    #[default]
    Regular,
    /// Highly translucent, not adaptive; only over media. Dimmed over bright backdrops.
    Clear,
    /// The interaction lens of a pressed or dragged thumb (switch and slider knobs, a segmented
    /// control's selection): no blur and no material at all. The sharp backdrop shows through,
    /// minified (`GlassTokens::lens_minify`: the content under the lens looks a little
    /// smaller, nothing outside it changes), bent and split into colours at the rim
    /// (`lens_band`, `lens_refraction`, `lens_dispersion`), its ends shaded (`lens_shade`),
    /// with a thin specular rim along its top and bottom (`lens_rim`) and a dark hairline
    /// (`lens_edge`, `lens_edge_width`).
    Lens,
}

/// Tinted glass (prominent buttons): a colour that follows the backdrop's brightness, never a
/// solid fill. `color` is straight sRGB (0–1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub color: [f32; 3],
    /// 0 = untinted, 1 = fully the tint's hue (lightness still follows the backdrop).
    pub prominence: f32,
}

/// Light from within the glass at the press point (spec §1.3 press glow).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    /// Press point in px.
    pub point: [f32; 2],
    /// 0 = none, 1 = the full hover shine; up to 2 while a button is held (the click pulse).
    pub strength: f32,
}

/// Stable caller-chosen identity of a container: keys the light/dark flip hysteresis across
/// frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContainerId(pub u64);

/// Which face (light or dark glass) a container shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Face {
    /// Follow the appearance (Light/Dark mode). Large glass (sidebars, menus, popovers) adapts but
    /// never flips.
    #[default]
    Appearance,
    /// Small glass: flip light/dark with the backdrop under the container (luma probe with
    /// hysteresis, see [`crate::FlipState`]). Until the first probe result arrives this is
    /// [`Face::Appearance`].
    Auto,
    /// A fixed blend, 0 = dark face, 1 = light face (for callers that animate the flip).
    Fixed(f32),
}

/// Groups shapes that render together and may merge, like `GlassEffectContainer(spacing:)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassContainer {
    pub id: ContainerId,
    /// Smooth-union radius in px: members closer than this blend into one drop. 0 = members
    /// never merge (they still share the light/dark decision and the press glow).
    pub spacing: f32,
    pub face: Face,
    /// What the container's glass samples (px): the blur and refraction repeat this rect's
    /// edge instead of reaching past it (bars beside the page show the bar, never the page).
    /// `None`: everything around the glass.
    pub backdrop: Option<Rect>,
    /// Where the container's glass (and shadow) may show (px): a scroll view or panel around
    /// it cuts the glass at its edge. `None`: everywhere.
    pub clip: Option<GlassClip>,
}

/// A rounded rectangle (px) that cuts glass off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassClip {
    pub rect: Rect,
    pub radius: f32,
}

impl GlassClip {
    /// The part of the clip left after cutting by `inner` (its radius when it sets the corners).
    pub fn intersect(self, inner: GlassClip) -> GlassClip {
        let rect = self.rect.intersect(&inner.rect);
        let radius = if inner.rect == rect { inner.radius } else { self.radius };
        GlassClip { rect, radius }
    }
}

impl GlassContainer {
    pub fn new(id: u64, spacing: f32) -> Self {
        Self { id: ContainerId(id), spacing, face: Face::Appearance, backdrop: None, clip: None }
    }

    pub fn clip(mut self, clip: Option<GlassClip>) -> Self {
        self.clip = clip;
        self
    }

    pub fn face(mut self, face: Face) -> Self {
        self.face = face;
        self
    }

    pub fn backdrop(mut self, bounds: Option<Rect>) -> Self {
        self.backdrop = bounds;
        self
    }
}

/// One piece of glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassShape {
    pub rect: Rect,
    pub kind: ShapeKind,
    pub variant: Variant,
    pub tint: Option<Tint>,
    pub press: Option<Press>,
    /// Index into the level's container list.
    pub container: usize,
    /// Fade in/out: ramps the lensing and the material together, never a plain opacity
    /// (spec §1.1). 0 = invisible (exactly the backdrop), 1 = full glass.
    pub lensing: f32,
    /// A popover's arrow, part of the outline (rounded rectangles only).
    pub arrow: Option<Arrow>,
}

impl GlassShape {
    pub fn new(rect: Rect, kind: ShapeKind, container: usize) -> Self {
        Self {
            rect,
            kind,
            variant: Variant::Regular,
            tint: None,
            press: None,
            container,
            lensing: 1.0,
            arrow: None,
        }
    }

    pub fn capsule(rect: Rect, container: usize) -> Self {
        Self::new(rect, ShapeKind::Capsule, container)
    }

    pub fn rounded(rect: Rect, radius: f32, container: usize) -> Self {
        Self::new(rect, ShapeKind::RoundedRect { radius }, container)
    }

    pub fn circle(rect: Rect, container: usize) -> Self {
        Self::new(rect, ShapeKind::Circle, container)
    }

    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }

    pub fn tint(mut self, color: [f32; 3], prominence: f32) -> Self {
        self.tint = Some(Tint { color, prominence });
        self
    }

    pub fn press(mut self, point: [f32; 2], strength: f32) -> Self {
        self.press = Some(Press { point, strength });
        self
    }

    pub fn lensing(mut self, lensing: f32) -> Self {
        self.lensing = lensing;
        self
    }

    pub fn arrow(mut self, arrow: Arrow) -> Self {
        self.arrow = Some(arrow);
        self
    }

    /// The outline and its arrow: everything the shape covers.
    pub fn bounds(&self) -> Rect {
        let outline = self.outline();
        self.arrow.map_or(outline, |a| outline.union(&a.bounds(outline)))
    }

    /// The outline actually drawn: a circle is centred in its rectangle.
    pub fn outline(&self) -> Rect {
        match self.kind {
            ShapeKind::Circle => {
                let s = self.rect.w.min(self.rect.h);
                let [cx, cy] = self.rect.center();
                Rect::new(cx - 0.5 * s, cy - 0.5 * s, s, s)
            }
            _ => self.rect,
        }
    }

    /// Corner radius in px, limited to what fits.
    pub fn radius(&self) -> f32 {
        let r = self.outline();
        let half = 0.5 * r.w.min(r.h);
        match self.kind {
            ShapeKind::RoundedRect { radius } => radius.clamp(0.0, half),
            ShapeKind::Capsule | ShapeKind::Circle => half,
        }
    }
}

/// How close (px) to half the shorter side a radius must be to count as fully rounded.
pub const ROUND_SNAP: f32 = 0.5;

/// Maps an Apple continuous ("smoothed") corner of `radius` to a superellipse corner: returns
/// the corner's extent along each edge and its exponent. Figma's smoothed-corner geometry is
/// matched within 0.74 % of the radius (fit carried over from axion-liquid). Smoothing shrinks
/// when the corner would not fit in `budget` (half the shorter side), so capsules stay round.
/// A fully rounded shape (the radius within `ROUND_SNAP` px of the budget: circles, capsules)
/// gets exact circular ends with no smoothing at all; smoothing on those read as flat sides.
pub fn continuous_corner(radius: f32, smoothing: f32, budget: f32) -> (f32, f32) {
    let r = radius.min(budget).max(0.0);
    if r <= 0.0 {
        return (0.0, 2.0);
    }
    if budget - r <= ROUND_SNAP {
        return (budget, 2.0);
    }
    let s = smoothing.clamp(0.0, 1.0).min((budget / r - 1.0).max(0.0));
    (r * (1.0 + 0.42 * s + 0.18 * s * s), 2.0 + 0.95 * s + 0.6 * s * s)
}

/// Everything drawn at one glass level (Glass(1): toolbar; Glass(2): popovers, menus, sheets).
/// Containers are drawn in list order; shapes in different containers never merge.
#[derive(Clone, Debug, Default)]
pub struct GlassScene {
    pub containers: Vec<GlassContainer>,
    pub shapes: Vec<GlassShape>,
}

impl GlassScene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a container and returns its index for [`GlassShape::container`].
    pub fn container(&mut self, container: GlassContainer) -> usize {
        self.containers.push(container);
        self.containers.len() - 1
    }

    pub fn add(&mut self, shape: GlassShape) {
        self.shapes.push(shape);
    }

    pub fn is_empty(&self) -> bool {
        self.shapes.iter().all(|s| s.lensing <= 0.0 || s.rect.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_set_operations() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(5.0, 5.0, 10.0, 10.0);
        assert_eq!(a.union(&b), Rect::new(0.0, 0.0, 15.0, 15.0));
        assert_eq!(a.intersect(&b), Rect::new(5.0, 5.0, 5.0, 5.0));
        assert!(!a.intersects(&Rect::new(20.0, 0.0, 5.0, 5.0)));
        assert!(a.outset(1.0).contains(&a));
        assert_eq!(Rect::default().union(&a), a);
    }

    #[test]
    fn capsules_keep_round_ends() {
        let (extent, n) = continuous_corner(18.0, 0.6, 18.0);
        assert_eq!((extent, n), (18.0, 2.0));
        let (extent, n) = continuous_corner(10.0, 0.6, 50.0);
        assert!(extent > 10.0 && n > 2.5);
    }

    #[test]
    fn fully_rounded_shapes_are_exact_circles() {
        // Circles and capsules: a circular arc (exponent 2) of exactly half the shorter side,
        // also when the radius asked for falls a fraction of a pixel short of it.
        for (radius, budget) in [(20.0, 20.0), (19.6, 20.0), (99.0, 18.0), (17.5, 17.75)] {
            assert_eq!(continuous_corner(radius, 0.6, budget), (budget, 2.0), "{radius} of {budget}");
        }
        // A smaller radius keeps its continuous corner.
        let (extent, n) = continuous_corner(12.0, 0.6, 20.0);
        assert!(extent > 12.0 && n > 2.5, "{extent} {n}");
        // Glass shapes: circles and capsules come out exact.
        for shape in [
            GlassShape::circle(Rect::new(0.0, 0.0, 40.0, 40.0), 0),
            GlassShape::capsule(Rect::new(0.0, 0.0, 120.0, 36.0), 0),
            GlassShape::rounded(Rect::new(0.0, 0.0, 36.0, 36.0), 18.0, 0),
        ] {
            let half = 0.5 * shape.outline().w.min(shape.outline().h);
            assert_eq!(continuous_corner(shape.radius(), 0.6, half), (half, 2.0), "{shape:?}");
        }
    }

    #[test]
    fn circle_is_centred() {
        let s = GlassShape::circle(Rect::new(0.0, 0.0, 40.0, 20.0), 0);
        assert_eq!(s.outline(), Rect::new(10.0, 0.0, 20.0, 20.0));
        assert_eq!(s.radius(), 10.0);
    }

    fn arrow(x: f32, edge: ArrowEdge) -> Arrow {
        Arrow { x, edge, width: 20.0, height: 10.0, tip_radius: 2.0, base_radius: 4.0 }
    }

    #[test]
    fn arrow_tip_and_bounds() {
        let r = Rect::new(100.0, 50.0, 200.0, 100.0);
        let a = arrow(150.0, ArrowEdge::Top);
        assert_eq!(a.tip(r), [150.0, 40.0]);
        assert_eq!(a.bounds(r), Rect::new(140.0, 40.0, 20.0, 10.0));
        let b = arrow(150.0, ArrowEdge::Bottom);
        assert_eq!(b.tip(r), [150.0, 160.0]);
        let s = GlassShape::rounded(r, 16.0, 0).arrow(a);
        assert_eq!(s.bounds(), Rect::new(100.0, 40.0, 200.0, 110.0));
    }

    #[test]
    fn arrow_stays_on_the_straight_edge() {
        let r = Rect::new(100.0, 50.0, 200.0, 100.0);
        // Inset: radius 16 + fillet 4 + half width 10.
        assert_eq!(arrow(105.0, ArrowEdge::Top).clamped(r, 16.0).x, 130.0);
        assert_eq!(arrow(299.0, ArrowEdge::Top).clamped(r, 16.0).x, 270.0);
        assert_eq!(arrow(180.0, ArrowEdge::Top).clamped(r, 16.0).x, 180.0);
        // No straight edge left: the middle.
        let narrow = Rect::new(0.0, 0.0, 40.0, 40.0);
        assert_eq!(arrow(5.0, ArrowEdge::Top).clamped(narrow, 20.0).x, 20.0);
    }

    #[test]
    fn arrow_gpu_reaches_into_the_shape() {
        let r = Rect::new(0.0, 100.0, 200.0, 100.0);
        let (g, radii) = arrow(50.0, ArrowEdge::Top).gpu(r);
        assert_eq!(g[0], 50.0);
        // The apex lies below the tip, the base below the edge.
        assert!(g[1] > 90.0 && g[1] < 100.0);
        assert!(g[1] + g[3] > 100.0);
        assert!((g[2] - 1.0).abs() < 1e-6);
        assert_eq!(radii, [2.0, 4.0]);
        let (g, _) = arrow(50.0, ArrowEdge::Bottom).gpu(r);
        assert!(g[1] > 200.0 && g[1] + g[3] < 200.0);
    }
}

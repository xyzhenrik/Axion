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

/// Apple's two glass variants. Never mix them inside one container (spec §1.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    /// Blur plus luminosity adjustment; used almost everywhere.
    #[default]
    Regular,
    /// Highly translucent, not adaptive; only over media. Dimmed over bright backdrops.
    Clear,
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
    /// 0 = none, 1 = a fully held press.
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
}

impl GlassContainer {
    pub fn new(id: u64, spacing: f32) -> Self {
        Self { id: ContainerId(id), spacing, face: Face::Appearance }
    }

    pub fn face(mut self, face: Face) -> Self {
        self.face = face;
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
}

impl GlassShape {
    pub fn new(rect: Rect, kind: ShapeKind, container: usize) -> Self {
        Self { rect, kind, variant: Variant::Regular, tint: None, press: None, container, lensing: 1.0 }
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

/// Maps an Apple continuous ("smoothed") corner of `radius` to a superellipse corner: returns
/// the corner's extent along each edge and its exponent. Figma's smoothed-corner geometry is
/// matched within 0.74 % of the radius (fit carried over from axion-liquid). Smoothing shrinks
/// when the corner would not fit in `budget` (half the shorter side), so capsules stay round.
pub fn continuous_corner(radius: f32, smoothing: f32, budget: f32) -> (f32, f32) {
    let r = radius.min(budget).max(0.0);
    if r <= 0.0 {
        return (0.0, 2.0);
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
    fn circle_is_centred() {
        let s = GlassShape::circle(Rect::new(0.0, 0.0, 40.0, 20.0), 0);
        assert_eq!(s.outline(), Rect::new(10.0, 0.0, 20.0, 20.0));
        assert_eq!(s.radius(), 10.0);
    }
}

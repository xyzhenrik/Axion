//! Enter and exit transitions of keys that appear and disappear.
//!
//! A key with a transition fades (or scales, or morphs) in when it first appears. When it
//! disappears from the build, the kit keeps a *ghost*: a copy of what it drew last, which then
//! animates out and is dropped. Reduce Motion turns every transition into a cross-fade.

use axion_anim::MotionToken;
use axion_glass::{Arrow, GlassContainer, GlassShape, Rect};

use crate::draw::{DrawList, Prim};
use crate::key::KeyId;

/// How a key enters and leaves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Transition {
    /// Appears and disappears at once.
    #[default]
    None,
    /// Fades (`motion.menu_plain`).
    Fade,
    /// Fades while scaling from `Tuning::scale_from` (`motion.morph_open` / `morph_close`):
    /// alerts and toasts.
    Scale,
    /// Popovers and menus, like on macOS: they appear almost at once "out of nothing", a quick
    /// ease-out fade (`motion.popover_in`) with a tiny scale from `motion.popover_scale_from`
    /// about `origin` (absolute pt: the arrow's tip, or the anchor point), and leave with an
    /// even quicker fade (`motion.popover_out`). Reduce Motion: the fade alone.
    Pop {
        /// The point the panel scales about (absolute pt).
        origin: [f32; 2],
    },
    /// A cell that splits off its neighbour `from` (the cell before it, or after it for a first
    /// cell): it emerges from `from`'s place and slides to its own (`motion.split`); when it
    /// goes it slides back into `from` and fades. Reduce Motion: at once. Set by
    /// [`crate::Ui::glass_group`] and `.splits()` containers on their cells.
    Split { from: KeyId },
}

impl Transition {
    pub(crate) fn enter_motion(self) -> MotionToken {
        match self {
            Transition::Fade | Transition::None => MotionToken::MenuIn,
            Transition::Scale => MotionToken::MorphOpen,
            Transition::Pop { .. } => MotionToken::PopoverIn,
            Transition::Split { .. } => MotionToken::Split,
        }
    }

    pub(crate) fn exit_motion(self) -> MotionToken {
        match self {
            Transition::Fade | Transition::None => MotionToken::MenuOut,
            Transition::Scale => MotionToken::MorphClose,
            Transition::Pop { .. } => MotionToken::PopoverOut,
            Transition::Split { .. } => MotionToken::Split,
        }
    }

    /// The point a scaling transition scales about (absolute pt), when it has a fixed one.
    pub(crate) fn origin(self) -> Option<[f32; 2]> {
        match self {
            Transition::Pop { origin } => Some(origin),
            _ => None,
        }
    }
}

/// How much of a transition shows at presence `p`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    /// Opacity of the shape (glass lensing, fills).
    pub shape_alpha: f32,
    /// Opacity of the content on it.
    pub content_alpha: f32,
    /// Scale about the centre (or the transition's origin).
    pub scale: f32,
}

impl Look {
    pub const FULL: Look = Look { shape_alpha: 1.0, content_alpha: 1.0, scale: 1.0 };

    /// `moves`: false under Reduce Motion (no scaling). `scale_from`: [`Transition::Scale`]'s
    /// start scale; `pop_from`: [`Transition::Pop`]'s.
    pub fn at(transition: Transition, p: f32, moves: bool, scale_from: f32, pop_from: f32) -> Look {
        let a = p.clamp(0.0, 1.0);
        // A spring may overshoot: let the scale follow it, the alpha may not.
        let grow = |from: f32| if moves { from + (1.0 - from) * p.max(0.0) } else { 1.0 };
        match transition {
            Transition::None => Look::FULL,
            Transition::Fade => Look { shape_alpha: a, content_alpha: a, scale: 1.0 },
            Transition::Scale => Look { shape_alpha: a, content_alpha: a, scale: grow(scale_from) },
            Transition::Pop { .. } => Look { shape_alpha: a, content_alpha: a, scale: grow(pop_from) },
            // The shape slides (see the emitter); the content shows as it comes out.
            Transition::Split { .. } => Look { shape_alpha: 1.0, content_alpha: a, scale: 1.0 },
        }
    }
}

/// A copied piece of a ghost.
#[derive(Clone, Debug)]
pub(crate) enum GhostItem {
    Prim { layer: u8, prim: Prim },
    Glass { layer: u8, shape: GlassShape, container: GlassContainer },
}

/// What a disappeared key drew last (physical px).
#[derive(Clone, Debug)]
pub struct Ghost {
    pub(crate) key: KeyId,
    pub(crate) transition: Transition,
    pub(crate) items: Vec<GhostItem>,
    /// Text of the ghost's text prims (their refs point here).
    pub(crate) text: String,
    pub(crate) bounds: Rect,
}

impl Ghost {
    /// Copies everything `key` and its descendants drew in `list`.
    pub(crate) fn capture(list: &DrawList, key: KeyId, transition: Transition) -> Ghost {
        let mut ghost =
            Ghost { key, transition, items: Vec::new(), text: String::new(), bounds: Rect::default() };
        for (index, layer) in list.layers.iter().enumerate() {
            let index = index as u8;
            for (shape, &owner) in layer.glass.shapes.iter().zip(&layer.glass_owner) {
                if list.owned_by(owner, key) {
                    let container = layer.glass.containers[shape.container];
                    ghost.bounds = ghost.bounds.union(&shape.rect);
                    ghost.items.push(GhostItem::Glass { layer: index, shape: *shape, container });
                }
            }
            // The subtree's own clips come along (a panel's rounded corners stay rounded while
            // it leaves), kept balanced: a pop without its push is dropped, a push without its
            // pop is closed at the end of the layer.
            let mut depth = 0u32;
            for (prim, &owner) in layer.prims.iter().zip(&layer.prim_owner) {
                if !list.owned_by(owner, key) {
                    continue;
                }
                let mut prim = *prim;
                match &mut prim {
                    Prim::PushClip { .. } => {
                        depth += 1;
                        ghost.items.push(GhostItem::Prim { layer: index, prim });
                        continue;
                    }
                    Prim::PopClip => {
                        if depth > 0 {
                            depth -= 1;
                            ghost.items.push(GhostItem::Prim { layer: index, prim });
                        }
                        continue;
                    }
                    Prim::Text { text, .. } => {
                        let start = ghost.text.len() as u32;
                        ghost.text.push_str(list.text(*text));
                        *text = crate::draw::TextRef { start, end: ghost.text.len() as u32 };
                    }
                    _ => {}
                }
                ghost.bounds = ghost.bounds.union(&prim.bounds());
                ghost.items.push(GhostItem::Prim { layer: index, prim });
            }
            for _ in 0..depth {
                ghost.items.push(GhostItem::Prim { layer: index, prim: Prim::PopClip });
            }
        }
        ghost
    }
}

/// Scales `r` about `(cx, cy)`.
pub(crate) fn scale_rect(r: Rect, k: f32, cx: f32, cy: f32) -> Rect {
    if k == 1.0 {
        return r;
    }
    Rect::new(cx + (r.x - cx) * k, cy + (r.y - cy) * k, r.w * k, r.h * k)
}

/// Scales an arrow (px) about `cx` like [`scale_rect`].
pub(crate) fn scale_arrow(a: Arrow, k: f32, cx: f32) -> Arrow {
    if k == 1.0 {
        return a;
    }
    Arrow { x: cx + (a.x - cx) * k, ..a.scaled(k) }
}

/// Multiplies a colour's alpha.
pub(crate) fn fade(mut c: [f32; 4], alpha: f32) -> [f32; 4] {
    c[3] *= alpha;
    c
}

/// The prim at `alpha` and scale `k` about `c`, then moved by `d`.
pub(crate) fn transform_prim(prim: Prim, alpha: f32, k: f32, c: [f32; 2], d: [f32; 2]) -> Prim {
    let [cx, cy] = c;
    let s = |r: Rect| {
        let r = scale_rect(r, k, cx, cy);
        Rect::new(r.x + d[0], r.y + d[1], r.w, r.h)
    };
    match prim {
        Prim::Rect { rect, radius, color } => {
            Prim::Rect { rect: s(rect), radius: radius * k, color: fade(color, alpha) }
        }
        Prim::Stroke { rect, radius, width, color } => {
            Prim::Stroke { rect: s(rect), radius: radius * k, width: width * k, color: fade(color, alpha) }
        }
        Prim::Text { rect, text, role, emphasized, size, line_height, color, align } => Prim::Text {
            rect: s(rect),
            text,
            role,
            emphasized,
            size: size * k,
            line_height: line_height * k,
            color: fade(color, alpha),
            align,
        },
        Prim::Icon { rect, icon, weight, color, rotation } => {
            Prim::Icon { rect: s(rect), icon, weight, color: fade(color, alpha), rotation }
        }
        Prim::Image { rect, radius, id, opacity, uv } => {
            Prim::Image { rect: s(rect), radius: radius * k, id, opacity: opacity * alpha, uv }
        }
        Prim::Shadow { rect, radius, offset_y, blur, color, covered } => Prim::Shadow {
            rect: s(rect),
            radius: radius * k,
            offset_y: offset_y * k,
            blur: blur * k,
            color: fade(color, alpha),
            covered,
        },
        Prim::Callout { rect, radius, arrow, paint, color } => Prim::Callout {
            rect: s(rect),
            radius: radius * k,
            arrow: {
                let a = scale_arrow(arrow, k, cx);
                Arrow { x: a.x + d[0], ..a }
            },
            paint: paint.scaled(k),
            color: fade(color, alpha),
        },
        Prim::PushClip { rect, radius } => Prim::PushClip { rect: s(rect), radius: radius * k },
        Prim::PopClip => Prim::PopClip,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks() {
        assert_eq!(Look::at(Transition::None, 0.0, true, 0.9, 0.97), Look::FULL);
        let fade = Look::at(Transition::Fade, 0.25, true, 0.9, 0.97);
        assert_eq!((fade.shape_alpha, fade.content_alpha, fade.scale), (0.25, 0.25, 1.0));
        let scale = Look::at(Transition::Scale, 0.5, true, 0.9, 0.97);
        assert!((scale.scale - 0.95).abs() < 1e-6);
        assert_eq!(Look::at(Transition::Scale, 0.5, false, 0.9, 0.97).scale, 1.0);
        // A popover: a fade with a tiny scale, both from the first frame (no blob phase).
        let pop = Transition::Pop { origin: [10.0, 20.0] };
        let early = Look::at(pop, 0.3, true, 0.9, 0.97);
        assert_eq!((early.shape_alpha, early.content_alpha), (0.3, 0.3));
        assert!((early.scale - 0.979).abs() < 1e-5, "{early:?}");
        let reduced = Look::at(pop, 0.3, false, 0.9, 0.97);
        assert_eq!((reduced.content_alpha, reduced.scale), (0.3, 1.0));
        let split = Look::at(Transition::Split { from: KeyId(5) }, 0.4, true, 0.9, 0.97);
        assert_eq!((split.shape_alpha, split.content_alpha, split.scale), (1.0, 0.4, 1.0));
    }
}

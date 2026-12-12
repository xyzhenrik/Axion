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
    /// Fades while scaling from `Tuning::scale_from` (`motion.morph_open` / `morph_close`).
    Scale,
    /// Grows out of another key's shape and shrinks back into it (popover/menu/sheet morphs,
    /// plan §4.3). Content fades in from `motion.morph_content_from`, easing in, so it is
    /// legible about when the shape settles (spec §2.2: ≈ 0.40 s). While the morph is below
    /// `motion.morph_merge_until` the panel's glass joins its anchor's container (the blob
    /// leaves the bar), and it stays round until it nears its own corner radius.
    MorphFrom(KeyId),
}

impl Transition {
    pub(crate) fn enter_motion(self) -> MotionToken {
        match self {
            Transition::Fade | Transition::None => MotionToken::MenuIn,
            Transition::Scale | Transition::MorphFrom(_) => MotionToken::MorphOpen,
        }
    }

    pub(crate) fn exit_motion(self) -> MotionToken {
        match self {
            Transition::Fade | Transition::None => MotionToken::MenuOut,
            Transition::Scale | Transition::MorphFrom(_) => MotionToken::MorphClose,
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
    /// Scale about the centre.
    pub scale: f32,
}

impl Look {
    pub const FULL: Look = Look { shape_alpha: 1.0, content_alpha: 1.0, scale: 1.0 };

    /// `moves`: false under Reduce Motion (no scaling). `content_from`: presence at which
    /// morph content starts to fade in. `scale_from`: [`Transition::Scale`]'s start scale.
    pub fn at(transition: Transition, p: f32, moves: bool, content_from: f32, scale_from: f32) -> Look {
        let a = p.clamp(0.0, 1.0);
        match transition {
            Transition::None => Look::FULL,
            Transition::Fade => Look { shape_alpha: a, content_alpha: a, scale: 1.0 },
            Transition::Scale => Look {
                shape_alpha: a,
                content_alpha: a,
                // A spring may overshoot: let the scale follow it, the alpha may not.
                scale: if moves { scale_from + (1.0 - scale_from) * p.max(0.0) } else { 1.0 },
            },
            Transition::MorphFrom(_) => {
                let content = if moves {
                    let t = ((a - content_from) / (1.0 - content_from).max(f32::EPSILON)).clamp(0.0, 1.0);
                    t * t
                } else {
                    a
                };
                Look { shape_alpha: a, content_alpha: content, scale: 1.0 }
            }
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
            for (prim, &owner) in layer.prims.iter().zip(&layer.prim_owner) {
                if !list.owned_by(owner, key) {
                    continue;
                }
                let mut prim = *prim;
                match &mut prim {
                    // Clips cannot be balanced reliably in a partial copy.
                    Prim::PushClip { .. } | Prim::PopClip => continue,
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

/// The prim at `alpha` and scale `k` about `(cx, cy)`.
pub(crate) fn transform_prim(prim: Prim, alpha: f32, k: f32, cx: f32, cy: f32) -> Prim {
    let s = |r: Rect| scale_rect(r, k, cx, cy);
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
        Prim::Icon { rect, icon, weight, color } => {
            Prim::Icon { rect: s(rect), icon, weight, color: fade(color, alpha) }
        }
        Prim::Image { rect, radius, id, opacity, uv } => {
            Prim::Image { rect: s(rect), radius: radius * k, id, opacity: opacity * alpha, uv }
        }
        Prim::Shadow { rect, radius, offset_y, blur, color } => Prim::Shadow {
            rect: s(rect),
            radius: radius * k,
            offset_y: offset_y * k,
            blur: blur * k,
            color: fade(color, alpha),
        },
        Prim::Callout { rect, radius, arrow, paint, color } => Prim::Callout {
            rect: s(rect),
            radius: radius * k,
            arrow: scale_arrow(arrow, k, cx),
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
        assert_eq!(Look::at(Transition::None, 0.0, true, 0.35, 0.9), Look::FULL);
        let fade = Look::at(Transition::Fade, 0.25, true, 0.35, 0.9);
        assert_eq!((fade.shape_alpha, fade.content_alpha, fade.scale), (0.25, 0.25, 1.0));
        let scale = Look::at(Transition::Scale, 0.5, true, 0.35, 0.9);
        assert!((scale.scale - 0.95).abs() < 1e-6);
        assert_eq!(Look::at(Transition::Scale, 0.5, false, 0.35, 0.9).scale, 1.0);
        let morph = Look::at(Transition::MorphFrom(KeyId(5)), 0.3, true, 0.35, 0.9);
        assert_eq!(morph.content_alpha, 0.0);
        assert!(Look::at(Transition::MorphFrom(KeyId(5)), 0.9, true, 0.35, 0.9).content_alpha > 0.5);
        assert!(Look::at(Transition::MorphFrom(KeyId(5)), 0.6, true, 0.35, 0.9).content_alpha < 0.2);
    }
}

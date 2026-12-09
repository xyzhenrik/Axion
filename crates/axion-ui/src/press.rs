//! Press, hover and swell of glass, and the animation step.

use axion_motion::Transaction;

use super::*;
use crate::motion::{Anim, Prop};

impl Ui {
    /// The nearest glass at or above `node` (the surface a button sits on).
    pub(crate) fn glass_of(&self, mut node: NodeId) -> Option<NodeId> {
        loop {
            if matches!(self.widget(node)?.background, Background::Glass(_) | Background::TintedGlass(..)) {
                return Some(node);
            }
            node = self.tree.parent(node)?;
        }
    }

    /// What swells while `button` is held, and whether it is a lens: a button without a
    /// background lying on glass, or a small glass button, becomes a lens (its content rides
    /// along with it); anything else swells the glass it lies on as a group.
    /// Glass that is one element (`Widget::press_whole`) becomes one lens as a whole,
    /// whichever of its buttons is pressed.
    pub(crate) fn press_target(&self, button: NodeId) -> Option<(NodeId, bool)> {
        // Flat mode: nothing swells or becomes a lens; the button's own tint is the feedback.
        if self.theme.flat() {
            return None;
        }
        let widget = self.widget(button)?;
        if widget.feedback
            && let Some(whole) =
                self.glass_of(button).filter(|&g| self.widget(g).is_some_and(|w| w.press_whole))
        {
            return Some((whole, true));
        }
        match widget.background {
            Background::None if widget.feedback => self.glass_of(button).map(|_| (button, true)),
            Background::Glass(_) | Background::TintedGlass(..)
                if widget.feedback && widget.frame.size.max_element() <= LENS_BUTTON_MAX =>
            {
                Some((button, true))
            }
            _ => self.glass_of(button).map(|glass| (glass, false)),
        }
    }

    /// Starts the swell of held glass, or of a pressed button's lens.
    pub(crate) fn press_glass(&mut self, node: NodeId, lens: bool) {
        self.swell_glass(node, lens, 1.0, 1.0);
    }

    /// Hover: the glass under the pointer grows a little and brightens (a share of a press).
    pub(crate) fn hover_glass(&mut self, node: NodeId) {
        let Some((glass, true)) = self.press_target(node) else { return };
        if self.theme.flat() {
            return;
        }
        let feel = self.theme.config().motion.feel;
        let share = (feel.hover_scale - 1.0) / (feel.press_round_scale - 1.0).max(0.01);
        self.swell_glass(glass, true, share.clamp(0.0, 1.0), feel.hover_glow.clamp(0.0, 1.0));
    }

    /// The pointer left a hovered button: its glass settles back (unless it is being pressed).
    pub(crate) fn unhover_glass(&mut self, node: NodeId) {
        if self.pressed.is_some() {
            return;
        }
        let Some((glass, _)) = self.press_target(node) else { return };
        let out = self.tx(Anim::PressRelease, Prop::Feedback);
        let jelly = self.tx(Anim::Jelly, Prop::Feedback);
        if let Some(press) = self.press_get_mut(glass)
            && !press.releasing
        {
            press.release(&out, &jelly);
        }
    }

    /// `strength` scales the swell (1 = a press, less = a hover), `glow` is how clear and
    /// light the lens gets (0-1).
    pub(crate) fn swell_glass(&mut self, node: NodeId, lens: bool, strength: f32, glow: f32) {
        let frame = self.frame(node);
        let size = frame.size;
        let feel = self.theme.config().motion.feel;
        let still = self.widget(node).is_some_and(|w| w.press_in_place);
        // The glass follows the pointer a little (a button the finger carries), unless it is a
        // long element that only grows (the address field, a tab).
        let mut pull = if still { Vec2::ZERO } else { Vec2::splat(self.pull_limit()) };
        let swell = if lens {
            let mut grow = LENS_PRESS_GROW_PX;
            // A row nearly as long as the glass it lies on (a menu row) stays inside it along
            // its length, where it neither swells past nor follows the pointer out of it.
            let long = if size.x >= size.y { 0 } else { 1 };
            if size[long] >= LENS_ROW_ASPECT * size[1 - long]
                && let Some(glass) = self.tree.parent(node).and_then(|p| self.glass_of(p))
            {
                let g = self.frame(glass);
                let (lo, hi) = (
                    frame.origin[long] - g.origin[long],
                    (g.origin + g.size)[long] - (frame.origin + frame.size)[long],
                );
                grow = grow.min(lo.min(hi).max(0.0));
                pull[long] = 0.0;
            }
            (grow / (size.max_element() / 2.0).max(1.0)).min(feel.press_round_scale - 1.0)
        } else {
            // Only surfaces big in both directions (sheets, the sidebar) stay still; bars swell.
            if size.min_element() > PRESS_MAX_SIZE {
                return;
            }
            (feel.press_pill_grow_px / (size.max_element() / 2.0).max(1.0)).min(feel.press_pill_scale - 1.0)
        } * strength;
        // Round buttons arrive in ~`press_in_ms` (the fill is white at once, see the glow);
        // a held pill creeps to its size over `hold_pill_ms`. Nothing overshoots.
        let swelling = self.press_in_tx(lens);
        let fill = self.tx(Anim::LensFill, Prop::Decorative);
        let press = self.state_entry(node).press.get_or_insert_with(|| Press {
            scale: Animated::new(1.0),
            offset: Animated::new(Vec2::ZERO),
            lens,
            held: Animated::new(0.0),
            pull,
            distance: Animated::new(0.0),
            dir: Vec2::X,
            held_for: 0.0,
            releasing: false,
            swelling: swelling.clone(),
            settling: swelling.clone(),
        });
        press.held_for = 0.0;
        press.releasing = false;
        press.lens = lens;
        press.pull = pull;
        press.swelling = swelling.clone();
        press.settling = swelling.clone();
        press.held.set(glow, &fill);
        press.scale.set(1.0 + swell, &swelling);
    }

    /// Lets held glass (or a lens) spring back.
    pub(crate) fn release_press(&mut self, node: NodeId) {
        let hold = self.theme.config().motion.tap_hold.max(0.0);
        let out = self.tx(Anim::PressRelease, Prop::Feedback);
        let jelly = self.tx(Anim::Jelly, Prop::Feedback);
        let reduce_motion = self.theme.config().glass.reduce_motion;
        if let Some(press) = self.press_get_mut(node) {
            if press.held_for < hold && !reduce_motion {
                // A tap, over within a frame or two: the swell is shown first (see `animate`).
                press.releasing = true;
            } else {
                press.release(&out, &jelly);
            }
        }
    }

    /// While glass is held, it follows the pointer a little (rubber band) when dragged away.
    pub(crate) fn pull_glass(&mut self, p: Vec2) {
        let Some((glass, anchor)) = self.press_anchor else { return };
        // Reduce Motion: it swells in place and does not drift, but it still stretches.
        let still = self.theme.config().glass.reduce_motion;
        if let Some(press) = self.press_get_mut(glass) {
            let d = p - anchor;
            // The stretch follows how far the pointer is from where it went down (only along
            // the axes the glass may be pulled on), however little the glass itself follows.
            let free = Vec2::new(f32::from(press.pull.x > 0.0), f32::from(press.pull.y > 0.0));
            let reach = d * free;
            if reach.length() > 0.0 {
                press.dir = reach / reach.length();
            }
            let (swelling, settling) = (press.swelling.clone(), press.settling.clone());
            press.distance.set(reach.length(), &settling);
            let pulled = if still {
                Vec2::ZERO
            } else if press.pull.x == press.pull.y {
                axion_motion::rubber_band_vec(d, press.pull.x)
            } else {
                Vec2::new(
                    axion_motion::rubber_band(d.x, press.pull.x),
                    axion_motion::rubber_band(d.y, press.pull.y),
                )
            };
            press.offset.set(pulled, &swelling);
        }
    }

    /// The innermost visible glass under `p` in `within`'s subtree, leaving out `skip` (and
    /// what lies inside them): its frame as drawn (logical px), corner radius (clamped to the
    /// frame) and tint density. Popovers use it to find the glass they flow out of.
    pub fn glass_at(
        &self,
        within: NodeId,
        p: Vec2,
        skip: &[NodeId],
    ) -> Option<(Rect, f32, Option<GlassLevel>)> {
        self.glass_node_at(within, p, skip).map(|(_, frame, radius, level)| (frame, radius, level))
    }

    /// [`Ui::glass_at`] with the glass's node: popovers put it into their merge group.
    pub fn glass_node_at(
        &self,
        within: NodeId,
        p: Vec2,
        skip: &[NodeId],
    ) -> Option<(NodeId, Rect, f32, Option<GlassLevel>)> {
        if skip.contains(&within) || !self.is_visible(within) {
            return None;
        }
        let widget = self.widget(within)?;
        if widget.passthrough {
            return None;
        }
        for child in self.tree.children(within).unwrap_or_default().into_iter().rev() {
            if let Some(found) = self.glass_node_at(child, p, skip) {
                return Some(found);
            }
        }
        // Glass that only joins other glass (a popover's bridge) is not a surface of its own.
        if widget.bridge || !matches!(widget.background, Background::Glass(_) | Background::TintedGlass(..)) {
            return None;
        }
        let frame = widget.visual_frame.unwrap_or(widget.frame);
        let radius = widget.radius.min(frame.size.min_element() / 2.0);
        rounded_contains(frame, radius, p).then_some((within, frame, radius, widget.glass_density))
    }

    /// The transaction of the swell of a pressed round button (`round`) or a held pill: the kit's
    /// `PRESS_DOWN` (`motion.feel.press_down`), or the slow creep of `hold_pill_ms` (measured on
    /// iPadOS 26) for a pill. Shaped by the motion policy (Reduce Motion: a short critical spring).
    pub(crate) fn press_in_tx(&self, round: bool) -> Transaction {
        self.tx(if round { Anim::PressDown } else { Anim::PressPill }, Prop::Feedback)
    }

    /// How far held glass follows the pointer at most (logical px).
    pub(crate) fn pull_limit(&self) -> f32 {
        self.theme.config().glass.drag_follow_px.max(0.0)
    }

    /// Advances UI animations (glass press feedback, effects, covers). Call once per frame.
    pub fn animate(&mut self, dt: f32) {
        self.sync_effects();
        self.update_covers();
        self.step_states(dt);
    }
}

/// A held (or springing back) glass: its swell and its pull toward the pointer. Every value is an
/// `axion_motion::Animated`; the transactions say which spring it follows now.
pub(crate) struct Press {
    pub(crate) scale: Animated<f32>,
    /// The pull toward the pointer (logical px).
    pub(crate) offset: Animated<Vec2>,
    /// A button's own lens (see `Ui::press_target`), not group glass.
    pub(crate) lens: bool,
    /// 1 while held, 0 at rest (on the same spring): how far a lens has formed.
    pub(crate) held: Animated<f32>,
    /// How far it follows the pointer along each axis (rubber band limits, logical px).
    pub(crate) pull: Vec2,
    /// How far the pointer is from where it went down (logical px, sprung): what the stretch
    /// grows with, along `dir`, on a saturating curve (`axion_motion::drag_stretch`).
    pub(crate) distance: Animated<f32>,
    /// Unit direction of the pull (kept while the stretch springs back).
    pub(crate) dir: Vec2,
    /// How long it has been held (s, summed frame times): a tap still shows its swell for
    /// `motion.tap_hold` before it springs back.
    pub(crate) held_for: f32,
    /// Let go, but still waiting out `motion.tap_hold`.
    pub(crate) releasing: bool,
    /// What the swell and the pull move on now: the press-in, then the press-out.
    pub(crate) swelling: Transaction,
    /// What the stretch moves on: the press-in while held, then the jelly.
    pub(crate) settling: Transaction,
}

impl Press {
    /// Everything springs back to rest: the swell and the pull on `out`, the stretch on `jelly`.
    pub(crate) fn release(&mut self, out: &Transaction, jelly: &Transaction) {
        self.releasing = false;
        self.swelling = out.clone();
        self.settling = jelly.clone();
        self.scale.set(1.0, out);
        self.offset.set(Vec2::ZERO, out);
        self.held.set(0.0, out);
        self.distance.set(0.0, jelly);
    }
}

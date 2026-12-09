//! Press, hover and swell of glass, and the animation step.

use super::*;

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
        let out = self.press_out_spring();
        let jelly = self.jelly_spring();
        if let Some(press) = self.press_scale.get_mut(&glass)
            && !press.releasing
        {
            press.release();
            press.set_spring(out, jelly);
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
        let spring = self.press_in_spring(lens);
        let press = self.press_scale.entry(node).or_insert_with(|| Press {
            scale: Animated::new(1.0, spring),
            offset: [Animated::new(0.0, spring); 2],
            lens,
            held: Animated::new(0.0, spring),
            pull,
            distance: Animated::new(0.0, spring),
            dir: Vec2::X,
            held_for: 0.0,
            releasing: false,
        });
        press.held_for = 0.0;
        press.releasing = false;
        press.scale.spring = spring;
        press.offset.iter_mut().for_each(|a| a.spring = spring);
        press.distance.spring = spring;
        press.lens = lens;
        press.held.spring = KitSpring::new(PRESS_FILL_RESPONSE, 0.0);
        press.held.target = glow;
        press.pull = pull;
        press.scale.target = 1.0 + swell;
    }

    /// Lets held glass (or a lens) spring back.
    pub(crate) fn release_press(&mut self, node: NodeId) {
        let hold = self.theme.config().motion.tap_hold.max(0.0);
        let out = self.press_out_spring();
        let jelly = self.jelly_spring();
        if let Some(press) = self.press_scale.get_mut(&node) {
            if press.held_for < hold && !self.theme.config().glass.reduce_motion {
                // A tap, over within a frame or two: the swell is shown first (see `animate`).
                press.releasing = true;
            } else {
                press.release();
                press.set_spring(out, jelly);
            }
        }
    }

    /// While glass is held, it follows the pointer a little (rubber band) when dragged away.
    pub(crate) fn pull_glass(&mut self, p: Vec2) {
        let Some((glass, anchor)) = self.press_anchor else { return };
        // Reduce Motion: it swells in place and does not drift, but it still stretches.
        let still = self.theme.config().glass.reduce_motion;
        if let Some(press) = self.press_scale.get_mut(&glass) {
            let d = p - anchor;
            // The stretch follows how far the pointer is from where it went down (only along
            // the axes the glass may be pulled on), however little the glass itself follows.
            let free = Vec2::new(f32::from(press.pull.x > 0.0), f32::from(press.pull.y > 0.0));
            let reach = d * free;
            if reach.length() > 0.0 {
                press.dir = reach / reach.length();
            }
            press.distance.target = reach.length();
            let pulled = if still {
                Vec2::ZERO
            } else if press.pull.x == press.pull.y {
                axion_physics::rubber_band_vec(d, press.pull.x)
            } else {
                Vec2::new(
                    axion_physics::rubber_band(d.x, press.pull.x),
                    axion_physics::rubber_band(d.y, press.pull.y),
                )
            };
            press.offset[0].target = pulled.x;
            press.offset[1].target = pulled.y;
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

    /// A kit spring (`motion.feel.*`: duration and bounce) at the configured speed.
    pub(crate) fn kit_spring(&self, spec: axion_config::BounceSpec) -> KitSpring {
        KitSpring::new(spec.duration * self.theme.config().motion.speed, spec.bounce)
    }

    /// The spring of the swell of a pressed round button (`round`) or a held pill: the kit's
    /// `PRESS_DOWN` (`motion.feel.press_down`), or the slow creep of `hold_pill_ms` (measured on
    /// iPadOS 26) for a pill.
    pub(crate) fn press_in_spring(&self, round: bool) -> KitSpring {
        if self.theme.config().glass.reduce_motion {
            return KitSpring::new(0.15, 0.0);
        }
        let feel = &self.theme.config().motion.feel;
        if round {
            return self.kit_spring(feel.press_down);
        }
        KitSpring::new(
            axion_config::Feel::response_for(feel.hold_pill_ms) * self.theme.config().motion.speed,
            0.0,
        )
    }

    /// The spring back to rest after a press: the kit's `PRESS_RELEASE`, with its little bounce
    /// (`motion.feel.press_release`).
    pub(crate) fn press_out_spring(&self) -> KitSpring {
        if self.theme.config().glass.reduce_motion {
            return KitSpring::new(0.15, 0.0);
        }
        self.kit_spring(self.theme.config().motion.feel.press_release)
    }

    /// The spring a stretched glass settles back on: the kit's `JELLY`.
    pub(crate) fn jelly_spring(&self) -> KitSpring {
        if self.theme.config().glass.reduce_motion {
            return KitSpring::new(0.15, 0.0);
        }
        self.kit_spring(self.theme.config().motion.feel.jelly)
    }

    /// How far held glass follows the pointer at most (logical px).
    pub(crate) fn pull_limit(&self) -> f32 {
        self.theme.config().glass.drag_follow_px.max(0.0)
    }

    /// Advances UI animations (glass press feedback). Call once per frame.
    pub fn animate(&mut self, dt: f32) {
        self.update_covers(dt);
        let hold = self.theme.config().motion.tap_hold.max(0.0);
        let out = self.press_out_spring();
        let jelly = self.jelly_spring();
        self.press_scale.retain(|_, press| {
            press.held_for += dt;
            if press.releasing && press.held_for >= hold {
                press.release();
                press.set_spring(out, jelly);
            }
            let moving = [
                press.scale.step(dt),
                press.held.step(dt),
                press.offset[0].step(dt),
                press.offset[1].step(dt),
                press.distance.step(dt),
            ];
            let resting = press.scale.target == 1.0
                && press.held.target == 0.0
                && press.offset.iter().all(|a| a.target == 0.0)
                && press.distance.target == 0.0;
            !(resting && !moving.contains(&true))
        });
        // A slider's knob is under the pointer while dragged; after a click on the track (or a
        // value set from outside) it springs to the value (snapping under Reduce Motion).
        let snap = self.theme.config().glass.reduce_motion;
        let sliders: Vec<(NodeId, f32)> =
            self.knobs.keys().filter_map(|&n| self.slider_value(n).map(|v| (n, v))).collect();
        for (node, value) in sliders {
            if let Some(knob) = self.knobs.get_mut(&node) {
                if knob.follow || snap {
                    knob.pos.snap(value);
                } else {
                    knob.go(value);
                }
            }
        }
        let tree = &self.tree;
        self.knobs.retain(|node, knob| {
            knob.step(dt);
            tree.get_node_context(*node).is_some() && !knob.is_settled()
        });
    }
}

/// A held (or springing back) glass: its swell and its pull toward the pointer.
pub(crate) struct Press {
    pub(crate) scale: Animated,
    /// The pull toward the pointer, per axis.
    pub(crate) offset: [Animated; 2],
    /// A button's own lens (see `Ui::press_target`), not group glass.
    pub(crate) lens: bool,
    /// 1 while held, 0 at rest (on the same spring): how far a lens has formed.
    pub(crate) held: Animated,
    /// How far it follows the pointer along each axis (rubber band limits, logical px).
    pub(crate) pull: Vec2,
    /// How far the pointer is from where it went down (logical px, sprung): what the stretch
    /// grows with, along `dir`, on a saturating curve (`axion_physics::drag_stretch`).
    pub(crate) distance: Animated,
    /// Unit direction of the pull (kept while the stretch springs back).
    pub(crate) dir: Vec2,
    /// How long it has been held (s, summed frame times): a tap still shows its swell for
    /// `motion.tap_hold` before it springs back.
    pub(crate) held_for: f32,
    /// Let go, but still waiting out `motion.tap_hold`.
    pub(crate) releasing: bool,
}

impl Press {
    /// The spring everything moves on from now on.
    pub(crate) fn set_spring(&mut self, spring: KitSpring, jelly: KitSpring) {
        self.scale.spring = spring;
        self.offset.iter_mut().for_each(|a| a.spring = spring);
        self.held.spring = spring;
        self.distance.spring = jelly;
    }

    /// Everything springs back to rest.
    pub(crate) fn release(&mut self) {
        self.releasing = false;
        self.scale.target = 1.0;
        self.offset.iter_mut().for_each(|a| a.target = 0.0);
        self.held.target = 0.0;
        self.distance.target = 0.0;
    }
}

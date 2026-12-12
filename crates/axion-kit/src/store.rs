//! The retained half of the kit: per-key state that survives rebuilds (hover, press and focus
//! springs, presence for transitions, layout animation, control values, the last layout rect).

use axion_anim::Animated;
use axion_glass::Rect;

use crate::key::{KeyId, KeyMap};
use crate::transition::{Ghost, Transition};

/// Pixel-ish values settle at this tolerance (pt).
const RECT_PRECISION: f32 = 0.01;

/// What the kit remembers about one key between builds.
#[derive(Debug)]
pub struct WidgetState {
    /// Build generation in which the key was last built.
    pub(crate) epoch: u64,
    /// Build generation in which the key first appeared.
    pub(crate) born: u64,
    pub(crate) hover: Animated<f32>,
    pub(crate) press: Animated<f32>,
    pub(crate) focus: Animated<f32>,
    /// 0 = absent, 1 = fully present (enter/exit transitions).
    pub(crate) presence: Animated<f32>,
    /// Click bounce scale (rests at 1).
    pub(crate) bounce: Animated<f32>,
    /// Hover shine amount, 0–1 (fades with `controls.hover_shine`).
    pub(crate) shine: Animated<f32>,
    /// Where the shine is (pt, absolute): trails the pointer.
    pub(crate) shine_at: Animated<glam::Vec2>,
    /// Ordinary hover fill amount, 0-1 (fades with `controls.hover_fill`).
    pub(crate) fill: Animated<f32>,
    /// The control's own animated value (knob position, selection, progress).
    pub value: Animated<f32>,
    /// Animated layout rect (animate_layout children and morphs), absolute pt.
    pub(crate) rect_anim: Animated<axion_anim::Rect>,
    pub(crate) rect_anim_on: bool,
    /// The last layout rect, absolute pt.
    pub(crate) rect: Rect,
    /// What the ancestors' scroll offsets (`content_offset`) move this node by, pt: add it to
    /// `rect` for where the node is drawn (floating panels are placed in window coordinates).
    pub(crate) shift: [f32; 2],
    /// Where its shape was drawn last (pt, absolute, before scaling): a split cell emerges
    /// from its neighbour's.
    pub(crate) drawn: Rect,
    /// A hash of a split container's child keys last frame (0: not seen yet).
    pub(crate) split_sig: u64,
    /// The glyph a swapping button showed last, the one it swaps from, and the swap's
    /// progress (rests at 1; `motion.swap`).
    pub(crate) icon: Option<axion_icons::Icon>,
    pub(crate) icon_was: Option<axion_icons::Icon>,
    pub(crate) swap: Animated<f32>,
    /// Where the last press landed (pt).
    pub(crate) press_point: [f32; 2],
    /// Seconds (frame time) since when the pointer has been over the widget.
    pub(crate) hover_since: Option<f32>,
    /// Free numbers for controls (drag start values and the like).
    pub slots: [f32; 4],
    pub(crate) taffy: Option<taffy::NodeId>,
    pub(crate) transition: Transition,
    pub(crate) ghost: Option<Box<Ghost>>,
    /// Holds only an [`crate::Ui::animated`] value: no node, never a ghost.
    pub(crate) value_only: bool,
}

impl WidgetState {
    pub(crate) fn new(epoch: u64) -> Self {
        Self {
            epoch,
            born: epoch,
            hover: Animated::new(0.0),
            press: Animated::new(0.0),
            focus: Animated::new(0.0),
            presence: Animated::new(1.0),
            bounce: Animated::new(1.0).with_precision(1e-4),
            shine: Animated::new(0.0),
            fill: Animated::new(0.0),
            shine_at: Animated::new(glam::Vec2::ZERO).with_precision(RECT_PRECISION),
            value: Animated::new(0.0),
            rect_anim: Animated::new(axion_anim::Rect::default()).with_precision(RECT_PRECISION),
            rect_anim_on: false,
            rect: Rect::default(),
            shift: [0.0, 0.0],
            drawn: Rect::default(),
            split_sig: 0,
            icon: None,
            icon_was: None,
            swap: Animated::new(1.0),
            press_point: [0.0, 0.0],
            hover_since: None,
            slots: [0.0; 4],
            taffy: None,
            transition: Transition::None,
            ghost: None,
            value_only: false,
        }
    }

    /// Hover amount, 0–1 (fades with `motion.hover`).
    pub fn hover(&self) -> f32 {
        self.hover.value()
    }

    /// Whether it is still sliding to its place in an `animate_layout` container.
    pub fn is_sliding(&self) -> bool {
        self.rect_anim_on && self.rect_anim.is_animating()
    }

    /// Whether the pointer is over the widget now (the target of [`Self::hover`]).
    pub fn is_hovered(&self) -> bool {
        self.hover.target() > 0.5
    }

    /// Press amount, 0–1 (springs with `motion.press` / `motion.press_release`).
    pub fn press(&self) -> f32 {
        self.press.value()
    }

    pub fn is_pressed(&self) -> bool {
        self.press.target() > 0.5
    }

    /// Hover fill amount, 0-1.
    pub fn fill(&self) -> f32 {
        self.fill.value()
    }

    /// Hover shine amount, 0–1, and where it is (absolute pt).
    pub fn shine(&self) -> (f32, [f32; 2]) {
        (self.shine.value(), self.shine_at.value().to_array())
    }

    /// Keyboard focus amount, 0–1.
    pub fn focus(&self) -> f32 {
        self.focus.value()
    }

    /// How it enters and leaves (a popover's morph names its anchor).
    pub fn transition(&self) -> Transition {
        self.transition
    }

    /// Presence, 0–1 (enter/exit transitions; 1 for widgets without one).
    pub fn presence(&self) -> f32 {
        self.presence.value()
    }

    /// Click bounce scale (1 at rest).
    pub fn bounce(&self) -> f32 {
        self.bounce.value()
    }

    /// The last layout rect (absolute, pt).
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// The last layout rect moved by the scroll views around it: where the node is drawn.
    pub fn visual_rect(&self) -> Rect {
        Rect::new(self.rect.x + self.shift[0], self.rect.y + self.shift[1], self.rect.w, self.rect.h)
    }

    /// Where the last press landed (absolute, pt).
    pub fn press_point(&self) -> [f32; 2] {
        self.press_point
    }

    /// Frame time (s) since when the pointer rests on the widget.
    pub fn hover_since(&self) -> Option<f32> {
        self.hover_since
    }

    /// Whether the key appeared in the current build.
    pub fn is_new(&self) -> bool {
        self.born == self.epoch
    }

    fn step(&mut self, dt: f32) -> bool {
        let mut moving = false;
        moving |= self.hover.step(dt);
        moving |= self.press.step(dt);
        moving |= self.focus.step(dt);
        moving |= self.presence.step(dt);
        moving |= self.bounce.step(dt);
        moving |= self.shine.step(dt);
        moving |= self.shine_at.step(dt);
        moving |= self.fill.step(dt);
        moving |= self.value.step(dt);
        moving |= self.swap.step(dt);
        if self.rect_anim_on {
            moving |= self.rect_anim.step(dt);
        }
        moving
    }
}

/// How a key built now relates to the build before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Touch {
    New,
    Existing,
    /// It was leaving (exit transition) and is back.
    Returning,
    /// Already built in this build: two siblings share a key.
    Duplicate,
}

/// All retained widget state, by key.
#[derive(Default)]
pub struct StateStore {
    pub(crate) map: KeyMap<WidgetState>,
}

impl StateStore {
    pub fn get(&self, key: KeyId) -> Option<&WidgetState> {
        self.map.get(&key)
    }

    pub fn get_mut(&mut self, key: KeyId) -> Option<&mut WidgetState> {
        self.map.get_mut(&key)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Marks `key` as built in `epoch` and says how it relates to the previous build.
    pub(crate) fn touch(&mut self, key: KeyId, epoch: u64, value_only: bool) -> (&mut WidgetState, Touch) {
        let mut fresh = false;
        let state = self.map.entry(key).or_insert_with(|| {
            fresh = true;
            WidgetState::new(epoch)
        });
        let touch = if fresh {
            Touch::New
        } else if state.epoch == epoch {
            Touch::Duplicate
        } else if state.ghost.take().is_some() {
            Touch::Returning
        } else {
            Touch::Existing
        };
        state.epoch = epoch;
        state.value_only = value_only;
        (state, touch)
    }

    /// Advances every animation by `dt` seconds; true while anything still moves.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        let mut moving = false;
        for state in self.map.values_mut() {
            moving |= state.step(dt);
        }
        moving
    }
}

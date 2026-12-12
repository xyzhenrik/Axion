//! Tooltips: a small capsule under a button that says what it does (and its keyboard
//! shortcut) once the pointer has rested on it for `motion.tooltip.delay`.
//!
//! Buttons opt in through [`axion_ui::Widget::tooltip`]; this module only watches the hovered
//! button ([`Dwell`]) and draws the capsule. It goes away at once when the pointer leaves, on a
//! click, scroll or key press, and never shows while a menu, popover or drag is active (the
//! caller passes `blocked`).

use axion_compositor::Rect as Frame;
use axion_config::{Config, Keymap};
use axion_ui::taffy::prelude::*;
use axion_ui::{Background, CAPSULE, Paint, SurfaceLevel, TextStyle, Ui, Widget};
use glam::Vec2;

const HEIGHT: f32 = 30.0;
const PADDING: f32 = 13.0;
const GAP: f32 = 8.0;
/// Space between the button and the capsule.
const GAP_BELOW_ANCHOR: f32 = 8.0;
/// Kept free at the window's edges.
const WINDOW_MARGIN: f32 = 8.0;

/// Decides when a tooltip for the hovered item should be visible: after the pointer rested on
/// the same item for the delay, until the item changes or the tooltip is cancelled.
#[derive(Debug)]
pub struct Dwell<K> {
    item: Option<K>,
    /// Seconds the pointer has rested on `item`.
    rested: f32,
    /// Cancelled (click, scroll, key) for `item`: stays hidden until another item is hovered.
    cancelled: bool,
}

impl<K: PartialEq + Copy> Dwell<K> {
    pub fn new() -> Self {
        Self { item: None, rested: 0.0, cancelled: false }
    }

    /// Hides the tooltip of the current item until the pointer moves to another one.
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    /// Advances by `dt` seconds with `hovered` under the pointer; returns the item whose
    /// tooltip is visible, if any. `blocked` (a menu or drag is active) restarts the wait.
    pub fn update(&mut self, hovered: Option<K>, blocked: bool, dt: f32, delay: f32) -> Option<K> {
        if blocked || hovered != self.item {
            self.item = if blocked { None } else { hovered };
            self.rested = 0.0;
            self.cancelled = false;
            return None;
        }
        let item = self.item?;
        self.rested += dt;
        (!self.cancelled && self.rested >= delay).then_some(item)
    }
}

pub struct Tooltip {
    plate: NodeId,
    label: NodeId,
    shortcut: NodeId,
    dwell: Dwell<NodeId>,
    /// The button the capsule belongs to, while shown.
    anchor: Option<(NodeId, Frame)>,
    /// Last position set, to relayout only when it moved.
    placed: Option<Vec2>,
    /// The capsule shows a page element's tooltip, not a button's.
    page: bool,
    /// A page tooltip Chromium asked for, waiting for the pointer to rest.
    pending: Option<PagePending>,
    /// Fade-in progress of the capsule (0..=1).
    fade: f32,
}

/// A page element's tooltip request: Chromium hands the text over at once (off-screen it has no
/// timer of its own), so Axion waits for `motion.tooltip.delay` of stillness.
#[derive(Debug, Clone, PartialEq)]
pub struct PagePending {
    text: String,
    /// Where the pointer rested when the wait (re)started.
    anchor: Vec2,
    /// Seconds of stillness so far.
    rested: f32,
    max_chars: usize,
    offset: f32,
}

impl Tooltip {
    /// `parent` is the root, so the capsule lies above everything built before it.
    pub fn build(ui: &mut Ui, parent: NodeId) -> Self {
        let plate = ui.add(
            parent,
            Widget::container()
                .with_background(Background::Surface(SurfaceLevel::Regular))
                .with_radius(CAPSULE),
            Style {
                position: Position::Absolute,
                size: Size { width: auto(), height: length(HEIGHT) },
                align_items: AlignItems::CENTER,
                flex_direction: FlexDirection::Row,
                gap: Size { width: length(GAP), height: length(0.0) },
                padding: Rect {
                    left: length(PADDING),
                    right: length(PADDING),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
        );
        let label = ui.add_label(plate, "", TextStyle::Footnote, Style::default());
        let shortcut = ui.add_label(plate, "", TextStyle::Footnote, Style::default());
        if let Some(w) = ui.widget_mut(shortcut) {
            w.set_paint(Paint::Secondary);
        }
        ui.set_visible(plate, false);
        ui.set_opacity(plate, 0.0);
        Self {
            plate,
            label,
            shortcut,
            dwell: Dwell::new(),
            anchor: None,
            placed: None,
            page: false,
            pending: None,
            fade: 1.0,
        }
    }

    /// A click, scroll or key press: the tooltip goes away at once.
    pub fn cancel(&mut self, ui: &mut Ui) {
        self.dwell.cancel();
        // A page tooltip stays away until Chromium names another one (or this one again after
        // it was withdrawn).
        self.pending = None;
        self.hide_now(ui);
    }

    /// A page element's tooltip (`title`, form hints): `Some(text)` asks for it at `pointer`
    /// (cut to `max_chars`), `None` withdraws it. It shows only once the pointer has rested
    /// for the delay ([`Tooltip::update`]); the same text again does not restart the wait.
    pub fn set_page(
        &mut self,
        ui: &mut Ui,
        text: Option<&str>,
        pointer: Vec2,
        max_chars: usize,
        offset: f32,
    ) {
        let Some(text) = text else {
            self.pending = None;
            if self.page {
                self.hide_now(ui);
            }
            return;
        };
        if self.pending.as_ref().is_some_and(|p| p.text == text) {
            return;
        }
        // Another element's tooltip: the old one goes, the wait starts over.
        if self.page {
            self.hide_now(ui);
        }
        self.pending =
            Some(PagePending { text: text.to_owned(), anchor: pointer, rested: 0.0, max_chars, offset });
    }

    /// Seconds until the next frame is needed for a waiting page tooltip or a fade.
    pub fn wake_in(&self, delay: f32) -> Option<f32> {
        match &self.pending {
            Some(p) if !self.page => Some((delay - p.rested).max(0.0)),
            _ if self.page && self.fade < 1.0 => Some(0.0),
            _ => None,
        }
    }

    fn show_page(&mut self, ui: &mut Ui) {
        let Some(p) = &self.pending else { return };
        let shown: String = if p.text.chars().count() > p.max_chars {
            p.text.chars().take(p.max_chars).chain(std::iter::once('…')).collect()
        } else {
            p.text.clone()
        };
        ui.set_text(self.label, &shown);
        ui.set_text(self.shortcut, "");
        ui.set_visible(self.shortcut, false);
        ui.set_visible(self.plate, true);
        self.page = true;
        self.fade = 0.0;
        self.placed = None;
        self.anchor = Some((self.plate, Frame::new(p.anchor.x, p.anchor.y, 0.0, p.offset)));
    }

    fn hide_now(&mut self, ui: &mut Ui) {
        self.page = false;
        if let Some(p) = &mut self.pending {
            // Hidden by click, scroll, key or movement: the wait starts over where the pointer is.
            p.rested = 0.0;
        }
        self.anchor = None;
        ui.set_opacity(self.plate, 0.0);
        ui.set_visible(self.plate, false);
        self.placed = None;
    }

    /// Follows the pointer and places the capsule; call every frame. `window` is the
    /// window's logical size, `blocked` whether a menu, popover or drag is active.
    #[allow(clippy::too_many_arguments)] // per-frame inputs of one call site
    pub fn update(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        keymap: &Keymap,
        window: Vec2,
        pointer: Option<Vec2>,
        blocked: bool,
        dt: f32,
    ) {
        let timing = &config.motion.tooltip;
        let delay = timing.delay;
        if self.page && blocked {
            self.hide_now(ui);
        }
        if self.page {
            self.fade = (self.fade + dt / timing.fade.max(0.001)).min(1.0);
        }
        self.update_page(ui, pointer, blocked, dt, delay, timing.page_move_slop);
        let hovered = ui.hovered_tooltip().map(|(node, ..)| node);
        let dwelled = if self.page { None } else { self.dwell.update(hovered, blocked, dt, delay) };
        match dwelled {
            Some(node) => {
                if self.anchor.map(|(n, _)| n) != Some(node) {
                    self.show(ui, keymap, node);
                }
                if let Some((_, frame, _)) = ui.hovered_tooltip() {
                    self.anchor = Some((node, frame));
                }
            }
            None if self.anchor.is_some() && !self.page => self.hide_now(ui),
            None => {}
        }
        if self.anchor.is_none() {
            return;
        }
        self.place(ui, window);
    }

    /// The page tooltip's wait: still pointer for `delay`; a move beyond `slop` or a blocked UI
    /// starts over, a pointer off the page withdraws it.
    #[allow(clippy::too_many_arguments)] // per-frame inputs of one call site
    fn update_page(
        &mut self,
        ui: &mut Ui,
        pointer: Option<Vec2>,
        blocked: bool,
        dt: f32,
        delay: f32,
        slop: f32,
    ) {
        let Some(p) = &mut self.pending else { return };
        let Some(at) = pointer.filter(|_| !blocked) else {
            p.rested = 0.0;
            if let Some(at) = pointer {
                p.anchor = at;
            }
            if self.page {
                self.hide_now(ui);
            }
            return;
        };
        if at.distance(p.anchor) > slop {
            p.anchor = at;
            p.rested = 0.0;
            if self.page {
                self.hide_now(ui);
            }
            return;
        }
        if self.page {
            return;
        }
        p.rested += dt;
        if p.rested >= delay {
            self.show_page(ui);
        }
    }

    fn show(&mut self, ui: &mut Ui, keymap: &Keymap, node: NodeId) {
        let Some(tip) = ui.widget(node).and_then(|w| w.tooltip.clone()) else { return };
        let keys = tip.action.and_then(|a| keymap.chord_for(a).map(axion_config::Chord::label));
        ui.set_text(self.label, &tip.label);
        ui.set_text(self.shortcut, keys.as_deref().unwrap_or(""));
        ui.set_visible(self.shortcut, keys.is_some());
        ui.set_visible(self.plate, true);
        self.placed = None;
    }

    /// Under the anchor, centred, inside the window (above it when there is no room below).
    fn place(&mut self, ui: &mut Ui, window: Vec2) {
        let Some((_, anchor)) = self.anchor else { return };
        let size = ui.frame(self.plate).size;
        let left = (anchor.origin.x + anchor.size.x / 2.0 - size.x / 2.0)
            .clamp(WINDOW_MARGIN, (window.x - size.x - WINDOW_MARGIN).max(WINDOW_MARGIN));
        let below = anchor.origin.y + anchor.size.y + GAP_BELOW_ANCHOR;
        let top = if below + size.y > window.y - WINDOW_MARGIN {
            (anchor.origin.y - GAP_BELOW_ANCHOR - size.y).max(WINDOW_MARGIN)
        } else {
            below
        };
        let at = Vec2::new(left, top);
        if self.placed != Some(at) {
            self.placed = Some(at);
            let mut style = ui.style(self.plate);
            style.inset = Rect { left: length(left), right: auto(), top: length(top), bottom: auto() };
            ui.set_style(self.plate, style);
        }
        // Shown once it has been measured (a first frame has no size yet).
        let fade = if self.page { self.fade } else { 1.0 };
        ui.set_opacity(self.plate, if size.x > 0.0 { fade } else { 0.0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DELAY: f32 = 0.7;

    #[test]
    fn shows_only_after_the_delay() {
        let mut d = Dwell::new();
        assert_eq!(d.update(Some(1), false, 0.0, DELAY), None);
        assert_eq!(d.update(Some(1), false, 0.5, DELAY), None);
        assert_eq!(d.update(Some(1), false, 0.3, DELAY), Some(1));
        assert_eq!(d.update(Some(1), false, 0.1, DELAY), Some(1));
    }

    #[test]
    fn moving_to_another_item_restarts_the_wait() {
        let mut d = Dwell::new();
        d.update(Some(1), false, 0.0, DELAY);
        assert_eq!(d.update(Some(1), false, 1.0, DELAY), Some(1));
        assert_eq!(d.update(Some(2), false, 0.1, DELAY), None);
        assert_eq!(d.update(Some(2), false, 0.5, DELAY), None);
        assert_eq!(d.update(Some(2), false, 0.3, DELAY), Some(2));
    }

    #[test]
    fn leaving_hides_and_restarts() {
        let mut d = Dwell::new();
        d.update(Some(1), false, 0.0, DELAY);
        assert_eq!(d.update(Some(1), false, 1.0, DELAY), Some(1));
        assert_eq!(d.update(None::<u32>, false, 0.1, DELAY), None);
        d.update(Some(1), false, 0.0, DELAY);
        assert_eq!(d.update(Some(1), false, 0.3, DELAY), None);
    }

    #[test]
    fn cancel_hides_until_the_item_changes() {
        let mut d = Dwell::new();
        d.update(Some(1), false, 0.0, DELAY);
        assert_eq!(d.update(Some(1), false, 1.0, DELAY), Some(1));
        d.cancel();
        assert_eq!(d.update(Some(1), false, 5.0, DELAY), None);
        d.update(Some(2), false, 0.0, DELAY);
        assert_eq!(d.update(Some(2), false, 1.0, DELAY), Some(2));
    }

    #[test]
    fn blocked_never_shows_and_restarts_the_wait() {
        let mut d = Dwell::new();
        d.update(Some(1), false, 0.0, DELAY);
        assert_eq!(d.update(Some(1), true, 5.0, DELAY), None);
        assert_eq!(d.update(Some(1), false, 0.0, DELAY), None);
        assert_eq!(d.update(Some(1), false, 0.5, DELAY), None);
        assert_eq!(d.update(Some(1), false, 0.3, DELAY), Some(1));
    }

    fn page_setup() -> (Ui, Tooltip, Config) {
        let config = Config::default();
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let root = ui.root();
        let tip = Tooltip::build(&mut ui, root);
        (ui, tip, config)
    }

    fn step(ui: &mut Ui, tip: &mut Tooltip, config: &Config, at: Vec2, dt: f32) {
        tip.update(ui, config, &Keymap::default(), Vec2::new(800.0, 600.0), Some(at), false, dt);
    }

    #[test]
    fn a_page_tooltip_shows_only_after_the_delay_of_stillness() {
        let (mut ui, mut tip, config) = page_setup();
        let at = Vec2::new(100.0, 100.0);
        tip.set_page(&mut ui, Some("Mein Kanal"), at, 300, 22.0);
        step(&mut ui, &mut tip, &config, at, 0.0);
        assert!(!tip.page, "nothing at t = 0");
        step(&mut ui, &mut tip, &config, at, 0.4);
        assert!(!tip.page, "nothing before the delay");
        step(&mut ui, &mut tip, &config, at, 0.3);
        assert!(tip.page, "shown after 0.7 s of stillness");
        assert!(tip.fade < 1.0, "it fades in");
    }

    #[test]
    fn moving_restarts_the_page_tooltip_wait() {
        let (mut ui, mut tip, config) = page_setup();
        let at = Vec2::new(100.0, 100.0);
        tip.set_page(&mut ui, Some("x"), at, 300, 22.0);
        step(&mut ui, &mut tip, &config, at, 0.5);
        step(&mut ui, &mut tip, &config, at + Vec2::new(2.0, 0.0), 0.2);
        assert!(tip.page, "a move within 4 pt does not restart");
        let (mut ui, mut tip, config) = page_setup();
        tip.set_page(&mut ui, Some("x"), at, 300, 22.0);
        step(&mut ui, &mut tip, &config, at, 0.5);
        let moved = at + Vec2::new(10.0, 0.0);
        step(&mut ui, &mut tip, &config, moved, 0.2);
        step(&mut ui, &mut tip, &config, moved, 0.5);
        assert!(!tip.page, "a move beyond 4 pt restarts the wait");
        step(&mut ui, &mut tip, &config, moved, 0.2);
        assert!(tip.page);
    }

    #[test]
    fn click_scroll_key_and_withdrawal_hide_a_page_tooltip() {
        let (mut ui, mut tip, config) = page_setup();
        let at = Vec2::new(100.0, 100.0);
        tip.set_page(&mut ui, Some("x"), at, 300, 22.0);
        step(&mut ui, &mut tip, &config, at, 1.0);
        assert!(tip.page);
        tip.cancel(&mut ui);
        assert!(!tip.page);
        step(&mut ui, &mut tip, &config, at, 2.0);
        assert!(!tip.page, "stays away after a cancel");
        tip.set_page(&mut ui, Some("y"), at, 300, 22.0);
        step(&mut ui, &mut tip, &config, at, 1.0);
        assert!(tip.page);
        tip.set_page(&mut ui, None, at, 300, 22.0);
        assert!(!tip.page);
    }
}

//! Hosts `axion-kit` in the browser window next to the `axion-ui` screens it replaces, one
//! screen at a time (docs/macos plan, Phase E). The kit screens themselves live in
//! `browser/screens/` (see its module docs for the seam screen authors use); this module is
//! the plumbing under them and knows nothing about the browser.
//!
//! # One frame, three painters
//!
//! The window's frame is composed in a fixed order:
//!
//! 1. **Under:** the page cards and every `axion-ui` plane up to the *anchor planes* (the bars
//!    and the sidebar: what the kit's chrome lies on), drawn by the old
//!    [`axion_compositor::Compositor`] into its target (`Compositor::render_offscreen`), as
//!    every frame before the kit.
//! 2. **Kit:** the kit's [`axion_kit::DrawList`] drawn by [`KitCompositor::render_onto`] right
//!    onto that target: only the kit's own shapes, no copy of the frame. Its glass samples the
//!    page and the old UI beneath it and keeps its blurred backdrop cached until something under
//!    it changes: the host says what changed ([`Damage`]); a page frame re-blurs only glass that
//!    lies over the page, never the toolbar's (the page is never behind the bar), so playback
//!    costs the kit no blur. The bars' glass samples only its bar (`Builder::backdrop_clip`):
//!    the page beside it never lightens or tints it.
//! 3. **Over:** the `axion-ui` planes stacked above the anchors (menus, popovers, sheets, the
//!    overview, tooltips) drawn by the old compositor on a copy of that frame
//!    (`Compositor::draw_over`); skipped (no copy) while there are none.
//!
//! The old compositor's present blit then cuts the window's corners. While the kit draws
//! nothing (fullscreen video hides the bars), step 2 is skipped and the frame costs what it did
//! before the kit. Measured with `browser::screens`' `bench_page_frames` (a page frame at
//! 2560 × 1440, the sidebar open): Radeon 610M 3.59 → 3.71 ms, RTX 3070 Ti 0.72 → 0.78 ms.
//!
//! # Input
//!
//! The browser asks [`KitHost::takes_pointer`] with whether an over plane covers the point:
//! over planes beat the kit, the kit beats the anchor planes and the page. A press on a kit
//! widget holds the pointer for the kit until its release. Keys go to the kit only while it
//! has keyboard focus that the user can see (Tab navigation) or a text input with an IME area;
//! keys it does not use come back from [`KitHost::frame`] for the keymap. A click anywhere else
//! takes the kit's focus away ([`KitHost::blur`]).
//!
//! # Idle
//!
//! [`KitHost::frame`] builds only when the kit wants a frame (input, an animation, a timer,
//! [`KitHost::invalidate`]); [`KitHost::wake_at`] says when a timer is due, and the browser's
//! frame skip sees the kit's list only when it changed. An idle kit costs no frames.

use std::time::{Duration, Instant};

use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Chord, Config, Modifiers, Scheme};
use axion_kit::{
    Clipboard, CursorShape, FrameInfo, InputEvent, KitTheme, PointerButton, Rect, SharedText, TextEngine, Ui,
};
use glam::Vec2;
use winit::window::CursorIcon;

/// Which part of the under frame changed since the kit last composed over it (physical px).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Damage {
    /// Everything (or something whose place is unknown).
    pub all: bool,
    /// Old chrome changed here: glass whose blur reaches it captures its backdrop again.
    pub chrome: Rect,
    /// A page frame changed here: only glass lying over it captures again; the toolbar's glass
    /// beside the page keeps its backdrop (plan §4.5), so playback costs no blur.
    pub page: Rect,
}

impl Damage {
    pub const ALL: Damage =
        Damage { all: true, chrome: Rect::new(0.0, 0.0, 0.0, 0.0), page: Rect::new(0.0, 0.0, 0.0, 0.0) };

    /// Old chrome changed in `rect` too.
    pub fn chrome(mut self, rect: Rect) -> Self {
        self.chrome = grow(self.chrome, rect);
        self
    }

    /// A page frame changed in `rect` too.
    pub fn page(mut self, rect: Rect) -> Self {
        self.page = grow(self.page, rect);
        self
    }
}

fn grow(area: Rect, rect: Rect) -> Rect {
    match (area.is_empty(), rect.is_empty()) {
        (_, true) => area,
        (true, false) => rect,
        (false, false) => area.union(&rect),
    }
}

/// The system clipboard for the kit's text fields (opened when first used).
#[derive(Default)]
struct SystemClipboard(Option<arboard::Clipboard>);

impl SystemClipboard {
    fn get(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.0.is_none() {
            self.0 =
                arboard::Clipboard::new().inspect_err(|e| tracing::debug!("kit: no clipboard: {e}")).ok();
        }
        self.0.as_mut()
    }
}

impl Clipboard for SystemClipboard {
    fn read(&mut self) -> Option<String> {
        self.get()?.get_text().ok()
    }

    fn write(&mut self, text: &str) {
        if let Some(clipboard) = self.get()
            && let Err(e) = clipboard.set_text(text)
        {
            tracing::debug!("kit: copying failed: {e}");
        }
    }
}

/// The kit's half of the window: its `Ui`, text engine and compositor (see the module docs).
pub struct KitHost<M> {
    ui: Ui<M>,
    text: SharedText,
    compositor: KitCompositor,
    epoch: Instant,
    /// The kit has the pointer (it is over a kit widget).
    pointer_in: bool,
    /// A press on a kit widget is held: the kit keeps the pointer until the release.
    captured: bool,
    /// The kit composed the last frame (else it was skipped and missed what changed under it).
    composed: bool,
    /// The list has something to draw.
    visible: bool,
    /// Probe results may still arrive for this many polls after a frame.
    polls: u32,
    /// See [`KitHost::version`].
    version: u64,
    /// See [`KitHost::builds`].
    builds: u64,
}

/// How often [`KitHost::poll`] looks for glass probe results after a composed frame.
const POLLS_AFTER_FRAME: u32 = 8;

impl<M> KitHost<M> {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, config: &Config, dark: bool) -> Self {
        let theme = KitTheme::from_config(config, scheme(dark));
        let text = SharedText::new(TextEngine::new());
        text.borrow_mut().set_theme(&theme);
        let mut ui = Ui::new(theme);
        ui.set_text_measure(Box::new(text.clone()));
        ui.set_clipboard(Box::new(SystemClipboard::default()));
        // Release builds never panic on a kit rule; debug builds do (the gallery's tests find them).
        ui.set_strict(cfg!(debug_assertions));
        Self {
            ui,
            text,
            compositor: KitCompositor::new(device, queue),
            epoch: Instant::now(),
            pointer_in: false,
            captured: false,
            composed: false,
            visible: false,
            polls: 0,
            version: 0,
            builds: 0,
        }
    }

    /// The config or the light/dark appearance changed: the next frame rebuilds in the new theme.
    pub fn set_theme(&mut self, config: &Config, dark: bool) {
        let theme = KitTheme::from_config(config, scheme(dark));
        self.text.borrow_mut().set_theme(&theme);
        self.ui.set_theme(theme);
    }

    /// The kit's clock (seconds since the host started).
    pub fn now(&self) -> f32 {
        self.epoch.elapsed().as_secs_f32()
    }

    /// App state the screens show changed: the next frame rebuilds.
    pub fn invalidate(&mut self) {
        self.ui.invalidate();
    }

    /// Whether the kit wants a frame now (input, a change, a running animation, a due timer).
    pub fn wants_frame(&self) -> bool {
        self.ui.wants_frame(self.now())
    }

    /// When a kit timer (long press, tooltip delay) wants a frame, if one is pending.
    pub fn wake_at(&self) -> Option<Instant> {
        let at = self.ui.next_wake()?;
        Some(self.epoch + Duration::from_secs_f32(at.max(0.0)))
    }

    // ---- input ----

    /// Whether the pointer at `p` (pt) belongs to the kit: it holds a press, or `p` is on a kit
    /// widget and no old plane above the kit (`covered`) lies there.
    pub fn takes_pointer(&self, p: Vec2, covered: bool) -> bool {
        self.captured || (!covered && self.ui.hit_test([p.x, p.y]).is_some())
    }

    /// The pointer moved to `p` (pt); `taken` from [`KitHost::takes_pointer`]. Returns `taken`.
    pub fn pointer_moved(&mut self, p: Vec2, taken: bool) -> bool {
        if taken {
            self.ui.push_input(InputEvent::PointerMoved([p.x, p.y]));
            self.pointer_in = true;
        } else {
            self.pointer_left();
        }
        taken
    }

    /// The pointer left the kit (or the window).
    pub fn pointer_left(&mut self) {
        if self.pointer_in && !self.captured {
            self.ui.push_input(InputEvent::PointerLeft);
            self.pointer_in = false;
        }
    }

    /// Whether the kit has the pointer (for the cursor).
    pub fn has_pointer(&self) -> bool {
        self.pointer_in || self.captured
    }

    /// A pointer button at `p`; `taken` from [`KitHost::takes_pointer`]. Returns whether the
    /// kit took it (a release always goes to the kit when it holds the press).
    pub fn button(&mut self, button: PointerButton, pressed: bool, p: Vec2, taken: bool) -> bool {
        if pressed {
            if !taken {
                // The press goes elsewhere (the page, the old UI, a window's own area): no
                // kit field keeps the keyboard.
                self.blur();
                return false;
            }
            self.captured = button == PointerButton::Primary;
            self.pointer_in = true;
            self.ui.push_input(InputEvent::PointerMoved([p.x, p.y]));
            self.ui.push_input(InputEvent::PointerButton { button, pressed });
            return true;
        }
        if !self.captured && !(taken && button != PointerButton::Primary) {
            return false;
        }
        if button == PointerButton::Primary {
            self.captured = false;
        }
        self.ui.push_input(InputEvent::PointerButton { button, pressed });
        true
    }

    /// A press at `p` (pt) that went elsewhere (the page, the old UI): it closes an open
    /// light-dismiss popover or menu as a press outside it inside the kit would, else it only
    /// takes the kit's keyboard focus away. Returns whether it closed something (then the
    /// press did only that, as a press outside a macOS popover).
    pub fn press_outside(&mut self, p: Vec2) -> bool {
        self.blur();
        if !self.ui.light_dismiss_open() {
            return false;
        }
        // Dismissing takes the press (the kit records no press to release later).
        self.ui.push_input(InputEvent::PointerMoved([p.x, p.y]));
        self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        self.ui.push_input(InputEvent::PointerLeft);
        self.pointer_in = false;
        true
    }

    /// Scrolling (pt; positive y moves content up) or the end of a touchpad scroll.
    pub fn scroll(&mut self, delta: Option<Vec2>) {
        self.ui.push_input(match delta {
            Some(d) => InputEvent::Scroll([d.x, d.y]),
            None => InputEvent::ScrollEnd,
        });
    }

    /// Whether keys go to the kit: a focused widget the user can see is focused, or a text input
    /// (it places the IME).
    pub fn wants_keys(&self) -> bool {
        self.ui.focused().is_some() && (self.ui.focus_visible() || self.ui.ime_area().is_some())
    }

    /// A key (pressed or released) with the text it typed.
    pub fn key(&mut self, chord: Chord, pressed: bool, text: Option<&str>) {
        self.ui.push_input(InputEvent::Key { chord, pressed });
        if pressed && let Some(text) = text.filter(|t| !t.chars().all(char::is_control)) {
            self.ui.push_input(InputEvent::Text(text.to_owned()));
        }
    }

    /// An input method event, while the kit has a text input focused.
    pub fn ime(&mut self, event: &winit::event::Ime) {
        use winit::event::Ime;
        match event {
            Ime::Preedit(text, cursor) => {
                self.ui.push_input(InputEvent::Preedit { text: text.clone(), cursor: *cursor })
            }
            Ime::Commit(text) => {
                self.ui.push_input(InputEvent::Preedit { text: String::new(), cursor: None });
                self.ui.push_input(InputEvent::Text(text.clone()));
            }
            Ime::Disabled => self.ui.push_input(InputEvent::Preedit { text: String::new(), cursor: None }),
            Ime::Enabled => {}
        }
    }

    pub fn modifiers(&mut self, modifiers: Modifiers) {
        self.ui.push_input(InputEvent::Modifiers(modifiers));
    }

    /// The window came to the front or went to the back.
    pub fn window_focused(&mut self, active: bool) {
        self.ui.push_input(InputEvent::WindowFocused(active));
        if !active {
            self.captured = false;
        }
    }

    /// Something outside the kit took the keyboard (a field of the old UI, the page).
    pub fn blur(&mut self) {
        if self.ui.focused().is_some() {
            self.ui.set_focus(None);
        }
    }

    /// The pointer shape over the kit (`None` while the pointer is elsewhere).
    pub fn cursor(&self) -> Option<CursorIcon> {
        self.has_pointer().then(|| match self.ui.cursor() {
            CursorShape::Default => CursorIcon::Default,
            CursorShape::Pointer => CursorIcon::Pointer,
            CursorShape::Text => CursorIcon::Text,
            CursorShape::Grab => CursorIcon::Grab,
            CursorShape::Grabbing => CursorIcon::Grabbing,
            CursorShape::ResizeColumn => CursorIcon::ColResize,
            CursorShape::ResizeRow => CursorIcon::RowResize,
        })
    }

    /// Where the focused kit text input wants the IME (pt), if one is focused.
    pub fn ime_area(&self) -> Option<Rect> {
        self.ui.ime_area()
    }

    // ---- frames ----

    /// Runs a kit frame for a window of `viewport` pt at `scale` when one is wanted: `build`
    /// lays out every kit screen. Returns the messages the screens sent and the keys no kit
    /// widget used (for the keymap); both empty when nothing ran.
    pub fn frame(
        &mut self,
        viewport: Vec2,
        scale: f32,
        build: impl FnOnce(&mut Ui<M>),
    ) -> (Vec<M>, Vec<Chord>) {
        let time = self.now();
        let info = FrameInfo { viewport: [viewport.x, viewport.y], scale, time };
        if !self.ui.wants_frame(time)
            && self.ui.frame_info().viewport == info.viewport
            && self.ui.frame_info().scale == scale
        {
            return (Vec::new(), Vec::new());
        }
        let list = self.ui.frame(info, build);
        self.builds += 1;
        self.visible = list.layers().iter().any(|l| !l.is_empty());
        if list.changed() {
            self.version += 1;
        }
        let messages = self.ui.drain_messages().collect();
        let keys = self.ui.drain_unhandled_keys().collect();
        (messages, keys)
    }

    /// Counts the kit's builds: what the accessibility tree is made from changes only with it.
    pub fn builds(&self) -> u64 {
        self.builds
    }

    /// Changes whenever the kit's picture may have changed (a list that draws something else,
    /// glass that flipped): the window's frame skip compares it.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Draws the kit onto `under` (the old compositor's target, drawn anew for this frame: the
    /// window's size, `Rgba8Unorm` with an sRGB view format); `damage` says what changed in it
    /// since the last frame, for the glass's cached backdrops. Returns whether the kit drew.
    pub fn compose(&mut self, under: &wgpu::Texture, damage: Damage) -> bool {
        if !self.visible {
            self.composed = false;
            return false;
        }
        // A frame the kit sat out: what changed under it is unknown.
        let damage = if self.composed { damage } else { Damage::ALL };
        if damage.all {
            self.compositor.invalidate();
        } else {
            self.compositor.invalidate_rect(damage.chrome);
            self.compositor.invalidate_page_rect(damage.page);
        }
        let list = self.ui.draw_list();
        let params = glass_params(self.ui.theme(), list.scale);
        let frame = KitFrame { list, pages: &[], pages_changed: false, glass: Some(&params) };
        let report = self.compositor.render_onto(frame, &mut self.text.borrow_mut(), under);
        if report.is_some() {
            self.polls = POLLS_AFTER_FRAME;
        }
        self.composed = true;
        report.is_some()
    }

    /// Looks for glass probe results (small glass flipping light/dark over what is under it);
    /// returns whether the kit must build again. Cheap; call it once per loop turn.
    pub fn poll(&mut self) -> bool {
        if self.polls == 0 {
            return false;
        }
        self.polls -= 1;
        if !self.compositor.poll() {
            return false;
        }
        let compositor = &mut self.compositor;
        self.ui.sync_glass_faces(|key| compositor.glass_face(key.0))
    }

    /// Whether probe results may still arrive (keep polling at the display's rate).
    pub fn polling(&self) -> bool {
        self.polls > 0
    }

    /// The kit's builder state (tests, capture aids).
    pub fn ui(&mut self) -> &mut Ui<M> {
        &mut self.ui
    }

    /// The kit's builder state, to read (where widgets were laid out, what has the focus).
    pub fn ui_ref(&self) -> &Ui<M> {
        &self.ui
    }

    /// Gives the keyboard focus to the widget `key` (`None`: to nobody); the next frame builds.
    pub fn set_focus(&mut self, key: Option<axion_kit::KeyId>) {
        if self.ui.focused() != key {
            self.ui.set_focus(key);
            self.ui.invalidate();
        }
    }

    /// Keyboard navigation into the kit (F6 from the page): the focus ring on the first
    /// focusable widget whose key path starts with one of `areas` (in that order), else the first
    /// one there is. Returns whether something took the focus.
    pub fn focus_first(&mut self, areas: &[&str]) -> bool {
        let ui = &self.ui;
        let key = areas
            .iter()
            .find_map(|area| ui.focus_chain().find(|k| ui.key_path(*k).is_some_and(|p| p.starts_with(area))));
        let taken = self.ui.focus_with_ring(key).is_some();
        self.ui.invalidate();
        taken
    }

    /// Registers the texture screens draw with `PaintOp::Image { id }` (site icons, pictures);
    /// `srgb_view`: the view's format decodes sRGB.
    pub fn set_image(&mut self, id: u64, view: wgpu::TextureView, srgb_view: bool) {
        self.compositor.set_image(id, view, srgb_view);
    }

    pub fn remove_image(&mut self, id: u64) {
        self.compositor.remove_image(id);
    }
}

fn scheme(dark: bool) -> Scheme {
    if dark { Scheme::Dark } else { Scheme::Light }
}

/// The kit's name for a winit mouse button.
pub fn pointer_button(button: winit::event::MouseButton) -> Option<PointerButton> {
    match button {
        winit::event::MouseButton::Left => Some(PointerButton::Primary),
        winit::event::MouseButton::Right => Some(PointerButton::Secondary),
        winit::event::MouseButton::Middle => Some(PointerButton::Middle),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_grows_by_kind() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(20.0, 20.0, 5.0, 5.0);
        let none = Damage::default();
        assert_eq!(none.chrome(a).chrome, a);
        assert_eq!(none.chrome(a).chrome(b).chrome, a.union(&b));
        assert_eq!(none.chrome(a).page(b).page, b, "page frames apart from chrome");
        assert_eq!(none.chrome(Rect::new(0.0, 0.0, 0.0, 0.0)), none, "nothing drawn");
        assert!(Damage::ALL.chrome(a).all);
    }
}

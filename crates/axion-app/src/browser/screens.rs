//! The browser's kit screens: the seam Phase E migrates the chrome through, one area at a time
//! (docs/macos plan §9, E1–E4). The host under it (`crate::kit_host`) composes the kit into the
//! same frame as the remaining `axion-ui` screens and routes input; this module connects it to
//! the browser.
//!
//! # Writing a screen
//!
//! Each area has its own file below `browser/screens/` and owns everything in it, so areas are
//! written in parallel without touching shared code:
//!
//! | Area | File | Package |
//! |---|---|---|
//! | toolbar (window buttons, sidebar toggle, back/forward, later the address field) | `toolbar.rs` | E1 |
//! | tab bar | `tab_bar.rs` | E2 |
//! | sidebar (header today; sections later) | `sidebar.rs` | E3 |
//! | tab overview | `overview.rs` | E4 |
//!
//! An area file has four parts:
//!
//! - `pub struct State`: plain data the view shows (`Clone + PartialEq`). It is gathered fresh
//!   for every kit frame; when it differs from the last one, the kit builds again. Nothing
//!   else makes an idle kit build, so put everything the view reads in here.
//! - `pub fn state(b: &Browser) -> State`: gathers it (a child module of `browser` sees the
//!   browser's fields). Read only; no side effects.
//! - `pub fn view(ui: &mut Ui<Msg>, s: &State, w: &WindowView)`: the builder code (docs/macos
//!   plan §3). Place the area with [`area`] in a slot the old UI leaves for it (see below), or
//!   anywhere in the window for floating things. Clicks send [`Msg`]s: `Msg::Run(action)` for
//!   anything the keymap can do (handled by `Browser::run`, so keyboard and button behave the
//!   same), or the area's own `Msg::<Area>(..)`.
//! - `pub enum Msg` and `impl Browser { pub(super) fn <area>_message(&mut self, msg: Msg) }`:
//!   the area's own messages and what they do.
//!
//! Keys of an area start with its name (`toolbar/…`): they are the widgets' ids for tests and
//! debugging (`Ui::key_for("toolbar/nav/back")`) and must stay unique.
//!
//! # Sharing the window with the old UI
//!
//! - **Slots.** While an area's neighbours are still `axion-ui`, the old layout keeps room for
//!   it: an empty node in its tree (`Chrome::kit_slot`). The area builds at the slot's frame;
//!   an area whose width comes from its content reports it back (`Chrome::set_kit_slot_width`,
//!   see [`Browser::kit_frame`]) and the old layout makes that much room in the same frame.
//!   Remove the slot when the neighbours move to the kit too.
//! - **Layer order.** Page cards, then the old planes up to the *anchors*
//!   (`Chrome::kit_anchor_planes`: the bars and the sidebar), then every kit layer (content,
//!   glass, overlays), then the remaining old planes (menus, popovers, sheets, the overview,
//!   tooltips). Kit glass samples the page and the old chrome under it.
//! - **Pointer.** The old planes above the kit win, then the kit, then the anchors and the page.
//!   Free space in a kit area that should move the window goes into `FrameState::drag_regions`.
//! - **Keyboard.** Kit widgets get keys while they have keyboard focus the user can see (Tab)
//!   or a text input is focused; keys they do not use go through the keymap. A click on the old
//!   UI or the page takes the kit's focus away. The kit's text inputs get the IME and the
//!   clipboard.
//! - **Frames.** The kit builds only when input arrived, an animation runs, a timer is due, the
//!   theme changed or a `State` changed; an unchanged kit adds no frames.

mod overview;
mod sidebar;
mod tab_bar;
mod toolbar;

use axion_compositor::Rect as Frame;
use axion_config::Action;
use axion_kit::controls::window_buttons::WindowButtonColors;
use axion_kit::{Align, Chord, Ui};
use glam::Vec2;

use super::*;
use axion_compositor::glyphon;

use crate::kit_host::{Damage, KitHost, pointer_button};

/// What kit widgets send.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// Runs a keymap action (`Browser::run`).
    Run(Action),
    // An area's own messages (its `Msg` has no variants until the area needs one).
    #[expect(dead_code, reason = "the toolbar has no messages of its own yet (E1)")]
    Toolbar(toolbar::Msg),
    #[expect(dead_code, reason = "the tab bar moves to the kit in E2")]
    TabBar(tab_bar::Msg),
    #[expect(dead_code, reason = "the sidebar has no messages of its own yet (E3)")]
    Sidebar(sidebar::Msg),
    #[expect(dead_code, reason = "the overview moves to the kit in E4")]
    Overview(overview::Msg),
}

/// The window, as every area may need it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WindowView {
    /// Logical size (pt).
    pub size: Vec2,
    /// Fullscreen (F11, a page's or the player's): the zoom button's arrows point inwards.
    pub fullscreen: bool,
    /// The window buttons' colours (`[window]`).
    pub button_colors: WindowButtonColors,
}

/// Everything the kit screens show, gathered before each kit frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    pub window: WindowView,
    pub toolbar: toolbar::State,
    pub tab_bar: tab_bar::State,
    pub sidebar: sidebar::State,
    pub overview: overview::State,
}

impl View {
    fn gather(b: &Browser) -> Self {
        Self {
            window: WindowView {
                size: b.logical_size(),
                fullscreen: b.window_fullscreen(),
                button_colors: WindowButtonColors::from_config(&b.config.window),
            },
            toolbar: toolbar::state(b),
            tab_bar: tab_bar::state(b),
            sidebar: sidebar::state(b),
            overview: overview::state(b),
        }
    }
}

/// Builds every kit screen.
fn build(ui: &mut Ui<Msg>, view: &View) {
    toolbar::view(ui, &view.toolbar, &view.window);
    tab_bar::view(ui, &view.tab_bar, &view.window);
    sidebar::view(ui, &view.sidebar, &view.window);
    overview::view(ui, &view.overview, &view.window);
}

/// A row placed at `slot` (pt), its children centred vertically: the root of an area that
/// fills a slot of the old UI. `width`: the slot's width, or `None` to size to the content
/// (put the content in one child row and read its width back for the slot).
pub(crate) fn area(
    ui: &mut Ui<Msg>,
    key: &'static str,
    slot: Frame,
    width: Option<f32>,
    children: impl FnOnce(&mut Ui<Msg>),
) {
    let row = ui.row(key, children).at([slot.origin.x, slot.origin.y]).height(slot.size.y).align(Align::Center);
    if let Some(width) = width {
        row.width(width);
    }
}

/// The window's close, minimize and zoom buttons (custom decorations), in the row being built.
pub(crate) fn window_buttons(ui: &mut Ui<Msg>, window: &WindowView) {
    ui.window_buttons("lights")
        .colors(window.button_colors)
        .fullscreen(window.fullscreen)
        .on_close(Msg::Run(Action::CloseWindow))
        .on_minimize(Msg::Run(Action::MinimizeWindow))
        .on_zoom(Msg::Run(Action::ToggleMaximize));
}

/// The kit's rectangle type from the compositor's (both physical px).
fn kit_rect(r: Rect) -> axion_kit::Rect {
    axion_kit::Rect::new(r.origin.x, r.origin.y, r.size.x, r.size.y)
}

/// Where an old layer draws (physical px), or `None` when that is not known (text without
/// bounds): then everything counts as changed.
fn layer_bounds(layer: &Layer<'_>) -> Option<Rect> {
    fn union(a: Option<Rect>, b: Rect) -> Option<Rect> {
        Some(match a {
            None => b,
            Some(a) => {
                let min = a.origin.min(b.origin);
                let max = (a.origin + a.size).max(b.origin + b.size);
                Rect { origin: min, size: max - min }
            }
        })
    }
    let empty = Rect::new(0.0, 0.0, 0.0, 0.0);
    let content = match layer {
        Layer::Image(image) => return Some(image.rect),
        Layer::Content(content) => content,
    };
    let mut bounds = None;
    for quad in &content.quads {
        // A shadow reaches its blur beyond its rectangle.
        bounds = union(bounds, quad.rect.inset(-quad.softness.max(0.0) * 2.0));
    }
    for image in &content.images {
        bounds = union(bounds, image.rect);
    }
    for icon in &content.icons {
        bounds = union(bounds, icon.rect);
    }
    for text in &content.text {
        let b = text.bounds;
        if b.left == i32::MIN || b.top == i32::MIN || b.right == i32::MAX || b.bottom == i32::MAX {
            return None;
        }
        let r = Rect::new(b.left as f32, b.top as f32, (b.right - b.left) as f32, (b.bottom - b.top) as f32);
        bounds = union(bounds, r);
    }
    // A clipped layer draws only inside its clip.
    match (bounds, content.clip) {
        (Some(b), Some(clip)) => {
            let min = b.origin.max(clip.origin);
            let max = (b.origin + b.size).min(clip.origin + clip.size);
            Some(Rect { origin: min, size: (max - min).max(Vec2::ZERO) })
        }
        (bounds, _) => Some(bounds.unwrap_or(empty)),
    }
}

/// Frames the kit may build again in one window frame (slot widths and messages settle).
const SETTLE_PASSES: usize = 3;

impl Browser {
    pub(super) fn new_kit_host(device: &wgpu::Device, queue: &wgpu::Queue, config: &Config, dark: bool) -> KitHost<Msg> {
        KitHost::new(device, queue, config, dark)
    }

    /// Runs the kit for this window frame (after the old UI's layout): builds when wanted, sizes
    /// the slots, handles the messages and keys it produced. Lays the old UI out again when a
    /// slot or a message changed it.
    pub(super) fn kit_frame(&mut self) {
        let active = self.window_in_front();
        if self.kit_window_active != Some(active) {
            self.kit_window_active = Some(active);
            self.kit.window_focused(active);
        }
        self.kit_capture_pointer();
        for _ in 0..SETTLE_PASSES {
            let view = View::gather(self);
            if self.kit_view.as_ref() != Some(&view) {
                self.kit.invalidate();
            }
            let (messages, keys) =
                self.kit.frame(self.logical_size(), self.scale(), |ui| build(ui, &view));
            self.kit_view = Some(view);
            let width = toolbar::content_width(self.kit.ui());
            let resized = self.chrome.set_kit_slot_width(&mut self.ui, width);
            let handled = !messages.is_empty() || !keys.is_empty();
            for msg in messages {
                self.kit_message(msg);
            }
            self.kit_keys(keys);
            if !resized && !handled {
                break;
            }
            self.ui.layout();
            self.kit.invalidate();
        }
        if self.kit.wants_frame() {
            // An animation runs: the next frame comes at once.
            self.idle_redraw_at = None;
        }
    }

    fn kit_message(&mut self, msg: Msg) {
        match msg {
            Msg::Run(action) => self.run(action),
            Msg::Toolbar(m) => self.toolbar_message(m),
            Msg::TabBar(m) => self.tab_bar_message(m),
            Msg::Sidebar(m) => self.sidebar_message(m),
            Msg::Overview(m) => self.overview_message(m),
        }
    }

    /// Keys no kit widget used go through the keymap, like keys anywhere else.
    fn kit_keys(&mut self, keys: Vec<Chord>) {
        for chord in keys {
            if let Some(action) = self.keymap.action_for(&chord) {
                if action == Action::Quit {
                    self.quit_at = Some(Instant::now());
                } else {
                    self.run(action);
                }
            }
        }
    }

    /// The old planes the kit lies on (see the module docs).
    fn kit_anchors(&self) -> [axion_ui::taffy::NodeId; 5] {
        self.chrome.kit_anchor_planes()
    }

    /// Whether the pointer at `p` belongs to the kit (see the module docs).
    pub(super) fn kit_takes_pointer(&self, p: Vec2) -> bool {
        let anchors = self.kit_anchors();
        self.kit.takes_pointer(p, self.ui.covers_above(&anchors, p))
    }

    /// The pointer moved: the kit takes it where it lies on top. Returns whether it did (then
    /// neither the old UI nor the page see the move).
    pub(super) fn kit_pointer_moved(&mut self, p: Vec2) -> bool {
        let taken = self.kit_takes_pointer(p);
        self.kit.pointer_moved(p, taken)
    }

    /// A button press or release: the kit takes it where it lies on top or holds the press.
    /// A press elsewhere takes the kit's keyboard focus away.
    pub(super) fn kit_button(&mut self, button: winit::event::MouseButton, pressed: bool, p: Vec2) -> bool {
        let Some(button) = pointer_button(button) else { return false };
        let taken = self.kit_takes_pointer(p);
        let took = self.kit.button(button, pressed, p, taken);
        if pressed && !took {
            self.kit.blur();
        }
        if took {
            self.idle_redraw_at = None;
        }
        took
    }

    /// Wheel and touchpad scrolling over the kit (`None`: the fingers left the touchpad).
    pub(super) fn kit_scroll(&mut self, delta: Option<Vec2>) -> bool {
        if !self.pointer.is_some_and(|p| self.kit_takes_pointer(p)) {
            return false;
        }
        // The page scrolls down for a positive y; the kit's content moves up for one.
        self.kit.scroll(delta.map(|d| -d));
        true
    }

    /// A key, when the kit has the keyboard (see the module docs). Returns whether it took it.
    pub(super) fn kit_keyboard(&mut self, event: &winit::event::KeyEvent) -> bool {
        if !self.kit.wants_keys() {
            return false;
        }
        let Some(chord) = input::chord(event, self.modifiers) else { return false };
        let text = (!self.modifiers.ctrl && !self.modifiers.logo).then(|| event.text.as_deref()).flatten();
        self.kit.key(chord, event.state.is_pressed(), text);
        true
    }

    /// Input method events go to a focused kit text input.
    pub(super) fn kit_ime(&mut self, event: &winit::event::Ime) {
        if self.kit.ime_area().is_some() {
            self.kit.ime(event);
        }
    }

    /// The IME follows the kit's focused text input (only the kit's inputs use it).
    pub(super) fn kit_sync_ime(&mut self) {
        let area = self.kit.ime_area();
        if area.is_some() != self.kit_ime_allowed {
            self.kit_ime_allowed = area.is_some();
            self.window.set_ime_allowed(self.kit_ime_allowed);
        }
        if let Some(r) = area {
            self.window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(f64::from(r.x), f64::from(r.y)),
                winit::dpi::LogicalSize::new(f64::from(r.w), f64::from(r.h)),
            );
        }
    }

    /// The kit's cursor while it has the pointer.
    pub(super) fn kit_cursor(&self) -> Option<winit::window::CursorIcon> {
        self.kit.cursor()
    }

    /// Capture aids (`lights-hover`, `lights-press-*`): the pointer rests on (or holds) a window
    /// button, wherever the buttons are now.
    fn kit_capture_pointer(&mut self) {
        let Some(light) = self.frame.hover_override else { return };
        let ui = self.kit.ui();
        let rect = ["toolbar/content/lights", "sidebar/lights"]
            .into_iter()
            .map(|group| format!("{group}/{}", light.key()))
            .map(|path| Ui::<Msg>::key_for(&path))
            .filter(|&key| ui.key_path(key).is_some())
            .find_map(|key| ui.rect_of(key));
        let Some(rect) = rect else {
            // Not built yet: the next frame looks again.
            self.kit.invalidate();
            return;
        };
        let p = Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        if self.kit.ui().pointer() != Some([p.x, p.y]) {
            self.kit.pointer_moved(p, true);
            if self.frame.press_override == Some(light) {
                self.kit.button(axion_kit::PointerButton::Primary, true, p, true);
            }
        }
    }
}

/// The old UI's layers under the kit as last drawn: what tells the kit which part of its
/// backdrop changed.
#[derive(Default)]
pub(crate) struct UnderTracker {
    /// Fingerprints and bounds (physical px) of the layers.
    layers: Vec<(u64, Option<Rect>)>,
    /// The fingerprint of the clear colour.
    clear: u64,
    /// `engine.counters().page_frames` then.
    page_frames: u64,
}

impl UnderTracker {
    /// What changed since the last drawn frame: `scene` is this frame's, `page` the page card
    /// (which changes its content with every page frame, counted by `page_frames`).
    pub(crate) fn damage(&mut self, scene: &Scene<'_>, page: Rect, page_frames: u64) -> Damage {
        let prints = scene.layer_fingerprints();
        let layers: Vec<(u64, Option<Rect>)> =
            prints.iter().skip(1).zip(&scene.layers).map(|(&print, layer)| (print, layer_bounds(layer))).collect();
        let clear = prints.first().copied().unwrap_or_default();
        let mut damage = Damage::None;
        if layers.len() != self.layers.len() || self.clear != clear {
            damage = Damage::All;
        } else {
            for (new, old) in layers.iter().zip(&self.layers) {
                if new.0 == old.0 {
                    continue;
                }
                for bounds in [new.1, old.1] {
                    damage = match bounds {
                        Some(r) => damage.add(kit_rect(r)),
                        None => Damage::All,
                    };
                }
            }
        }
        if page_frames != self.page_frames {
            damage = damage.add(kit_rect(page));
        }
        self.page_frames = page_frames;
        self.layers = layers;
        self.clear = clear;
        damage
    }
}

/// Draws the kit over the old compositor's target and presents the frame on `output` (see
/// `crate::kit_host`): `over` are the old planes above the kit, `damage` what changed in the
/// target since the last frame.
pub(crate) fn present(
    compositor: &mut Compositor,
    kit: &mut KitHost<Msg>,
    fonts: &mut glyphon::FontSystem,
    over: &[Layer<'_>],
    output: &wgpu::TextureView,
    size: (u32, u32),
    damage: Damage,
) {
    let Some((under_texture, under_view)) = compositor.target().map(|(t, v)| (t.clone(), v.clone())) else {
        return;
    };
    let (base, base_view) = kit.compose(&under_view, size, damage).unwrap_or((under_texture, under_view));
    let (texture, view) = if over.is_empty() {
        (base, base_view)
    } else {
        compositor.draw_over(&base, over, fonts).unwrap_or((base, base_view))
    };
    compositor.present(&texture, &view, output);
}

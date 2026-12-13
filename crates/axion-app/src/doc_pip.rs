//! A site's own Document Picture-in-Picture window: `documentPictureInPicture.requestWindow()`,
//! which TikTok's mini player and other web apps use to float their player above everything.
//!
//! Chromium makes a popup view for it; Axion shows that view in a small always-on-top window of
//! its own (the same kind of window as the video PiP, see `pip.rs`) instead of letting it
//! become a tab. The page renders whatever it likes into it (its own controls included), so
//! pointer input goes to the view and only a thin layer is ours, shown while the pointer
//! is over the window: a grip to move it, close, and back to the tab that opened it (clear glass
//! on the kit, like the video PiP's). The window's edge band resizes it; its size is the view's
//! size.
//!
//! The opener's tab keeps playing while it floats: it counts as playing media, so it is never
//! frozen or discarded (`Browser::tab_infos`).

use crate::pip::{Output, Painter, TOP_BUTTON, edge_at};
use anyhow::Result;
use axion_compositor::{ImageDraw, Rect as Frame};
use axion_config::Config;
use axion_engine::{InputEvent, Modifiers, MouseButton as PageButton, ViewId, ViewSize};
use axion_i18n::tr;
use axion_kit::{Icon, Ink, PaintOp, PointerButton, Transition, Ui as KitUi, Weight};
use glam::Vec2;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, ResizeDirection};

/// Columns of the luminance probe across the window's top band.
const PROBE_COLS: u32 = 48;
const MARGIN: f32 = 8.0;
/// The window is never smaller than this (logical px).
const MIN_SIZE: Vec2 = Vec2::new(160.0, 100.0);

/// What the controls send.
#[derive(Clone, Copy, Debug, PartialEq)]
enum DocMsg {
    Close,
    BackToTab,
}

/// What the controls show.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DocView {
    size: Vec2,
    shown: bool,
    /// The grab pill shows: the pointer is over the window, or it just opened.
    grip_shown: bool,
    side: f32,
    /// The pill's opacity (`media.document_pip_grip_opacity`).
    grip_opacity: f32,
    /// The glyph's share of a control's side (`media.document_pip_icon_scale`).
    icon_scale: f32,
    /// Per control (close, back, grip): 1 draws light ink, 0 dark ink, between while it fades.
    ink: [f32; 3],
}

/// The ink colour for a mix of 0 (dark, for light content) to 1 (white, for dark content).
fn ink_color(mix: f32, alpha: f32) -> Ink {
    let v = 0.08 + 0.92 * mix.clamp(0.0, 1.0);
    Ink::Rgba([v, v, v, alpha])
}

/// Close at the top left, back to the tab at the top right, the grab pill in the middle (the
/// last of `rects`: its drawn pill; the window's hit area around it is bigger). The page draws
/// the window, so these are plain icons without glass, light or dark by the content behind.
fn build(ui: &mut KitUi<DocMsg>, v: DocView, rects: [(Vec2, Vec2); 3]) {
    let at = |p: Vec2| [p.x, p.y];
    if v.shown {
        let buttons = [
            (DocMsg::Close, Icon::Close, "close", tr("Close Picture in Picture")),
            (DocMsg::BackToTab, Icon::PictureInPicture, "back", tr("Back to Tab")),
        ];
        for (i, ((msg, icon, key, tip), (origin, extent))) in buttons.into_iter().zip(rects).enumerate() {
            let node = ui
                .element(key)
                .at(at(origin))
                .width(extent.x)
                .height(extent.y)
                .tooltip(tip)
                .on_click(msg)
                .transition(Transition::Fade)
                .node();
            ui.paint(
                node,
                PaintOp::Icon {
                    icon,
                    weight: Weight::Bold,
                    size: extent.x * v.icon_scale,
                    color: ink_color(v.ink[i], 1.0),
                },
            );
        }
    }
    if v.grip_shown {
        let (origin, extent) = rects[2];
        let node = ui
            .row("grip", |_| {})
            .at(at(origin))
            .width(extent.x)
            .height(extent.y)
            .capsule()
            .transition(Transition::Fade)
            .node();
        ui.paint(node, PaintOp::Fill { color: ink_color(v.ink[2], v.grip_opacity), inset: 0.0 });
    }
}

/// What the browser should do after something happened in the window.
pub enum DocPipOutcome {
    /// The window was closed (×, or by the window manager): the page's window closes.
    Close,
    /// Show the tab that opened it, and close the window.
    BackToTab,
    /// The window's size changed: the view follows.
    Resized(ViewId, ViewSize),
    /// Input for the page in the window.
    Input(ViewId, InputEvent),
}

pub struct DocPipWindow {
    output: Option<Output>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// The page's frame and the kit's controls over it.
    painter: Painter<DocMsg>,
    /// The page's window (a popup view) and the tab that opened it.
    pub view: ViewId,
    pub opener: ViewId,
    /// The window's first size (logical px).
    initial: Vec2,
    hovered: bool,
    pointer: Option<Vec2>,
    modifiers: Modifiers,
    /// The pointer press that went to the page (its release goes there too).
    page_press: Option<PageButton>,
    /// The pointer was last on a control or the edge, not on the page.
    off_page: bool,
    side: f32,
    /// The grab pill's drawn size and its hit area (logical px), and how long it shows after
    /// the window opens (`media.document_pip_grip_*`).
    grip: Vec2,
    grip_hit: Vec2,
    grip_opacity: f32,
    grip_intro: f32,
    /// When the window opened (the pill shows for a moment, hovered or not).
    opened_at: Option<std::time::Instant>,
    /// The pill's grab is under way (the cursor is closed until the pointer moves again).
    grabbing: bool,
    /// Content luminance handling (`media.document_pip_ink_*`): flips with hysteresis, then
    /// fades; `ink_light` is what each control draws (true: light ink), `ink_mix` its fade.
    ink_threshold: f32,
    ink_hysteresis: f32,
    ink_probe: std::time::Duration,
    ink_fade: f32,
    icon_scale: f32,
    ink_light: [bool; 3],
    ink_mix: [f32; 3],
    last_probe: Option<std::time::Instant>,
    last_tick: Option<std::time::Instant>,
    /// The page's newest frame.
    picture: Option<(wgpu::TextureView, (u32, u32))>,
    /// What the controls showed last (the kit builds when it changes).
    last_view: Option<DocView>,
    /// Presses and window-manager calls are simulated (capture aids): no real grab.
    pub synthetic: bool,
}

impl DocPipWindow {
    /// The window for the page's `view`, opened by tab `opener`; it opens with the next
    /// [`DocPipWindow::open`]. `asked` is the size the page asked for (zero where it did not).
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        config: &Config,
        view: ViewId,
        opener: ViewId,
        asked: Vec2,
    ) -> Self {
        let media = &config.media;
        let default = Vec2::new(media.document_pip_width, media.document_pip_height);
        let initial = Vec2::new(
            if asked.x >= 1.0 { asked.x } else { default.x },
            if asked.y >= 1.0 { asked.y } else { default.y },
        )
        .max(MIN_SIZE);
        Self {
            output: None,
            device: device.clone(),
            queue: queue.clone(),
            painter: Painter::new(device, queue, config),
            view,
            opener,
            initial,
            hovered: false,
            pointer: None,
            modifiers: Modifiers::default(),
            page_press: None,
            off_page: false,
            side: TOP_BUTTON,
            grip: Vec2::new(media.document_pip_grip_width, media.document_pip_grip_height).max(Vec2::ONE),
            grip_hit: Vec2::new(media.document_pip_grip_hit_width, media.document_pip_grip_hit_height),
            grip_opacity: media.document_pip_grip_opacity.clamp(0.0, 1.0),
            grip_intro: media.document_pip_grip_intro_seconds.max(0.0),
            opened_at: None,
            grabbing: false,
            ink_threshold: media.document_pip_ink_threshold.clamp(0.0, 1.0),
            ink_hysteresis: media.document_pip_ink_hysteresis.clamp(0.0, 0.5),
            ink_probe: std::time::Duration::from_secs_f32(media.document_pip_ink_probe_ms.max(16.0) / 1000.0),
            ink_fade: media.document_pip_ink_fade_seconds.max(0.0),
            icon_scale: media.document_pip_icon_scale.clamp(0.2, 1.0),
            ink_light: [true; 3],
            ink_mix: [1.0; 3],
            last_probe: None,
            last_tick: None,
            picture: None,
            last_view: None,
            synthetic: false,
        }
    }

    /// The window's first size (logical px).
    pub fn initial_size(&self) -> Vec2 {
        self.initial
    }

    pub fn id(&self) -> Option<winit::window::WindowId> {
        self.output.as_ref().map(|o| o.window.id())
    }

    pub fn needs_window(&self) -> bool {
        self.output.is_none()
    }

    /// Opens the OS window (from the event loop).
    pub fn open(
        &mut self,
        event_loop: &ActiveEventLoop,
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        config: &Config,
    ) -> Result<()> {
        if !self.needs_window() {
            return Ok(());
        }
        let output = Output::open(
            event_loop,
            instance,
            adapter,
            &self.device,
            LogicalSize::new(self.initial.x, self.initial.y),
            LogicalSize::new(MIN_SIZE.x, MIN_SIZE.y),
        )?;
        self.painter.ensure(&self.device, &self.queue, output.config.format);
        self.side = (TOP_BUTTON * config.media.pip_control_scale).max(config.media.pip_min_target);
        self.output = Some(output);
        self.opened_at = Some(std::time::Instant::now());
        Ok(())
    }

    /// The view's size for the window as it is (logical px, scale), once it is open.
    pub fn view_size(&self) -> Option<ViewSize> {
        let output = self.output.as_ref()?;
        Some(ViewSize { logical: output.logical_size().max(Vec2::ONE), scale: output.scale() })
    }

    pub fn set_theme(&mut self, config: &Config) {
        self.painter.set_theme(config);
    }

    /// Close, back to tab, and the drawn grab pill (centred, `MARGIN` from the top).
    fn rects(&self, size: Vec2) -> [(Vec2, Vec2); 3] {
        let s = Vec2::splat(self.side);
        [
            (Vec2::splat(MARGIN), s),
            (Vec2::new(size.x - MARGIN - self.side, MARGIN), s),
            (Vec2::new((size.x - self.grip.x) / 2.0, MARGIN), self.grip),
        ]
    }

    /// The area that moves the window: the pill's, grown to `grip_hit`, centred at the top.
    fn grip_hit_rect(&self, size: Vec2) -> (Vec2, Vec2) {
        let hit = self.grip_hit.max(self.grip);
        (Vec2::new((size.x - hit.x) / 2.0, 0.0), hit)
    }

    /// The pill is on screen: the pointer is over the window, or it opened a moment ago.
    fn grip_shown(&self) -> bool {
        self.hovered || self.opened_at.is_some_and(|t| t.elapsed().as_secs_f32() < self.grip_intro)
    }

    /// Measures the content under the controls (a band across the top of the picture) now and
    /// then, flips each control's ink with hysteresis, and fades it. Returns whether a fade runs.
    fn update_ink(&mut self, size: Vec2) -> bool {
        let now = std::time::Instant::now();
        let dt = self.last_tick.replace(now).map_or(0.0, |t| (now - t).as_secs_f32().min(0.1));
        let band = 2.0 * MARGIN + self.side;
        if size.x >= 1.0
            && size.y >= 1.0
            && self.last_probe.is_none_or(|t| t.elapsed() >= self.ink_probe)
            && let Some((view, _)) = &self.picture
            && self.painter.probe(view, Frame::new(0.0, 0.0, 1.0, (band / size.y).min(1.0)), PROBE_COLS, 1)
        {
            self.last_probe = Some(now);
        }
        if let Some((cols, cells)) = self.painter.take_probe() {
            let luminance = |from: f32, to: f32| {
                let a = ((from / size.x) * cols as f32).floor().clamp(0.0, cols as f32 - 1.0) as usize;
                let b = ((to / size.x) * cols as f32).ceil().clamp(a as f32 + 1.0, cols as f32) as usize;
                let cells = &cells[a.min(cells.len())..b.min(cells.len())];
                if cells.is_empty() {
                    return None;
                }
                let sum: f32 = cells
                    .iter()
                    .map(|c| {
                        (0.2126 * f32::from(c[0]) + 0.7152 * f32::from(c[1]) + 0.0722 * f32::from(c[2]))
                            / 255.0
                    })
                    .sum();
                Some(sum / cells.len() as f32)
            };
            for (i, (origin, extent)) in self.rects(size).into_iter().enumerate() {
                let (from, to) = if i == 2 {
                    let (o, e) = self.grip_hit_rect(size);
                    (o.x, o.x + e.x)
                } else {
                    (origin.x, origin.x + extent.x)
                };
                let Some(l) = luminance(from, to) else { continue };
                let (up, down) =
                    (self.ink_threshold + self.ink_hysteresis, self.ink_threshold - self.ink_hysteresis);
                if self.ink_light[i] && l > up {
                    self.ink_light[i] = false;
                } else if !self.ink_light[i] && l < down {
                    self.ink_light[i] = true;
                }
            }
        }
        let step = if self.ink_fade > 0.0 { dt / self.ink_fade } else { 1.0 };
        let mut fading = false;
        for (mix, light) in self.ink_mix.iter_mut().zip(self.ink_light) {
            let target = if light { 1.0 } else { 0.0 };
            if (*mix - target).abs() > 1e-3 {
                *mix += (target - *mix).clamp(-step, step);
                fading = true;
            } else {
                *mix = target;
            }
        }
        fading
    }

    fn controls_shown(&self) -> bool {
        self.hovered
    }

    /// 0 close, 1 back to tab, 2 grip: what is under `p` (only while the controls show).
    fn control_at(&self, p: Vec2) -> Option<usize> {
        let size = self.output.as_ref()?.logical_size();
        if !self.controls_shown() {
            return None;
        }
        let inside = |(o, s): (Vec2, Vec2)| p.cmpge(o).all() && p.cmplt(o + s).all();
        let rects = self.rects(size);
        // The buttons first: they win where the grip's hit area overlaps them.
        (0..2).find(|&i| inside(rects[i])).or_else(|| inside(self.grip_hit_rect(size)).then_some(2))
    }

    fn edge_width(config: &Config) -> f32 {
        config.window.resize_border_px.max(4.0)
    }

    pub fn window_event(&mut self, event: WindowEvent, config: &Config) -> Vec<DocPipOutcome> {
        let mut out = Vec::new();
        match event {
            WindowEvent::CloseRequested => out.push(DocPipOutcome::Close),
            WindowEvent::Resized(size) => {
                self.resized(size);
                if let Some(size) = self.view_size() {
                    out.push(DocPipOutcome::Resized(self.view, size));
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(output) = &self.output {
                    let size = output.window.inner_size();
                    self.resized(size);
                    if let Some(size) = self.view_size() {
                        out.push(DocPipOutcome::Resized(self.view, size));
                    }
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = crate::input::engine_modifiers(crate::input::modifiers(m.state()))
            }
            WindowEvent::CursorEntered { .. } => self.hovered = true,
            WindowEvent::Focused(false) => self.painter.kit.window_focused(false),
            WindowEvent::Focused(true) => self.painter.kit.window_focused(true),
            WindowEvent::CursorLeft { .. } => {
                self.hovered = false;
                self.pointer = None;
                self.painter.kit.pointer_left();
                if !self.off_page {
                    out.push(DocPipOutcome::Input(
                        self.view,
                        InputEvent::MouseLeave { modifiers: self.modifiers },
                    ));
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let Some(scale) = self.output.as_ref().map(Output::scale) else { return out };
                let p = Vec2::new(position.x as f32, position.y as f32) / scale;
                self.hovered = true;
                self.pointer = Some(p);
                let taken = self.painter.kit.takes_pointer(p, false);
                self.painter.kit.pointer_moved(p, taken);
                self.run_kit(&mut out);
                let size = self.output.as_ref().map_or(Vec2::ZERO, Output::logical_size);
                let edge = edge_at(size, Self::edge_width(config), p);
                let on_control = self.control_at(p).is_some();
                self.grabbing = false;
                self.set_cursor(edge, self.control_at(p) == Some(2));
                let off_page = edge.is_some() || on_control;
                if off_page && !self.off_page && self.page_press.is_none() {
                    // Left the page for the: the page's hover ends.
                    out.push(DocPipOutcome::Input(
                        self.view,
                        InputEvent::MouseLeave { modifiers: self.modifiers },
                    ));
                }
                self.off_page = off_page;
                if !off_page || self.page_press.is_some() {
                    out.push(DocPipOutcome::Input(
                        self.view,
                        InputEvent::MouseMove { pos: p, modifiers: self.modifiers },
                    ));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.mouse_button(state, button, config, &mut out)
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (Some(p), Some(scale)) = (self.pointer, self.output.as_ref().map(Output::scale)) else {
                    return out;
                };
                let delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => Vec2::new(x, y) * crate::browser::LINE_SCROLL,
                    MouseScrollDelta::PixelDelta(d) => Vec2::new(d.x as f32, d.y as f32) / scale,
                };
                out.push(DocPipOutcome::Input(
                    self.view,
                    InputEvent::Wheel { pos: p, delta, modifiers: self.modifiers },
                ));
            }
            _ => {}
        }
        out
    }

    fn set_cursor(&self, edge: Option<ResizeDirection>, grip: bool) {
        let Some(output) = &self.output else { return };
        let cursor = match edge {
            Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast) => CursorIcon::NwseResize,
            Some(ResizeDirection::NorthEast | ResizeDirection::SouthWest) => CursorIcon::NeswResize,
            Some(ResizeDirection::West | ResizeDirection::East) => CursorIcon::EwResize,
            Some(ResizeDirection::North | ResizeDirection::South) => CursorIcon::NsResize,
            None if grip && self.grabbing => CursorIcon::Grabbing,
            None if grip => CursorIcon::Grab,
            None => CursorIcon::Default,
        };
        output.window.set_cursor(cursor);
    }

    fn mouse_button(
        &mut self,
        state: ElementState,
        button: MouseButton,
        config: &Config,
        out: &mut Vec<DocPipOutcome>,
    ) {
        let pressed = state == ElementState::Pressed;
        let Some(p) = self.pointer else { return };
        let Some(output) = &self.output else { return };
        let window = output.window.clone();
        let size = output.logical_size();
        let page_button = match button {
            MouseButton::Left => PageButton::Left,
            MouseButton::Right => PageButton::Right,
            MouseButton::Middle => PageButton::Middle,
            _ => return,
        };
        if !pressed {
            if button == MouseButton::Left && self.painter.kit.button(PointerButton::Primary, false, p, false)
            {
                self.run_kit(out);
            }
            if self.page_press == Some(page_button) {
                self.page_press = None;
                out.push(DocPipOutcome::Input(
                    self.view,
                    InputEvent::MouseButton {
                        pos: p,
                        button: page_button,
                        pressed: false,
                        click_count: 1,
                        modifiers: self.modifiers,
                    },
                ));
            }
            return;
        }
        if button == MouseButton::Left {
            if let Some(direction) = edge_at(size, Self::edge_width(config), p) {
                // The window manager resizes it (there is no frame of its own to grab).
                if !self.synthetic
                    && let Err(e) = window.drag_resize_window(direction)
                {
                    tracing::debug!("Document PiP window resize: {e}");
                }
                return;
            }
            match self.control_at(p) {
                Some(2) => {
                    self.grabbing = true;
                    self.set_cursor(None, true);
                    if !self.synthetic
                        && let Err(e) = window.drag_window()
                    {
                        tracing::debug!("Document PiP window move: {e}");
                    }
                    return;
                }
                Some(_) => {
                    let taken = self.painter.kit.takes_pointer(p, false);
                    self.painter.kit.button(PointerButton::Primary, true, p, taken);
                    self.run_kit(out);
                    return;
                }
                None => {}
            }
        }
        self.page_press = Some(page_button);
        out.push(DocPipOutcome::Input(
            self.view,
            InputEvent::MouseButton {
                pos: p,
                button: page_button,
                pressed: true,
                click_count: 1,
                modifiers: self.modifiers,
            },
        ));
    }

    /// Runs a kit frame when one is wanted; clicks on the controls go to `out`.
    fn run_kit(&mut self, out: &mut Vec<DocPipOutcome>) {
        let Some(size) = self.output.as_ref().map(Output::logical_size) else { return };
        self.update_ink(size);
        let Some(output) = &self.output else { return };
        let view = DocView {
            size,
            shown: self.hovered,
            grip_shown: self.grip_shown(),
            side: self.side,
            grip_opacity: self.grip_opacity,
            icon_scale: self.icon_scale,
            ink: self.ink_mix,
        };
        if self.last_view != Some(view) {
            self.painter.kit.invalidate();
            self.last_view = Some(view);
        }
        let rects = self.rects(size);
        for msg in self.painter.frame(output, |ui| build(ui, view, rects)) {
            out.push(match msg {
                DocMsg::Close => DocPipOutcome::Close,
                DocMsg::BackToTab => DocPipOutcome::BackToTab,
            });
        }
    }

    fn resized(&mut self, size: PhysicalSize<u32>) {
        let Some(output) = &mut self.output else { return };
        if size.width == 0 || size.height == 0 {
            return;
        }
        output.config.width = size.width;
        output.config.height = size.height;
        output.surface.configure(&self.device, &output.config);
    }

    /// Ends the window (it closes with the value being dropped).
    pub fn hide(&mut self) {
        if let Some(output) = self.output.take() {
            output.window.set_visible(false);
            drop(output);
        }
    }

    pub fn read_back(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.painter.read_back()
    }

    /// Draws the page's newest frame and the controls over it; returns what the controls asked
    /// for.
    pub fn render(&mut self, picture: Option<(wgpu::TextureView, (u32, u32))>) -> Vec<DocPipOutcome> {
        let mut out = Vec::new();
        if self.output.is_none() {
            return out;
        }
        if picture.is_some() {
            self.picture = picture;
        }
        self.run_kit(&mut out);
        let Some(output) = &self.output else { return out };
        let size = Vec2::new(output.config.width as f32, output.config.height as f32);
        let draw =
            self.picture.as_ref().map(|(view, _)| ImageDraw::new(view, Frame::new(0.0, 0.0, size.x, size.y)));
        self.painter.present(&self.device, &self.queue, output, draw, [1.0, 1.0, 1.0, 1.0]);
        out
    }
}

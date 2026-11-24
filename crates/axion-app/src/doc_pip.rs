//! A site's own Document Picture-in-Picture window: `documentPictureInPicture.requestWindow()`,
//! which TikTok's mini player and other web apps use to float their player above everything.
//!
//! Chromium makes a popup view for it; Axion shows that view in a small always-on-top window of
//! its own (the same kind of window as the video PiP, see `pip.rs`) instead of letting it
//! become a tab. The page renders whatever it likes into it (its own controls included), so
//! pointer input goes to the view and only a thin glass layer is ours, shown while the pointer
//! is over the window: a grip to move it, close, and back to the tab that opened it. The
//! window's edge band resizes it; its size is the view's size.
//!
//! The opener's tab keeps playing while it floats: it counts as playing media, so it is never
//! frozen or discarded (`Browser::tab_infos`).

use std::time::Instant;

use crate::pip::{Button, Output, PipControl, TOP_BUTTON, circle, edge_at};
use anyhow::Result;
use axion_compositor::{Compositor, Icon, Scene};
use axion_config::Config;
use axion_engine::{InputEvent, Modifiers, MouseButton as PageButton, ViewId, ViewSize};
use axion_physics::{Animated, Spring};
use axion_ui::taffy::prelude::*;
use axion_ui::{Background, CAPSULE, GlassLevel, Theme, Ui, UiEvent, UiInput, Widget};
use glam::Vec2;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, ResizeDirection};

/// The grip that moves the window: its size and its distance from the top (logical px).
const GRIP: Vec2 = Vec2::new(56.0, 18.0);
const MARGIN: f32 = 8.0;
/// The window is never smaller than this (logical px).
const MIN_SIZE: Vec2 = Vec2::new(160.0, 100.0);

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
    compositor: Option<(Compositor, wgpu::TextureFormat)>,
    ui: Ui,
    picture: NodeId,
    controls: NodeId,
    close: Button,
    back: Button,
    grip: NodeId,
    /// The page's window (a popup view) and the tab that opened it.
    pub view: ViewId,
    pub opener: ViewId,
    /// The window's first size (logical px).
    initial: Vec2,
    hovered: bool,
    pointer: Option<Vec2>,
    controls_opacity: Animated<f32>,
    modifiers: Modifiers,
    /// The pointer press that went to the page (its release goes there too).
    page_press: Option<PageButton>,
    /// The pointer was last on a control or the edge, not on the page.
    off_page: bool,
    laid_out: Option<(Vec2, f32)>,
    side: f32,
    last_frame: Instant,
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
        let mut ui = Ui::new(Theme::new(config, true), 1.0);
        let root = ui.root();
        let picture = ui.add(
            root,
            Widget::image(),
            Style {
                position: Position::Absolute,
                size: Size { width: percent(1.0), height: percent(1.0) },
                ..Default::default()
            },
        );
        let controls = ui.add(
            root,
            Widget::container(),
            Style {
                position: Position::Absolute,
                size: Size { width: percent(1.0), height: percent(1.0) },
                ..Default::default()
            },
        );
        let close = circle(&mut ui, controls, PipControl::Close, Icon::Close, None);
        let back = circle(&mut ui, controls, PipControl::BackToTab, Icon::PictureInPicture, None);
        let grip = ui.add(
            controls,
            Widget::container()
                .with_radius(CAPSULE)
                .with_background(Background::Glass(GlassLevel::Thick))
                .with_glass_density(crate::player::CONTROL_DENSITY),
            Style { position: Position::Absolute, ..Default::default() },
        );
        ui.set_visible(controls, false);
        Self {
            output: None,
            device: device.clone(),
            queue: queue.clone(),
            compositor: None,
            ui,
            picture,
            controls,
            close,
            back,
            grip,
            view,
            opener,
            initial,
            hovered: false,
            pointer: None,
            controls_opacity: Animated::new(0.0, Spring::SNAPPY),
            modifiers: Modifiers::default(),
            page_press: None,
            off_page: false,
            laid_out: None,
            side: TOP_BUTTON,
            last_frame: Instant::now(),
            synthetic: false,
        }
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
        let format = output.config.format;
        if self.compositor.as_ref().is_none_or(|(_, f)| *f != format) {
            let compositor = Compositor::new(&self.device, &self.queue, format, &mut self.ui.fonts());
            self.compositor = Some((compositor, format));
        }
        self.ui.set_viewport(output.logical_size(), output.scale());
        self.side = (TOP_BUTTON * config.media.pip_control_scale).max(config.media.pip_min_target);
        self.last_frame = Instant::now();
        self.output = Some(output);
        Ok(())
    }

    /// The view's size for the window as it is (logical px, scale), once it is open.
    pub fn view_size(&self) -> Option<ViewSize> {
        let output = self.output.as_ref()?;
        Some(ViewSize { logical: output.logical_size().max(Vec2::ONE), scale: output.scale() })
    }

    pub fn set_theme(&mut self, config: &Config) {
        self.ui.set_theme(Theme::new(config, true));
    }

    fn rects(&self, size: Vec2) -> [(Vec2, Vec2); 3] {
        let s = Vec2::splat(self.side);
        [
            (Vec2::splat(MARGIN), s),
            (Vec2::new(size.x - MARGIN - self.side, MARGIN), s),
            (Vec2::new((size.x - GRIP.x) / 2.0, MARGIN), GRIP),
        ]
    }

    fn controls_shown(&self) -> bool {
        self.controls_opacity.value > 0.3
    }

    /// 0 close, 1 back to tab, 2 grip: what is under `p` (only while the controls show).
    fn control_at(&self, p: Vec2) -> Option<usize> {
        let size = self.output.as_ref()?.logical_size();
        if !self.controls_shown() {
            return None;
        }
        self.rects(size).iter().position(|(o, s)| p.cmpge(*o).all() && p.cmplt(*o + *s).all())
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
            WindowEvent::Focused(false) => {
                self.ui.end_interaction();
            }
            WindowEvent::CursorLeft { .. } => {
                self.hovered = false;
                self.pointer = None;
                self.ui.handle(UiInput::PointerLeave);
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
                let (_, events) = self.ui.handle(UiInput::PointerMove(p));
                self.collect(events, &mut out);
                let size = self.output.as_ref().map_or(Vec2::ZERO, Output::logical_size);
                let edge = edge_at(size, Self::edge_width(config), p);
                let on_control = self.control_at(p).is_some();
                self.set_cursor(edge, on_control);
                let off_page = edge.is_some() || on_control;
                if off_page && !self.off_page && self.page_press.is_none() {
                    // Left the page for the glass: the page's hover ends.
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

    fn set_cursor(&self, edge: Option<ResizeDirection>, on_control: bool) {
        let Some(output) = &self.output else { return };
        let cursor = match edge {
            Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast) => CursorIcon::NwseResize,
            Some(ResizeDirection::NorthEast | ResizeDirection::SouthWest) => CursorIcon::NeswResize,
            Some(ResizeDirection::West | ResizeDirection::East) => CursorIcon::EwResize,
            Some(ResizeDirection::North | ResizeDirection::South) => CursorIcon::NsResize,
            None if on_control => CursorIcon::Default,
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
            let (_, events) = self.ui.handle(UiInput::PointerUp);
            self.collect(events, out);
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
                    if !self.synthetic
                        && let Err(e) = window.drag_window()
                    {
                        tracing::debug!("Document PiP window move: {e}");
                    }
                    return;
                }
                Some(_) => {
                    let (_, events) = self.ui.handle(UiInput::PointerDown);
                    self.collect(events, out);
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

    /// Clicks on the glass controls.
    fn collect(&mut self, events: Vec<UiEvent>, out: &mut Vec<DocPipOutcome>) {
        for event in events {
            if let UiEvent::Clicked { action, .. } = event {
                match PipControl::from_id(action) {
                    Some(PipControl::Close) => out.push(DocPipOutcome::Close),
                    Some(PipControl::BackToTab) => out.push(DocPipOutcome::BackToTab),
                    _ => {}
                }
            }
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
        let scale = output.scale();
        self.ui.set_viewport(Vec2::new(size.width as f32, size.height as f32) / scale, scale);
        self.laid_out = None;
    }

    /// Ends the window (it closes with the value being dropped).
    pub fn hide(&mut self) {
        if let Some(output) = self.output.take() {
            output.window.set_visible(false);
            drop(output);
        }
    }

    pub fn read_back(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.compositor.as_ref()?.0.read_back()
    }

    fn apply_layout(&mut self) {
        let Some(output) = &self.output else { return };
        let size = output.logical_size();
        if self.laid_out == Some((size, self.side)) {
            return;
        }
        self.laid_out = Some((size, self.side));
        let rects = self.rects(size);
        let nodes = [self.close.node, self.back.node, self.grip];
        for (node, (origin, extent)) in nodes.into_iter().zip(rects) {
            let mut style = self.ui.style(node);
            style.position = Position::Absolute;
            style.inset =
                Rect { left: length(origin.x), top: length(origin.y), right: auto(), bottom: auto() };
            style.size = Size { width: length(extent.x), height: length(extent.y) };
            self.ui.set_style(node, style);
        }
        for button in [&self.close, &self.back] {
            self.ui.set_icon_size(button.glyph, self.side * crate::pip::ICON_RATIO);
        }
    }

    /// Draws the page's newest frame and the glass over it.
    pub fn render(&mut self, picture: Option<(wgpu::TextureView, (u32, u32))>, config: &Config) {
        if self.output.is_none() {
            return;
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        if picture.is_some() {
            self.ui.set_image(self.picture, picture);
        }
        self.controls_opacity.target = if self.hovered { 1.0 } else { 0.0 };
        if config.glass.reduce_motion {
            self.controls_opacity.snap(self.controls_opacity.target);
        } else {
            self.controls_opacity.step(dt);
        }
        self.ui.set_opacity(self.controls, self.controls_opacity.value.clamp(0.0, 1.0));
        self.ui.set_visible(self.controls, self.controls_opacity.value > 0.01);
        self.apply_layout();
        self.ui.animate(dt);
        self.ui.layout();
        let Some(output) = self.output.as_ref() else { return };
        let Some((compositor, _)) = &mut self.compositor else { return };
        let frame = match output.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                frame
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                output.surface.configure(&self.device, &output.config);
                return;
            }
            _ => return,
        };
        let target = frame.texture.create_view(&Default::default());
        let mut layers = Vec::new();
        self.ui.paint(&mut layers);
        let scene = Scene { clear: [1.0, 1.0, 1.0, 1.0], layers };
        let size = (output.config.width, output.config.height);
        compositor.render(&scene, &mut self.ui.fonts(), &target, size);
        drop(scene);
        self.queue.present(frame);
    }
}

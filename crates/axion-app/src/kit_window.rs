//! A window of its own drawn by the kit alone (the Passwords window): a second winit window
//! of the browser's process with its own `Ui`, text engine and [`KitCompositor`], presenting
//! to its own surface. It builds only when something changed and costs nothing while idle.
//!
//! This is the plumbing (surface, input, our own frame, pacing); the screen on top of it is
//! the owner's: it asks [`KitWindow::begin`] whether to build, builds with [`KitWindow::ui`]
//! and then calls [`KitWindow::finish`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{Config, Modifiers, Scheme, WindowDecorations};
use axion_kit::{CursorShape, FrameInfo, InputEvent, KitTheme, PointerButton, SharedText, TextEngine, Ui};
use glam::Vec2;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, ResizeDirection, Window, WindowId};

/// What the window is: its title, desktop app id and sizes (logical px).
pub struct WindowSpec<'a> {
    pub title: &'a str,
    /// The Wayland app id's instance part ("axion-passwords").
    pub instance: &'a str,
    pub size: (f32, f32),
    pub min_size: (f32, f32),
    /// The band at the top where free space moves the window (our own frame).
    pub toolbar_height: f32,
}

/// The open window: its surface and the kit that draws it.
pub struct KitWindow<M> {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    ui: Ui<M>,
    text: SharedText,
    compositor: KitCompositor,
    epoch: Instant,
    modifiers: Modifiers,
    /// The pointer (pt), while it is over the window.
    pointer: Option<Vec2>,
    /// Build even if the kit does not ask (the owner's data, the theme).
    forced: bool,
    /// Present the frame again (the surface lost its content: a resize, an expose).
    stale: bool,
    last_frame: Option<Instant>,
    ime_allowed: bool,
    /// Our own frame: window buttons in the content, the toolbar band moves the window.
    custom_frame: bool,
    toolbar_height: f32,
    /// The close button of the desktop's frame (or Alt+F4) was used.
    close_requested: bool,
}

impl<M> KitWindow<M> {
    /// Makes the window, centred over `parent`; `quiet` (test runs): it neither takes the
    /// focus nor shows up on the desktop (it still draws, for captures).
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        event_loop: &ActiveEventLoop,
        gpu: (&wgpu::Instance, &wgpu::Adapter, &wgpu::Device, &wgpu::Queue),
        config: &Config,
        dark: bool,
        parent: &Window,
        quiet: bool,
        spec: &WindowSpec<'_>,
    ) -> Result<Self> {
        let (instance, adapter, device, queue) = gpu;
        let custom_frame = config.window.decorations != WindowDecorations::System;
        let attributes = Window::default_attributes()
            .with_title(spec.title)
            .with_window_icon(crate::app_icon::window_icon(crate::app_icon::Variant::Light))
            .with_decorations(!custom_frame)
            .with_resizable(true)
            .with_min_inner_size(LogicalSize::new(spec.min_size.0, spec.min_size.1))
            .with_inner_size(LogicalSize::new(spec.size.0, spec.size.1))
            .with_active(!quiet);
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland as _;
            attributes.with_name("axion", spec.instance)
        };
        let window = Arc::new(event_loop.create_window(attributes).context("opening a window")?);
        // Centred over the browser window (X11; Wayland places windows itself).
        if let Ok(at) = parent.outer_position() {
            let outer = parent.outer_size();
            let own = window.outer_size();
            let x = at.x + (outer.width as i32 - own.width as i32) / 2;
            let y = at.y + (outer.height as i32 - own.height as i32) / 2;
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
        if quiet {
            window.set_minimized(true);
        }
        let surface = instance.create_surface(window.clone()).context("window surface")?;
        let caps = surface.get_capabilities(adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .context("the GPU cannot draw into the window")?;
        let alpha_mode = if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto)
        };
        // Never wait for vsync here: the browser window does, and both draw on one thread.
        let present_mode = [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
            .into_iter()
            .find(|m| caps.present_modes.contains(m))
            .unwrap_or(wgpu::PresentMode::Fifo);
        let inner = window.inner_size();
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: inner.width.max(1),
            height: inner.height.max(1),
            present_mode,
            desired_maximum_frame_latency: 1,
            alpha_mode,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(device, &surface_config);
        let theme = KitTheme::from_config(config, scheme(dark));
        let text = SharedText::new(TextEngine::new());
        text.borrow_mut().set_theme(&theme);
        let mut ui = Ui::new(theme);
        ui.set_text_measure(Box::new(text.clone()));
        ui.set_strict(cfg!(debug_assertions));
        Ok(Self {
            window,
            surface,
            surface_config,
            device: device.clone(),
            queue: queue.clone(),
            ui,
            text,
            compositor: KitCompositor::new(device, queue),
            epoch: Instant::now(),
            modifiers: Modifiers::default(),
            pointer: None,
            forced: true,
            stale: true,
            last_frame: None,
            ime_allowed: false,
            custom_frame,
            toolbar_height: spec.toolbar_height,
            close_requested: false,
        })
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn ui(&mut self) -> &mut Ui<M> {
        &mut self.ui
    }

    /// Whether we draw the window buttons (no desktop frame).
    pub fn custom_frame(&self) -> bool {
        self.custom_frame
    }

    pub fn focus(&self) {
        self.window.focus_window();
    }

    pub fn minimize(&self) {
        self.window.set_minimized(true);
    }

    pub fn toggle_maximized(&self) {
        self.window.set_maximized(!self.window.is_maximized());
    }

    /// Builds at the next chance.
    pub fn invalidate(&mut self) {
        self.forced = true;
    }

    /// The desktop asked the window to close (its frame's button, Alt+F4); reading resets it.
    pub fn take_close_request(&mut self) -> bool {
        std::mem::take(&mut self.close_requested)
    }

    /// Light or dark changed, or the config's theme tokens.
    pub fn set_theme(&mut self, config: &Config, dark: bool) {
        let theme = KitTheme::from_config(config, scheme(dark));
        self.text.borrow_mut().set_theme(&theme);
        self.ui.set_theme(theme);
        self.forced = true;
    }

    /// An image the screen paints by `id` (`PaintOp::Image`).
    pub fn set_image(&mut self, id: u64, view: wgpu::TextureView, srgb_view: bool) {
        self.compositor.set_image(id, view, srgb_view);
        self.forced = true;
    }

    /// A winit event of the window.
    pub fn window_event(&mut self, event: WindowEvent, config: &Config) {
        let scale = self.window.scale_factor() as f32;
        match event {
            WindowEvent::CloseRequested => self.close_requested = true,
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.surface_config.width = size.width;
                    self.surface_config.height = size.height;
                    self.surface.configure(&self.device, &self.surface_config);
                    self.stale = true;
                }
            }
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::RedrawRequested => self.stale = true,
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = crate::input::modifiers(m.state());
                self.ui.push_input(InputEvent::Modifiers(self.modifiers));
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = Vec2::new(position.x as f32, position.y as f32) / scale;
                self.pointer = Some(p);
                self.ui.push_input(InputEvent::PointerMoved([p.x, p.y]));
                if self.custom_frame
                    && let Some(direction) = self.edge(p, config)
                {
                    self.window.set_cursor(CursorIcon::from(direction));
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = None;
                self.ui.push_input(InputEvent::PointerLeft);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = crate::kit_host::pointer_button(button) else { return };
                let pressed = state == ElementState::Pressed;
                if pressed
                    && button == PointerButton::Primary
                    && self.custom_frame
                    && let Some(p) = self.pointer
                {
                    // Our own frame: the edges resize, free toolbar space moves the window.
                    if let Some(direction) = self.edge(p, config) {
                        let _ = self.window.drag_resize_window(direction);
                        return;
                    }
                    if p.y < self.toolbar_height && self.ui.hit_test([p.x, p.y]).is_none() {
                        let _ = self.window.drag_window();
                        return;
                    }
                }
                self.ui.push_input(InputEvent::PointerButton { button, pressed });
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => Vec2::new(x, y) * crate::browser::LINE_SCROLL,
                    MouseScrollDelta::PixelDelta(p) => Vec2::new(p.x as f32, p.y as f32) / scale,
                };
                // The kit's content moves up for a positive y; a wheel turned down sends negative.
                self.ui.push_input(InputEvent::Scroll([-delta.x, -delta.y]));
                if phase == winit::event::TouchPhase::Ended {
                    self.ui.push_input(InputEvent::ScrollEnd);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(chord) = crate::input::chord(&event, self.modifiers) {
                    let pressed = event.state.is_pressed();
                    self.ui.push_input(InputEvent::Key { chord, pressed });
                    let typing = !self.modifiers.ctrl && !self.modifiers.logo;
                    if pressed
                        && typing
                        && let Some(text) = event.text.as_deref().filter(|t| !t.chars().all(char::is_control))
                    {
                        self.ui.push_input(InputEvent::Text(text.to_owned()));
                    }
                }
            }
            WindowEvent::Ime(ime) => {
                use winit::event::Ime;
                match ime {
                    Ime::Preedit(text, cursor) => self.ui.push_input(InputEvent::Preedit { text, cursor }),
                    Ime::Commit(text) => {
                        self.ui.push_input(InputEvent::Preedit { text: String::new(), cursor: None });
                        self.ui.push_input(InputEvent::Text(text));
                    }
                    Ime::Disabled => {
                        self.ui.push_input(InputEvent::Preedit { text: String::new(), cursor: None })
                    }
                    Ime::Enabled => {}
                }
            }
            WindowEvent::Focused(active) => self.ui.push_input(InputEvent::WindowFocused(active)),
            _ => {}
        }
    }

    /// When the window wants to build next (`dirty`: the owner's data changed).
    pub fn wake_at(&self, dirty: bool) -> Option<Instant> {
        let time = self.epoch.elapsed().as_secs_f32();
        if self.ui.wants_frame(time) || self.forced || dirty {
            return Some(self.last_frame.map_or_else(Instant::now, |t| t + frame_interval(&self.window)));
        }
        let at = self.ui.next_wake()?;
        Some(self.epoch + Duration::from_secs_f32(at.max(0.0)))
    }

    /// Whether to build now (`dirty`: the owner's data changed): the frame's info, or `None`
    /// (nothing changed, or too soon after the last frame; [`KitWindow::wake_at`] says when).
    pub fn begin(&mut self, dirty: bool) -> Option<FrameInfo> {
        let now = Instant::now();
        let time = self.epoch.elapsed().as_secs_f32();
        let size = self.window.inner_size();
        let scale = self.window.scale_factor() as f32;
        let viewport = [size.width as f32 / scale, size.height as f32 / scale];
        let resized = self.ui.frame_info().viewport != viewport || self.ui.frame_info().scale != scale;
        let wanted = resized || self.forced || dirty || self.ui.wants_frame(time);
        if !wanted || (self.last_frame.is_some_and(|t| now < t + frame_interval(&self.window)) && !resized) {
            return None;
        }
        self.forced = false;
        self.last_frame = Some(now);
        Some(FrameInfo { viewport, scale, time })
    }

    /// After a build: the cursor, the input method's place, and the frame drawn and presented.
    pub fn finish(&mut self) {
        self.sync_cursor_and_ime();
        let list = self.ui.draw_list();
        let params = glass_params(self.ui.theme(), list.scale);
        let frame = KitFrame { list, pages: &[], pages_changed: false, glass: Some(&params) };
        let drew = self.compositor.render(frame, &mut self.text.borrow_mut()).is_some();
        if drew || self.stale {
            self.present();
        }
    }

    /// Presents the last frame again when the surface lost it (and nothing was built).
    pub fn refresh_if_stale(&mut self) {
        if self.stale {
            self.present();
        }
    }

    /// The window's last frame as sRGB RGBA8 (captures).
    pub fn read_back(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.compositor.read_back()
    }

    /// The resize edge under `p` (pt) of a window with our own frame.
    fn edge(&self, p: Vec2, config: &Config) -> Option<ResizeDirection> {
        if self.window.is_maximized() {
            return None;
        }
        let size = self.window.inner_size();
        let scale = self.window.scale_factor() as f32;
        let (w, h) = (size.width as f32 / scale, size.height as f32 / scale);
        let b = config.window.resize_border_px;
        let (left, right, top, bottom) = (p.x < b, p.x > w - b, p.y < b, p.y > h - b);
        Some(match (left, right, top, bottom) {
            (true, _, true, _) => ResizeDirection::NorthWest,
            (_, true, true, _) => ResizeDirection::NorthEast,
            (true, _, _, true) => ResizeDirection::SouthWest,
            (_, true, _, true) => ResizeDirection::SouthEast,
            (true, ..) => ResizeDirection::West,
            (_, true, ..) => ResizeDirection::East,
            (_, _, true, _) => ResizeDirection::North,
            (_, _, _, true) => ResizeDirection::South,
            _ => return None,
        })
    }

    fn sync_cursor_and_ime(&mut self) {
        let cursor = match self.ui.cursor() {
            CursorShape::Default => CursorIcon::Default,
            CursorShape::Pointer => CursorIcon::Pointer,
            CursorShape::Text => CursorIcon::Text,
            CursorShape::Grab => CursorIcon::Grab,
            CursorShape::Grabbing => CursorIcon::Grabbing,
            CursorShape::ResizeColumn => CursorIcon::ColResize,
            CursorShape::ResizeRow => CursorIcon::RowResize,
        };
        self.window.set_cursor(cursor);
        let area = self.ui.ime_area();
        if area.is_some() != self.ime_allowed {
            self.ime_allowed = area.is_some();
            self.window.set_ime_allowed(self.ime_allowed);
        }
        if let Some(area) = area {
            self.window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(area.x, area.y),
                LogicalSize::new(area.w, area.h),
            );
        }
    }

    fn present(&mut self) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                frame
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.surface_config);
                self.stale = true;
                return;
            }
            _ => return,
        };
        // The compositor's frame has the window's size only when the list was laid out for it.
        let target = self.compositor.target().map(|t| (t.width(), t.height()));
        if target != Some((self.surface_config.width, self.surface_config.height)) {
            self.stale = true;
            return;
        }
        let output = frame.texture.create_view(&Default::default());
        self.compositor.present(&output, self.surface_config.format);
        self.queue.present(frame);
        self.stale = false;
    }
}

fn scheme(dark: bool) -> Scheme {
    if dark { Scheme::Dark } else { Scheme::Light }
}

/// One display refresh of the window's monitor.
fn frame_interval(window: &Window) -> Duration {
    let millihertz = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).unwrap_or(60_000);
    Duration::from_secs_f64(1000.0 / f64::from(millihertz.max(1)))
}

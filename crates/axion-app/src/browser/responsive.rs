//! Responsive Design Mode in the browser (see `crate::responsive` for the device table, the
//! layout and the protocol commands): per tab settings, the page rectangle and view size it
//! makes, the emulation sent to the page, and the device frame drawn under the page. Its
//! toolbar is the kit's (`screens/responsive.rs`).

use axion_compositor::{Content, Layer, Quad, Rect};
use axion_engine::{Engine, ViewId, ViewSize};
use axion_kit::TextRole;

use super::Browser;
use crate::responsive::{self, Metrics, Placement, Responsive};

/// The width and height fields' text while they are edited (the tab they belong to).
#[derive(Clone, Debug, Default)]
pub(crate) struct Edits {
    pub view: Option<ViewId>,
    pub width: String,
    pub height: String,
    pub agent: String,
}

impl Browser {
    /// The tab's Responsive Design Mode settings, while the mode is on for it.
    pub(crate) fn responsive_of(&self, view: ViewId) -> Option<&Responsive> {
        self.responsive.get(&view)
    }

    fn responsive_metrics(&self) -> Metrics {
        let label = self.kit.ui_ref().theme().text_style(TextRole::Footnote).leading;
        Metrics::from_config(&self.config.layout, label)
    }

    /// Where the mode puts things for `view` in the page card `card` (`None`: the mode is off).
    pub(crate) fn responsive_placement_in(&self, view: ViewId, card: Rect) -> Option<Placement> {
        let r = self.responsive.get(&view)?;
        // F11 and page fullscreen: no toolbar, the device in the whole window.
        let bar = !self.chrome.is_fullscreen();
        let frame = self.config.devtools.responsive_mode_show_frame;
        Some(responsive::place(card, bar, r, &self.responsive_metrics(), frame))
    }

    /// The placement for the shown page, now.
    pub(crate) fn responsive_placement(&self) -> Option<Placement> {
        let view = self.display_view()?;
        self.responsive_placement_in(view, self.chrome.page_rect(&self.config, self.logical_size()))
    }

    /// The size `view` is given: the device's screen while the mode is on for it, else the
    /// page area's.
    pub(crate) fn view_size_for(&self, view: ViewId) -> ViewSize {
        let size = self.view_size();
        let card = self.chrome.final_page_rect(&self.config, self.logical_size());
        match self.responsive_placement_in(view, card) {
            Some(p) => ViewSize { logical: p.screen.size, scale: size.scale },
            None => size,
        }
    }

    /// Turns the mode on or off for the shown tab.
    pub(crate) fn toggle_responsive_mode(&mut self) {
        if !self.config.devtools.enabled {
            return;
        }
        let Some(view) = self.active_view() else { return };
        if self.responsive.contains_key(&view) {
            self.close_responsive(view);
        } else {
            let index = responsive::device_index(&self.config.devtools.responsive_mode_default_preset);
            self.open_responsive(view, Responsive::new(index, true));
        }
    }

    /// Turns the mode on for `view` with `settings`.
    pub(crate) fn open_responsive(&mut self, view: ViewId, settings: Responsive) {
        tracing::info!(?view, preset = ?settings.device().map(|d| d.id), "responsive design mode on");
        self.responsive.insert(view, settings);
        self.responsive_edits = Edits::default();
        self.responsive_changed(view);
    }

    /// Turns the mode off for `view`: the page gets the page area and loses every override.
    pub(crate) fn close_responsive(&mut self, view: ViewId) {
        if self.responsive.remove(&view).is_none() {
            return;
        }
        tracing::info!(?view, "responsive design mode off");
        for (method, params) in responsive::clear_commands() {
            self.engine.devtools_call(view, method, &params);
        }
        self.responsive_edits = Edits::default();
        self.responsive_resize(view);
    }

    /// The tab's view closed: its settings go with it.
    pub(crate) fn responsive_view_closed(&mut self, view: ViewId) {
        self.responsive.remove(&view);
    }

    /// Settings of `view` changed: the view takes the device's size and the page is told.
    pub(crate) fn responsive_changed(&mut self, view: ViewId) {
        self.responsive_resize(view);
        self.responsive_emulate(view);
    }

    /// Sends the emulation for `view` again (after a navigation: a new renderer process forgets
    /// some of it, the CPU throttling).
    pub(crate) fn responsive_navigated(&mut self, view: ViewId) {
        if self.responsive.contains_key(&view) {
            self.responsive_emulate(view);
        }
    }

    fn responsive_emulate(&mut self, view: ViewId) {
        let card = self.chrome.final_page_rect(&self.config, self.logical_size());
        let (Some(r), Some(p)) = (self.responsive.get(&view), self.responsive_placement_in(view, card))
        else {
            return;
        };
        let agent = axion_engine::fetch::browser_user_agent();
        let commands = r.commands(p.scale, &agent);
        if Some(view) == self.display_view() {
            self.responsive_scale_sent = Some(p.scale);
        }
        tracing::debug!(?view, scale = p.scale, size = ?r.size(), "responsive design mode: emulating");
        for (method, params) in commands {
            if self.engine.devtools_call(view, method, &params) == 0 {
                tracing::debug!(method, "responsive design mode: the command was not sent");
            }
        }
    }

    fn responsive_resize(&mut self, view: ViewId) {
        let size = self.view_size_for(view);
        if Some(view) == self.display_view() {
            self.update_layout();
        } else {
            self.engine.resize(view, size);
        }
        self.kit.invalidate();
    }

    /// The window or chrome changed size: the device's scale may have changed with it.
    pub(crate) fn responsive_layout_changed(&mut self) {
        let Some(view) = self.display_view().filter(|v| self.responsive.contains_key(v)) else { return };
        let card = self.chrome.final_page_rect(&self.config, self.logical_size());
        let scale = self.responsive_placement_in(view, card).map(|p| p.scale);
        if scale != self.responsive_scale_sent {
            self.responsive_emulate(view);
        }
    }

    /// Changes the settings of the shown tab's mode with `f`, then applies them.
    pub(crate) fn responsive_edit(&mut self, f: impl FnOnce(&mut Responsive)) {
        let Some(view) = self.active_view() else { return };
        let Some(r) = self.responsive.get_mut(&view) else { return };
        let before = r.clone();
        f(r);
        if *r == before {
            return;
        }
        let preset = r.device().filter(|_| r.preset != before.preset).map(|d| d.id);
        self.responsive_edits = Edits::default();
        if let Some(id) = preset
            && self.config.devtools.responsive_mode_remember
            && self.config.devtools.responsive_mode_default_preset != id
        {
            id.clone_into(&mut self.config.devtools.responsive_mode_default_preset);
            self.config_dirty_since.get_or_insert_with(std::time::Instant::now);
        }
        self.responsive_changed(view);
    }

    /// The device frame under the shown page (`s`: the window's scale): pushed before the
    /// page's layers. Returns the page's corner radius inside the frame (physical px).
    pub(crate) fn responsive_frame_layers(&self, layers: &mut Vec<Layer<'_>>, s: f32) -> Option<f32> {
        let p = self.responsive_placement()?;
        let Some(bezel) = p.bezel else { return Some(0.0) };
        let rect = Rect { origin: bezel.rect.origin * s, size: bezel.rect.size * s };
        let color = self.config.devtools.responsive_mode_frame_color.to_f32();
        let shadow = self.config.layout.responsive_bezel * s;
        // A hairline ring around the frame, so a dark frame still reads on a dark ground.
        let ring = self.ui.theme().color(axion_ui::Paint::Hairline);
        let ring_rect = rect.inset(-s);
        layers.push(Layer::Content(Content {
            quads: vec![
                Quad::card_shadow(rect, bezel.radius * s, 0.0, shadow, [0.0, 0.0, 0.0, 0.25]),
                Quad::fill(ring_rect, (bezel.radius + 1.0) * s, ring),
                Quad::fill(rect, bezel.radius * s, color),
            ],
            ..Default::default()
        }));
        Some(bezel.screen_radius * s)
    }

    /// Test aid (`--open=responsive` or `--open=responsive:preset=pixel-8,scale=50,touch=off`;
    /// steps joined with `+`): turns the mode on for the shown tab with those settings.
    pub(crate) fn responsive_open_aid(&mut self, spec: &str) {
        let Some(view) = self.active_view() else { return };
        let mut r = Responsive::new(
            responsive::device_index(&self.config.devtools.responsive_mode_default_preset),
            true,
        );
        for part in spec.split('+').filter(|p| !p.is_empty()) {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            match key {
                "preset" => r.set_device(responsive::device_index(value)),
                "rotate" => r.rotate(),
                "scale" => {
                    r.scale = value.parse().map_or(responsive::Scale::Fit, responsive::Scale::Percent);
                }
                "dpr" => r.dpr = value.parse().unwrap_or(r.dpr),
                "touch" => r.touch = value != "off",
                "frame" => r.frame = value != "off",
                "size" => {
                    if let Some((w, h)) = value.split_once('x')
                        && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
                    {
                        r.set_size(w, h);
                    }
                }
                "cpu" => r.cpu_rate = value.parse().unwrap_or(1),
                "network" => {
                    r.network = match value {
                        "offline" => responsive::Network::Offline,
                        "3g" => responsive::Network::ThreeG,
                        "slow4g" => responsive::Network::Slow4G,
                        "fast4g" => responsive::Network::Fast4G,
                        _ => responsive::Network::Online,
                    };
                }
                "agent" => {
                    r.agent = match value {
                        "desktop" => responsive::AgentChoice::Desktop,
                        _ => responsive::AgentChoice::Device,
                    };
                }
                "off" => {
                    self.close_responsive(view);
                    return;
                }
                other => tracing::warn!(other, "responsive aid: unknown setting"),
            }
        }
        self.open_responsive(view, r);
        tracing::info!(page = ?self.page_rect(), "responsive aid: page rectangle");
    }
}

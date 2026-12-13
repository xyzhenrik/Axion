//! The ink of the controls over a Picture in Picture window. There is no glass over a picture:
//! the controls are plain icons, white on a dark picture and dark on a light one. The picture
//! behind each control is measured now and then (a coarse grid of its colours, read back
//! without blocking), each control's ink flips with hysteresis so it does not flicker where the
//! picture hovers around the threshold, and fades between the two. Tokens: `media.pip_ink_*`.

use std::time::{Duration, Instant};

use axion_compositor::Rect as Frame;
use axion_config::Config;
use axion_kit::{Align, Icon, Ink, Justify, NodeId, PaintOp, TextRole, Transition, Ui as KitUi, Weight};
use glam::Vec2;

use crate::pip::Painter;

/// The luminance grid measured over the picture (columns x rows).
const GRID: (u32, u32) = (32, 18);

/// Relative luminance (0-1) of an sRGB colour, computed on the encoded values (a measure of how
/// light the picture looks, which is what the ink must contrast with).
pub(crate) fn luminance(c: [u8; 3]) -> f32 {
    (0.2126 * f32::from(c[0]) + 0.7152 * f32::from(c[1]) + 0.0722 * f32::from(c[2])) / 255.0
}

/// The ink colour for a mix of 0 (dark ink, for light content) to 1 (white ink, for dark).
pub(crate) fn ink_color(mix: f32, alpha: f32) -> Ink {
    let v = 0.08 + 0.92 * mix.clamp(0.0, 1.0);
    Ink::Rgba([v, v, v, alpha])
}

/// A faint dark shadow behind light ink (and the reverse) while the picture is mid-grey, where
/// neither ink contrasts well: 0 (none) to 1.
pub(crate) fn low_contrast(luminance: f32, threshold: f32, band: f32) -> f32 {
    (1.0 - (luminance - threshold).abs() / band.max(1e-3)).clamp(0.0, 1.0)
}

/// One plain control over a picture: an icon (and `badge` text over it) in the ink of `mix`,
/// with a faint soft shadow where `shadow` (0-1) says neither ink contrasts. No glass, no
/// backing. It takes clicks (`msg`) when it has one.
pub(crate) struct Plain<'a, M> {
    pub key: &'a str,
    pub rect: Frame,
    pub icon: Icon,
    pub weight: Weight,
    /// The glyph's size (pt).
    pub glyph: f32,
    pub mix: f32,
    pub shadow: f32,
    pub badge: Option<&'a str>,
    pub tip: &'a str,
    pub msg: Option<M>,
}

impl<M: Clone> Plain<'_, M> {
    pub(crate) fn build(self, ui: &mut KitUi<M>, shadow_opacity: f32) -> NodeId {
        let ink = ink_color(self.mix, 1.0);
        let r = self.rect;
        let badge = self.badge;
        let role = if r.size.x >= 44.0 {
            TextRole::Footnote
        } else if r.size.x >= 32.0 {
            TextRole::Caption1
        } else {
            TextRole::Caption2
        };
        let b = ui
            .row(self.key, |ui| {
                if let Some(text) = badge {
                    ui.label(text).text_role(role).emphasized().ink(ink);
                }
            })
            .at([r.origin.x, r.origin.y])
            .width(r.size.x)
            .height(r.size.y)
            .align(Align::Center)
            .justify(Justify::Center)
            .circle()
            .transition(Transition::Fade);
        let b = if self.tip.is_empty() { b } else { b.tooltip(self.tip) };
        let b = match self.msg {
            Some(msg) => b.on_click(msg),
            None => b,
        };
        let node = b.node();
        drop(b);
        if self.shadow > 0.02 {
            // Light ink gets a dark shadow, dark ink a light one.
            let tone = if self.mix > 0.5 { 0.0 } else { 1.0 };
            let color = Ink::Rgba([tone, tone, tone, shadow_opacity * self.shadow]);
            ui.paint(node, PaintOp::Shadow { offset_y: 0.0, blur: r.size.x * 0.35, color });
        }
        ui.paint(node, PaintOp::Icon { icon: self.icon, weight: self.weight, size: self.glyph, color: ink });
        node
    }
}

/// What decides light or dark ink, and what became of it, for `N` controls.
pub(crate) struct ContentInk<const N: usize> {
    threshold: f32,
    hysteresis: f32,
    interval: Duration,
    fade: f32,
    /// Opacity of the shadow at its strongest (`media.pip_ink_shadow_opacity`).
    pub(crate) shadow_opacity: f32,
    /// Each control draws light ink.
    light: [bool; N],
    /// 1 light ink, 0 dark, between while fading.
    mix: [f32; N],
    /// The mean luminance behind each control, once measured.
    behind: [Option<f32>; N],
    last_probe: Option<Instant>,
    last_tick: Option<Instant>,
}

impl<const N: usize> ContentInk<N> {
    pub(crate) fn new(config: &Config) -> Self {
        let m = &config.media;
        Self {
            threshold: m.pip_ink_threshold.clamp(0.0, 1.0),
            hysteresis: m.pip_ink_hysteresis.clamp(0.0, 0.5),
            interval: Duration::from_secs_f32(m.pip_ink_probe_ms.max(16.0) / 1000.0),
            fade: m.pip_ink_fade_seconds.max(0.0),
            shadow_opacity: m.pip_ink_shadow_opacity.clamp(0.0, 1.0),
            light: [true; N],
            mix: [1.0; N],
            behind: [None; N],
            last_probe: None,
            last_tick: None,
        }
    }

    /// The ink mix of each control (see [`ink_color`]).
    pub(crate) fn mix(&self) -> [f32; N] {
        self.mix
    }

    /// How much each control needs a shadow (0-1), for a picture of mid luminance behind it.
    pub(crate) fn shadow(&self) -> [f32; N] {
        self.behind.map(|l| l.map_or(0.0, |l| low_contrast(l, self.threshold, self.hysteresis * 2.0)))
    }

    /// Flips the ink of a control whose picture measures `luminance`: to dark above the
    /// threshold plus the hysteresis, back to light below the threshold minus it.
    fn decide(&mut self, i: usize, luminance: f32) {
        if self.light[i] && luminance > self.threshold + self.hysteresis {
            self.light[i] = false;
        } else if !self.light[i] && luminance < self.threshold - self.hysteresis {
            self.light[i] = true;
        }
        self.behind[i] = Some(luminance);
    }

    /// Moves each mix towards its ink by `dt` seconds; whether any is still moving.
    fn fade_by(&mut self, dt: f32) -> bool {
        let step = if self.fade > 0.0 { dt / self.fade } else { 1.0 };
        let mut moving = false;
        for (mix, light) in self.mix.iter_mut().zip(self.light) {
            let target = if light { 1.0 } else { 0.0 };
            if (*mix - target).abs() > 1e-3 {
                *mix += (target - *mix).clamp(-step, step);
                moving = true;
            } else {
                *mix = target;
            }
        }
        moving
    }

    /// Measures the picture (`uv`: the part of `texture` the window shows, 0-1) now and then,
    /// decides each control's ink (`rects`, logical px in a window of `size`) and fades it.
    /// Returns whether a fade is still running (a frame must follow).
    pub(crate) fn update<M>(
        &mut self,
        painter: &mut Painter<M>,
        picture: Option<(&wgpu::TextureView, Frame)>,
        size: Vec2,
        rects: &[Frame; N],
    ) -> bool {
        let now = Instant::now();
        let dt = self.last_tick.replace(now).map_or(0.0, |t| (now - t).as_secs_f32().min(0.1));
        if let Some((view, uv)) = picture
            && self.last_probe.is_none_or(|t| t.elapsed() >= self.interval)
            && painter.probe(view, uv, GRID.0, GRID.1)
        {
            self.last_probe = Some(now);
        }
        if let Some((cols, cells)) = painter.take_probe()
            && size.x >= 1.0
            && size.y >= 1.0
        {
            let (cols, rows) = (cols as usize, cells.len() / cols.max(1) as usize);
            for (i, r) in rects.iter().enumerate() {
                let c0 = ((r.origin.x / size.x) * cols as f32).floor().clamp(0.0, cols as f32 - 1.0) as usize;
                let c1 = (((r.origin.x + r.size.x) / size.x) * cols as f32)
                    .ceil()
                    .clamp(c0 as f32 + 1.0, cols as f32) as usize;
                let r0 = ((r.origin.y / size.y) * rows as f32).floor().clamp(0.0, rows as f32 - 1.0) as usize;
                let r1 = (((r.origin.y + r.size.y) / size.y) * rows as f32)
                    .ceil()
                    .clamp(r0 as f32 + 1.0, rows as f32) as usize;
                let (mut sum, mut n) = (0.0, 0u32);
                for row in r0..r1 {
                    for col in c0..c1 {
                        if let Some(c) = cells.get(row * cols + col) {
                            sum += luminance(*c);
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    self.decide(i, sum / n as f32);
                }
            }
        }
        self.fade_by(dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink() -> ContentInk<1> {
        ContentInk::<1>::new(&Config::default())
    }

    #[test]
    fn light_ink_on_dark_and_dark_ink_on_light() {
        let mut ink = ink();
        ink.decide(0, luminance([10, 10, 10]));
        assert!(ink.light[0]);
        ink.decide(0, luminance([245, 245, 245]));
        assert!(!ink.light[0]);
    }

    #[test]
    fn the_ink_does_not_flicker_around_the_threshold() {
        let mut ink = ink();
        let t = ink.threshold;
        // Wobbling inside the hysteresis band never flips it, from either side.
        for l in [t - 0.05, t + 0.05, t, t + 0.07, t - 0.07] {
            ink.decide(0, l);
            assert!(ink.light[0], "{l}");
        }
        ink.decide(0, t + ink.hysteresis + 0.01);
        assert!(!ink.light[0]);
        for l in [t + 0.05, t - 0.05, t, t - 0.07] {
            ink.decide(0, l);
            assert!(!ink.light[0], "{l}");
        }
        ink.decide(0, t - ink.hysteresis - 0.01);
        assert!(ink.light[0]);
    }

    #[test]
    fn the_ink_fades_instead_of_jumping() {
        let mut ink = ink();
        ink.decide(0, 1.0);
        assert!(ink.fade_by(ink.fade / 4.0));
        let mid = ink.mix()[0];
        assert!(mid > 0.0 && mid < 1.0, "{mid}");
        while ink.fade_by(0.05) {}
        assert_eq!(ink.mix()[0], 0.0);
    }

    #[test]
    fn a_shadow_only_where_neither_ink_contrasts() {
        let t = 0.55;
        assert_eq!(low_contrast(0.05, t, 0.16), 0.0);
        assert_eq!(low_contrast(0.95, t, 0.16), 0.0);
        assert!(low_contrast(0.55, t, 0.16) > 0.9);
    }
}

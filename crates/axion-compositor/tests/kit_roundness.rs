//! Round kit shapes come out round on a real GPU: filled circles and capsule ends drawn by the
//! kit's primitives (and Flat glass, which is the same fill) match a true circle within a third
//! of a pixel at every angle, at display scales 1, 1.25, 1.5 and 2 and at fractional positions,
//! with no flat sides. Skipped (passes) without a GPU adapter. Run with `--test-threads 1`.

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::{ColorRole, FrameInfo, KitTheme, SharedText, TextEngine, Ui};

/// Largest allowed difference between the measured and the true radius (px).
const MAX_RADIUS_ERROR: f32 = 0.35;

struct Shot {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Shot {
    fn luma(&self, x: i32, y: i32) -> f32 {
        let (x, y) =
            (x.clamp(0, self.width as i32 - 1) as usize, y.clamp(0, self.height as i32 - 1) as usize);
        let i = 4 * (y * self.width as usize + x);
        let p = &self.rgba[i..i + 3];
        0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
    }

    /// Bilinear luma at a point (px, pixel centres at +0.5).
    fn sample(&self, x: f32, y: f32) -> f32 {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        let top = self.luma(x0, y0) * (1.0 - tx) + self.luma(x0 + 1, y0) * tx;
        let bottom = self.luma(x0, y0 + 1) * (1.0 - tx) + self.luma(x0 + 1, y0 + 1) * tx;
        top * (1.0 - ty) + bottom * ty
    }
}

/// The radius of the round edge about `centre` in direction `angle` (rad), from the coverage
/// along the ray (the integral of the coverage is the edge's distance).
fn radius_at(shot: &Shot, centre: [f32; 2], angle: f32, reach: f32, inside: f32, outside: f32) -> f32 {
    let step = 0.05;
    let (dx, dy) = (angle.cos(), angle.sin());
    let mut sum = 0.0;
    let mut r = 0.0;
    while r < reach {
        let v = shot.sample(centre[0] + dx * (r + 0.5 * step), centre[1] + dy * (r + 0.5 * step));
        sum += ((v - outside) / (inside - outside)).clamp(0.0, 1.0) * step;
        r += step;
    }
    sum
}

const VIEWPORT: [f32; 2] = [240.0, 80.0];
/// A circle (toolbar button) and a capsule (back/forward), at fractional positions (pt).
const CIRCLE: [f32; 3] = [20.3, 20.6, 36.0];
const CAPSULE: [f32; 4] = [90.45, 22.2, 96.0, 36.0];

fn screen(ui: &mut Ui<()>) {
    let [x, y, d] = CIRCLE;
    ui.element("circle").at([x, y]).width(d).height(d).circle().fill(ColorRole::Label);
    let [x, y, w, h] = CAPSULE;
    ui.element("capsule").at([x, y]).width(w).height(h).capsule().fill(ColorRole::Label);
}

fn shoot(gpu: &HeadlessGpu, scale: f32) -> Shot {
    let mut config = Config::default();
    config.glass.style = GlassStyle::Flat;
    let theme = KitTheme::from_config(&config, Scheme::Light);
    let text = SharedText::new(TextEngine::bundled());
    text.borrow_mut().set_theme(&theme);
    let mut ui = Ui::new(theme);
    ui.set_text_measure(Box::new(text.clone()));
    let mut time = 0.0;
    for _ in 0..600 {
        ui.frame(FrameInfo { viewport: VIEWPORT, scale, time }, screen);
        time += 1.0 / 120.0;
        if !ui.wants_frame(time) {
            break;
        }
    }
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: None };
    compositor.render(frame, &mut text.borrow_mut()).expect("a frame");
    let (width, height, rgba) = compositor.read_back().expect("read back");
    Shot { width, height, rgba }
}

/// Checks a round edge: every angle within the error, and no flat sides (the diagonal no
/// further out than the axes, as a superellipse would be).
fn check(name: &str, shot: &Shot, centre: [f32; 2], radius: f32, angles: impl Iterator<Item = f32>) {
    let inside = shot.sample(centre[0], centre[1]);
    let outside = shot.luma(0, shot.height as i32 - 1);
    assert!((inside - outside).abs() > 50.0, "{name}: no contrast ({inside} vs {outside})");
    let mut worst = 0.0f32;
    let mut diagonal = Vec::new();
    let mut axis = Vec::new();
    for angle in angles {
        let r = radius_at(shot, centre, angle, radius + 3.0, inside, outside);
        worst = worst.max((r - radius).abs());
        let deg = angle.to_degrees().rem_euclid(90.0);
        if (deg - 45.0).abs() < 1.0 {
            diagonal.push(r);
        } else if deg < 1.0 || deg > 89.0 {
            axis.push(r);
        }
    }
    eprintln!("{name}: radius {radius:.2} px, worst error {worst:.3} px");
    assert!(worst < MAX_RADIUS_ERROR, "{name}: radius off by {worst} px");
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
    let bulge = mean(&diagonal) - mean(&axis);
    assert!(bulge.abs() < 0.25, "{name}: flat sides (diagonal - axis = {bulge} px)");
}

#[test]
fn circles_and_capsule_ends_are_round_at_every_scale() {
    let Some(gpu) = HeadlessGpu::new() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let angles =
        |from: f32, to: f32| (0..=64).map(move |i| (from + (to - from) * i as f32 / 64.0).to_radians());
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let shot = shoot(&gpu, scale);
        let [x, y, d] = CIRCLE;
        let centre = [(x + 0.5 * d) * scale, (y + 0.5 * d) * scale];
        check(&format!("circle @{scale}"), &shot, centre, 0.5 * d * scale, angles(0.0, 360.0));
        // The capsule's right end: a half circle about the centre of its last square.
        let [x, y, w, h] = CAPSULE;
        let centre = [(x + w - 0.5 * h) * scale, (y + 0.5 * h) * scale];
        check(&format!("capsule end @{scale}"), &shot, centre, 0.5 * h * scale, angles(-89.0, 89.0));
    }
}

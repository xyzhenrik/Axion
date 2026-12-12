//! A container's clip cuts its glass and its shadow (glass in a scroll view). GPU test: skips
//! (passes with a note) without an adapter. Run with `--test-threads 1`.

#![allow(dead_code)]

mod lab;

use axion_glass::{Appearance, Face, Glass, GlassClip, GlassContainer, GlassScene, GlassShape, Rect, Style};
use lab::Gpu;

/// Whether the pixel centre (px) lies at least `inset` px inside a rounded rectangle.
fn inside(px: f32, py: f32, r: Rect, radius: f32, inset: f32) -> bool {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let qx = (px - cx).abs() - (r.w / 2.0 - radius);
    let qy = (py - cy).abs() - (r.h / 2.0 - radius);
    let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
    d < -inset
}

/// Over a flat backdrop, every pixel outside the clip (a rounded rectangle across the middle of
/// a big panel) is the untouched backdrop, shadow included; the glass is there inside it. A
/// second container lying wholly outside its clip draws nothing.
#[test]
fn a_clip_cuts_glass_and_shadow() {
    let Some(gpu) = Gpu::new() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let mut glass = Glass::new();
    let mut case = lab::cases().into_iter().find(|c| c.name == "menu-orange-light").expect("lab case");
    case.ink.clear();
    assert_eq!(case.appearance, Appearance::Light);
    let clip = GlassClip { rect: Rect::new(120.0, 140.0, 200.0, 80.0), radius: 24.0 };
    let mut scene = GlassScene::new();
    let c = scene.container(GlassContainer::new(1, 0.0).face(Face::Appearance).clip(Some(clip)));
    scene.add(GlassShape::rounded(Rect::new(80.0, 100.0, 280.0, 160.0), 30.0, c));
    let gone = scene.container(GlassContainer::new(2, 0.0).clip(Some(clip)));
    scene.add(GlassShape::circle(Rect::new(140.0, 20.0, 60.0, 60.0), gone));
    case.scene = scene;
    let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
    let diff = |p: [u8; 3]| (0..3).map(|i| p[i].abs_diff(lab::ORANGE[i])).max().unwrap_or(0);
    let mut changed_inside = 0;
    for y in 0..pic.height {
        for x in 0..pic.width {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = diff(pic.pixel(x, y));
            // Outside by more than the anti-aliasing: nothing may be drawn.
            if inside(px, py, clip.rect, clip.radius, 1.5) {
                changed_inside += u32::from(d > 20);
            } else if !inside(px, py, clip.rect, clip.radius, -1.5) {
                assert!(d <= 1, "pixel ({x}, {y}) outside the clip is drawn on: differs by {d}");
            }
        }
    }
    assert!(changed_inside > 1000, "the glass shows inside the clip: {changed_inside}");
}

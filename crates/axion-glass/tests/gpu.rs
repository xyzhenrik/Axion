//! GPU tests of the glass renderer. They skip (pass with a note) on machines without an adapter.
//! Run with `--test-threads 1` (one GPU context at a time).

mod lab;

use axion_glass::{
    Appearance, Dirty, Face, Glass, GlassContainer, GlassScene, GlassShape, LevelId, Rect, ShadowTokens,
    Style, Target, chroma_u8,
};
use lab::{Backdrop, Case, Gpu, Picture, SCALE};

fn gpu() -> Option<Gpu> {
    let gpu = Gpu::new();
    if gpu.is_none() {
        eprintln!("no GPU adapter: skipped");
    }
    gpu
}

/// Whether the pixel centre (px) lies at least `inset` px inside a rounded rectangle.
fn inside(px: f32, py: f32, r: Rect, radius: f32, inset: f32) -> bool {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let qx = (px - cx).abs() - (r.w / 2.0 - radius);
    let qy = (py - cy).abs() - (r.h / 2.0 - radius);
    let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
    d < -inset
}

/// Largest OKLCh chroma over the pixels well inside `shape`.
fn max_chroma(pic: &Picture, shape: &GlassShape) -> f32 {
    let (r, radius) = (shape.outline(), shape.radius());
    let mut worst = 0.0f32;
    for y in r.y as u32..(r.bottom() as u32).min(pic.height) {
        for x in r.x as u32..(r.right() as u32).min(pic.width) {
            if inside(x as f32 + 0.5, y as f32 + 0.5, r, radius, 1.5) {
                worst = worst.max(chroma_u8(pic.pixel(x, y)));
            }
        }
    }
    worst
}

fn orange_case(appearance: Appearance) -> Case {
    let name = if appearance == Appearance::Dark { "menu-orange-dark" } else { "menu-orange-light" };
    let mut case = lab::cases().into_iter().find(|c| c.name == name).expect("lab case");
    case.ink.clear();
    case
}

/// Plan WP-A3: glass over pure #FF8D28 stays neutral. Dark-faced glass: OKLCh C <= 0.03.
/// Light-faced glass lets a little more of the colour behind it through (user feedback
/// 2026-12-12: over a red wallpaper it must read red-tinted, not white), so its limit is
/// relaxed from 0.04 to 0.06: still a pale tint, never brown (the dark face keeps 0.03). The
/// face is the one the glass shows (a small Auto capsule over orange flips light in Dark mode).
#[test]
fn neutral_over_orange() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    for appearance in [Appearance::Dark, Appearance::Light] {
        let case = orange_case(appearance);
        let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        assert!(chroma_u8(pic.pixel(2, 2)) > 0.15, "the backdrop itself is orange");
        for shape in &case.scene.shapes {
            let container = &case.scene.containers[shape.container];
            let light = match container.face {
                Face::Auto => glass.renderer().and_then(|r| r.flip(container.id)).unwrap_or(true),
                Face::Fixed(f) => f > 0.5,
                Face::Appearance => appearance == Appearance::Light,
            };
            let limit = if light { 0.06 } else { 0.03 };
            let c = max_chroma(&pic, shape);
            eprintln!(
                "{appearance:?} {:?} (light face {light}): max chroma {c:.4} (limit {limit})",
                shape.kind
            );
            assert!(c <= limit, "{appearance:?} glass over orange is not neutral: C = {c:.4} > {limit}");
        }
    }
}

/// Two circles 6 px apart over a flat backdrop, with shadows and edges off: the gap shows the
/// backdrop unless both are in the same container.
fn gap_pixel(gpu: &Gpu, glass: &mut Glass, same_container: bool) -> [u8; 3] {
    let mut case = orange_case(Appearance::Light);
    let none = ShadowTokens { offset_y: 0.0, sigma: 1.0, opacity: 0.0 };
    case.tokens.shadow_small = none;
    case.tokens.shadow_large = none;
    case.tokens.dark_edge_light = 0.0;
    case.tokens.dark_edge_dark = 0.0;
    let mut scene = GlassScene::new();
    let a = scene.container(GlassContainer::new(1, 40.0));
    let b = if same_container { a } else { scene.container(GlassContainer::new(2, 40.0)) };
    scene.add(GlassShape::circle(Rect::new(100.0, 100.0, 120.0, 120.0), a));
    scene.add(GlassShape::circle(Rect::new(226.0, 100.0, 120.0, 120.0), b));
    case.scene = scene;
    let pic = lab::render(gpu, glass, &case, Style::Liquid).expect("render");
    pic.pixel(223, 160)
}

#[test]
fn shapes_in_different_containers_never_merge() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    let apart = gap_pixel(&gpu, &mut glass, false);
    let merged = gap_pixel(&gpu, &mut glass, true);
    let diff = |a: [u8; 3], b: [u8; 3]| (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
    assert!(diff(apart, lab::ORANGE) <= 1, "separate containers touched: {apart:?}");
    assert!(diff(merged, lab::ORANGE) > 20, "one container did not merge: {merged:?}");
}

#[test]
fn backdrop_cache_follows_dirty_rects() {
    let Some(gpu) = gpu() else { return };
    let case = orange_case(Appearance::Light);
    let size = lab::frame_size();
    let target = gpu.frame(size, &Backdrop::Orange.rgba(size.0, size.1));
    let view = target.create_view(&Default::default());
    let params = case.params();
    let mut glass = Glass::new();
    let mut draw = |dirty: Dirty<'_>| {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let report = glass.draw_level(
            Style::Liquid,
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            Target { texture: &target, view: &view },
            LevelId(2),
            &case.scene,
            &params,
            dirty,
            None,
        );
        gpu.queue.submit([encoder.finish()]);
        report.expect("drawn")
    };
    assert!(draw(Dirty::Nothing).recaptured, "the first draw captures");
    let region = draw(Dirty::Nothing);
    assert!(!region.recaptured, "nothing changed: cached");
    let far = [Rect::new(region.region.right() + 10.0, 0.0, 5.0, 5.0)];
    assert!(!draw(Dirty::Rects(&far)).recaptured, "a change outside the region keeps the cache");
    let near = [Rect::new(region.region.x + 4.0, region.region.y + 4.0, 5.0, 5.0)];
    assert!(draw(Dirty::Rects(&near)).recaptured, "a change under the glass recaptures");
    assert!(draw(Dirty::All).recaptured);
}

#[test]
fn zero_lensing_is_the_untouched_backdrop() {
    let Some(gpu) = gpu() else { return };
    let mut case = orange_case(Appearance::Dark);
    case.backdrop = Backdrop::Photo;
    for s in &mut case.scene.shapes {
        s.lensing = 0.0;
    }
    // A fully faded shape is dropped before drawing; a nearly faded one must be close to the
    // backdrop.
    let mut glass = Glass::new();
    assert!(lab::render(&gpu, &mut glass, &case, Style::Liquid).is_some());
    assert!(!glass.is_built(), "nothing visible: nothing built");
    for s in &mut case.scene.shapes {
        s.lensing = 0.02;
    }
    let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
    let size = lab::frame_size();
    let plain = Backdrop::Photo.rgba(size.0, size.1);
    let worst = pic.rgba.iter().zip(&plain).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    assert!(worst <= 12, "faded glass differs from the backdrop by {worst}");
}

#[test]
fn small_glass_flips_dark_over_dark_content() {
    let Some(gpu) = gpu() else { return };
    let mut case = orange_case(Appearance::Light);
    case.backdrop = Backdrop::PageDark;
    let mut scene = GlassScene::new();
    let k = scene.container(GlassContainer::new(77, 0.0).face(Face::Auto));
    // On the dark toolbar of PageDark.
    scene.add(GlassShape::capsule(Rect::new(40.0 * SCALE, 8.0 * SCALE, 90.0 * SCALE, 36.0 * SCALE), k));
    case.scene = scene;
    let mut glass = Glass::new();
    lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
    let flip = glass.renderer().and_then(|r| r.flip(lab::id(77)));
    assert_eq!(flip, Some(false), "light-mode small glass over a dark bar shows its dark face");
}

fn max_diff(a: &Picture, b: &Picture) -> u8 {
    a.rgba.iter().zip(&b.rgba).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
}

/// The half-resolution interior fast path looks the same as evaluating every pixel fully: no
/// seam where it starts.
#[test]
fn fast_interior_matches_the_full_path() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    for name in
        ["sidebar-photo-light", "menu-orange-dark", "press-glow-photo-dark", "morph-t0.60", "tinted-primary"]
    {
        let mut case = lab::cases().into_iter().find(|c| c.name == name).expect("lab case");
        case.ink.clear();
        let fast = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        case.fast_interior = false;
        let full = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        let diff = max_diff(&fast, &full);
        eprintln!("{name}: fast vs full interior differ by {diff}");
        assert!(diff <= 4, "{name}: fast interior differs from the full path by {diff}");
    }
}

/// A frame without TEXTURE_BINDING takes the full-copy path; it must look the same.
#[test]
fn copy_fallback_matches_direct_sampling() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    for name in ["merge-drops", "sidebar-photo-dark", "capsules-white"] {
        let mut case = lab::cases().into_iter().find(|c| c.name == name).expect("lab case");
        case.ink.clear();
        let direct = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        case.sampleable_frame = false;
        let copied = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        let diff = max_diff(&direct, &copied);
        eprintln!("{name}: direct vs copied backdrop differ by {diff}");
        // Texel addressing differs (frame vs copy size): rounding only, never visible.
        assert!(diff <= 2, "{name}: the copy fallback differs by {diff}");
    }
}

/// The edge band is frosted like the interior: a sharp headline running under a popover's left
/// edge must not show through as a sharp band (the "blur missing at the sides" report).
#[test]
fn edge_band_is_blurred_like_the_interior() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    let mut case = lab::cases().into_iter().find(|c| c.name == "popover-logo-dark").expect("lab case");
    case.ink.clear();
    let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
    // The popover's left edge is at x = 150 pt; the headline spans y = 186..198 pt.
    let x = (150.0 * SCALE) as u32 + 4;
    let column: Vec<i32> =
        ((180.0 * SCALE) as u32..(204.0 * SCALE) as u32).map(|y| i32::from(pic.pixel(x, y)[1])).collect();
    let step = column.windows(2).map(|w| (w[1] - w[0]).abs()).max().unwrap_or(0);
    eprintln!("largest step down the edge band: {step}");
    assert!(step <= 4, "the edge band shows the sharp backdrop: a step of {step}");
}

/// Transitions across mid grey per px along row `y` from `x0` to `x1` (green channel).
fn stripe_rate(pic: &Picture, y: u32, x0: u32, x1: u32) -> f32 {
    let dark: Vec<bool> = (x0..x1).map(|x| pic.pixel(x, y)[1] < 128).collect();
    dark.windows(2).filter(|w| w[0] != w[1]).count() as f32 / (x1 - x0) as f32
}

/// The thumb lens is clear: the stripes under it stay sharp (no blur), they look smaller (more
/// stripes per px than outside) and nothing outside the lens is minified.
#[test]
fn the_thumb_lens_is_sharp_and_minifies_only_under_itself() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    let mut case = lab::cases().into_iter().find(|c| c.name == "lens-stripes").expect("lab case");
    case.ink.clear();
    let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
    // The switch-knob lens: 46 × 31 pt at x = 60 pt, centred on y = 120 pt; the next lens starts
    // at x = 180 pt.
    let y = (120.0 * SCALE) as u32;
    let (x0, x1) = (((60.0 + 10.0) * SCALE) as u32, ((60.0 + 36.0) * SCALE) as u32);
    let inside = stripe_rate(&pic, y, x0, x1);
    let outside = stripe_rate(&pic, y, (120.0 * SCALE) as u32, (170.0 * SCALE) as u32);
    eprintln!("stripes per px: inside {inside:.4}, outside {outside:.4}");
    assert!(inside > outside * 1.08, "the lens does not minify: {inside} vs {outside}");
    let plain = Backdrop::Stripes.rgba(pic.width, pic.height);
    let backdrop = Picture { width: pic.width, height: pic.height, rgba: plain };
    let same = (120.0 * SCALE) as u32..(170.0 * SCALE) as u32;
    assert!(
        same.clone().all(|x| pic.pixel(x, y) == backdrop.pixel(x, y)),
        "outside the lens nothing changes"
    );
    let crisp = (x0..x1).filter(|&x| {
        let g = pic.pixel(x, y)[1];
        !(50..=205).contains(&g)
    });
    let share = crisp.count() as f32 / (x1 - x0) as f32;
    eprintln!("sharp share under the lens: {share:.2}");
    assert!(share > 0.75, "the lens blurs: only {share:.2} of its pixels are near black or white");
}

//! GPU tests of the glass renderer. They skip (pass with a note) on machines without an adapter.
//! Run with `--test-threads 1` (one GPU context at a time).

mod lab;

use axion_glass::{
    Appearance, Dirty, Face, Glass, GlassContainer, GlassScene, GlassShape, LevelId, Rect, ShadowTokens,
    Style, Target, oklab, srgb_to_linear,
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

/// Mean OKLab (L, a, b) over the pixels well inside `shape`.
fn mean_lab(pic: &Picture, shape: &GlassShape) -> [f32; 3] {
    let (r, radius) = (shape.outline(), shape.radius());
    let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
    for y in r.y as u32..(r.bottom() as u32).min(pic.height) {
        for x in r.x as u32..(r.right() as u32).min(pic.width) {
            if inside(x as f32 + 0.5, y as f32 + 0.5, r, radius, 12.0) {
                let lab = oklab(pic.pixel(x, y).map(|c| srgb_to_linear(f32::from(c) / 255.0)));
                (0..3).for_each(|i| sum[i] += lab[i]);
                n += 1.0;
            }
        }
    }
    sum.map(|v| v / n.max(1.0))
}

fn chroma_hue(lab: [f32; 3]) -> (f32, f32) {
    (lab[1].hypot(lab[2]), lab[2].atan2(lab[1]).to_degrees())
}

/// Smallest angle between two hues (degrees).
fn hue_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

fn colour_case(name: &str, appearance: Appearance) -> Case {
    let ap = if appearance == Appearance::Dark { "dark" } else { "light" };
    let name = format!("col-{name}-{ap}");
    let mut case = lab::cases().into_iter().find(|c| c.name == name).expect("lab case");
    case.ink.clear();
    case
}

fn orange_case(appearance: Appearance) -> Case {
    let name = if appearance == Appearance::Dark { "menu-orange-dark" } else { "menu-orange-light" };
    let mut case = lab::cases().into_iter().find(|c| c.name == name).expect("lab case");
    case.ink.clear();
    case
}

/// Colour transmission (user feedback 2026-12-12: glass must let colours through, not turn them
/// grey). Over a flat colour (the blurred backdrop is that colour), at the default amount, every
/// glass shape (menu, popover, capsules; the face is the one the glass shows) keeps 35 to 80
/// percent of the backdrop's OKLCh chroma, within 6 degrees of its hue.
#[test]
fn colour_passes_through_glass() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    for appearance in [Appearance::Dark, Appearance::Light] {
        for name in ["orange", "blue", "green", "purple"] {
            let case = colour_case(name, appearance);
            let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
            let back_lab = oklab(pic.pixel(2, 2).map(|c| srgb_to_linear(f32::from(c) / 255.0)));
            let (back_c, back_h) = chroma_hue(back_lab);
            assert!(back_c > 0.1, "{name}: the backdrop itself is coloured");
            for shape in &case.scene.shapes {
                let lab = mean_lab(&pic, shape);
                let (c, h) = chroma_hue(lab);
                let share = c / back_c;
                eprintln!(
                    "{appearance:?} {name} {:?}: chroma {c:.3} ({:.0} % of {back_c:.3}), hue {h:.1} vs {back_h:.1}, L {:.2} vs {:.2}",
                    shape.kind,
                    share * 100.0,
                    lab[0],
                    back_lab[0]
                );
                assert!(
                    (0.35..=0.80).contains(&share),
                    "{appearance:?} glass over {name} keeps {:.0} % of the chroma",
                    share * 100.0
                );
                assert!(
                    hue_gap(h, back_h) <= 6.0,
                    "{appearance:?} glass over {name}: hue {h:.1} vs {back_h:.1}"
                );
            }
        }
    }
}

/// No brown cast: dark glass over orange keeps the backdrop's hue (within 6 degrees) and is
/// darker than it: the lightness moves, the colour is not blended toward black in sRGB.
#[test]
fn dark_glass_over_orange_is_not_brown() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    let case = colour_case("orange", Appearance::Dark);
    let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
    let back_lab = oklab(pic.pixel(2, 2).map(|c| srgb_to_linear(f32::from(c) / 255.0)));
    let (_, back_h) = chroma_hue(back_lab);
    for shape in &case.scene.shapes {
        let container = &case.scene.containers[shape.container];
        if container.face == Face::Auto {
            continue; // small glass over a bright colour flips to the light face
        }
        let lab = mean_lab(&pic, shape);
        let (c, h) = chroma_hue(lab);
        assert!(lab[0] < back_lab[0] - 0.1, "dark glass is darker: L {:.2} vs {:.2}", lab[0], back_lab[0]);
        assert!(hue_gap(h, back_h) <= 6.0, "hue {h:.1} vs the backdrop's {back_h:.1}");
        assert!(c > 0.03, "the colour is still there: C = {c:.3}");
    }
}

/// A neutral backdrop (white, black, grey) gives neutral glass: OKLCh chroma < 0.01.
#[test]
fn neutral_backdrop_gives_neutral_glass() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    for appearance in [Appearance::Dark, Appearance::Light] {
        for name in ["white", "black", "grey"] {
            let case = colour_case(name, appearance);
            let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
            for shape in &case.scene.shapes {
                let (c, _) = chroma_hue(mean_lab(&pic, shape));
                assert!(c < 0.01, "{appearance:?} glass over {name} is tinted: C = {c:.4}");
            }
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

/// A wide blur stored at 1/4 resolution (`coarse_blur`) looks the same as the half-resolution
/// chain: about one level, never a visible step.
#[test]
fn coarse_blur_matches_the_half_resolution_chain() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    for name in ["sidebar-photo-light", "menu-orange-dark", "popover-logo-dark", "sidebar-photo-dark"] {
        let mut case = lab::cases().into_iter().find(|c| c.name == name).expect("lab case");
        case.ink.clear();
        let coarse = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        case.coarse_blur = false;
        let fine = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        let diff = max_diff(&coarse, &fine);
        eprintln!("{name}: coarse vs half-resolution blur differ by {diff}");
        assert!(diff <= 3, "{name}: the coarse blur differs by {diff}");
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

/// The bottom edge of a large panel is one thin rim like the others (the "weird edge at the
/// bottom" report): down a column through the bottom edge, and along a row through the right edge,
/// the profile inside the glass has no stripe, band or seam, at 1, 1.25 and 2 px per point.
#[test]
fn the_bottom_edge_profile_is_smooth() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    let cases: Vec<_> = lab::cases().into_iter().filter(|c| c.name.starts_with("edge-")).collect();
    assert_eq!(cases.len(), 9, "the edge scenes");
    for mut case in cases {
        case.ink.clear();
        let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        let k = case.scale;
        // The menu (20, 60, 130 x 200 pt): up to the last pixel fully inside its bottom / right edge.
        let (bottom, right) = (260.0 * k, 150.0 * k);
        let column: Vec<i32> = (((bottom - 12.0 * k) as u32)..((bottom - 1.0) as u32))
            .map(|y| i32::from(pic.pixel((85.0 * k) as u32, y)[1]))
            .collect();
        let row: Vec<i32> = (((right - 12.0 * k) as u32)..((right - 1.0) as u32))
            .map(|x| i32::from(pic.pixel(x, (160.0 * k) as u32)[1]))
            .collect();
        for (what, line) in [("bottom", &column), ("right", &row)] {
            let step = line.windows(2).map(|w| (w[1] - w[0]).abs()).max().unwrap_or(0);
            eprintln!("{} {what}: largest step {step}", case.name);
            assert!(step <= 8, "{}: a step of {step} down the {what} edge: {line:?}", case.name);
        }
        // The rim lifts the bottom edge no more than a bounded amount over the glass just inside.
        let lift = column[column.len() - 1] - column[column.len() - 6];
        assert!(lift.abs() <= 30, "{}: the bottom rim is a band, lift {lift}", case.name);
    }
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

/// OKLab of an sRGB-encoded pixel.
fn lab_u8(c: [u8; 3]) -> [f32; 3] {
    axion_glass::oklab(c.map(|v| axion_glass::srgb_to_linear(f32::from(v) / 255.0)))
}

fn rgb_hex(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

fn track_case(dark: bool) -> Case {
    let name = if dark { "lens-track-dark" } else { "lens-track-light" };
    lab::cases().into_iter().find(|c| c.name == name).expect("lab case")
}

/// The pixels (px) at least `inset` px inside the capsule of a lens rectangle given in pt.
fn lens_pixels(r: Rect, inset: f32) -> Vec<(u32, u32)> {
    let r = Rect::new(r.x * SCALE, r.y * SCALE, r.w * SCALE, r.h * SCALE);
    let mut out = Vec::new();
    for y in r.y as u32..r.bottom() as u32 {
        for x in r.x as u32..r.right() as u32 {
            if inside(x as f32 + 0.5, y as f32 + 0.5, r, 0.5 * r.h, inset) {
                out.push((x, y));
            }
        }
    }
    out
}

/// The lens body shows the track's own colour (the report: a duller, different blue inside the
/// lens). In the light appearance it is the same colour; in the dark one only lighter (the smoky
/// lift), with the hue kept.
#[test]
fn the_lens_body_keeps_the_track_colour() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    let blue = rgb_hex(lab::TRACK_BLUE);
    let track = lab_u8(blue);
    for dark in [false, true] {
        let case = track_case(dark);
        let band = case.params().lens_band;
        let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        let mid = lab::LENS_TRACK_MID_PT;
        let (cx, cy) = (mid.x + 0.5 * mid.w, mid.y + 0.5 * mid.h);
        // The body: clear of the rim band, inside the part of the track it shows.
        let body = lens_pixels(mid, band + 2.0).into_iter().filter(|&(x, y)| {
            ((y as f32 + 0.5) / SCALE - cy).abs() <= 6.0 && ((x as f32 + 0.5) / SCALE - cx).abs() <= 14.0
        });
        let (mut worst, mut worst_hue, mut count) = (0u8, 0.0f32, 0);
        for (x, y) in body {
            count += 1;
            let c = pic.pixel(x, y);
            if dark {
                let l = lab_u8(c);
                assert!(l[0] >= track[0] - 0.005, "the dark lens darkens the track: {c:?}");
                let hue = (l[2].atan2(l[1]) - track[2].atan2(track[1])).abs().to_degrees();
                worst_hue = worst_hue.max(hue);
            } else {
                worst = worst.max((0..3).map(|i| c[i].abs_diff(blue[i])).max().unwrap_or(0));
            }
        }
        eprintln!("dark {dark}: {count} body px; off by {worst} (light), hue by {worst_hue:.2} deg (dark)");
        assert!(count > 100, "too few body pixels: {count}");
        assert!(worst <= 2, "the lens body is not the track's blue: off by {worst}");
        assert!(worst_hue <= 3.0, "the dark lens body shifts the hue by {worst_hue:.2} deg");
    }
}

/// The OKLab (a, b) of the backdrop's hue family: every linear-light mix of `a` and `b` (sRGB
/// u8), each also faded toward grey (the rim's white lift takes chroma away).
fn hue_family(a: [u8; 3], b: [u8; 3]) -> Vec<[f32; 2]> {
    let lin = |c: [u8; 3]| c.map(|v| axion_glass::srgb_to_linear(f32::from(v) / 255.0));
    let (la, lb) = (lin(a), lin(b));
    let mut out = Vec::new();
    for i in 0..=100 {
        let t = i as f32 / 100.0;
        let mix = [0, 1, 2].map(|k| la[k] + (lb[k] - la[k]) * t);
        let lab = axion_glass::oklab(mix);
        for j in 0..=20 {
            let s = j as f32 / 20.0;
            out.push([lab[1] * s, lab[2] * s]);
        }
    }
    out
}

/// Distance in OKLab (a, b) from `p` to the nearest member of `family`.
fn family_distance(p: [f32; 3], family: &[[f32; 2]]) -> f32 {
    family.iter().map(|f| (p[1] - f[0]).hypot(p[2] - f[1])).fold(f32::MAX, f32::min)
}

/// No colour fringes at the rim: every lens pixel (rim included, also where the lens reaches past
/// the track and around the capsule's ends) stays in the hue family of the backdrop, the mixes of
/// the window colour and the track blue (the report: pink lines at the lens's corners).
#[test]
fn the_lens_rim_has_no_colour_fringes() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    let blue = rgb_hex(lab::TRACK_BLUE);
    for dark in [false, true] {
        let window = rgb_hex(if dark { lab::TRACK_WINDOW_DARK } else { lab::TRACK_WINDOW_LIGHT });
        let family = hue_family(window, blue);
        let pic = lab::render(&gpu, &mut glass, &track_case(dark), Style::Liquid).expect("render");
        let mut worst = (0.0f32, (0, 0));
        for rect in [lab::LENS_TRACK_MID_PT, lab::LENS_TRACK_END_PT] {
            for (x, y) in lens_pixels(rect, 1.0) {
                let off = family_distance(lab_u8(pic.pixel(x, y)), &family);
                if off > worst.0 {
                    worst = (off, (x, y));
                }
            }
        }
        let (off, (x, y)) = worst;
        eprintln!("dark {dark}: largest hue fringe {off:.4} at {x},{y}: {:?}", pic.pixel(x, y));
        assert!(off <= 0.02, "a colour fringe at the lens rim: {off:.4} at {x},{y} {:?}", pic.pixel(x, y));
    }
}

/// Bilinear luma of a picture at a point (px, pixel centres at +0.5).
fn luma_at(pic: &Picture, x: f32, y: f32) -> f32 {
    let luma = |x: i32, y: i32| {
        let p = pic.pixel(x.clamp(0, pic.width as i32 - 1) as u32, y.clamp(0, pic.height as i32 - 1) as u32);
        0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
    };
    let (fx, fy) = (x - 0.5, y - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let top = luma(x0, y0) * (1.0 - tx) + luma(x0 + 1, y0) * tx;
    let bottom = luma(x0, y0 + 1) * (1.0 - tx) + luma(x0 + 1, y0 + 1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// The radius of a round glass edge about `centre` at `angle` (rad): the integral of the
/// coverage along the ray.
fn glass_radius(pic: &Picture, centre: [f32; 2], angle: f32, reach: f32, inside: f32, outside: f32) -> f32 {
    let step = 0.05;
    let (dx, dy) = (angle.cos(), angle.sin());
    let (mut sum, mut r) = (0.0, 0.0);
    while r < reach {
        let v = luma_at(pic, centre[0] + dx * (r + 0.5 * step), centre[1] + dy * (r + 0.5 * step));
        sum += ((v - outside) / (inside - outside)).clamp(0.0, 1.0) * step;
        r += step;
    }
    sum
}

/// Round glass is round: circle buttons and capsule ends match a true circle within 0.35 px at
/// every angle (sizes of display scales 1, 1.25, 1.5 and 2, at fractional positions), with no
/// flat sides from corner smoothing. Rim, hairline, shadow and specular are off to measure the
/// outline alone.
#[test]
fn round_glass_is_exactly_round() {
    let Some(gpu) = gpu() else { return };
    let mut glass = Glass::new();
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let mut case = orange_case(Appearance::Dark);
        let t = &mut case.tokens;
        (t.rim_light, t.rim_dark, t.specular, t.specular_light) = (0.0, 0.0, 0.0, 0.0);
        (t.dark_edge_light, t.dark_edge_dark, t.band_reveal, t.band_reveal_light) = (0.0, 0.0, 0.0, 0.0);
        t.shadow_small.opacity = 0.0;
        t.shadow_large.opacity = 0.0;
        let mut scene = GlassScene::new();
        let d = 36.0 * scale;
        let circle = [100.3, 120.6];
        let k = scene.container(GlassContainer::new(5, 0.0));
        scene.add(GlassShape::circle(Rect::new(circle[0] - 0.5 * d, circle[1] - 0.5 * d, d, d), k));
        let capsule = Rect::new(300.45, 100.2, 96.0 * scale, d);
        let k = scene.container(GlassContainer::new(6, 0.0));
        scene.add(GlassShape::capsule(capsule, k));
        case.scene = scene;
        let pic = lab::render(&gpu, &mut glass, &case, Style::Liquid).expect("render");
        let outside = luma_at(&pic, 4.0, 4.0);
        let end = [capsule.right() - 0.5 * d, capsule.y + 0.5 * d];
        for (name, centre, from, to) in
            [("circle", circle, 0.0f32, 360.0f32), ("capsule end", end, -89.0, 89.0)]
        {
            let inside = luma_at(&pic, centre[0], centre[1]);
            assert!((inside - outside).abs() > 40.0, "{name}: no contrast");
            let mut worst = 0.0f32;
            let (mut axis, mut diagonal) = (Vec::new(), Vec::new());
            for i in 0..=64 {
                let deg = from + (to - from) * i as f32 / 64.0;
                let r = glass_radius(&pic, centre, deg.to_radians(), 0.5 * d + 3.0, inside, outside);
                worst = worst.max((r - 0.5 * d).abs());
                let m = deg.rem_euclid(90.0);
                if (m - 45.0).abs() < 1.0 {
                    diagonal.push(r);
                } else if m < 1.0 {
                    axis.push(r);
                }
            }
            eprintln!("{name} @{scale}: worst radius error {worst:.3} px");
            assert!(worst < 0.35, "{name} @{scale}: radius off by {worst} px");
            let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
            let bulge = mean(&diagonal) - mean(&axis);
            assert!(bulge.abs() < 0.25, "{name} @{scale}: flat sides ({bulge} px)");
        }
    }
}

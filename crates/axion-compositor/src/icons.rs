//! Icon rasterizer. The icon set itself (Phosphor, MIT, see `THIRD_PARTY_LICENSES`) lives in
//! `axion-icons`; here its filled outlines are drawn on demand at the exact pixel size into
//! glyphon's atlas. Only the window buttons' own glyphs (not Phosphor) are stroked.

use axion_icons::{CUSTOM_BOX, PHOSPHOR_BOX, Shape};
use glyphon::{ContentType, RasterizeCustomGlyphRequest, RasterizedCustomGlyph};

pub use axion_icons::{Icon, Weight as IconWeight};

/// Rotated icons (a spinning chevron) are rasterized in steps of this many degrees.
const ROTATION_STEP: f32 = 4.0;
/// Rotations are limited to ±this (degrees); springs overshooting further are clamped.
const ROTATION_LIMIT: f32 = 180.0;
const ROTATION_STEPS: usize = (2.0 * ROTATION_LIMIT / ROTATION_STEP) as usize + 1;

/// What a glyphon custom glyph id stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct GlyphKey {
    icon: u16,
    weight: u8,
    rotation: u16,
}

/// glyphon's glyph ids are 16 bits, too few to pack icon x weight x rotation, so ids are
/// handed out on first use and live as long as the process (the atlas cache is keyed by them).
#[derive(Default)]
struct Registry {
    keys: Vec<GlyphKey>,
    ids: std::collections::HashMap<GlyphKey, u16>,
}

static REGISTRY: std::sync::Mutex<Option<Registry>> = std::sync::Mutex::new(None);

fn with_registry<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    let mut guard = REGISTRY.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    f(guard.get_or_insert_with(Registry::default))
}

/// A glyph id for icon, weight and rotation (degrees, clockwise).
pub(crate) fn glyph_id(icon: Icon, weight: IconWeight, rotation: f32) -> u16 {
    let key = GlyphKey {
        icon: Icon::ALL.iter().position(|&x| x == icon).unwrap_or(0) as u16,
        weight: IconWeight::ALL.iter().position(|&x| x == weight).unwrap_or(0) as u8,
        rotation: ((rotation.clamp(-ROTATION_LIMIT, ROTATION_LIMIT) + ROTATION_LIMIT) / ROTATION_STEP).round()
            as u16,
    };
    with_registry(|r| {
        if let Some(&id) = r.ids.get(&key) {
            return id;
        }
        let Ok(id) = u16::try_from(r.keys.len()) else {
            // Every id is taken (tens of thousands of distinct icon variants): reuse the first.
            return 0;
        };
        r.keys.push(key);
        r.ids.insert(key, id);
        id
    })
}

/// The icon, weight and rotation behind a glyph id.
fn from_glyph_id(id: u16) -> Option<(Icon, IconWeight, f32)> {
    let key = with_registry(|r| r.keys.get(id as usize).copied())?;
    if key.rotation as usize >= ROTATION_STEPS {
        return None;
    }
    Some((
        *Icon::ALL.get(key.icon as usize)?,
        *IconWeight::ALL.get(key.weight as usize)?,
        key.rotation as f32 * ROTATION_STEP - ROTATION_LIMIT,
    ))
}

/// An SVG path scaled by `scale` as a tiny-skia path.
fn skia_path(d: &str, scale: f64) -> Option<tiny_skia::Path> {
    let path = kurbo::BezPath::from_svg(d).ok()?;
    let mut builder = tiny_skia::PathBuilder::new();
    for el in path.elements() {
        let p = |pt: kurbo::Point| ((pt.x * scale) as f32, (pt.y * scale) as f32);
        match *el {
            kurbo::PathEl::MoveTo(a) => {
                let (x, y) = p(a);
                builder.move_to(x, y);
            }
            kurbo::PathEl::LineTo(a) => {
                let (x, y) = p(a);
                builder.line_to(x, y);
            }
            kurbo::PathEl::QuadTo(a, b) => {
                let ((x1, y1), (x, y)) = (p(a), p(b));
                builder.quad_to(x1, y1, x, y);
            }
            kurbo::PathEl::CurveTo(a, b, c) => {
                let ((x1, y1), (x2, y2), (x, y)) = (p(a), p(b), p(c));
                builder.cubic_to(x1, y1, x2, y2, x, y);
            }
            kurbo::PathEl::ClosePath => builder.close(),
        }
    }
    builder.finish()
}

/// glyphon's rasterizer callback: fills the icon into an alpha mask.
pub(crate) fn rasterize(request: RasterizeCustomGlyphRequest) -> Option<RasterizedCustomGlyph> {
    let (icon, weight, rotation) = from_glyph_id(request.id)?;
    let (w, h) = (request.width as u32, request.height as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    let side = w.min(h);
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    paint.anti_alias = true;
    let transform = if rotation == 0.0 {
        // A square box (every resting icon) is drawn as is. A box stretched by the glass it
        // sits on (held buttons) stretches the icon with it, per axis, about the box's centre.
        if w == h {
            tiny_skia::Transform::identity()
        } else {
            tiny_skia::Transform::from_scale(w as f32 / side as f32, h as f32 / side as f32)
        }
    } else {
        tiny_skia::Transform::from_rotate_at(rotation, w as f32 / 2.0, h as f32 / 2.0)
    };
    let stroke = |width_units: f32, scale: f64| tiny_skia::Stroke {
        width: width_units * scale as f32,
        line_cap: tiny_skia::LineCap::Round,
        line_join: tiny_skia::LineJoin::Round,
        ..Default::default()
    };
    match icon.shape(weight) {
        Shape::Fill(glyph) => {
            let path = skia_path(glyph.d, side as f64 / PHOSPHOR_BOX as f64)?;
            let rule =
                if glyph.even_odd { tiny_skia::FillRule::EvenOdd } else { tiny_skia::FillRule::Winding };
            pixmap.fill_path(&path, &paint, rule, transform, None);
        }
        Shape::Stroke { d, width } => {
            let scale = side as f64 / CUSTOM_BOX as f64;
            let path = skia_path(d, scale)?;
            pixmap.stroke_path(&path, &paint, &stroke(width, scale), transform, None);
        }
        Shape::Solid { d, rounding } => {
            let scale = side as f64 / CUSTOM_BOX as f64;
            let path = skia_path(d, scale)?;
            pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, transform, None);
            pixmap.stroke_path(&path, &paint, &stroke(rounding, scale), transform, None);
        }
    }
    let data = pixmap.pixels().iter().map(|px| px.alpha()).collect();
    Some(RasterizedCustomGlyph { data, content_type: ContentType::Mask })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Perpendicular gap (24-unit box) between the two triangles' outlines (before the rounding
    /// stroke eats 2 * 2.2 of it) of the zoom and restore glyphs.
    const WINDOW_GLYPH_GAP: f32 = 8.79;
    /// Perpendicular distance between the two right-angle tips of the restore glyph's outlines.
    const RESTORE_TIP_GAP: f32 = 5.6;

    /// Vertices of the triangles of a window glyph path (commands M, L, H, h, l, z only).
    fn triangles(icon: Icon) -> Vec<Vec<(f32, f32)>> {
        let d = match icon.shape(IconWeight::Regular) {
            Shape::Solid { d, .. } => d,
            other => panic!("{icon:?} is not a solid glyph: {other:?}"),
        };
        let mut out = Vec::new();
        let (mut x, mut y) = (0.0f32, 0.0f32);
        let mut cur: Vec<(f32, f32)> = Vec::new();
        let mut cmd = 'M';
        let spaced: String = d
            .chars()
            .map(|c| match c {
                'a'..='z' | 'A'..='Z' => format!(" {c} "),
                '-' => " -".to_string(),
                _ => c.to_string(),
            })
            .collect();
        let mut nums: Vec<f32> = Vec::new();
        let mut apply = |cmd: char, nums: &mut Vec<f32>, cur: &mut Vec<(f32, f32)>| {
            match (cmd, nums.as_slice()) {
                ('M' | 'L', [a, b]) => (x, y) = (*a, *b),
                ('l', [a, b]) => (x, y) = (x + a, y + b),
                ('H', [a]) => x = *a,
                ('h', [a]) => x += a,
                _ => {}
            }
            if !nums.is_empty() {
                cur.push((x, y));
            }
            nums.clear();
        };
        for tok in spaced.split_whitespace() {
            if let Ok(n) = tok.parse::<f32>() {
                nums.push(n);
            } else {
                apply(cmd, &mut nums, &mut cur);
                cmd = tok.chars().next().expect("token is not empty");
                if cmd == 'z' {
                    out.push(std::mem::take(&mut cur));
                }
            }
        }
        out
    }

    /// Perpendicular gap between the two glyph triangles' facing edges: the hypotenuses (zoom)
    /// or, for restore, the right-angle tips measured along the diagonal. Plus the bbox centre.
    fn gap_and_centre(icon: Icon, tips_face: bool) -> (f32, (f32, f32)) {
        let tris = triangles(icon);
        assert_eq!(tris.len(), 2);
        let pts: Vec<_> = tris.iter().flatten().collect();
        let fold = |f: fn(&(f32, f32)) -> f32| {
            let (lo, hi) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(f(p)), a.1.max(f(p))));
            (lo + hi) / 2.0
        };
        let diag = |t: &[(f32, f32)]| {
            let corner = t
                .iter()
                .find(|a| {
                    t.iter().filter(|b| (a.0 - b.0).abs() < 1e-3 || (a.1 - b.1).abs() < 1e-3).count() == 3
                })
                .expect("a right angle");
            let hyp: Vec<_> = t.iter().filter(|p| !std::ptr::eq(*p, corner)).collect();
            (corner.0 + corner.1, hyp[0].0 + hyp[0].1)
        };
        let (c0, h0) = diag(&tris[0]);
        let (c1, h1) = diag(&tris[1]);
        let gap = if tips_face { (c0 - c1).abs() } else { (h0 - h1).abs() } / 2f32.sqrt();
        (gap, (fold(|p| p.0), fold(|p| p.1)))
    }

    #[test]
    fn window_glyph_gaps_match_and_are_centred() {
        let (zoom_gap, zoom_c) = gap_and_centre(Icon::ZoomArrows, false);
        let (restore_gap, restore_c) = gap_and_centre(Icon::RestoreArrows, true);
        assert!((zoom_gap - WINDOW_GLYPH_GAP).abs() < 0.01, "{zoom_gap}");
        assert!((restore_gap - RESTORE_TIP_GAP).abs() < 0.01, "{restore_gap}");
        for c in [zoom_c, restore_c] {
            assert!((c.0 - 12.0).abs() < 0.01 && (c.1 - 12.0).abs() < 0.01, "{c:?}");
        }
    }

    fn request(icon: Icon, weight: IconWeight, w: u16, h: u16) -> RasterizeCustomGlyphRequest {
        RasterizeCustomGlyphRequest {
            id: glyph_id(icon, weight, 0.0),
            width: w,
            height: h,
            x_bin: glyphon::cosmic_text::SubpixelBin::Zero,
            y_bin: glyphon::cosmic_text::SubpixelBin::Zero,
            scale: 1.0,
        }
    }

    fn mask(icon: Icon, w: u16, h: u16) -> Vec<u8> {
        rasterize(request(icon, IconWeight::Regular, w, h)).expect("rasterizes").data
    }

    /// Bounding box (x0, y0, x1, y1) of the pixels with alpha above a threshold.
    fn bounds(data: &[u8], w: usize) -> (usize, usize, usize, usize) {
        let mut b = (usize::MAX, usize::MAX, 0, 0);
        for (i, &a) in data.iter().enumerate() {
            if a > 40 {
                let (x, y) = (i % w, i / w);
                b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
        }
        b
    }

    /// A glyph box stretched by its glass (taller than wide) stretches the icon with it and
    /// keeps it centred in the box, instead of leaving it in the box's top-left corner.
    #[test]
    fn a_stretched_box_stretches_the_icon_about_its_centre() {
        let square = bounds(&mask(Icon::Plus, 20, 20), 20);
        let tall = bounds(&mask(Icon::Plus, 20, 30), 20);
        let (sw, sh) = (square.2 - square.0, square.3 - square.1);
        let (tw, th) = (tall.2 - tall.0, tall.3 - tall.1);
        assert!(sw.abs_diff(sh) <= 1, "a plus is square at rest");
        assert!(th as f32 > sh as f32 * 1.35 && tw.abs_diff(sw) <= 1, "stretched: {square:?} → {tall:?}");
        // Centred in the 20×30 box.
        let (cx, cy) = ((tall.0 + tall.2) as f32 / 2.0, (tall.1 + tall.3) as f32 / 2.0);
        assert!((cx - 10.0).abs() <= 1.0 && (cy - 15.0).abs() <= 1.0, "centre ({cx}, {cy})");
    }

    /// Every icon, in every weight, draws something at the sizes the chrome uses.
    #[test]
    fn every_icon_rasterizes_non_empty_at_every_size() {
        for &icon in Icon::ALL {
            for weight in IconWeight::ALL {
                let id = glyph_id(icon, weight, 0.0);
                assert_eq!(from_glyph_id(id), Some((icon, weight, 0.0)));
                for size in [16u16, 24, 32] {
                    let glyph = rasterize(request(icon, weight, size, size))
                        .unwrap_or_else(|| panic!("{icon:?} {weight:?} failed at {size}"));
                    assert_eq!(glyph.data.len(), size as usize * size as usize);
                    assert!(glyph.data.iter().any(|&a| a > 32), "{icon:?} {weight:?} is empty at {size}");
                }
            }
        }
    }

    /// Every path is valid SVG data and stays inside its box: nothing is clipped at the edge.
    #[test]
    fn every_icon_parses_and_fits_its_box() {
        use kurbo::Shape as _;
        for &icon in Icon::ALL {
            for weight in IconWeight::ALL {
                // (box side, how far the drawing spills past the path, path data)
                let (side, spill, d) = match icon.shape(weight) {
                    Shape::Fill(p) => (PHOSPHOR_BOX, 0.0, p.d),
                    Shape::Stroke { d, width } => (CUSTOM_BOX, width / 2.0, d),
                    Shape::Solid { d, rounding } => (CUSTOM_BOX, rounding / 2.0, d),
                };
                let path = kurbo::BezPath::from_svg(d).unwrap_or_else(|e| panic!("{icon:?} path: {e}"));
                let b = path.bounding_box();
                let (low, high) = (f64::from(spill) - 0.5, f64::from(side - spill) + 0.5);
                assert!(
                    b.x0 >= low && b.y0 >= low && b.x1 <= high && b.y1 <= high,
                    "{icon:?} {weight:?} leaves its box: {b:?}"
                );
            }
        }
    }

    #[test]
    fn heavier_weights_ink_more() {
        let ink = |weight| {
            let m = rasterize(request(Icon::Plus, weight, 24, 24)).expect("rasterizes").data;
            m.iter().map(|&a| a as u32).sum::<u32>()
        };
        assert!(ink(IconWeight::Bold) > ink(IconWeight::Regular) * 11 / 10);
    }

    #[test]
    fn the_cache_key_includes_weight_and_rotation() {
        let regular = glyph_id(Icon::Plus, IconWeight::Regular, 0.0);
        assert_ne!(regular, glyph_id(Icon::Plus, IconWeight::Bold, 0.0));
        assert_ne!(regular, glyph_id(Icon::Plus, IconWeight::Regular, 40.0));
        assert_eq!(regular, glyph_id(Icon::Plus, IconWeight::Regular, 0.0));
    }
}

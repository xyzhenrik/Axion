//! Writes the before/after contact sheet of the close X and the chevrons in round buttons, 4x
//! zoomed, the button's centre drawn as a red cross. Ignored: it needs
//! `ICON_SHEET=<output dir>` and `ICON_OLD=<generated.rs from before the change>`.

use axion_icons::{Icon, Weight};
use axion_kit::icons::{SUBPIXEL, rasterize, rasterize_placed};
use axion_kit::{IconCache, IconPlace};

const ZOOM: u32 = 4;
const CELL: u32 = 36;

fn skia_path(d: &str, scale: f64) -> tiny_skia::Path {
    let path = kurbo::BezPath::from_svg(d).expect("path data");
    let mut b = tiny_skia::PathBuilder::new();
    let p = |pt: kurbo::Point| ((pt.x * scale) as f32, (pt.y * scale) as f32);
    for el in path.elements() {
        match *el {
            kurbo::PathEl::MoveTo(a) => b.move_to(p(a).0, p(a).1),
            kurbo::PathEl::LineTo(a) => b.line_to(p(a).0, p(a).1),
            kurbo::PathEl::QuadTo(a, c) => b.quad_to(p(a).0, p(a).1, p(c).0, p(c).1),
            kurbo::PathEl::CurveTo(a, c, e) => b.cubic_to(p(a).0, p(a).1, p(c).0, p(c).1, p(e).0, p(e).1),
            kurbo::PathEl::ClosePath => b.close(),
        }
    }
    b.finish().expect("path")
}

fn old_mask(old: &str, icon: Icon, px: u32) -> Vec<u8> {
    if icon == Icon::X {
        return rasterize(icon, Weight::Regular, px).expect("mask");
    }
    let key = format!("(Icon::{icon:?}, Weight::Regular) => Shape::Fill(GlyphPath {{ d: \"");
    let at = old.find(&key).expect("old icon") + key.len();
    let d = &old[at..at + old[at..].find('"').expect("end")];
    let mut pm = tiny_skia::Pixmap::new(px, px).expect("pixmap");
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    paint.anti_alias = true;
    let path = skia_path(d, f64::from(px) / 256.0);
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    pm.pixels().iter().map(|p| p.alpha()).collect()
}

#[test]
#[ignore]
fn before_after_sheet() {
    let (Ok(dir), Ok(old)) = (std::env::var("ICON_SHEET"), std::env::var("ICON_OLD")) else { return };
    let old = std::fs::read_to_string(old).expect("old generated.rs");
    let icons = [Icon::X, Icon::ChevronLeft, Icon::ChevronRight, Icon::ChevronDown, Icon::ChevronUp];
    let scales = [1.25f32, 1.5];
    let (w, h) = (CELL * ZOOM * icons.len() as u32 * 2, CELL * ZOOM * scales.len() as u32);
    let mut sheet = tiny_skia::Pixmap::new(w, h).expect("sheet");
    for (row, scale) in scales.into_iter().enumerate() {
        for (i, icon) in icons.iter().enumerate() {
            // A button at a fractional position; the glyph is 14 pt.
            let centre = [CELL as f32 / 2.0 + 0.37 * scale, CELL as f32 / 2.0 + 0.61 * scale];
            let side = 14.0 * scale;
            for (col, after) in [false, true].into_iter().enumerate() {
                let px = IconCache::raster_px(side);
                let (mask, origin, width) = if after {
                    let place = IconPlace::new(centre, side);
                    let shift = place.sub.map(|s| f32::from(s) / f32::from(SUBPIXEL));
                    let pad = place.side - place.px;
                    let m = rasterize_placed(*icon, Weight::Regular, px, 0.0, shift, pad).expect("mask");
                    (m, place.origin, place.side)
                } else {
                    let o = [
                        (centre[0] - 0.5 * px as f32).round() as i32,
                        (centre[1] - 0.5 * px as f32).round() as i32,
                    ];
                    (old_mask(&old, *icon, px), o, px)
                };
                let (ox, oy) = ((i as u32 * 2 + col as u32) * CELL * ZOOM, row as u32 * CELL * ZOOM);
                for y in 0..CELL * ZOOM {
                    for x in 0..CELL * ZOOM {
                        let (tx, ty) = ((x / ZOOM) as i32 - origin[0], (y / ZOOM) as i32 - origin[1]);
                        let a = if tx >= 0 && ty >= 0 && (tx as u32) < width && (ty as u32) < width {
                            f32::from(mask[(ty as u32 * width + tx as u32) as usize]) / 255.0
                        } else {
                            0.0
                        };
                        let c = |bg: f32| (bg * (1.0 - a) + 30.0 * a) as u8;
                        let px_color =
                            tiny_skia::PremultipliedColorU8::from_rgba(c(235.0), c(235.0), c(240.0), 255)
                                .expect("px");
                        sheet.pixels_mut()[((oy + y) * w + ox + x) as usize] = px_color;
                    }
                }
                let (cx, cy) = ((centre[0] * ZOOM as f32) as u32, (centre[1] * ZOOM as f32) as u32);
                let red = tiny_skia::PremultipliedColorU8::from_rgba(230, 40, 40, 255).expect("px");
                for t in 0..CELL * ZOOM {
                    sheet.pixels_mut()[((oy + t) * w + ox + cx) as usize] = red;
                    sheet.pixels_mut()[((oy + cy) * w + ox + t) as usize] = red;
                }
            }
        }
    }
    sheet.save_png(std::path::Path::new(&dir).join("icon-centring-before-after.png")).expect("png");
}

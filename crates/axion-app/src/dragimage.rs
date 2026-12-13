//! The drag image of a downloaded file dragged out of the window: a capsule with a sheet of
//! paper and the file's name. Painted on the CPU, because the system draws it (a Wayland drag
//! icon surface, an X11 window), far from our GPU frame.

use axion_compositor::glyphon::{
    Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight,
};
use image::RgbaImage;

use crate::platform::dragout::Image;

const BORDER: f32 = 1.0;
const STRIP_PADDING: f32 = 10.0;
const STRIP_TEXT: f32 = 12.0;
const GAP: f32 = 8.0;
/// Where the pointer sits on the image, from its top-left corner.
const HOTSPOT: (f32, f32) = (14.0, 12.0);
/// The shortest image width that still lays out.
const MIN_WIDTH: f32 = 96.0;

/// The capsule's height, its file glyph and its widest.
const FILE_HEIGHT: f32 = 36.0;
const FILE_GLYPH: (f32, f32) = (13.0, 16.0);
const FILE_FOLD: f32 = 4.0;
/// The coloured file icon's side.
const FILE_ICON: f32 = 24.0;
const FILE_MAX_WIDTH: f32 = 260.0;

/// What a dragged file's capsule shows.
pub struct FileSpec<'a> {
    pub name: &'a str,
    /// The file type's coloured icon (a plain sheet of paper without one).
    pub icon: Option<&'a RgbaImage>,
    /// Buffer scale: painted at this many pixels per logical px.
    pub scale: u32,
    /// 0 (invisible) to 1 (solid).
    pub opacity: f32,
    pub dark: bool,
    pub font_family: &'a str,
}

/// The drag image of a downloaded file: a capsule with a sheet of paper and the file's name.
pub fn render_file(spec: &FileSpec, fonts: &mut FontSystem) -> Image {
    let s = spec.scale.max(1) as f32;
    let (ground, ink, dim, edge) = palette(spec.dark);
    let height = (FILE_HEIGHT * s).round() as u32;
    let pad = STRIP_PADDING * s;
    let glyph_width = if spec.icon.is_some() { FILE_ICON } else { FILE_GLYPH.0 };
    let text_x = pad + (glyph_width + GAP) * s;
    let size = STRIP_TEXT * s;
    // The capsule is as wide as the name, up to a limit.
    let room = FILE_MAX_WIDTH * s - text_x - pad;
    let width = (text_x + text_width(fonts, spec.font_family, spec.name, (size, 500)).min(room) + pad)
        .ceil()
        .max(MIN_WIDTH * s) as u32;
    let mut card =
        RgbaImage::from_fn(width, height, |_, _| image::Rgba([ground[0], ground[1], ground[2], 255]));

    let (gw, gh) = ((FILE_GLYPH.0 * s) as i32, (FILE_GLYPH.1 * s) as i32);
    if let Some(icon) = spec.icon {
        let side = (FILE_ICON * s).round() as u32;
        let icon = fit(icon, side);
        let (ix, iy) = (pad as i64, (height as i64 - side as i64) / 2);
        image::imageops::overlay(&mut card, &icon, ix, iy);
    } else {
        let (gx, gy) = (pad as i32, (height as i32 - gh) / 2);
        let fold = (FILE_FOLD * s) as i32;
        for y in 0..gh {
            for x in 0..gw {
                // The folded corner at the top right is cut off, its flap a shade darker.
                if x - (gw - fold) > y {
                    continue;
                }
                let flap = x >= gw - fold && y < fold;
                blend(&mut card, gx + x, gy + y, dim, if flap { 1.0 } else { 0.55 });
            }
        }
    }

    text(
        &mut card,
        fonts,
        &mut SwashCache::new(),
        spec.font_family,
        spec.name,
        (size, 500),
        width as f32 - text_x - pad,
        (text_x, height as f32 / 2.0),
        ink,
    );
    finish(&card, s, height as f32 / 2.0, spec.opacity.clamp(0.0, 1.0), edge)
}

fn text_width(fonts: &mut FontSystem, family: &str, text: &str, (size, weight): (f32, u16)) -> f32 {
    let mut buffer = Buffer::new(fonts, Metrics::new(size, (size * 1.25).round()));
    buffer.set_wrap(axion_compositor::glyphon::Wrap::None);
    let attrs = Attrs::new().family(Family::Name(family)).weight(Weight(weight));
    buffer.set_text(text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);
    buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
}

/// Ground, ink, dimmed ink and border of a drag image.
fn palette(dark: bool) -> ([u8; 3], [u8; 3], [u8; 3], [u8; 3]) {
    if dark {
        ([36, 36, 40], [245, 245, 247], [170, 170, 178], [255, 255, 255])
    } else {
        ([248, 248, 250], [28, 28, 30], [110, 110, 118], [0, 0, 0])
    }
}

/// Scales an icon into a `side` x `side` square, keeping its proportions.
fn fit(icon: &RgbaImage, side: u32) -> RgbaImage {
    let (w, h) = icon.dimensions();
    let side = side.max(1);
    if w == 0 || h == 0 {
        return RgbaImage::new(side, side);
    }
    let k = side as f32 / w.max(h) as f32;
    let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
    let small = image::imageops::resize(icon, nw, nh, image::imageops::FilterType::Lanczos3);
    let mut out = RgbaImage::new(side, side);
    image::imageops::overlay(&mut out, &small, ((side - nw) / 2) as i64, ((side - nh) / 2) as i64);
    out
}

/// Source-over of `rgb` with `alpha` at a pixel of an opaque card.
fn blend(card: &mut RgbaImage, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
    if x < 0 || y < 0 || x as u32 >= card.width() || y as u32 >= card.height() {
        return;
    }
    let px = card.get_pixel_mut(x as u32, y as u32);
    for (c, &s) in px.0.iter_mut().zip(rgb.iter()) {
        *c = (f32::from(*c) * (1.0 - alpha) + f32::from(s) * alpha).round() as u8;
    }
}

/// One line of `text` (`size` px, `weight`), cut with an ellipsis to `max_w`, vertically
/// centred on `at.1` and starting at `at.0`.
#[allow(clippy::too_many_arguments)]
fn text(
    card: &mut RgbaImage,
    fonts: &mut FontSystem,
    swash: &mut SwashCache,
    family: &str,
    text: &str,
    (size, weight): (f32, u16),
    max_w: f32,
    at: (f32, f32),
    rgb: [u8; 3],
) {
    let line = (size * 1.25).round();
    let mut buffer = Buffer::new(fonts, Metrics::new(size, line));
    buffer.set_wrap(axion_compositor::glyphon::Wrap::None);
    let attrs = Attrs::new().family(Family::Name(family)).weight(Weight(weight));
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut shown = text.clone();
    loop {
        buffer.set_text(&shown, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts, false);
        let width = buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max);
        if width <= max_w || shown.is_empty() {
            break;
        }
        // Cut from the end, letter by letter, until the ellipsis fits.
        let mut chars: Vec<char> = text.chars().collect();
        let keep = shown.trim_end_matches('…').chars().count().saturating_sub(1);
        chars.truncate(keep);
        shown = format!("{}…", chars.into_iter().collect::<String>().trim_end());
        if keep == 0 {
            break;
        }
    }
    let (ox, oy) = (at.0.round() as i32, (at.1 - line / 2.0).round() as i32);
    buffer.draw(fonts, swash, Color::rgb(rgb[0], rgb[1], rgb[2]), |x, y, w, h, color| {
        let alpha = f32::from(color.a()) / 255.0;
        if alpha <= 0.0 {
            return;
        }
        for dy in 0..h as i32 {
            for dx in 0..w as i32 {
                blend(card, ox + x + dx, oy + y + dy, rgb, alpha);
            }
        }
    });
}

/// Rounds the corners, draws the hairline border, applies `opacity` and converts to premultiplied
/// B, G, R, A.
fn finish(card: &RgbaImage, s: f32, radius: f32, opacity: f32, edge: [u8; 3]) -> Image {
    let (w, h) = card.dimensions();
    let border = BORDER * s;
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            // Signed distance to the rounded rectangle (negative inside), at the pixel's centre.
            let (px, py) = ((x as f32 + 0.5 - cx).abs(), (y as f32 + 0.5 - cy).abs());
            let (qx, qy) = (px - (cx - radius), py - (cy - radius));
            let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            let coverage = (0.5 - dist).clamp(0.0, 1.0);
            let ring = (1.0 - (-dist - border * 0.5).abs() / (border * 0.5 + 0.5)).clamp(0.0, 1.0);
            let p = card.get_pixel(x, y).0;
            let a = coverage * opacity;
            let mix = ring * 0.18;
            let channel = |c: u8, e: u8| (f32::from(c) * (1.0 - mix) + f32::from(e) * mix) * a;
            bgra.extend_from_slice(&[
                channel(p[2], edge[2]).round() as u8,
                channel(p[1], edge[1]).round() as u8,
                channel(p[0], edge[0]).round() as u8,
                (a * 255.0).round() as u8,
            ]);
        }
    }
    Image {
        width: w,
        height: h,
        scale: s as i32,
        bgra,
        hotspot: ((HOTSPOT.0 * s).round() as i32, (HOTSPOT.1 * s).round() as i32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_a_capsule_as_wide_as_its_name() {
        let spec = |name| FileSpec {
            name,
            icon: None,
            scale: 2,
            opacity: 1.0,
            dark: true,
            font_family: "sans-serif",
        };
        let mut fonts = FontSystem::new();
        let short = render_file(&spec("a.pdf"), &mut fonts);
        let long = render_file(&spec("a very long file name that goes on and on and on.tar.zst"), &mut fonts);
        assert_eq!(short.height, (FILE_HEIGHT * 2.0) as u32);
        assert!(short.width < long.width && long.width <= (FILE_MAX_WIDTH * 2.0).ceil() as u32);
        assert_eq!(short.bgra.len(), (short.width * short.height * 4) as usize);
        assert_eq!(short.bgra[3], 0, "the corner is round");
    }
}

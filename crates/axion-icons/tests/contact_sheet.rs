//! Renders every glyph to a PNG for judging stroke weight and optical size by eye. The sheet goes
//! to `$AXION_ICON_SHEET` or Cargo's temporary directory; it is never committed.
//!
//! Top: our own glyphs, one per row in the order of `HEROES`: regular, bold and fill large on the
//! 24-unit grid, the three at 18 px and at 36 px, then the regular next to a Phosphor neighbour.
//! Middle: the window buttons (large, then the group at 28 px and 14 px). Bottom: every icon,
//! one block per weight.

use axion_icons::{CUSTOM_BOX, Icon, PHOSPHOR_BOX, Shape, Weight};
use kurbo::{BezPath, PathEl};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// Our own toolbar glyphs, each with a Phosphor icon it has to sit next to.
const HEROES: [(Icon, Icon); 17] = [
    (Icon::Sidebar, Icon::SidebarSimple),
    (Icon::ChevronLeft, Icon::CaretLeft),
    (Icon::ChevronRight, Icon::CaretRight),
    (Icon::ChevronDown, Icon::CaretDown),
    (Icon::PageMenu, Icon::List),
    (Icon::Reader, Icon::File),
    (Icon::Reload, Icon::ArrowClockwise),
    (Icon::TabClose, Icon::X),
    (Icon::Search, Icon::MagnifyingGlass),
    (Icon::Shield, Icon::ShieldCheck),
    (Icon::DownloadCircle, Icon::Globe),
    (Icon::Share, Icon::Export),
    (Icon::Plus, Icon::Minus),
    (Icon::TabOverview, Icon::Copy),
    (Icon::PictureInPicture, Icon::Monitor),
    (Icon::GlassClear, Icon::Note),
    (Icon::GlassTinted, Icon::Gear),
];

const LIGHTS: [(Icon, [u8; 3]); 5] = [
    (Icon::WindowClose, [0xFF, 0x5F, 0x57]),
    (Icon::WindowMinimize, [0xFE, 0xBC, 0x2E]),
    (Icon::ZoomArrows, [0x28, 0xC8, 0x40]),
    (Icon::RestoreArrows, [0x28, 0xC8, 0x40]),
    (Icon::WindowPlus, [0x28, 0xC8, 0x40]),
];

fn skia_path(d: &str) -> tiny_skia::Path {
    let mut b = PathBuilder::new();
    let p = |q: kurbo::Point| (q.x as f32, q.y as f32);
    for el in BezPath::from_svg(d).expect("valid path data").elements() {
        match *el {
            PathEl::MoveTo(a) => b.move_to(p(a).0, p(a).1),
            PathEl::LineTo(a) => b.line_to(p(a).0, p(a).1),
            PathEl::QuadTo(a, c) => b.quad_to(p(a).0, p(a).1, p(c).0, p(c).1),
            PathEl::CurveTo(a, c, e) => b.cubic_to(p(a).0, p(a).1, p(c).0, p(c).1, p(e).0, p(e).1),
            PathEl::ClosePath => b.close(),
        }
    }
    b.finish().expect("a drawable path")
}

fn ink(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(r, g, b, a);
    paint
}

/// Draws one glyph into the `side`-sized square at (x, y), the way the compositor does.
fn draw(sheet: &mut Pixmap, icon: Icon, weight: Weight, [x, y, side]: [f32; 3], paint: &Paint) {
    let at = |box_side: f32| Transform::from_scale(side / box_side, side / box_side).post_translate(x, y);
    let stroke =
        |width| Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
    match icon.shape(weight) {
        Shape::Fill(g) => {
            let rule = if g.even_odd { FillRule::EvenOdd } else { FillRule::Winding };
            sheet.fill_path(&skia_path(g.d), paint, rule, at(PHOSPHOR_BOX), None);
        }
        Shape::Stroke { d, width } => {
            sheet.stroke_path(&skia_path(d), paint, &stroke(width), at(CUSTOM_BOX), None);
        }
        Shape::Solid { d, rounding } => {
            let path = skia_path(d);
            sheet.fill_path(&path, paint, FillRule::Winding, at(CUSTOM_BOX), None);
            sheet.stroke_path(&path, paint, &stroke(rounding), at(CUSTOM_BOX), None);
        }
    }
}

fn square(sheet: &mut Pixmap, [x, y, side]: [f32; 3], paint: &Paint) {
    if let Some(rect) = Rect::from_xywh(x, y, side, side) {
        sheet.fill_rect(rect, paint, Transform::identity(), None);
    }
}

/// A window button: disc with a rim about 20 % darker, then its glyph at half the diameter.
fn light(sheet: &mut Pixmap, icon: Icon, [r, g, b]: [u8; 3], [x, y, d]: [f32; 3]) {
    let circle = |radius| PathBuilder::from_circle(x + d / 2.0, y + d / 2.0, radius).expect("a circle");
    let dark = |c: u8| (f32::from(c) * 0.82) as u8;
    let none = Transform::identity();
    sheet.fill_path(&circle(d / 2.0), &ink(dark(r), dark(g), dark(b), 255), FillRule::Winding, none, None);
    sheet.fill_path(&circle(d / 2.0 - d / 28.0), &ink(r, g, b, 255), FillRule::Winding, none, None);
    // Black at 50 %, mixed up front: a Solid glyph fills and strokes, which must not add up.
    let glyph = ink(r / 2, g / 2, b / 2, 255);
    draw(sheet, icon, Weight::Regular, [x + d / 4.0, y + d / 4.0, d / 2.0], &glyph);
}

#[test]
fn contact_sheet() {
    const W: u32 = 960;
    const ROW: f32 = 112.0;
    const LIGHT_ROW: f32 = 150.0;
    const CELL: f32 = 48.0;
    let per_row = (W as f32 / CELL) as usize;
    let block = Icon::ALL.len().div_ceil(per_row) as f32 * CELL + 24.0;
    let heroes_height = HEROES.len() as f32 * ROW;
    let height = heroes_height + LIGHT_ROW + block * 3.0;
    let mut sheet = Pixmap::new(W, height as u32).expect("a pixmap");
    sheet.fill(Color::from_rgba8(246, 246, 246, 255));
    let black = ink(29, 29, 31, 255);

    for (row, &(hero, neighbour)) in HEROES.iter().enumerate() {
        let y = row as f32 * ROW + 8.0;
        for (i, weight) in Weight::ALL.into_iter().enumerate() {
            let x = 16.0 + i as f32 * 112.0;
            // The 24-unit design grid with its 18-unit live square.
            square(&mut sheet, [x, y, 96.0], &ink(255, 255, 255, 255));
            square(&mut sheet, [x + 12.0, y + 12.0, 72.0], &ink(0, 110, 255, 16));
            draw(&mut sheet, hero, weight, [x, y, 96.0], &black);
            draw(&mut sheet, hero, weight, [370.0 + i as f32 * 36.0, y + 39.0, 18.0], &black);
            draw(&mut sheet, hero, weight, [500.0 + i as f32 * 52.0, y + 30.0, 36.0], &black);
        }
        draw(&mut sheet, neighbour, Weight::Regular, [700.0, y + 30.0, 36.0], &black);
        draw(&mut sheet, hero, Weight::Regular, [744.0, y + 30.0, 36.0], &black);
        draw(&mut sheet, neighbour, Weight::Regular, [820.0, y, 96.0], &black);
    }

    let top = heroes_height + 12.0;
    for (i, &(icon, colour)) in LIGHTS.iter().enumerate() {
        light(&mut sheet, icon, colour, [16.0 + i as f32 * 128.0, top, 112.0]);
    }
    // The three-button group at real size (14 px) and for a 2x screen, at the spec's pitch.
    for (d, x0) in [(28.0f32, 690.0f32), (14.0, 860.0)] {
        for (i, &(icon, colour)) in LIGHTS.iter().take(3).enumerate() {
            light(&mut sheet, icon, colour, [x0 + i as f32 * d * 23.0 / 14.0, top + 44.0, d]);
        }
    }

    for (w, weight) in Weight::ALL.into_iter().enumerate() {
        let top = heroes_height + LIGHT_ROW + w as f32 * block;
        for (i, &icon) in Icon::ALL.iter().enumerate() {
            let x = (i % per_row) as f32 * CELL + 12.0;
            let y = top + (i / per_row) as f32 * CELL + 12.0;
            draw(&mut sheet, icon, weight, [x, y, 24.0], &black);
        }
    }

    let path = std::env::var_os("AXION_ICON_SHEET").map_or_else(
        || std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("axion-icons.png"),
        std::path::PathBuf::from,
    );
    sheet.save_png(&path).expect("writes the sheet");
}

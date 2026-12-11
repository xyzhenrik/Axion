//! What Axion's own players draw over the video besides their controls (the fullscreen player,
//! Picture in Picture), on the kit:
//!
//! - **Captions:** the cue text the bridge reads from the enabled text track (or the site's
//!   caption overlay), centred in a dark box over the bottom of the picture. Chromium's own cue
//!   rendering lives in the controls Axion hides, so it is not available there.
//! - **Cover:** sound without a picture shows the item's artwork in the middle of a black area.

use axion_compositor::Rect as Frame;
use axion_kit::{Align, ColorRole, Corner, Ink, Justify, PaintOp, TextRole, Ui};

/// Black, under the cover.
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// The text roles a caption size is matched to, largest first.
const ROLES: [TextRole; 7] = [
    TextRole::LargeTitle,
    TextRole::Title1,
    TextRole::Title2,
    TextRole::Title3,
    TextRole::Body,
    TextRole::Footnote,
    TextRole::Caption1,
];

/// How the captions look in one player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptionStyle {
    /// Text size (pt): the closest text role is used.
    pub size: f32,
    /// The widest the box gets (pt).
    pub max_width: f32,
    /// The box's bottom above the picture's bottom (pt).
    pub bottom: f32,
    /// The box's black, 0-1.
    pub opacity: f32,
    /// `media.caption_max_lines`: the last lines of a longer cue.
    pub max_lines: usize,
}

/// The text role closest to `size` pt.
fn role_for<M>(ui: &Ui<M>, size: f32) -> TextRole {
    let gap = |role: TextRole| (ui.theme().text_style(role).size - size).abs();
    ROLES.into_iter().min_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(TextRole::Body)
}

/// The cue in a dark box over the bottom of `area` (pt), one row per line.
pub fn caption_box<M>(ui: &mut Ui<M>, key: &'static str, cue: &str, area: Frame, style: CaptionStyle) {
    let lines: Vec<&str> = cue.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
        return;
    }
    let lines = &lines[lines.len().saturating_sub(style.max_lines.max(1))..];
    let t = ui.theme().theme.controls.media.clone();
    let role = role_for(ui, style.size);
    let leading = ui.theme().text_style(role).leading;
    let box_h = lines.len() as f32 * leading + 2.0 * t.caption_padding;
    let top = area.origin.y + area.size.y - style.bottom - box_h;
    ui.row(key, |ui| {
        let cue = ui
            .column("cue", |ui| {
                for (i, line) in lines.iter().enumerate() {
                    ui.row(("line", i as u32), |ui| {
                        ui.label(line).text_role(role).color(ColorRole::Label);
                    })
                    .justify(Justify::Center);
                }
            })
            .padding_x(t.caption_padding)
            .padding_y(t.caption_padding)
            .max_width(style.max_width)
            .over_media()
            .corner(Corner::Radius(t.caption_radius))
            .align(Align::Center)
            .clip();
        let node = cue.node();
        drop(cue);
        let black = Ink::Rgba([BLACK[0], BLACK[1], BLACK[2], style.opacity.clamp(0.0, 1.0)]);
        ui.paint(node, PaintOp::Fill { color: black, inset: 0.0 });
    })
    .at([area.origin.x, top])
    .width(area.size.x)
    .justify(Justify::Center);
}

/// Black over `area` (pt) with the kit image `image` (the artwork, `aspect` wide per tall) in
/// the middle, fitted into a square of `side` pt.
pub fn cover<M>(ui: &mut Ui<M>, key: &'static str, area: Frame, image: u64, side: f32, aspect: f32) {
    let radius = ui.theme().theme.controls.media.cover_radius;
    let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { 1.0 };
    let (w, h) = if aspect >= 1.0 { (side, side / aspect) } else { (side * aspect, side) };
    let ground = ui
        .row(key, |ui| {
            let art = ui.element("art").width(w).height(h).corner(Corner::Radius(radius));
            let node = art.node();
            drop(art);
            ui.paint(node, PaintOp::Image { id: image, opacity: 1.0 });
        })
        .at([area.origin.x, area.origin.y])
        .width(area.size.x)
        .height(area.size.y)
        .justify(Justify::Center);
    let node = ground.node();
    drop(ground);
    ui.paint(node, PaintOp::Fill { color: Ink::Rgba(BLACK), inset: 0.0 });
}

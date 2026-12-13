//! Reader view's options (Safari's "Aa" panel), from the page menu while Reader view is up:
//! the text size (A- / A+, eight steps), the line spacing, the column width (narrow, medium,
//! wide), the theme as colour discs, the font as a list, "Show Reader automatically" for the
//! site, and Exit Reader View.

use axion_config::{ReaderFont, ReaderTheme};
use axion_i18n::{tr, tr_mark};
use axion_kit::{Align, ColorRole, Corner, Icon, Ink, Justify, PaintOp, Sense, TextRole, Ui, Weight};
use axion_reader::Look;

use super::{Msg, ScreenMsg, check_row, content, send, separator};
use crate::browser::Browser;

const WIDTH: f32 = 290.0;
/// The theme discs (pt) and the room for the ring around the chosen one.
const DISC: f32 = 26.0;
const RING: f32 = 3.0;
/// The corner of a theme tile (disc and name) under the pointer.
const TILE_RADIUS: f32 = 6.0;
const FONTS: [(&str, ReaderFont); 4] = [
    (tr_mark("System"), ReaderFont::System),
    (tr_mark("Serif"), ReaderFont::Serif),
    (tr_mark("Sans"), ReaderFont::Sans),
    (tr_mark("Mono"), ReaderFont::Mono),
];
const THEMES: [(&str, ReaderTheme); 6] = [
    (tr_mark("Auto"), ReaderTheme::Auto),
    (tr_mark("White"), ReaderTheme::Light),
    (tr_mark("Sepia"), ReaderTheme::Sepia),
    (tr_mark("Gray"), ReaderTheme::Gray),
    (tr_mark("Dark"), ReaderTheme::Dark),
    (tr_mark("Black"), ReaderTheme::Black),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    SmallerText,
    LargerText,
    LessSpacing,
    MoreSpacing,
    /// One of the three column widths (narrow, medium, wide).
    Width(usize),
    /// Reader view opens by itself on this site.
    AutoSite(bool),
    Font(ReaderFont),
    Theme(ReaderTheme),
    Exit,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct State {
    pub look: Look,
    /// Remembered for the site (else for every site).
    pub per_site: bool,
    pub can_smaller: bool,
    pub can_larger: bool,
    pub can_less: bool,
    pub can_more: bool,
    /// The column width preset closest to the look's.
    pub width_index: usize,
    /// "Show Reader automatically" is on for the site (`None`: there is no site to remember).
    pub auto_site: Option<bool>,
}

/// The index of the preset nearest to `width`.
pub(crate) fn nearest_preset(presets: &[f32; 3], width: f32) -> usize {
    (0..3).min_by(|a, b| (presets[*a] - width).abs().total_cmp(&(presets[*b] - width).abs())).unwrap_or(1)
}

pub(super) fn state(b: &Browser) -> Option<State> {
    let view = b.active_view()?;
    let (look, per_site) = b.reader_popover_look(view);
    let r = &b.config.reader;
    Some(State {
        look,
        per_site,
        can_smaller: look.size > r.min_font_size,
        can_larger: look.size < r.max_font_size,
        can_less: look.line_height > r.min_line_height + 0.001,
        can_more: look.line_height < r.max_line_height - 0.001,
        width_index: nearest_preset(&r.width_presets, look.width),
        auto_site: b.reader_auto_site(),
    })
}

/// The colour of a theme's disc (Auto: light, its right half dark).
fn disc_color(theme: ReaderTheme) -> [f32; 4] {
    let hex = match theme {
        ReaderTheme::Light | ReaderTheme::Auto => 0xFFFFFF,
        ReaderTheme::Sepia => 0xF4ECD8,
        ReaderTheme::Gray => 0x46464A,
        ReaderTheme::Dark => 0x1E1E1E,
        ReaderTheme::Black => 0x000000,
    };
    axion_kit::rgba(axion_config::Color::rgb(hex))
}

pub(super) fn view(ui: &mut Ui<ScreenMsg>, s: &State) {
    content(ui, WIDTH, |ui| {
        ui.row("size", |ui| {
            ui.label(tr("Text size")).shrink(1.0);
            ui.spacer();
            ui.button("less")
                .label("A-")
                .enabled(s.can_smaller)
                .tooltip(tr("Smaller"))
                .on_click(ScreenMsg::Popover(Msg::Reader(Action::SmallerText)));
            ui.label(&format!("{:.0}", s.look.size)).secondary().shrink(0.0);
            ui.button("more")
                .label("A+")
                .enabled(s.can_larger)
                .tooltip(tr("Larger"))
                .on_click(ScreenMsg::Popover(Msg::Reader(Action::LargerText)));
        })
        .gap(8.0)
        .align(Align::Center);
        stepper_row(
            ui,
            "spacing",
            tr("Line spacing"),
            &format!("{:.1}", s.look.line_height),
            (s.can_less, s.can_more),
            (Action::LessSpacing, Action::MoreSpacing),
        );
        ui.row("width", |ui| {
            ui.label(tr("Column")).shrink(0.0);
            ui.spacer();
            let mut i = s.width_index;
            let labels = [tr("Narrow"), tr("Medium"), tr("Wide")];
            ui.segmented("width-choice", &mut i, &labels);
            if i != s.width_index {
                send(ui, Msg::Reader(Action::Width(i)));
            }
        })
        .gap(8.0)
        .align(Align::Center);
        separator(ui, "themes-line");
        ui.row("themes", |ui| {
            for (i, (name, theme)) in THEMES.iter().enumerate() {
                theme_disc(ui, i as u32, tr(name), *theme, s.look.theme == *theme);
            }
        })
        .justify(Justify::SpaceBetween)
        .padding_x(4.0);
        separator(ui, "fonts-line");
        ui.column("fonts", |ui| {
            for (i, (name, font)) in FONTS.iter().enumerate() {
                if check_row(ui, ("font", i as u32), tr(name), s.look.font == *font) {
                    send(ui, Msg::Reader(Action::Font(*font)));
                }
            }
        });
        separator(ui, "auto-line");
        if let Some(auto) = s.auto_site {
            ui.row("auto", |ui| {
                ui.label(tr("Show Reader automatically")).shrink(1.0);
                ui.spacer();
                let mut on = auto;
                ui.switch("switch", &mut on).compact();
                if on != auto {
                    send(ui, Msg::Reader(Action::AutoSite(on)));
                }
            })
            .gap(8.0)
            .align(Align::Center);
        }
        ui.label(if s.per_site { tr("Remembered for this site.") } else { tr("Used on every site.") })
            .text_role(TextRole::Subheadline)
            .secondary();
        ui.button("exit")
            .label(tr("Exit Reader View"))
            .fill_width()
            .on_click(ScreenMsg::Popover(Msg::Reader(Action::Exit)));
    });
}

/// `title` with [−] value [+] at the right.
fn stepper_row(
    ui: &mut Ui<ScreenMsg>,
    key: &'static str,
    title: &str,
    value: &str,
    (can_less, can_more): (bool, bool),
    (less, more): (Action, Action),
) {
    ui.row(key, |ui| {
        ui.label(title).shrink(1.0);
        ui.spacer();
        ui.button("less")
            .icon(Icon::Minus)
            .enabled(can_less)
            .tooltip(tr("Decrease"))
            .on_click(ScreenMsg::Popover(Msg::Reader(less)));
        ui.label(value).secondary().shrink(0.0);
        ui.button("more")
            .icon(Icon::Plus)
            .enabled(can_more)
            .tooltip(tr("Increase"))
            .on_click(ScreenMsg::Popover(Msg::Reader(more)));
    })
    .gap(8.0)
    .align(Align::Center);
}

/// A theme's disc with its name under it; the chosen one has an accent ring.
fn theme_disc(ui: &mut Ui<ScreenMsg>, i: u32, name: &str, theme: ReaderTheme, chosen: bool) {
    let r = ui
        .column(("theme", i), |ui| {
            let ring = ui
                .row("ring", |ui| {
                    let disc = ui.element("disc").width(DISC).height(DISC).circle().node();
                    ui.paint(disc, PaintOp::Fill { color: Ink::Rgba(disc_color(theme)), inset: 0.0 });
                    if theme == ReaderTheme::Auto {
                        // The dark half: the half-filled disc in the dark theme's colour.
                        let ink = Ink::Rgba(disc_color(ReaderTheme::Dark));
                        let icon = PaintOp::Icon {
                            icon: Icon::CircleHalf,
                            weight: Weight::Fill,
                            size: DISC,
                            color: ink,
                        };
                        ui.paint(disc, icon);
                    }
                    let line = ColorRole::Separator.into();
                    ui.paint(disc, PaintOp::Stroke { color: line, width: 1.0, inset: 0.0 });
                })
                .width(DISC + 2.0 * RING)
                .height(DISC + 2.0 * RING)
                .circle()
                .justify(Justify::Center)
                .align(Align::Center)
                .node();
            if chosen {
                let accent = ColorRole::Accent.into();
                ui.paint(ring, PaintOp::Stroke { color: accent, width: 0.7 * RING, inset: 0.0 });
            }
            let color = if chosen { ColorRole::Label } else { ColorRole::SecondaryLabel };
            ui.label(name).text_role(TextRole::Caption1).color(color);
        })
        .gap(4.0)
        .align(Align::Center)
        .sense(Sense::CLICK)
        .corner(Corner::Radius(TILE_RADIUS))
        .response();
    if r.clicked() {
        ui.send(ScreenMsg::Popover(Msg::Reader(Action::Theme(theme))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_width_preset_is_marked() {
        let presets = [560.0, 680.0, 840.0];
        assert_eq!(nearest_preset(&presets, 500.0), 0);
        assert_eq!(nearest_preset(&presets, 680.0), 1);
        assert_eq!(nearest_preset(&presets, 770.0), 2);
        assert_eq!(nearest_preset(&presets, 1000.0), 2);
    }

    #[test]
    fn every_theme_and_font_has_a_choice() {
        assert_eq!(THEMES.len(), 6);
        assert!(THEMES.iter().any(|(_, t)| *t == ReaderTheme::Black));
        assert!(FONTS.iter().any(|(_, f)| *f == ReaderFont::System));
    }
}

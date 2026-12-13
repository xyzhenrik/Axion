//! The start page's optional widgets: the Notes card (`home.show_notes`: a title and a few lines
//! that save themselves) as a glass card like the tiles, and the weather (`home.show_weather`) as
//! a small glass pill.
//!
//! The Notes card stands in a column at the right of the page in a window at least
//! `home.widgets_wide_width` wide, below the bookmarks in a narrower one. The weather pill is
//! out of that flow altogether: it is placed in a corner of the page (`home.weather_position`,
//! by [`weather_anchor`]) so the clock, the greeting, the search field and the top sites never
//! move for it, not even while the forecast loads (the pill keeps its size). Hovering or
//! clicking it opens the card with the details in the same corner.

use axion_compositor::Rect as Frame;
use axion_config::{StartPage, WeatherPosition, WeatherUnits};
use axion_i18n::tr;
use axion_kit::{Align, ColorRole, Corner, Icon, Ink, Justify, Level, PaintOp, Shine, TextRole, Ui, Weight};

use super::Msg as ScreenMsg;
use super::start_page::{Msg, State};
use crate::home::StartModel;
use crate::home::weather::{self, Kind};

/// The note being edited: the view edits these strings, the browser takes them back and saves
/// them after `home.notes_autosave_ms`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct NoteEdit {
    pub title: String,
    pub lines: Vec<String>,
    /// The line that should take the keyboard (after Return).
    pub focus: Option<usize>,
}

impl NoteEdit {
    pub fn from_text(title: &str, body: &str) -> Self {
        let mut lines: Vec<String> = body.split('\n').map(str::to_owned).collect();
        if lines.last().is_none_or(|l| !l.is_empty()) {
            lines.push(String::new());
        }
        Self { title: title.to_owned(), lines, focus: None }
    }

    /// The note's text: its lines joined, trailing empty lines dropped.
    pub fn body(&self) -> String {
        let mut lines: Vec<&str> = self.lines.iter().map(String::as_str).collect();
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// Return in line `i`: a new line below it takes the keyboard (up to `max` lines; the last
    /// line takes it again when the note is full).
    pub fn enter(&mut self, i: usize, max: usize) {
        let i = i.min(self.lines.len().saturating_sub(1));
        if self.lines.len() < max.max(1) {
            self.lines.insert(i + 1, String::new());
            self.focus = Some(i + 1);
        } else {
            self.focus = Some((i + 1).min(self.lines.len() - 1));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.title.trim().is_empty() && self.lines.iter().all(|l| l.trim().is_empty())
    }
}

/// Whether the widgets stand in the right-hand column in a page `width` wide.
pub(crate) fn is_wide(width: f32, wide_from: f32) -> bool {
    width >= wide_from
}

/// Whether the page has any widget to show.
pub(crate) fn any(model: &StartModel) -> bool {
    model.notes_show
}

/// The widgets in the page's flow: the Notes card, in a column of its own width.
pub(crate) fn cards(
    ui: &mut Ui<ScreenMsg>,
    s: &mut State,
    model: &StartModel,
    t: &axion_config::StartPage,
    width: f32,
    _column: bool,
) {
    let card_width = t.widget_width.min(width).max(1.0);
    ui.column("widgets", |ui| {
        if model.notes_show {
            notes_card(ui, &mut s.note, t, card_width, model.notes_max_lines as usize);
        }
    })
    .gap(t.widget_gap)
    .align(Align::Stretch)
    .width(card_width)
    .shrink(0.0);
}

/// The absolute place of the right-hand column in `area`.
pub(crate) fn column_origin(area: Frame, top: f32, t: &axion_config::StartPage) -> [f32; 2] {
    [area.origin.x + area.size.x - t.side_margin - t.widget_width, area.origin.y + top]
}

fn card(
    ui: &mut Ui<ScreenMsg>,
    key: &'static str,
    t: &axion_config::StartPage,
    width: f32,
    children: impl FnOnce(&mut Ui<ScreenMsg>),
) {
    ui.column(key, children)
        .width(width)
        .padding(t.widget_padding)
        .gap(t.widget_row_gap)
        .corner(Corner::Radius(t.widget_radius))
        .glass(Level::CHROME)
        .glass_appearance()
        .shine(Shine::Own)
        .align(Align::Stretch)
        .shrink(0.0);
}

fn symbol(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, size: f32) {
    let n = ui.element(key).width(size).height(size).shrink(0.0).node();
    let ink: Ink = ColorRole::Label.into();
    ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color: ink });
}

fn title_row(ui: &mut Ui<ScreenMsg>, title: &str, action: Option<(&'static str, &str, Msg)>) {
    ui.row("head", |ui| {
        ui.label(title).text_role(TextRole::Headline).grow(1.0).shrink(1.0).min_width(0.0);
        if let Some((key, text, msg)) = action {
            ui.link(key, text).on_click(ScreenMsg::Start(msg));
        }
    })
    .align(Align::Center);
}

// ---- notes ----

fn notes_card(
    ui: &mut Ui<ScreenMsg>,
    note: &mut NoteEdit,
    t: &axion_config::StartPage,
    width: f32,
    max_lines: usize,
) {
    let empty = note.is_empty();
    let focus = note.focus.take();
    card(ui, "notes", t, width, |ui| {
        title_row(ui, tr("Notes"), (!empty).then(|| ("clear", tr("Clear"), Msg::NoteClear)));
        ui.text_field("title", &mut note.title).placeholder(tr("Title")).fill_width();
        ui.column("lines", |ui| {
            let count = note.lines.len();
            for (i, line) in note.lines.iter_mut().enumerate() {
                let key = ui.parent_key().child(&("line", i as u64));
                let placeholder = if i == 0 && count == 1 { tr("Write something…") } else { "" };
                ui.text_field(("line", i as u64), line)
                    .placeholder(placeholder)
                    .on_submit(ScreenMsg::Start(Msg::NoteEnter(i)))
                    .fill_width();
                if focus == Some(i) {
                    ui.set_focus(Some(key));
                }
            }
        })
        .gap(t.widget_row_gap * 0.5)
        .align(Align::Stretch);
        let _ = max_lines;
    });
}

// ---- weather ----

fn kind_icon(kind: Kind) -> Icon {
    match kind {
        Kind::Clear => Icon::Sun,
        Kind::PartlyCloudy => Icon::CloudSun,
        Kind::Cloudy => Icon::Cloud,
        Kind::Fog => Icon::CloudFog,
        Kind::Rain => Icon::CloudRain,
        Kind::Snow => Icon::CloudSnow,
        Kind::Storm => Icon::CloudBolt,
    }
}

/// The short weekday of a forecast day ("Mon"), empty for a date that doesn't parse.
fn weekday(date: &str) -> &'static str {
    let Ok(d) = date.parse::<jiff::civil::Date>() else { return "" };
    use jiff::civil::Weekday::*;
    match d.weekday() {
        Monday => tr("Mon."),
        Tuesday => tr("Tue."),
        Wednesday => tr("Wed."),
        Thursday => tr("Thu."),
        Friday => tr("Fri."),
        Saturday => tr("Sat."),
        Sunday => tr("Sun."),
    }
}

/// The key of the weather pill's box (hovering it opens the card).
pub(crate) const WEATHER_BOX: &str = "start-weather/box";

/// Where the weather's layer puts the pill in a page: the padding of the layer (left, top, right,
/// bottom, pt) and which corner the pill hugs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Anchor {
    pub padding: [f32; 4],
    /// The pill hugs the right edge (else the left).
    pub right: bool,
    /// The pill hugs the bottom edge (else the top).
    pub bottom: bool,
}

/// The pill's place for `position`: the top corners sit level with the gear button (the top right
/// one left of it, never over it); the bottom corners stand above the Shields pill when it is
/// shown, so they never meet it however narrow the page.
pub(crate) fn weather_anchor(
    position: WeatherPosition,
    t: &StartPage,
    gear: f32,
    stats_shown: bool,
) -> Anchor {
    let top = t.gear_margin + 0.5 * (gear - t.weather_pill_height);
    let bottom = t.stats_bottom + if stats_shown { t.stats_height + t.weather_gap } else { 0.0 };
    let side = t.gear_margin;
    match position {
        WeatherPosition::TopRight => Anchor {
            padding: [0.0, top, t.gear_margin + gear + t.weather_gap, 0.0],
            right: true,
            bottom: false,
        },
        WeatherPosition::TopLeft => Anchor { padding: [side, top, 0.0, 0.0], right: false, bottom: false },
        WeatherPosition::BottomLeft => {
            Anchor { padding: [side, 0.0, 0.0, bottom], right: false, bottom: true }
        }
        WeatherPosition::BottomRight => {
            Anchor { padding: [0.0, 0.0, side, bottom], right: true, bottom: true }
        }
    }
}

/// Whether the pill shows only its symbol (a page narrower than `home.weather_compact_width`).
pub(crate) fn weather_compact(width: f32, compact_below: f32) -> bool {
    width < compact_below
}

/// The weather: a layer over the page that holds the pill (or, hovered or clicked open, the card)
/// in a corner. The layer itself takes no clicks and moves nothing.
pub(crate) fn weather(
    ui: &mut Ui<ScreenMsg>,
    s: &mut State,
    model: &StartModel,
    t: &StartPage,
    area: Frame,
    gear: f32,
) {
    let anchor = weather_anchor(model.weather.position, t, gear, model.stats.show);
    let compact = weather_compact(area.size.x, model.weather.compact_width);
    let box_key = Ui::<ScreenMsg>::key_for(WEATHER_BOX);
    let hovered = ui.state(box_key).is_some_and(|st| st.is_hovered());
    let open = s.weather_pinned || hovered;
    let view = s.weather.clone();
    let mut clicked = false;
    let layer = ui.column("start-weather", |ui| {
        let response = if open {
            weather_card(ui, view.as_ref(), model, t)
        } else {
            weather_pill(ui, view.as_ref(), model, t, compact)
        };
        clicked = response.clicked();
    });
    let mut layer = layer
        .at([area.origin.x, area.origin.y])
        .width(area.size.x)
        .height(area.size.y)
        .justify(if anchor.bottom { Justify::End } else { Justify::Start })
        .align(if anchor.right { Align::End } else { Align::Start });
    let n = layer.node();
    let [left, top, right, bottom] = anchor.padding.map(taffy::LengthPercentage::length);
    layer.ui().style_mut(n).padding = taffy::Rect { left, right, top, bottom };
    if clicked {
        s.weather_pinned = !s.weather_pinned;
    }
}

/// The glass surface of the pill and the card: one node (`WEATHER_BOX`) either way, so hovering
/// it keeps it open.
fn weather_box<'u>(
    ui: &'u mut Ui<ScreenMsg>,
    level: Level,
    children: impl FnOnce(&mut Ui<ScreenMsg>),
) -> axion_kit::Builder<'u, ScreenMsg, axion_kit::Container> {
    ui.column("box", children)
        .glass(level)
        .glass_appearance()
        .shine(Shine::Own)
        .sense(axion_kit::Sense::CLICK)
}

fn weather_pill(
    ui: &mut Ui<ScreenMsg>,
    view: Option<&weather::View>,
    model: &StartModel,
    t: &StartPage,
    compact: bool,
) -> axion_kit::Response {
    let units = model.weather.units;
    let (icon, text) = match view {
        Some(weather::View::Ready(f)) => (kind_icon(f.kind), weather::degrees(f.now, units)),
        Some(weather::View::Error(_)) => (Icon::WifiOff, "–".to_owned()),
        _ => (Icon::Cloud, "–°".to_owned()),
    };
    let ready = matches!(view, Some(weather::View::Ready(_)));
    let height = t.weather_pill_height;
    let mut b = weather_box(ui, Level::CHROME, |ui| {
        ui.row("pill", |ui| {
            symbol(ui, "icon", icon, t.forecast_icon);
            if !compact {
                let label = ui.label(&text).text_role(TextRole::Body).emphasized();
                if ready { drop(label) } else { drop(label.secondary()) }
            }
        })
        .gap(6.0)
        .align(Align::Center)
        .justify(Justify::Center);
    })
    .height(height)
    .padding_x(if compact { 0.0 } else { 14.0 })
    .align(Align::Center)
    .justify(Justify::Center)
    .shrink(0.0)
    .tooltip(tr("Weather"));
    b = if compact { b.width(height).circle() } else { b.min_width(t.weather_pill_width).capsule() };
    b.response()
}

fn weather_card(
    ui: &mut Ui<ScreenMsg>,
    view: Option<&weather::View>,
    model: &StartModel,
    t: &StartPage,
) -> axion_kit::Response {
    use axion_i18n::tr_fmt;
    let units: WeatherUnits = model.weather.units;
    // Above the Notes card it may open over: that blurs, so the two never read as one.
    weather_box(ui, Level::FLOATING, |ui| match view {
        Some(weather::View::Ready(f)) => {
            title_row(ui, &f.place, None);
            ui.row("now", |ui| {
                symbol(ui, "icon", kind_icon(f.kind), t.weather_icon);
                ui.column("text", |ui| {
                    ui.label(&weather::degrees(f.now, units)).text_role(TextRole::Title1);
                    ui.label(f.kind.name()).text_role(TextRole::Subheadline).secondary();
                })
                .gap(0.0);
            })
            .gap(t.widget_row_gap)
            .align(Align::Center);
            let detail = tr_fmt!(
                "Feels like {feels}  ·  High {high}  ·  Low {low}",
                feels = weather::degrees(f.feels, units),
                high = weather::degrees(f.high, units),
                low = weather::degrees(f.low, units)
            );
            ui.label(&detail).text_role(TextRole::Footnote).secondary().shrink(1.0);
            ui.row("days", |ui| {
                for (i, d) in f.days.iter().enumerate() {
                    ui.column(("day", i as u64), |ui| {
                        ui.label(weekday(&d.date)).text_role(TextRole::Caption1).secondary();
                        symbol(ui, "icon", kind_icon(d.kind), t.forecast_icon);
                        ui.label(&weather::degrees(d.max, units)).text_role(TextRole::Footnote);
                        ui.label(&weather::degrees(d.min, units)).text_role(TextRole::Footnote).secondary();
                    })
                    .gap(2.0)
                    .align(Align::Center)
                    .grow(1.0);
                }
            })
            .justify(Justify::SpaceBetween);
        }
        Some(weather::View::Error(message)) => {
            title_row(ui, tr("Weather"), None);
            ui.label(message).text_role(TextRole::Subheadline).secondary().shrink(1.0);
        }
        Some(weather::View::Loading) | None => {
            title_row(ui, tr("Weather"), None);
            ui.progress("loading", None).fill_width();
        }
        Some(weather::View::NeedsCity) => {
            title_row(ui, tr("Weather"), Some(("choose", tr("Choose City…"), Msg::OpenPanel)));
            ui.label(tr("Search for a city in the Customize Start Page panel."))
                .text_role(TextRole::Subheadline)
                .secondary()
                .shrink(1.0);
        }
    })
    .width(t.weather_card_width)
    .padding(t.widget_padding)
    .gap(t.widget_row_gap)
    .corner(Corner::Radius(t.widget_radius))
    .align(Align::Stretch)
    .response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_round_trips_through_its_lines() {
        let n = NoteEdit::from_text("Shopping", "milk\neggs");
        assert_eq!(n.lines, ["milk", "eggs", ""], "an empty line at the end is there to type in");
        assert_eq!(n.body(), "milk\neggs");
        let n = NoteEdit::from_text("", "");
        assert_eq!(n.lines, [""]);
        assert!(n.is_empty());
        assert_eq!(NoteEdit::from_text("t", "a\n\nb").body(), "a\n\nb");
    }

    #[test]
    fn return_adds_a_line_until_the_note_is_full() {
        let mut n = NoteEdit::from_text("", "a\nb");
        n.enter(0, 4);
        assert_eq!(n.lines, ["a", "", "b", ""]);
        assert_eq!(n.focus, Some(1));
        // Full: no new line, the next one takes the keyboard.
        n.enter(1, 4);
        assert_eq!(n.lines.len(), 4);
        assert_eq!(n.focus, Some(2));
        n.enter(3, 4);
        assert_eq!(n.focus, Some(3));
    }

    #[test]
    fn the_pill_clears_the_gear_and_the_shields_pill() {
        let t = StartPage::default();
        let gear = 40.0;
        // Top right: level with the gear, left of it.
        let a = weather_anchor(WeatherPosition::TopRight, &t, gear, true);
        assert!(a.right && !a.bottom);
        assert_eq!(a.padding[2], t.gear_margin + gear + t.weather_gap, "right of the pill: the gear");
        assert!((a.padding[1] + 0.5 * t.weather_pill_height - (t.gear_margin + 0.5 * gear)).abs() < 1e-3);
        // Top left: only the margin.
        let a = weather_anchor(WeatherPosition::TopLeft, &t, gear, true);
        assert!(!a.right && !a.bottom && a.padding[0] == t.gear_margin && a.padding[2] == 0.0);
        // Bottom corners stand above the Shields pill, or at its place without it.
        for position in [WeatherPosition::BottomLeft, WeatherPosition::BottomRight] {
            let shown = weather_anchor(position, &t, gear, true);
            let hidden = weather_anchor(position, &t, gear, false);
            assert!(shown.bottom && hidden.bottom);
            assert_eq!(hidden.padding[3], t.stats_bottom);
            assert_eq!(shown.padding[3], t.stats_bottom + t.stats_height + t.weather_gap);
        }
        // A small page shows the symbol only.
        assert!(weather_compact(639.0, 760.0) && !weather_compact(760.0, 760.0));
    }

    #[test]
    fn the_wide_layout_starts_at_its_width() {
        assert!(!is_wide(1099.0, 1100.0));
        assert!(is_wide(1100.0, 1100.0));
        assert!(is_wide(1920.0, 1100.0));
        assert!(!is_wide(640.0, 1100.0));
    }
}

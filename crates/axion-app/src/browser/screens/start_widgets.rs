//! The start page's optional widgets (`home.show_notes`, `home.show_weather`) as glass cards
//! like the tiles: a quick note (a title and a few lines that save themselves) and the weather
//! (now, and a mini forecast). In a window at least `home.widgets_wide_width` wide they stand in
//! a column at the right of the page; narrower, they wrap below the bookmarks.

use axion_compositor::Rect as Frame;
use axion_config::WeatherUnits;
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
    model.notes_show || model.weather.show
}

/// The widgets: a wrapping row of cards (narrow pages, below the lists) or a column of them.
pub(crate) fn cards(
    ui: &mut Ui<ScreenMsg>,
    s: &mut State,
    model: &StartModel,
    t: &axion_config::StartPage,
    width: f32,
    column: bool,
) {
    let card_width = t.widget_width.min(width).max(1.0);
    let build = |ui: &mut Ui<ScreenMsg>| {
        if model.weather.show {
            weather_card(ui, s.weather.as_ref(), model, t, card_width);
        }
        if model.notes_show {
            notes_card(ui, &mut s.note, t, card_width, model.notes_max_lines as usize);
        }
    };
    // Two cards stand side by side when they fit; otherwise (and in the right-hand column)
    // they stack.
    if model.weather.show && model.notes_show && !column && !stacked(model, t, width) {
        ui.row("widgets", build).gap(t.widget_gap).align(Align::Start).shrink(0.0);
    } else {
        ui.column("widgets", build).gap(t.widget_gap).align(Align::Stretch).width(card_width).shrink(0.0);
    }
}

/// Whether both cards are stacked (not side by side) in a page `width` wide.
pub(crate) fn stacked(model: &StartModel, t: &axion_config::StartPage, width: f32) -> bool {
    model.weather.show && model.notes_show && width < 2.0 * t.widget_width.min(width) + t.widget_gap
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

fn weather_card(
    ui: &mut Ui<ScreenMsg>,
    view: Option<&weather::View>,
    model: &StartModel,
    t: &axion_config::StartPage,
    width: f32,
) {
    let units: WeatherUnits = model.weather.units;
    card(ui, "weather", t, width, |ui| match view {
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
            title_row(ui, tr("Weather"), Some(("settings", tr("Settings…"), Msg::MoreSettings)));
            ui.label(tr("Type a city in Settings to see its weather."))
                .text_role(TextRole::Subheadline)
                .secondary()
                .shrink(1.0);
        }
    });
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
    fn the_wide_layout_starts_at_its_width() {
        assert!(!is_wide(1099.0, 1100.0));
        assert!(is_wide(1100.0, 1100.0));
        assert!(is_wide(1920.0, 1100.0));
        assert!(!is_wide(640.0, 1100.0));
    }
}

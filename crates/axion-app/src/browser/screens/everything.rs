//! The Search Everything panel on the kit (Ctrl+K): a popover centred near the top of the window
//! (Spotlight, Safari's Tab Search) with a search field and the sectioned results of the whole
//! index - open tabs, bookmarks, history, downloads, playlist, Settings rows and commands -
//! at most `search_everything.max_rows` rows in view, scrolling with the selection. Up/Down
//! move the selection (the field leaves them to the app), Return opens it, Esc or a click
//! outside closes. The state is `crate::search_panel`; the rows are `results.rs`.

use axion_i18n::tr;
use axion_kit::{Align, Response, TextRole, Ui};

use super::results::{Row, rows_view};
use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::search_panel::OpenHow;

/// What the panel sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// Opens the row at this position of the whole list (`None`: the selected one).
    Pick(Option<usize>),
    Closed,
}

/// The panel as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: bool,
    pub query: String,
    /// The rows in view.
    pub rows: Vec<Row>,
    /// The position in the whole list of the first row in view.
    pub first: usize,
    /// The selected row, as a position among `rows`.
    pub selected: Option<usize>,
    pub width: f32,
    /// Nothing matches (the query is not empty).
    pub none_found: bool,
}

pub(crate) fn state(b: &Browser) -> State {
    let p = &b.search_panel;
    if !p.is_open() {
        return State::default();
    }
    let visible = p.visible();
    let rows = p.rows()[visible.clone()]
        .iter()
        .map(|s| {
            let favicon = s.is_page().then(|| b.kit_favicon(&s.url)).flatten();
            let shortcut = (s.kind == crate::suggestions::Kind::Command)
                .then(|| {
                    let action = s.url.parse::<axion_config::Action>().ok()?;
                    b.keymap.chords_for(action).first().map(axion_kit::controls::menu::chord_text)
                })
                .flatten();
            Row::of(s, p.query(), favicon, shortcut)
        })
        .collect();
    State {
        open: true,
        query: p.query().to_owned(),
        rows,
        first: visible.start,
        selected: visible.contains(&p.selected()).then(|| p.selected() - visible.start),
        width: b.config.search_everything.width,
        none_found: p.rows().is_empty() && !p.query().trim().is_empty(),
    }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Everything(msg)
}

/// The panel's key.
pub(crate) const KEY: &str = "search-everything";

/// Where the panel hangs, as a fraction of the window's height from its top.
const TOP_FRACTION: f32 = 0.16;

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, window: &WindowView) {
    if !s.open {
        return;
    }
    let d = ui.theme().theme.controls.dialogs.clone();
    let margin = ui.theme().layout.margin;
    let width = s.width.min(window.size.x - 4.0 * margin).max(240.0);
    // An anchor of no size at the top centre: the popover hangs below it.
    let x = 0.5 * window.size.x;
    let y = TOP_FRACTION * window.size.y;
    ui.element("search-everything-anchor").at([x, y]).width(1.0).height(1.0);
    let anchor =
        Response { key: Ui::<ScreenMsg>::key_for("search-everything-anchor"), ..Response::default() };
    let rows = s.rows.clone();
    let (first, selected, none_found) = (s.first, s.selected, s.none_found);
    let query = &mut s.query;
    let mut open = true;
    ui.popover(KEY, &mut open, &anchor, |ui| {
        ui.column("content", |ui| {
            ui.search_field("search", query)
                .placeholder(tr("Search tabs, bookmarks, history, settings…"))
                .on_submit(send(Msg::Pick(None)))
                .fill_width();
            if none_found {
                ui.row("empty", |ui| {
                    ui.label(tr("No Results")).secondary().text_role(TextRole::Callout);
                })
                .padding_x(10.0)
                .height(d.palette_row_height);
            }
            ui.column("rows", |ui| {
                rows_view(ui, &rows, selected, move |i| send(Msg::Pick(Some(first + i))));
            })
            .align(Align::Stretch);
        })
        .width(width)
        .gap(d.line_gap)
        .align(Align::Stretch);
    })
    .arrowless();
    if !open {
        ui.send(send(Msg::Closed));
    }
}

impl Browser {
    /// The search field after a kit frame.
    pub(super) fn everything_after_kit(&mut self, s: &State) {
        if s.open && self.search_panel.is_open() {
            self.search_panel_text(&s.query);
        }
    }

    pub(super) fn everything_message(&mut self, msg: Msg) {
        match msg {
            Msg::Pick(position) => self.open_panel_row(position, OpenHow::Here),
            Msg::Closed => self.close_search_panel(),
        }
        self.kit.invalidate();
    }
}

//! The command palette on the kit (E8): a popover out of the address field (Spotlight-like) with
//! a search field and the matching commands, their group and their shortcut written the macOS
//! way. Up/Down move the selection (the field leaves them to the app), Return runs it, Esc or a
//! click outside closes. The commands and the fuzzy filter are `crate::palette`.

use axion_i18n::tr;
use axion_kit::controls::menu::chord_text;
use axion_kit::{Align, Response, TextRole, Ui};

use super::{Browser, Msg as ScreenMsg, WindowView};

/// What the palette sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// Runs the command at this position of the filtered list (`None`: the selected one).
    Run(Option<usize>),
    Closed,
}

/// A row as shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub position: usize,
    pub name: String,
    pub group: String,
    pub shortcut: Option<String>,
    pub selected: bool,
}

/// The palette as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: bool,
    pub query: String,
    pub rows: Vec<Row>,
}

pub(crate) fn state(b: &Browser) -> State {
    let p = &b.palette;
    if !p.is_open() {
        return State::default();
    }
    let shortcuts = p.show_shortcuts();
    State {
        open: true,
        query: p.query().to_owned(),
        rows: p
            .visible()
            .map(|(position, c, selected)| Row {
                position,
                name: c.name.clone(),
                group: c.group.clone(),
                shortcut: c.shortcut.as_ref().filter(|_| shortcuts).map(chord_text),
                selected,
            })
            .collect(),
    }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Palette(msg)
}

/// The palette's key.
pub(crate) const KEY: &str = "command-palette";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    if !s.open {
        return;
    }
    let anchor = Ui::<ScreenMsg>::key_for(super::toolbar::ADDRESS);
    if ui.rect_of(anchor).is_none() {
        return;
    }
    let d = ui.theme().theme.controls.dialogs.clone();
    let width = d.palette_width;
    let rows = s.rows.clone();
    let query = &mut s.query;
    let anchor = Response { key: anchor, ..Response::default() };
    let mut open = true;
    ui.popover(KEY, &mut open, &anchor, |ui| {
        ui.column("content", |ui| {
            ui.search_field("search", query)
                .placeholder(tr("Search commands"))
                .on_submit(send(Msg::Run(None)))
                .fill_width();
            ui.list("rows", |ui| {
                if rows.is_empty() {
                    ui.row("empty", |ui| {
                        ui.label(tr("No matching commands")).secondary();
                    });
                }
                for row in &rows {
                    ui.list_row(("row", row.position), |ui| {
                        ui.label(&row.name).shrink(1.0);
                        ui.label(&row.group).text_role(TextRole::Subheadline).secondary().shrink(1.0);
                        ui.spacer();
                        if let Some(keys) = &row.shortcut {
                            ui.label(keys).secondary();
                        }
                    })
                    .min_height(d.palette_row_height)
                    .selected(row.selected)
                    .on_click(send(Msg::Run(Some(row.position))));
                }
            });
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
    pub(super) fn palette_after_kit(&mut self, s: &State) {
        if s.open && self.palette.is_open() {
            self.palette.set_query(&s.query);
        }
    }

    pub(super) fn palette_message(&mut self, msg: Msg) {
        match msg {
            Msg::Run(position) => self.run_palette_command(position),
            Msg::Closed => self.close_palette(),
        }
        self.kit.invalidate();
    }
}

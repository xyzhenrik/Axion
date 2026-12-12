//! The tab groups popover, from the tab group capsule in the toolbar (Safari's tab group
//! button): the tab sets (the tabs outside every group and each group, the shown one
//! checked, its icon in its colour, its tab count at the right), then "New Tab Group", "New Tab Group with This Tab",
//! "New Window", "New Private Window" and "New Private Tab".

use axion_config::Action as KeyAction;
use axion_i18n::{tr, tr_n};
use axion_kit::{ColorRole, Icon, Ink, PaintOp, Ui, Weight};

use super::{Msg, ROW_GLYPH, ScreenMsg, separator};
use crate::browser::Browser;

const WIDTH: f32 = 260.0;

/// A tab group row.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Group {
    pub id: u32,
    pub name: String,
    pub tabs: usize,
    pub icon: Icon,
    pub color: axion_config::Color,
}

/// What the popover shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The tabs outside every group.
    pub loose: usize,
    pub groups: Vec<Group>,
    /// The tab set shown (`None`: the tabs outside every group).
    pub current: Option<u32>,
    /// "New Tab Group with This Tab" is offered.
    pub can_group: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Shows this tab set (`None`: the tabs outside every group).
    Show(Option<u32>),
    /// "New Tab Group" (`true`: with the shown tab).
    New(bool),
    NewWindow,
    NewPrivateWindow,
    NewPrivateTab,
}

pub(super) fn state(b: &Browser) -> State {
    State {
        loose: b.tabs.set_tabs(None).len(),
        groups: b
            .tabs
            .groups()
            .iter()
            .map(|g| Group {
                id: g.id,
                name: crate::chrome::group_title(g),
                tabs: b.tabs.set_tabs(Some(g.id)).len(),
                icon: g.icon.icon(),
                color: g.color.color(),
            })
            .collect(),
        current: b.tabs.current_set(),
        can_group: !b.private_mode && b.tabs.active().is_some_and(|t| !t.pinned),
    }
}

pub(super) fn view(ui: &mut Ui<ScreenMsg>, s: &State) {
    let send = |a: Action| ScreenMsg::Popover(Msg::TabGroups(a));
    ui.column("content", |ui| {
        ui.list("sets", |ui| {
            let label = tr_n("{n} Tab", "{n} Tabs", s.loose);
            let lead = Some((Icon::TabOverview, ColorRole::SecondaryLabel.into()));
            row(ui, "loose", lead, &label, None, s.current.is_none(), send(Action::Show(None)));
            for g in &s.groups {
                let key = ("group", u64::from(g.id));
                let ink = Ink::Rgba(axion_kit::rgba(g.color));
                let shown = s.current == Some(g.id);
                row(
                    ui,
                    key,
                    Some((g.icon, ink)),
                    &g.name,
                    Some(g.tabs),
                    shown,
                    send(Action::Show(Some(g.id))),
                );
            }
        });
        separator(ui, "line");
        ui.list("new", |ui| {
            row(ui, "new-group", None, tr("New Tab Group"), None, false, send(Action::New(false)));
            if s.can_group {
                let title = tr("New Tab Group with This Tab");
                row(ui, "new-group-tab", None, title, None, false, send(Action::New(true)));
            }
        });
        separator(ui, "line-2");
        ui.list("windows", |ui| {
            row(ui, "new-window", None, tr("New Window"), None, false, send(Action::NewWindow));
            row(
                ui,
                "new-private-window",
                None,
                tr("New Private Window"),
                None,
                false,
                send(Action::NewPrivateWindow),
            );
            row(ui, "new-private-tab", None, tr("New Private Tab"), None, false, send(Action::NewPrivateTab));
        });
    })
    .width(WIDTH)
    .align(axion_kit::Align::Stretch);
}

/// One row: the checkmark's room, the set's icon (room for it on the other rows, so the titles
/// line up), the title, and the tab count at the right.
fn row(
    ui: &mut Ui<ScreenMsg>,
    key: impl axion_kit::IntoKey,
    lead: Option<(Icon, Ink)>,
    title: &str,
    count: Option<usize>,
    checked: bool,
    msg: ScreenMsg,
) {
    ui.list_row(key, |ui| {
        let n = ui.element("check").width(ROW_GLYPH).height(ROW_GLYPH).shrink(0.0).node();
        if checked {
            let ink: Ink = ColorRole::Accent.into();
            ui.paint(
                n,
                PaintOp::Icon { icon: Icon::Check, weight: Weight::Bold, size: ROW_GLYPH, color: ink },
            );
        }
        let n = ui.element("icon").width(ROW_GLYPH).height(ROW_GLYPH).shrink(0.0).node();
        if let Some((icon, color)) = lead {
            ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size: ROW_GLYPH, color });
        }
        ui.label(title).shrink(1.0);
        if let Some(count) = count {
            ui.spacer();
            ui.label(&count.to_string()).secondary().shrink(0.0);
        }
    })
    .on_click(msg);
}

impl Browser {
    /// A click in the tab groups popover.
    pub(super) fn tab_groups_action(&mut self, action: Action) {
        self.close_popovers();
        match action {
            Action::Show(set) => self.show_tab_set(set),
            Action::New(with_tab) => {
                let view = if with_tab { self.active_view() } else { None };
                self.open_group_sheet(crate::group_sheet::GroupSheetPurpose::New(view));
            }
            Action::NewWindow => self.run(KeyAction::NewWindow),
            Action::NewPrivateWindow => self.run(KeyAction::NewPrivateWindow),
            Action::NewPrivateTab => self.run(KeyAction::NewPrivateTab),
        }
    }
}

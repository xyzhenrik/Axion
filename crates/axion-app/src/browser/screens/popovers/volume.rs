//! The tab's media popover, from the speaker in the address field of a tab that plays sound,
//! is muted or has a player with something to choose (and, from the `media_menu` key, hanging
//! from the top of the window while the toolbar is hidden). A slider for the tab's volume with
//! the speaker's mute toggle beside it, and below it one row per function the page's own
//! player offers: Quality, Captions, Audio and Speed, each showing its current choice. A row
//! opens that function's list (the rows the fullscreen player's menus list, see
//! `crate::player::menu_rows`); choosing one sends it through the media bridge and returns to
//! the first page. The slider drives every media element of the page through the bridge
//! (`axion_media::Command::page_volume`).

use axion_i18n::tr;
use axion_kit::{Align, ColorRole, Icon, Ui};

use super::{Kind, Msg, ScreenMsg, check_row, content, nav_row, send, separator};
use crate::browser::Browser;
use crate::player::{MenuKind, MenuRow};

const WIDTH: f32 = 260.0;
/// The most rows of a list.
const MAX_CHOICES: usize = 40;

/// What a click in the popover asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    /// Mute or unmute the tab.
    Mute,
    /// The slider moved (0–1).
    Volume(f32),
    /// Open the list of a function.
    Open(MenuKind),
    /// Back from a list to the first page.
    Back,
    /// Choose row `n` of the open list.
    Choose(usize),
}

/// A function the page's player offers, with what it is set to now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub kind: MenuKind,
    pub value: String,
}

/// What the popover shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct State {
    /// 0-1.
    pub volume: f32,
    pub muted: bool,
    /// The functions the player offers (first page).
    pub entries: Vec<Entry>,
    /// The open list's function and its rows (`None`: the first page).
    pub list: Option<(MenuKind, Vec<MenuRow>)>,
}

fn icon_of(kind: MenuKind) -> Icon {
    match kind {
        MenuKind::Quality => Icon::Settings,
        MenuKind::Captions => Icon::Captions,
        MenuKind::Audio => Icon::Media,
        MenuKind::Speed => Icon::Gauge,
    }
}

fn percent(volume: f32) -> String {
    format!("{}%", (volume.clamp(0.0, 1.0) * 100.0).round() as u32)
}

pub(super) fn view(ui: &mut Ui<ScreenMsg>, s: &State) {
    content(ui, WIDTH, |ui| match &s.list {
        None => {
            ui.row("volume", |ui| {
                let (icon, tip) = if s.muted || s.volume <= 0.0 {
                    (Icon::Muted, tr("Unmute Tab"))
                } else {
                    (Icon::Volume, tr("Mute Tab"))
                };
                ui.button("mute")
                    .icon(icon)
                    .borderless()
                    .tooltip(tip)
                    .on_click(ScreenMsg::Popover(Msg::Volume(Action::Mute)));
                let mut value = if s.muted { 0.0 } else { s.volume };
                let before = value;
                ui.slider("slider", &mut value, 0.0..=1.0).grow(1.0);
                if value != before {
                    send(ui, Msg::Volume(Action::Volume(value)));
                }
                let shown = if s.muted { 0.0 } else { s.volume };
                ui.label(&percent(shown)).secondary().width(40.0);
            })
            .gap(8.0)
            .align(Align::Center);
            if !s.entries.is_empty() {
                separator(ui, "entries-line");
                ui.column("entries", |ui| {
                    for entry in &s.entries {
                        let icon = Some((icon_of(entry.kind), ColorRole::Label.into()));
                        let key = ("entry", entry.kind as u32);
                        if nav_row(ui, key, icon, entry.kind.short_title(), Some(&entry.value)) {
                            send(ui, Msg::Volume(Action::Open(entry.kind)));
                        }
                    }
                });
            }
        }
        Some((kind, rows)) => {
            let back = ui
                .list_row("back", |ui| {
                    ui.icon(Icon::ChevronLeft).color(ColorRole::SecondaryLabel);
                    ui.label(kind.title()).emphasized();
                })
                .response();
            if back.clicked() {
                send(ui, Msg::Volume(Action::Back));
            }
            separator(ui, "list-line");
            ui.column("choices", |ui| {
                for (i, row) in rows.iter().take(MAX_CHOICES).enumerate() {
                    if check_row(ui, ("choice", i as u32), &row.label, row.checked) {
                        send(ui, Msg::Volume(Action::Choose(i)));
                    }
                }
            });
        }
    });
}

impl Browser {
    /// A click in the media popover (from the speaker, or the overlay).
    pub(super) fn volume_popover_action(&mut self, action: Action) {
        match action {
            Action::Mute => self.mute_active_tab(),
            Action::Volume(value) => self.set_tab_volume(value),
            Action::Open(kind) => self.popovers.volume_menu = Some(kind),
            Action::Back => self.popovers.volume_menu = None,
            Action::Choose(n) => {
                let kind = self.popovers.volume_menu.take();
                let chosen = kind
                    .and_then(|k| self.tab_media_state(Some(k)))
                    .and_then(|s| s.list.and_then(|(_, rows)| rows.get(n).map(|r| r.action)));
                let target = self.tabs.active().and_then(|t| {
                    let player = t.media.as_ref()?.primary()?;
                    Some((t.view, player.id.clone()))
                });
                if let (Some(action), Some((view, id))) = (chosen, target) {
                    self.media_command(view, &axion_media::Command::new(&id, action));
                }
            }
        }
        self.kit.invalidate();
    }

    /// Whether the media popover (either one) is open.
    pub(crate) fn volume_popover_open(&self) -> bool {
        self.popover_open(Kind::Volume) || self.popover_open(Kind::MediaOverlay)
    }
}

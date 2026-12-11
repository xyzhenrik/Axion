//! The network chip's popover (in the address field): the route of the current site. Its
//! primary action is "Use <connection> for this session" (every tab through one connection
//! until it is switched off); below it the route for the site (the default, direct, or a
//! connection).

use axion_i18n::{tr, tr_fmt};
use axion_kit::{ColorRole, Icon, Ink, Ui};

use super::{Msg, ScreenMsg, check_row, content, green, header, note, red, send, separator};
use crate::network::ChipState;

const WIDTH: f32 = 300.0;
/// Most connections offered for a session route.
pub(crate) const MAX_SESSION: usize = 7;
/// Most connections the popover lists.
const MAX_CHOICES: usize = 8;

/// What the popover shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NetworkInfo {
    /// The site the choice is for (a registrable domain).
    pub site: String,
    pub state: ChipState,
    /// "Connected via Work VPN".
    pub title: String,
    /// The status line under it.
    pub detail: String,
    /// The default first (no rule for the site), then direct, then the connections: label and
    /// whether it is the route now.
    pub choices: Vec<(String, bool)>,
    /// A rule for this site exists (the note says so).
    pub has_rule: bool,
    /// The connection of the active session route, if there is one.
    pub session_active: Option<String>,
    /// Connections that can be used for the session: the first is the primary action, the
    /// rest are listed under it (while a session route is on, these switch to another one).
    pub session_offers: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// The choice at this index (0 = the default, 1 = direct, then the connections).
    Choose(usize),
    /// Use the i-th offered connection for the whole session.
    SessionOn(usize),
    /// Switch the session route off; the normal routes come back.
    SessionOff,
    OpenSettings,
}

pub(super) fn view(ui: &mut Ui<ScreenMsg>, info: &NetworkInfo) {
    content(ui, WIDTH, |ui| {
        let (icon, ink): (Icon, Ink) = match info.state {
            ChipState::Up => (Icon::Network, green()),
            ChipState::Connecting => (Icon::Network, ColorRole::Accent.into()),
            ChipState::Down => (Icon::WifiOff, red()),
            ChipState::Bypassed => (Icon::GlobeLock, ColorRole::SecondaryLabel.into()),
        };
        header(ui, icon, ink, &info.title, Some(&info.detail));
        // The session route: the primary action.
        if let Some(name) = &info.session_active {
            note(
                ui,
                &tr_fmt!(
                    "Session route: every tab goes through {name} until you switch it off. Site routes are set aside meanwhile.",
                    name = name
                ),
            );
            ui.button("session-off")
                .label(&tr_fmt!("Stop using {name} for this session", name = name))
                .default_button()
                .fill_width()
                .on_click(ScreenMsg::Popover(Msg::Network(Action::SessionOff)));
        }
        for (i, name) in info.session_offers.iter().take(MAX_SESSION).enumerate() {
            let b = ui
                .button(("session", i as u32))
                .label(&tr_fmt!("Use {name} for this session", name = name))
                .fill_width();
            let b = if i == 0 && info.session_active.is_none() { b.default_button() } else { b };
            b.on_click(ScreenMsg::Popover(Msg::Network(Action::SessionOn(i))));
        }
        // The route of this site, as long as no session route sets site routes aside.
        if info.session_active.is_none() {
            separator(ui, "routes-line");
            note(ui, &tr_fmt!("Route for {site}", site = info.site));
            ui.column("routes", |ui| {
                for (i, (label, selected)) in info.choices.iter().take(MAX_CHOICES).enumerate() {
                    if check_row(ui, ("route", i as u32), label, *selected) {
                        send(ui, Msg::Network(Action::Choose(i)));
                    }
                }
            });
            note(
                ui,
                if info.has_rule {
                    tr("This site has its own route. Choose Default to remove it.")
                } else {
                    tr("Applies to this site and its subdomains, and is saved in the network settings.")
                },
            );
        }
        separator(ui, "footer-line");
        ui.row("footer", |ui| {
            ui.spacer();
            ui.link("settings", tr("Network settings…"))
                .on_click(ScreenMsg::Popover(Msg::Network(Action::OpenSettings)));
        });
    });
}

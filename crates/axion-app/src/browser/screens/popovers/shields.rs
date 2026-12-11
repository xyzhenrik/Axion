//! Shields, in Safari's Privacy Report slot left of the address field: what was blocked on the
//! page, the site's level (Off / Standard / Aggressive), the connection (leading to page info)
//! and the total.

use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::{ColorRole, Icon, Ink, TextRole, Ui};
use axion_shields::Level;

use super::{Kind, Msg, ScreenMsg, content, green, header, nav_row, note, send, separator};
use crate::browser::Browser;

const WIDTH: f32 = 300.0;
const LEVELS: [(&str, Level); 3] = [
    (tr_mark("Off"), Level::Off),
    (tr_mark("Standard"), Level::Standard),
    (tr_mark("Aggressive"), Level::Aggressive),
];

/// What Shields know about the page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ShieldsInfo {
    pub host: String,
    pub level: Level,
    pub blocked_here: u32,
    pub blocked_total: u64,
    /// Filter lists are still downloading.
    pub lists_loading: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct State {
    pub info: ShieldsInfo,
    /// The connection's symbol, colour and words (`None`: no page from the web).
    pub connection: Option<(Icon, Ink, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    SetLevel(Level),
    OpenSettings,
    /// The connection row: page info.
    PageInfo,
}

pub(super) fn view(ui: &mut Ui<ScreenMsg>, s: &State) {
    let info = &s.info;
    let active = info.level != Level::Off;
    content(ui, WIDTH, |ui| {
        let (ink, status) = if active {
            (green(), tr("Shields are up"))
        } else {
            (Ink::from(ColorRole::SecondaryLabel), tr("Shields are down for this site"))
        };
        header(ui, Icon::Shield, ink, &info.host, Some(status));
        separator(ui, "top");
        ui.column("count", |ui| {
            let count = if active { info.blocked_here.to_string() } else { "–".into() };
            ui.label(&count).text_role(TextRole::LargeTitle);
            let what = if info.lists_loading && active {
                tr("trackers and ads blocked · lists loading")
            } else {
                tr("trackers and ads blocked on this page")
            };
            note(ui, what);
        });
        let labels: Vec<&str> = LEVELS.iter().map(|(name, _)| tr(name)).collect();
        let current = LEVELS.iter().position(|(_, l)| *l == info.level).unwrap_or(1);
        let mut chosen = current;
        ui.segmented("level", &mut chosen, &labels).fill_width();
        if chosen != current {
            send(ui, Msg::Shields(Action::SetLevel(LEVELS[chosen].1)));
        }
        note(
            ui,
            match info.level {
                Level::Off => tr("Nothing is blocked on this site."),
                Level::Standard => tr("Blocks third-party ads, trackers and ad popups."),
                Level::Aggressive => tr("Also first-party ads and redirects without a click."),
            },
        );
        if let Some((icon, ink, words)) = &s.connection {
            separator(ui, "connection-line");
            if nav_row(ui, "connection", Some((*icon, *ink)), words, None) {
                send(ui, Msg::Shields(Action::PageInfo));
            }
        }
        separator(ui, "bottom");
        ui.row("footer", |ui| {
            let total = tr_fmt!("{count} blocked in total", count = group_thousands(info.blocked_total));
            ui.label(&total).text_role(TextRole::Subheadline).secondary().shrink(1.0);
            ui.spacer();
            ui.link("settings", tr("Shields Settings…"))
                .on_click(ScreenMsg::Popover(Msg::Shields(Action::OpenSettings)));
        })
        .align(axion_kit::Align::Center);
    });
}

impl Browser {
    pub(in crate::browser) fn shields_info(&self) -> Option<ShieldsInfo> {
        let tab = self.tabs.active()?;
        Some(ShieldsInfo {
            host: crate::url::display_host(&tab.url),
            level: self.shields.level(&tab.url),
            blocked_here: tab.blocked,
            blocked_total: self.shields.total(),
            lists_loading: !self.shields.is_ready(),
        })
    }

    pub(super) fn shields_action(&mut self, action: Action) {
        match action {
            Action::SetLevel(level) => self.set_shields_level(level),
            Action::OpenSettings => {
                self.close_popover(Kind::Shields);
                self.open_settings_at(crate::settings::Category::Shields);
            }
            Action::PageInfo => self.open_page_info_from(Kind::Shields),
        }
    }
}

/// 1234567 → "1,234,567".
fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1234567), "1,234,567");
    }
}

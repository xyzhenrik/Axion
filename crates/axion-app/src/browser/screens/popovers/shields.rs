//! Shields, in Safari's Privacy Report slot left of the address field: a badge with the number
//! of blocked requests, the site and what was blocked on this page, the list of blocked hosts
//! under a disclosure row, then our own controls as plain rows: the site's level (Off /
//! Standard / Aggressive), the connection (leading to page info) and Shields settings. The (i)
//! button explains what the level blocks and shows the total. Flat text rows and hairlines, no
//! boxes.

use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::{Align, ColorRole, ControlSize, Icon, Ink, Justify, PaintOp, TextRole, Ui, Weight};
use axion_shields::Level;

use super::{Kind, Msg, ScreenMsg, check_row, content, green, nav_row, note, send, separator};
use crate::browser::Browser;

const WIDTH: f32 = 320.0;
/// The badge's size (pt).
const BADGE: f32 = 38.0;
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
    /// The hosts blocked on this page with their counts, first seen first (bounded by
    /// `shields.page_list_max`).
    pub hosts: Vec<(String, u32)>,
    /// Filter lists are still downloading.
    pub lists_loading: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct State {
    pub info: ShieldsInfo,
    /// The connection's symbol, colour and words (`None`: no page from the web).
    pub connection: Option<(Icon, Ink, String)>,
    /// The "Trackers on This Webpage" list is unfolded.
    pub list_open: bool,
    /// The (i) button's explanation is shown.
    pub details_open: bool,
    /// Rows of the list shown before it scrolls (`shields.popover_list_rows`).
    pub list_rows: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    SetLevel(Level),
    OpenSettings,
    /// The connection row: page info.
    PageInfo,
    /// Folds or unfolds the list of blocked hosts.
    ToggleList,
    /// Shows or hides the (i) explanation.
    ToggleDetails,
}

pub(super) fn view(ui: &mut Ui<ScreenMsg>, s: &State) {
    let info = &s.info;
    let active = info.level != Level::Off;
    content(ui, WIDTH, |ui| {
        header(ui, s, active);
        if s.details_open {
            note(
                ui,
                match info.level {
                    Level::Off => tr("Nothing is blocked on this site."),
                    Level::Standard => tr("Blocks third-party ads, trackers and ad popups."),
                    Level::Aggressive => tr("Also first-party ads and redirects without a click."),
                },
            );
            let total = tr_fmt!("{count} blocked in total", count = group_thousands(info.blocked_total));
            note(ui, &total);
        }
        if active {
            separator(ui, "list-line");
            tracker_list(ui, s);
        }
        separator(ui, "level-line");
        ui.label(tr("Shields on This Website")).text_role(TextRole::Subheadline).secondary();
        for (i, (name, level)) in LEVELS.iter().enumerate() {
            if check_row(ui, ("level", i), tr(name), *level == info.level) && *level != info.level {
                send(ui, Msg::Shields(Action::SetLevel(*level)));
            }
        }
        separator(ui, "bottom");
        if let Some((icon, ink, words)) = &s.connection
            && nav_row(ui, "connection", Some((*icon, *ink)), words, None)
        {
            send(ui, Msg::Shields(Action::PageInfo));
        }
        if nav_row(ui, "settings", None, tr("Shields Settings…"), None) {
            send(ui, Msg::Shields(Action::OpenSettings));
        }
    });
}

/// The badge (a green shield with the count), the site and what was blocked, and (i).
fn header(ui: &mut Ui<ScreenMsg>, s: &State, active: bool) {
    let info = &s.info;
    ui.row("header", |ui| {
        let (weight, ink) = if active {
            (Weight::Fill, green())
        } else {
            (Weight::Regular, Ink::from(ColorRole::SecondaryLabel))
        };
        let badge = ui
            .column("badge", |ui| {
                if active {
                    ui.label(&info.blocked_here.to_string())
                        .text_role(TextRole::Subheadline)
                        .emphasized()
                        .color(ColorRole::OnAccent);
                }
            })
            .width(BADGE)
            .height(BADGE)
            .shrink(0.0)
            .align(Align::Center)
            .justify(Justify::Center)
            .node();
        ui.paint(badge, PaintOp::Icon { icon: Icon::Shield, weight, size: BADGE, color: ink });
        ui.column("titles", |ui| {
            ui.label(&info.host).text_role(TextRole::Headline).shrink(1.0);
            let what = if !active {
                tr("Shields are down for this site").to_owned()
            } else if info.lists_loading {
                tr("trackers and ads blocked · lists loading").to_owned()
            } else if info.blocked_here == 1 {
                tr("1 tracker or ad blocked on this page").to_owned()
            } else {
                tr_fmt!("{count} trackers and ads blocked on this page", count = info.blocked_here)
            };
            note(ui, &what);
        })
        .gap(1.0)
        .grow(1.0)
        .shrink(1.0)
        .min_width(0.0);
        ui.button("info")
            .icon(Icon::Info)
            .borderless()
            .size(ControlSize::Small)
            .tooltip(tr("What Shields Block"))
            .on_click(ScreenMsg::Popover(Msg::Shields(Action::ToggleDetails)));
    })
    .gap(10.0)
    .align(Align::Center);
}

/// The disclosure row "Trackers on This Webpage" and, unfolded, the blocked hosts one per row
/// between hairlines (scrolling past `list_rows`).
fn tracker_list(ui: &mut Ui<ScreenMsg>, s: &State) {
    let chevron = if s.list_open { Icon::ChevronDown } else { Icon::ChevronRight };
    let clicked = ui
        .list_row("disclosure", |ui| {
            ui.icon(chevron).color(ColorRole::TertiaryLabel);
            ui.label(tr("Trackers on This Webpage")).text_role(TextRole::Subheadline).secondary().shrink(1.0);
        })
        .clicked();
    if clicked {
        send(ui, Msg::Shields(Action::ToggleList));
    }
    if !s.list_open {
        return;
    }
    let hosts = &s.info.hosts;
    if hosts.is_empty() {
        note(ui, tr("Nothing blocked on this page yet."));
        return;
    }
    let theme = ui.theme().theme.clone();
    let row_height = theme.controls.list.row_height;
    let line = theme.controls.menu.separator_width;
    let visible = hosts.len().min(s.list_rows.max(1) as usize) as f32;
    ui.scroll_view("hosts", |ui| {
        for (i, (host, count)) in hosts.iter().enumerate() {
            if i > 0 {
                separator(ui, ("line", i));
            }
            ui.row(("host", i), |ui| {
                ui.label(host).shrink(1.0);
                ui.spacer();
                if *count > 1 {
                    ui.label(&count.to_string()).secondary().shrink(0.0);
                }
            })
            .height(row_height)
            .padding_x(theme.controls.list.row_padding_x)
            .align(Align::Center);
        }
    })
    .height(visible * row_height + (visible - 1.0).max(0.0) * line);
}

impl Browser {
    pub(in crate::browser) fn shields_info(&self) -> Option<ShieldsInfo> {
        let tab = self.tabs.active()?;
        Some(ShieldsInfo {
            host: crate::url::display_host(&tab.url),
            level: self.shields.level(&tab.url),
            blocked_here: tab.blocked,
            blocked_total: self.shields.total(),
            hosts: tab.blocked_hosts.clone(),
            lists_loading: !self.shields.is_ready(),
        })
    }

    pub(super) fn shields_state(&self, info: ShieldsInfo, connection: Option<(Icon, Ink, String)>) -> State {
        State {
            info,
            connection,
            list_open: !self.popovers.shields_list_folded,
            details_open: self.popovers.shields_details,
            list_rows: self.config.shields.popover_list_rows,
        }
    }

    pub(super) fn shields_action(&mut self, action: Action) {
        match action {
            Action::SetLevel(level) => self.set_shields_level(level),
            Action::OpenSettings => {
                self.close_popover(Kind::Shields);
                self.open_settings_at(crate::settings::Category::Shields);
            }
            Action::PageInfo => self.open_page_info_from(Kind::Shields),
            Action::ToggleList => {
                self.popovers.shields_list_folded = !self.popovers.shields_list_folded;
                self.kit.invalidate();
            }
            Action::ToggleDetails => {
                self.popovers.shields_details = !self.popovers.shields_details;
                self.kit.invalidate();
            }
        }
    }

    /// Capture aid (`--open=shields-seed`): seeds the active page with a list of blocked hosts and
    /// opens the popover.
    pub(in crate::browser) fn capture_shields(&mut self) {
        const SEED: [(&str, u32); 8] = [
            ("securepubads.g.doubleclick.net", 3),
            ("www.google-analytics.com", 2),
            ("connect.facebook.net", 1),
            ("cdn.taboola.com", 1),
            ("static.criteo.net", 2),
            ("bat.bing.com", 1),
            ("pixel.quantserve.com", 1),
            ("sb.scorecardresearch.com", 1),
        ];
        if let Some(tab) = self.tabs.active_mut() {
            tab.blocked_hosts = SEED.iter().map(|(h, n)| ((*h).to_owned(), *n)).collect();
            tab.blocked = SEED.iter().map(|(_, n)| n).sum();
        }
        self.open_popover(Kind::Shields);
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
    use axion_config::Config;
    use axion_kit::KitTheme;

    use super::*;

    #[test]
    fn thousands() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1234567), "1,234,567");
    }

    fn state(level: Level, hosts: usize, list_open: bool) -> State {
        State {
            info: ShieldsInfo {
                host: "example.com".into(),
                level,
                blocked_here: hosts as u32,
                blocked_total: 1234,
                hosts: (0..hosts).map(|i| (format!("t{i}.tracker.test"), 1)).collect(),
                lists_loading: false,
            },
            connection: None,
            list_open,
            details_open: false,
            list_rows: 3,
        }
    }

    fn lay_out(s: &State) -> Ui<ScreenMsg> {
        let mut ui: Ui<ScreenMsg> =
            Ui::new(KitTheme::from_config(&Config::default(), axion_config::Scheme::Light));
        for t in [0.0, 0.1, 0.2] {
            let info = axion_kit::FrameInfo { viewport: [600.0, 900.0], scale: 1.0, time: t };
            ui.frame(info, |ui| view(ui, s));
        }
        ui
    }

    fn rect(ui: &Ui<ScreenMsg>, path: &str) -> Option<axion_kit::Rect> {
        ui.rect_of(Ui::<ScreenMsg>::key_for(path))
    }

    /// The list shows one row per blocked host and scrolls past `list_rows`; folded, or with
    /// Shields off, there is none.
    #[test]
    fn the_host_list_is_bounded_and_folds() {
        let open = lay_out(&state(Level::Standard, 8, true));
        let list = rect(&open, "content/hosts").expect("the list is shown");
        let one = lay_out(&state(Level::Standard, 1, true));
        let single = rect(&one, "content/hosts").expect("one row");
        assert!(
            list.h > 2.0 * single.h && list.h < 4.0 * single.h,
            "3 rows of 8: {} vs {}",
            list.h,
            single.h
        );
        assert!(rect(&lay_out(&state(Level::Standard, 8, false)), "content/hosts").is_none());
        let off = lay_out(&state(Level::Off, 8, true));
        assert!(rect(&off, "content/hosts").is_none());
        assert!(rect(&off, "content/disclosure").is_none());
    }
}

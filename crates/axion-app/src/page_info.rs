//! The page info popover: drips out of the lock in the address field and tells how the page was
//! loaded (secure connection, certificate error, insecure content), what the certificate says,
//! and which permissions the site has been given or refused. Glass popover (see [`Popover`]);
//! flat mode makes it a plain card.

use axion_compositor::{Icon, Rect as Frame};
use axion_config::{Color, Config};
use axion_engine::{CertSummary, MixedContent, SecurityInfo};
use axion_i18n::tr;
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Background, CAPSULE, GlassLevel, Paint, TextStyle, Ui, Widget};
use glam::Vec2;

use crate::interstitial::date_text;
use crate::popover::Popover;

const BASE: u32 = 9220;
const DETAILS: ActionId = ActionId(BASE);
const SETTINGS: ActionId = ActionId(BASE + 1);
const RESET: ActionId = ActionId(BASE + 2);

const WIDTH: f32 = 340.0;
const RADIUS: f32 = 24.0;
const PADDING: f32 = 6.0;
const INSET: f32 = 16.0;
const GAP: f32 = 10.0;
const GAP_BELOW_ANCHOR: f32 = 14.0;
/// Fixed row heights, so the drip knows its target size before layout.
const HEADER: f32 = 44.0;
const NOTE: f32 = 36.0;
const LINE: f32 = 38.0;
const BUTTON: f32 = 36.0;
const PERMISSION: f32 = 26.0;
const HEADING: f32 = 18.0;
const FOOTER: f32 = 34.0;
/// Most permissions listed (the rest are in Settings).
pub const MAX_PERMISSIONS: usize = 6;
const WARN: Color = Color::rgb(0xD0362B);
const CAUTION: Color = Color::rgb(0xE0A100);

/// How the page was loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    /// TLS with a valid certificate.
    Secure,
    /// TLS, but the user clicked through a certificate error.
    CertError,
    /// Plain HTTP.
    Insecure,
    /// A page of Axion itself.
    Internal,
    /// A file, `data:` URL or another local page.
    Local,
}

/// What the popover shows.
#[derive(Clone, Debug)]
pub struct PageInfo {
    pub host: String,
    pub connection: Connection,
    pub mixed: MixedContent,
    pub protocol: String,
    pub cert: Option<CertSummary>,
    /// (permission name, allowed) the site has been given or refused, most important first.
    pub permissions: Vec<(String, bool)>,
}

/// The kind of connection a page's address and security info add up to.
pub fn connection_of(url: &str, info: Option<&SecurityInfo>) -> Connection {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("axion://") {
        Connection::Internal
    } else if lower.starts_with("http://") {
        Connection::Insecure
    } else if lower.starts_with("https://") {
        match info {
            Some(i) if i.cert_error => Connection::CertError,
            Some(i) if !i.secure => Connection::Insecure,
            _ => Connection::Secure,
        }
    } else {
        Connection::Local
    }
}

/// The icon and colour of the lock in the address field for a connection (`None`: no lock).
pub fn lock_look(
    connection: Connection,
    mixed: MixedContent,
    show_mixed: bool,
) -> Option<(Icon, Option<Color>)> {
    match connection {
        Connection::Secure if mixed != MixedContent::None && show_mixed => {
            Some((Icon::Warning, Some(CAUTION)))
        }
        Connection::Secure => Some((Icon::Lock, None)),
        Connection::CertError => Some((Icon::Warning, Some(WARN))),
        Connection::Insecure => Some((Icon::LockOpen, Some(CAUTION))),
        Connection::Internal | Connection::Local => None,
    }
}

pub enum PageInfoAction {
    ToggleCertificate,
    OpenSettings,
    ResetPermissions,
}

pub struct PageInfoPopover {
    popover: Popover,
    plate: NodeId,
    /// The certificate rows are open.
    details: bool,
    last: Option<(PageInfo, bool)>,
}

impl PageInfoPopover {
    /// `parent` is the toolbar, so the popover's glass merges with it.
    pub fn build(ui: &mut Ui, parent: NodeId) -> Self {
        let popover = Popover::build(
            ui,
            parent,
            RADIUS,
            Style {
                size: Size { width: length(WIDTH), height: auto() },
                flex_direction: FlexDirection::Column,
                gap: Size { width: length(0.0), height: length(GAP) },
                padding: uniform(PADDING + INSET),
                ..Default::default()
            },
        );
        let plate = popover.root();
        Self { popover, plate, details: false, last: None }
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_open()
    }

    pub fn action(&self, id: ActionId) -> Option<PageInfoAction> {
        match id {
            DETAILS => Some(PageInfoAction::ToggleCertificate),
            SETTINGS => Some(PageInfoAction::OpenSettings),
            RESET => Some(PageInfoAction::ResetPermissions),
            _ => None,
        }
    }

    pub fn toggle_details(&mut self, ui: &mut Ui, config: &Config, anchor: Frame, window_width: f32) {
        self.details = !self.details;
        if let Some((info, mixed_note)) = self.last.clone() {
            self.open(ui, config, anchor, window_width, &info, mixed_note);
        }
    }

    /// Opens below `anchor` (the lock), or refreshes the content if already open.
    pub fn open(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        anchor: Frame,
        window_width: f32,
        info: &PageInfo,
        mixed_note: bool,
    ) {
        if self.last.as_ref().is_none_or(|(old, _)| old.host != info.host) {
            self.details = false;
        }
        let height = self.fill(ui, info, mixed_note);
        self.last = Some((info.clone(), mixed_note));
        let left = (anchor.origin.x - PADDING - 8.0).clamp(8.0, (window_width - WIDTH - 8.0).max(8.0));
        let target = Frame::new(left, anchor.origin.y + anchor.size.y + GAP_BELOW_ANCHOR, WIDTH, height);
        self.popover.open(ui, config, anchor, target);
    }

    /// Fills the panel; returns its height.
    fn fill(&mut self, ui: &mut Ui, info: &PageInfo, mixed_note: bool) -> f32 {
        ui.clear_children(self.plate);
        let mut rows = 0usize;
        let mut height = 2.0 * (PADDING + INSET);
        let mut add = |ui: &mut Ui, h: f32, rows: &mut usize| {
            *rows += 1;
            height += h;
            let _ = ui;
        };

        let (icon, tint, title, status) = describe(info, mixed_note);
        let header = ui.add(self.plate, Widget::container(), fixed_row(HEADER, 12.0));
        add(ui, HEADER, &mut rows);
        ui.add(header, Widget::icon(icon, 26.0).with_paint(tint), Style::default());
        let titles = ui.add(
            header,
            Widget::container(),
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                ..Default::default()
            },
        );
        label(ui, titles, &title, TextStyle::BodyEmphasis, false);
        let status_label = label(ui, titles, &status, TextStyle::Footnote, true);
        ui.set_label_lines(status_label, 1);

        if let Some(note) = note_of(info, mixed_note) {
            let row = ui.add(self.plate, Widget::container(), fixed_row(NOTE, 0.0));
            add(ui, NOTE, &mut rows);
            let l = label(ui, row, &note, TextStyle::Footnote, true);
            ui.set_label_lines(l, 2);
        }

        if matches!(info.connection, Connection::Secure | Connection::CertError) && info.cert.is_some() {
            let button = ui.add(
                self.plate,
                Widget::container()
                    .with_action(DETAILS)
                    .with_radius(CAPSULE)
                    .with_background(Background::Glass(GlassLevel::Thin)),
                Style {
                    size: Size { width: percent(1.0), height: length(BUTTON) },
                    flex_shrink: 0.0,
                    padding: Rect {
                        left: length(14.0),
                        right: length(10.0),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    ..row(8.0)
                },
            );
            add(ui, BUTTON, &mut rows);
            let text = ui.add_label(
                button,
                tr("Certificate"),
                TextStyle::Callout,
                Style { flex_grow: 1.0, ..Default::default() },
            );
            ui.set_label_lines(text, 1);
            ui.add(
                button,
                Widget::icon(if self.details { Icon::ChevronUp } else { Icon::ChevronDown }, 14.0)
                    .with_paint(Paint::Secondary),
                Style::default(),
            );
            if self.details
                && let Some(cert) = &info.cert
            {
                for (name, value) in certificate_lines(cert, &info.protocol) {
                    let line = ui.add(
                        self.plate,
                        Widget::container(),
                        Style {
                            size: Size { width: auto(), height: length(LINE) },
                            flex_shrink: 0.0,
                            flex_direction: FlexDirection::Column,
                            padding: Rect {
                                left: length(6.0),
                                right: length(6.0),
                                top: length(0.0),
                                bottom: length(0.0),
                            },
                            ..Default::default()
                        },
                    );
                    add(ui, LINE, &mut rows);
                    label(ui, line, &name, TextStyle::Footnote, true);
                    let v = label(ui, line, &value, TextStyle::Callout, false);
                    ui.set_label_lines(v, 1);
                }
            }
        }

        if !info.permissions.is_empty() {
            let heading = ui.add(self.plate, Widget::container(), fixed_row(HEADING, 0.0));
            add(ui, HEADING, &mut rows);
            label(ui, heading, tr("Permissions"), TextStyle::Footnote, true);
            for (name, allowed) in info.permissions.iter().take(MAX_PERMISSIONS) {
                let row = ui.add(self.plate, Widget::container(), fixed_row(PERMISSION, 8.0));
                add(ui, PERMISSION, &mut rows);
                let l = ui.add_label(
                    row,
                    name,
                    TextStyle::Callout,
                    Style { flex_grow: 1.0, ..Default::default() },
                );
                ui.set_label_lines(l, 1);
                let state = ui.add_label(
                    row,
                    if *allowed { tr("Allowed") } else { tr("Blocked") },
                    TextStyle::Callout,
                    Style::default(),
                );
                if let Some(w) = ui.widget_mut(state) {
                    w.set_paint(if *allowed { Paint::Accent } else { Paint::Secondary });
                }
            }
        }

        let footer = ui.add(self.plate, Widget::container(), fixed_row(FOOTER, 8.0));
        add(ui, FOOTER, &mut rows);
        if !info.permissions.is_empty() {
            glass_button(ui, footer, RESET, tr("Reset"), None);
        }
        let spacer = ui.add(footer, Widget::container(), Style { flex_grow: 1.0, ..Default::default() });
        let _ = spacer;
        glass_button(ui, footer, SETTINGS, tr("Site Settings"), Some(Icon::ChevronRight));

        height + GAP * rows.saturating_sub(1) as f32
    }

    pub fn close(&mut self, ui: &mut Ui, config: &Config) {
        self.popover.close(ui, config);
    }

    /// Advances the drip; call every frame.
    pub fn animate(&mut self, ui: &mut Ui, dt: f32) {
        self.popover.animate(ui, dt);
    }

    pub fn contains(&self, ui: &Ui, p: Vec2) -> bool {
        self.popover.contains(ui, p)
    }
}

/// The icon, its paint, the headline and the second line for a page.
fn describe(info: &PageInfo, mixed_note: bool) -> (Icon, Paint, String, String) {
    let mixed = mixed_note && info.mixed != MixedContent::None;
    match info.connection {
        Connection::Secure if mixed => (
            Icon::Warning,
            Paint::Fixed(CAUTION),
            info.host.clone(),
            tr("Encrypted, but not fully secure").to_owned(),
        ),
        Connection::Secure => {
            (Icon::Lock, Paint::Shield, info.host.clone(), tr("Connection is secure").to_owned())
        }
        Connection::CertError => (
            Icon::Warning,
            Paint::Fixed(WARN),
            info.host.clone(),
            tr("Certificate error: you chose to continue").to_owned(),
        ),
        Connection::Insecure => (
            Icon::LockOpen,
            Paint::Fixed(CAUTION),
            info.host.clone(),
            tr("Connection is not secure").to_owned(),
        ),
        Connection::Internal => (
            Icon::Shield,
            Paint::Shield,
            tr("Axion page").to_owned(),
            tr("Part of Axion, never sent anywhere").to_owned(),
        ),
        Connection::Local => (
            Icon::File,
            Paint::Secondary,
            tr("Local page").to_owned(),
            tr("Not loaded from the internet").to_owned(),
        ),
    }
}

/// The explanation under the headline, if the connection needs one.
fn note_of(info: &PageInfo, mixed_note: bool) -> Option<String> {
    match info.connection {
        Connection::Insecure => {
            Some(tr("Anything you send to this site can be read by others on the network.").to_owned())
        }
        Connection::CertError => {
            Some(tr("Its certificate could not be verified: do not enter passwords here.").to_owned())
        }
        Connection::Secure if mixed_note && info.mixed == MixedContent::Ran => {
            Some(tr("Scripts or styles loaded without encryption; the page can be tampered with.").to_owned())
        }
        Connection::Secure if mixed_note && info.mixed == MixedContent::Displayed => {
            Some(tr("Some images or media loaded without encryption.").to_owned())
        }
        _ => None,
    }
}

/// The certificate rows ("Issued to", "Issued by" ...).
pub fn certificate_lines(cert: &CertSummary, protocol: &str) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    if !cert.subject.is_empty() {
        lines.push((tr("Issued to").to_owned(), cert.subject.clone()));
    }
    if !cert.issuer.is_empty() {
        lines.push((tr("Issued by").to_owned(), cert.issuer.clone()));
    }
    if cert.valid_to != 0 {
        lines.push((
            tr("Valid").to_owned(),
            format!("{} – {}", date_text(cert.valid_from), date_text(cert.valid_to)),
        ));
    }
    if !protocol.is_empty() {
        lines.push((tr("Protocol").to_owned(), protocol.to_owned()));
    }
    if !cert.sha256.is_empty() {
        let short: String = cert.sha256.chars().take(23).collect();
        lines.push((tr("SHA-256").to_owned(), format!("{short}…")));
    }
    lines
}

fn uniform(v: f32) -> Rect<LengthPercentage> {
    Rect { left: length(v), right: length(v), top: length(v), bottom: length(v) }
}

fn row(gap: f32) -> Style {
    Style {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        gap: Size { width: length(gap), height: length(0.0) },
        ..Default::default()
    }
}

fn fixed_row(height: f32, gap: f32) -> Style {
    Style { size: Size { width: auto(), height: length(height) }, flex_shrink: 0.0, ..row(gap) }
}

fn label(ui: &mut Ui, parent: NodeId, text: &str, style: TextStyle, secondary: bool) -> NodeId {
    let l = ui.add_label(
        parent,
        text,
        style,
        Style {
            flex_shrink: 1.0,
            min_size: Size { width: length(0.0), height: auto() },
            ..Default::default()
        },
    );
    if secondary && let Some(w) = ui.widget_mut(l) {
        w.set_paint(Paint::Secondary);
    }
    l
}

fn glass_button(ui: &mut Ui, parent: NodeId, action: ActionId, text: &str, trailing: Option<Icon>) {
    let button = ui.add(
        parent,
        Widget::container()
            .with_action(action)
            .with_radius(CAPSULE)
            .with_background(Background::Glass(GlassLevel::Thin)),
        Style {
            size: Size { width: auto(), height: length(FOOTER) },
            padding: Rect {
                left: length(14.0),
                right: length(if trailing.is_some() { 8.0 } else { 14.0 }),
                top: length(0.0),
                bottom: length(0.0),
            },
            ..row(4.0)
        },
    );
    ui.add_label(button, text, TextStyle::Callout, Style::default());
    if let Some(icon) = trailing {
        ui.add(button, Widget::icon(icon, 14.0).with_paint(Paint::Secondary), Style::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secure() -> SecurityInfo {
        SecurityInfo { url: "https://a.b".into(), secure: true, ..SecurityInfo::default() }
    }

    #[test]
    fn connection_kinds() {
        assert_eq!(connection_of("axion://settings", None), Connection::Internal);
        assert_eq!(connection_of("http://a.b", None), Connection::Insecure);
        assert_eq!(connection_of("https://a.b", Some(&secure())), Connection::Secure);
        let bad = SecurityInfo { cert_error: true, ..secure() };
        assert_eq!(connection_of("https://a.b", Some(&bad)), Connection::CertError);
        assert_eq!(connection_of("file:///x", None), Connection::Local);
        assert_eq!(connection_of("https://a.b", None), Connection::Secure);
    }

    #[test]
    fn lock_icons() {
        assert_eq!(lock_look(Connection::Secure, MixedContent::None, true).map(|l| l.0), Some(Icon::Lock));
        assert_eq!(lock_look(Connection::Secure, MixedContent::Ran, true).map(|l| l.0), Some(Icon::Warning));
        assert_eq!(lock_look(Connection::Secure, MixedContent::Ran, false).map(|l| l.0), Some(Icon::Lock));
        assert_eq!(
            lock_look(Connection::Insecure, MixedContent::None, true).map(|l| l.0),
            Some(Icon::LockOpen)
        );
        assert_eq!(lock_look(Connection::Local, MixedContent::None, true), None);
        assert_eq!(lock_look(Connection::Internal, MixedContent::None, true), None);
    }

    #[test]
    fn certificate_rows_skip_what_is_unknown() {
        let cert = CertSummary { subject: "CN=a.b".into(), valid_to: 86_400, ..CertSummary::default() };
        let lines = certificate_lines(&cert, "TLS 1.3");
        let names: Vec<_> = lines.iter().map(|l| l.0.as_str()).collect();
        assert_eq!(names, ["Issued to", "Valid", "Protocol"]);
    }

    #[test]
    fn action_ids_are_distinct() {
        assert_ne!(DETAILS, SETTINGS);
        assert_ne!(SETTINGS, RESET);
    }

    /// Regression: the popover's ids once began at 9140, inside Settings' language rows
    /// (1131 + 14 languages), so a click in the padlock popover changed the UI language. Settings
    /// decodes ids whether or not its sheet is open, and it is asked before the popover.
    #[test]
    fn ids_are_not_claimed_by_settings_or_the_chrome() {
        for id in [DETAILS, SETTINGS, RESET] {
            assert!(crate::settings::SettingsAction::from_id(id).is_none(), "{id:?} is a Settings id");
            assert!(crate::chrome::ChromeAction::from_id(id).is_none(), "{id:?} is a chrome id");
            assert_eq!(crate::action_ids::owners(id), ["page info"]);
        }
    }
}

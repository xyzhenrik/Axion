//! Page info (the padlock's popover): how the page was loaded (secure connection, certificate
//! error, insecure content), what the certificate says, and which permissions the site has
//! been given or refused. Opened from the page menu ("Website Info…") and from Shields'
//! connection row.

use axion_config::Color;
use axion_engine::{CertSummary, Engine as _, MixedContent, SecurityInfo};
use axion_i18n::tr;
use axion_kit::{ColorRole, Icon, Ink, TextRole, Ui};

use super::{Kind, Msg, ScreenMsg, amber, content, green, header, note, red, send, separator};
use crate::browser::Browser;
use crate::interstitial::date_text;

const WIDTH: f32 = 300.0;
/// Most permissions listed (the rest are in Settings).
pub(crate) const MAX_PERMISSIONS: usize = 6;
const WARN: Color = Color::rgb(0xD0362B);
const CAUTION: Color = Color::rgb(0xE0A100);

/// How the page was loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Connection {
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

/// What the popover shows about a page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PageInfo {
    pub host: String,
    pub connection: Connection,
    pub mixed: MixedContent,
    pub protocol: String,
    pub cert: Option<CertSummary>,
    /// (permission name, allowed) the site has been given or refused, most important first.
    pub permissions: Vec<(String, bool)>,
    /// The page is on a Safe Browsing list (or looks deceptive) and the user chose to visit it
    /// anyway: what the warning would have said.
    pub safe_note: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct State {
    pub info: PageInfo,
    /// `security.mixed_content_note`.
    pub mixed_note: bool,
    /// The certificate rows are open.
    pub certificate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    ToggleCertificate,
    OpenSettings,
    ResetPermissions,
}

/// The kind of connection a page's address and security info add up to.
pub(crate) fn connection_of(url: &str, info: Option<&SecurityInfo>) -> Connection {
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

/// The icon and colour of the lock for a connection (`None`: no lock).
pub(crate) fn lock_look(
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

/// The symbol, its colour, the headline and the line under it for a page.
fn describe(info: &PageInfo, mixed_note: bool) -> (Icon, Ink, String, String) {
    let mixed = mixed_note && info.mixed != MixedContent::None;
    match info.connection {
        Connection::Secure if mixed => {
            (Icon::Warning, amber(), info.host.clone(), tr("Encrypted, but not fully secure").to_owned())
        }
        Connection::Secure => (Icon::Lock, green(), info.host.clone(), tr("Connection is secure").to_owned()),
        Connection::CertError => (
            Icon::Warning,
            red(),
            info.host.clone(),
            tr("Certificate error: you chose to continue").to_owned(),
        ),
        Connection::Insecure => {
            (Icon::LockOpen, amber(), info.host.clone(), tr("Connection is not secure").to_owned())
        }
        Connection::Internal => (
            Icon::Shield,
            green(),
            tr("Axion page").to_owned(),
            tr("Part of Axion, never sent anywhere").to_owned(),
        ),
        Connection::Local => (
            Icon::File,
            ColorRole::SecondaryLabel.into(),
            tr("Local page").to_owned(),
            tr("Not loaded from the internet").to_owned(),
        ),
    }
}

/// The explanation under the headline, if the connection needs one.
fn note_of(info: &PageInfo, mixed_note: bool) -> Option<&'static str> {
    match info.connection {
        Connection::Insecure => {
            Some(tr("Anything you send to this site can be read by others on the network."))
        }
        Connection::CertError => {
            Some(tr("Its certificate could not be verified: do not enter passwords here."))
        }
        Connection::Secure if mixed_note && info.mixed == MixedContent::Ran => {
            Some(tr("Scripts or styles loaded without encryption; the page can be tampered with."))
        }
        Connection::Secure if mixed_note && info.mixed == MixedContent::Displayed => {
            Some(tr("Some images or media loaded without encryption."))
        }
        _ => None,
    }
}

/// The certificate rows ("Issued to", "Issued by" ...).
pub(crate) fn certificate_lines(cert: &CertSummary, protocol: &str) -> Vec<(String, String)> {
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

pub(super) fn view(ui: &mut Ui<ScreenMsg>, s: &State) {
    let info = &s.info;
    content(ui, WIDTH, |ui| {
        let (icon, ink, title, status) = describe(info, s.mixed_note);
        header(ui, icon, ink, &title, Some(&status));
        if let Some(text) = note_of(info, s.mixed_note) {
            note(ui, text);
        }
        if let Some(text) = &info.safe_note {
            separator(ui, "safe-line");
            ui.row("safe", |ui| {
                ui.icon(Icon::Shield).color(ColorRole::Destructive);
                ui.label(tr("Blocked by Safe Browsing")).color(ColorRole::Destructive).shrink(1.0);
            })
            .align(axion_kit::Align::Center)
            .gap(6.0);
            note(ui, text);
        }
        if matches!(info.connection, Connection::Secure | Connection::CertError)
            && let Some(cert) = &info.cert
        {
            separator(ui, "cert-line");
            let r = ui
                .list_row("certificate", |ui| {
                    ui.label(tr("Certificate")).shrink(1.0);
                    ui.spacer();
                    let chevron = if s.certificate { Icon::ChevronUp } else { Icon::ChevronDown };
                    ui.icon(chevron).color(ColorRole::TertiaryLabel);
                })
                .response();
            if r.clicked() {
                send(ui, Msg::PageInfo(Action::ToggleCertificate));
            }
            if s.certificate {
                ui.column("certificate-rows", |ui| {
                    for (i, (name, value)) in certificate_lines(cert, &info.protocol).iter().enumerate() {
                        ui.column(("line", i as u32), |ui| {
                            ui.label(name).text_role(TextRole::Subheadline).secondary();
                            ui.label(value).shrink(1.0);
                        })
                        .gap(1.0);
                    }
                })
                .gap(8.0)
                .padding_x(8.0);
            }
        }
        if !info.permissions.is_empty() {
            separator(ui, "permissions-line");
            ui.label(tr("Permissions")).text_role(TextRole::Subheadline).secondary();
            for (i, (name, allowed)) in info.permissions.iter().take(MAX_PERMISSIONS).enumerate() {
                ui.row(("permission", i as u32), |ui| {
                    ui.label(name).shrink(1.0);
                    ui.spacer();
                    let (text, color) = if *allowed {
                        (tr("Allowed"), ColorRole::Accent)
                    } else {
                        (tr("Blocked"), ColorRole::SecondaryLabel)
                    };
                    ui.label(text).color(color).shrink(0.0);
                });
            }
        }
        separator(ui, "footer-line");
        ui.row("footer", |ui| {
            if !info.permissions.is_empty() {
                ui.button("reset")
                    .label(tr("Reset"))
                    .on_click(ScreenMsg::Popover(Msg::PageInfo(Action::ResetPermissions)));
            }
            ui.spacer();
            ui.link("settings", tr("Site Settings…"))
                .on_click(ScreenMsg::Popover(Msg::PageInfo(Action::OpenSettings)));
        })
        .align(axion_kit::Align::Center);
    });
}

/// The page info of the active tab (`None`: no tab).
fn info_of(b: &Browser) -> Option<PageInfo> {
    let (view, url) = b.tabs.active().map(|t| (t.view, t.url.clone()))?;
    let security: Option<SecurityInfo> = b.engine.security_info(view);
    let mut connection = connection_of(&url, security.as_ref());
    let host = crate::interstitial::host_of(&url).unwrap_or_else(|| crate::url::display_host(&url));
    // A page the user clicked through a certificate error for is shown as such.
    if connection == Connection::Secure && b.cert_proceeded(view, &host) {
        connection = Connection::CertError;
    }
    let origin = crate::permissions::origin_of(&url);
    let permissions = b
        .permissions
        .model
        .borrow()
        .remembered()
        .into_iter()
        .filter(|(o, ..)| *o == origin)
        .map(|(_, kind, allowed)| (axion_i18n::tr_dyn(crate::permissions::kind_name(kind)), allowed))
        .collect();
    Some(PageInfo {
        host: crate::url::display_host(&url),
        connection,
        mixed: security.as_ref().map(|s| s.mixed).unwrap_or_default(),
        protocol: security.as_ref().map(|s| s.protocol.clone()).unwrap_or_default(),
        cert: security.and_then(|s| s.cert),
        permissions,
        safe_note: safe_note(b, &url),
    })
}

/// "On the list X. You chose to visit it anyway." for a page whose warning was clicked through.
fn safe_note(b: &Browser, url: &str) -> Option<String> {
    let w = b.safe.would_warn(url)?;
    if !b.safe.is_excepted(&w.host) {
        return None;
    }
    Some(if w.kind.is_heuristic() {
        axion_i18n::tr_fmt!(
            "Axion warned about this address, and you chose to visit {host} anyway.",
            host = w.host
        )
    } else {
        axion_i18n::tr_fmt!(
            "{host} is on the list \"{list}\", and you chose to visit it anyway.",
            host = w.host,
            list = w.list
        )
    })
}

pub(super) fn state(b: &Browser) -> Option<State> {
    Some(State {
        info: info_of(b)?,
        mixed_note: b.config.security.mixed_content_note,
        certificate: b.popovers.certificate,
    })
}

/// The connection row of Shields: the symbol, its colour and the words for the active page
/// (`None` for pages not from the web).
pub(super) fn summary_of(b: &Browser) -> Option<(Icon, Ink, String)> {
    let info = info_of(b).filter(|i| {
        matches!(i.connection, Connection::Secure | Connection::CertError | Connection::Insecure)
    })?;
    let (icon, ink, _, status) = describe(&info, b.config.security.mixed_content_note);
    Some((icon, ink, status))
}

impl Browser {
    pub(super) fn page_info_action(&mut self, action: Action) {
        match action {
            Action::ToggleCertificate => {
                self.popovers.certificate = !self.popovers.certificate;
                self.kit.invalidate();
            }
            Action::OpenSettings => {
                self.close_popover(Kind::PageInfo);
                self.open_settings_at(crate::settings::Category::Privacy);
            }
            Action::ResetPermissions => {
                let Some(url) = self.tabs.active().map(|t| t.url.clone()) else { return };
                let origin = crate::permissions::origin_of(&url);
                let mine: Vec<_> = self
                    .permissions
                    .model
                    .borrow_mut()
                    .remembered()
                    .into_iter()
                    .filter(|(o, ..)| *o == origin)
                    .collect();
                for (origin, kind, _) in mine {
                    self.forget_site_permissions(Some((origin, kind)));
                }
                self.close_popover(Kind::PageInfo);
            }
        }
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
}

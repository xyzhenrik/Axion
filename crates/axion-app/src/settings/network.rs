//! Settings › Advanced › Network & VPN: the connections (proxy, WireGuard, Tor) with their
//! state, the sheet to add or edit one, the routes (this account, private tabs, per-site
//! rules), Secure DNS, the privacy switches and "check my address". Secrets typed here go to
//! the device-key store (see `crate::network`), never to `config.toml`.
//!
//! The sheet's fields live in the window's drafts (`net.*`) while it is open; the browser
//! closes it after a save ([`super::SettingsData::close_network_form`]).

use std::path::PathBuf;

use axion_config::{Config, DNS_PROVIDERS, DnsMode};
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::controls::picker::Hue;
use axion_kit::{Align, Corner, Ink, PaintOp, TextRole, Ui, rgba};
use axion_net::{
    Connection, ConnectionKind, ConnectionStatus, ProxyConfig, ProxyScheme, Secret, Target, TorConfig,
    TorIsolation, WgConfig, WgSecrets,
};

use super::advanced::NETWORK;
use super::performance::valid_template;
use super::schema::{Bind, Ctx, Section, bind, custom, popup, section, switch, text};
use super::{Msg, Outcome, SettingsData};

/// Connections and site rules the page lists.
pub const MAX_CONNECTIONS: usize = 12;
pub const MAX_RULES: usize = 30;

/// What the browser is asked to do.
#[derive(Clone, Debug)]
pub enum NetRequest {
    /// Save a connection (new when `id` is `None`).
    Save(Box<ConnectionDraft>),
    Remove(String),
    /// Connect it, or disconnect it when it is up.
    Toggle(String),
    /// Pick a WireGuard `.conf` with the file chooser.
    ImportConf,
    /// Read a WireGuard config from the clipboard.
    PasteConf,
    LoadConf(PathBuf),
    /// Open the configured "check my IP" address in a tab.
    CheckIp,
}

/// A connection as the form describes it.
#[derive(Clone, Debug)]
pub struct ConnectionDraft {
    pub id: Option<String>,
    pub name: String,
    pub kind: ConnectionKind,
    /// A new proxy password (`None`: keep the saved one).
    pub password: Option<Secret>,
    /// WireGuard keys of a newly imported config (`None`: keep the saved ones).
    pub wireguard: Option<WgSecrets>,
}

/// A connection's state for the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionRow {
    pub id: String,
    pub status: ConnectionStatus,
    /// How far a starting connection has come ("Bootstrapping 40%: loading relays").
    pub progress: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// The page

pub fn sections() -> Vec<Section> {
    vec![
        section(
            "connections",
            tr_mark("Connections"),
            vec![
                custom("network-connections", "", connections)
                    .words("proxy wireguard tor vpn socks verbindung"),
            ],
        )
        .page(NETWORK),
        section(
            "routes",
            tr_mark("Routes"),
            vec![
                custom("network.default_connection", tr_mark("Tabs of this account"), default_route)
                    .words("route connection"),
                custom("network.private_connection", tr_mark("Private tabs"), private_route).words("route"),
            ],
        )
        .note(tr_mark(
            "Sites with a rule below use their own route in every tab. Everything else follows these.",
        ))
        .page(NETWORK),
        section(
            "site-rules",
            tr_mark("Site Rules"),
            vec![custom("network.site_rules", "", site_rules).words("site rules route per site")],
        )
        .note(tr_mark("A rule covers the site and its subdomains."))
        .page(NETWORK),
        section(
            "secure-dns",
            "",
            vec![
                popup(
                    tr_mark("Secure DNS"),
                    bind!(preferences.secure_dns.mode),
                    vec![
                        (DnsMode::Automatic, tr_mark("Automatic")),
                        (DnsMode::Off, tr_mark("Off")),
                        (DnsMode::Custom, tr_mark("A Provider")),
                    ],
                )
                .help(tr_mark("Encrypts the lookup of site names so your network can't read it."))
                .words("doh dns over https"),
                popup(tr_mark("Provider"), DNS_PROVIDER, dns_options())
                    .when(|c, _| c.preferences.secure_dns.mode == DnsMode::Custom),
                custom("secure-dns-address", tr_mark("Provider address"), dns_address)
                    .when(|c, _| c.preferences.secure_dns.mode == DnsMode::Custom && provider(c).is_none()),
                custom("secure-dns-notes", "", dns_notes),
            ],
        )
        .page(NETWORK),
        section(
            "network-privacy",
            tr_mark("Privacy"),
            vec![
                switch(tr_mark("Kill switch"), bind!(network.kill_switch)).help(tr_mark(
                    "If a connection goes down, its requests are blocked, never sent directly.",
                )),
                switch(tr_mark("Leak protection"), bind!(network.leak_protection)).help(tr_mark(
                    "Keeps WebRTC from using your real address and stops Chromium's background services.",
                )),
                switch(tr_mark("Connect when Axion starts"), bind!(network.connect_at_start)),
            ],
        )
        .note(tr_mark("Addresses on this computer (localhost, 192.168.x.x) never go through a connection."))
        .page(NETWORK),
        section(
            "network-advanced",
            tr_mark("Advanced"),
            vec![
                switch(tr_mark("Show the route in the address field"), bind!(network.show_chip)),
                switch(tr_mark("Notify when a connection changes"), bind!(network.notify_changes)),
                switch(
                    tr_mark("Keep a tab's chosen route after a restart"),
                    bind!(network.session_route_persist),
                ),
                switch(tr_mark("Resolve names only through the connection"), bind!(network.strict_dns))
                    .words("dns strict"),
                switch(tr_mark("Turn off QUIC while routed"), bind!(network.disable_quic_when_routed))
                    .help(tr_mark("Applies after restarting Axion."))
                    .words("http3 udp"),
            ],
        )
        .page(NETWORK),
        section(
            "check-ip",
            "",
            vec![
                text(tr_mark("Address that shows your IP"), bind!(network.check_ip_url))
                    .placeholder("https://")
                    .help(tr_mark("Axion never contacts it by itself. Enter a service you trust.")),
                custom("check-ip-button", tr_mark("Open it in a tab, through this tab's route"), check_ip)
                    .when(|c, _| !c.network.check_ip_url.trim().is_empty()),
            ],
        )
        .page(NETWORK),
    ]
}

// ---- Connections ----

/// The kind of connection the sheet makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormKind {
    Proxy,
    WireGuard,
    Tor,
}

impl FormKind {
    fn key(self) -> &'static str {
        match self {
            FormKind::Proxy => "proxy",
            FormKind::WireGuard => "wireguard",
            FormKind::Tor => "tor",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        [FormKind::Proxy, FormKind::WireGuard, FormKind::Tor].into_iter().find(|k| k.key() == key)
    }

    fn of(kind: &ConnectionKind) -> Self {
        match kind {
            ConnectionKind::Proxy(_) | ConnectionKind::Direct => FormKind::Proxy,
            ConnectionKind::WireGuard(_) => FormKind::WireGuard,
            ConnectionKind::Tor(_) => FormKind::Tor,
        }
    }
}

/// The sheet's drafts.
mod field {
    /// The open sheet's kind (absent: closed).
    pub const FORM: &str = "net.form";
    /// The connection being edited (absent: a new one).
    pub const ID: &str = "net.id";
    /// [`super::super::SettingsData::network_saves`] when the sheet opened.
    pub const SAVES: &str = "net.saves";
    pub const ERROR: &str = "net.error";
    pub const NAME: &str = "net.name";
    pub const SCHEME: &str = "net.scheme";
    pub const HOST: &str = "net.host";
    pub const PORT: &str = "net.port";
    pub const USER: &str = "net.user";
    pub const PASSWORD: &str = "net.password";
    /// "1": the edited proxy has a saved password.
    pub const SAVED_PASSWORD: &str = "net.saved-password";
    pub const PATH: &str = "net.path";
    pub const USE_BRIDGES: &str = "net.use-bridges";
    pub const BRIDGES: &str = "net.bridges";
    pub const EXIT: &str = "net.exit";
    pub const ISOLATION: &str = "net.isolation";
    /// The connection whose Remove was clicked once.
    pub const REMOVE: &str = "net.remove";
    /// The new site rule's host and route (an index: 0 = direct, then the connections).
    pub const RULE_HOST: &str = "net.rule-host";
    pub const RULE_TARGET: &str = "net.rule-target";

    /// Everything the sheet holds.
    pub const SHEET: [&str; 15] = [
        FORM,
        ID,
        SAVES,
        ERROR,
        NAME,
        SCHEME,
        HOST,
        PORT,
        USER,
        PASSWORD,
        SAVED_PASSWORD,
        PATH,
        USE_BRIDGES,
        BRIDGES,
        EXIT,
    ];
}

fn status_of<'a>(data: &'a SettingsData, id: &str) -> Option<&'a ConnectionRow> {
    data.connections.iter().find(|r| r.id == id)
}

/// The connections with their state and buttons, the add buttons, and the sheet.
fn connections(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let conns: Vec<Connection> =
        ctx.config.network.connections.iter().take(MAX_CONNECTIONS).cloned().collect();
    if conns.is_empty() {
        ui.form_row("none", tr("No connections yet"), |_| {});
    }
    let form = ui.theme().theme.controls.form.clone();
    let colors = ui.theme().theme.colors;
    let dot = ui.theme().theme.controls.settings.status_dot;
    let confirming = ctx.drafts.get(field::REMOVE).cloned();
    for (i, c) in conns.iter().enumerate() {
        let row = status_of(ctx.data, &c.id);
        let status = row.map_or(ConnectionStatus::Stopped, |r| r.status.clone());
        let (hue, mut line) = status_look(&status, &c.kind);
        if let (ConnectionStatus::Connecting, Some(progress)) =
            (&status, row.and_then(|r| r.progress.clone()))
        {
            line = progress;
        }
        let up = status.is_up() || matches!(status, ConnectionStatus::Connecting);
        let remove_now = confirming.as_deref() == Some(c.id.as_str());
        let (mut toggle, mut edit, mut remove) = (false, false, false);
        ui.row(("conn", i), |ui| {
            let d =
                ui.element("dot").width(dot).height(dot).shrink(0.0).corner(Corner::Radius(dot * 0.5)).node();
            ui.paint(d, PaintOp::Fill { color: Ink::Rgba(rgba(hue.color(&colors))), inset: 0.0 });
            ui.column("text", |ui| {
                ui.label(&format!("{}  ·  {}", c.name, crate::network::describe(c)));
                ui.label(&line).text_role(TextRole::Subheadline).secondary();
            })
            .grow(1.0)
            .shrink(1.0);
            toggle = ui.button("toggle").label(if up { tr("Disconnect") } else { tr("Connect") }).clicked();
            edit = ui.button("edit").label(tr("Edit…")).clicked();
            let title = if remove_now { tr("Click Again to Remove") } else { tr("Remove") };
            let mut b = ui.button("remove").label(title);
            if remove_now {
                b = b.destructive();
            }
            remove = b.clicked();
        })
        .align(Align::Center)
        .min_height(form.row_height)
        .padding_x(form.row_padding_x)
        .padding_y(form.row_padding_y)
        .gap(form.control_gap);
        if toggle {
            ui.send(Msg::Run(Outcome::Network(NetRequest::Toggle(c.id.clone()))));
        }
        if edit {
            open_form(ui, ctx, FormKind::of(&c.kind), Some(c));
        }
        if remove {
            if remove_now {
                ctx.drafts.remove(field::REMOVE);
                ui.send(Msg::Run(Outcome::Network(NetRequest::Remove(c.id.clone()))));
            } else {
                ctx.drafts.insert(field::REMOVE, c.id.clone());
                ui.invalidate();
            }
        }
    }
    // Only connections an older version left in the password vault still need it, once.
    let waiting_for_vault = conns.iter().any(|c| {
        needs_secrets(c)
            && matches!(status_of(ctx.data, &c.id).map(|r| &r.status), Some(ConnectionStatus::Blocked(r)) if r.contains("vault"))
    });
    if !ctx.data.vault_unlocked && waiting_for_vault {
        ui.form_row("vault", "", |_| {}).subtitle(tr(
            "Some connections still keep a password or key in your password vault. Unlock Passwords once and they connect.",
        ));
    }
    let mut add = None;
    ui.form_row("add", "", |ui| {
        ui.spacer();
        if conns.len() < MAX_CONNECTIONS {
            for kind in [FormKind::Proxy, FormKind::WireGuard, FormKind::Tor] {
                let title = match kind {
                    FormKind::Proxy => tr("Add Proxy…"),
                    FormKind::WireGuard => tr("Add WireGuard…"),
                    FormKind::Tor => tr("Add Tor…"),
                };
                if ui.button(kind.key()).label(title).clicked() {
                    add = Some(kind);
                }
            }
        }
    });
    if let Some(kind) = add {
        open_form(ui, ctx, kind, None);
    }
    sheet(ui, ctx);
}

/// Opens the sheet for a new connection of `kind`, or to edit `existing`.
fn open_form(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, kind: FormKind, existing: Option<&Connection>) {
    for key in field::SHEET {
        ctx.drafts.remove(key);
    }
    ctx.drafts.remove(field::REMOVE);
    let mut set = |key: &'static str, value: String| {
        ctx.drafts.insert(key, value);
    };
    set(field::FORM, kind.key().to_owned());
    set(field::SAVES, ctx.data.network_saves.to_string());
    if let Some(c) = existing {
        set(field::ID, c.id.clone());
        set(field::NAME, c.name.clone());
        match &c.kind {
            ConnectionKind::Proxy(p) => {
                set(field::SCHEME, index_of(&ProxyScheme::ALL, &p.scheme).to_string());
                set(field::HOST, p.host.clone());
                set(field::PORT, p.port.to_string());
                set(field::USER, p.username.clone());
                if p.has_auth() {
                    set(field::SAVED_PASSWORD, "1".to_owned());
                }
            }
            ConnectionKind::Tor(t) => {
                if t.use_bridges {
                    set(field::USE_BRIDGES, "1".to_owned());
                }
                set(field::BRIDGES, t.bridges.join("; "));
                set(field::EXIT, t.exit_country.clone());
                set(field::ISOLATION, index_of(&TorIsolation::ALL, &t.isolation).to_string());
            }
            ConnectionKind::WireGuard(_) | ConnectionKind::Direct => {}
        }
    }
    // A config read for an earlier sheet is not this one's.
    ui.send(Msg::ClearWireGuardImport);
    ui.invalidate();
}

fn close_form(ctx: &mut Ctx<'_>) {
    for key in field::SHEET {
        ctx.drafts.remove(key);
    }
}

fn index_of<T: PartialEq>(all: &[T], value: &T) -> usize {
    all.iter().position(|v| v == value).unwrap_or(0)
}

/// The WireGuard config of the sheet: a newly read one (with its keys), else the edited
/// connection's.
fn wireguard_of(ctx: &Ctx<'_>) -> Option<(WgConfig, Option<WgSecrets>)> {
    if let Some(Ok((config, _))) = &ctx.data.wireguard_import {
        let (stored, secrets) = config.clone().split_secrets();
        return Some((stored, Some(secrets)));
    }
    let id = ctx.drafts.get(field::ID)?;
    match &ctx.config.network.connection(id)?.kind {
        ConnectionKind::WireGuard(w) => Some((w.clone(), None)),
        _ => None,
    }
}

/// The add/edit sheet (it animates out after closing, so it is built while the page shows).
fn sheet(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let kind = ctx.drafts.get(field::FORM).and_then(|k| FormKind::from_key(k));
    // The browser saved it: it closes.
    if kind.is_some() && ctx.drafts.get(field::SAVES) != Some(&ctx.data.network_saves.to_string()) {
        close_form(ctx);
    }
    let kind = ctx.drafts.get(field::FORM).and_then(|k| FormKind::from_key(k));
    let mut open = kind.is_some();
    let mut save = false;
    let mut cancel = false;
    let editing = ctx.drafts.contains_key(field::ID);
    let wg = wireguard_of(ctx);
    let field_width = ui.theme().theme.controls.settings.field_width;
    let gap = ui.theme().theme.controls.form.control_gap;
    ui.sheet("connection-sheet", &mut open, |ui| {
        let Some(kind) = kind else { return };
        let title = match (kind, editing) {
            (_, true) => tr("Edit Connection"),
            (FormKind::Proxy, false) => tr("New Proxy"),
            (FormKind::WireGuard, false) => tr("New WireGuard Connection"),
            (FormKind::Tor, false) => tr("New Tor Connection"),
        };
        ui.label(title).text_role(TextRole::Headline);
        ui.form("form", |ui| {
            let mut section = ui.form_section("fields", |ui| {
                let name = ctx.drafts.entry(field::NAME).or_default();
                ui.form_row("name", tr("Name"), |ui| {
                    ui.text_field("field", name).placeholder(tr("Optional")).width(field_width);
                });
                match kind {
                    FormKind::Proxy => proxy_fields(ui, ctx, field_width),
                    FormKind::WireGuard => wireguard_fields(ui, ctx, wg.as_ref().map(|(w, _)| w), field_width),
                    FormKind::Tor => tor_fields(ui, ctx, field_width),
                }
            });
            let note = match kind {
                FormKind::Proxy => tr(
                    "The password is stored encrypted with this device's key, not in the settings file. Names are always resolved by the proxy.",
                ),
                FormKind::WireGuard => tr(
                    "Keys are stored encrypted with this device's key. Scripts in the config (PostUp and the like) are never run.",
                ),
                FormKind::Tor => tr(
                    "Per site, every site gets its own Tor circuit. This is Tor in Axion, not Tor Browser: pages can still recognise your browser.",
                ),
            };
            section = section.note(note);
            drop(section);
        });
        if let Some(error) = ctx.drafts.get(field::ERROR).filter(|e| !e.is_empty()) {
            ui.label(error).text_role(TextRole::Subheadline).color(axion_kit::ColorRole::Destructive);
        }
        ui.row("buttons", |ui| {
            ui.spacer();
            cancel = ui.button("cancel").label(tr("Cancel")).clicked();
            save = ui.button("save").label(tr("Save")).default_button().clicked();
        })
        .gap(gap);
    });
    if !open || cancel {
        if kind.is_some() {
            close_form(ctx);
            ui.invalidate();
        }
        return;
    }
    if save && let Some(kind) = kind {
        match draft(ctx, kind, wg) {
            Ok(draft) => {
                ctx.drafts.remove(field::ERROR);
                ui.send(Msg::Run(Outcome::Network(NetRequest::Save(Box::new(draft)))));
            }
            Err(error) => {
                ctx.drafts.insert(field::ERROR, error);
            }
        }
        ui.invalidate();
    }
}

fn proxy_fields(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, width: f32) {
    let labels: Vec<&str> = ProxyScheme::ALL.iter().map(|s| s.label()).collect();
    let scheme = ctx.drafts.entry(field::SCHEME).or_default();
    let mut i: usize = scheme.parse().unwrap_or(0);
    ui.form_row("scheme", tr("Type"), |ui| {
        ui.segmented("scheme", &mut i, &labels);
    });
    *scheme = i.to_string();
    let saved = ctx.drafts.contains_key(field::SAVED_PASSWORD);
    let text_row = |ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, key: &'static str, label: &str, hint: &str| {
        let value = ctx.drafts.entry(key).or_default();
        ui.form_row(key, label, |ui| {
            ui.text_field("field", value).placeholder(hint).width(width);
        });
    };
    text_row(ui, ctx, field::HOST, tr("Host"), "proxy.example.net");
    text_row(ui, ctx, field::PORT, tr("Port"), "1080");
    text_row(ui, ctx, field::USER, tr("User name"), tr("Optional"));
    let password = ctx.drafts.entry(field::PASSWORD).or_default();
    let hint = if saved { tr("Saved. Type to change it") } else { tr("Optional") };
    ui.form_row(field::PASSWORD, tr("Password"), |ui| {
        ui.secure_field("field", password).placeholder(hint).width(width);
    });
}

fn wireguard_fields(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, wg: Option<&WgConfig>, width: f32) {
    ui.form_row("conf", tr("Config file (.conf)"), |ui| {
        ui.button("import").label(tr("Import…")).on_click(Msg::Run(Outcome::Network(NetRequest::ImportConf)));
        ui.button("paste")
            .label(tr("Paste from Clipboard"))
            .on_click(Msg::Run(Outcome::Network(NetRequest::PasteConf)));
    });
    let path = ctx.drafts.entry(field::PATH).or_default();
    let mut load = false;
    ui.form_row("path", tr("Or a path"), |ui| {
        ui.text_field("field", path).placeholder("~/wg0.conf").width(width);
        load = ui.button("load").label(tr("Load")).clicked();
    });
    if load && !path.trim().is_empty() {
        let typed = path.trim();
        let path = typed.strip_prefix("~/").map_or_else(
            || PathBuf::from(typed),
            |rest| std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(rest),
        );
        ui.send(Msg::Run(Outcome::Network(NetRequest::LoadConf(path))));
    }
    if let Some(wg) = wg {
        let endpoint = wg.peers.iter().find(|p| !p.endpoint.is_empty()).map_or("", |p| p.endpoint.as_str());
        ui.form_row("peer", tr("Peer"), |ui| {
            ui.label(endpoint).secondary();
        });
        ui.form_row("addresses", tr("Addresses"), |ui| {
            ui.label(&wg.interface.addresses.join(", ")).secondary();
        });
        if !wg.interface.dns.is_empty() {
            ui.form_row("dns", "DNS", |ui| {
                ui.label(&wg.interface.dns.join(", ")).secondary();
            });
        }
    }
    match &ctx.data.wireguard_import {
        Some(Ok((_, ignored))) => {
            let mut note = tr("Config read.").to_owned();
            if !ignored.is_empty() {
                note.push(' ');
                note.push_str(&tr_fmt!("Ignored: {items}.", items = ignored.join(", ")));
            }
            ui.form_row("read", "", |_| {}).subtitle(&note);
        }
        Some(Err(message)) => {
            ui.form_row("read", "", |ui| {
                ui.label(message).text_role(TextRole::Subheadline).color(axion_kit::ColorRole::Destructive);
            });
        }
        None => {}
    }
}

fn tor_fields(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, width: f32) {
    let mut bridges = ctx.drafts.contains_key(field::USE_BRIDGES);
    ui.form_switch("bridges-on", tr("Use bridges"), &mut bridges);
    if bridges {
        ctx.drafts.insert(field::USE_BRIDGES, "1".to_owned());
        let value = ctx.drafts.entry(field::BRIDGES).or_default();
        ui.form_row("bridges", tr("Bridges"), |ui| {
            ui.text_field("field", value).placeholder(tr("Separated by ;")).width(width);
        });
    } else {
        ctx.drafts.remove(field::USE_BRIDGES);
    }
    let exit = ctx.drafts.entry(field::EXIT).or_default();
    ui.form_row("exit", tr("Exit country"), |ui| {
        ui.text_field("field", exit).placeholder(tr("Any (or a code such as de)")).width(width);
    })
    .subtitle(tr("Leave it empty unless you need it: a fixed country narrows the crowd you blend into."));
    let labels: Vec<&str> = TorIsolation::ALL.iter().map(|m| isolation_label(*m)).collect();
    let isolation = ctx.drafts.entry(field::ISOLATION).or_default();
    let mut i: usize = isolation.parse().unwrap_or(0);
    ui.form_row("isolation", tr("Circuits"), |ui| {
        ui.popup("popup", &mut i, &labels);
    });
    *isolation = i.to_string();
}

/// The connection the sheet describes, or what is wrong with it.
fn draft(
    ctx: &Ctx<'_>,
    kind: FormKind,
    wg: Option<(WgConfig, Option<WgSecrets>)>,
) -> Result<ConnectionDraft, String> {
    let get = |key: &str| ctx.drafts.get(key).map_or("", |v| v.as_str());
    let mut draft = ConnectionDraft {
        id: ctx.drafts.get(field::ID).cloned(),
        name: get(field::NAME).trim().to_owned(),
        kind: ConnectionKind::Direct,
        password: None,
        wireguard: None,
    };
    match kind {
        FormKind::Proxy => {
            let port = get(field::PORT)
                .trim()
                .parse::<u16>()
                .map_err(|_| tr("The port is a number from 1 to 65535.").to_owned())?;
            let scheme =
                ProxyScheme::ALL.get(get(field::SCHEME).parse().unwrap_or(0)).copied().unwrap_or_default();
            let proxy = ProxyConfig {
                scheme,
                host: get(field::HOST).trim().to_owned(),
                port,
                username: get(field::USER).trim().to_owned(),
            };
            proxy.validate().map_err(|e| e.to_string())?;
            if draft.name.is_empty() {
                draft.name = format!("{} {}", proxy.scheme.label(), proxy.host);
            }
            let password = get(field::PASSWORD);
            draft.password = (!password.is_empty()).then(|| Secret::new(password.to_owned()));
            draft.kind = ConnectionKind::Proxy(proxy);
        }
        FormKind::WireGuard => {
            let (config, secrets) = wg.ok_or_else(|| tr("Import a WireGuard config first.").to_owned())?;
            if draft.name.is_empty() {
                draft.name = config
                    .peers
                    .iter()
                    .find_map(|p| axion_net::wgconf::split_endpoint(&p.endpoint).map(|(h, _)| h.to_owned()))
                    .unwrap_or_else(|| "WireGuard".to_owned());
            }
            draft.wireguard = secrets;
            draft.kind = ConnectionKind::WireGuard(config);
        }
        FormKind::Tor => {
            let tor = TorConfig {
                use_bridges: ctx.drafts.contains_key(field::USE_BRIDGES),
                bridges: get(field::BRIDGES)
                    .split([';', '|'])
                    .map(|b| b.trim().to_owned())
                    .filter(|b| !b.is_empty())
                    .collect(),
                exit_country: get(field::EXIT).trim().to_ascii_lowercase(),
                isolation: TorIsolation::ALL
                    .get(get(field::ISOLATION).parse().unwrap_or(0))
                    .copied()
                    .unwrap_or_default(),
            };
            tor.validate().map_err(|e| e.to_string())?;
            if draft.name.is_empty() {
                draft.name = "Tor".to_owned();
            }
            draft.kind = ConnectionKind::Tor(tor);
        }
    }
    Ok(draft)
}

// ---- Routes and site rules ----

/// "Direct" and the connections' names (the routes a popup offers after its own first ones).
fn route_names(config: &Config) -> Vec<String> {
    let conns = config.network.connections.iter().take(MAX_CONNECTIONS);
    std::iter::once(tr("Direct").to_owned()).chain(conns.map(|c| c.name.clone())).collect()
}

/// The index of `target` among "Direct" and the connections.
fn target_index(config: &Config, target: &Target) -> usize {
    match target {
        Target::Direct => 0,
        Target::Connection(id) => {
            config.network.connections.iter().position(|c| &c.id == id).map_or(0, |p| p + 1)
        }
    }
}

fn default_route(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let names = route_names(ctx.config);
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    let before = target_index(ctx.config, &ctx.config.network.default_connection);
    let mut i = before;
    ui.popup("popup", &mut i, &labels);
    if i != before {
        ctx.config.network.default_connection = target_at(&ctx.config.network.connections, i);
        ui.mark_changed();
    }
}

fn private_route(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let mut names = vec![tr("Same as This Account").to_owned()];
    names.extend(route_names(ctx.config));
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    let before = match &ctx.config.network.private_connection {
        None => 0,
        Some(target) => target_index(ctx.config, target) + 1,
    };
    let mut i = before;
    ui.popup("popup", &mut i, &labels);
    if i != before {
        ctx.config.network.private_connection = match i {
            0 => None,
            n => Some(target_at(&ctx.config.network.connections, n - 1)),
        };
        ui.mark_changed();
    }
}

/// The rules (host, route popup, remove), then a row to add one.
fn site_rules(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let names = route_names(ctx.config);
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut changed = None;
    let mut remove = None;
    let rules: Vec<(String, usize)> = ctx
        .config
        .network
        .site_rules
        .iter()
        .take(MAX_RULES)
        .map(|r| (r.host.clone(), target_index(ctx.config, &r.connection)))
        .collect();
    if rules.is_empty() {
        ui.form_row("none", tr("No site rules"), |_| {});
    }
    for (n, (host, before)) in rules.iter().enumerate() {
        let mut i = *before;
        ui.form_row(("rule", n), host, |ui| {
            ui.popup("route", &mut i, &labels);
            if ui.button("remove").label(tr("Remove")).clicked() {
                remove = Some(n);
            }
        });
        if i != *before {
            changed = Some((n, i));
        }
    }
    let network = &mut ctx.config.network;
    if let Some((n, i)) = changed {
        let target = target_at(&network.connections, i);
        if let Some(rule) = network.site_rules.get_mut(n) {
            rule.connection = target;
            ui.mark_changed();
        }
    }
    if let Some(n) = remove {
        network.site_rules.remove(n);
        ui.mark_changed();
    }
    if network.site_rules.len() >= MAX_RULES {
        return;
    }
    let field_width = ui.theme().theme.controls.settings.field_width;
    let target = ctx.drafts.get(field::RULE_TARGET).and_then(|t| t.parse().ok()).unwrap_or(0usize);
    let mut new_target = target.min(labels.len().saturating_sub(1));
    let host = ctx.drafts.entry(field::RULE_HOST).or_default();
    let mut add = false;
    ui.form_row("add", tr("Add a site"), |ui| {
        ui.text_field("field", host)
            .placeholder("example.com")
            .width(field_width)
            .on_submit(Msg::Submit(field::RULE_HOST));
        ui.popup("route", &mut new_target, &labels);
        add = ui.button("add").label(tr("Add")).clicked();
    });
    ctx.drafts.insert(field::RULE_TARGET, new_target.to_string());
    if add || ctx.submitted == Some(field::RULE_HOST) {
        let text = ctx.drafts.get(field::RULE_HOST).cloned().unwrap_or_default();
        if axion_net::normalize_host(&text).is_some() {
            let mut routing = network.routing();
            routing.set_site_rule(&text, Some(target_at(&network.connections, new_target)));
            network.site_rules = routing.site_rules;
            ctx.drafts.remove(field::RULE_HOST);
            ui.mark_changed();
        }
    }
}

// ---- Secure DNS, check my IP ----

/// The provider whose address is set, if it is one of the list.
fn provider(config: &Config) -> Option<usize> {
    DNS_PROVIDERS.iter().position(|(_, t)| *t == config.preferences.secure_dns.template)
}

/// The provider popup: one of the list, or an address of one's own.
const DNS_PROVIDER: Bind<Option<usize>> = Bind {
    key: "preferences.secure_dns.template",
    get: provider,
    set: |c, v| {
        c.preferences.secure_dns.template = match v.and_then(|i| DNS_PROVIDERS.get(i)) {
            Some((_, template)) => (*template).to_owned(),
            // "Other": the field shows (it was a provider's address, which it no longer is).
            None if provider(c).is_some() => String::new(),
            None => std::mem::take(&mut c.preferences.secure_dns.template),
        };
    },
};

fn dns_options() -> Vec<(Option<usize>, &'static str)> {
    let mut options: Vec<(Option<usize>, &'static str)> =
        DNS_PROVIDERS.iter().enumerate().map(|(i, (name, _))| (Some(i), *name)).collect();
    options.push((None, tr_mark("Other Address")));
    options
}

/// Why Secure DNS does not apply now, or that its address is not usable.
fn dns_notes(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let dns = &ctx.config.preferences.secure_dns;
    let routed = ctx.config.network.default_connection != Target::Direct;
    let mut lines = Vec::new();
    if dns.mode == DnsMode::Custom && !valid_template(&dns.template) {
        lines.push(tr(
            "Pick a provider or enter an https:// address. Until then names are looked up automatically.",
        ));
    }
    if ctx.data.dns_unavailable {
        lines.push(tr("This Chromium build has no setting for Secure DNS, so the choice has no effect."));
    }
    if routed {
        lines.push(tr("A connection routes this account's tabs, so names are looked up through it: Secure DNS stays off."));
    }
    for (i, line) in lines.into_iter().enumerate() {
        ui.form_row(("dns-note", i), "", |_| {}).subtitle(line);
    }
}

/// The resolver's address when it is none of the providers (the popup and the field both edit
/// `preferences.secure_dns.template`).
fn dns_address(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let field_width = ui.theme().theme.controls.settings.field_width;
    let template = &mut ctx.config.preferences.secure_dns.template;
    let before = template.clone();
    ui.text_field("field", template).placeholder("https://").width(field_width);
    if *template != before {
        ui.mark_changed();
    }
}

fn check_ip(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    ui.button("check").label(tr("Check My IP")).on_click(Msg::Run(Outcome::Network(NetRequest::CheckIp)));
}

// ---- Helpers ----

fn target_at(conns: &[Connection], index: usize) -> Target {
    match index.checked_sub(1).and_then(|i| conns.get(i)) {
        Some(c) => Target::Connection(c.id.clone()),
        None => Target::Direct,
    }
}

/// Whether the connection has a password or key.
fn needs_secrets(c: &Connection) -> bool {
    match &c.kind {
        ConnectionKind::Proxy(p) => p.has_auth(),
        ConnectionKind::WireGuard(_) => true,
        _ => false,
    }
}

fn isolation_label(mode: TorIsolation) -> &'static str {
    match mode {
        TorIsolation::Site => tr("Per site"),
        TorIsolation::Context => tr("One for all"),
        TorIsolation::None => tr("Tor default"),
    }
}

/// The dot's colour and the status words.
fn status_look(status: &ConnectionStatus, kind: &ConnectionKind) -> (Hue, String) {
    match status {
        ConnectionStatus::Up { info, .. } => (Hue::Green, format!("{} · {info}", tr("Connected"))),
        ConnectionStatus::Connecting => (Hue::Blue, tr("Connecting…").to_owned()),
        ConnectionStatus::Failed(reason) | ConnectionStatus::Blocked(reason) => (Hue::Red, reason.clone()),
        ConnectionStatus::Stopped => {
            let text = if kind.is_available() { tr("Not connected") } else { tr("Coming in this build") };
            (Hue::Graphite, text.to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn rule_targets() {
        let conns = vec![Connection { id: "a".into(), name: "A".into(), kind: ConnectionKind::Direct }];
        assert_eq!(target_at(&conns, 0), Target::Direct);
        assert_eq!(target_at(&conns, 1), Target::Connection("a".into()));
        assert_eq!(target_at(&conns, 5), Target::Direct);
    }

    #[test]
    fn the_dns_provider_popup_round_trips() {
        let mut c = Config::default();
        (DNS_PROVIDER.set)(&mut c, Some(2));
        assert_eq!(c.preferences.secure_dns.template, DNS_PROVIDERS[2].1);
        assert_eq!((DNS_PROVIDER.get)(&c), Some(2));
        (DNS_PROVIDER.set)(&mut c, None);
        assert_eq!((DNS_PROVIDER.get)(&c), None);
        c.preferences.secure_dns.template = "https://dns.example/q".into();
        (DNS_PROVIDER.set)(&mut c, None);
        assert_eq!(c.preferences.secure_dns.template, "https://dns.example/q", "an own address stays");
    }

    #[test]
    fn the_sheet_makes_a_proxy_draft() {
        let mut config = Config::default();
        let data = SettingsData::default();
        let mut drafts: HashMap<&'static str, String> = HashMap::new();
        drafts.insert(field::HOST, "proxy.example.net".into());
        drafts.insert(field::PORT, "x".into());
        let ctx = Ctx { config: &mut config, data: &data, drafts: &mut drafts, submitted: None };
        assert!(draft(&ctx, FormKind::Proxy, None).is_err(), "a port that is no number");
        ctx.drafts.insert(field::PORT, "1080".into());
        ctx.drafts.insert(field::PASSWORD, "pw".into());
        let d = draft(&ctx, FormKind::Proxy, None).unwrap();
        assert_eq!(d.name, "SOCKS5 proxy.example.net");
        assert!(d.password.is_some());
        assert!(matches!(d.kind, ConnectionKind::Proxy(ref p) if p.port == 1080));
        assert!(draft(&ctx, FormKind::WireGuard, None).is_err(), "WireGuard needs a config");
    }
}

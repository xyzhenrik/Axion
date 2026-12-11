//! Settings › Network & VPN: the connections (proxy, WireGuard, Tor) with their state, the
//! form to add or edit one, the routes (this account, private tabs, per-site rules) and the
//! privacy switches. Secrets typed here go to the vault (see `crate::network`), never to
//! `config.toml`.

#![allow(dead_code)] // Logic of a pane E6b–d rebuild on the kit: unused until they do.

use axion_net::{Connection, ConnectionKind, ConnectionStatus, Secret, Target, TorIsolation, WgSecrets};

use super::*;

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionRow {
    pub id: String,
    pub status: ConnectionStatus,
    /// How far a starting connection has come ("Bootstrapping 40%: loading relays").
    pub progress: Option<String>,
}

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
fn status_look(status: &ConnectionStatus, kind: &ConnectionKind) -> (Color, String) {
    let green = Color::rgb(0x30B050);
    let red = Color::rgb(0xE2453A);
    let grey = Color::rgb(0x8E8E93);
    match status {
        ConnectionStatus::Up { info, .. } => (green, format!("{} · {info}", tr("Connected"))),
        ConnectionStatus::Connecting => (Color::rgb(0x0A84FF), tr("Connecting…").to_owned()),
        ConnectionStatus::Failed(reason) => (red, reason.clone()),
        ConnectionStatus::Blocked(reason) => (red, reason.clone()),
        ConnectionStatus::Stopped => {
            let text = if kind.is_available() { tr("Not connected") } else { tr("Coming in this build") };
            (grey, text.to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_targets() {
        let conns = vec![Connection { id: "a".into(), name: "A".into(), kind: ConnectionKind::Direct }];
        assert_eq!(target_at(&conns, 0), Target::Direct);
        assert_eq!(target_at(&conns, 1), Target::Connection("a".into()));
        assert_eq!(target_at(&conns, 5), Target::Direct);
    }
}

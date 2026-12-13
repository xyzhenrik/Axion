//! [`NetManager`]: owns the named connections, starts and stops their tunnels, and turns the
//! routing rules into what the browser engine is told (a [`Plan`]).
//!
//! The kill switch lives here: a route to a connection that is not up never becomes a direct
//! route. It becomes the *sink* (a loopback SOCKS5 server that refuses everything), so the
//! requests fail with a proxy error that the browser turns into an explanatory page.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use crate::NetError;
use crate::connection::{Connection, ConnectionKind, ProxyScheme};
use crate::pac::{self, PacProxyKind, PacTarget};
use crate::proxy::{ProxyMonitor, ProxyTimings, ProxyTunnel, SocksUpstream};
use crate::route::{RouteQuery, RoutingConfig, Target};
use crate::secret::{Credentials, Secret};
use crate::secrets::{SecretError, SecretStore};
use crate::server::{LocalServer, ServerOptions};
use crate::tunnel::{Tunnel, TunnelStatus};

/// Knobs of the manager (from `[network]` in the settings).
#[derive(Clone, Debug)]
pub struct NetOptions {
    pub timings: ProxyTimings,
    pub server: ServerOptions,
    /// Where backends may keep state (Tor's cache, …).
    pub data_dir: std::path::PathBuf,
    /// How long a WireGuard handshake may stay unanswered (`network.wireguard_handshake_timeout_secs`).
    pub wireguard_handshake_timeout: Duration,
    /// Heavy background work (Tor's bootstrap) runs at low CPU priority.
    pub background_priority: bool,
    /// Worker threads of the Tor client.
    pub tor_worker_threads: usize,
}

impl Default for NetOptions {
    fn default() -> Self {
        Self {
            timings: ProxyTimings::default(),
            server: ServerOptions::default(),
            data_dir: std::env::temp_dir(),
            wireguard_handshake_timeout: Duration::from_secs(20),
            background_priority: true,
            tor_worker_threads: 2,
        }
    }
}

/// What a backend gets to build a tunnel.
#[derive(Clone, Debug)]
pub struct TunnelOptions {
    pub server: ServerOptions,
    pub connect_timeout: Duration,
    pub data_dir: std::path::PathBuf,
    pub wireguard_handshake_timeout: Duration,
    pub background_priority: bool,
    pub tor_worker_threads: usize,
}

/// How a connection is doing, for the UI and the routing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionStatus {
    /// Not started (nothing needs it yet).
    Stopped,
    Connecting,
    Up {
        since: SystemTime,
        info: String,
    },
    /// Started and not working (down, unreachable, refused our login, …).
    Failed(String),
    /// Cannot start: the vault is locked, the kind is not in this build, the config is bad.
    Blocked(String),
}

impl ConnectionStatus {
    pub fn is_up(&self) -> bool {
        matches!(self, ConnectionStatus::Up { .. })
    }

    /// A one-line state for lists.
    pub fn summary(&self) -> &str {
        match self {
            ConnectionStatus::Stopped => "Not started",
            ConnectionStatus::Connecting => "Connecting…",
            ConnectionStatus::Up { .. } => "Connected",
            ConnectionStatus::Failed(r) | ConnectionStatus::Blocked(r) => r,
        }
    }
}

impl From<TunnelStatus> for ConnectionStatus {
    fn from(s: TunnelStatus) -> Self {
        match s {
            TunnelStatus::Stopped => ConnectionStatus::Stopped,
            TunnelStatus::Connecting => ConnectionStatus::Connecting,
            TunnelStatus::Up { since, info } => ConnectionStatus::Up { since, info },
            TunnelStatus::Failed(r) => ConnectionStatus::Failed(r),
        }
    }
}

/// Something changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetEvent {
    pub id: String,
    pub name: String,
    pub status: ConnectionStatus,
    /// The status before.
    pub was: ConnectionStatus,
}

/// What Chromium's `proxy` preference should be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProxySetting {
    /// No proxy (Chromium's default).
    Direct,
    /// `socks5://host:port`, `http://host:port`, `https://host:port`.
    Fixed(String),
    /// A PAC script (see [`pac`]).
    Pac(String),
}

/// What one browser context (account tabs, private tabs) is set to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextPlan {
    pub setting: ProxySetting,
    /// Some traffic of this context is routed: turn on the leak protections.
    pub leak_protection: bool,
    /// Ids of the connections this context uses that are not up right now (their traffic is
    /// blocked, or goes direct when the kill switch is off).
    pub down: Vec<String>,
}

/// Login for a proxy Chromium asks about (`GetAuthCredentials`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyLogin {
    pub host: String,
    pub port: u16,
    pub credentials: Credentials,
}

/// How the app's own requests (weather, ...) reach a host: the route a tab would take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppRoute {
    /// No connection is set up for the host: connect directly.
    Direct,
    /// Through this proxy, with its login if it has one.
    Proxy { scheme: ProxyScheme, host_port: String, login: Option<Credentials> },
    /// The host is routed through a connection that is not up (and the kill switch is on):
    /// nothing may be sent. The text says why.
    Blocked(String),
}

impl AppRoute {
    /// The proxy as a URL (`http://user:pass@host:port`), credentials percent-encoded.
    pub fn proxy_url(&self) -> Option<String> {
        let Self::Proxy { scheme, host_port, login } = self else { return None };
        let scheme = match scheme {
            // `socks5h`: the proxy resolves the host name (a plain `socks5` makes ureq resolve it
            // on this machine first: a DNS leak past a Tor or VPN route).
            ProxyScheme::Socks5 => "socks5h",
            ProxyScheme::Http => "http",
            ProxyScheme::Https => "https",
        };
        let enc = |s: &str| -> String {
            s.bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                        (b as char).to_string()
                    }
                    _ => format!("%{b:02X}"),
                })
                .collect()
        };
        Some(match login {
            Some(c) => format!("{scheme}://{}:{}@{host_port}", enc(&c.username), enc(c.password.expose())),
            None => format!("{scheme}://{host_port}"),
        })
    }
}

/// Everything the engine is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub normal: ContextPlan,
    pub private: ContextPlan,
    pub logins: Vec<ProxyLogin>,
}

enum Running {
    Tunnel {
        tunnel: Arc<dyn Tunnel>,
        _front: LocalServer,
    },
    /// A proxy Chromium talks to itself; we only watch it.
    Monitor(Arc<ProxyMonitor>),
}

impl Running {
    fn status(&self) -> TunnelStatus {
        match self {
            Running::Tunnel { tunnel, .. } => tunnel.status(),
            Running::Monitor(m) => m.status(),
        }
    }

    fn stop(&self) {
        match self {
            Running::Tunnel { tunnel, .. } => tunnel.stop(),
            Running::Monitor(m) => m.stop(),
        }
    }

    fn tunnel(&self) -> Option<&Arc<dyn Tunnel>> {
        match self {
            Running::Tunnel { tunnel, .. } => Some(tunnel),
            Running::Monitor(_) => None,
        }
    }
}

/// How Chromium reaches a started connection.
#[derive(Clone)]
struct Gateway {
    target: PacTarget,
    /// Host and port the credentials are for (Chromium asks with these).
    login: Option<(String, u16, Credentials)>,
}

struct Entry {
    conn: Connection,
    status: ConnectionStatus,
    /// Bumped by every start and stop: a worker that finds it changed throws its work away.
    generation: u64,
    running: Option<Running>,
    gateway: Option<Gateway>,
    /// The thread that is still stopping the previous run (a Tor runtime takes seconds to wind
    /// down, and must be gone before the same state directory opens again).
    stopping: Option<std::thread::JoinHandle<()>>,
}

struct Inner {
    routing: RoutingConfig,
    entries: HashMap<String, Entry>,
    events: Vec<NetEvent>,
    sink: Option<LocalServer>,
}

pub type Waker = Box<dyn Fn() + Send + Sync>;

/// Replaces the backends that build tunnels (tests): `None` falls back to the real one.
#[doc(hidden)]
pub type TunnelFactory = Arc<dyn Fn(&Connection) -> Option<Result<Arc<dyn Tunnel>, NetError>> + Send + Sync>;

struct Shared {
    inner: Mutex<Inner>,
    secrets: Arc<dyn SecretStore>,
    options: NetOptions,
    /// Builds the tunnels instead of the real backends (tests).
    factory: Mutex<Option<TunnelFactory>>,
    waker: Mutex<Option<Waker>>,
}

/// The connection manager. Cheap to clone (it is a handle).
#[derive(Clone)]
pub struct NetManager {
    shared: Arc<Shared>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl NetManager {
    pub fn new(secrets: Arc<dyn SecretStore>, options: NetOptions) -> Self {
        Self {
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    routing: RoutingConfig::default(),
                    entries: HashMap::new(),
                    events: Vec::new(),
                    sink: None,
                }),
                secrets,
                options,
                factory: Mutex::new(None),
                waker: Mutex::new(None),
            }),
        }
    }

    /// Builds tunnels with this instead of the real backends (tests).
    #[doc(hidden)]
    pub fn set_tunnel_factory(&self, factory: Option<TunnelFactory>) {
        *lock(&self.shared.factory) = factory;
    }

    /// Called from worker threads when a status may have changed (wake the UI loop).
    pub fn set_waker(&self, waker: Option<Waker>) {
        *lock(&self.shared.waker) = waker;
    }

    fn wake(shared: &Shared) {
        if let Some(w) = lock(&shared.waker).as_ref() {
            w();
        }
    }

    pub fn routing(&self) -> RoutingConfig {
        lock(&self.shared.inner).routing.clone()
    }

    /// Applies new settings. Connections that are gone are stopped; connections whose
    /// definition changed are stopped and, if they were running, started again.
    pub fn set_routing(&self, routing: RoutingConfig) {
        let mut restart = Vec::new();
        {
            let mut inner = lock(&self.shared.inner);
            let ids: Vec<String> = routing.connections.iter().map(|c| c.id.clone()).collect();
            let gone: Vec<String> = inner.entries.keys().filter(|k| !ids.contains(k)).cloned().collect();
            for id in gone {
                if let Some(mut e) = inner.entries.remove(&id) {
                    Self::halt(&mut e);
                }
            }
            for conn in &routing.connections {
                match inner.entries.get_mut(&conn.id) {
                    Some(e) if e.conn == *conn => {}
                    Some(e) => {
                        let active = !matches!(e.status, ConnectionStatus::Stopped);
                        Self::halt(e);
                        e.conn = conn.clone();
                        e.status = ConnectionStatus::Stopped;
                        if active {
                            restart.push(conn.id.clone());
                        }
                    }
                    None => {
                        inner.entries.insert(
                            conn.id.clone(),
                            Entry {
                                conn: conn.clone(),
                                status: ConnectionStatus::Stopped,
                                generation: 0,
                                running: None,
                                gateway: None,
                                stopping: None,
                            },
                        );
                    }
                }
            }
            inner.routing = routing;
        }
        for id in restart {
            self.start(&id);
        }
    }

    /// Stops what runs, on a thread of its own: stopping may take seconds (Tor winds its runtime
    /// down) and this is called with the manager locked from the UI thread.
    fn halt(entry: &mut Entry) {
        entry.generation += 1;
        entry.gateway = None;
        let Some(r) = entry.running.take() else { return };
        let before = entry.stopping.take();
        let spawned = std::thread::Builder::new().name("net-stop".into()).spawn(move || {
            if let Some(b) = before {
                let _ = b.join();
            }
            r.stop();
        });
        match spawned {
            Ok(handle) => entry.stopping = Some(handle),
            Err(e) => tracing::error!(error = %e, "could not start the stop thread"),
        }
    }

    pub fn status(&self, id: &str) -> Option<ConnectionStatus> {
        lock(&self.shared.inner).entries.get(id).map(|e| e.status.clone())
    }

    pub fn connection(&self, id: &str) -> Option<Connection> {
        lock(&self.shared.inner).entries.get(id).map(|e| e.conn.clone())
    }

    /// Starts every connection a kind of tab can use (those named by the default and the site
    /// rules). Already started ones are left alone.
    pub fn ensure_started(&self, private: bool) {
        let ids: Vec<String> = {
            let inner = lock(&self.shared.inner);
            inner
                .routing
                .targets_for(private)
                .iter()
                .filter_map(|t| t.connection_id().map(str::to_owned))
                .collect()
        };
        for id in ids {
            let needs = matches!(self.status(&id), Some(ConnectionStatus::Stopped));
            if needs {
                self.start(&id);
            }
        }
    }

    /// Starts (or restarts) a connection on a worker thread.
    pub fn start(&self, id: &str) {
        let (conn, generation, stopping) = {
            let mut inner = lock(&self.shared.inner);
            let Some(entry) = inner.entries.get_mut(id) else { return };
            Self::halt(entry);
            let stopping = entry.stopping.take();
            let was = std::mem::replace(&mut entry.status, ConnectionStatus::Connecting);
            let (conn, generation) = (entry.conn.clone(), entry.generation);
            let name = conn.name.clone();
            inner.events.push(NetEvent {
                id: id.to_owned(),
                name,
                status: ConnectionStatus::Connecting,
                was,
            });
            (conn, generation, stopping)
        };
        let shared = Arc::clone(&self.shared);
        let id = id.to_owned();
        let spawned = std::thread::Builder::new().name("net-start".into()).spawn(move || {
            if let Some(previous) = stopping {
                let _ = previous.join();
            }
            let outcome = build(&shared, &conn);
            Self::finish(&shared, &id, generation, outcome);
            Self::wake(&shared);
        });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "could not start the connection thread");
        }
    }

    fn finish(shared: &Arc<Shared>, id: &str, generation: u64, outcome: Result<(Running, Gateway), Started>) {
        let mut inner = lock(&shared.inner);
        let Some(entry) = inner.entries.get_mut(id) else {
            if let Ok((running, _)) = outcome {
                running.stop();
            }
            return;
        };
        if entry.generation != generation {
            // Stopped or restarted meanwhile: throw the work away.
            if let Ok((running, _)) = outcome {
                running.stop();
            }
            return;
        }
        let was = entry.status.clone();
        let status = match outcome {
            Ok((running, gateway)) => {
                let status: ConnectionStatus = running.status().into();
                entry.running = Some(running);
                entry.gateway = Some(gateway);
                status
            }
            Err(Started::Blocked(reason)) => ConnectionStatus::Blocked(reason),
            Err(Started::Failed(reason)) => ConnectionStatus::Failed(reason),
        };
        entry.status = status.clone();
        let name = entry.conn.name.clone();
        tracing::info!(connection = %name, up = status.is_up(), state = status.summary(), "connection started");
        inner.events.push(NetEvent { id: id.to_owned(), name, status, was });
    }

    pub fn stop(&self, id: &str) {
        let mut inner = lock(&self.shared.inner);
        let Some(entry) = inner.entries.get_mut(id) else { return };
        Self::halt(entry);
        let was = std::mem::replace(&mut entry.status, ConnectionStatus::Stopped);
        let name = entry.conn.name.clone();
        if was != ConnectionStatus::Stopped {
            inner.events.push(NetEvent { id: id.to_owned(), name, status: ConnectionStatus::Stopped, was });
        }
    }

    /// Stops everything (the browser is closing).
    pub fn shutdown(&self) {
        let mut inner = lock(&self.shared.inner);
        let mut pending = Vec::new();
        for entry in inner.entries.values_mut() {
            Self::halt(entry);
            pending.extend(entry.stopping.take());
            entry.status = ConnectionStatus::Stopped;
        }
        // The browser is closing: wait until everything has really stopped.
        for handle in pending {
            let _ = handle.join();
        }
        if let Some(mut sink) = inner.sink.take() {
            sink.stop();
        }
    }

    /// Looks at the running tunnels and returns what changed since the last call. Cheap;
    /// call it every UI tick.
    pub fn poll(&self) -> Vec<NetEvent> {
        let mut inner = lock(&self.shared.inner);
        let mut changed = Vec::new();
        for (id, entry) in &mut inner.entries {
            let Some(running) = &entry.running else { continue };
            let now: ConnectionStatus = running.status().into();
            if let (ConnectionStatus::Up { .. }, ConnectionStatus::Up { .. }) = (&now, &entry.status) {
                // Still up: only the info line moves (a WireGuard handshake age), no event.
                entry.status = now;
            } else if now != entry.status {
                let was = std::mem::replace(&mut entry.status, now.clone());
                changed.push(NetEvent { id: id.clone(), name: entry.conn.name.clone(), status: now, was });
            }
        }
        inner.events.extend(changed);
        std::mem::take(&mut inner.events)
    }

    /// A page failed through this connection's proxy although it looked up: check it now
    /// (the result arrives with the next [`poll`](Self::poll)).
    pub fn report_failure(&self, id: &str) {
        let inner = lock(&self.shared.inner);
        if let Some(Running::Monitor(m)) = inner.entries.get(id).and_then(|e| e.running.as_ref()) {
            m.recheck();
        }
    }

    /// The running tunnel of a connection (not for proxies Chromium talks to itself).
    fn tunnel_of(&self, id: &str) -> Option<Arc<dyn Tunnel>> {
        lock(&self.shared.inner).entries.get(id)?.running.as_ref()?.tunnel().cloned()
    }

    /// How far a connection that is still starting has come (Tor's bootstrap).
    pub fn progress(&self, id: &str) -> Option<crate::TunnelProgress> {
        self.tunnel_of(id)?.progress()
    }

    /// The circuit that carries `host`'s traffic through a connection, if it has circuits.
    pub fn circuit_for(&self, id: &str, host: &str) -> Option<crate::CircuitInfo> {
        self.tunnel_of(id)?.circuit_for(host)
    }

    /// New circuits for `host`'s site (open connections of the site are closed).
    pub fn new_circuit(&self, id: &str, host: &str) {
        if let Some(t) = self.tunnel_of(id) {
            t.new_circuit(host);
        }
    }

    /// New circuits for everything the connection carries.
    pub fn new_identity(&self, id: &str) {
        if let Some(t) = self.tunnel_of(id) {
            t.new_identity();
        }
    }

    /// Which target a request uses.
    pub fn resolve(&self, query: &RouteQuery<'_>) -> Target {
        lock(&self.shared.inner).routing.resolve(query)
    }

    /// The engine settings for the current routing and connection states.
    pub fn plan(&self) -> Plan {
        let mut inner = lock(&self.shared.inner);
        let kill_switch = inner.routing.kill_switch;
        let mut logins = Vec::new();
        let normal = Self::plan_for(&mut inner, false, kill_switch, &mut logins, &self.shared.options);
        let private = Self::plan_for(&mut inner, true, kill_switch, &mut logins, &self.shared.options);
        logins.dedup_by(|a, b| a.host == b.host && a.port == b.port);
        Plan { normal, private, logins }
    }

    /// How the app's own request to `host` is sent: the route the user's network settings give
    /// that host in a normal tab. A routed host never falls back to a direct connection: a
    /// connection that is not up blocks the request while the kill switch is on (it goes direct
    /// only when the user turned the kill switch off, as for tabs).
    pub fn app_route(&self, host: &str) -> AppRoute {
        let inner = lock(&self.shared.inner);
        let target = inner.routing.resolve(&RouteQuery { host, private: false, tab_override: None });
        let Target::Connection(id) = target else { return AppRoute::Direct };
        let up = inner.entries.get(&id).filter(|e| e.status.is_up());
        match up.and_then(|e| e.gateway.clone()) {
            Some(g) => match g.target {
                PacTarget::Direct => AppRoute::Direct,
                PacTarget::Proxy { kind, host_port } => AppRoute::Proxy {
                    scheme: match kind {
                        PacProxyKind::Socks5 => ProxyScheme::Socks5,
                        PacProxyKind::Http => ProxyScheme::Http,
                        PacProxyKind::Https => ProxyScheme::Https,
                    },
                    host_port,
                    login: g.login.map(|(_, _, c)| c),
                },
            },
            None if inner.routing.kill_switch => {
                let name = inner.entries.get(&id).map_or_else(|| id.clone(), |e| e.conn.name.clone());
                AppRoute::Blocked(format!("The connection \"{name}\" is not up."))
            }
            None => AppRoute::Direct,
        }
    }

    fn sink_target(inner: &mut Inner, options: &NetOptions) -> PacTarget {
        if inner.sink.is_none() {
            match LocalServer::refusing(options.server) {
                Ok(s) => inner.sink = Some(s),
                Err(e) => tracing::error!(error = %e, "could not start the kill switch sink"),
            }
        }
        // Without a sink the address is a closed port: also a refusal.
        let port = inner.sink.as_ref().map_or(1, |s| s.addr().port());
        PacTarget::Proxy { kind: PacProxyKind::Socks5, host_port: format!("127.0.0.1:{port}") }
    }

    fn plan_for(
        inner: &mut Inner,
        private: bool,
        kill_switch: bool,
        logins: &mut Vec<ProxyLogin>,
        options: &NetOptions,
    ) -> ContextPlan {
        let routing = inner.routing.clone();
        let mut down = Vec::new();
        let mut leak = false;
        let mut pac_target =
            |inner: &mut Inner, t: &Target, logins: &mut Vec<ProxyLogin>, down: &mut Vec<String>| match t {
                Target::Direct => PacTarget::Direct,
                Target::Connection(id) => {
                    leak = true;
                    let gateway =
                        inner.entries.get(id).filter(|e| e.status.is_up()).and_then(|e| e.gateway.clone());
                    match gateway {
                        Some(g) => {
                            if let Some((host, port, credentials)) = g.login {
                                logins.push(ProxyLogin { host, port, credentials });
                            }
                            g.target
                        }
                        None => {
                            if !down.contains(id) {
                                down.push(id.clone());
                            }
                            if kill_switch { Self::sink_target(inner, options) } else { PacTarget::Direct }
                        }
                    }
                }
            };
        let default = pac_target(inner, routing.default_for(private), logins, &mut down);
        let rules = routing.effective_rules(private);
        let setting = if rules.is_empty() {
            match &default {
                PacTarget::Direct => ProxySetting::Direct,
                PacTarget::Proxy { kind, host_port } => ProxySetting::Fixed(format!(
                    "{}://{host_port}",
                    match kind {
                        PacProxyKind::Socks5 => "socks5",
                        PacProxyKind::Http => "http",
                        PacProxyKind::Https => "https",
                    }
                )),
            }
        } else {
            let mut list = Vec::new();
            for rule in rules {
                let t = pac_target(inner, &rule.connection, logins, &mut down);
                list.push((rule.host.clone(), t));
            }
            ProxySetting::Pac(pac::generate(&default, &list))
        };
        ContextPlan { setting, leak_protection: leak, down }
    }

    /// The address of the kill switch sink (tests).
    #[doc(hidden)]
    pub fn sink_addr(&self) -> Option<std::net::SocketAddr> {
        lock(&self.shared.inner).sink.as_ref().map(LocalServer::addr)
    }
}

enum Started {
    Blocked(String),
    Failed(String),
}

fn build(shared: &Arc<Shared>, conn: &Connection) -> Result<(Running, Gateway), Started> {
    let loaded = if conn.kind.needs_secrets() {
        shared.secrets.load(&conn.id)
    } else {
        Ok(crate::connection::ConnectionSecrets::default())
    };
    let secrets = match loaded {
        Ok(s) => s,
        Err(SecretError::Locked) => {
            return Err(Started::Blocked(
                "The secrets of this connection are still in the locked password vault (an older version put them there). Unlock Passwords once and they move out of it.".into(),
            ));
        }
        Err(e) => return Err(Started::Blocked(format!("The connection's secrets cannot be read: {e}"))),
    };
    if let Err(e) = conn.kind.validate() {
        return Err(Started::Blocked(e.to_string()));
    }
    let timings = shared.options.timings;
    let tunnel_options = TunnelOptions {
        server: shared.options.server,
        connect_timeout: timings.connect_timeout,
        data_dir: shared.options.data_dir.clone(),
        wireguard_handshake_timeout: shared.options.wireguard_handshake_timeout,
        background_priority: shared.options.background_priority,
        tor_worker_threads: shared.options.tor_worker_threads,
    };
    let fail = |e: NetError| Started::Failed(e.to_string());
    let made = lock(&shared.factory).clone().and_then(|f| f(conn));
    if let Some(made) = made {
        return front(made.map_err(fail)?, shared).map_err(fail);
    }
    match &conn.kind {
        ConnectionKind::Direct => Err(Started::Blocked("A direct connection needs no start.".into())),
        ConnectionKind::Proxy(p) => {
            if p.scheme == ProxyScheme::Socks5 && !p.has_auth() || p.scheme != ProxyScheme::Socks5 {
                let monitor = ProxyMonitor::new(p.clone(), secrets.password.clone(), timings);
                monitor.start().map_err(fail)?;
                let kind = match p.scheme {
                    ProxyScheme::Socks5 => PacProxyKind::Socks5,
                    ProxyScheme::Http => PacProxyKind::Http,
                    ProxyScheme::Https => PacProxyKind::Https,
                };
                let login = (p.scheme != ProxyScheme::Socks5 && p.has_auth()).then(|| {
                    (p.host.clone(), p.port, Credentials::new(p.username.clone(), secrets.password.expose()))
                });
                let gateway = Gateway { target: PacTarget::Proxy { kind, host_port: p.host_port() }, login };
                Ok((Running::Monitor(monitor), gateway))
            } else {
                let tunnel: Arc<dyn Tunnel> = Arc::new(ProxyTunnel::new(
                    p.clone(),
                    secrets.password.clone(),
                    timings,
                    shared.options.server,
                ));
                front(tunnel, shared).map_err(fail)
            }
        }
        ConnectionKind::WireGuard(w) => {
            let config = match &secrets.wireguard {
                Some(s) => w.clone().with_secrets(s),
                None => w.clone(),
            };
            if config.interface.private_key.is_empty() {
                return Err(Started::Blocked("The WireGuard private key is missing.".into()));
            }
            let tunnel = crate::wireguard::create(&config, &tunnel_options).map_err(|e| match e {
                NetError::NotAvailable(_) => Started::Blocked(e.to_string()),
                other => fail(other),
            })?;
            front(tunnel, shared).map_err(fail)
        }
        ConnectionKind::Tor(t) => {
            let tunnel = crate::tor::create(t, &tunnel_options).map_err(|e| match e {
                NetError::NotAvailable(_) => Started::Blocked(e.to_string()),
                other => fail(other),
            })?;
            front(tunnel, shared).map_err(fail)
        }
    }
}

/// Starts a tunnel and puts the authenticating HTTP front in front of it.
fn front(tunnel: Arc<dyn Tunnel>, shared: &Arc<Shared>) -> Result<(Running, Gateway), NetError> {
    // A tunnel that finishes starting later (Tor) wakes the UI through this.
    let weak = Arc::downgrade(shared);
    tunnel.set_notifier(Arc::new(move || {
        if let Some(shared) = weak.upgrade() {
            NetManager::wake(&shared);
        }
    }));
    let endpoint = tunnel.start()?;
    let dialer = Arc::new(SocksUpstream::local(&endpoint, shared.options.timings.connect_timeout));
    let session = Credentials::random_session();
    let server = match LocalServer::http_front(session.clone(), dialer, shared.options.server) {
        Ok(s) => s,
        Err(e) => {
            tunnel.stop();
            return Err(e.into());
        }
    };
    let addr = server.addr();
    let gateway = Gateway {
        target: PacTarget::Proxy { kind: PacProxyKind::Http, host_port: addr.to_string() },
        login: Some((addr.ip().to_string(), addr.port(), session)),
    };
    Ok((Running::Tunnel { tunnel, _front: server }, gateway))
}

/// A password for tests and tools that have none.
#[doc(hidden)]
pub fn no_password() -> Secret {
    Secret::default()
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    use std::time::Instant;

    use super::*;
    use crate::connection::TorConfig;
    use crate::secrets::NoSecrets;

    /// A backend whose start and stop are slow, as Tor's can be.
    struct Slow {
        start: Duration,
        stop: Duration,
        stopped: std::sync::atomic::AtomicBool,
    }

    impl Tunnel for Slow {
        fn start(&self) -> Result<crate::tunnel::LocalEndpoint, NetError> {
            std::thread::sleep(self.start);
            Ok(crate::tunnel::LocalEndpoint {
                addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9),
                credentials: Credentials::random_session(),
            })
        }
        fn status(&self) -> TunnelStatus {
            TunnelStatus::Connecting
        }
        fn stop(&self) {
            std::thread::sleep(self.stop);
            self.stopped.store(true, std::sync::atomic::Ordering::Release);
        }
    }

    fn manager(start: Duration, stop: Duration) -> NetManager {
        let m = NetManager::new(Arc::new(NoSecrets), NetOptions::default());
        m.set_routing(RoutingConfig {
            connections: vec![Connection {
                id: "c-1".into(),
                name: "Tor".into(),
                kind: ConnectionKind::Tor(TorConfig::default()),
            }],
            default: Target::Connection("c-1".into()),
            private: None,
            site_rules: Vec::new(),
            kill_switch: true,
        });
        m.set_tunnel_factory(Some(Arc::new(move |_| {
            let tunnel: Arc<dyn Tunnel> =
                Arc::new(Slow { start, stop, stopped: std::sync::atomic::AtomicBool::new(false) });
            Some(Ok(tunnel))
        })));
        m
    }

    fn quick(f: impl FnOnce()) -> Duration {
        let t = Instant::now();
        f();
        t.elapsed()
    }

    #[test]
    fn starting_a_slow_backend_never_blocks_the_caller() {
        let m = manager(Duration::from_secs(3), Duration::ZERO);
        let limit = Duration::from_millis(250);
        assert!(quick(|| m.ensure_started(false)) < limit, "ensure_started waits for the backend");
        assert_eq!(m.status("c-1"), Some(ConnectionStatus::Connecting));
        // While the backend is still starting, everything the UI thread calls stays quick.
        assert!(quick(|| drop(m.plan())) < limit, "plan waits");
        assert!(quick(|| drop(m.poll())) < limit, "poll waits");
        assert!(quick(|| drop(m.progress("c-1"))) < limit, "progress waits");
        // The route of a connection that is not up is the sink, never a direct route.
        assert_eq!(m.plan().normal.down, vec!["c-1".to_owned()]);
        assert!(quick(|| m.stop("c-1")) < limit, "stop waits for the start");
    }

    #[test]
    fn stopping_a_slow_backend_does_not_block_the_caller() {
        let m = manager(Duration::ZERO, Duration::from_secs(3));
        m.ensure_started(false);
        let deadline = Instant::now() + Duration::from_secs(5);
        while m.status("c-1").is_some_and(|s| s == ConnectionStatus::Stopped) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(300));
        assert!(quick(|| m.stop("c-1")) < Duration::from_millis(250), "stop waits for the backend");
        // Starting again waits for the old run on its own thread, not on the caller's.
        assert!(quick(|| m.start("c-1")) < Duration::from_millis(250), "start waits for the stop");
    }
}

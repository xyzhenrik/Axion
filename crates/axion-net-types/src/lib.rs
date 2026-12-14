//! Plain data types of the privacy network: what a connection is, how routes pick one, secrets
//! that never print, and the WireGuard `.conf` parser.
//!
//! Split out of `axion-net` so `axion-config` (and through it every frontend core) does not
//! pull in the WireGuard, Tor and TLS stacks. `axion-net` re-exports everything here.

pub mod connection;
pub mod route;
pub mod secret;
pub mod wgconf;

pub use connection::{
    Connection, ConnectionKind, ConnectionSecrets, ProxyConfig, ProxyScheme, TorConfig, TorIsolation,
    WgConfig, WgInterface, WgPeer, WgSecrets,
};
pub use route::{RouteQuery, RoutingConfig, SiteRule, Target, host_matches, host_of_url, normalize_host};
pub use secret::{Credentials, Secret};

/// Everything that can go wrong.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    /// The user's input does not make a valid connection.
    #[error("{0}")]
    Invalid(String),
    /// A backend that this build does not contain.
    #[error("{0} connections are not available in this build yet")]
    NotAvailable(&'static str),
    #[error("{0}")]
    Connect(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

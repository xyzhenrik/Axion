//! The circuit popover: opens below the circuit button in the address field of a page that
//! goes through Tor and lists the path of the site's circuit (This browser, guard, middle
//! relay, exit relay, the site), like Tor Browser's circuit display, with two actions. This is
//! what it shows; the kit draws it (`browser/screens/circuit.rs`).

/// One stop on the path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CircuitRow {
    pub kind: RowKind,
    /// Two-letter country code for the badge of a relay ("??" when unknown).
    pub badge: Option<String>,
    /// "This browser", "Germany (Guard)", "example.com".
    pub title: String,
    /// The relay's IP address (monospace); empty for the others.
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Browser,
    Relay,
    Site,
}

/// What the popover shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CircuitView {
    /// "Circuit for example.com".
    pub title: String,
    /// A line under the title: bootstrap progress, or why there is no circuit yet.
    pub status: Option<String>,
    pub rows: Vec<CircuitRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CircuitAction {
    NewCircuit,
    NewIdentity,
}

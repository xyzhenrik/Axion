//! Settings of Axion's internal pages (`axion://tasks/`, `axion://flags/` ...) and the curated
//! Chromium flags behind `axion://flags/`.
//!
//! A flag is a named experiment that turns Chromium features or switches on or off at the next
//! start, like `chrome://flags`. Axion keeps a curated list ([`CATALOG`]) plus a raw field for
//! switches the list does not cover; [`switches`] turns both into the command line Chromium is
//! started with. Switches that would undo Axion's own guarantees (the privacy network, the
//! sandbox, the profile) are refused ([`raw_switch_allowed`]).

use serde::{Deserialize, Serialize};

/// `[internal]`: the task manager, the flags page and the `chrome://` address mapping.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Internal {
    /// Open Axion's own pages for the `chrome://` addresses that have one (`chrome://settings`,
    /// `chrome://history`, `chrome://flags` ...). Off: they go to Chromium as typed. Default: on.
    pub map_chrome_urls: bool,
    /// Let Chromium's diagnostic pages through (`chrome://gpu`, `chrome://net-export` ...).
    /// Off: those addresses show the About page. Default: on.
    pub allow_diagnostic_pages: bool,
    /// Milliseconds between two readings of the task manager while it is open. At least 500.
    /// Default: 2000.
    pub task_manager_refresh_ms: u32,
    /// Ask before the task manager ends a process that has a page open. Default: on.
    pub task_manager_confirm_end: bool,
    /// List Chromium's helper processes (GPU, network, utilities) next to the tabs. Default: on.
    pub task_manager_show_helpers: bool,
    /// Ids of the flags (see [`CATALOG`]) switched on; applied after a restart.
    pub flags_enabled: Vec<String>,
    /// Ids of the flags switched off; applied after a restart.
    pub flags_disabled: Vec<String>,
    /// More Chromium switches, one or more words like `--name=value`; applied after a
    /// restart. Switches that would undo Axion's protections are ignored.
    pub flags_raw_switches: String,
}

impl Default for Internal {
    fn default() -> Self {
        Self {
            map_chrome_urls: true,
            allow_diagnostic_pages: true,
            task_manager_refresh_ms: 2000,
            task_manager_confirm_end: true,
            task_manager_show_helpers: true,
            flags_enabled: Vec::new(),
            flags_disabled: Vec::new(),
            flags_raw_switches: String::new(),
        }
    }
}

impl Internal {
    /// The refresh interval with its lower bound applied.
    pub fn refresh_interval_ms(&self) -> u32 {
        self.task_manager_refresh_ms.max(500)
    }

    /// The state of a flag.
    pub fn flag_state(&self, id: &str) -> FlagState {
        if self.flags_enabled.iter().any(|f| f == id) {
            FlagState::Enabled
        } else if self.flags_disabled.iter().any(|f| f == id) {
            FlagState::Disabled
        } else {
            FlagState::Default
        }
    }

    /// Sets a flag; unknown ids are ignored.
    pub fn set_flag(&mut self, id: &str, state: FlagState) {
        if flag(id).is_none() {
            return;
        }
        self.flags_enabled.retain(|f| f != id);
        self.flags_disabled.retain(|f| f != id);
        match state {
            FlagState::Enabled => self.flags_enabled.push(id.to_owned()),
            FlagState::Disabled => self.flags_disabled.push(id.to_owned()),
            FlagState::Default => {}
        }
    }

    /// Whether any flag or raw switch deviates from Chromium's defaults.
    pub fn has_flags(&self) -> bool {
        !self.flags_enabled.is_empty()
            || !self.flags_disabled.is_empty()
            || !self.flags_raw_switches.trim().is_empty()
    }
}

/// What a flag is set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagState {
    /// Chromium's own choice.
    Default,
    Enabled,
    Disabled,
}

impl FlagState {
    pub fn as_str(self) -> &'static str {
        match self {
            FlagState::Default => "default",
            FlagState::Enabled => "enabled",
            FlagState::Disabled => "disabled",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "default" => FlagState::Default,
            "enabled" => FlagState::Enabled,
            "disabled" => FlagState::Disabled,
            _ => return None,
        })
    }
}

/// One change to Chromium's command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// A Chromium feature switched on (`--enable-features=Name`).
    EnableFeature(&'static str),
    /// A Chromium feature switched off (`--disable-features=Name`).
    DisableFeature(&'static str),
    /// A plain switch (`--name`).
    Switch(&'static str),
}

/// A curated flag. English text: the flags page translates it.
#[derive(Clone, Copy, Debug)]
pub struct Flag {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// What "Enabled" does.
    pub enable: &'static [Change],
    /// What "Disabled" does (empty: nothing, Chromium's default already is off).
    pub disable: &'static [Change],
}

/// The curated flags: switches that work in Axion's embedded Chromium and that are safe to
/// try. Ids are stable (they are stored in `config.toml`).
pub const CATALOG: &[Flag] = &[
    Flag {
        id: "parallel-downloading",
        name: "Parallel downloading",
        description: "Speeds up downloads by splitting large files into several parallel requests.",
        enable: &[Change::EnableFeature("ParallelDownloading")],
        disable: &[Change::DisableFeature("ParallelDownloading")],
    },
    Flag {
        id: "back-forward-cache",
        name: "Back/forward cache",
        description: "Keeps pages you left in memory so Back and Forward show them instantly.",
        enable: &[Change::EnableFeature("BackForwardCache")],
        disable: &[Change::DisableFeature("BackForwardCache")],
    },
    Flag {
        id: "overlay-scrollbars",
        name: "Overlay scrollbars",
        description: "Scrollbars that float over the page and fade out, instead of taking space.",
        enable: &[Change::EnableFeature("OverlayScrollbar")],
        disable: &[Change::DisableFeature("OverlayScrollbar")],
    },
    Flag {
        id: "smooth-scrolling",
        name: "Smooth scrolling",
        description: "Animates scrolling with the mouse wheel and keyboard.",
        enable: &[],
        disable: &[Change::Switch("disable-smooth-scrolling")],
    },
    Flag {
        id: "quic",
        name: "QUIC protocol",
        description: "Lets Chromium use QUIC (HTTP/3 over UDP). Turn off if a network drops UDP.",
        enable: &[],
        disable: &[Change::Switch("disable-quic")],
    },
    Flag {
        id: "gpu-rasterization",
        name: "GPU rasterization",
        description: "Draws page content on the graphics card.",
        enable: &[Change::Switch("enable-gpu-rasterization")],
        disable: &[Change::Switch("disable-gpu-rasterization")],
    },
    Flag {
        id: "zero-copy",
        name: "Zero-copy rasterizer",
        description: "Rasterizes straight into the memory the compositor reads, saving a copy.",
        enable: &[Change::Switch("enable-zero-copy")],
        disable: &[Change::Switch("disable-zero-copy")],
    },
    Flag {
        id: "ignore-gpu-blocklist",
        name: "Override software rendering list",
        description: "Uses the graphics card even where Chromium blocks it for known driver bugs.",
        enable: &[Change::Switch("ignore-gpu-blocklist")],
        disable: &[],
    },
    Flag {
        id: "experimental-web-platform",
        name: "Experimental web platform features",
        description: "Turns on web features that are still in development.",
        enable: &[Change::Switch("enable-experimental-web-platform-features")],
        disable: &[],
    },
    Flag {
        id: "webgpu",
        name: "Unsafe WebGPU",
        description: "Exposes the WebGPU API to every site, also where Chromium has not cleared it.",
        enable: &[Change::Switch("enable-unsafe-webgpu")],
        disable: &[],
    },
    Flag {
        id: "force-dark-pages",
        name: "Dark mode for web contents",
        description: "Darkens pages that have no dark theme of their own.",
        enable: &[Change::EnableFeature("WebContentsForceDark")],
        disable: &[Change::DisableFeature("WebContentsForceDark")],
    },
    Flag {
        id: "lazy-loading",
        name: "Lazy loading of frames and images",
        description: "Loads images and frames only when they scroll near the screen.",
        enable: &[Change::EnableFeature("LazyImageLoading"), Change::EnableFeature("LazyFrameLoading")],
        disable: &[Change::DisableFeature("LazyImageLoading"), Change::DisableFeature("LazyFrameLoading")],
    },
];

/// The curated flag with this id.
pub fn flag(id: &str) -> Option<&'static Flag> {
    CATALOG.iter().find(|f| f.id == id)
}

/// Switches that must never come from the raw field: they would undo the sandbox, move the
/// profile, route traffic around Axion's network layer or open Chromium to other programs.
const REFUSED_SWITCHES: &[&str] = &[
    "no-sandbox",
    "disable-web-security",
    "user-data-dir",
    "remote-debugging-port",
    "remote-debugging-pipe",
    "remote-allow-origins",
    "proxy-server",
    "proxy-pac-url",
    "proxy-auto-detect",
    "no-proxy-server",
    "proxy-bypass-list",
    "load-extension",
    "disable-extensions-except",
    "host-resolver-rules",
    "host-rules",
    "ignore-certificate-errors",
    "ignore-certificate-errors-spki-list",
    "allow-running-insecure-content",
    "disable-site-isolation-trials",
    "disable-gpu-sandbox",
    "single-process",
    "type",
    "renderer-cmd-prefix",
    "gpu-launcher",
    "utility-cmd-prefix",
    "browser-subprocess-path",
    "render-node-override",
    "password-store",
];

/// Whether the raw field may carry this switch (the name without dashes or value).
pub fn raw_switch_allowed(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        && !REFUSED_SWITCHES.contains(&name.as_str())
}

/// The switches of a raw field: `--name`, `--name=value` or `name=value`, split at spaces.
/// Values may be quoted with `'` or `"`. Refused switches are left out; the second list holds
/// their names for the page to show.
pub fn parse_raw_switches(text: &str) -> (Vec<(String, Option<String>)>, Vec<String>) {
    let mut accepted = Vec::new();
    let mut refused = Vec::new();
    for word in split_words(text) {
        let word = word.trim_start_matches('-');
        let (name, value) = match word.split_once('=') {
            Some((n, v)) => (n, Some(v.to_owned())),
            None => (word, None),
        };
        if raw_switch_allowed(name) {
            accepted.push((name.to_ascii_lowercase(), value));
        } else if !name.is_empty() {
            refused.push(name.to_owned());
        }
    }
    (accepted, refused)
}

fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => current.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c.is_whitespace() => {
                if !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                }
            }
            None => current.push(c),
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// The Chromium switches for the flags: one `enable-features` and one `disable-features` list
/// (the engine merges them with the features Axion itself turns on), then the plain
/// switches, then the raw ones. Deduplicated, in a stable order.
pub fn switches(settings: &Internal) -> Vec<(String, Option<String>)> {
    let mut enable: Vec<String> = Vec::new();
    let mut disable: Vec<String> = Vec::new();
    let mut plain: Vec<(String, Option<String>)> = Vec::new();
    let mut push = |change: &Change| match change {
        Change::EnableFeature(f) => enable.push((*f).to_owned()),
        Change::DisableFeature(f) => disable.push((*f).to_owned()),
        Change::Switch(s) => plain.push(((*s).to_owned(), None)),
    };
    for flag in CATALOG {
        match settings.flag_state(flag.id) {
            FlagState::Enabled => flag.enable.iter().for_each(&mut push),
            FlagState::Disabled => flag.disable.iter().for_each(&mut push),
            FlagState::Default => {}
        }
    }
    let (raw, _) = parse_raw_switches(&settings.flags_raw_switches);
    let mut out = Vec::new();
    for (list, name) in [(enable, "enable-features"), (disable, "disable-features")] {
        let mut seen = Vec::new();
        for feature in list {
            if !seen.contains(&feature) {
                seen.push(feature);
            }
        }
        if !seen.is_empty() {
            out.push((name.to_owned(), Some(seen.join(","))));
        }
    }
    for item in plain.into_iter().chain(raw) {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_ids_are_unique_and_have_text() {
        let mut ids: Vec<_> = CATALOG.iter().map(|f| f.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len());
        assert!(CATALOG.iter().all(|f| !f.name.is_empty() && !f.description.is_empty()));
        // Every flag does something in at least one state.
        assert!(CATALOG.iter().all(|f| !f.enable.is_empty() || !f.disable.is_empty()));
    }

    #[test]
    fn states_round_trip() {
        let mut s = Internal::default();
        assert_eq!(s.flag_state("quic"), FlagState::Default);
        s.set_flag("quic", FlagState::Disabled);
        s.set_flag("parallel-downloading", FlagState::Enabled);
        assert_eq!(s.flag_state("quic"), FlagState::Disabled);
        s.set_flag("quic", FlagState::Enabled);
        assert_eq!(s.flag_state("quic"), FlagState::Enabled);
        assert!(!s.flags_disabled.contains(&"quic".to_owned()));
        s.set_flag("quic", FlagState::Default);
        assert_eq!(s.flag_state("quic"), FlagState::Default);
        s.set_flag("no-such-flag", FlagState::Enabled);
        assert_eq!(s.flags_enabled, ["parallel-downloading"]);
        assert_eq!(FlagState::parse("enabled"), Some(FlagState::Enabled));
        assert_eq!(FlagState::parse("x"), None);
    }

    #[test]
    fn switches_follow_the_states() {
        assert!(switches(&Internal::default()).is_empty());
        let mut s = Internal::default();
        s.set_flag("parallel-downloading", FlagState::Enabled);
        s.set_flag("lazy-loading", FlagState::Disabled);
        s.set_flag("smooth-scrolling", FlagState::Disabled);
        s.flags_raw_switches = "--foo=bar --baz".into();
        let out = switches(&s);
        assert_eq!(out[0], ("enable-features".into(), Some("ParallelDownloading".into())));
        assert_eq!(out[1], ("disable-features".into(), Some("LazyImageLoading,LazyFrameLoading".into())));
        assert!(out.contains(&("disable-smooth-scrolling".into(), None)));
        assert!(out.contains(&("foo".into(), Some("bar".into()))));
        assert!(out.contains(&("baz".into(), None)));
    }

    #[test]
    fn raw_switches_refuse_protection_breakers() {
        let (ok, refused) = parse_raw_switches(
            "--no-sandbox --proxy-server=x:1 --enable-logging=stderr '--vmodule=a=1' --user-data-dir=/tmp --Disable-Web-Security",
        );
        assert_eq!(
            ok,
            [
                ("enable-logging".to_owned(), Some("stderr".to_owned())),
                ("vmodule".to_owned(), Some("a=1".to_owned()))
            ]
        );
        assert_eq!(refused, ["no-sandbox", "proxy-server", "user-data-dir", "Disable-Web-Security"]);
        assert!(!raw_switch_allowed("../x"));
        assert!(!raw_switch_allowed(""));
    }

    #[test]
    fn quoted_values_keep_their_spaces() {
        let (ok, _) = parse_raw_switches("--a=\"x y\" --b");
        assert_eq!(ok, [("a".to_owned(), Some("x y".to_owned())), ("b".to_owned(), None)]);
    }

    #[test]
    fn the_defaults_load_from_an_empty_file() {
        let s: Internal = toml::from_str("").expect("empty section");
        assert_eq!(s, Internal::default());
        assert_eq!(
            Internal { task_manager_refresh_ms: 10, ..Internal::default() }.refresh_interval_ms(),
            500
        );
    }
}

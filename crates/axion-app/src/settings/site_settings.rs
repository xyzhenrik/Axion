//! Settings › Site Settings: what sites may do by default (JavaScript, images, popups, sound,
//! autoplay, insecure content, cookies), the sites with choices of their own, and one site's
//! details page (its choices, Shields level, remembered permissions, zoom, "reset for this
//! site").
//!
//! A site's own choices live in the profile's per-site settings (`axion-store`, keys
//! `content.<kind>`; sound is the existing `muted` setting, Shields and zoom their own keys).
//! The page only sees them as [`SiteRow`]s the browser sends; every change is a
//! [`PrefsRequest`]. Shields' defaults are never weakened here: a site can only get an
//! exception of its own.

#![allow(dead_code)] // Logic of a pane E6b–d rebuild on the kit: unused until they do.

use axion_config::{ContentChoice, ShieldLevel};
use axion_engine::ContentKind;

use super::*;

/// Store key prefix of a site's content choices.
pub const CONTENT_PREFIX: &str = "content.";
/// Store keys of the site's other settings the details page shows and resets.
pub const MUTED_KEY: &str = "muted";
pub const SHIELDS_KEY: &str = "shields";
pub const ZOOM_KEY: &str = "zoom";
/// Most sites the list shows.
pub const MAX_SITES: usize = 200;

/// A kind of content a site can have its own choice for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteKind {
    Javascript,
    Images,
    Popups,
    /// Blocked: the site's tabs start muted (`Tabs › Mute Site`).
    Sound,
    Autoplay,
    InsecureContent,
    Cookies,
}

impl SiteKind {
    pub const ALL: [SiteKind; 7] = [
        SiteKind::Javascript,
        SiteKind::Images,
        SiteKind::Popups,
        SiteKind::Sound,
        SiteKind::Autoplay,
        SiteKind::InsecureContent,
        SiteKind::Cookies,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            SiteKind::Javascript => tr("JavaScript"),
            SiteKind::Images => tr("Images"),
            SiteKind::Popups => tr("Popups and redirects"),
            SiteKind::Sound => tr("Sound"),
            SiteKind::Autoplay => tr("Autoplay"),
            SiteKind::InsecureContent => tr("Insecure content"),
            SiteKind::Cookies => tr("Cookies"),
        }
    }

    /// The words for the two choices of this kind ("Allowed", "Blocked"; sound is "muted").
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            SiteKind::Sound => (tr("Sound on"), tr("Muted")),
            _ => (tr("Allowed"), tr("Blocked")),
        }
    }

    /// The store key of a site's choice (`content.javascript`); sound has its own.
    pub fn store_key(self) -> &'static str {
        match self {
            SiteKind::Javascript => "content.javascript",
            SiteKind::Images => "content.images",
            SiteKind::Popups => "content.popups",
            SiteKind::Sound => MUTED_KEY,
            SiteKind::Autoplay => "content.autoplay",
            SiteKind::InsecureContent => "content.insecure",
            SiteKind::Cookies => "content.cookies",
        }
    }

    /// The engine's content setting (sound is muted per tab, popups are decided by the
    /// browser too).
    pub fn engine(self) -> Option<ContentKind> {
        Some(match self {
            SiteKind::Javascript => ContentKind::Javascript,
            SiteKind::Images => ContentKind::Images,
            SiteKind::Popups => ContentKind::Popups,
            SiteKind::Autoplay => ContentKind::Autoplay,
            SiteKind::InsecureContent => ContentKind::InsecureContent,
            SiteKind::Cookies => ContentKind::Cookies,
            SiteKind::Sound => return None,
        })
    }

    /// What every site gets (sound is always on by default).
    pub fn default_of(self, config: &Config) -> ContentChoice {
        let site = &config.preferences.site;
        match self {
            SiteKind::Javascript => site.javascript,
            SiteKind::Images => site.images,
            SiteKind::Popups => site.popups,
            SiteKind::Autoplay => site.autoplay,
            SiteKind::InsecureContent => site.insecure_content,
            SiteKind::Cookies => site.cookies,
            SiteKind::Sound => ContentChoice::Allow,
        }
    }

    pub fn set_default(self, config: &mut Config, choice: ContentChoice) {
        let site = &mut config.preferences.site;
        match self {
            SiteKind::Javascript => site.javascript = choice,
            SiteKind::Images => site.images = choice,
            SiteKind::Popups => site.popups = choice,
            SiteKind::Autoplay => site.autoplay = choice,
            SiteKind::InsecureContent => site.insecure_content = choice,
            SiteKind::Cookies => site.cookies = choice,
            SiteKind::Sound => {}
        }
    }
}

/// One site's own settings (the rows of the list and the details page).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteRow {
    pub host: String,
    /// Its own choices (a kind without one follows the default).
    pub choices: Vec<(SiteKind, ContentChoice)>,
    /// Its own Shields level, as the store keeps it (`off`, `standard`, `aggressive`).
    pub shields: Option<String>,
    /// Its own zoom, shown ("125%").
    pub zoom: Option<String>,
}

impl SiteRow {
    pub fn choice(&self, kind: SiteKind) -> Option<ContentChoice> {
        self.choices.iter().find(|(k, _)| *k == kind).map(|(_, c)| *c)
    }

    pub fn shield_level(&self) -> Option<ShieldLevel> {
        match self.shields.as_deref()? {
            "off" => Some(ShieldLevel::Off),
            "standard" => Some(ShieldLevel::Standard),
            "aggressive" => Some(ShieldLevel::Aggressive),
            _ => None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.choices.is_empty() && self.shields.is_none() && self.zoom.is_none()
    }

    /// "JavaScript: Blocked · Sound: Muted · Shields: Off".
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = self
            .choices
            .iter()
            .map(|(kind, choice)| {
                let (allowed, blocked) = kind.words();
                format!("{}: {}", kind.name(), if choice.allows() { allowed } else { blocked })
            })
            .collect();
        if let Some(level) = self.shield_level() {
            parts.push(format!("{}: {}", tr("Shields"), shield_name(level)));
        }
        if let Some(zoom) = &self.zoom {
            parts.push(format!("{}: {zoom}", tr("Zoom")));
        }
        parts.join(" · ")
    }
}

pub fn shield_name(level: ShieldLevel) -> &'static str {
    match level {
        ShieldLevel::Off => tr("Off"),
        ShieldLevel::Standard => tr("Standard"),
        ShieldLevel::Aggressive => tr("Aggressive"),
    }
}

/// What the browser reads from the profile to build the rows.
#[derive(Default)]
pub struct SiteSources {
    /// `(host, key, value)` of the `content.*` keys.
    pub content: Vec<(String, String, String)>,
    /// Muted sites.
    pub muted: Vec<String>,
    pub shields: Vec<(String, String)>,
    /// `(host, level)`: the zoom level, shown as a percentage.
    pub zoom: Vec<(String, String)>,
}

fn parse_choice(value: &str) -> Option<ContentChoice> {
    match value {
        "allow" => Some(ContentChoice::Allow),
        "block" => Some(ContentChoice::Block),
        _ => None,
    }
}

/// The store value of a choice.
pub fn choice_value(choice: ContentChoice) -> &'static str {
    if choice.allows() { "allow" } else { "block" }
}

/// The rows of every site that has anything of its own, by name.
pub fn build_rows(sources: SiteSources) -> Vec<SiteRow> {
    type Rows = std::collections::BTreeMap<String, SiteRow>;
    fn entry<'a>(rows: &'a mut Rows, host: &str) -> &'a mut SiteRow {
        rows.entry(host.to_owned()).or_insert_with(|| SiteRow { host: host.to_owned(), ..Default::default() })
    }
    let mut rows = Rows::new();
    for (host, key, value) in &sources.content {
        let Some(kind) = SiteKind::ALL.into_iter().find(|k| k.store_key() == key) else { continue };
        let Some(choice) = parse_choice(value) else { continue };
        entry(&mut rows, host).choices.push((kind, choice));
    }
    for host in &sources.muted {
        entry(&mut rows, host).choices.push((SiteKind::Sound, ContentChoice::Block));
    }
    for (host, value) in &sources.shields {
        entry(&mut rows, host).shields = Some(value.clone());
    }
    for (host, level) in &sources.zoom {
        let Ok(level) = level.parse::<f64>() else { continue };
        entry(&mut rows, host).zoom = Some(crate::zoom::label(level));
    }
    let mut rows: Vec<SiteRow> = rows.into_values().filter(|r| !r.is_empty()).collect();
    for r in &mut rows {
        r.choices.sort_by_key(|(k, _)| k.index());
    }
    rows
}

/// A site's name from what the user typed: `https://www.Example.com/a` → `example.com`.
pub fn normalize_host(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() || input.contains(char::is_whitespace) {
        return None;
    }
    let url = if input.contains("://") { input.to_owned() } else { format!("https://{input}") };
    let host = axion_store::site_host(&url)?;
    let name = host
        .rsplit_once(':')
        .filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit()))
        .map_or(host.as_str(), |(h, _)| h);
    let valid = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '[' | ']' | ':'))
        && !name.starts_with('.')
        && !name.ends_with('.');
    valid.then_some(host)
}

/// The origins a site's content settings are given to in the engine: the host (and `www.`) over
/// https and http.
pub fn origins(host: &str) -> Vec<String> {
    let mut out = Vec::new();
    for scheme in ["https", "http"] {
        out.push(format!("{scheme}://{host}"));
        if !host.starts_with('[') && host.chars().any(|c| c.is_ascii_alphabetic()) {
            out.push(format!("{scheme}://www.{host}"));
        }
    }
    out
}

/// A page's own choice (or the default) for popups: `Some(allowed)` when the user decided
/// (for this site, or by allowing popups everywhere), `None` to leave it to Shields.
pub fn popup_decision(config: &Config, rows: &[SiteRow], page_url: &str) -> Option<bool> {
    let host = axion_store::site_host(page_url)?;
    let own = rows.iter().find(|r| r.host == host).and_then(|r| r.choice(SiteKind::Popups));
    match own.unwrap_or(config.preferences.site.popups) {
        ContentChoice::Allow => Some(true),
        ContentChoice::Block => own.map(|_| false),
    }
}

/// Settings › Websites: default behaviours per permission, the sites with settings of their
/// own and one site's details (docs/macos plan §6.2). E6c fills it in.
pub fn pane() -> schema::Pane {
    schema::Pane::new(
        PaneId::Websites,
        axion_i18n::tr_mark("Websites"),
        Icon::Globe,
        axion_kit::controls::picker::Hue::Green,
        axion_i18n::tr_mark("What websites may do, and sites with settings of their own."),
        vec![],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_normalized() {
        assert_eq!(normalize_host("https://www.Example.com/a?b").as_deref(), Some("example.com"));
        assert_eq!(normalize_host("  news.example.org ").as_deref(), Some("news.example.org"));
        assert_eq!(normalize_host("localhost:8080").as_deref(), Some("localhost:8080"));
        assert_eq!(normalize_host(""), None);
        assert_eq!(normalize_host("two words.com"), None);
        assert_eq!(normalize_host("ftp://example.com"), None);
        assert_eq!(normalize_host("bad_host!.com"), None);
    }

    #[test]
    fn origins_cover_both_schemes_and_www() {
        let o = origins("example.com");
        assert!(
            o.contains(&"https://example.com".to_owned()) && o.contains(&"http://www.example.com".to_owned())
        );
        assert_eq!(origins("[::1]:80").len(), 2);
        assert_eq!(origins("127.0.0.1:8080").len(), 2);
    }

    #[test]
    fn rows_merge_every_source_and_skip_junk() {
        let rows = build_rows(SiteSources {
            content: vec![
                ("b.com".into(), "content.images".into(), "block".into()),
                ("b.com".into(), "content.javascript".into(), "allow".into()),
                ("a.com".into(), "content.cookies".into(), "maybe".into()),
                ("a.com".into(), "content.unknown".into(), "block".into()),
            ],
            muted: vec!["b.com".into(), "c.com".into()],
            shields: vec![("c.com".into(), "off".into())],
            zoom: vec![("d.com".into(), "1".into()), ("e.com".into(), "oops".into())],
        });
        let names: Vec<&str> = rows.iter().map(|r| r.host.as_str()).collect();
        assert_eq!(names, ["b.com", "c.com", "d.com"]);
        let b = &rows[0];
        assert_eq!(
            b.choices,
            [
                (SiteKind::Javascript, ContentChoice::Allow),
                (SiteKind::Images, ContentChoice::Block),
                (SiteKind::Sound, ContentChoice::Block)
            ]
        );
        assert_eq!(rows[1].shield_level(), Some(ShieldLevel::Off));
        assert_eq!(rows[2].zoom.as_deref(), Some("120%"));
        assert!(b.summary().contains("Images"));
    }

    #[test]
    fn store_keys_are_unique_and_prefixed() {
        let mut seen = std::collections::HashSet::new();
        for kind in SiteKind::ALL {
            assert!(seen.insert(kind.store_key()));
            if kind != SiteKind::Sound {
                assert!(kind.store_key().starts_with(CONTENT_PREFIX));
                assert!(kind.engine().is_some());
            }
        }
        for (i, kind) in SiteKind::ALL.into_iter().enumerate() {
            assert_eq!(SiteKind::from_index(i), Some(kind));
        }
    }

    #[test]
    fn popups_follow_shields_unless_the_user_decided() {
        let mut config = Config::default();
        let rows = vec![
            SiteRow {
                host: "ok.com".into(),
                choices: vec![(SiteKind::Popups, ContentChoice::Allow)],
                ..Default::default()
            },
            SiteRow {
                host: "no.com".into(),
                choices: vec![(SiteKind::Popups, ContentChoice::Block)],
                ..Default::default()
            },
        ];
        assert_eq!(popup_decision(&config, &rows, "https://ok.com/x"), Some(true));
        assert_eq!(popup_decision(&config, &rows, "https://www.no.com/"), Some(false));
        assert_eq!(popup_decision(&config, &rows, "https://other.com/"), None);
        assert_eq!(popup_decision(&config, &rows, "axion://home/"), None);
        config.preferences.site.popups = ContentChoice::Allow;
        assert_eq!(popup_decision(&config, &rows, "https://other.com/"), Some(true));
        assert_eq!(popup_decision(&config, &rows, "https://no.com/"), Some(false));
    }
}

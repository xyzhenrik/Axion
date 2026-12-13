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

use axion_config::{ContentChoice, ShieldLevel};
use axion_engine::ContentKind;

use super::*;

/// Store key prefix of a site's content choices.
pub const CONTENT_PREFIX: &str = "content.";
/// Store keys of the site's other settings the details page shows and resets.
pub const MUTED_KEY: &str = "muted";
pub const SHIELDS_KEY: &str = "shields";
pub const ZOOM_KEY: &str = "zoom";
/// "1": Reader view opens by itself on this site's articles.
pub const READER_AUTO_KEY: &str = "reader_auto";
/// `from>to` (language codes): this site is translated by itself.
pub const TRANSLATE_AUTO_KEY: &str = "translate_auto";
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
    /// Reader view opens by itself on this site's articles.
    pub reader_auto: bool,
    /// "Always translate from X to Y", as the store keeps it (`de>en`).
    pub translate_auto: Option<String>,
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
        self.choices.is_empty()
            && self.shields.is_none()
            && self.zoom.is_none()
            && !self.reader_auto
            && self.translate_auto.is_none()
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
        if self.reader_auto {
            parts.push(tr("Reader automatically").to_owned());
        }
        if let Some(pair) = &self.translate_auto {
            parts.push(format!("{}: {}", tr("Translate"), pair.replace('>', " → ")));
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
    /// Sites where Reader view opens by itself.
    pub reader_auto: Vec<String>,
    /// `(host, "from>to")`.
    pub translate_auto: Vec<(String, String)>,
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
    for host in &sources.reader_auto {
        entry(&mut rows, host).reader_auto = true;
    }
    for (host, pair) in &sources.translate_auto {
        if pair.split_once('>').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()) {
            entry(&mut rows, host).translate_auto = Some(pair.clone());
        }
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

// ---------------------------------------------------------------------------------------------
// The pane

/// The draft that holds the host whose details sheet is open (the page info popover's "Site
/// settings" and Privacy's Shields exceptions open it too).
pub const DETAIL: &str = "websites/detail";
/// The draft of the "Add a website" field, and the Reset All sheet's open flag.
const ADD_DRAFT: &str = "websites/add";
/// The draft of the search field above the list of sites.
pub(super) const SEARCH_DRAFT: &str = "websites/search";
pub(super) const RESET_SHEET: &str = "websites/reset";
/// The `action_done` name of "Reset the settings of every website" having run.
pub(crate) const RESET_DONE: &str = "reset-all";

/// Settings › Websites (docs/macos plan §6.2): what sites get when they ask for a permission,
/// what they may do by default, the sites with settings of their own, and one site's details
/// as a sheet.
pub fn pane() -> schema::Pane {
    use axion_config::PermissionDefault as P;
    use axion_i18n::tr_mark;
    use schema::{bind, custom, popup, section};

    let ask = || vec![(P::Ask, tr_mark("Ask")), (P::Block, tr_mark("Block"))];
    let allow = || vec![(ContentChoice::Allow, tr_mark("Allow")), (ContentChoice::Block, tr_mark("Block"))];
    schema::Pane::new(
        PaneId::Websites,
        tr_mark("Websites"),
        Icon::Globe,
        axion_kit::controls::picker::Hue::Green,
        vec![
            section(
                "permissions",
                tr_mark("When a Website Asks"),
                vec![
                    popup(tr_mark("Camera"), bind!(permissions.camera), ask()).words("kamera webcam"),
                    popup(tr_mark("Microphone"), bind!(permissions.microphone), ask())
                        .words("mikrofon audio"),
                    popup(tr_mark("Screen sharing"), bind!(permissions.screen_sharing), ask())
                        .words("bildschirm teilen screen share"),
                    popup(tr_mark("Notifications"), bind!(permissions.notifications), ask())
                        .words("mitteilungen benachrichtigungen push"),
                    popup(tr_mark("Location"), bind!(permissions.location), ask())
                        .words("standort gps geolocation"),
                    popup(tr_mark("Clipboard"), bind!(permissions.clipboard), ask())
                        .words("zwischenablage paste"),
                    popup(tr_mark("Other permissions"), bind!(permissions.other), ask())
                        .words("midi sensors fonts andere"),
                ],
            )
            .note(tr_mark("Screen sharing always asks.")),
            section(
                "content",
                tr_mark("Website Content"),
                vec![
                    popup(tr_mark("JavaScript"), bind!(preferences.site.javascript), allow())
                        .words("scripts js"),
                    popup(tr_mark("Images"), bind!(preferences.site.images), allow())
                        .words("bilder pictures"),
                    popup(tr_mark("Pop-ups and redirects"), bind!(preferences.site.popups), allow())
                        .words("popups weiterleitungen"),
                    popup(tr_mark("Autoplay"), bind!(preferences.site.autoplay), allow())
                        .words("video audio automatisch abspielen"),
                    popup(tr_mark("Insecure content"), bind!(preferences.site.insecure_content), allow())
                        .words("mixed content unsicher"),
                    popup(tr_mark("Cookies"), bind!(preferences.site.cookies), allow()).words("cookies"),
                ],
            ),
            section(
                "sites",
                tr_mark("Websites with Their Own Settings"),
                vec![
                    custom("site-list", "", site_list)
                        .words("exceptions ausnahmen per site suche search filter"),
                    custom("add-site", tr_mark("Add a website"), add_site),
                ],
            )
            .header_controls(site_search),
            section(
                "reset",
                "",
                vec![
                    custom("reset-all", tr_mark("Reset the settings of every website"), reset_all)
                        .words("reset zurücksetzen"),
                ],
            ),
        ],
    )
}

/// The search field in the list's caption: it filters the sites by name while typing.
fn site_search(ui: &mut Ui<Msg>, ctx: &mut schema::Ctx<'_>) {
    let width = ui.theme().theme.controls.settings.header_search_width;
    let draft = ctx.drafts.entry(SEARCH_DRAFT).or_default();
    ui.search_field("search", draft)
        .placeholder(tr("Search Websites"))
        .width(width)
        .shrink(1.0)
        .min_width(0.5 * width);
}

/// The sites whose name contains `query` (case-insensitive; an empty query keeps all).
pub fn filter_sites(rows: Vec<SiteRow>, query: &str) -> Vec<SiteRow> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return rows;
    }
    rows.into_iter().filter(|r| r.host.to_lowercase().contains(&query)).collect()
}

/// One row per site with settings of its own or a remembered permission, with Details….
fn site_list(ui: &mut Ui<Msg>, ctx: &mut schema::Ctx<'_>) {
    let all = listed_sites(&ctx.data.site_rows, &ctx.data.site_permissions);
    let searching = ctx.drafts.get(SEARCH_DRAFT).is_some_and(|q| !q.trim().is_empty());
    let rows = filter_sites(all, ctx.drafts.get(SEARCH_DRAFT).map_or("", String::as_str));
    if rows.is_empty() {
        if searching {
            ui.empty_state(
                "none",
                Icon::MagnifyingGlass,
                tr("No Results"),
                tr("No website matches your search."),
            );
        } else {
            ui.empty_state(
                "none",
                Icon::Globe,
                tr("No Website Settings"),
                tr("Websites with their own settings or permissions appear here."),
            );
        }
        return;
    }
    let most = ui.theme().theme.controls.settings.site_list_rows as usize;
    let mut open = None;
    let mut list = |ui: &mut Ui<Msg>| {
        for (i, row) in rows.iter().enumerate() {
            let summary = full_summary(row, &ctx.data.site_permissions);
            let mut r = ui.form_nav_row(("site", super::privacy::key_of(&row.host)), &row.host, None);
            if !summary.is_empty() {
                r = r.subtitle(&summary);
            }
            // Inside the scrolling list the box's separators are drawn here.
            if i > 0 && rows.len() > most {
                let node = r.node();
                row_separator(r.ui(), node);
            }
            if r.clicked() {
                open = Some(row.host.clone());
            }
        }
    };
    if rows.len() > most {
        // Longer lists scroll in a window of `most` rows; Add and Reset stay put under it.
        let height = most as f32 * site_row_height(ui);
        ui.scroll_view("sites", |ui| {
            ui.column("rows", list).fill_width();
        })
        .height(height)
        .fill_width();
    } else {
        list(ui);
    }
    if let Some(host) = open {
        super::privacy::open_sheet(ui, ctx, DETAIL, host);
    }
}

/// The height of a site's row with its summary line.
fn site_row_height(ui: &Ui<Msg>) -> f32 {
    let form = &ui.theme().theme.controls.form;
    let title = ui.theme().text_style(TextRole::FormTitle).leading;
    let note = ui.theme().text_style(TextRole::FormNote).leading;
    form.row_height.max(2.0 * form.row_padding_y + title + form.label_gap + note)
}

/// The hairline at the top of a row, as the form's box draws it between its own rows.
fn row_separator(ui: &mut Ui<Msg>, row: axion_kit::NodeId) {
    use axion_ui::taffy::{Dimension, LengthPercentageAuto, Position};
    let form = ui.theme().theme.controls.form.clone();
    ui.with_parent(row, |ui| {
        let sep = ui.element("separator").fill(ColorRole::Separator).node();
        let style = ui.style_mut(sep);
        style.position = Position::Absolute;
        style.inset.top = LengthPercentageAuto::length(0.0);
        style.inset.left = LengthPercentageAuto::length(form.row_padding_x);
        style.inset.right = LengthPercentageAuto::length(form.row_padding_x);
        style.size.height = Dimension::length(form.separator_width);
    });
}

/// The rows of the list: sites with their own settings, and sites that only have remembered
/// permissions (by name, at most [`MAX_SITES`]).
pub fn listed_sites(rows: &[SiteRow], permissions: &[(String, PermissionKind, bool)]) -> Vec<SiteRow> {
    let mut out: Vec<SiteRow> = rows.to_vec();
    for (origin, _, _) in permissions {
        let Some(host) = axion_store::site_host(origin) else { continue };
        if !out.iter().any(|r| r.host == host) {
            out.push(SiteRow { host, ..Default::default() });
        }
    }
    out.sort_by(|a, b| a.host.cmp(&b.host));
    out.truncate(MAX_SITES);
    out
}

/// The site's remembered permissions (origin, kind, allowed).
fn remembered<'a>(
    host: &'a str,
    permissions: &'a [(String, PermissionKind, bool)],
) -> impl Iterator<Item = &'a (String, PermissionKind, bool)> + 'a {
    permissions.iter().filter(move |(origin, _, _)| axion_store::site_host(origin).as_deref() == Some(host))
}

/// The row's summary with its remembered permissions after it.
fn full_summary(row: &SiteRow, permissions: &[(String, PermissionKind, bool)]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let own = row.summary();
    if !own.is_empty() {
        parts.push(own);
    }
    for (_, kind, allowed) in remembered(&row.host, permissions) {
        let state = if *allowed { tr("Allowed") } else { tr("Blocked") };
        parts.push(format!("{}: {state}", tr(crate::permissions::kind_name(*kind))));
    }
    parts.join(" · ")
}

/// A field for a website's address; Add opens its details. The details sheet hangs off this
/// row (a sheet drawn as a row of its own in the box would get a separator).
fn add_site(ui: &mut Ui<Msg>, ctx: &mut schema::Ctx<'_>) {
    super::privacy::draft_sheet(ui, ctx, DETAIL, detail_sheet);
    let field_width = ui.theme().theme.controls.settings.field_width;
    let draft = ctx.drafts.entry(ADD_DRAFT).or_default();
    ui.text_field("field", draft)
        .placeholder("example.com")
        .width(field_width)
        .on_submit(Msg::Submit(ADD_DRAFT));
    let add = super::schema::row_link(ui, "add", tr("Add…"));
    if add || ctx.submitted == Some(ADD_DRAFT) {
        let text = ctx.drafts.get(ADD_DRAFT).cloned().unwrap_or_default();
        if let Some(host) = normalize_host(&text) {
            ctx.drafts.remove(ADD_DRAFT);
            super::privacy::open_sheet(ui, ctx, DETAIL, host);
        }
    }
}

/// The choice a details popup stands for: `allow` as [`PrefsRequest::SetChoice`] takes it.
fn picked(kind: SiteKind, index: usize) -> Option<bool> {
    match (kind, index) {
        (SiteKind::Sound, 1) => Some(false),
        (SiteKind::Sound, _) => None,
        (_, 1) => Some(true),
        (_, 2) => Some(false),
        _ => None,
    }
}

/// The details sheet of the site in the [`DETAIL`] draft: its own choices, Shields level,
/// zoom and remembered permissions; every change goes to the browser at once.
fn detail_sheet(ui: &mut Ui<Msg>, ctx: &mut schema::Ctx<'_>) -> bool {
    let host = ctx.drafts.get(DETAIL).cloned().unwrap_or_default();
    let row = ctx
        .data
        .site_rows
        .iter()
        .find(|r| r.host == host)
        .cloned()
        .unwrap_or_else(|| SiteRow { host: host.clone(), ..Default::default() });
    super::privacy::sheet_title(ui, &host, tr("These settings apply to this website only."));
    let mut requests = Vec::new();
    let config = &*ctx.config;
    ui.form_section("content", |ui| {
        for kind in SiteKind::ALL {
            let (allowed, blocked) = kind.words();
            let default = if kind.default_of(config).allows() { allowed } else { blocked };
            let default = tr_fmt!("Default ({choice})", choice = default);
            // Sound has two states: on (the default) or muted.
            let (labels, current): (Vec<&str>, usize) = if kind == SiteKind::Sound {
                (vec![allowed, blocked], usize::from(row.choice(kind) == Some(ContentChoice::Block)))
            } else {
                let current = match row.choice(kind) {
                    None => 0,
                    Some(ContentChoice::Allow) => 1,
                    Some(ContentChoice::Block) => 2,
                };
                (vec![default.as_str(), allowed, blocked], current)
            };
            let mut i = current;
            ui.form_row(("kind", kind.index() as u64), kind.name(), |ui| {
                ui.popup("popup", &mut i, &labels).plain(super::schema::VALUE_ROLE);
            });
            if i != current {
                requests.push(PrefsRequest::SetChoice { host: host.clone(), kind, allow: picked(kind, i) });
            }
        }
        let levels =
            [None, Some(ShieldLevel::Off), Some(ShieldLevel::Standard), Some(ShieldLevel::Aggressive)];
        let default = tr_fmt!("Default ({level})", level = shield_name(config.shields.default_level));
        let labels: Vec<&str> =
            levels.iter().map(|l| l.map_or(default.as_str(), |l| shield_name(l))).collect();
        let current = levels.iter().position(|l| *l == row.shield_level()).unwrap_or(0);
        let mut i = current;
        ui.form_row("shields", tr("Shields"), |ui| {
            ui.popup("popup", &mut i, &labels).plain(super::schema::VALUE_ROLE);
        });
        if i != current
            && let Some(&level) = levels.get(i)
        {
            requests.push(PrefsRequest::SetShields { host: host.clone(), level });
        }
        let mut reader_auto = row.reader_auto;
        ui.form_row("reader-auto", tr("Show Reader automatically"), |ui| {
            ui.switch("switch", &mut reader_auto);
        });
        if reader_auto != row.reader_auto {
            requests.push(PrefsRequest::SetReaderAuto { host: host.clone(), on: reader_auto });
        }
        if let Some(pair) = &row.translate_auto {
            ui.form_row("translate-auto", tr("Always translate"), |ui| {
                ui.label(&pair.replace('>', " → ")).secondary();
                if ui.button("forget").label(tr("Forget")).clicked() {
                    requests.push(PrefsRequest::ForgetTranslateAuto(host.clone()));
                }
            });
        }
        if let Some(zoom) = &row.zoom {
            ui.form_row("zoom", tr("Zoom"), |ui| {
                ui.label(zoom).secondary();
                if ui.button("reset").label(tr("Reset")).clicked() {
                    requests.push(PrefsRequest::ForgetZoom(host.clone()));
                }
            });
        }
    });
    let decisions: Vec<(String, PermissionKind, bool)> =
        remembered(&host, &ctx.data.site_permissions).cloned().collect();
    let has_decisions = !decisions.is_empty();
    if has_decisions {
        ui.form_section("permissions", |ui| {
            for (origin, kind, allowed) in decisions {
                let state = if allowed { tr("Allowed") } else { tr("Blocked") };
                let key = super::privacy::key_of(&format!("{origin} {kind:?}"));
                ui.form_row(("permission", key), tr(crate::permissions::kind_name(kind)), |ui| {
                    ui.label(state).secondary();
                    ui.button("forget")
                        .label(tr("Forget"))
                        .on_click(Msg::Run(Outcome::ForgetPermissions(Some((origin.clone(), kind)))));
                });
            }
        })
        .header(tr("Remembered Permissions"));
    }
    let mut close = false;
    ui.row("buttons", |ui| {
        let resettable = !row.is_empty() || has_decisions;
        if resettable && ui.button("reset").label(tr("Reset Website")).destructive().clicked() {
            requests.push(PrefsRequest::ResetSite(host.clone()));
            close = true;
        }
        ui.spacer();
        close |= ui.button("done").label(tr("Done")).default_button().clicked();
    })
    .align(axion_kit::Align::Center);
    for request in requests {
        ui.send(Msg::Run(Outcome::Prefs(request)));
    }
    close
}

/// Reset… opens a sheet that asks first.
fn reset_all(ui: &mut Ui<Msg>, ctx: &mut schema::Ctx<'_>) {
    // The result, beside the button (there are no toasts).
    if let Some(at) = ctx.data.action_done.get(RESET_DONE) {
        schema::value_label(ui, &super::status::ago(super::privacy::now_secs(), *at).reset());
    }
    if ui.button("reset").label(tr("Reset…")).clicked() {
        super::privacy::open_sheet(ui, ctx, RESET_SHEET, String::new());
    }
    super::privacy::draft_sheet(ui, ctx, RESET_SHEET, |ui, _ctx| {
        super::privacy::sheet_title(
            ui,
            tr("Reset the settings of every website?"),
            tr("Their own choices, Shields levels, zoom and remembered permissions are forgotten."),
        );
        let mut close = false;
        ui.row("buttons", |ui| {
            ui.spacer();
            close = ui.button("cancel").label(tr("Cancel")).clicked();
            if ui.button("reset").label(tr("Reset")).destructive().default_button().clicked() {
                ui.send(Msg::Run(Outcome::Prefs(PrefsRequest::ResetAll)));
                close = true;
            }
        })
        .align(axion_kit::Align::Center);
        close
    });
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
    fn the_search_filters_hosts_by_substring_ignoring_case() {
        let site = |host: &str| SiteRow { host: host.to_owned(), ..Default::default() };
        let rows = vec![site("example.com"), site("news.Example.org"), site("other.net")];
        let hosts = |q: &str| filter_sites(rows.clone(), q).into_iter().map(|r| r.host).collect::<Vec<_>>();
        assert_eq!(hosts("").len(), 3);
        assert_eq!(hosts("  ").len(), 3);
        assert_eq!(hosts("EXAMPLE"), ["example.com", "news.Example.org"]);
        assert_eq!(hosts("net"), ["other.net"]);
        assert!(hosts("nothing").is_empty());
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
            reader_auto: vec!["f.com".into()],
            translate_auto: vec![("g.com".into(), "de>en".into()), ("h.com".into(), "de".into())],
        });
        let names: Vec<&str> = rows.iter().map(|r| r.host.as_str()).collect();
        assert_eq!(names, ["b.com", "c.com", "d.com", "f.com", "g.com"]);
        assert!(rows[3].reader_auto);
        assert_eq!(rows[4].translate_auto.as_deref(), Some("de>en"));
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
            assert_eq!(kind.index(), i);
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

//! Settings › Privacy & Shields (docs/macos plan §6.2): the Shields level as cards, what Shields
//! blocks, HTTPS, Global Privacy Control, sites with a Shields level of their own, the filter
//! lists, cookies and website data (with the Manage Website Data and Clear Browsing Data
//! sheets), locked private tabs and extensions.
//!
//! Cut (plan §6.3): "Send Do Not Track" is gone (GPC stays); hiding ad placeholders, blocking
//! redirects and the sign-in hosts are config-only.

use axion_config::{ClearRange, HttpsMode, ShieldLevel};
use axion_i18n::{tr, tr_fmt, tr_mark, tr_n};
use axion_kit::controls::picker::{Hue, Picture};
use axion_kit::{Align, ColorRole, Icon, TextRole, Ui};

use super::schema::{Ctx, Pane, PaneId, bind, custom, pictures, popup, row_link, section, switch};
use super::site_settings::{DETAIL, shield_name};
use super::{Msg, Outcome, status};

/// Drafts that hold the open sheets (present: open) and the list being typed.
pub(super) const CLEAR_SHEET: &str = "privacy/clear-data";
pub(super) const DATA_SHEET: &str = "privacy/website-data";
const LIST_DRAFT: &str = "privacy/filter-list";

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Privacy,
        tr_mark("Privacy & Shields"),
        Icon::Hand,
        Hue::Blue,
        vec![
            section(
                "shields",
                "",
                vec![
                    pictures(
                        tr_mark("Shields"),
                        bind!(shields.default_level),
                        vec![
                            (ShieldLevel::Off, tr_mark("Off"), Picture::Glyph(Icon::Shield)),
                            (ShieldLevel::Standard, tr_mark("Standard"), Picture::Glyph(Icon::ShieldHalf)),
                            (
                                ShieldLevel::Aggressive,
                                tr_mark("Aggressive"),
                                Picture::Glyph(Icon::ShieldCheck),
                            ),
                        ],
                    )
                    .words("adblock ads trackers werbung blocker level"),
                ],
            )
            .note(tr_mark("Change a site's level in the Shields popover.")),
            section(
                "tracking",
                tr_mark("Tracking"),
                vec![
                    switch(tr_mark("Block pop-ups"), bind!(shields.block_popups))
                        .words("popup popups fenster"),
                    switch(tr_mark("Remove tracking from links"), bind!(shields.strip_tracking_parameters))
                        .words("fbclid gclid utm parameters"),
                    switch(tr_mark("Block third-party cookies"), bind!(shields.block_third_party_cookies))
                        .words("cross-site tracking cookies drittanbieter"),
                    switch(tr_mark("Ask sites not to sell or share my data"), bind!(security.send_gpc))
                        .words("gpc global privacy control do not track dnt"),
                    popup(
                        tr_mark("HTTPS"),
                        bind!(security.https_mode),
                        vec![
                            (HttpsMode::Off, tr_mark("Off")),
                            (HttpsMode::First, tr_mark("Upgrade")),
                            (HttpsMode::Only, tr_mark("Upgrade and Warn")),
                        ],
                    )
                    .words("https first only secure http verschlüsselt"),
                ],
            ),
            section(
                "exceptions",
                tr_mark("Sites with Their Own Shields Level"),
                vec![custom("shields-exceptions", "", exceptions).words("exceptions ausnahmen shields")],
            ),
            section(
                "lists",
                tr_mark("Filter Lists"),
                vec![
                    custom("filter-lists", "", filter_lists).words("adblock easylist ublock filter lists"),
                    custom("update-lists", tr_mark("Update Now"), update_lists)
                        .rows()
                        .words("update filter lists"),
                    custom("resources-status", "", resources_status)
                        .rows()
                        .words("scriptlets redirect resources ublock"),
                ],
            ),
            section(
                "safe",
                tr_mark("Safe Browsing"),
                vec![
                    switch(tr_mark("Warn about dangerous sites"), bind!(safe_browsing.enabled))
                        .words("safe browsing phishing malware warning schutz sicher gefährlich"),
                    switch(tr_mark("Also check frames and downloads"), bind!(safe_browsing.check_subframes))
                        .when(|c, _| c.safe_browsing.enabled)
                        .words("iframe download subframes"),
                    switch(tr_mark("Warn about deceptive addresses"), bind!(safe_browsing.heuristics))
                        .when(|c, _| c.safe_browsing.enabled)
                        .words("lookalike homograph punycode idn deceptive url täuschend"),
                    custom("safe-lists", "", safe_lists)
                        .when(|c, _| c.safe_browsing.enabled)
                        .words("safe browsing lists phishing malware urlhaus"),
                    custom("safe-update", tr_mark("Update Now"), safe_update)
                        .rows()
                        .when(|c, _| c.safe_browsing.enabled)
                        .words("update safe browsing lists"),
                    custom("safe-exceptions-list", "", safe_exceptions)
                        .when(|c, _| c.safe_browsing.enabled && !c.safe_browsing.exceptions.is_empty())
                        .words("safe browsing exceptions ausnahmen visit anyway"),
                ],
            )
            .note(tr_mark(
                "Addresses are compared with lists stored on this computer. Nothing you visit is ever sent anywhere.",
            )),
            section(
                "data",
                tr_mark("Cookies and Website Data"),
                vec![
                    switch(
                        tr_mark("Remove cookies and website data when Axion quits"),
                        bind!(data.clear_cookies_on_quit),
                    )
                    .words("delete cookies quit beenden"),
                    custom("website-data", tr_mark("Website Data"), website_data)
                        .rows()
                        .words("cookies storage manage sites daten"),
                    custom("clear-data", tr_mark("Clear Browsing Data…"), clear_data)
                        .rows()
                        .words("clear history cache delete verlauf löschen browsing data"),
                ],
            ),
            section(
                "private",
                tr_mark("Private Browsing"),
                vec![
                    switch(tr_mark("Lock private tabs"), bind!(privacy.lock_private_tabs))
                        .words("private incognito password sperren"),
                    custom("lock-needs-password", tr_mark("Set Account Password…"), set_password)
                        .rows()
                        .when(|c, data| c.privacy.lock_private_tabs && !data.account.has_password),
                ],
            ),
            section(
                "extensions",
                tr_mark("Extensions"),
                vec![
                    switch(tr_mark("Allow extensions"), bind!(extensions.enabled))
                        .words("addons erweiterungen plugins"),
                    switch(tr_mark("Install from the Chrome Web Store"), bind!(extensions.web_store))
                        .when(|c, _| c.extensions.enabled)
                        .words("chrome web store install"),
                ],
            )
            .note(tr_mark("Turning extensions on or off applies after a restart.")),
        ],
    )
}

// ---- Sheets whose open flag is a draft ----

/// A sheet that is open while the draft `key` exists: `content` draws it and returns true to
/// close it (Esc closes it too).
pub(super) fn draft_sheet(
    ui: &mut Ui<Msg>,
    ctx: &mut Ctx<'_>,
    key: &'static str,
    content: impl FnOnce(&mut Ui<Msg>, &mut Ctx<'_>) -> bool,
) {
    let mut open = ctx.drafts.contains_key(key);
    let was_open = open;
    let mut close = false;
    ui.sheet(key, &mut open, |ui| {
        let width = ui.theme().theme.controls.settings.sheet_width;
        let gap = ui.theme().theme.controls.form.section_gap;
        ui.column("body", |ui| close = content(ui, ctx)).width(width).gap(gap);
    });
    if was_open && (close || !open) {
        ctx.drafts.remove(key);
        ui.invalidate();
    }
}

/// Opens the sheet of the draft `key` (with `value` as its content, if it holds any).
pub(super) fn open_sheet(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, key: &'static str, value: String) {
    ctx.drafts.insert(key, value);
    ui.invalidate();
}

/// A sheet's title line.
pub(super) fn sheet_title(ui: &mut Ui<Msg>, title: &str, message: &str) {
    ui.column("title", |ui| {
        ui.label(title).text_role(TextRole::Headline);
        if !message.is_empty() {
            ui.label(message).secondary();
        }
    });
}

// ---- Shields exceptions and lists ----

/// The sites with a Shields level of their own; "Details" opens the site in Websites.
fn exceptions(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let sites: Vec<(String, ShieldLevel)> = ctx
        .data
        .site_rows
        .iter()
        .filter_map(|r| r.shield_level().map(|level| (r.host.clone(), level)))
        .collect();
    if sites.is_empty() {
        ui.empty_state(
            "none",
            Icon::Shield,
            tr("No Exceptions"),
            tr("Sites you give their own Shields level appear here."),
        );
        return;
    }
    for (host, level) in sites {
        let open = ui.form_nav_row(("site", key_of(&host)), &host, Some(shield_name(level))).clicked();
        if open {
            ctx.drafts.insert(DETAIL, host);
            ui.send(Msg::Select(PaneId::Websites));
        }
    }
}

/// A stable key for a row of a text (a host, a list address).
pub(super) fn key_of(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// A filter list's address as it is stored (`None`: not an http(s) address).
fn clean_list(input: &str) -> Option<String> {
    let url = input.trim();
    let lower = url.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"))?;
    (!rest.is_empty() && !url.contains(char::is_whitespace)).then(|| url.to_owned())
}

/// The lists, one row each with Remove, then a field to add one.
fn filter_lists(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let value_width = ui.theme().theme.controls.settings.value_width;
    let field_width = ui.theme().theme.controls.settings.field_width;
    let mut remove = None;
    for (i, list) in ctx.config.shields.lists.iter().enumerate() {
        let host = crate::url::display_host(list);
        let name = if host.is_empty() { list.as_str() } else { host.as_str() };
        let row = ui
            .form_row(("list", key_of(list)), name, |ui| {
                if row_link(ui, "remove", tr("Remove")) {
                    remove = Some(i);
                }
            })
            .subtitle(&shorten(list, value_width));
        if let Some(Some(at)) = ctx.data.filter_lists.list_times.get(i) {
            drop(row.subtitle(&status::ago(now_secs(), *at).updated()));
        }
    }
    if let Some(i) = remove {
        ctx.config.shields.lists.remove(i);
        ui.mark_changed();
    }
    let draft = ctx.drafts.entry(LIST_DRAFT).or_default();
    let mut add = false;
    ui.form_row("add", tr("Add a list"), |ui| {
        ui.text_field("field", draft)
            .placeholder("https://")
            .width(field_width)
            .on_submit(Msg::Submit(LIST_DRAFT));
        add = row_link(ui, "add", tr("Add"));
    });
    if add || ctx.submitted == Some(LIST_DRAFT) {
        let text = ctx.drafts.remove(LIST_DRAFT).unwrap_or_default();
        match clean_list(&text) {
            Some(url) => {
                if !ctx.config.shields.lists.contains(&url) {
                    ctx.config.shields.lists.push(url);
                    ui.mark_changed();
                }
            }
            // Not an address: it stays in the field.
            None => {
                ctx.drafts.insert(LIST_DRAFT, text);
            }
        }
    }
}

/// A long address cut in the middle to about `width` points (a subtitle line).
fn shorten(text: &str, width: f32) -> String {
    // About two characters per 11-point glyph width; the label wraps if this guess is off.
    let max = (width / 3.0) as usize;
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max || max < 8 {
        return text.to_owned();
    }
    let half = max / 2;
    let head: String = chars[..half].iter().collect();
    let tail: String = chars[chars.len() - half..].iter().collect();
    format!("{head}…{tail}")
}

/// The update row: what the lists' update did (or is doing) as the title, and at its end the
/// link that starts it, or a spinner while it runs.
fn update_lists(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let view = &ctx.data.filter_lists;
    let (text, error) = status::filter_status_text(view, now_secs());
    let running = matches!(view.status, axion_shields::UpdateStatus::Running);
    let mut start = false;
    let color = if error { ColorRole::Destructive } else { ColorRole::SecondaryLabel };
    ui.form_row("update-lists", "", |ui| {
        if running {
            ui.spinner("spinner");
        } else {
            let label = if error { tr("Try Again") } else { tr("Update Now") };
            start = row_link(ui, "update", label);
        }
    })
    .title_colored(&text, color);
    if start {
        ui.send(Msg::Run(Outcome::UpdateFilterLists));
    }
}

/// The line under the update row: how many scriptlets and redirect resources Shields has.
fn resources_status(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    if let Some(text) = status::resources_status_text(&ctx.data.filter_lists.resources) {
        ui.form_row("resources-status", "", |_| {}).title_colored(&text, ColorRole::SecondaryLabel);
    }
}

const SAFE_LIST_DRAFT: &str = "privacy/safe-list";
const SAFE_KIND_DRAFT: &str = "privacy/safe-list-kind";

/// What a list is, as the table says it.
fn kind_name(kind: axion_config::SafeKind) -> &'static str {
    match kind {
        axion_config::SafeKind::Phishing => tr("Phishing"),
        axion_config::SafeKind::Malware => tr("Malware"),
        axion_config::SafeKind::Unwanted => tr("Unwanted software"),
    }
}

const SAFE_KINDS: [axion_config::SafeKind; 3] =
    [axion_config::SafeKind::Phishing, axion_config::SafeKind::Malware, axion_config::SafeKind::Unwanted];

/// The Safe Browsing lists: a switch, the kind, the entries and the age of each, Remove, then
/// a field to add one.
fn safe_lists(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let value_width = ui.theme().theme.controls.settings.value_width;
    let field_width = ui.theme().theme.controls.settings.field_width;
    let mut remove = None;
    let mut toggled = None;
    for (i, list) in ctx.config.safe_browsing.lists.iter().enumerate() {
        let info = ctx.data.safe_lists.lists.iter().find(|l| l.url == list.url.trim());
        let name =
            if list.name.trim().is_empty() { crate::url::display_host(&list.url) } else { list.name.clone() };
        let mut subtitle = kind_name(list.kind).to_owned();
        if !list.enabled {
            subtitle = format!("{subtitle} - {}", tr("Off"));
        } else if let Some(info) = info {
            let state = match (info.entries, info.fetched, info.over_budget) {
                (_, _, true) => tr("Left out: over the memory limit").to_owned(),
                (Some(n), Some(at), _) => format!(
                    "{} - {}",
                    tr_n("{n} entry", "{n} entries", n),
                    status::ago(now_secs(), at).updated()
                ),
                _ => tr("Not downloaded yet").to_owned(),
            };
            subtitle = format!("{subtitle} - {state}");
        }
        let mut on = list.enabled;
        ui.form_row(("safe-list", key_of(&list.url)), &name, |ui| {
            if row_link(ui, "remove", tr("Remove")) {
                remove = Some(i);
            }
            ui.switch("on", &mut on);
        })
        .subtitle(&subtitle);
        if on != list.enabled {
            toggled = Some((i, on));
        }
    }
    if let Some((i, on)) = toggled {
        ctx.config.safe_browsing.lists[i].enabled = on;
        ui.mark_changed();
    }
    if let Some(i) = remove {
        ctx.config.safe_browsing.lists.remove(i);
        ui.mark_changed();
    }
    let kind_index: usize = ctx.drafts.get(SAFE_KIND_DRAFT).and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut chosen = kind_index.min(SAFE_KINDS.len() - 1);
    let names: Vec<&str> = SAFE_KINDS.iter().map(|k| kind_name(*k)).collect();
    let draft = ctx.drafts.entry(SAFE_LIST_DRAFT).or_default();
    let mut add = false;
    ui.form_row("safe-add", tr("Add a list"), |ui| {
        ui.popup("kind", &mut chosen, &names);
        ui.text_field("field", draft)
            .placeholder("https://")
            .width(field_width.min(value_width))
            .on_submit(Msg::Submit(SAFE_LIST_DRAFT));
        add = row_link(ui, "add", tr("Add"));
    });
    if chosen != kind_index {
        ctx.drafts.insert(SAFE_KIND_DRAFT, chosen.to_string());
    }
    if add || ctx.submitted == Some(SAFE_LIST_DRAFT) {
        let text = ctx.drafts.remove(SAFE_LIST_DRAFT).unwrap_or_default();
        match clean_list(&text) {
            Some(url) => {
                if !ctx.config.safe_browsing.lists.iter().any(|l| l.url == url) {
                    ctx.config.safe_browsing.lists.push(axion_config::SafeList {
                        name: crate::url::display_host(&url),
                        url,
                        kind: SAFE_KINDS[chosen],
                        enabled: true,
                        report_url: String::new(),
                    });
                    ui.mark_changed();
                }
            }
            None => {
                ctx.drafts.insert(SAFE_LIST_DRAFT, text);
            }
        }
    }
}

/// The update row of the Safe Browsing lists (like the filter lists' one).
fn safe_update(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let view = &ctx.data.safe_lists;
    let (text, error) = status::safe_status_text(view, now_secs());
    let running = matches!(view.status, axion_safebrowsing::UpdateStatus::Running);
    let mut start = false;
    let color = if error { ColorRole::Destructive } else { ColorRole::SecondaryLabel };
    ui.form_row("safe-update", "", |ui| {
        if running {
            ui.spinner("spinner");
        } else {
            let label = if error { tr("Try Again") } else { tr("Update Now") };
            start = row_link(ui, "update", label);
        }
    })
    .title_colored(&text, color);
    if start {
        ui.send(Msg::Run(Outcome::UpdateSafeLists));
    }
}

/// The sites the user chose to visit anyway for good, each with Remove.
fn safe_exceptions(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let mut remove = None;
    for (i, host) in ctx.config.safe_browsing.exceptions.iter().enumerate() {
        ui.form_row(("safe-exception", key_of(host)), host, |ui| {
            if row_link(ui, "remove", tr("Remove")) {
                remove = Some(i);
            }
        })
        .subtitle(tr("You chose to visit this site anyway"));
    }
    if let Some(i) = remove {
        ctx.config.safe_browsing.exceptions.remove(i);
        ui.mark_changed();
    }
}

/// The `action_done` name of "Clear Browsing Data" having run.
pub const CLEARED: &str = "clear-data";

/// Now as unix seconds (relative times).
pub(super) fn now_secs() -> u64 {
    u64::try_from(crate::browser::unix_now()).unwrap_or(0)
}

/// The account has no password yet: the way to set one.
fn set_password(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    ui.form_action_row("lock-needs-password", tr("Set Account Password…"))
        .on_click(Msg::Select(PaneId::Account));
}

// ---- Website data ----

/// "N websites store cookies" and Manage…, which opens the list of sites as a sheet.
fn website_data(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let summary = match &ctx.data.site_data {
        None => tr("Checking…").to_owned(),
        Some(sites) if sites.is_empty() => tr("None").to_owned(),
        Some(sites) => tr_n("{n} website", "{n} websites", sites.len()),
    };
    if ui.form_nav_row("website-data", tr("Website Data"), Some(&summary)).clicked() {
        open_sheet(ui, ctx, DATA_SHEET, String::new());
    }
    draft_sheet(ui, ctx, DATA_SHEET, website_data_sheet);
}

fn website_data_sheet(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) -> bool {
    sheet_title(ui, tr("Website Data"), tr("These websites store cookies or other data on this computer."));
    let height = ui.theme().theme.controls.settings.sheet_list_height;
    let sites = ctx.data.site_data.clone().unwrap_or_default();
    if sites.is_empty() {
        // No scroll view: it takes its height from its box, and an empty list has no rows.
        ui.form_section("list", |ui| {
            ui.empty_state(
                "none",
                Icon::Globe,
                tr("No Website Data"),
                tr("Websites you visit store cookies and other data here."),
            );
        });
    } else {
        ui.scroll_view("sites", |ui| {
            ui.form_section("list", |ui| {
                for (site, count) in &sites {
                    ui.form_row(("site", key_of(site)), site, |ui| {
                        ui.button("remove")
                            .label(tr("Remove"))
                            .on_click(Msg::Run(Outcome::RemoveSiteData(Some(site.clone()))));
                    })
                    .subtitle(&tr_n("{n} cookie", "{n} cookies", *count));
                }
            });
        })
        .height(height);
    }
    let mut done = false;
    ui.row("buttons", |ui| {
        if !sites.is_empty() {
            ui.button("remove-all")
                .label(tr("Remove All"))
                .destructive()
                .on_click(Msg::Run(Outcome::RemoveSiteData(None)));
        }
        ui.spacer();
        done = ui.button("done").label(tr("Done")).default_button().clicked();
    })
    .align(Align::Center);
    done
}

// ---- Clear Browsing Data ----

fn clear_data(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let mut row = ui.form_action_row("clear-data", tr("Clear Browsing Data…"));
    // The result, in the row itself (there are no toasts).
    if let Some(at) = ctx.data.action_done.get(CLEARED) {
        row = row.subtitle(&status::ago(now_secs(), *at).cleared());
    }
    if row.clicked() {
        open_sheet(ui, ctx, CLEAR_SHEET, String::new());
    }
    draft_sheet(ui, ctx, CLEAR_SHEET, clear_sheet);
}

const RANGES: [(ClearRange, &str); 5] = [
    (ClearRange::LastHour, tr_mark("the last hour")),
    (ClearRange::LastDay, tr_mark("the last day")),
    (ClearRange::Today, tr_mark("today")),
    (ClearRange::LastWeek, tr_mark("the last week")),
    (ClearRange::AllTime, tr_mark("all history")),
];

/// The sheet: the time range, what to clear, Cancel and Clear. The choices are remembered
/// (`[data]`); Clear can be undone from its notification for a moment.
fn clear_sheet(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) -> bool {
    sheet_title(
        ui,
        tr("Clear Browsing Data"),
        tr("Clearing can be undone for a moment from its notification."),
    );
    let data = &mut ctx.config.data;
    let names: Vec<&str> = RANGES.iter().map(|(_, n)| tr(n)).collect();
    let before = RANGES.iter().position(|(r, _)| *r == data.clear_range).unwrap_or(RANGES.len() - 1);
    let mut i = before;
    let mut changed = false;
    ui.form_section("what", |ui| {
        ui.form_row("range", tr("Clear"), |ui| {
            ui.popup("popup", &mut i, &names);
        });
        let cache = match ctx.data.cache_size {
            Some(size) => tr_fmt!(
                "Cached images and files ({size})",
                size = crate::downloads::human_size(i64::try_from(size).unwrap_or(i64::MAX))
            ),
            None => tr("Cached images and files").to_owned(),
        };
        let items: [(&str, &str, &mut bool); 4] = [
            ("history", tr("History"), &mut data.clear_history),
            ("cookies", tr("Cookies and website data"), &mut data.clear_cookies),
            ("cache", &cache, &mut data.clear_cache),
            ("downloads", tr("Download list"), &mut data.clear_downloads),
        ];
        let form = ui.theme().theme.controls.form.clone();
        for (key, label, value) in items {
            let was = *value;
            // A row of its own (not a form row, whose controls sit at the right).
            ui.row(key, |ui| {
                ui.checkbox("check", &mut *value, label);
            })
            .align(Align::Center)
            .padding_x(form.row_padding_x)
            .min_height(form.row_height);
            changed |= *value != was;
        }
    })
    .note(tr(
        "A time range clears cookies only of the sites visited in it; the cache is cleared completely.",
    ));
    if i != before
        && let Some((range, _)) = RANGES.get(i)
    {
        data.clear_range = *range;
        changed = true;
    }
    if changed {
        ui.mark_changed();
    }
    let any = data.clear_history || data.clear_cookies || data.clear_cache || data.clear_downloads;
    let mut close = false;
    ui.row("buttons", |ui| {
        ui.spacer();
        close = ui.button("cancel").label(tr("Cancel")).clicked();
        let clear =
            ui.button("clear").label(tr("Clear")).destructive().default_button().enabled(any).clicked();
        if clear {
            ui.send(Msg::Run(Outcome::ClearBrowsingData));
            close = true;
        }
    })
    .align(Align::Center);
    close
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_lists_need_web_addresses() {
        assert_eq!(clean_list(" https://a.org/list.txt ").as_deref(), Some("https://a.org/list.txt"));
        assert_eq!(clean_list("http://a.org/x").as_deref(), Some("http://a.org/x"));
        assert_eq!(clean_list("a.org/x"), None);
        assert_eq!(clean_list("https://"), None);
        assert_eq!(clean_list("https://a.org/a b"), None);
    }

    #[test]
    fn long_addresses_are_cut_in_the_middle() {
        let long = format!("https://example.org/{}", "x".repeat(200));
        let short = shorten(&long, 180.0);
        assert!(short.contains('…') && short.starts_with("https://") && short.chars().count() < 70);
        assert_eq!(shorten("https://a.org/", 180.0), "https://a.org/");
    }

    /// Search finds the settings of Privacy, Websites, Search and Passwords, and the keys cut
    /// from them (config-only).
    #[test]
    fn search_finds_these_panes_settings() {
        use super::super::schema::search;
        let found = |query: &str, pane: PaneId, key: &str| {
            let r = search(query, 40);
            assert!(
                r.settings.iter().any(|(p, s)| p.id == pane && s.iter().any(|s| s.key == key)),
                "{query:?} does not find {key}"
            );
        };
        found("third-party cookies", PaneId::Privacy, "shields.block_third_party_cookies");
        found("gpc", PaneId::Privacy, "security.send_gpc");
        found("https", PaneId::Privacy, "security.https_mode");
        found("adblock", PaneId::Privacy, "shields.default_level");
        found("clear history", PaneId::Privacy, "clear-data");
        found("filter lists", PaneId::Privacy, "filter-lists");
        found("camera", PaneId::Websites, "permissions.camera");
        found("javascript", PaneId::Websites, "preferences.site.javascript");
        found("duckduckgo", PaneId::Search, "general.search_url");
        found("keyword", PaneId::Search, "preferences.search_engines.keywords");
        found("offer to save", PaneId::Passwords, "passwords.offer_to_save");
        found("passwords", PaneId::Passwords, "open-passwords");
        let r = search("ad placeholders", 40);
        assert!(r.config_keys.iter().any(|(k, e)| *k == "shields.hide_ad_elements" && e.is_some()));
        assert!(search("do not track", 40).config_keys.iter().all(|(k, _)| !k.contains("dnt")));
    }

    #[test]
    fn ranges_cover_every_choice() {
        for range in [ClearRange::LastHour, ClearRange::Today, ClearRange::LastWeek, ClearRange::AllTime] {
            assert!(RANGES.iter().any(|(r, _)| *r == range));
        }
    }

    /// The Website Data sheet: every row has a Remove button of its own (unique ids), and a
    /// click on one sends exactly that site; Remove All sends the all request.
    #[test]
    fn website_data_buttons_are_wired_and_unique() {
        use axion_config::{Config, Scheme};
        use axion_kit::{EstimateMeasure, FrameInfo, InputEvent, KitTheme, PointerButton};

        let config = Config::default();
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
        ui.set_text_measure(Box::new(EstimateMeasure::default()));
        let data = crate::settings::SettingsData {
            site_data: Some(vec![
                ("accounts.google.com".into(), 7),
                ("google.com".into(), 2),
                ("21st.dev".into(), 1),
            ]),
            ..Default::default()
        };
        let mut cfg = config.clone();
        let mut drafts = std::collections::HashMap::new();
        let mut frame = |ui: &mut Ui<Msg>, time: f32| {
            let info = FrameInfo { viewport: [1280.0, 800.0], scale: 1.0, time };
            ui.frame(info, |ui| {
                let mut ctx = Ctx { config: &mut cfg, data: &data, drafts: &mut drafts, submitted: None };
                website_data_sheet(ui, &mut ctx);
            });
            ui.drain_messages().collect::<Vec<_>>()
        };
        frame(&mut ui, 0.1);
        let paths = ui.key_paths();
        let mut sorted = paths.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), paths.len(), "duplicate ids: {paths:?}");
        let removes: Vec<&String> = paths.iter().filter(|p| p.ends_with("/remove")).collect();
        assert_eq!(removes.len(), 3, "{paths:?}");

        let mut click = |ui: &mut Ui<Msg>, path: &str| {
            let rect = ui.rect_of(Ui::<Msg>::key_for(path)).expect("laid out");
            let mut sent = Vec::new();
            for pressed in [true, false] {
                ui.push_input(InputEvent::PointerMoved(rect.center()));
                ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
                sent.extend(frame(ui, 0.2));
            }
            sent
        };
        // The second row is google.com.
        let second = removes[1].clone();
        let sent = click(&mut ui, &second);
        assert!(
            sent.iter().any(|m| matches!(m, Msg::Run(Outcome::RemoveSiteData(Some(s))) if s == "google.com")),
            "the row's button must remove its own site"
        );
        let all = ui.key_paths().into_iter().find(|p| p.ends_with("/remove-all")).expect("remove all");
        let sent = click(&mut ui, &all);
        assert!(sent.iter().any(|m| matches!(m, Msg::Run(Outcome::RemoveSiteData(None)))));
    }
}

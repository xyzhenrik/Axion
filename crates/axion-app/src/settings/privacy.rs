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
use axion_kit::{Align, Icon, TextRole, Ui};

use super::schema::{Ctx, Pane, PaneId, bind, custom, pictures, popup, section, switch};
use super::site_settings::{DETAIL, shield_name};
use super::{Msg, Outcome};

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
        tr_mark("Shields, tracking, cookies and your browsing data."),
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
                    .help(tr_mark("Blocks ads and trackers on every site without a level of its own."))
                    .words("adblock ads trackers werbung blocker level"),
                ],
            )
            .note(tr_mark("Change the level for one site in the Shields popover in the toolbar.")),
            section(
                "tracking",
                tr_mark("Tracking"),
                vec![
                    switch(tr_mark("Block pop-ups"), bind!(shields.block_popups))
                        .help(tr_mark("Windows a page opens without a click."))
                        .words("popup popups fenster"),
                    switch(tr_mark("Remove tracking from links"), bind!(shields.strip_tracking_parameters))
                        .words("fbclid gclid utm parameters"),
                    switch(tr_mark("Block third-party cookies"), bind!(shields.block_third_party_cookies))
                        .help(tr_mark("Sign-in services keep their cookies."))
                        .words("cross-site tracking cookies drittanbieter"),
                    switch(tr_mark("Ask sites not to sell or share my data"), bind!(security.send_gpc))
                        .help(tr_mark("Sends Global Privacy Control with every request."))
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
                    .help(tr_mark("Loads sites over a secure connection when they have one."))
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
                    custom("update-lists", tr_mark("Lists are refreshed in the background."), update_lists)
                        .words("update filter lists"),
                ],
            )
            .note(tr_mark("Lists in Adblock Plus or uBlock Origin syntax.")),
            section(
                "data",
                tr_mark("Cookies and Website Data"),
                vec![
                    switch(
                        tr_mark("Remove cookies and website data when Axion quits"),
                        bind!(data.clear_cookies_on_quit),
                    )
                    .words("delete cookies quit beenden"),
                    custom("website-data", tr_mark("Website data"), website_data)
                        .words("cookies storage manage sites daten"),
                    custom("clear-data", tr_mark("Browsing data"), clear_data)
                        .words("clear history cache delete verlauf löschen browsing data"),
                ],
            ),
            section(
                "private",
                tr_mark("Private Browsing"),
                vec![
                    switch(tr_mark("Lock private tabs"), bind!(privacy.lock_private_tabs))
                        .help(tr_mark("Private tabs ask for the account password once per session."))
                        .words("private incognito password sperren"),
                    custom(
                        "lock-needs-password",
                        tr_mark("Locking needs an account password."),
                        set_password,
                    )
                    .when(|c, data| c.privacy.lock_private_tabs && !data.account.has_password),
                ],
            ),
            section(
                "extensions",
                tr_mark("Extensions"),
                vec![
                    switch(tr_mark("Allow extensions"), bind!(extensions.enabled))
                        .help(tr_mark("Applies after a restart."))
                        .words("addons erweiterungen plugins"),
                    switch(tr_mark("Install from the Chrome Web Store"), bind!(extensions.web_store))
                        .when(|c, _| c.extensions.enabled)
                        .words("chrome web store install"),
                ],
            ),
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
        ui.form_row("none", tr("No site has a level of its own."), |_| {});
        return;
    }
    for (host, level) in sites {
        let mut open = false;
        ui.form_row(("site", key_of(&host)), &host, |ui| {
            ui.label(shield_name(level)).secondary();
            open = ui.button("details").label(tr("Details…")).clicked();
        });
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
        ui.form_row(("list", key_of(list)), name, |ui| {
            if ui.button("remove").label(tr("Remove")).clicked() {
                remove = Some(i);
            }
        })
        .subtitle(&shorten(list, value_width));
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
        add = ui.button("add").label(tr("Add")).clicked();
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

fn update_lists(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    ui.button("update").label(tr("Update Now")).on_click(Msg::Run(Outcome::UpdateFilterLists));
}

/// The account has no password yet: the way to set one.
fn set_password(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    ui.button("account").label(tr("Set Password…")).on_click(Msg::Select(PaneId::Account));
}

// ---- Website data ----

/// "N websites store cookies" and Manage…, which opens the list of sites as a sheet.
fn website_data(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let summary = match &ctx.data.site_data {
        None => tr("Looking for websites with data…").to_owned(),
        Some(sites) if sites.is_empty() => tr("No websites store data").to_owned(),
        Some(sites) => tr_n("{n} website stores data", "{n} websites store data", sites.len()),
    };
    ui.label(&summary).secondary().shrink(1.0);
    if ui.button("manage").label(tr("Manage…")).clicked() {
        open_sheet(ui, ctx, DATA_SHEET, String::new());
    }
    draft_sheet(ui, ctx, DATA_SHEET, website_data_sheet);
}

fn website_data_sheet(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) -> bool {
    sheet_title(ui, tr("Website Data"), tr("These websites store cookies or other data on this computer."));
    let height = ui.theme().theme.controls.settings.sheet_list_height;
    let sites = ctx.data.site_data.clone().unwrap_or_default();
    ui.scroll_view("sites", |ui| {
        ui.form_section("list", |ui| {
            if sites.is_empty() {
                ui.form_row("none", tr("No websites store data"), |_| {});
            }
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
    .max_height(height);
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
    if ui.button("clear").label(tr("Clear Browsing Data…")).clicked() {
        open_sheet(ui, ctx, CLEAR_SHEET, String::new());
    }
    draft_sheet(ui, ctx, CLEAR_SHEET, clear_sheet);
}

const RANGES: [(ClearRange, &str); 4] = [
    (ClearRange::LastHour, tr_mark("the last hour")),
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
}

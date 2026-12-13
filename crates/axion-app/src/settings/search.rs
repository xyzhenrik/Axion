//! Settings › Search (docs/macos plan §6.2): the search engine, keywords that search one
//! engine from the address field (`@wiki rust`), the engine list (Axion's own and the user's,
//! "Add…" as a sheet). The logic (checks, keyword lookup) is in `search_engines.rs`.
//!
//! Suggestions in the address field (and in Search Everything, Ctrl+K) come from this browser's
//! own data - history, bookmarks, open tabs, downloads, Settings - nothing is sent to the engine
//! before Return. The switches below choose which of it is suggested.

use axion_config::SearchEngine;
use axion_i18n::{tr, tr_mark};
use axion_kit::controls::picker::Hue;
use axion_kit::{Align, Icon, Ui};

use super::privacy::{draft_sheet, key_of, open_sheet, sheet_title};
use super::schema::{Ctx, Pane, PaneId, bind, custom, row_link, section, switch, value_label};
use super::search_engines::{BUILTIN_KEYWORDS, engine_problem, normalize_keyword, normalize_url};
use super::{Msg, SEARCH_ENGINES};

/// The Add sheet's open flag, its fields and the last problem shown.
pub(super) const ADD_SHEET: &str = "search/add";
const NAME: &str = "search/name";
const KEYWORD: &str = "search/keyword";
const URL: &str = "search/url";
const PROBLEM: &str = "search/problem";

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Search,
        tr_mark("Search"),
        Icon::Search,
        Hue::Teal,
        vec![
            section(
                "engine",
                "",
                vec![
                    custom("general.search_url", tr_mark("Search engine"), engine)
                        .words("duckduckgo google brave startpage ecosia suchmaschine default"),
                    switch(tr_mark("Search with keywords"), bind!(preferences.search_engines.keywords))
                        .words("keyword shortcut @ schlüsselwort kürzel"),
                ],
            )
            .note(tr_mark(
                "A keyword searches one engine: @google cats. Nothing is sent to the search engine before you press Return.",
            )),
            section(
                "suggestions",
                tr_mark("Address Suggestions"),
                vec![
                    switch(tr_mark("Suggest from history"), bind!(address.suggest_history))
                        .words("verlauf vorschläge suggestions autocomplete"),
                    switch(tr_mark("Suggest from bookmarks"), bind!(address.suggest_bookmarks))
                        .words("lesezeichen vorschläge suggestions"),
                    switch(tr_mark("Suggest open tabs"), bind!(address.suggest_tabs))
                        .words("tabs switch wechseln offene vorschläge"),
                    switch(tr_mark("Suggest downloads"), bind!(address.suggest_downloads))
                        .words("dateien files vorschläge"),
                    custom("address.suggest_per_section", tr_mark("Suggestions per section"), per_section)
                        .words("number count anzahl zeilen rows suggestions vorschläge"),
                ],
            )
            .note(tr_mark(
                "Private windows suggest bookmarks and their own tabs only (history appears with address.private_suggest_history in config.toml).",
            )),
            section(
                "engines",
                tr_mark("Search Engines"),
                vec![custom("engine-list", "", engine_list).words("custom engine add wikipedia eigene")],
            ),
        ],
    )
}

/// The number of suggestions each section of the address field shows, and a stepper (1 to 10).
fn per_section(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let current = ctx.config.address.suggest_per_section.clamp(1, 10);
    let mut value = current as f32;
    ui.label(&current.to_string()).secondary();
    ui.stepper("count", &mut value, 1.0..=10.0, 1.0);
    let value = value.round() as u32;
    if value != current {
        ctx.config.address.suggest_per_section = value;
        ui.mark_changed();
    }
}

/// The engines the popup offers: the built-in ones, then the user's (name, search address).
fn choices(custom: &[SearchEngine]) -> Vec<(String, String)> {
    let builtin = SEARCH_ENGINES.iter().map(|(name, url)| ((*name).to_owned(), (*url).to_owned()));
    let own = custom.iter().filter_map(|e| Some((e.name.clone(), normalize_url(&e.url)?)));
    builtin.chain(own).collect()
}

/// The search engine popup; an address set in config.toml that is none of the engines shows
/// as its site's name until another one is picked.
fn engine(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let mut list = choices(&ctx.config.preferences.search_engines.custom);
    let url = ctx.config.general.search_url.clone();
    let current = match list.iter().position(|(_, u)| *u == url) {
        Some(i) => i,
        None => {
            let host = crate::url::display_host(&url);
            list.push((if host.is_empty() { tr("Other").to_owned() } else { host }, url));
            list.len() - 1
        }
    };
    let names: Vec<&str> = list.iter().map(|(n, _)| n.as_str()).collect();
    let mut i = current;
    ui.popup("popup", &mut i, &names).plain(super::schema::VALUE_ROLE);
    if i != current
        && let Some((_, url)) = list.get(i)
    {
        ctx.config.general.search_url.clone_from(url);
        ui.mark_changed();
    }
}

/// Every engine with its keyword; the user's with Remove; then Add….
fn engine_list(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    for (i, (name, _)) in SEARCH_ENGINES.iter().enumerate() {
        ui.form_row(("builtin", i as u64), name, |ui| {
            value_label(ui, BUILTIN_KEYWORDS.get(i).copied().unwrap_or_default());
        });
    }
    let mut remove = None;
    for (i, e) in ctx.config.preferences.search_engines.custom.iter().enumerate() {
        let key = key_of(&format!("{}\n{}", e.name, e.url));
        ui.form_row(("custom", key), &e.name, |ui| {
            value_label(ui, &e.keyword);
            if row_link(ui, "remove", tr("Remove")) {
                remove = Some(i);
            }
        })
        .subtitle(&e.url);
    }
    if let Some(i) = remove {
        remove_engine(ctx.config, i);
        ui.mark_changed();
    }
    let engines = &ctx.config.preferences.search_engines;
    let full = engines.custom.len() >= engines.max_custom as usize;
    if !full && ui.form_action_row("add", tr("Add Search Engine…")).clicked() {
        open_sheet(ui, ctx, ADD_SHEET, String::new());
    }
    draft_sheet(ui, ctx, ADD_SHEET, add_sheet);
}

/// Removes the user's engine `i`; if it was the search engine, the default one takes over.
fn remove_engine(config: &mut axion_config::Config, i: usize) {
    let engines = &mut config.preferences.search_engines.custom;
    if i >= engines.len() {
        return;
    }
    let removed = engines.remove(i);
    if normalize_url(&removed.url).is_some_and(|u| u == config.general.search_url) {
        config.general.search_url = axion_config::General::default().search_url;
    }
}

/// The engine typed into the sheet, cleaned up.
fn typed_engine(ctx: &Ctx<'_>) -> SearchEngine {
    let field = |key| ctx.drafts.get(key).map(|s: &String| s.trim().to_owned()).unwrap_or_default();
    let keyword = field(KEYWORD);
    let url = field(URL);
    SearchEngine {
        name: field(NAME),
        keyword: normalize_keyword(&keyword).unwrap_or(keyword),
        url: normalize_url(&url).unwrap_or(url),
    }
}

/// The Add sheet: name, keyword and address, the problem if Add was refused.
fn add_sheet(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) -> bool {
    sheet_title(ui, tr("Add Search Engine"), tr("Use %s in the address where the search words go."));
    let field_width = ui.theme().theme.controls.settings.field_width;
    ui.form_section("fields", |ui| {
        for (key, label, placeholder) in [
            (NAME, tr("Name"), "Wikipedia"),
            (KEYWORD, tr("Keyword"), "@wiki"),
            (URL, tr("Address"), "https://example.org/?q=%s"),
        ] {
            let text = ctx.drafts.entry(key).or_default();
            ui.form_row(key, label, |ui| {
                ui.text_field("field", text).placeholder(placeholder).width(field_width);
            });
        }
    });
    if let Some(problem) = ctx.drafts.get(PROBLEM).filter(|p| !p.is_empty()) {
        ui.label(problem).secondary();
    }
    let mut close = false;
    let mut add = false;
    ui.row("buttons", |ui| {
        ui.spacer();
        close = ui.button("cancel").label(tr("Cancel")).clicked();
        add = ui.button("add").label(tr("Add")).default_button().clicked();
    })
    .align(Align::Center);
    if add {
        let engine = typed_engine(ctx);
        let engines = &ctx.config.preferences.search_engines;
        match engine_problem(&engines.custom, engines.max_custom as usize, &engine) {
            Some(problem) => {
                ctx.drafts.insert(PROBLEM, problem.to_owned());
                ui.invalidate();
            }
            None => {
                ctx.config.preferences.search_engines.custom.push(engine);
                ui.mark_changed();
                close = true;
            }
        }
    }
    if close {
        for key in [NAME, KEYWORD, URL, PROBLEM] {
            ctx.drafts.remove(key);
        }
    }
    close
}

#[cfg(test)]
mod tests {
    use super::*;
    use axion_config::Config;

    fn wiki() -> SearchEngine {
        SearchEngine { name: "Wiki".into(), keyword: "@wiki".into(), url: "https://w.org/?q=%s".into() }
    }

    #[test]
    fn the_users_engines_can_be_the_search_engine() {
        let list = choices(&[wiki()]);
        assert_eq!(list.len(), SEARCH_ENGINES.len() + 1);
        assert_eq!(list.last().map(|(_, u)| u.as_str()), Some("https://w.org/?q={}"));
    }

    #[test]
    fn removing_the_search_engine_falls_back_to_the_default() {
        let mut c = Config::default();
        c.preferences.search_engines.custom = vec![wiki()];
        c.general.search_url = "https://w.org/?q={}".into();
        remove_engine(&mut c, 0);
        assert!(c.preferences.search_engines.custom.is_empty());
        assert_eq!(c.general.search_url, axion_config::General::default().search_url);
        remove_engine(&mut c, 3);
    }
}

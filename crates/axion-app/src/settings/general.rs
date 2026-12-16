//! Settings › General (docs/macos plan §6.2): what Axion opens with, the homepage, the default
//! browser, the language, links from other apps and downloads. The reference pane: every kind
//! of row is here once (pictures, text, popup, switch, custom rows, buttons).

use axion_config::{ExternalInNewWindow, PdfViewer, RemoveDownloads, UiLanguage};
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::controls::picker::{Hue, Picture};
use axion_kit::{Icon, Ui};

use super::schema::{
    Bind, Ctx, Pane, PaneId, bind, button, custom, pictures, popup, row_link, section, slider, switch, text,
    value_label,
};
use super::startup::clean_page;
use super::{Msg, Outcome};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::General,
        tr_mark("General"),
        Icon::Gear,
        Hue::Graphite,
        vec![
            section(
                "startup",
                "",
                vec![
                    pictures(
                        tr_mark("Axion opens with"),
                        STARTUP,
                        vec![
                            (Startup::StartPage, tr_mark("Start Page"), Picture::Glyph(Icon::Home)),
                            (Startup::LastSession, tr_mark("Last Session"), Picture::Glyph(Icon::History)),
                            (Startup::Pages, tr_mark("Specific Pages"), Picture::Glyph(Icon::FileText)),
                        ],
                    )
                    .words("startup start restore session"),
                    custom("startup-pages", "", startup_pages).when(|c, _| c.preferences.startup.open_pages),
                    switch(tr_mark("Reopen every window"), bind!(window.restore_windows))
                        .when(|c, _| c.tabs.restore_session && !c.preferences.startup.open_pages)
                        .words("windows session fenster sitzung restore"),
                    text(tr_mark("Homepage"), HOMEPAGE).placeholder(tr_mark("Start Page")).words("home page"),
                ],
            ),
            section(
                "browser",
                "",
                vec![
                    custom("default-browser", tr_mark("Default browser"), default_browser)
                        .rows()
                        .when(|_, _| cfg!(any(target_os = "linux", windows)))
                        .words("standard"),
                    custom("general.language", tr_mark("Language"), language).words("sprache interface"),
                    custom("language-restart", tr_mark("Restart to switch language"), language_restart)
                        .when(|c, data| data.language_restart_due(c)),
                    popup(
                        tr_mark("Links from other apps"),
                        bind!(links.external_in_new_window),
                        vec![
                            (
                                ExternalInNewWindow::FullscreenOnly,
                                tr_mark("In a Tab, a Window in Fullscreen"),
                            ),
                            (ExternalInNewWindow::Never, tr_mark("Always in a Tab")),
                            (ExternalInNewWindow::Always, tr_mark("Always in a Window")),
                        ],
                    ),
                ],
            ),
            super::exchange::section_rows(),
            section(
                "loading",
                "",
                vec![
                    slider(tr_mark("Stop waiting for a page after"), NAVIGATION_TIMEOUT, 0.0..=120.0, 5.0)
                        .value(timeout_label)
                        .words("timeout wait server answer slow not responding zeitlimit warten antwort"),
                ],
            )
            .note(tr_mark(
                "A page whose server has not answered by then shows \"The server isn't responding\". Automatic leaves it to Chromium, which waits for minutes.",
            )),
            section(
                "downloads",
                tr_mark("Downloads"),
                vec![
                    custom("downloads.directory", tr_mark("Save downloads to"), download_folder)
                        .rows()
                        .words("folder"),
                    switch(tr_mark("Ask where to save each file"), bind!(downloads.ask_where_to_save)),
                    switch(
                        tr_mark("Save to the download folder when there is no file dialog"),
                        bind!(downloads.save_without_dialog),
                    ),
                    popup(
                        tr_mark("Remove download list items"),
                        bind!(downloads.remove_list_items),
                        vec![
                            (RemoveDownloads::Manually, tr_mark("Manually")),
                            (RemoveDownloads::AfterOneDay, tr_mark("After One Day")),
                            (RemoveDownloads::OnQuit, tr_mark("When Axion Quits")),
                        ],
                    ),
                    popup(
                        tr_mark("Open PDF files"),
                        bind!(pdf.viewer),
                        vec![
                            (PdfViewer::Inline, tr_mark("In a Tab")),
                            (PdfViewer::Download, tr_mark("Download Them")),
                        ],
                    )
                    .words("pdf viewer document"),
                ],
            ),
            section(
                "tour",
                "",
                vec![button("welcome-tour", tr_mark("Welcome tour"), tr_mark("Show Welcome Tour"), || {
                    Outcome::ShowWelcomeTour
                })],
            ),
        ],
    )
}

/// `network.navigation_timeout_seconds` (0: Chromium's own) on a slider.
const NAVIGATION_TIMEOUT: Bind<f32> = Bind {
    key: "network.navigation_timeout_seconds",
    get: |c| c.network.navigation_timeout_seconds as f32,
    set: |c, v| c.network.navigation_timeout_seconds = v.max(0.0).round() as u32,
};

fn timeout_label(v: f32) -> String {
    if v <= 0.0 { tr("Automatic").to_owned() } else { tr_fmt!("{n} s", n = v.round()) }
}

// ---- On startup: one choice made of two config keys ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Startup {
    StartPage,
    LastSession,
    Pages,
}

const STARTUP: Bind<Startup> = Bind {
    key: "tabs.restore_session",
    get: |c| {
        if c.preferences.startup.open_pages {
            Startup::Pages
        } else if c.tabs.restore_session {
            Startup::LastSession
        } else {
            Startup::StartPage
        }
    },
    set: |c, v| {
        c.preferences.startup.open_pages = v == Startup::Pages;
        if v != Startup::Pages {
            c.tabs.restore_session = v == Startup::LastSession;
        }
    },
};

/// The homepage field is empty while the start page is the homepage (its placeholder shows).
const HOMEPAGE: Bind<String> = Bind {
    key: "general.homepage",
    get: |c| c.general.homepage_field_text().to_owned(),
    set: |c, v| {
        c.general.homepage = if v.trim().is_empty() { axion_config::START_PAGE_URL.to_owned() } else { v }
    },
};

/// The text typed for a new startup page.
const PAGE_DRAFT: &str = "startup-page";

/// The pages "Specific Pages" opens: one row each with a remove button, then a field to add one.
fn startup_pages(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let mut remove = None;
    for (i, page) in ctx.config.preferences.startup.pages.iter().enumerate() {
        ui.form_row(("page", i as u64), page, |ui| {
            if row_link(ui, "remove", tr("Remove")) {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        ctx.config.preferences.startup.pages.remove(i);
        ui.mark_changed();
    }
    let startup = &ctx.config.preferences.startup;
    if startup.pages.len() >= startup.max_pages as usize {
        return;
    }
    let field_width = ui.theme().theme.controls.settings.field_width;
    let draft = ctx.drafts.entry(PAGE_DRAFT).or_default();
    let mut add = false;
    ui.form_row("add", tr("Add a page"), |ui| {
        ui.text_field("field", draft)
            .placeholder("https://")
            .width(field_width)
            .on_submit(Msg::Submit(PAGE_DRAFT));
        add = row_link(ui, "add", tr("Add"));
    });
    // Return in the field adds too (the window says so in the next build).
    if add || ctx.submitted == Some(PAGE_DRAFT) {
        let text = ctx.drafts.remove(PAGE_DRAFT).unwrap_or_default();
        let pages = &mut ctx.config.preferences.startup.pages;
        match clean_page(text.trim()) {
            Some(page) => {
                if !pages.contains(&page) {
                    pages.push(page);
                    ui.mark_changed();
                }
            }
            // Not an address: it stays in the field.
            None => {
                ctx.drafts.insert(PAGE_DRAFT, text);
            }
        }
    }
}

// ---- Default browser, language ----

/// The default browser's name as a row value, and "Make Axion the Default Browser" while
/// another one is.
fn default_browser(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    use crate::default_browser::State;
    let view = &ctx.data.default_browser;
    let can_change = view.state.as_ref().is_some_and(State::can_change);
    let value = match &view.state {
        _ if view.busy => tr("Changing…").to_owned(),
        None => tr("Checking…").to_owned(),
        Some(State::Axion) => "Axion".to_owned(),
        Some(State::Other(id)) if id.is_empty() => tr("None").to_owned(),
        Some(State::Other(id)) => crate::default_browser::display_name(id),
        Some(State::Unavailable) => tr("Unknown").to_owned(),
    };
    let row = ui.form_row("default-browser", tr("Default browser"), |ui| value_label(ui, &value));
    let other = !matches!(view.state, Some(State::Axion));
    match &view.error {
        Some(error) => drop(
            row.subtitle(&tr_fmt!("Axion could not be made the default browser: {reason}", reason = error)),
        ),
        None if view.handed_to_system && other => {
            drop(row.subtitle(tr("Choose Axion in Windows Settings to finish.")))
        }
        None => drop(row),
    }
    if can_change && other && !view.busy {
        ui.form_action_row("make-default", tr("Make Axion the Default Browser"))
            .on_click(Msg::Run(Outcome::MakeDefaultBrowser));
    }
}

/// A language in its own name ("System default" for the system's).
fn language_name(language: UiLanguage) -> &'static str {
    crate::locale::native_name(language).unwrap_or_else(|| tr("System default"))
}

fn language(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let names: Vec<&str> = UiLanguage::ALL.iter().map(|&l| language_name(l)).collect();
    let before = UiLanguage::ALL.iter().position(|&l| l == ctx.config.general.language).unwrap_or(0);
    let mut i = before;
    ui.popup("popup", &mut i, &names).plain(super::schema::VALUE_ROLE);
    if i != before
        && let Some(&language) = UiLanguage::ALL.get(i)
    {
        ctx.config.general.language = language;
        ui.mark_changed();
    }
}

fn language_restart(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    if row_link(ui, "later", tr("Later")) {
        ui.send(Msg::LanguageLater);
    }
    if row_link(ui, "restart", tr("Restart")) {
        ui.send(Msg::Run(Outcome::RestartAxion));
    }
}

// ---- Downloads ----

/// The folder's name as a nav row's value; a click picks another folder.
fn download_folder(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let folder = &ctx.config.downloads.directory;
    let name = std::path::Path::new(folder).file_name().and_then(|n| n.to_str()).unwrap_or(folder);
    let shown = if folder.is_empty() { tr("Downloads") } else { name };
    ui.form_nav_row("downloads.directory", tr("Save downloads to"), Some(shown))
        .on_click(Msg::Run(Outcome::ChooseDownloadFolder));
}

#[cfg(test)]
mod tests {
    use super::*;
    use axion_config::Config;

    #[test]
    fn startup_choice_maps_onto_two_keys() {
        let mut c = Config::default();
        (STARTUP.set)(&mut c, Startup::LastSession);
        assert!(c.tabs.restore_session && !c.preferences.startup.open_pages);
        (STARTUP.set)(&mut c, Startup::Pages);
        assert!(c.preferences.startup.open_pages);
        assert_eq!((STARTUP.get)(&c), Startup::Pages);
        (STARTUP.set)(&mut c, Startup::StartPage);
        assert!(!c.tabs.restore_session && !c.preferences.startup.open_pages);
    }

    #[test]
    fn empty_homepage_is_the_start_page() {
        let mut c = Config::default();
        (HOMEPAGE.set)(&mut c, String::new());
        assert_eq!((HOMEPAGE.get)(&c), "");
        (HOMEPAGE.set)(&mut c, "https://example.com/".into());
        assert_eq!((HOMEPAGE.get)(&c), "https://example.com/");
    }
}

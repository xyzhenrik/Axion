//! Settings › Tabs (docs/macos plan §6.2): the tab layout cards, new tabs in the background,
//! closing tabs after a while, the Memory Saver cards (Custom shows the tab rules one by one)
//! and the sites Memory Saver leaves alone.

use axion_config::{MemorySaver, TabBarStyle, Tabs};
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::controls::picker::{Hue, Picture};
use axion_kit::{Icon, Ui};

use super::schema::{
    Bind, Ctx, Pane, PaneId, bind, custom, pictures, popup, row_link, section, slider, switch, value_label,
};
use super::{Msg, SettingsData};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Tabs,
        tr_mark("Tabs"),
        Icon::TabOverview,
        Hue::Blue,
        vec![
            section(
                "layout",
                "",
                vec![
                    pictures(
                        tr_mark("Tab layout"),
                        bind!(layout.tab_bar),
                        vec![
                            (TabBarStyle::Separate, tr_mark("Separate"), Picture::TabsSeparate),
                            (TabBarStyle::Compact, tr_mark("Compact"), Picture::TabsCompact),
                        ],
                    )
                    .large()
                    .words("tab bar compact separate tableiste"),
                    switch(tr_mark("Open links in the background"), bind!(tabs.open_links_in_background))
                        .words("new tab background hintergrund"),
                    popup(
                        tr_mark("Close tabs"),
                        bind!(tabs.close_after_days),
                        vec![
                            (0, tr_mark("Manually")),
                            (1, tr_mark("After One Day")),
                            (7, tr_mark("After One Week")),
                            (30, tr_mark("After One Month")),
                        ],
                    )
                    .words("close old tabs automatically schließen"),
                ],
            )
            .note(tr_mark("Axion can close tabs you have not looked at for a while.")),
            section(
                "memory",
                "",
                vec![
                    pictures(
                        tr_mark("Memory Saver"),
                        MEMORY_SAVER,
                        vec![
                            (MemorySaver::Off, tr_mark("Off"), Picture::Glyph(Icon::Play)),
                            (MemorySaver::Balanced, tr_mark("Balanced"), Picture::Glyph(Icon::CircleHalf)),
                            (MemorySaver::Maximum, tr_mark("Maximum"), Picture::Glyph(Icon::Pause)),
                            (MemorySaver::Custom, tr_mark("Custom"), Picture::Glyph(Icon::Settings)),
                        ],
                    )
                    .words("memory freeze unload discard ram speicher"),
                    slider(tr_mark("Pause tabs after"), bind!(tabs.freeze_after_minutes), 0.0..=120.0, 1.0)
                        .value(minutes)
                        .words("freeze einfrieren")
                        .when(custom_saver),
                    slider(tr_mark("Unload tabs after"), bind!(tabs.discard_after_minutes), 0.0..=480.0, 5.0)
                        .value(minutes)
                        .words("discard entladen")
                        .when(custom_saver),
                    switch(tr_mark("Limit memory"), bind!(tabs.limit_memory)).when(custom_saver),
                    slider(tr_mark("Memory budget"), BUDGET, 0.0..=32_768.0, 512.0)
                        .value(budget)
                        .when(|c, data| custom_saver(c, data) && c.tabs.limit_memory),
                    custom("memory-used", tr_mark("Memory in use"), memory_used)
                        .when(|_, data| data.memory_used.is_some()),
                ],
            )
            .note(tr_mark("Pauses and unloads unused tabs. Tabs playing sound keep running.")),
            section(
                "unloaded",
                tr_mark("Unloaded tabs"),
                vec![
                    switch(tr_mark("Keep back and forward history"), bind!(tabs.restore_history))
                        .words("back forward history discard zurück vor verlauf entladen"),
                    switch(tr_mark("Keep scroll position"), bind!(tabs.restore_scroll))
                        .words("scroll position bildlauf"),
                    switch(tr_mark("Keep form contents"), bind!(tabs.restore_form_state))
                        .words("form input text formular eingaben"),
                ],
            )
            .note(tr_mark(
                "An unloaded tab comes back as you left it. Form contents stay in memory only, never passwords.",
            )),
            section(
                "exceptions",
                tr_mark("Always keep these sites active"),
                vec![
                    custom("preferences.performance.memory_saver_exceptions", "", exceptions)
                        .words("memory saver exceptions ausnahmen"),
                ],
            )
            .note(tr_mark("Includes their subdomains.")),
        ],
    )
}

fn custom_saver(c: &axion_config::Config, _: &SettingsData) -> bool {
    c.tabs.memory_saver == MemorySaver::Custom
}

fn minutes(v: f32) -> String {
    if v <= 0.0 { tr("Never").to_owned() } else { tr_fmt!("{n} min", n = v.round()) }
}

fn budget(v: f32) -> String {
    if v <= 0.0 { tr("Automatic").to_owned() } else { tr_fmt!("{n} GB", n = format!("{:.1}", v / 1024.0)) }
}

fn memory_used(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let used = ctx.data.memory_used.unwrap_or(0);
    let gb = used as f64 / (1024.0 * 1024.0 * 1024.0);
    value_label(ui, &tr_fmt!("{n} GB", n = format!("{gb:.1}")));
}

// ---- Memory Saver: a card over three tab rules ----

/// The tab rules a card stands for: freeze after, unload after (minutes), limit memory.
fn preset(saver: MemorySaver, tabs: &Tabs) -> Option<(f32, f32, bool)> {
    let balanced = Tabs::default();
    match saver {
        MemorySaver::Off => Some((0.0, 0.0, false)),
        MemorySaver::Balanced => {
            Some((balanced.freeze_after_minutes, balanced.discard_after_minutes, balanced.limit_memory))
        }
        MemorySaver::Maximum => {
            let [freeze, discard] = tabs.memory_saver_maximum;
            Some((freeze, discard, true))
        }
        MemorySaver::Custom => None,
    }
}

/// The card shown: `custom` stays custom; a preset whose rules were edited in config.toml
/// shows as Custom too.
const MEMORY_SAVER: Bind<MemorySaver> = Bind {
    key: "tabs.memory_saver",
    get: |c| {
        let t = &c.tabs;
        let rules = (t.freeze_after_minutes, t.discard_after_minutes, t.limit_memory);
        match preset(t.memory_saver, t) {
            Some(p) if p == rules => t.memory_saver,
            _ => MemorySaver::Custom,
        }
    },
    set: |c, saver| {
        c.tabs.memory_saver = saver;
        if let Some((freeze, discard, limit)) = preset(saver, &c.tabs) {
            c.tabs.freeze_after_minutes = freeze;
            c.tabs.discard_after_minutes = discard;
            c.tabs.limit_memory = limit;
        }
    },
};

/// `tabs.memory_budget_mb` (0: automatic) on a slider.
const BUDGET: Bind<f32> = Bind {
    key: "tabs.memory_budget_mb",
    get: |c| c.tabs.memory_budget_mb as f32,
    set: |c, v| c.tabs.memory_budget_mb = v.max(0.0).round() as u32,
};

// ---- Exceptions ----

/// The site typed for a new exception.
const EXCEPTION_DRAFT: &str = "memory-exception";

/// One row per site with a remove button, then a field to add one.
fn exceptions(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let mut remove = None;
    for (i, site) in ctx.config.preferences.performance.memory_saver_exceptions.iter().enumerate() {
        ui.form_row(("site", i as u64), site, |ui| {
            if row_link(ui, "remove", tr("Remove")) {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        ctx.config.preferences.performance.memory_saver_exceptions.remove(i);
        ui.mark_changed();
    }
    let performance = &ctx.config.preferences.performance;
    if performance.memory_saver_exceptions.len() >= performance.max_exceptions as usize {
        return;
    }
    let field_width = ui.theme().theme.controls.settings.field_width;
    let draft = ctx.drafts.entry(EXCEPTION_DRAFT).or_default();
    let mut add = false;
    ui.form_row("add-site", tr("Add a site"), |ui| {
        ui.text_field("field", draft)
            .placeholder("example.com")
            .width(field_width)
            .on_submit(Msg::Submit(EXCEPTION_DRAFT));
        add = row_link(ui, "add", tr("Add"));
    });
    if add || ctx.submitted == Some(EXCEPTION_DRAFT) {
        let text = ctx.drafts.remove(EXCEPTION_DRAFT).unwrap_or_default();
        let sites = &mut ctx.config.preferences.performance.memory_saver_exceptions;
        match clean_site(&text) {
            Some(site) => {
                if !sites.contains(&site) {
                    sites.push(site);
                    ui.mark_changed();
                }
            }
            None => {
                ctx.drafts.insert(EXCEPTION_DRAFT, text);
            }
        }
    }
}

/// The host of what was typed (`https://www.example.com/x` → `www.example.com`), or `None`
/// when it is no host name.
fn clean_site(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text.split_once("://").map_or(text, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let host =
        host.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(host, |(h, _)| h);
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let valid = !host.is_empty()
        && host.split('.').all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    valid.then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axion_config::Config;

    #[test]
    fn memory_saver_cards_write_the_tab_rules() {
        let mut c = Config::default();
        assert_eq!((MEMORY_SAVER.get)(&c), MemorySaver::Balanced);
        (MEMORY_SAVER.set)(&mut c, MemorySaver::Off);
        assert_eq!((c.tabs.freeze_after_minutes, c.tabs.discard_after_minutes), (0.0, 0.0));
        assert!(!c.tabs.limit_memory);
        (MEMORY_SAVER.set)(&mut c, MemorySaver::Maximum);
        assert_eq!([c.tabs.freeze_after_minutes, c.tabs.discard_after_minutes], c.tabs.memory_saver_maximum);
        // Custom keeps the rules; a preset edited by hand reads as Custom.
        (MEMORY_SAVER.set)(&mut c, MemorySaver::Custom);
        assert_eq!(c.tabs.freeze_after_minutes, c.tabs.memory_saver_maximum[0]);
        assert_eq!((MEMORY_SAVER.get)(&c), MemorySaver::Custom);
        (MEMORY_SAVER.set)(&mut c, MemorySaver::Balanced);
        c.tabs.freeze_after_minutes = 33.0;
        assert_eq!((MEMORY_SAVER.get)(&c), MemorySaver::Custom);
    }

    #[test]
    fn budget_round_trips() {
        let mut c = Config::default();
        (BUDGET.set)(&mut c, 4096.0);
        assert_eq!(c.tabs.memory_budget_mb, 4096);
        assert_eq!((BUDGET.get)(&c), 4096.0);
        assert_eq!(budget(0.0), "Automatic");
    }

    #[test]
    fn exception_sites_are_hosts() {
        assert_eq!(clean_site(" https://Music.Example.com/x?y "), Some("music.example.com".into()));
        assert_eq!(clean_site("example.com:8080"), Some("example.com".into()));
        assert_eq!(clean_site("not a site"), None);
        assert_eq!(clean_site("localhost"), Some("localhost".into()));
        assert_eq!(clean_site("a..b"), None);
    }
}

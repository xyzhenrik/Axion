//! Settings › Advanced (docs/macos plan §6.2): sub-pages for Network & VPN (`network.rs`),
//! Languages (`languages.rs`), Fonts (`fonts.rs`), Performance (`performance.rs`: Energy
//! Saver, the way to Memory Saver), Hardware (graphics card cards, hardware acceleration, what
//! the GPU session uses), Developer, and the keys that are only in `config.toml`.

use axion_config::GpuChoice;
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::controls::picker::{Hue, Picture};
use axion_kit::{Icon, Ui};

use super::schema::{
    CONFIG_FILE, CONFIG_FILE_NOTE, Ctx, Pane, PaneId, bind, config_file_rows, custom, page, pictures,
    section, switch,
};
use super::{Msg, Outcome};

/// The sub-pages' keys (`--open=settings:advanced/network`).
pub const NETWORK: &str = "network";
pub const LANGUAGES_PAGE: &str = "languages";
pub const FONTS: &str = "fonts";
pub const PERFORMANCE: &str = "performance";
pub const HARDWARE: &str = "hardware";
pub const DEVELOPER: &str = "developer";
pub const CONFIG: &str = "config-file";

pub fn pane() -> Pane {
    let mut sections = super::network::sections();
    sections.extend(super::languages::sections());
    sections.extend(super::fonts::sections());
    sections.extend(super::performance::sections());
    sections.extend([
        section(
            "gpu",
            "",
            vec![
                pictures(
                    tr_mark("Graphics card"),
                    bind!(hardware.gpu),
                    vec![
                        (GpuChoice::Auto, tr_mark("Automatic"), Picture::Glyph(Icon::Screen)),
                        (GpuChoice::Low, tr_mark("Integrated"), Picture::Glyph(Icon::Moon)),
                        (GpuChoice::High, tr_mark("Dedicated"), Picture::Glyph(Icon::Gauge)),
                    ],
                )
                .help(tr_mark(
                    "Integrated saves power, Dedicated is the fastest. Automatic prefers the dedicated card.",
                ))
                .words("gpu grafikkarte adapter"),
                switch(tr_mark("Use hardware acceleration"), bind!(hardware.enabled))
                    .help(tr_mark("Off: pages, video and canvas are drawn in software."))
                    .words("gpu"),
                custom("restart", tr_mark("Applies after restarting Axion."), restart)
                    .when(|c, d| d.hardware.as_ref().is_some_and(|h| h.startup.needs_restart(c))),
            ],
        )
        .page(HARDWARE),
        section(
            "gpu-status",
            tr_mark("In Use"),
            vec![
                custom("gpu-info", "", gpu_status).when(|_, d| d.hardware.is_some()).words("gpu diagnostics"),
            ],
        )
        .page(HARDWARE),
        section(
            "developer",
            "",
            vec![
                switch(tr_mark("Developer tools"), bind!(devtools.enabled))
                    .help(tr_mark("Inspect pages with Chromium's developer tools."))
                    .words("devtools inspect console"),
            ],
        )
        .page(DEVELOPER),
        section("config-file", CONFIG_FILE, vec![custom("config-keys", "", config_file_rows)])
            .note(CONFIG_FILE_NOTE)
            .page(CONFIG),
    ]);
    Pane::new(
        PaneId::Advanced,
        tr_mark("Advanced"),
        Icon::Settings,
        Hue::Graphite,
        tr_mark("Network, languages, fonts, performance, hardware and the config file."),
        sections,
    )
    .pages(vec![
        page(
            NETWORK,
            tr_mark("Network & VPN"),
            Icon::Network,
            Hue::Blue,
            tr_mark("Proxies, WireGuard and Tor, routes per site, and Secure DNS."),
        ),
        page(
            LANGUAGES_PAGE,
            tr_mark("Languages"),
            Icon::Translate,
            Hue::Teal,
            tr_mark("The languages sites show, and spelling."),
        ),
        page(
            FONTS,
            tr_mark("Fonts"),
            Icon::TextSize,
            Hue::Purple,
            tr_mark("The fonts and text sizes of web pages."),
        ),
        page(
            PERFORMANCE,
            tr_mark("Performance"),
            Icon::Gauge,
            Hue::Orange,
            tr_mark("Memory Saver and Energy Saver."),
        ),
        page(
            HARDWARE,
            tr_mark("Hardware"),
            Icon::Screen,
            Hue::Indigo,
            tr_mark("The graphics card and hardware acceleration."),
        ),
        page(
            DEVELOPER,
            tr_mark("Developer"),
            Icon::Code,
            Hue::Graphite,
            tr_mark("Tools for web developers."),
        ),
        page(
            CONFIG,
            CONFIG_FILE,
            Icon::FileText,
            Hue::Graphite,
            tr_mark("Settings that are only in config.toml."),
        ),
    ])
}

fn restart(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    ui.button("restart")
        .label(tr("Restart Axion"))
        .default_button()
        .on_click(Msg::Run(Outcome::RestartAxion));
}

/// What the GPU session uses: the card, the others, page frames, video decoding, Chromium.
fn gpu_status(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let Some(status) = &ctx.data.hardware else { return };
    let value_width = ui.theme().theme.controls.settings.value_width;
    let info = |ui: &mut Ui<Msg>, key: &'static str, label: &str, value: &str| {
        ui.form_row(key, label, |ui| {
            ui.label(value).secondary().max_width(value_width);
        });
    };
    let describe = |a: &crate::hardware::AdapterLine| {
        tr_fmt!(
            "{name} ({backend}, {kind})",
            name = a.name.as_str(),
            backend = a.backend.as_str(),
            kind = a.kind
        )
    };
    info(ui, "in-use", tr("Graphics card"), &describe(&status.in_use));
    let in_use = (&status.in_use.name, status.in_use.vendor, status.in_use.device);
    for (i, adapter) in status
        .adapters
        .iter()
        .filter(|a| (&a.name, a.vendor, a.device) != in_use)
        .enumerate()
        .take(MAX_ADAPTERS)
    {
        ui.form_row(("other", i), tr("Also available"), |ui| {
            ui.label(&describe(adapter)).secondary().max_width(value_width);
        });
    }
    let frames = match status.frames {
        crate::hardware::FrameMode::Gpu => tr("Shared GPU memory"),
        crate::hardware::FrameMode::Software => tr("System memory"),
    };
    info(ui, "frames", tr("Page frames"), frames);
    let video = if status.video_decoding { tr("Hardware (VA-API)") } else { tr("Software") };
    info(ui, "video", tr("Video decoding"), video);
    info(ui, "chromium", "Chromium", &status.cef_version);
    let overridden: Vec<String> = [("AXION_GPU", &status.env.gpu), ("AXION_OSR", &status.env.osr)]
        .into_iter()
        .filter_map(|(name, value)| value.as_ref().map(|v| format!("{name}={v}")))
        .collect();
    if !overridden.is_empty() {
        info(ui, "env", tr("Set by the environment"), &overridden.join(", "));
    }
    ui.form_row("diagnostics", "", |ui| {
        ui.spacer();
        ui.button("copy").label(tr("Copy Diagnostics")).on_click(Msg::Run(Outcome::CopyDiagnostics));
    });
}

/// At most this many other cards are listed.
const MAX_ADAPTERS: usize = 4;

#[cfg(test)]
mod tests {
    use axion_config::Config;

    use super::super::schema::{self, Control};
    use super::*;

    #[test]
    fn every_section_is_on_a_sub_page_that_exists() {
        let pane = pane();
        for s in &pane.sections {
            let page = s.page.unwrap_or_else(|| panic!("{} is on no sub-page", s.key));
            assert!(pane.page(page).is_some(), "{}: no sub-page {page}", s.key);
        }
        for p in &pane.pages {
            assert!(pane.sections.iter().any(|s| s.page == Some(p.key)), "{} is empty", p.key);
        }
    }

    #[test]
    fn the_graphics_card_cards_write_the_hardware_key() {
        let pane = schema::get(PaneId::Advanced);
        let gpu = pane.sections.iter().flat_map(|s| &s.settings).find(|s| s.key == "hardware.gpu").unwrap();
        let Control::Pictures(choice, _) = &gpu.control else { panic!("cards") };
        let mut config = Config::default();
        choice.set(&mut config, 1);
        assert_eq!(config.hardware.gpu, GpuChoice::Low);
        assert_eq!(pane.page_of(gpu).map(|p| p.key), Some(HARDWARE));
    }

    #[test]
    fn search_finds_the_sub_pages_settings() {
        for (query, key, page) in [
            ("graphics card", "hardware.gpu", HARDWARE),
            ("developer tools", "devtools.enabled", DEVELOPER),
            ("check spelling", "preferences.languages.spellcheck", LANGUAGES_PAGE),
            ("text size", "preferences.fonts.size", FONTS),
            ("memory saver", "memory-saver-link", PERFORMANCE),
            ("energy saver", "preferences.performance.energy_saver", PERFORMANCE),
            ("kill switch", "network.kill_switch", NETWORK),
            ("secure dns", "preferences.secure_dns.mode", NETWORK),
        ] {
            let r = schema::search(query, 40);
            let found = r.settings.iter().find_map(|(p, s)| {
                (p.id == PaneId::Advanced).then(|| s.iter().find(|s| s.key == key).map(|s| p.page_of(s)))?
            });
            let found = found.unwrap_or_else(|| panic!("{query}: no {key}"));
            assert_eq!(found.map(|p| p.key), Some(page), "{query}");
        }
    }
}

//! Settings › Appearance (docs/macos plan §6.2): Light/Dark/Auto cards, the accent dots, the
//! Liquid Glass preview and slider, the Effects cards (Liquid Glass / Flat), the window frame
//! cards, the window buttons' side, Colour in tab bar, the text size, and the accessibility
//! switches that change how the glass looks (Increase Contrast, Reduce Motion; Reduce
//! Transparency is only in `config.toml`).

use axion_config::{
    AssistiveTech, Color, Config, ControlsSide, GlassStyle, Hues, ThemeMode, TintMode, WindowDecorations,
};
use axion_i18n::{tr, tr_mark};
use axion_kit::controls::picker::{Hue, Picture, Swatch};
use axion_kit::{ColorRole, Corner, Icon, Ink, IntoKey, Justify, Level, NodeId, PaintOp, Ui, rgba};
use axion_ui::taffy::{Dimension, LengthPercentageAuto, Position};

use super::Msg;
use super::schema::{
    Bind, Ctx, Pane, PaneId, bind, custom, dots, pictures, popup, section, slider, switch, text,
};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Appearance,
        tr_mark("Appearance"),
        Icon::CircleHalf,
        Hue::Indigo,
        vec![
            section(
                "look",
                "",
                vec![
                    pictures(
                        tr_mark("Appearance"),
                        bind!(appearance.theme),
                        vec![
                            (ThemeMode::Light, tr_mark("Light"), Picture::WindowLight),
                            (ThemeMode::Dark, tr_mark("Dark"), Picture::WindowDark),
                            (ThemeMode::Auto, tr_mark("Auto"), Picture::WindowAuto),
                        ],
                    )
                    .words("theme dark mode light mode hell dunkel"),
                    dots(
                        tr_mark("Accent colour"),
                        ACCENT,
                        Accent::ALL.iter().map(|&a| (Some(a), a.name(), Swatch::Hue(a.hue()))).collect(),
                    )
                    .words("accent color highlight akzentfarbe"),
                ],
            ),
            section(
                "glass",
                "",
                vec![
                    pictures(
                        tr_mark("Effects"),
                        bind!(glass.style),
                        vec![
                            (GlassStyle::Liquid, tr_mark("Liquid Glass"), Picture::Glyph(Icon::GlassClear)),
                            (GlassStyle::Flat, tr_mark("Flat"), Picture::Glyph(Icon::Gauge)),
                        ],
                    )
                    .words("glass performance transparency flat glas"),
                    custom("glass.amount", tr_mark("Transparency"), glass_amount)
                        .rows()
                        .when(|c, _| c.glass.style == GlassStyle::Liquid)
                        .words("liquid glass clear tinted transparency slider glas transparenz klar getönt"),
                ],
            ),
            section(
                "window",
                "",
                vec![
                    pictures(
                        tr_mark("Window frame"),
                        bind!(window.decorations),
                        vec![
                            (WindowDecorations::Custom, tr_mark("Axion"), Picture::FrameAxion),
                            (WindowDecorations::System, tr_mark("System"), Picture::FrameSystem),
                        ],
                    )
                    .words("title bar decorations titlebar fensterrahmen"),
                ],
            ),
            section(
                "buttons",
                "",
                vec![
                    pictures(
                        tr_mark("Window buttons"),
                        bind!(window.controls_side),
                        vec![
                            (ControlsSide::Left, tr_mark("Left"), Picture::ButtonsLeft),
                            (ControlsSide::Right, tr_mark("Right"), Picture::ButtonsRight),
                        ],
                    )
                    .when(|c, _| c.window.decorations == WindowDecorations::Custom)
                    .words("traffic lights close minimize window controls side fensterknöpfe ampel"),
                ],
            ),
            section(
                "display",
                "",
                vec![
                    switch(tr_mark("Colour in tab bar"), TINT_FROM_PAGE)
                        .words("color tint page colour farbe"),
                    slider(tr_mark("Text size"), bind!(appearance.text_scale), 0.8..=1.5, 0.05)
                        .value(percent)
                        .words("font zoom scale schriftgröße"),
                ],
            ),
            section(
                "websites",
                tr_mark("Websites"),
                vec![
                    switch(tr_mark("Dark mode for websites"), bind!(preferences.accessibility.force_dark))
                        .help(tr_mark(
                            "Darkens pages that have no dark theme of their own while Axion is dark.",
                        ))
                        .words("force dark web contents pages weiß dunkel webseiten"),
                    switch(
                        tr_mark("Skip pages that are already dark"),
                        bind!(preferences.accessibility.force_dark_skip_dark_pages),
                    )
                    .help(tr_mark(
                        "Pages with a dark theme of their own stay as they are: darkening them again garbles icons and colours.",
                    ))
                    .when(|c, _| c.preferences.accessibility.force_dark)
                    .words("force dark already skip icons farben"),
                    text(tr_mark("Never darken"), SITES_OFF)
                        .help(tr_mark("Sites to leave as they are, separated by commas."))
                        .placeholder(tr_mark("None"))
                        .when(|c, _| c.preferences.accessibility.force_dark)
                        .words("exceptions sites ausnahmen"),
                ],
            ),
            section(
                "accessibility",
                tr_mark("Accessibility"),
                vec![
                    switch(tr_mark("Increase contrast"), bind!(preferences.accessibility.increase_contrast)),
                    switch(tr_mark("Reduce motion"), bind!(preferences.accessibility.reduce_motion))
                        .words("animation bewegung"),
                    popup(
                        tr_mark("Screen reader support"),
                        bind!(preferences.accessibility.enabled),
                        vec![
                            (AssistiveTech::Auto, tr_mark("Automatic")),
                            (AssistiveTech::On, tr_mark("On")),
                            (AssistiveTech::Off, tr_mark("Off")),
                        ],
                    )
                    .help(tr_mark(
                        "Lets screen readers such as Orca read and operate Axion's own controls. Automatic costs nothing until one is running. Applies to new windows.",
                    ))
                    .words("orca screen reader at-spi accessibility bildschirmleser vorlesen"),
                    switch(tr_mark("Read web pages"), bind!(preferences.accessibility.page_content))
                        .help(tr_mark(
                            "Screen readers read and operate the page of the visible tab. It is only prepared while a screen reader is running.",
                        ))
                        .when(|c, _| c.preferences.accessibility.enabled != AssistiveTech::Off)
                        .words("orca screen reader web page content webseite inhalt vorlesen"),
                    switch(tr_mark("Announce downloads"), bind!(preferences.accessibility.announce_downloads))
                        .help(tr_mark("Screen readers say when a download finishes or fails."))
                        .when(|c, _| c.preferences.accessibility.enabled != AssistiveTech::Off)
                        .words("orca screen reader download ansage"),
                ],
            ),
        ],
    )
}

fn percent(v: f32) -> String {
    format!("{} %", (v * 100.0).round())
}

// ---- Accent colour: a system hue, kept as its colour ----

/// The accent dots (spec §5.2, without Multicolor: Axion has no per-app colours).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Accent {
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Yellow,
    Green,
    Graphite,
}

impl Accent {
    pub(crate) const ALL: [Accent; 8] = [
        Accent::Blue,
        Accent::Purple,
        Accent::Pink,
        Accent::Red,
        Accent::Orange,
        Accent::Yellow,
        Accent::Green,
        Accent::Graphite,
    ];

    pub(crate) fn hue(self) -> Hue {
        match self {
            Accent::Blue => Hue::Blue,
            Accent::Purple => Hue::Purple,
            Accent::Pink => Hue::Pink,
            Accent::Red => Hue::Red,
            Accent::Orange => Hue::Orange,
            Accent::Yellow => Hue::Yellow,
            Accent::Green => Hue::Green,
            Accent::Graphite => Hue::Graphite,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Accent::Blue => tr_mark("Blue"),
            Accent::Purple => tr_mark("Purple"),
            Accent::Pink => tr_mark("Pink"),
            Accent::Red => tr_mark("Red"),
            Accent::Orange => tr_mark("Orange"),
            Accent::Yellow => tr_mark("Yellow"),
            Accent::Green => tr_mark("Green"),
            Accent::Graphite => tr_mark("Graphite"),
        }
    }

    fn color(self, hues: &Hues) -> Color {
        match self {
            Accent::Blue => hues.blue,
            Accent::Purple => hues.purple,
            Accent::Pink => hues.pink,
            Accent::Red => hues.red,
            Accent::Orange => hues.orange,
            Accent::Yellow => hues.yellow,
            Accent::Green => hues.green,
            Accent::Graphite => hues.graphite,
        }
    }

    /// The hue `color` is in either scheme (none: a colour of its own, set in config.toml).
    fn of(config: &Config, color: Color) -> Option<Accent> {
        let schemes = [&config.theme.light.hues, &config.theme.dark.hues];
        Accent::ALL.into_iter().find(|a| schemes.iter().any(|h| a.color(h) == color))
    }
}

/// `appearance.accent` holds the light variant of the hue (the theme picks the scheme's).
pub(crate) const ACCENT: Bind<Option<Accent>> = Bind {
    key: "appearance.accent",
    get: |c| Accent::of(c, c.appearance.accent),
    set: |c, v| {
        if let Some(a) = v {
            c.appearance.accent = a.color(&c.theme.light.hues);
        }
    },
};

/// The sites force dark mode leaves alone, as one comma-separated line.
const SITES_OFF: Bind<String> = Bind {
    key: "preferences.accessibility.force_dark_sites_off",
    get: |c| c.preferences.accessibility.force_dark_sites_off.join(", "),
    set: |c, line| {
        // A trailing comma keeps an empty entry, so the field can be typed into (it is read
        // back from the list on every frame); empty entries match no site.
        let mut sites: Vec<String> =
            line.split([',', ';']).map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
        if line.trim_end().ends_with([',', ';']) {
            sites.push(String::new());
        }
        c.preferences.accessibility.force_dark_sites_off = sites;
    },
};

/// Turning the colour on needs a tint mode that takes the page's colour.
const TINT_FROM_PAGE: Bind<bool> = Bind {
    key: "appearance.tint_from_page",
    get: |c| c.appearance.tint_from_page,
    set: |c, on| {
        c.appearance.tint_from_page = on;
        if on && c.appearance.tint_mode == TintMode::Neutral {
            c.appearance.tint_mode = TintMode::Top;
        }
    },
};

// ---- Liquid Glass: the live preview and the slider (spec §1.6, §5.2) ----

/// The preview's backdrop: soft hue blobs (x, y, diameter as shares of the card's height).
const BLOBS: [(Hue, f32, f32, f32); 5] = [
    (Hue::Orange, -0.15, -0.35, 1.1),
    (Hue::Pink, 0.75, 0.1, 1.0),
    (Hue::Blue, 1.55, -0.3, 1.2),
    (Hue::Green, 2.35, 0.35, 0.9),
    (Hue::Yellow, 1.1, 0.6, 0.7),
];

/// The glass rows: the preview card (live glass over colour) centred in a row of its own, then
/// a normal form row "Transparency" with the plain slider (clear to tinted) at its right.
fn glass_amount(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let tokens = ui.theme().theme.controls.settings.clone();
    let locked = ctx.config.preferences.accessibility.reduce_transparency
        || ctx.config.preferences.accessibility.increase_contrast;
    let mut amount = if locked { 1.0 } else { ctx.config.glass.amount };
    let before = amount;
    let width = tokens.glass_preview_width;
    drop(
        ui.form_row("glass.preview", "", |ui| {
            ui.row("card", |ui| preview(ui, &tokens)).fill_width().justify(Justify::Center);
        })
        .centered(),
    );
    let mut row = ui.form_row("glass.amount", tr("Transparency"), |ui| {
        drop(
            ui.slider("slider", &mut amount, 0.0..=1.0)
                .enabled(!locked)
                .width(width)
                .shrink(1.0)
                .min_width(60.0),
        );
    });
    if locked {
        row = row.subtitle(tr("Reduce Transparency makes the glass opaque."));
    }
    drop(row.shrinking_controls());
    if !locked && amount != before {
        ctx.config.glass.amount = amount;
        ui.mark_changed();
    }
}

/// An absolutely placed box in the current parent (pt).
fn place(ui: &mut Ui<Msg>, key: impl IntoKey, rect: [f32; 4], corner: Corner) -> NodeId {
    let node = ui.element(key).corner(corner).node();
    let style = ui.style_mut(node);
    style.position = Position::Absolute;
    style.inset.left = LengthPercentageAuto::length(rect[0]);
    style.inset.top = LengthPercentageAuto::length(rect[1]);
    style.size.width = Dimension::length(rect[2]);
    style.size.height = Dimension::length(rect[3]);
    node
}

/// A toolbar over colour: Share, More and a search capsule as live glass (the window's own
/// glass, so it shows the slider's and the accessibility settings' look at once).
fn preview(ui: &mut Ui<Msg>, tokens: &axion_config::SettingsWindow) {
    let (w, h) = (tokens.glass_preview_width, tokens.glass_preview_height);
    let colors = ui.theme().theme.colors;
    ui.element("preview")
        .width(w)
        .height(h)
        .corner(Corner::Radius(tokens.glass_preview_radius))
        .clip()
        .fill(ColorRole::WindowBackground)
        .children(|ui| {
            for (i, (hue, x, y, d)) in BLOBS.into_iter().enumerate() {
                let node = place(ui, ("blob", i as u64), [x * h, y * h, d * h, d * h], Corner::Circle);
                ui.paint(node, PaintOp::Fill { color: Ink::Rgba(rgba(hue.color(&colors))), inset: 0.0 });
            }
            let inset = tokens.glass_preview_inset;
            let bar = place(ui, "bar", [inset, inset, w - 2.0 * inset, h - 2.0 * inset], Corner::Square);
            ui.with_parent(bar, |ui| {
                ui.row("toolbar", |ui| {
                    // A picture of a toolbar: its buttons do nothing. One glass level over the
                    // panel, so the glass sees the colour under it.
                    ui.toolbar_button("share", Icon::Share).no_tooltip().glass(Level::FLOATING);
                    ui.spacer();
                    ui.glass_container("tools", |ui| {
                        ui.toolbar_button("more", Icon::More).no_tooltip().glass(Level::FLOATING);
                        ui.toolbar_button("search", Icon::Search).label(tr("Search")).glass(Level::FLOATING);
                    });
                })
                .fill_width();
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::schema::search;

    fn finds(query: &str, pane: PaneId, key: &str) -> bool {
        search(query, 40).settings.iter().any(|(p, s)| p.id == pane && s.iter().any(|s| s.key == key))
    }

    #[test]
    fn search_finds_the_rows_of_appearance_tabs_and_start_page() {
        assert!(finds("liquid glass", PaneId::Appearance, "glass.amount"));
        assert!(finds("accent", PaneId::Appearance, "appearance.accent"));
        assert!(!finds(
            "reduce transparency",
            PaneId::Appearance,
            "preferences.accessibility.reduce_transparency"
        ));
        assert!(finds("window buttons", PaneId::Appearance, "window.controls_side"));
        assert!(finds("compact", PaneId::Tabs, "layout.tab_bar"));
        assert!(finds("memory saver", PaneId::Tabs, "tabs.memory_saver"));
        assert!(finds("exceptions", PaneId::Tabs, "preferences.performance.memory_saver_exceptions"));
        assert!(finds("wallpaper", PaneId::StartPage, "home.background"));
        assert!(finds("clock", PaneId::StartPage, "home.show_clock"));
    }

    #[test]
    fn accent_dots_round_trip_through_either_scheme() {
        let mut c = Config::default();
        assert_eq!((ACCENT.get)(&c), Some(Accent::Blue));
        (ACCENT.set)(&mut c, Some(Accent::Pink));
        assert_eq!(c.appearance.accent, c.theme.light.hues.pink);
        c.appearance.accent = c.theme.dark.hues.green;
        assert_eq!((ACCENT.get)(&c), Some(Accent::Green));
        c.appearance.accent = Color::rgb(0x123456);
        assert_eq!((ACCENT.get)(&c), None, "a colour of its own is no dot");
    }

    #[test]
    fn colour_in_tab_bar_needs_a_tint_mode() {
        let mut c = Config::default();
        (TINT_FROM_PAGE.set)(&mut c, true);
        assert!(c.appearance.tint_from_page && c.appearance.tint_mode != TintMode::Neutral);
    }

    /// The accent row at a pane width and text size: every dot (and its ring) lies inside the
    /// box, in one line, clear of the title, and the row keeps its height.
    fn accent_row(
        width: f32,
        text_scale: f32,
        scheme: axion_kit::Scheme,
    ) -> (Vec<axion_kit::Rect>, [axion_kit::Rect; 3]) {
        use crate::settings::schema::{Ctx, draw_pane};
        use axion_kit::{FrameInfo, KitTheme};
        let mut config = Config::default();
        config.appearance.text_scale = text_scale;
        let data = crate::settings::SettingsData::default();
        let mut drafts = std::collections::HashMap::new();
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, scheme));
        for t in [0.01, 0.02] {
            let mut ctx = Ctx { config: &mut config, data: &data, drafts: &mut drafts, submitted: None };
            ui.frame(FrameInfo { viewport: [width, 900.0], scale: 1.0, time: t }, |ui| {
                draw_pane(ui, &pane(), None, &mut ctx);
            });
        }
        let rect = |path: &str| ui.rect_of(Ui::<Msg>::key_for(path)).expect(path);
        let dots = (0..8)
            .map(|n| rect(&format!("form/look/box/appearance.accent/controls/dots/dot-{n}/swatch")))
            .collect();
        let row = rect("form/look/box/appearance.accent");
        let title = rect("form/look/box/appearance.accent/title");
        let bx = rect("form/look/box");
        let slider = rect("form/glass/box/glass.amount/controls/slider");
        let gbox = rect("form/glass/box");
        assert!(
            slider.x >= gbox.x + 16.0 && slider.x + slider.w <= gbox.x + gbox.w - 16.0,
            "{width} {text_scale}: slider {slider:?} in {gbox:?}"
        );
        (dots, [row, title, bx])
    }

    #[test]
    fn the_accent_row_fits_at_every_width_and_text_size() {
        for scheme in [axion_kit::Scheme::Light, axion_kit::Scheme::Dark] {
            for (width, scale) in [(640.0, 1.0), (420.0, 1.0), (420.0, 1.5), (420.0, 0.8), (700.0, 1.5)] {
                let (dots, [row, title, bx]) = accent_row(width, scale, scheme);
                assert!(row.h >= 49.0, "{width} {scale}: row {row:?}");
                let ring = 4.5;
                for (n, d) in dots.iter().enumerate() {
                    assert!(
                        d.x - ring >= bx.x && d.x + d.w + ring <= bx.x + bx.w + 0.01,
                        "{width} {scale}: dot {n} {d:?} box {bx:?}"
                    );
                    assert!(
                        d.y - ring >= row.y && d.y + d.h + ring <= row.y + row.h,
                        "{width} {scale}: dot {n} vertical"
                    );
                    assert!(
                        d.x >= title.x + title.w - 0.01 || d.y + d.h <= title.y || d.y >= title.y + title.h,
                        "{width} {scale}: dot {n} overlaps the title"
                    );
                    for e in &dots[..n] {
                        let apart =
                            d.x >= e.x + e.w || e.x >= d.x + d.w || d.y >= e.y + e.h || e.y >= d.y + d.h;
                        assert!(apart, "{width} {scale}: dots overlap");
                    }
                }
            }
        }
    }
}

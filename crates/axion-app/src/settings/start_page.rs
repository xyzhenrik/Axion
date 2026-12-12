//! Settings › Start Page (docs/macos plan §6.2): what the start page shows, and its background
//! (a grid of the added images, dim and blur).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use axion_config::ClockFormat;
use axion_i18n::{tr, tr_mark};
use axion_kit::controls::picker::{Hue, Picture, PictureSize};
use axion_kit::{Icon, Ui};
use axion_ui::taffy::{Dimension, FlexWrap};

use super::schema::{Ctx, Pane, PaneId, bind, custom, popup, section, slider, switch};
use super::{ImageSink, Msg, Outcome, SettingsData};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::StartPage,
        tr_mark("Start Page"),
        Icon::Home,
        Hue::Orange,
        tr_mark("What the start page shows and its background."),
        vec![
            section(
                "sections",
                tr_mark("Show on Start Page"),
                vec![
                    switch(tr_mark("Search field"), bind!(home.show_search)).words("suche"),
                    switch(tr_mark("Favourites"), bind!(home.show_top_sites))
                        .help(tr_mark("Pinned and most visited sites."))
                        .words("favorites top sites most visited tiles favoriten"),
                    switch(tr_mark("Shields statistics"), bind!(home.show_stats))
                        .help(tr_mark("Trackers and ads blocked, time saved."))
                        .words("stats blocked trackers"),
                    switch(tr_mark("Clock"), bind!(home.show_clock)).words("time uhr"),
                    popup(
                        tr_mark("Clock format"),
                        bind!(home.clock_format),
                        vec![
                            (ClockFormat::Auto, tr_mark("Automatic")),
                            (ClockFormat::H12, tr_mark("12-Hour")),
                            (ClockFormat::H24, tr_mark("24-Hour")),
                        ],
                    )
                    .when(|c, _| c.home.show_clock),
                    switch(tr_mark("Greeting"), bind!(home.show_greeting))
                        .help(tr_mark("“Good morning” with your name."))
                        .words("hello greeting begrüßung"),
                    switch(tr_mark("Varied greetings"), bind!(home.greeting_variety))
                        .help(tr_mark("By weekday, the first visit of the day and holidays."))
                        .words("greeting variety weekday holiday abwechslung")
                        .when(|c, _| c.home.show_greeting),
                ],
            ),
            section(
                "background",
                tr_mark("Background"),
                vec![
                    custom("home.background", "", backgrounds).words("wallpaper image picture hintergrund"),
                    slider(tr_mark("Dim"), bind!(home.background_dim), 0.0..=1.0, 0.05)
                        .value(percent)
                        .words("darken abdunkeln")
                        .when(has_background),
                    slider(tr_mark("Blur"), bind!(home.background_blur), 0.0..=40.0, 1.0)
                        .value(|v| format!("{v:.0}"))
                        .words("unschärfe")
                        .when(has_background),
                ],
            ),
        ],
    )
}

fn has_background(c: &axion_config::Config, _: &SettingsData) -> bool {
    !c.home.background.is_empty()
}

fn percent(v: f32) -> String {
    format!("{} %", (v * 100.0).round())
}

// ---- The background grid ----

/// The compositor image id of the background `name`'s thumbnail (Settings registers them).
pub fn image_id(name: &str) -> u64 {
    let mut h = DefaultHasher::new();
    "settings-background".hash(&mut h);
    name.hash(&mut h);
    h.finish()
}

/// Hands the thumbnails Settings lists to its compositor (only the ones that changed), and
/// forgets the ones that went.
pub fn register_images(
    compositor: &mut impl ImageSink,
    registered: &mut HashMap<u64, wgpu::TextureView>,
    data: &SettingsData,
) {
    let mut wanted = HashMap::new();
    for card in &data.backgrounds {
        if let Some((view, _)) = &card.image {
            wanted.insert(image_id(&card.name), view);
        }
    }
    registered.retain(|id, _| {
        let keep = wanted.contains_key(id);
        if !keep {
            compositor.remove_image(*id);
        }
        keep
    });
    for (id, view) in wanted {
        if registered.get(&id) != Some(view) {
            // Thumbnails hold sRGB-encoded values in a linear format.
            compositor.set_image(id, view.clone(), false);
            registered.insert(id, view.clone());
        }
    }
}

/// "None" and every added image as cards (they wrap), then Add and Remove.
fn backgrounds(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let form = ui.theme().theme.controls.form.clone();
    let mut selected = ctx.config.home.background.clone();
    let before = selected.clone();
    ui.element("grid").padding_x(form.row_padding_x).padding_y(form.row_padding_y).fill_width().children(
        |ui| {
            let mut picker = ui.picture_picker("cards", &mut selected).picture_size(PictureSize::Large);
            let node = picker.node();
            let style = picker.ui().style_mut(node);
            style.flex_wrap = FlexWrap::Wrap;
            style.size.width = Dimension::percent(1.0);
            style.flex_shrink = 1.0;
            picker = picker.option(String::new(), tr("None"), Picture::Glyph(Icon::Minus));
            for card in &ctx.data.backgrounds {
                let picture = match card.image {
                    Some(_) => Picture::Image(image_id(&card.name)),
                    None => Picture::Glyph(if card.loading { Icon::LoaderCircle } else { Icon::FileImage }),
                };
                picker = picker.option(card.name.clone(), "", picture);
            }
            drop(picker);
        },
    );
    if selected != before {
        ctx.config.home.background = selected;
        ui.mark_changed();
    }
    let chosen = ctx.config.home.background.clone();
    let status = ctx.data.background_status.clone();
    ui.form_row("background-actions", status.as_deref().unwrap_or(""), |ui| {
        if !chosen.is_empty() {
            ui.button("remove").label(tr("Remove")).on_click(Msg::Run(Outcome::RemoveBackground(chosen)));
        }
        ui.button("add").label(tr("Add Image…")).on_click(Msg::Run(Outcome::ChooseBackground));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_ids_differ_by_name() {
        assert_eq!(image_id("a.jpg"), image_id("a.jpg"));
        assert_ne!(image_id("a.jpg"), image_id("b.jpg"));
    }
}

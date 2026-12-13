//! Settings › Start Page (docs/macos plan §6.2): what the start page shows, and its background
//! (a grid of the added images, dim and blur).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use axion_config::{BackgroundRotation, ClockFormat, WeatherPosition, WeatherUnits};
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
        vec![
            section(
                "sections",
                tr_mark("Show on Start Page"),
                vec![
                    switch(tr_mark("Search field"), bind!(home.show_search)).words("suche"),
                    switch(tr_mark("Favourites"), bind!(home.show_top_sites))
                        .words("favorites top sites most visited tiles favoriten"),
                    switch(tr_mark("Show bookmarks"), bind!(home.show_bookmarks))
                        .words("bookmarks tiles favorites lesezeichen"),
                    custom("home.bookmark_count", tr_mark("Number of bookmarks"), bookmark_count)
                        .words("bookmarks count how many tiles anzahl lesezeichen")
                        .when(|c, _| c.home.show_bookmarks),
                    switch(tr_mark("Shields statistics"), bind!(home.show_stats))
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
                    switch(tr_mark("Notes"), bind!(home.show_notes)).words("note quick notizen"),
                    switch(tr_mark("Weather"), bind!(home.show_weather))
                        .words("forecast temperature wetter open-meteo"),
                    custom("home.weather_city", "", weather_city)
                        .words("weather location city stadt ort wetter")
                        .when(|c, _| c.home.show_weather),
                    popup(
                        tr_mark("Weather position"),
                        bind!(home.weather_position),
                        vec![
                            (WeatherPosition::TopRight, tr_mark("Top Right")),
                            (WeatherPosition::TopLeft, tr_mark("Top Left")),
                            (WeatherPosition::BottomLeft, tr_mark("Bottom Left")),
                            (WeatherPosition::BottomRight, tr_mark("Bottom Right")),
                        ],
                    )
                    .words("weather corner place wetter ecke position")
                    .when(|c, _| c.home.show_weather),
                    popup(
                        tr_mark("Temperature unit"),
                        bind!(home.weather_units),
                        vec![
                            (WeatherUnits::Celsius, tr_mark("Celsius")),
                            (WeatherUnits::Fahrenheit, tr_mark("Fahrenheit")),
                        ],
                    )
                    .words("weather units grad")
                    .when(|c, _| c.home.show_weather),
                    switch(tr_mark("Greeting"), bind!(home.show_greeting)).words("hello greeting begrüßung"),
                    switch(tr_mark("Varied greetings"), bind!(home.greeting_variety))
                        .words("greeting variety weekday holiday abwechslung")
                        .when(|c, _| c.home.show_greeting),
                ],
            ),
            section(
                "background",
                tr_mark("Background"),
                vec![
                    custom("home.background", "", backgrounds).words("wallpaper image picture hintergrund"),
                    popup(
                        tr_mark("Rotate backgrounds"),
                        bind!(home.background_rotation),
                        vec![
                            (BackgroundRotation::Off, tr_mark("Off")),
                            (BackgroundRotation::Landscapes, tr_mark("Axion Landscapes")),
                            (BackgroundRotation::Tab, tr_mark("Every New Tab")),
                            (BackgroundRotation::Hour, tr_mark("Every Hour")),
                            (BackgroundRotation::Day, tr_mark("Every Day")),
                        ],
                    )
                    .words("wallpaper cycle change slideshow wechseln hintergrund"),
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

/// The Weather city: a field with the geocoder's suggestions under it, and what searching
/// sends where. Typing, choosing and the keys are the browser's (`Browser::city_*`).
fn weather_city(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    use crate::city_picker;
    let form = ui.theme().theme.controls.form.clone();
    let mut text = ctx.data.city.text.clone();
    let before = text.clone();
    ui.form_row("city", tr("City"), |ui| {
        ui.element("field").width(260.0).children(|ui| {
            city_picker::field(ui, &mut text, Msg::Run(Outcome::CitySubmit));
        });
    });
    if text != before {
        ui.send(Msg::Run(Outcome::CityText(text)));
    }
    let view = &ctx.data.city;
    ui.element("city-list").padding_x(form.row_padding_x).fill_width().children(|ui| {
        city_picker::results(ui, view, |i| Msg::Run(Outcome::CityPick(i)));
    });
    ui.form_row("city-help", "", |ui| {
        ui.label(tr("Searching sends what you type to open-meteo.com, through your network settings."))
            .text_role(axion_kit::TextRole::Footnote)
            .secondary()
            .shrink(1.0);
    });
}

/// The bookmark tiles' count: its value and a stepper (1 to 10).
fn bookmark_count(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let max = crate::home::BOOKMARKS_MAX;
    let current = ctx.config.home.bookmark_count.clamp(1, max);
    let mut value = current as f32;
    ui.label(&current.to_string()).secondary();
    ui.stepper("count", &mut value, 1.0..=max as f32, 1.0);
    let value = value.round() as u32;
    if value != current {
        ctx.config.home.bookmark_count = value;
        ui.mark_changed();
    }
}

fn has_background(c: &axion_config::Config, _: &SettingsData) -> bool {
    !c.home.background.is_empty() || c.home.background_rotation != BackgroundRotation::Off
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

/// "Shuffle" and every added image as cards (they wrap), then a "+" tile that opens the file
/// chooser; a hovered image shows the X that deletes it (the start page's own panel does the
/// same, with the same pieces).
fn backgrounds(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    use crate::browser::screens::start_page::{add_background_tile, delete_button};
    let form = ui.theme().theme.controls.form.clone();
    let card = ui.theme().theme.controls.picker.large;
    let t = ui.theme().theme.controls.start_page.clone();
    // Shuffle is the default: an empty value (an older "no picture") counts as shuffle.
    let mut selected = ctx.config.home.background.clone();
    if selected.is_empty() {
        selected = crate::home::landscapes::RANDOM.to_owned();
    }
    let before = selected.clone();
    ui.element("grid").padding_x(form.row_padding_x).padding_y(form.row_padding_y).fill_width().children(
        |ui| {
            let mut picker = ui.picture_picker("cards", &mut selected).picture_size(PictureSize::Large);
            let node = picker.node();
            let style = picker.ui().style_mut(node);
            style.flex_wrap = FlexWrap::Wrap;
            style.size.width = Dimension::percent(1.0);
            style.flex_shrink = 1.0;
            picker = picker.option(
                crate::home::landscapes::RANDOM.to_owned(),
                tr("Shuffle"),
                Picture::Glyph(Icon::Shuffle),
            );
            // The X sits inside the card's rounded corner.
            let inset = 0.5 * card.radius;
            let at = [card.width - inset - t.delete_size, inset];
            for item in &ctx.data.backgrounds {
                let picture = match item.image {
                    Some(_) => Picture::Image(image_id(&item.name)),
                    None => Picture::Glyph(if item.loading { Icon::LoaderCircle } else { Icon::FileImage }),
                };
                let title =
                    crate::home::landscapes::get(&item.name).map_or_else(|| tr("Picture"), |l| tr(l.title));
                picker = picker.option_with(item.name.clone(), title, picture, |ui, hovered| {
                    let key = ui.parent_key().child(&"delete");
                    let over_x = ui.state(key).is_some_and(|s| s.is_hovered());
                    if (hovered || over_x) && !item.loading && !item.builtin {
                        delete_button(ui, &t, at, Msg::Run(Outcome::RemoveBackground(item.name.clone())));
                    }
                });
            }
            let node = picker.node();
            picker.ui().with_parent(node, |ui| {
                add_background_tile(
                    ui,
                    &t,
                    [card.width, card.height],
                    0.0,
                    card.radius,
                    Msg::Run(Outcome::ChooseBackground),
                );
            });
        },
    );
    if selected != before {
        ctx.config.home.background = selected;
        // A picture of one's own choosing ends the "Axion Landscapes" rotation, which would
        // override it.
        let home = &mut ctx.config.home;
        if home.background != crate::home::landscapes::RANDOM
            && home.background_rotation == BackgroundRotation::Landscapes
        {
            home.background_rotation = BackgroundRotation::Off;
        }
        ui.mark_changed();
    }
    // Only a problem with a picture says anything.
    if let Some(status) = ctx.data.background_status.clone() {
        ui.form_row("background-status", "", |ui| {
            ui.label(&status).secondary().shrink(1.0);
        });
    }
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

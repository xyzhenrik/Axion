//! The sidebar's Now Playing card on the kit (E9; `crate::now_playing` is its model and keeps
//! its room in the old sidebar). Artwork and titles (a click shows the tab), the timeline with
//! elapsed and remaining time, and previous / play-pause / next as plain glyph buttons, on a
//! regular glass card. Only the card is glass: the timeline is a thin line with a dot, the
//! buttons plain glyphs. Titles are cleaned (`axion_media::release`) and cut to one line each.

use axion_i18n::tr;
use axion_kit::{Align, ColorRole, Corner, Icon, Justify, Level, PaintOp, Sense, TextRole, Ui};
use axion_media::format_time;

use super::media_text::{MediaTitle, fit};
use super::{Browser, Frame, Msg as ScreenMsg, WindowView};
use crate::now_playing::Art;

/// The kit image id of the card's artwork (one at a time).
pub(crate) const ART_IMAGE: u64 = 0xA27_0E9;

/// What the card sends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Msg {
    /// The artwork or the titles: show the tab.
    Show,
    Toggle,
    Previous,
    Next,
    /// The timeline moved (0-1).
    Seek(f32),
    /// The timeline was pressed or let go.
    Held(bool),
}

/// What is on the artwork tile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Tile {
    /// The page's artwork (`ART_IMAGE`), filling the tile.
    Image,
    /// The site's icon (`ART_IMAGE`), smaller, on the tile.
    Favicon,
    /// The media glyph.
    #[default]
    Glyph,
}

/// What the card shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// Where the card is (pt), while it shows.
    pub frame: Option<Frame>,
    pub title: String,
    pub subtitle: String,
    pub playing: bool,
    pub timeline: f32,
    pub elapsed: String,
    pub remaining: String,
    pub seekable: bool,
    pub can_next: bool,
    pub tile: Tile,
    /// `Art` generation (the picture was registered again).
    pub art: u64,
    pub art_side: f32,
    /// The one-line bar of a low window.
    pub compact: bool,
    /// The sidebar floats over the page: the card draws above the sidebar's own backing.
    pub floating: bool,
}

pub(crate) fn state(b: &Browser) -> State {
    let card = b.chrome.now_playing();
    let (Some(frame), Some(now)) = (card.frame(&b.ui), card.now()) else { return State::default() };
    let (art, generation) = card.art();
    let tile = match art {
        Some(Art::Image(_)) => Tile::Image,
        Some(Art::Favicon(_)) => Tile::Favicon,
        _ => Tile::Glyph,
    };
    let seekable = !now.live && now.duration > 0.0;
    State {
        frame: Some(frame),
        title: now.title.clone(),
        subtitle: now.subtitle.clone(),
        playing: now.playing,
        timeline: card.timeline(),
        elapsed: format_time(now.time),
        remaining: match (now.live, seekable) {
            (true, _) => tr("Live").to_owned(),
            (false, true) => format!("\u{2212}{}", format_time(now.duration - now.time)),
            (false, false) => "\u{2212}:\u{2212}\u{2212}".to_owned(),
        },
        seekable,
        can_next: now.can_next,
        tile,
        art: generation,
        art_side: card.art_side(),
        compact: card.compact(),
        floating: b.chrome.kit_bar().sidebar_floating,
    }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::NowPlaying(msg)
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, _w: &WindowView) {
    let Some(frame) = s.frame else { return };
    let t = ui.theme().theme.controls.media.clone();
    if s.compact {
        mini(ui, s, frame, &t);
        return;
    }
    let side = s.art_side;
    let card = ui
        .column("now-playing", |ui| {
            // Artwork and titles: one button that shows the tab.
            let header = ui
                .row("header", |ui| {
                    let tile = ui
                        .row("tile", |ui| match s.tile {
                            Tile::Image => {
                                let art = ui
                                    .element("art")
                                    .width(side)
                                    .height(side)
                                    .corner(Corner::Radius(t.card_art_radius));
                                let node = art.node();
                                drop(art);
                                ui.paint(node, PaintOp::Image { id: ART_IMAGE, opacity: 1.0 });
                            }
                            Tile::Favicon => {
                                let icon = ui.element("icon").width(side * 0.5).height(side * 0.5);
                                let node = icon.node();
                                drop(icon);
                                ui.paint(node, PaintOp::Image { id: ART_IMAGE, opacity: 1.0 });
                            }
                            Tile::Glyph => {
                                ui.icon(Icon::Media).color(ColorRole::Accent);
                            }
                        })
                        .width(side)
                        .height(side)
                        .corner(Corner::Radius(t.card_art_radius))
                        .justify(Justify::Center)
                        .fill(ColorRole::Fill2);
                    drop(tile);
                    ui.column("titles", |ui| {
                        let name = MediaTitle::new(&s.title);
                        let title = fit(ui, &name.title, TextRole::Callout, true, 1);
                        ui.label(&title).text_role(TextRole::Callout).emphasized().shrink(1.0);
                        let second = fit(ui, &name.secondary_with(&s.subtitle), TextRole::Footnote, false, 1);
                        ui.label(&second).text_role(TextRole::Footnote).secondary().shrink(1.0);
                    })
                    .grow(1.0)
                    .shrink(1.0)
                    .min_width(0.0)
                    .gap(2.0)
                    .clip();
                })
                .height(side)
                .gap(t.card_padding)
                .sense(Sense::CLICK)
                .tooltip(&s.title)
                .on_click(send(Msg::Show));
            drop(header);

            // The timeline.
            ui.row("timeline", |ui| {
                ui.label(&s.elapsed).text_role(TextRole::Caption1).secondary();
                let mut value = s.timeline;
                let before = value;
                let slider = ui
                    .media_slider("track", &mut value)
                    .track(t.card_track)
                    .knob(t.card_knob)
                    .height(t.card_timeline);
                let key = slider.id();
                let slider = slider.enabled(s.seekable);
                drop(slider);
                crate::pip::report_held(ui, key, |held| send(Msg::Held(held)));
                if value != before {
                    ui.send(send(Msg::Seek(value)));
                }
                ui.label(&s.remaining).text_role(TextRole::Caption1).secondary();
            })
            .height(t.card_timeline)
            .gap(t.card_row_gap);

            // Previous, play/pause, next.
            ui.row("transport", |ui| {
                ui.button("previous")
                    .icon(Icon::Previous)
                    .borderless()
                    .tooltip(tr("Previous"))
                    .on_click(send(Msg::Previous));
                let (icon, tip) =
                    if s.playing { (Icon::Pause, tr("Pause")) } else { (Icon::Play, tr("Play")) };
                ui.button("toggle").icon(icon).borderless().tooltip(tip).on_click(send(Msg::Toggle));
                ui.button("next")
                    .icon(Icon::Next)
                    .borderless()
                    .tooltip(tr("Next"))
                    .enabled(s.can_next)
                    .on_click(send(Msg::Next));
            })
            .height(t.card_button)
            .gap(t.card_button_gap)
            .justify(Justify::Center)
            .align(Align::Center);
        })
        .at([frame.origin.x, frame.origin.y])
        .width(frame.size.x)
        .height(frame.size.y)
        .padding(t.card_padding)
        .gap(t.card_row_gap)
        .corner(Corner::Radius(t.card_radius))
        .glass(Level::CHROME)
        .glass_appearance();
    if s.floating {
        card.layer(Level::FLOATING_TOP);
    }
}

/// The card in a low window: one line of artwork, title and play/pause, so the sidebar's list
/// keeps its room.
fn mini(ui: &mut Ui<ScreenMsg>, s: &State, frame: Frame, t: &axion_config::MediaControls) {
    let side = t.card_mini_art;
    let card = ui
        .row("now-playing", |ui| {
            let header = ui
                .row("header", |ui| {
                    let tile = ui
                        .row("tile", |ui| match s.tile {
                            Tile::Image => {
                                let art = ui
                                    .element("art")
                                    .width(side)
                                    .height(side)
                                    .corner(Corner::Radius(t.card_art_radius));
                                let node = art.node();
                                drop(art);
                                ui.paint(node, PaintOp::Image { id: ART_IMAGE, opacity: 1.0 });
                            }
                            Tile::Favicon => {
                                let icon = ui.element("icon").width(side * 0.5).height(side * 0.5);
                                let node = icon.node();
                                drop(icon);
                                ui.paint(node, PaintOp::Image { id: ART_IMAGE, opacity: 1.0 });
                            }
                            Tile::Glyph => {
                                ui.icon(Icon::Media).color(ColorRole::Accent);
                            }
                        })
                        .width(side)
                        .height(side)
                        .shrink(0.0)
                        .corner(Corner::Radius(t.card_art_radius))
                        .justify(Justify::Center)
                        .fill(ColorRole::Fill2);
                    drop(tile);
                    ui.column("titles", |ui| {
                        let name = MediaTitle::new(&s.title);
                        let title = fit(ui, &name.title, TextRole::Callout, true, 1);
                        ui.label(&title).text_role(TextRole::Callout).emphasized().shrink(1.0);
                    })
                    .grow(1.0)
                    .shrink(1.0)
                    .min_width(0.0)
                    .clip();
                })
                .grow(1.0)
                .shrink(1.0)
                .min_width(0.0)
                .height(side)
                .gap(t.card_mini_padding)
                .sense(Sense::CLICK)
                .tooltip(&s.title)
                .on_click(send(Msg::Show));
            drop(header);
            let (icon, tip) = if s.playing { (Icon::Pause, tr("Pause")) } else { (Icon::Play, tr("Play")) };
            ui.button("toggle").icon(icon).borderless().tooltip(tip).on_click(send(Msg::Toggle));
        })
        .at([frame.origin.x, frame.origin.y])
        .width(frame.size.x)
        .height(frame.size.y)
        .padding_x(t.card_mini_padding)
        .align(Align::Center)
        .corner(Corner::Radius(t.card_radius))
        .glass(Level::CHROME)
        .glass_appearance();
    if s.floating {
        card.layer(Level::FLOATING_TOP);
    }
}

impl Browser {
    pub(super) fn now_playing_message(&mut self, msg: Msg) {
        match msg {
            Msg::Show => {
                tracing::info!("Now Playing card: shows its tab");
                if let Some(view) = self.now_playing {
                    self.show_view(view);
                }
            }
            Msg::Toggle => self.now_playing_command(axion_media::Action::Toggle),
            Msg::Previous => self.now_playing_previous(),
            Msg::Next => self.now_playing_command(axion_media::Action::NextTrack),
            Msg::Seek(value) => {
                if let Some(to) = self.chrome.now_playing_seek(value) {
                    self.now_playing_command(axion_media::Action::Seek(to));
                }
            }
            Msg::Held(held) => self.chrome.now_playing_mut().set_held(held),
        }
        self.kit.invalidate();
    }

    /// Registers the card's artwork with the kit when it changed.
    pub(super) fn sync_now_playing_art(&mut self) {
        let (art, generation) = self.chrome.now_playing().art();
        if generation == self.now_art_registered {
            return;
        }
        match art {
            Some(Art::Image(icon) | Art::Favicon(icon)) => {
                self.kit.set_image(ART_IMAGE, icon.0.clone(), false)
            }
            _ => self.kit.remove_image(ART_IMAGE),
        }
        self.now_art_registered = generation;
        self.kit.invalidate();
    }
}

//! The fullscreen media player on the kit (E9): QuickTime-like clear glass controls over the
//! video (`crate::player` is the model).
//!
//! - **Top left:** close (leaves fullscreen), Picture in Picture and, outside private tabs, the
//!   Playlist (add, or a check when saved). **Top right:** the volume capsule (slider and
//!   speaker). **Top centre:** a capsule with "Title - Channel - Site" when there is room.
//! - **Middle:** skip back, play/pause (a spinner while it loads), skip forward.
//! - **Bottom:** the timeline capsule (elapsed, track, remaining or "Live"); above its right end
//!   the audio, quality, captions and speed circles, each only when the page's player offers it,
//!   each opening a kit menu.
//! - **Under the controls** (and not hidden with them): the cover for sound without a picture,
//!   and the captions the bridge reads, lifted clear of the timeline while the controls show.
//!
//! Idle controls fade out (`Transition::Fade`) and then the screen builds nothing for them: a
//! playing video with hidden controls costs the kit no frames, and `State` leaves out what
//! changes with every page report (the time) while they are hidden.

use axion_i18n::tr;
use axion_kit::controls::media::MediaSize;
use axion_kit::controls::menu::MenuPlacement;
use axion_kit::{Align, ColorRole, Corner, Icon, Ink, Justify, KeyId, PaintOp, TextRole, Transition, Ui};
use axion_media::format_time;

use super::{Browser, Frame, Msg as ScreenMsg, WindowView};
use crate::player::{Control, MenuKind, MenuRow, Mode, Outcome, menu_rows, offers};

/// The kit image id of the cover (one at a time).
pub(crate) const COVER_IMAGE: u64 = 0xC0FE_2_0E9;
/// Black, under the cover.
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// What the player's controls send.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Control(Control),
    /// The timeline moved (0-1).
    Seek(f32),
    /// The volume slider moved (0-1).
    Volume(f32),
    /// The timeline or the volume was pressed or let go.
    Held(bool),
    /// The open menu closed by itself (Esc, a click outside).
    MenuClosed,
}

/// The controls while they show.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Controls {
    pub playing: bool,
    pub loading: bool,
    pub silent: bool,
    pub volume: f32,
    pub timeline: f32,
    pub elapsed: String,
    /// "−1:23", or "Live".
    pub remaining: String,
    pub seekable: bool,
    /// "Title - Channel - Site".
    pub heading: Option<String>,
    /// Audio, quality, captions, speed: whether the page's player offers each.
    pub offers: [bool; 4],
    /// The open menu and its rows.
    pub menu: Option<(MenuKind, Vec<MenuRow>)>,
    /// The Playlist button: hidden, add, or saved.
    pub playlist: Option<bool>,
    /// The skip buttons' seconds.
    pub skip: String,
}

/// What the player screen shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// Axion's player covers a fullscreen video.
    pub on: bool,
    /// The video's area (pt).
    pub area: Option<Frame>,
    pub controls: Option<Controls>,
    /// The caption cue over the picture.
    pub cue: String,
    /// The cover for sound without a picture shows (`COVER_IMAGE`).
    pub cover: bool,
    /// `media.caption_*`: font size, share of the width, margin above the bottom, box opacity.
    pub caption_style: [f32; 4],
    /// `media.progress_thickness` and `progress_hit_height`.
    pub progress: [f32; 2],
}

/// Gathers the player's state (read only).
pub(crate) fn state(b: &Browser) -> State {
    let model = &b.player;
    let Some((_, player)) = model.target().filter(|_| model.mode() == Mode::Fullscreen) else {
        return State::default();
    };
    let media = &b.config.media;
    let controls = model.is_shown().then(|| {
        let menu = model.menu().map(|kind| (kind, menu_rows(kind, player, &b.config)));
        Controls {
            playing: player.is_playing(),
            loading: player.loading && !player.paused && media.loading_indicator,
            silent: player.muted || player.volume == 0.0,
            volume: model.volume_shown(),
            timeline: model.timeline(),
            elapsed: format_time(player.time),
            remaining: if player.live {
                tr("Live").to_owned()
            } else {
                format!("−{}", format_time(player.duration - player.time))
            },
            seekable: !player.live && player.duration > 0.0,
            heading: model.heading().map(|h| {
                let mut text = h.title.clone();
                for part in [&h.channel, &h.site] {
                    if !part.is_empty() {
                        text.push_str(" - ");
                        text.push_str(part);
                    }
                }
                text
            }),
            offers: [MenuKind::Audio, MenuKind::Quality, MenuKind::Captions, MenuKind::Speed]
                .map(|k| offers(k, player)),
            menu,
            playlist: model.playlist_button(),
            skip: format!("{}", media.skip_seconds.round() as i64),
        }
    });
    State {
        on: true,
        area: Some(model.area()),
        controls,
        cue: player.cue.clone(),
        cover: model.cover().is_some(),
        caption_style: [
            media.caption_font_size,
            media.caption_max_width.clamp(0.2, 1.0),
            media.caption_bottom_margin,
            media.caption_background_opacity.clamp(0.0, 1.0),
        ],
        progress: [
            media.progress_thickness.max(1.0),
            media.progress_hit_height.max(media.progress_thickness),
        ],
    }
}

fn send(ui: &mut Ui<ScreenMsg>, msg: Msg) {
    ui.send(ScreenMsg::Player(msg));
}

fn control(c: Control) -> ScreenMsg {
    ScreenMsg::Player(Msg::Control(c))
}

/// The text role closest to `size` pt.
fn role_for(ui: &Ui<ScreenMsg>, size: f32) -> TextRole {
    const ROLES: [TextRole; 7] = [
        TextRole::LargeTitle,
        TextRole::Title1,
        TextRole::Title2,
        TextRole::Title3,
        TextRole::Body,
        TextRole::Footnote,
        TextRole::Caption1,
    ];
    ROLES
        .into_iter()
        .min_by(|a, b| {
            let da = (ui.theme().text_style(*a).size - size).abs();
            let db = (ui.theme().text_style(*b).size - size).abs();
            da.total_cmp(&db)
        })
        .unwrap_or(TextRole::Body)
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, _w: &WindowView) {
    let Some(area) = s.area.filter(|_| s.on) else { return };
    let t = ui.theme().theme.controls.media.clone();
    let (x, y, w, h) = (area.origin.x, area.origin.y, area.size.x, area.size.y);

    // Under the controls: the cover, then the captions.
    if s.cover {
        let side = area.size.min_element() * 0.5;
        let ground = ui
            .row("player-cover", |ui| {
                let image =
                    ui.element("image").width(side).height(side).corner(Corner::Radius(t.cover_radius));
                let node = image.node();
                drop(image);
                ui.paint(node, PaintOp::Image { id: COVER_IMAGE, opacity: 1.0 });
            })
            .at([x, y])
            .width(w)
            .height(h)
            .justify(Justify::Center);
        let node = ground.node();
        drop(ground);
        ui.paint(node, PaintOp::Fill { color: Ink::Rgba(BLACK), inset: 0.0 });
    }
    let lift = s.controls.as_ref().map_or(0.0, |_| t.margin + t.bar_height + t.small + 2.0 * t.gap);
    captions(ui, s, area, lift);

    let Some(c) = &s.controls else { return };
    let corner = t.corner;

    // Top left: close, Picture in Picture, Playlist.
    ui.row("player-top-left", |ui| {
        ui.media_button("close", Icon::Close, MediaSize::Corner)
            .tooltip(tr("Exit Full Screen"))
            .on_click(control(Control::Fullscreen));
        ui.media_button("pip", Icon::PictureInPicture, MediaSize::Corner)
            .tooltip(tr("Picture in Picture"))
            .on_click(control(Control::PictureInPicture));
        if let Some(saved) = c.playlist {
            let (icon, tip) = if saved {
                (Icon::Check, tr("In Playlist"))
            } else {
                (Icon::PlaylistAdd, tr("Add to Playlist"))
            };
            ui.media_button("playlist", icon, MediaSize::Corner)
                .tooltip(tip)
                .on_click(control(Control::Playlist));
        }
    })
    .at([x + t.margin, y + t.margin])
    .gap(t.gap)
    .transition(Transition::Fade);

    // Top right: the volume.
    let volume_at = [x + w - t.margin - t.volume_width, y + t.margin];
    ui.media_capsule("player-volume", |ui| {
        let mut value = c.volume;
        let before = value;
        let slider = ui.media_slider("slider", &mut value).track(t.volume_track).height(corner);
        let key = slider.id();
        drop(slider);
        held(ui, key);
        if value != before {
            send(ui, Msg::Volume(value));
        }
        let (icon, tip) = if c.silent { (Icon::Muted, tr("Unmute")) } else { (Icon::Volume, tr("Mute")) };
        ui.button("mute").icon(icon).borderless().tooltip(tip).on_click(control(Control::Mute));
    })
    .at(volume_at)
    .width(t.volume_width)
    .height(corner)
    .padding_x(t.bar_padding * 0.75)
    .gap(t.gap * 0.5)
    .transition(Transition::Fade);

    // Top centre: what plays, between the buttons, when there is room.
    let left = 3.0 * corner + 2.0 * t.gap;
    let reserve = t.margin + left.max(t.volume_width) + t.gap;
    let room = w - 2.0 * reserve;
    if let Some(heading) = c.heading.as_deref().filter(|_| room >= t.heading_min_width) {
        ui.row("player-heading", |ui| {
            ui.media_capsule("pill", |ui| {
                ui.label(heading).text_role(TextRole::Callout).emphasized();
            })
            .height(corner)
            .max_width(room)
            .padding_x(t.heading_padding)
            .clip();
        })
        .at([x + reserve, y + t.margin])
        .width(room)
        .justify(Justify::Center)
        .transition(Transition::Fade);
    }

    // Middle: skip back, play/pause (or the spinner), skip forward.
    let row_w = 2.0 * t.skip + t.play + 2.0 * t.centre_gap;
    ui.row("player-centre", |ui| {
        ui.media_button("back", Icon::SkipBack, MediaSize::Skip)
            .transport()
            .badge(&c.skip)
            .tooltip(tr("Skip Back"))
            .on_click(control(Control::SkipBack));
        if c.loading {
            ui.media_capsule("loading", |ui| {
                ui.spinner("spinner");
            })
            .width(t.play)
            .height(t.play)
            .justify(Justify::Center);
        } else {
            let (icon, tip) = if c.playing { (Icon::Pause, tr("Pause")) } else { (Icon::Play, tr("Play")) };
            ui.media_button("play", icon, MediaSize::Play)
                .transport()
                .tooltip(tip)
                .on_click(control(Control::PlayPause));
        }
        ui.media_button("forward", Icon::SkipForward, MediaSize::Skip)
            .transport()
            .badge(&c.skip)
            .tooltip(tr("Skip Forward"))
            .on_click(control(Control::SkipForward));
    })
    .at([x + 0.5 * (w - row_w), y + 0.5 * (h - t.play)])
    .width(row_w)
    .height(t.play)
    .gap(t.centre_gap)
    .transition(Transition::Fade);

    // Above the timeline at the right: audio, quality, captions, speed, each with its menu.
    const SIDE: [(MenuKind, Control, Icon, &str); 4] = [
        (MenuKind::Audio, Control::AudioTrack, Icon::Media, "audio"),
        (MenuKind::Quality, Control::Quality, Icon::Settings, "quality"),
        (MenuKind::Captions, Control::Captions, Icon::Captions, "captions"),
        (MenuKind::Speed, Control::Speed, Icon::Gauge, "speed"),
    ];
    let shown = c.offers.iter().filter(|&&o| o).count() as f32;
    let side_w = shown * t.small + (shown - 1.0).max(0.0) * t.gap;
    let mut anchors: Vec<(MenuKind, KeyId)> = Vec::new();
    ui.row("player-side", |ui| {
        for (i, (kind, ctl, icon, key)) in SIDE.into_iter().enumerate() {
            if !c.offers[i] {
                continue;
            }
            let tip = kind.title();
            let r =
                ui.media_button(key, icon, MediaSize::Small).tooltip(tip).on_click(control(ctl)).response();
            anchors.push((kind, r.key));
        }
    })
    .at([x + w - t.margin - side_w, y + h - t.margin - t.bar_height - t.gap - t.small])
    .gap(t.gap)
    .transition(Transition::Fade);
    if let Some((kind, rows)) = &c.menu
        && let Some(&(_, anchor)) = anchors.iter().find(|(k, _)| k == kind)
    {
        let mut open = true;
        ui.menu(("player-menu", *kind as u32), &mut open, MenuPlacement::Below(anchor), |m| {
            m.header(kind.title());
            for (i, row) in rows.iter().enumerate() {
                m.item(&row.label).checked(row.checked).on_click(control(Control::MenuChoice(i)));
            }
        });
        if !open {
            send(ui, Msg::MenuClosed);
        }
    }

    // Bottom: elapsed, the timeline, remaining.
    ui.media_capsule("player-bar", |ui| {
        ui.label(&c.elapsed).text_role(TextRole::Footnote).secondary();
        let mut value = c.timeline;
        let before = value;
        let slider = ui
            .media_slider("timeline", &mut value)
            .track(s.progress[0])
            .height(s.progress[1].min(t.bar_height));
        let key = slider.id();
        let slider = slider.enabled(c.seekable);
        drop(slider);
        held(ui, key);
        if value != before {
            send(ui, Msg::Seek(value));
        }
        ui.label(&c.remaining).text_role(TextRole::Footnote).secondary();
    })
    .at([x + t.margin, y + h - t.margin - t.bar_height])
    .width(w - 2.0 * t.margin)
    .height(t.bar_height)
    .padding_x(t.bar_padding)
    .gap(t.bar_gap)
    .transition(Transition::Fade);
}

/// Tells the model when a track is pressed or let go (the controls stay while it is held).
fn held(ui: &mut Ui<ScreenMsg>, key: KeyId) {
    let now = ui.state(key).is_some_and(|s| s.is_pressed());
    // Remembered on the widget's own state: one message per change.
    let Some(state) = ui.state_mut(key) else { return };
    let was = state.slots[3] > 0.5;
    state.slots[3] = if now { 1.0 } else { 0.0 };
    if now != was {
        send(ui, Msg::Held(now));
    }
}

/// The cue in a dark box over the bottom of the picture, `lift` pt higher while the controls
/// show.
fn captions(ui: &mut Ui<ScreenMsg>, s: &State, area: Frame, lift: f32) {
    if s.cue.trim().is_empty() {
        return;
    }
    let [size, share, bottom, opacity] = s.caption_style;
    let t = ui.theme().theme.controls.media.clone();
    let role = role_for(ui, size);
    let width = area.size.x * share;
    let leading = ui.theme().text_style(role).leading;
    let lines = s.cue.lines().count().max(1) as f32;
    let box_h = lines * leading + 2.0 * t.caption_padding;
    let top = area.origin.y + area.size.y - bottom - lift - box_h;
    ui.row("player-captions", |ui| {
        let cue = ui
            .column("cue", |ui| {
                for (i, line) in s.cue.lines().enumerate() {
                    ui.row(("line", i as u32), |ui| {
                        ui.label(line).text_role(role).color(ColorRole::Label);
                    })
                    .justify(Justify::Center);
                }
            })
            .padding_x(t.caption_padding)
            .padding_y(t.caption_padding)
            .max_width(width)
            .over_media()
            .corner(Corner::Radius(t.caption_radius))
            .align(Align::Center);
        let node = cue.node();
        drop(cue);
        ui.paint(node, PaintOp::Fill { color: Ink::Rgba([0.0, 0.0, 0.0, opacity]), inset: 0.0 });
    })
    .at([area.origin.x, top])
    .width(area.size.x)
    .justify(Justify::Center);
}

impl Browser {
    pub(super) fn player_message(&mut self, msg: Msg) {
        match msg {
            Msg::Control(c) => self.player_control(c),
            Msg::Seek(value) => {
                if let Some((view, command)) = self.player.seek_command(value) {
                    self.media_command(view, &command);
                }
            }
            Msg::Volume(value) => {
                if let Some((view, commands)) = self.player.volume_command(value) {
                    for command in commands {
                        self.media_command(view, &command);
                    }
                }
            }
            Msg::Held(held) => self.player.set_held(held),
            Msg::MenuClosed => self.player.close_menu(),
        }
        self.kit.invalidate();
    }

    /// A control of the media player, from its menu or its buttons.
    pub(crate) fn player_control(&mut self, control: Control) {
        match self.player.click(control, &self.config) {
            Outcome::Command(view, command) => self.media_command(view, &command),
            Outcome::PictureInPicture(view, player) => self.start_pip(view, player),
            Outcome::AddToPlaylist(view, player) => self.playlist_add_player(view, &player),
            Outcome::Nothing => {}
        }
        self.kit.invalidate();
    }

    /// Registers the cover the player shows (sound without a picture) with the kit.
    pub(crate) fn sync_player_cover(&mut self) {
        let cover = self.player.cover().map(|(view, _)| view.clone());
        if cover.as_ref() != self.player_cover_shown.as_ref() {
            match &cover {
                Some(view) => self.kit.set_image(COVER_IMAGE, view.clone(), false),
                None => self.kit.remove_image(COVER_IMAGE),
            }
            self.player_cover_shown = cover;
            self.kit.invalidate();
        }
    }
}

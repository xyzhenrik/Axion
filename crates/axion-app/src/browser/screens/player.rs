//! The fullscreen media player on the kit (E9): Liquid Glass controls over the video
//! (`crate::player` is the model). The glass follows the appearance (dark chrome: dark glass
//! with white labels, light chrome: light glass with dark labels) and blurs the video behind it.
//!
//! - **Top left:** close (leaves fullscreen), Picture in Picture and, outside private tabs, the
//!   Playlist (add, or a check when saved). **Top right:** the volume: a round button of the
//!   same size as the others (a click mutes), and a slider pill that pops out to its left while
//!   the pointer is over either (`media.volume_grace` after it left). **Top centre:** a capsule
//!   with "Title - Channel - Site" when there is room.
//! - **Middle:** skip back, play/pause (a spinner while it loads), skip forward.
//! - **Bottom:** the timeline, no glass: elapsed, a thin white line (a dot while hovered or
//!   dragged), remaining or "Live", on a soft dark gradient; above its right end the audio,
//!   quality, captions and speed circles, each only when the page's player offers it, each
//!   opening a kit menu.
//! - **Under the controls** (and not hidden with them): the cover for sound without a picture,
//!   and the captions the bridge reads, lifted clear of the timeline while the controls show.
//!
//! Idle controls fade out (`Transition::Fade`) and then the screen builds nothing for them: a
//! playing video with hidden controls costs the kit no frames, and `State` leaves out what
//! changes with every page report (the time) while they are hidden.

use axion_i18n::tr;
use axion_kit::controls::media::MediaSize;
use axion_kit::controls::menu::MenuPlacement;
use axion_kit::{Icon, Ink, Justify, KeyId, PaintOp, TextRole, Transition, Ui};
use axion_media::format_time;

use super::{Browser, Frame, Msg as ScreenMsg, WindowView};
use crate::captions::CaptionStyle;
use crate::player::{Control, MenuKind, MenuRow, Mode, Outcome, menu_rows, offers};

/// The kit image id of the cover (one at a time).
pub(crate) const COVER_IMAGE: u64 = 0xC0FE_20E9;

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
    /// The cover for sound without a picture shows (`COVER_IMAGE`): fitted into a square of
    /// this many pt, and its aspect.
    pub cover: Option<(f32, f32)>,
    /// How the captions look (`media.caption_*`), with the controls hidden.
    pub captions: Option<CaptionStyle>,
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
                // A file name reads as "Magic Repo Man - Season 1, Episode 11".
                let mut text = axion_media::release::one_line(&h.title);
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
        cover: model.cover().map(|(_, (w, h))| {
            let side = model.area().size.min_element() * media.cover_size.clamp(0.1, 1.0);
            (side, *w as f32 / (*h).max(1) as f32)
        }),
        captions: Some(CaptionStyle {
            size: media.caption_font_size,
            max_width: model.area().size.x * media.caption_max_width.clamp(0.2, 1.0),
            bottom: media.caption_bottom_margin,
            opacity: media.caption_background_opacity,
            max_lines: media.caption_max_lines as usize,
        }),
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

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, _w: &WindowView) {
    let Some(area) = s.area.filter(|_| s.on) else { return };
    let t = ui.theme().theme.controls.media.clone();
    let side = ui.theme().theme.controls.overlay_button.size;
    let (x, y, w, h) = (area.origin.x, area.origin.y, area.size.x, area.size.y);

    // Under the controls: the cover, then the captions (lifted clear of the timeline while
    // the controls show).
    if let Some((side, aspect)) = s.cover {
        crate::captions::cover(ui, "player-cover", area, COVER_IMAGE, side, aspect);
    }
    if let Some(mut style) = s.captions {
        if s.controls.is_some() {
            style.bottom += t.margin + t.bar_height + side + 2.0 * t.gap;
        }
        crate::captions::caption_box(ui, "player-captions", &s.cue, area, style);
    }

    let Some(c) = &s.controls else { return };
    let corner = side;
    shade(ui, area, &t);

    // Top left: close, Picture in Picture, Playlist.
    ui.row("player-top-left", |ui| {
        ui.media_button("close", Icon::Close, MediaSize::Corner)
            .tooltip(tr("Exit Fullscreen"))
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

    // Top right: the volume. A round button like the others (a click mutes; hovering gives
    // only the glass shine); its slider pill pops out to its left while the pointer is over
    // either, and stays while the slider is dragged.
    let button_at = [x + w - t.margin - corner, y + t.margin];
    let button = Ui::<ScreenMsg>::key_for("player-volume/mute");
    let pill = Ui::<ScreenMsg>::key_for("player-volume-pill");
    let dragging =
        ui.state(Ui::<ScreenMsg>::key_for("player-volume-pill/slider")).is_some_and(|s| s.is_pressed());
    let open = ui.hover_flyout(button, pill, t.volume_grace, dragging);
    ui.row("player-volume", |ui| {
        let (icon, tip) = if c.silent { (Icon::Muted, tr("Unmute")) } else { (Icon::Volume, tr("Mute")) };
        ui.media_button("mute", icon, MediaSize::Corner).tooltip(tip).on_click(control(Control::Mute));
    })
    .at(button_at)
    .transition(Transition::Fade);
    if open {
        ui.media_capsule("player-volume-pill", |ui| {
            let mut value = c.volume;
            let before = value;
            let slider = ui
                .media_slider("slider", &mut value)
                .track(t.volume_track)
                .hover_knob(t.bar_knob)
                .height(corner);
            let key = slider.id();
            drop(slider);
            held(ui, key);
            if value != before {
                send(ui, Msg::Volume(value));
            }
        })
        .at([button_at[0] - t.volume_pill_gap - t.volume_pill_width, button_at[1]])
        .width(t.volume_pill_width)
        .height(corner)
        .padding_x(0.5 * corner)
        .transition(Transition::Fade);
    }

    // Top centre: what plays, between the buttons, when there is room.
    let left = 3.0 * corner + 2.0 * t.gap;
    let reserve = t.margin + left.max(corner) + t.gap;
    let room = w - 2.0 * reserve;
    if let Some(heading) = c.heading.as_deref().filter(|_| room >= t.heading_min_width) {
        ui.row("player-heading", |ui| {
            let text = super::media_text::clamped(
                ui,
                heading,
                TextRole::Callout,
                true,
                room - 2.0 * t.heading_padding,
                1,
            );
            ui.media_capsule("pill", |ui| {
                ui.label(&text).text_role(TextRole::Callout).emphasized();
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
    let o = ui.theme().theme.controls.overlay_button.clone();
    let row_w = 2.0 * o.skip + o.play + 2.0 * t.centre_gap;
    ui.row("player-centre", |ui| {
        ui.media_button("back", Icon::SkipBack, MediaSize::Skip)
            .transport()
            .badge(&c.skip)
            .turns(false)
            .tooltip(tr("Skip Back"))
            .on_click(control(Control::SkipBack));
        if c.loading {
            ui.media_capsule("loading", |ui| {
                ui.spinner("spinner");
            })
            .width(o.play)
            .height(o.play)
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
            .turns(true)
            .tooltip(tr("Skip Forward"))
            .on_click(control(Control::SkipForward));
    })
    .at([x + 0.5 * (w - row_w), y + 0.5 * (h - o.play)])
    .width(row_w)
    .height(o.play)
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
    let side_w = shown * side + (shown - 1.0).max(0.0) * t.gap;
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
    .at([x + w - t.margin - side_w, y + h - t.margin - t.bar_height - t.gap - side])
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

    // Bottom: elapsed, the timeline, remaining: no glass, a thin white line on the video.
    let [thickness, grab] = s.progress;
    ui.row("player-bar", |ui| {
        ui.label(&c.elapsed).text_role(TextRole::Footnote);
        let mut value = c.timeline;
        let before = value;
        let slider = ui
            .media_slider("timeline", &mut value)
            .track(thickness)
            .hover_knob(t.bar_knob)
            .height(grab.min(t.bar_height));
        let key = slider.id();
        let slider = slider.enabled(c.seekable);
        drop(slider);
        held(ui, key);
        if value != before {
            send(ui, Msg::Seek(value));
        }
        ui.label(&c.remaining).text_role(TextRole::Footnote);
    })
    .over_media()
    .at([x + t.margin, y + h - t.margin - t.bar_height])
    .width(w - 2.0 * t.margin)
    .height(t.bar_height)
    .padding_x(t.bar_padding)
    .gap(t.bar_gap)
    .transition(Transition::Fade);
}

/// The soft dark gradient behind the timeline (`media.shade_height`, `shade_opacity`): bands of
/// growing black, so the white line and the times read over any frame.
fn shade(ui: &mut Ui<ScreenMsg>, area: Frame, t: &axion_config::MediaControls) {
    const BANDS: u32 = 30;
    let height = t.shade_height.min(area.size.y).max(1.0);
    if t.shade_opacity <= 0.0 {
        return;
    }
    ui.column("player-shade", |ui| {
        for i in 0..BANDS {
            let f = (i + 1) as f32 / BANDS as f32;
            let alpha = t.shade_opacity * f * f;
            let band = ui.element(("band", i)).width(area.size.x).height(height / BANDS as f32).node();
            ui.paint(band, PaintOp::Fill { color: Ink::Rgba([0.0, 0.0, 0.0, alpha]), inset: 0.0 });
        }
    })
    .at([area.origin.x, area.origin.y + area.size.y - height])
    .width(area.size.x)
    .height(height)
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
        // The close button leaves a page's fullscreen whatever the page does (it may have
        // navigated away or lost its player).
        let leave = control == Control::Fullscreen && self.page_fs.active();
        match self.player.click(control, &self.config) {
            Outcome::Command(view, command) => self.media_command(view, &command),
            Outcome::PictureInPicture(view, player) => self.start_pip(view, player),
            Outcome::AddToPlaylist(view, player) => self.playlist_add_player(view, &player),
            Outcome::Nothing => {}
        }
        if leave {
            self.page_fullscreen_event(crate::browser::page_fullscreen::Event::Leave);
        }
        self.kit.invalidate();
    }

    /// `media.auto_pip_on_tab_switch`: when another tab is shown, the video playing in the one
    /// left goes into Picture in Picture (unless a PiP window is up already).
    pub(crate) fn sync_auto_pip(&mut self) {
        let now = self.active_view();
        let before = std::mem::replace(&mut self.auto_pip_last, now);
        if !self.config.media.auto_pip_on_tab_switch || before == now || self.pip_view().is_some() {
            return;
        }
        let Some(old) = before else { return };
        let player = crate::browser::find_tab(&self.tabs, &self.parked, old)
            .and_then(|t| t.media.as_ref())
            .and_then(|m| m.primary())
            .filter(|p| p.is_playing() && p.kind == axion_media::Kind::Video)
            .cloned();
        if let Some(player) = player {
            tracing::info!(?old, "the tab left plays a video: Picture in Picture");
            self.start_pip(old, player);
        }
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

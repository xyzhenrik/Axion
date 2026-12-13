//! Axion's own media player over a fullscreen video, laid out like Safari's and QuickTime's:
//! clear glass circles for close, Picture in Picture and the Playlist at the top left, a volume
//! capsule at the top right, skip back, play/pause and skip forward in the middle, the timeline
//! capsule along the bottom and the captions, quality, audio and speed circles (each with its
//! menu) above it. Driven through the media bridge.
//!
//! This is the player's model: which video it is for, whether its controls show, what a click
//! does. The view is the kit screen `browser::screens::player`.
//!
//! The player only takes over in fullscreen: inline, pages keep their own controls. When a video
//! goes fullscreen (the page's button, double-click, F), Axion's player covers it, and a site's
//! own player UI is hidden around the video ("takeover"). Trusted sites
//! (`media.trusted_player_sites`: YouTube, Twitch…) keep their player also in fullscreen. The
//! controls hide after `media.hide_controls_after_seconds` without pointer movement, and then
//! cost no frames (the kit builds nothing for them).

use std::time::{Duration, Instant};

use axion_compositor::Rect as Frame;
use axion_config::Config;
use axion_engine::ViewId;
use axion_i18n::tr;
use axion_media::{Action, Command, Kind, PageMedia, Player};
use glam::Vec2;

use crate::favicons::SiteIcon;

/// After scrubbing, page reports still carry the old time for a moment; ignore them.
const SCRUB_SETTLE: Duration = Duration::from_millis(600);
/// The most rows a menu lists (`media.menu_max_entries` is clamped to it).
const MENU_SLOTS: usize = 48;

/// A control of the player (its buttons, its context menu, the keymap).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    PlayPause,
    SkipBack,
    SkipForward,
    Mute,
    Speed,
    Captions,
    /// Close: leave fullscreen.
    Fullscreen,
    PictureInPicture,
    /// Save the playing video to the Playlist.
    Playlist,
    /// An entry of the speed menu (index into `media.playback_speeds`).
    SpeedChoice(usize),
    /// Opens the quality menu (only shown when the page's player offers levels).
    Quality,
    /// Opens the audio track menu (only shown when there are several tracks).
    AudioTrack,
    /// An entry of the open menu (index into its rows).
    MenuChoice(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Hidden,
    Fullscreen,
}

/// What the player needs to know each frame.
pub struct Context<'a> {
    pub view: Option<ViewId>,
    pub media: Option<&'a PageMedia>,
    /// The page area in logical pixels.
    pub page: Frame,
    pub pointer: Option<Vec2>,
    /// The page made something fullscreen.
    pub page_fullscreen: bool,
    /// The cover to show when the video is only sound (see [`Player::audio_only`]).
    pub cover: Option<SiteIcon>,
    /// The page's title and address (what the heading falls back on), and a Playlist item's.
    pub page_title: &'a str,
    pub page_url: &'a str,
}

/// What the browser should do after a click on the controls.
pub enum Outcome {
    Command(ViewId, Command),
    PictureInPicture(ViewId, Player),
    /// Add this video to the Playlist.
    AddToPlaylist(ViewId, Player),
    Nothing,
}

/// The fullscreen player's state (see the module docs).
pub struct PlayerModel {
    mode: Mode,
    /// The view and player the controls are about.
    target: Option<(ViewId, Player)>,
    /// The controls show (fullscreen ones hide themselves when idle).
    shown: bool,
    /// The page area (logical px).
    area: Frame,
    /// What the heading says ("Title - Channel - Site"), when it shows.
    heading: Option<axion_media::title::Heading>,
    /// The cover for sound without a picture, while it shows.
    cover: Option<SiteIcon>,
    /// The open menu.
    menu: Option<MenuKind>,
    /// The Playlist button: hidden (`None`; private tabs), add, or already saved.
    playlist_button: Option<bool>,
    /// The timeline or the volume is held.
    held: bool,
    last_pointer: Option<Vec2>,
    last_activity: Instant,
    scrubbed_at: Option<Instant>,
    volume_set_at: Option<Instant>,
    /// What the timeline and the volume show while they are moved (the page's reports lag).
    scrub: Option<f32>,
    volume: Option<f32>,
    /// The site player whose video was asked to cover the site's own fullscreen UI.
    takeover: Option<String>,
    /// The player whose captions were switched on by `media.caption_language` (once each).
    captioned: Option<String>,
}

impl Default for PlayerModel {
    fn default() -> Self {
        Self {
            mode: Mode::Hidden,
            target: None,
            shown: false,
            area: Frame::new(0.0, 0.0, 0.0, 0.0),
            heading: None,
            cover: None,
            menu: None,
            playlist_button: None,
            held: false,
            last_pointer: None,
            last_activity: Instant::now(),
            scrubbed_at: None,
            volume_set_at: None,
            scrub: None,
            volume: None,
            takeover: None,
            captioned: None,
        }
    }
}

impl PlayerModel {
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The video the controls are about right now.
    pub fn target(&self) -> Option<(ViewId, &Player)> {
        self.target.as_ref().map(|(view, player)| (*view, player))
    }

    /// The Playlist button: hidden (`None`; private tabs), add, or already saved.
    pub fn set_playlist_button(&mut self, state: Option<bool>) {
        self.playlist_button = state;
    }

    pub fn playlist_button(&self) -> Option<bool> {
        self.playlist_button
    }

    /// The controls are showing (fullscreen ones may have hidden themselves).
    pub fn is_shown(&self) -> bool {
        self.mode != Mode::Hidden && self.shown
    }

    /// The page area the player covers (logical px).
    pub fn area(&self) -> Frame {
        self.area
    }

    pub fn heading(&self) -> Option<&axion_media::title::Heading> {
        self.heading.as_ref()
    }

    pub fn cover(&self) -> Option<&SiteIcon> {
        self.cover.as_ref()
    }

    pub fn menu(&self) -> Option<MenuKind> {
        self.menu
    }

    /// What the timeline shows (0-1): where it was moved to while the page catches up, else
    /// the time.
    pub fn timeline(&self) -> f32 {
        let Some((_, player)) = &self.target else { return 0.0 };
        if player.live {
            // A live stream has no end to measure against: the timeline is always full.
            return 1.0;
        }
        let settling = self.held || self.scrubbed_at.is_some_and(|t| t.elapsed() < SCRUB_SETTLE);
        match self.scrub {
            Some(at) if settling => at,
            _ if player.duration > 0.0 => (player.time / player.duration).clamp(0.0, 1.0) as f32,
            _ => 0.0,
        }
    }

    /// What the volume slider shows (0-1).
    pub fn volume_shown(&self) -> f32 {
        let Some((_, player)) = &self.target else { return 0.0 };
        let settling = self.held || self.volume_set_at.is_some_and(|t| t.elapsed() < SCRUB_SETTLE);
        match self.volume {
            Some(v) if settling => v,
            _ if player.muted => 0.0,
            _ => player.volume as f32,
        }
    }

    /// The pointer moved: fullscreen controls that had hidden are there again at once, so a
    /// press right after the move hits them. Returns whether they came back.
    pub fn reveal(&mut self) -> bool {
        self.wake();
        let back = self.mode == Mode::Fullscreen && self.target.is_some() && !self.shown;
        if back {
            self.shown = true;
        }
        back
    }

    /// Something the user did that should bring the controls back (key press, click).
    pub fn wake(&mut self) {
        self.last_activity = Instant::now();
    }

    /// The timeline or the volume is pressed (or let go): the controls stay while it is held.
    pub fn set_held(&mut self, held: bool) {
        self.held = held;
        self.wake();
    }

    /// When the controls hide unless something happens before (`None`: they stay).
    pub fn hide_at(&self, config: &Config) -> Option<Instant> {
        let player = &self.target.as_ref()?.1;
        let stays = self.mode != Mode::Fullscreen || self.held || self.menu.is_some() || !player.is_playing();
        if stays || !self.shown {
            return None;
        }
        let after = Duration::from_secs_f32(config.media.hide_controls_after_seconds.max(0.0));
        Some(self.last_activity + after)
    }

    /// Recomputes which video the controls are for, where they go and whether they show.
    pub fn update(&mut self, config: &Config, cx: Context<'_>) {
        let now = Instant::now();
        if cx.pointer != self.last_pointer {
            self.last_pointer = cx.pointer;
            self.last_activity = now;
        }
        let (mode, player) = choose(config, &cx);
        self.mode = mode;
        let (Some(player), Some(view)) = (player, cx.view) else {
            self.target = None;
            self.menu = None;
            self.shown = false;
            self.cover = None;
            self.heading = None;
            self.held = false;
            return;
        };
        self.area = cx.page;
        self.cover = cx.cover.filter(|_| player.audio_only());
        let session = cx.media.and_then(|m| m.session.as_ref());
        let heading = axion_media::title::heading(session, cx.page_title, cx.page_url, &player.src);
        self.heading = (config.media.fullscreen_title && !heading.is_empty()).then_some(heading);
        let recently_active =
            now.duration_since(self.last_activity).as_secs_f32() < config.media.hide_controls_after_seconds;
        let visible = self.held || self.menu.is_some() || !player.is_playing() || recently_active;
        self.target = Some((view, player));
        if !visible {
            self.menu = None;
        }
        self.shown = visible;
    }

    /// The open menu closed (a choice, Esc or a click outside it).
    pub fn close_menu(&mut self) {
        self.menu = None;
        self.wake();
    }

    /// Opens the menu of `kind`, or closes it when it is the one open.
    fn toggle_menu(&mut self, kind: MenuKind, config: &Config) {
        if self.menu == Some(kind) {
            self.menu = None;
            return;
        }
        let Some((_, player)) = &self.target else { return };
        if !menu_rows(kind, player, config).is_empty() {
            self.menu = Some(kind);
        }
    }

    /// What a click on one of the controls does.
    pub fn click(&mut self, control: Control, config: &Config) -> Outcome {
        self.wake();
        match control {
            Control::Speed => {
                self.toggle_menu(MenuKind::Speed, config);
                return Outcome::Nothing;
            }
            // The fullscreen player lists the tracks; elsewhere (the page's context menu) the
            // button keeps cycling through them.
            Control::Captions if self.mode == Mode::Fullscreen => {
                self.toggle_menu(MenuKind::Captions, config);
                return Outcome::Nothing;
            }
            Control::Quality => {
                self.toggle_menu(MenuKind::Quality, config);
                return Outcome::Nothing;
            }
            Control::AudioTrack => {
                self.toggle_menu(MenuKind::Audio, config);
                return Outcome::Nothing;
            }
            Control::MenuChoice(i) => {
                let kind = self.menu.take();
                let action = match (kind, &self.target) {
                    (Some(kind), Some((_, player))) => {
                        menu_rows(kind, player, config).get(i).map(|r| r.action)
                    }
                    _ => None,
                };
                return match (action, &self.target) {
                    (Some(action), Some((view, player))) => {
                        Outcome::Command(*view, Command::new(&player.id, action))
                    }
                    _ => Outcome::Nothing,
                };
            }
            Control::PictureInPicture => {
                self.menu = None;
                return match &self.target {
                    Some((view, player)) => Outcome::PictureInPicture(*view, player.clone()),
                    None => Outcome::Nothing,
                };
            }
            Control::Playlist => {
                return match &self.target {
                    Some((view, player)) => Outcome::AddToPlaylist(*view, player.clone()),
                    None => Outcome::Nothing,
                };
            }
            Control::SpeedChoice(_) => self.menu = None,
            _ => {}
        }
        match self.command(control, config) {
            Some((view, command)) => Outcome::Command(view, command),
            None => Outcome::Nothing,
        }
    }

    /// The volume slider moved: the commands that set it (see [`volume_actions`]).
    pub fn volume_command(&mut self, value: f32) -> Option<(ViewId, Vec<Command>)> {
        let (view, player) = self.target.as_ref()?;
        let now = Instant::now();
        (self.volume_set_at, self.volume, self.last_activity) = (Some(now), Some(value), now);
        let commands = volume_actions(player, value).into_iter().map(|a| Command::new(&player.id, a));
        Some((*view, commands.collect()))
    }

    /// The bridge command for a click on one of the controls.
    fn command(&self, control: Control, config: &Config) -> Option<(ViewId, Command)> {
        let (view, player) = self.target.as_ref()?;
        let action = match control {
            Control::PlayPause => Action::Toggle,
            Control::SkipBack => Action::Skip(-f64::from(config.media.skip_seconds)),
            Control::SkipForward => Action::Skip(f64::from(config.media.skip_seconds)),
            Control::Mute => mute_action(player, config),
            Control::Speed => Action::Rate(next_rate(&config.media.playback_speeds, player.rate)),
            Control::Captions => Action::Caption(next_caption(player)),
            Control::Fullscreen => Action::Fullscreen(self.mode != Mode::Fullscreen),
            Control::SpeedChoice(i) => Action::Rate(f64::from(*config.media.playback_speeds.get(i)?)),
            Control::MenuChoice(_) | Control::Quality | Control::AudioTrack => return None,
            Control::PictureInPicture | Control::Playlist => return None,
        };
        Some((*view, Command::new(&player.id, action)))
    }

    /// A media key (only meaningful while fullscreen).
    pub fn key_command(&self, action: axion_config::Action, config: &Config) -> Option<(ViewId, Command)> {
        use axion_config::Action as K;
        let (view, player) = self.target.as_ref()?;
        let step = f64::from(config.media.volume_step);
        let speeds = &config.media.playback_speeds;
        let action = match action {
            K::MediaPlayPause => Action::Toggle,
            K::MediaSeekBack => Action::Skip(-f64::from(config.media.skip_seconds)),
            K::MediaSeekForward => Action::Skip(f64::from(config.media.skip_seconds)),
            K::MediaVolumeUp => Action::Volume((player.volume + step).min(1.0)),
            K::MediaVolumeDown => Action::Volume((player.volume - step).max(0.0)),
            K::MediaMute => mute_action(player, config),
            K::MediaFullscreen => Action::Fullscreen(self.mode != Mode::Fullscreen),
            K::MediaExitFullscreen if self.mode == Mode::Fullscreen => Action::Fullscreen(false),
            K::MediaCaptions => Action::Caption(next_caption(player)),
            K::MediaSlower => Action::Rate(step_rate(speeds, player.rate, false)),
            K::MediaFaster => Action::Rate(step_rate(speeds, player.rate, true)),
            _ => return None,
        };
        Some((*view, Command::new(&player.id, action)))
    }

    /// The video the fullscreen player's `P` key floats (the same as its Picture in Picture
    /// button), while Axion's player is up.
    pub fn pip_target(&self) -> Option<(ViewId, Player)> {
        if self.mode != Mode::Fullscreen {
            return None;
        }
        self.target.clone()
    }

    /// In a fullscreen made by a site's own player, the video once asks to cover that player's
    /// UI so only Axion's controls show.
    pub fn takeover_command(&mut self) -> Option<(ViewId, Command)> {
        if self.mode != Mode::Fullscreen {
            self.takeover = None;
            return None;
        }
        let (view, player) = self.target.as_ref()?;
        if player.native || player.trusted || self.takeover.as_deref() == Some(player.id.as_str()) {
            return None;
        }
        self.takeover = Some(player.id.clone());
        Some((*view, Command::new(&player.id, Action::Takeover(true))))
    }

    /// In fullscreen, a player whose captions are off gets the track named like
    /// `media.caption_language` switched on, once (choosing "Off" afterwards stays off).
    pub fn caption_command(&mut self, config: &Config) -> Option<(ViewId, Command)> {
        let wanted = config.media.caption_language.trim();
        if self.mode != Mode::Fullscreen || wanted.is_empty() {
            return None;
        }
        let (view, player) = self.target.as_ref()?;
        if self.captioned.as_deref() == Some(player.id.as_str()) || player.captions.is_empty() {
            return None;
        }
        self.captioned = Some(player.id.clone());
        if player.caption >= 0 {
            return None;
        }
        let index = caption_for(&player.captions, wanted)?;
        Some((*view, Command::new(&player.id, Action::Caption(index))))
    }

    /// The timeline moved: seek there.
    pub fn seek_command(&mut self, value: f32) -> Option<(ViewId, Command)> {
        let (view, player) = self.target.as_ref()?;
        if player.duration <= 0.0 || player.live {
            return None;
        }
        let now = Instant::now();
        (self.scrubbed_at, self.scrub, self.last_activity) = (Some(now), Some(value), now);
        Some((*view, Command::new(&player.id, Action::Seek(f64::from(value) * player.duration))))
    }
}

/// The fullscreen video Axion's player is for, if the page made one fullscreen.
fn choose(config: &Config, cx: &Context<'_>) -> (Mode, Option<Player>) {
    let Some(media) = cx.media else { return (Mode::Hidden, None) };
    if !cx.page_fullscreen || !config.media.fullscreen_player {
        return (Mode::Hidden, None);
    }
    // Deliberately the whole list: the page made this element fullscreen, so it is the user's
    // video whatever the preview heuristic says. One that plays comes first: a player with a
    // pre-roll runs the ad in an element of its own and then plays the content in another one
    // of the same fullscreen player, and the finished ad (which still covers the window) must
    // not keep the controls and the takeover.
    let player = media.players.iter().filter(|p| p.kind == Kind::Video && p.fullscreen && !p.trusted).max_by(
        |a, b| {
            // A skipped ad is hidden by its page but may play on (its sound goes with it): it
            // never beats an element that is still part of the page, whatever it plays.
            (!a.hidden)
                .cmp(&!b.hidden)
                .then(a.is_playing().cmp(&b.is_playing()))
                .then(a.area().total_cmp(&b.area()))
        },
    );
    match player {
        Some(p) => (Mode::Fullscreen, Some(p.clone())),
        None => (Mode::Hidden, None),
    }
}

/// Which of the side buttons' menus is open (also the rows of the tab media popover).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuKind {
    Speed,
    Captions,
    Quality,
    Audio,
}

impl MenuKind {
    /// The order the tab media popover lists them in.
    pub(crate) const ALL: [MenuKind; 4] =
        [MenuKind::Quality, MenuKind::Captions, MenuKind::Audio, MenuKind::Speed];

    /// The short name the popover rows use.
    pub(crate) fn short_title(self) -> &'static str {
        match self {
            MenuKind::Speed => tr("Speed"),
            other => other.title(),
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            MenuKind::Speed => tr("Playback Speed"),
            MenuKind::Captions => tr("Captions"),
            MenuKind::Quality => tr("Quality"),
            MenuKind::Audio => tr("Audio"),
        }
    }
}

/// One row of a menu: what it says, whether it is the current choice, and what choosing does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MenuRow {
    pub label: String,
    pub checked: bool,
    pub action: Action,
}

/// What the speaker button / mute key does: mute or unmute. A video whose volume is 0 would
/// stay silent after unmuting, so it gets `media.unmute_volume` back (the bridge unmutes
/// whenever the volume is set above 0).
pub fn mute_action(player: &Player, config: &Config) -> Action {
    if player.muted && player.volume <= 0.001 {
        Action::Volume(f64::from(config.media.unmute_volume.clamp(0.05, 1.0)))
    } else {
        Action::Mute(!player.muted)
    }
}

/// The speeds the speed menu lists: the ones the page's own player offers, else the
/// configured ones.
fn speed_choices(player: &Player, config: &Config) -> Vec<f64> {
    if player.rates.is_empty() {
        config.media.playback_speeds.iter().map(|&s| f64::from(s)).collect()
    } else {
        player.rates.clone()
    }
}

/// The rows of a menu for `player`, at most `media.menu_max_entries` (a long caption list is
/// cut, but the current choice stays in it).
pub(crate) fn menu_rows(kind: MenuKind, player: &Player, config: &Config) -> Vec<MenuRow> {
    let rows: Vec<MenuRow> = match kind {
        MenuKind::Speed => {
            let mut speeds = speed_choices(player, config);
            speeds.sort_by(|a, b| b.total_cmp(a));
            speeds
                .into_iter()
                .map(|s| MenuRow {
                    label: format_rate(s),
                    checked: (s - player.rate).abs() < 0.01,
                    action: Action::Rate(s),
                })
                .collect()
        }
        MenuKind::Captions => {
            let off = MenuRow {
                label: tr("Off").to_owned(),
                checked: player.caption < 0,
                action: Action::Caption(-1),
            };
            std::iter::once(off)
                .chain(player.captions.iter().map(|c| MenuRow {
                    label: c.label.clone(),
                    checked: c.index == player.caption,
                    action: Action::Caption(c.index),
                }))
                .collect()
        }
        MenuKind::Quality => player
            .qualities
            .iter()
            .enumerate()
            .map(|(i, q)| MenuRow {
                label: q.label.clone(),
                checked: i as i32 == player.quality,
                action: Action::Quality(i as i32),
            })
            .collect(),
        MenuKind::Audio => player
            .audio_tracks
            .iter()
            .enumerate()
            .map(|(i, t)| MenuRow {
                label: t.label.clone(),
                checked: i as i32 == player.audio_track,
                action: Action::AudioTrack(i as i32),
            })
            .collect(),
    };
    limit_rows(rows, config.media.menu_max_entries.clamp(2, MENU_SLOTS))
}

/// Whether the page's player offers the function of `kind`: the same rule that shows or hides
/// the fullscreen player's buttons (see `PlayerOverlay::show_state`).
pub(crate) fn offers(kind: MenuKind, player: &Player) -> bool {
    match kind {
        MenuKind::Quality => !player.qualities.is_empty(),
        MenuKind::Captions => !player.captions.is_empty(),
        MenuKind::Audio => !player.audio_tracks.is_empty(),
        // A live stream has no speed to change.
        MenuKind::Speed => !player.live,
    }
}

/// The menus `player` offers, in popover order.
pub(crate) fn offered_menus(player: &Player) -> Vec<MenuKind> {
    MenuKind::ALL.into_iter().filter(|&k| offers(k, player)).collect()
}

/// What the current choice of `kind` is called ("1080p", "English", "1.5×", "Off").
pub(crate) fn current_label(kind: MenuKind, player: &Player, config: &Config) -> String {
    let rows = menu_rows(kind, player, config);
    rows.into_iter().find(|r| r.checked).map(|r| r.label).unwrap_or_else(|| match kind {
        MenuKind::Speed => format_rate(player.rate),
        _ => String::new(),
    })
}

/// The first `max` rows, with the checked one swapped in for the last when it lies beyond.
fn limit_rows(mut rows: Vec<MenuRow>, max: usize) -> Vec<MenuRow> {
    if rows.len() <= max {
        return rows;
    }
    // A checked row beyond the limit replaces the last one kept.
    let beyond = rows.iter().position(|r| r.checked).filter(|&i| i >= max).map(|i| rows.swap_remove(i));
    rows.truncate(max);
    if let Some(row) = beyond {
        rows.pop();
        rows.push(row);
    }
    rows
}

/// What a volume slider at `value` (0–1) sends for `player`: the volume, and - as the slider
/// shows 0 while muted - taking it up from there also unmutes.
pub fn volume_actions(player: &Player, value: f32) -> Vec<Action> {
    let value = f64::from(value.clamp(0.0, 1.0));
    let mut actions = vec![Action::Volume(value)];
    if player.muted && value > 0.0 {
        actions.push(Action::Mute(false));
    }
    actions
}

/// 1 → "1×", 1.25 → "1.25×".
pub(crate) fn format_rate(rate: f64) -> String {
    let text = format!("{rate:.2}");
    format!("{}×", text.trim_end_matches('0').trim_end_matches('.'))
}

/// The speed after `rate` in the configured cycle.
fn next_rate(speeds: &[f32], rate: f64) -> f64 {
    let i = speeds.iter().position(|&s| (f64::from(s) - rate).abs() < 0.01);
    let next = i.map_or(0, |i| (i + 1) % speeds.len().max(1));
    speeds.get(next).map_or(1.0, |&s| f64::from(s))
}

/// The next faster (or slower) of the configured speeds.
fn step_rate(speeds: &[f32], rate: f64, faster: bool) -> f64 {
    let mut sorted: Vec<f64> = speeds.iter().map(|&s| f64::from(s)).collect();
    sorted.sort_by(f64::total_cmp);
    let pick = if faster {
        sorted.iter().find(|&&s| s > rate + 0.01)
    } else {
        sorted.iter().rev().find(|&&s| s < rate - 0.01)
    };
    pick.copied().unwrap_or(rate)
}

/// Off → first track → … → last → off.
/// The track whose name holds `wanted` (any case; "de" also finds "Deutsch", "German" and
/// "de-DE" through the language's names).
fn caption_for(captions: &[axion_media::Caption], wanted: &str) -> Option<i32> {
    let wanted = wanted.to_lowercase();
    let names: &[&str] = match wanted.as_str() {
        "de" | "deutsch" | "german" => &["deutsch", "german", "de"],
        "en" | "english" | "englisch" => &["english", "englisch", "en"],
        _ => &[],
    };
    let matches = |label: &str| {
        let label = label.to_lowercase();
        let words: Vec<&str> =
            label.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        label.contains(&wanted) && wanted.len() > 2
            || words.contains(&wanted.as_str())
            || names.iter().any(|n| if n.len() <= 2 { words.contains(n) } else { label.contains(n) })
    };
    captions.iter().find(|c| matches(&c.label)).map(|c| c.index)
}

fn next_caption(player: &Player) -> i32 {
    let pos = player.captions.iter().position(|c| c.index == player.caption);
    match pos {
        None => player.captions.first().map_or(-1, |c| c.index),
        Some(i) => player.captions.get(i + 1).map_or(-1, |c| c.index),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_are_found_by_language() {
        let tracks: Vec<axion_media::Caption> = ["English", "Deutsch (automatisch)", "Français"]
            .iter()
            .enumerate()
            .map(|(i, l)| axion_media::Caption { index: i as i32, label: (*l).to_owned() })
            .collect();
        assert_eq!(caption_for(&tracks, "de"), Some(1));
        assert_eq!(caption_for(&tracks, "German"), Some(1));
        assert_eq!(caption_for(&tracks, "english"), Some(0));
        assert_eq!(caption_for(&tracks, "Fran"), Some(2));
        assert_eq!(caption_for(&tracks, "es"), None);
    }
    use axion_media::Caption;

    #[test]
    fn the_volume_slider_sets_the_volume_and_unmutes() {
        let mut p = Player { volume: 0.5, ..Player::default() };
        assert_eq!(volume_actions(&p, 0.3), vec![Action::Volume(f64::from(0.3_f32))]);
        // Muted, the slider shows 0: taking it up unmutes as well; 0 itself stays muted.
        p.muted = true;
        assert_eq!(volume_actions(&p, 0.3), vec![Action::Volume(f64::from(0.3_f32)), Action::Mute(false)]);
        assert_eq!(volume_actions(&p, 0.0), vec![Action::Volume(0.0)]);
        // Out of range is clamped.
        assert_eq!(volume_actions(&Player::default(), 4.0), vec![Action::Volume(1.0)]);
    }

    #[test]
    fn rates() {
        let speeds = [1.0, 1.25, 1.5, 2.0, 0.5, 0.75];
        assert_eq!(next_rate(&speeds, 1.0), 1.25);
        assert_eq!(next_rate(&speeds, 0.75), 1.0);
        assert_eq!(next_rate(&speeds, 3.0), 1.0);
        assert_eq!(step_rate(&speeds, 1.0, true), 1.25);
        assert_eq!(step_rate(&speeds, 0.5, false), 0.5);
        assert_eq!(format_rate(1.0), "1×");
        assert_eq!(format_rate(1.25), "1.25×");
        assert_eq!(format_rate(1.5), "1.5×");
    }

    #[test]
    fn captions_cycle_through_off() {
        let mut p = Player {
            captions: vec![
                Caption { index: 2, label: "en".into() },
                Caption { index: 5, label: "de".into() },
            ],
            caption: -1,
            ..Default::default()
        };
        assert_eq!(next_caption(&p), 2);
        p.caption = 2;
        assert_eq!(next_caption(&p), 5);
        p.caption = 5;
        assert_eq!(next_caption(&p), -1);
    }

    fn fullscreen_media(playing: bool) -> PageMedia {
        let player = Player {
            id: "v".into(),
            kind: Kind::Video,
            fullscreen: true,
            paused: !playing,
            duration: 100.0,
            time: 25.0,
            vw: 1920.0,
            vh: 1080.0,
            w: 800.0,
            h: 450.0,
            ..Default::default()
        };
        PageMedia { players: vec![player], ..Default::default() }
    }

    fn context(media: &PageMedia, pointer: Option<Vec2>) -> Context<'_> {
        Context {
            view: Some(ViewId(1)),
            media: Some(media),
            page: Frame::new(0.0, 0.0, 1280.0, 720.0),
            pointer,
            page_fullscreen: true,
            cover: None,
            page_title: "A video",
            page_url: "https://example.com/watch",
        }
    }

    #[test]
    fn after_a_pre_roll_the_controls_and_the_takeover_follow_the_content() {
        let config = Config::default();
        let mut model = PlayerModel::default();
        // The ad plays in its own element over the content's (covering the window once taken
        // over, so it is the larger one).
        let mut media = fullscreen_media(true);
        media.players[0].id = "ad".into();
        (media.players[0].w, media.players[0].h) = (1280.0, 720.0);
        let content = Player { id: "content".into(), paused: true, time: 0.0, ..media.players[0].clone() };
        let content = Player { w: 800.0, h: 450.0, ..content };
        media.players.push(content);
        model.update(&config, context(&media, None));
        let (_, command) = model.takeover_command().expect("the ad is taken over");
        assert_eq!(command.player, "ad");
        // The ad ended and the content plays: it gets the controls and the takeover.
        media.players[0].ended = true;
        media.players[0].paused = true;
        media.players[1].paused = false;
        model.update(&config, context(&media, None));
        let (_, command) = model.takeover_command().expect("the content is taken over");
        assert_eq!(command.player, "content");
        assert_eq!(command.action, Action::Takeover(true));
        assert!(model.takeover_command().is_none(), "asked once");
    }

    #[test]
    fn a_skipped_ad_that_plays_on_hidden_does_not_keep_the_controls() {
        let config = Config::default();
        let mut model = PlayerModel::default();
        // The ad covers the window (taken over) and plays; the content waits behind it.
        let mut media = fullscreen_media(true);
        media.players[0].id = "ad".into();
        (media.players[0].w, media.players[0].h) = (1280.0, 720.0);
        let content =
            Player { id: "content".into(), paused: true, w: 800.0, h: 450.0, ..media.players[0].clone() };
        media.players.push(content);
        model.update(&config, context(&media, None));
        assert_eq!(model.takeover_command().expect("the ad is taken over").1.player, "ad");
        // "Skip ad": the page hides the ad's element but never pauses it; the content has not
        // started yet. The controls go to the content (still part of the page), not to the
        // hidden ad whose sound goes on.
        media.players[0].hidden = true;
        model.update(&config, context(&media, None));
        let (_, command) = model.takeover_command().expect("the cover moves to the content");
        assert_eq!(command.player, "content");
        // When it plays, it stays the one.
        media.players[1].paused = false;
        model.update(&config, context(&media, None));
        assert!(model.takeover_command().is_none());
    }

    #[test]
    fn idle_controls_hide_while_playing_and_come_back_on_a_move() {
        let mut config = Config::default();
        config.media.hide_controls_after_seconds = 0.0;
        let mut model = PlayerModel::default();
        let media = fullscreen_media(true);
        model.update(&config, context(&media, None));
        assert_eq!(model.mode(), Mode::Fullscreen);
        assert!(!model.is_shown(), "idle at once with no delay");
        assert_eq!(model.hide_at(&config), None, "hidden: no timer");
        assert!(model.reveal(), "a move brings them back");
        assert!(model.is_shown());
        // Paused, they stay.
        let paused = fullscreen_media(false);
        model.update(&config, context(&paused, None));
        assert!(model.is_shown());
        assert_eq!(model.hide_at(&config), None);
        // Not fullscreen: nothing.
        let mut cx = context(&media, None);
        cx.page_fullscreen = false;
        model.update(&config, cx);
        assert_eq!((model.mode(), model.is_shown()), (Mode::Hidden, false));
    }

    #[test]
    fn menus_open_close_and_choose() {
        let config = Config::default();
        let mut model = PlayerModel::default();
        let media = fullscreen_media(false);
        model.update(&config, context(&media, None));
        assert!(matches!(model.click(Control::Speed, &config), Outcome::Nothing));
        assert_eq!(model.menu(), Some(MenuKind::Speed));
        // Rows are fastest first: row 0 is the fastest configured speed.
        let fastest = config.media.playback_speeds.iter().copied().fold(0.0, f32::max);
        match model.click(Control::MenuChoice(0), &config) {
            Outcome::Command(_, c) => assert_eq!(c.action, Action::Rate(f64::from(fastest))),
            _ => panic!("a command"),
        }
        assert_eq!(model.menu(), None);
        // The timeline shows a seek at once, before the page reports it.
        assert!(model.seek_command(0.5).is_some());
        assert!((model.timeline() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn unmuting_a_silent_video_restores_a_volume() {
        let config = Config::default();
        let mut p = Player { volume: 0.4, muted: false, ..Default::default() };
        assert_eq!(mute_action(&p, &config), Action::Mute(true));
        p.muted = true;
        assert_eq!(mute_action(&p, &config), Action::Mute(false));
        // Muted at volume 0 (the slider was dragged down): unmuting alone would stay silent.
        p.volume = 0.0;
        assert_eq!(mute_action(&p, &config), Action::Volume(f64::from(config.media.unmute_volume)));
    }

    fn captions(n: i32) -> Vec<Caption> {
        (0..n).map(|i| Caption { index: i, label: format!("lang{i}") }).collect()
    }

    #[test]
    fn menus_list_only_what_the_player_offers() {
        use axion_media::Choice;
        let config = Config::default();
        let p = Player {
            captions: captions(2),
            caption: 1,
            qualities: vec![Choice { label: "Auto".into() }, Choice { label: "1080p".into() }],
            quality: 1,
            audio_tracks: vec![Choice { label: "English".into() }, Choice { label: "Deutsch".into() }],
            audio_track: 0,
            rate: 1.0,
            ..Default::default()
        };
        // Captions: Off first, then the tracks; the showing one is checked.
        let rows = menu_rows(MenuKind::Captions, &p, &config);
        assert_eq!(rows.len(), 3);
        assert!(!rows[0].checked && rows[0].action == Action::Caption(-1));
        assert!(rows[2].checked && rows[2].action == Action::Caption(1));
        let quality = menu_rows(MenuKind::Quality, &p, &config);
        assert!(quality[1].checked && quality[1].action == Action::Quality(1));
        let audio = menu_rows(MenuKind::Audio, &p, &config);
        assert!(audio[0].checked && audio[1].action == Action::AudioTrack(1));
        // Nothing offered, nothing listed.
        assert!(menu_rows(MenuKind::Quality, &Player::default(), &config).is_empty());
        assert!(menu_rows(MenuKind::Audio, &Player::default(), &config).is_empty());
    }

    #[test]
    fn the_speed_menu_prefers_the_pages_own_rates() {
        let config = Config::default();
        let plain = Player { rate: 1.0, ..Default::default() };
        assert_eq!(menu_rows(MenuKind::Speed, &plain, &config).len(), config.media.playback_speeds.len());
        let site = Player { rate: 1.5, rates: vec![0.5, 1.0, 1.5, 2.0], ..Default::default() };
        let rows = menu_rows(MenuKind::Speed, &site, &config);
        assert_eq!(rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["2×", "1.5×", "1×", "0.5×"]);
        assert_eq!(rows.iter().filter(|r| r.checked).count(), 1);
    }

    #[test]
    fn long_menus_are_cut_but_keep_the_current_choice() {
        let mut config = Config::default();
        config.media.menu_max_entries = 5;
        let p = Player { captions: captions(40), caption: 30, ..Default::default() };
        let rows = menu_rows(MenuKind::Captions, &p, &config);
        assert_eq!(rows.len(), 5);
        assert!(rows.last().is_some_and(|r| r.checked && r.action == Action::Caption(30)));
        let p = Player { captions: captions(40), caption: -1, ..Default::default() };
        let rows = menu_rows(MenuKind::Captions, &p, &config);
        assert_eq!((rows.len(), rows[0].checked), (5, true));
    }
}

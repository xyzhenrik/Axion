//! Axion's own media controls, laid out like Safari's player on iPadOS 26 (see
//! docs/reference/safari-ipados26.md): dark glass circles for close / fullscreen and
//! Picture-in-Picture at the top left, a volume capsule at the top right, skip back, play/pause
//! and skip forward in the middle, the progress capsule along the bottom and a speed button
//! (with its menu) above it. Driven through the media bridge.
//!
//! They only take over in fullscreen: inline, pages keep their own controls. When a video goes
//! fullscreen (the page's button, double-click, F), Axion's player covers it — a site's own
//! player UI is hidden around the video ("takeover"). Trusted sites (`media.trusted_player_sites`:
//! YouTube, Twitch…) keep their player also in fullscreen. The controls hide after a moment
//! without pointer movement.

use std::time::{Duration, Instant};

use crate::captions::CaptionBox;
use crate::favicons::SiteIcon;
use crate::spinner::Spinner;
use axion_compositor::{Icon, Rect as Frame};
use axion_config::{Color, Config};
use axion_engine::ViewId;
use axion_i18n::tr;
use axion_media::{Action, Command, Kind, PageMedia, Player, format_time};
use axion_physics::{Animated, Spring};
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Align, Background, CAPSULE, GlassLevel, Paint, TextStyle, Ui, Widget};
use glam::Vec2;

const ACTION_BASE: u32 = 9500;
const SPEED_CHOICE_BASE: u32 = ACTION_BASE + 50;
/// The entries of the open menu (captions, quality, audio, speed): `MENU_SLOTS` ids.
const MENU_CHOICE_BASE: u32 = ACTION_BASE + 100;
const MENU_SLOTS: u32 = 48;
/// Icon size relative to its button.
const ICON_RATIO: f32 = 0.5;
/// After scrubbing, page reports still carry the old time for a moment; ignore them.
const SCRUB_SETTLE: Duration = Duration::from_millis(600);
/// The progress bar's grab area is never shorter than this (logical px).
pub const MIN_HIT_HEIGHT: f32 = 24.0;
const SETTLED: f32 = 0.01;
const MENU_WIDTH: f32 = 224.0;
/// Space inside the heading pill, left and right of its text (logical px).
const HEADING_PAD: f32 = 16.0;
/// A heading pill narrower than this is not worth showing.
const HEADING_MIN_WIDTH: f32 = 120.0;
const MENU_ROW: f32 = 34.0;
/// Space between neighbouring glass circles: wide enough that they don't flow into each other.
const CIRCLE_GAP: f32 = 16.0;

/// Sizes (logical px), measured on Safari's fullscreen player.
#[derive(Clone, Copy)]
struct Metrics {
    margin: f32,
    corner: f32,
    volume: Vec2,
    skip: f32,
    play: f32,
    centre_gap: f32,
    bar_height: f32,
    small: f32,
}

const FULLSCREEN: Metrics = Metrics {
    margin: 18.0,
    corner: 38.0,
    volume: Vec2::new(184.0, 38.0),
    skip: 56.0,
    play: 82.0,
    centre_gap: 46.0,
    bar_height: 40.0,
    small: 32.0,
};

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

const CONTROLS: [Control; 11] = [
    Control::PlayPause,
    Control::SkipBack,
    Control::SkipForward,
    Control::Mute,
    Control::Speed,
    Control::Captions,
    Control::Fullscreen,
    Control::PictureInPicture,
    Control::Playlist,
    Control::Quality,
    Control::AudioTrack,
];

impl Control {
    fn id(self) -> ActionId {
        match self {
            Control::SpeedChoice(i) => ActionId(SPEED_CHOICE_BASE + i as u32),
            Control::MenuChoice(i) => ActionId(MENU_CHOICE_BASE + i as u32),
            simple => ActionId(ACTION_BASE + CONTROLS.iter().position(|&c| c == simple).unwrap_or(0) as u32),
        }
    }

    pub fn from_id(id: ActionId) -> Option<Self> {
        if let Some(i) = id.0.checked_sub(MENU_CHOICE_BASE).filter(|&i| i < MENU_SLOTS) {
            return Some(Control::MenuChoice(i as usize));
        }
        if let Some(i) = id.0.checked_sub(SPEED_CHOICE_BASE).filter(|&i| i < 32) {
            return Some(Control::SpeedChoice(i as usize));
        }
        CONTROLS.get(id.0.checked_sub(ACTION_BASE)? as usize).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Hidden,
    Fullscreen,
}

/// What the overlay needs to know each frame.
pub struct Context<'a> {
    pub view: Option<ViewId>,
    pub media: Option<&'a PageMedia>,
    /// The page area in logical pixels.
    pub page: Frame,
    pub pointer: Option<Vec2>,
    /// The page made something fullscreen.
    pub page_fullscreen: bool,
    /// The cover to show when the video is only sound (see [`Player::audio_only`]).
    pub cover: Option<crate::favicons::SiteIcon>,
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

pub struct PlayerOverlay {
    /// Black ground and the cover picture under the controls, for sound without a picture.
    cover: NodeId,
    cover_image: NodeId,
    /// The video's captions, drawn by us over the picture (under the controls).
    caption_box: CaptionBox,
    root: NodeId,
    top_left: NodeId,
    first_icon: NodeId,
    playlist_button: NodeId,
    playlist_icon: NodeId,
    volume_capsule: NodeId,
    volume: NodeId,
    mute_icon: NodeId,
    /// The heading at the top centre: a row the width of the gap between the buttons, holding
    /// the glass pill with "Title - Channel - Site".
    heading_row: NodeId,
    heading_pill: NodeId,
    heading_title: NodeId,
    heading_channel: NodeId,
    heading_site: NodeId,
    /// What the heading labels show now (to set them only when it changes).
    heading_key: Option<axion_media::title::Heading>,
    centre: NodeId,
    skip_back: NodeId,
    play: NodeId,
    play_icon: NodeId,
    /// Turns in the play button's place while the video loads or buffers.
    spinner: Spinner,
    skip_forward: NodeId,
    side_buttons: NodeId,
    captions: NodeId,
    quality_button: NodeId,
    audio_button: NodeId,
    speed_button: NodeId,
    /// The menu above the side buttons, and what it lists now (`None`: closed).
    menu: NodeId,
    menu_kind: Option<MenuKind>,
    menu_rows: Vec<MenuRow>,
    bar: NodeId,
    time: NodeId,
    scrubber: NodeId,
    remaining: NodeId,
    opacity: Animated<f32>,
    mode: Mode,
    /// The nodes have been laid out (once, on first use).
    laid_out: bool,
    /// The view and player the controls are about.
    target: Option<(ViewId, Player)>,
    last_pointer: Option<Vec2>,
    last_activity: Instant,
    scrubbed_at: Option<Instant>,
    volume_set_at: Option<Instant>,
    /// The site player whose video was asked to cover the site's own fullscreen UI.
    takeover: Option<String>,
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

fn row(gap: f32) -> Style {
    Style {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        gap: Size { width: length(gap), height: length(0.0) },
        ..Default::default()
    }
}

/// The glass thickness whose tint the player's controls take: they lie over any picture, so they
/// carry a denser tint than a plain button (never a fill behind them).
/// Corner radius of the cover picture.
pub const COVER_RADIUS: f32 = 18.0;

pub const CONTROL_DENSITY: GlassLevel = GlassLevel::Regular;

fn square(side: f32) -> Size<Dimension> {
    Size { width: length(side), height: length(side) }
}

fn absolute(
    left: LengthPercentageAuto,
    top: LengthPercentageAuto,
    right: LengthPercentageAuto,
    bottom: LengthPercentageAuto,
) -> Style {
    Style { position: Position::Absolute, inset: Rect { left, right, top, bottom }, ..Default::default() }
}

/// A dark glass circle with an icon (and, for the skip buttons, the seconds inside it). Pure
/// glass at any size: no highlight fill under the pointer, and pressed it becomes a lens of
/// its own that swells and follows the pointer, like the other glass buttons.
fn circle(
    ui: &mut Ui,
    parent: NodeId,
    control: Control,
    icon: Icon,
    side: f32,
    text: Option<&str>,
) -> (NodeId, NodeId) {
    let node = ui.add(
        parent,
        Widget::container()
            .with_action(control.id())
            .with_radius(CAPSULE)
            .with_background(Background::Glass(GlassLevel::Thick))
            .with_glass_density(CONTROL_DENSITY)
            .pressed_whole()
            .without_hover_fill(),
        Style { size: square(side), flex_shrink: 0.0, justify_content: JustifyContent::CENTER, ..row(0.0) },
    );
    let glyph_side = side * ICON_RATIO;
    let glyph = ui.add(
        node,
        Widget::icon(icon, glyph_side).with_paint(Paint::Label).with_transport_weight(),
        Style::default(),
    );
    if let Some(text) = text {
        // Drawn over the icon: same width, pulled back over it with a negative margin.
        let label = ui.add_label(
            node,
            text,
            TextStyle::Caption,
            Style {
                size: Size { width: length(glyph_side), height: length(glyph_side) },
                margin: Rect {
                    left: length(-glyph_side),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
        );
        ui.set_label_align(label, Align::Center);
    }
    (node, glyph)
}

fn time_label(ui: &mut Ui, parent: NodeId, text: &str) -> NodeId {
    let label =
        ui.add_label(parent, text, TextStyle::Caption, Style { flex_shrink: 0.0, ..Default::default() });
    if let Some(w) = ui.widget_mut(label) {
        w.set_paint(Paint::Secondary);
    }
    label
}

impl PlayerOverlay {
    pub fn build(ui: &mut Ui) -> Self {
        // Under the controls (and not faded with them): a cover for sound without a picture.
        let cover = ui.add(
            ui.root(),
            Widget::container().with_background(Background::Fill(Paint::Fixed(Color::rgb(0x000000)), 1.0)),
            Style {
                position: Position::Absolute,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        let cover_image = ui.add(cover, Widget::image().with_radius(COVER_RADIUS), Style::default());
        ui.set_visible(cover, false);
        let caption_box = CaptionBox::build(ui, ui.root());
        let root = ui.add(
            ui.root(),
            Widget::container(),
            Style { position: Position::Absolute, ..Default::default() },
        );
        ui.set_plane_dark(root, true);

        // Top left: close / fullscreen and Picture-in-Picture.
        let top_left = ui.add(root, Widget::container(), Style { ..row(CIRCLE_GAP) });
        let (_, first_icon) =
            circle(ui, top_left, Control::Fullscreen, Icon::Fullscreen, FULLSCREEN.corner, None);
        circle(ui, top_left, Control::PictureInPicture, Icon::PictureInPicture, FULLSCREEN.corner, None);
        let (playlist_button, playlist_icon) =
            circle(ui, top_left, Control::Playlist, Icon::PlaylistAdd, FULLSCREEN.corner, None);
        ui.set_visible(playlist_button, false);

        // Top right: volume.
        let volume_capsule = ui.add(
            root,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thick))
                .with_button_tint()
                .with_glass_density(CONTROL_DENSITY)
                .with_radius(CAPSULE),
            Style {
                padding: Rect {
                    left: length(14.0),
                    right: length(4.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..row(6.0)
            },
        );
        let volume = ui.add(
            volume_capsule,
            Widget::line_slider(1.0),
            Style {
                flex_grow: 1.0,
                min_size: Size { width: length(40.0), height: auto() },
                ..Default::default()
            },
        );
        let mute = ui.add(
            volume_capsule,
            Widget::container().with_action(Control::Mute.id()).with_radius(CAPSULE),
            Style {
                size: square(30.0),
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                ..row(0.0)
            },
        );
        let mute_icon =
            ui.add(mute, Widget::icon(Icon::Volume, 18.0).with_paint(Paint::Label), Style::default());

        // Top centre: what plays, "Title - Channel - Site", in a glass pill. The row spans the
        // gap between the buttons; the pill is as wide as its text and shrinks into the row,
        // the title giving way first (an ellipsis), then the channel; the site keeps its width.
        let heading_row =
            ui.add(root, Widget::container(), Style { justify_content: JustifyContent::CENTER, ..row(0.0) });
        let heading_pill = ui.add(
            heading_row,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thick))
                .with_button_tint()
                .with_glass_density(CONTROL_DENSITY)
                .with_radius(CAPSULE),
            Style {
                padding: Rect {
                    left: length(HEADING_PAD),
                    right: length(HEADING_PAD),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                flex_shrink: 1.0,
                min_size: Size { width: length(0.0), height: auto() },
                ..row(0.0)
            },
        );
        let heading_part = |ui: &mut Ui, shrink: f32, can_shrink: bool| {
            ui.add_label(
                heading_pill,
                "",
                TextStyle::Callout,
                Style {
                    flex_shrink: shrink,
                    min_size: Size { width: if can_shrink { length(0.0) } else { auto() }, height: auto() },
                    ..Default::default()
                },
            )
        };
        let heading_title = heading_part(ui, 1000.0, true);
        let heading_channel = heading_part(ui, 1.0, true);
        let heading_site = heading_part(ui, 0.0, false);
        ui.set_visible(heading_row, false);

        // Centre: skip back, play/pause, skip forward. The row covers the video but takes no
        // clicks itself (no background, no action).
        let centre = ui.add(
            root,
            Widget::container(),
            Style {
                size: Size { width: percent(1.0), height: percent(1.0) },
                justify_content: JustifyContent::CENTER,
                ..row(FULLSCREEN.centre_gap)
            },
        );
        let (skip_back, _) =
            circle(ui, centre, Control::SkipBack, Icon::SkipBack, FULLSCREEN.skip, Some("10"));
        let (play, play_icon) = circle(ui, centre, Control::PlayPause, Icon::Pause, FULLSCREEN.play, None);
        let spinner = Spinner::build(ui, centre, FULLSCREEN.play);
        let (skip_forward, _) =
            circle(ui, centre, Control::SkipForward, Icon::SkipForward, FULLSCREEN.skip, Some("10"));

        // Above the bar at the right: captions and speed.
        let side_buttons = ui.add(root, Widget::container(), Style { ..row(CIRCLE_GAP) });
        // Each shows only when the page's player offers it (see `show_state`).
        let (audio_button, _) =
            circle(ui, side_buttons, Control::AudioTrack, Icon::Media, FULLSCREEN.small, None);
        let (quality_button, _) =
            circle(ui, side_buttons, Control::Quality, Icon::Settings, FULLSCREEN.small, None);
        let (captions, _) =
            circle(ui, side_buttons, Control::Captions, Icon::Captions, FULLSCREEN.small, None);
        let (speed_button, _) = circle(ui, side_buttons, Control::Speed, Icon::Gauge, FULLSCREEN.small, None);
        ui.set_visible(audio_button, false);
        ui.set_visible(quality_button, false);
        let menu = ui.add(
            root,
            Widget::container().with_background(Background::Glass(GlassLevel::Thick)).with_radius(18.0),
            Style {
                size: Size { width: length(MENU_WIDTH), height: auto() },
                flex_direction: FlexDirection::Column,
                padding: Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(8.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
        );
        ui.set_visible(menu, false);

        // Bottom: elapsed, progress, remaining in one capsule.
        let bar = ui.add(
            root,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thick))
                .with_button_tint()
                .with_glass_density(CONTROL_DENSITY)
                .with_radius(CAPSULE),
            Style {
                padding: Rect {
                    left: length(16.0),
                    right: length(16.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..row(10.0)
            },
        );
        let time = time_label(ui, bar, "0:00");
        let scrubber = ui.add(
            bar,
            Widget::line_slider(0.0),
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size { width: length(40.0), height: auto() },
                ..Default::default()
            },
        );
        let remaining = time_label(ui, bar, "-0:00");
        ui.set_visible(root, false);
        Self {
            cover,
            cover_image,
            caption_box,
            root,
            top_left,
            first_icon,
            playlist_button,
            playlist_icon,
            volume_capsule,
            volume,
            mute_icon,
            heading_row,
            heading_pill,
            heading_title,
            heading_channel,
            heading_site,
            heading_key: None,
            centre,
            skip_back,
            play,
            play_icon,
            spinner,
            skip_forward,
            side_buttons,
            captions,
            quality_button,
            audio_button,
            speed_button,
            menu,
            menu_kind: None,
            menu_rows: Vec::new(),
            bar,
            time,
            scrubber,
            remaining,
            opacity: Animated::new(0.0, Spring::SNAPPY),
            mode: Mode::Hidden,
            laid_out: false,
            target: None,
            last_pointer: None,
            last_activity: Instant::now(),
            scrubbed_at: None,
            volume_set_at: None,
            takeover: None,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The video the controls are about right now.
    pub fn target(&self) -> Option<(ViewId, &Player)> {
        self.target.as_ref().map(|(view, player)| (*view, player))
    }

    /// The Playlist button: hidden (`None`; private tabs), add, or already saved.
    pub fn set_playlist_button(&self, ui: &mut Ui, state: Option<bool>) {
        ui.set_visible(self.playlist_button, state.is_some());
        if let Some(added) = state {
            ui.set_icon(self.playlist_icon, if added { Icon::Check } else { Icon::PlaylistAdd });
        }
    }

    /// The scrubber node, whose value changes seek.
    pub fn scrubber(&self) -> NodeId {
        self.scrubber
    }

    /// The volume slider node.
    pub fn volume(&self) -> NodeId {
        self.volume
    }

    /// The controls are showing (fullscreen ones may have hidden themselves).
    pub fn is_shown(&self) -> bool {
        self.mode != Mode::Hidden && self.opacity.target > 0.5
    }

    /// The pointer moved: fullscreen controls that had faded out are there again at once (not
    /// only with the next frame), so a press right after the move hits them.
    pub fn reveal(&mut self, ui: &mut Ui) {
        if self.mode == Mode::Fullscreen && self.target.is_some() && !ui.is_visible(self.root) {
            self.wake();
            ui.set_visible(self.root, true);
            ui.layout();
        }
    }

    /// Something the user did that should bring the controls back (key press, click).
    pub fn wake(&mut self) {
        self.last_activity = Instant::now();
    }

    /// Recomputes which video the controls are for, where they go and whether they show.
    pub fn update(&mut self, ui: &mut Ui, config: &Config, cx: &Context<'_>, dt: f32) {
        let now = Instant::now();
        if cx.pointer != self.last_pointer {
            self.last_pointer = cx.pointer;
            self.last_activity = now;
        }
        let (mode, player, rect) = self.choose(config, cx);
        self.mode = mode;
        let (Some(player), Some(view), Some(rect)) = (player, cx.view, rect) else {
            ui.set_visible(self.cover, false);
            self.caption_box.hide(ui);
            self.target = None;
            self.close_menu(ui);
            self.fade(ui, false, dt);
            return;
        };
        if !self.laid_out {
            self.laid_out = true;
            self.apply_layout(ui, config);
        }
        self.place(ui, rect);
        self.show_cover(ui, config, rect, &player, cx.cover.as_ref());
        self.show_state(ui, &player);
        self.show_heading(ui, config, &player, cx, rect);
        // While it loads the ring takes the play button's place (and its room).
        let loading = player.loading && !player.paused;
        let ring = self.spinner.update(ui, config, loading, dt);
        ui.set_visible(self.play, !ring);
        let recently_active =
            now.duration_since(self.last_activity).as_secs_f32() < config.media.hide_controls_after_seconds;
        let held = ui.dragging().is_some_and(|n| n == self.scrubber || n == self.volume);
        let visible = held || self.menu_kind.is_some() || !player.is_playing() || recently_active;
        self.target = Some((view, player));
        if !visible {
            self.close_menu(ui);
        }
        self.fade(ui, visible, dt);
        self.show_captions(ui, config, rect);
    }

    /// The video's caption cue, over the bottom of the picture, above the controls while they show.
    fn show_captions(&mut self, ui: &mut Ui, config: &Config, rect: Frame) {
        let Some((_, player)) = &self.target else { return };
        let mut style = ui.style(self.caption_box.layer());
        style.inset =
            Rect { left: length(rect.origin.x), top: length(rect.origin.y), right: auto(), bottom: auto() };
        style.size = Size { width: length(rect.size.x), height: length(rect.size.y) };
        ui.set_style(self.caption_box.layer(), style);
        let m = FULLSCREEN;
        let lift = m.margin + m.bar_height + m.small + 2.0 * CIRCLE_GAP;
        let bottom = config.media.caption_bottom_margin + lift * self.opacity.value.clamp(0.0, 1.0);
        let width = rect.size.x * config.media.caption_max_width.clamp(0.2, 1.0);
        let cue = player.cue.clone();
        self.caption_box.show(ui, config, &cue, config.media.caption_font_size, width, bottom);
    }

    /// The fullscreen video Axion's player is for, if the page made one fullscreen.
    fn choose(&self, config: &Config, cx: &Context<'_>) -> (Mode, Option<Player>, Option<Frame>) {
        let Some(media) = cx.media else { return (Mode::Hidden, None, None) };
        if !cx.page_fullscreen || !config.media.fullscreen_player {
            return (Mode::Hidden, None, None);
        }
        // Deliberately the whole list: the page made this element fullscreen, so it is the
        // user's video whatever the preview heuristic says.
        let player = media
            .players
            .iter()
            .filter(|p| p.kind == Kind::Video && p.fullscreen && !p.trusted)
            .max_by(|a, b| a.area().total_cmp(&b.area()));
        match player {
            Some(p) => (Mode::Fullscreen, Some(p.clone()), Some(cx.page)),
            None => (Mode::Hidden, None, None),
        }
    }

    fn apply_layout(&self, ui: &mut Ui, config: &Config) {
        let m = FULLSCREEN;
        let set = |ui: &mut Ui, node: NodeId, f: &dyn Fn(&mut Style)| {
            let mut style = ui.style(node);
            f(&mut style);
            ui.set_style(node, style);
        };
        set(ui, self.top_left, &|st| {
            *st = Style { ..absolute(length(m.margin), length(m.margin), auto(), auto()) };
            st.flex_direction = FlexDirection::Row;
            st.align_items = AlignItems::CENTER;
            st.gap = Size { width: length(CIRCLE_GAP), height: length(0.0) };
        });
        for node in ui.children(self.top_left) {
            set(ui, node, &|st| st.size = square(m.corner));
        }
        set(ui, self.volume_capsule, &|st| {
            st.position = Position::Absolute;
            st.inset = Rect { left: auto(), top: length(m.margin), right: length(m.margin), bottom: auto() };
            st.size = Size { width: length(m.volume.x), height: length(m.volume.y) };
        });
        // The heading's row: between the left buttons and the volume pill, centred in the window
        // (the same room on both sides, the wider of the two).
        let left_buttons = 3.0 * m.corner + 2.0 * CIRCLE_GAP;
        let reserve = m.margin + left_buttons.max(m.volume.x) + CIRCLE_GAP;
        set(ui, self.heading_row, &|st| {
            st.position = Position::Absolute;
            st.inset =
                Rect { left: length(reserve), top: length(m.margin), right: length(reserve), bottom: auto() };
            st.size = Size { width: auto(), height: length(m.corner) };
        });
        set(ui, self.heading_pill, &|st| st.size.height = length(m.corner));
        set(ui, self.centre, &|st| {
            st.position = Position::Absolute;
            st.inset = Rect { left: length(0.0), top: length(0.0), right: auto(), bottom: auto() };
            st.gap = Size { width: length(m.centre_gap), height: length(0.0) };
        });
        for node in [self.skip_back, self.skip_forward] {
            set(ui, node, &|st| st.size = square(m.skip));
        }
        set(ui, self.play, &|st| st.size = square(m.play));
        set(ui, self.bar, &|st| {
            st.position = Position::Absolute;
            st.inset = Rect {
                left: length(m.margin),
                top: auto(),
                right: length(m.margin),
                bottom: length(m.margin),
            };
            st.size = Size { width: auto(), height: length(m.bar_height) };
        });
        set(ui, self.side_buttons, &|st| {
            st.position = Position::Absolute;
            st.inset = Rect {
                left: auto(),
                top: auto(),
                right: length(m.margin),
                bottom: length(m.margin + m.bar_height + CIRCLE_GAP),
            };
        });
        for node in ui.children(self.side_buttons) {
            set(ui, node, &|st| st.size = square(m.small));
        }
        set(ui, self.menu, &|st| {
            st.position = Position::Absolute;
            st.inset = Rect {
                left: auto(),
                top: auto(),
                right: length(m.margin),
                bottom: length(m.margin + m.bar_height + m.small + 2.0 * CIRCLE_GAP),
            };
        });
        // The progress bar: a thick track, and a tall area that grabs the pointer.
        let media = &config.media;
        if let Some(w) = ui.widget_mut(self.scrubber) {
            w.track = Some(media.progress_thickness.max(1.0));
        }
        set(ui, self.scrubber, &|st| {
            st.min_size.height = length(media.progress_hit_height.max(MIN_HIT_HEIGHT));
        });
        ui.set_icon(self.first_icon, Icon::Close);
    }

    /// The cover (the item's artwork) in the middle of the black area while the video is only
    /// sound; nothing for a real picture.
    fn show_cover(&self, ui: &mut Ui, config: &Config, rect: Frame, player: &Player, art: Option<&SiteIcon>) {
        let shown = player.audio_only() && art.is_some();
        ui.set_visible(self.cover, shown);
        let Some(art) = art.filter(|_| shown) else { return };
        let mut style = ui.style(self.cover);
        style.inset =
            Rect { left: length(rect.origin.x), top: length(rect.origin.y), right: auto(), bottom: auto() };
        style.size = Size { width: length(rect.size.x), height: length(rect.size.y) };
        if style != ui.style(self.cover) {
            ui.set_style(self.cover, style);
        }
        let side = rect.size.min_element() * config.media.cover_size.clamp(0.1, 1.0);
        let mut image = ui.style(self.cover_image);
        image.size = square(side);
        if image != ui.style(self.cover_image) {
            ui.set_style(self.cover_image, image);
        }
        ui.set_image_crop(self.cover_image, Some(crate::now_playing::square_crop(art.1)));
        ui.set_image(self.cover_image, Some(art.clone()));
    }

    fn place(&self, ui: &mut Ui, rect: Frame) {
        let mut style = ui.style(self.root);
        style.inset =
            Rect { left: length(rect.origin.x), top: length(rect.origin.y), right: auto(), bottom: auto() };
        style.size = Size { width: length(rect.size.x), height: length(rect.size.y) };
        if style != ui.style(self.root) {
            ui.set_style(self.root, style);
        }
    }

    /// "Title - Channel - Site" at the top centre (`media.fullscreen_title`), when there is a
    /// title and room for it between the buttons.
    fn show_heading(&mut self, ui: &mut Ui, config: &Config, player: &Player, cx: &Context<'_>, rect: Frame) {
        let session = cx.media.and_then(|m| m.session.as_ref());
        let heading = axion_media::title::heading(session, cx.page_title, cx.page_url, &player.src);
        let m = FULLSCREEN;
        let room =
            rect.size.x - 2.0 * (m.margin + (3.0 * m.corner + 2.0 * CIRCLE_GAP).max(m.volume.x) + CIRCLE_GAP);
        let shown = config.media.fullscreen_title && !heading.is_empty() && room >= HEADING_MIN_WIDTH;
        ui.set_visible(self.heading_row, shown);
        if !shown || self.heading_key.as_ref() == Some(&heading) {
            return;
        }
        ui.set_text(self.heading_title, &heading.title);
        let channel =
            if heading.channel.is_empty() { String::new() } else { format!(" - {}", heading.channel) };
        ui.set_text(self.heading_channel, &channel);
        ui.set_visible(self.heading_channel, !channel.is_empty());
        let site = if heading.site.is_empty() { String::new() } else { format!(" - {}", heading.site) };
        ui.set_text(self.heading_site, &site);
        ui.set_visible(self.heading_site, !site.is_empty());
        self.heading_key = Some(heading);
    }

    fn show_state(&mut self, ui: &mut Ui, player: &Player) {
        ui.set_icon(self.play_icon, if player.is_playing() { Icon::Pause } else { Icon::Play });
        let silent = player.muted || player.volume == 0.0;
        ui.set_icon(self.mute_icon, if silent { Icon::Muted } else { Icon::Volume });
        ui.set_text(self.time, &format_time(player.time));
        let remaining = if player.live {
            tr("Live").to_owned()
        } else {
            format!("−{}", format_time(player.duration - player.time))
        };
        ui.set_text(self.remaining, &remaining);
        ui.set_visible(self.captions, offers(MenuKind::Captions, player));
        ui.set_visible(self.quality_button, offers(MenuKind::Quality, player));
        ui.set_visible(self.audio_button, offers(MenuKind::Audio, player));
        ui.set_visible(self.speed_button, offers(MenuKind::Speed, player));
        let scrubbing = ui.dragging() == Some(self.scrubber)
            || self.scrubbed_at.is_some_and(|t| t.elapsed() < SCRUB_SETTLE);
        if player.live {
            // A live stream has no end to measure against: the timeline is always full.
            ui.set_value(self.scrubber, 1.0);
        } else if !scrubbing && player.duration > 0.0 {
            ui.set_value(self.scrubber, (player.time / player.duration) as f32);
        }
        let adjusting = ui.dragging() == Some(self.volume)
            || self.volume_set_at.is_some_and(|t| t.elapsed() < SCRUB_SETTLE);
        if !adjusting {
            ui.set_value(self.volume, if player.muted { 0.0 } else { player.volume as f32 });
        }
    }

    fn fade(&mut self, ui: &mut Ui, visible: bool, dt: f32) {
        self.opacity.target = if visible { 1.0 } else { 0.0 };
        self.opacity.step(dt);
        let shown = self.opacity.value > SETTLED || visible;
        ui.set_visible(self.root, shown);
        ui.set_opacity(self.root, self.opacity.value.clamp(0.0, 1.0));
    }

    fn close_menu(&mut self, ui: &mut Ui) {
        if self.menu_kind.take().is_some() {
            self.menu_rows.clear();
            ui.set_visible(self.menu, false);
        }
    }

    /// Opens the menu of `kind` (its title, then the rows, the current one checked), or closes
    /// it when it is the one already open.
    fn toggle_menu(&mut self, ui: &mut Ui, kind: MenuKind, config: &Config) {
        if self.menu_kind == Some(kind) {
            self.close_menu(ui);
            return;
        }
        let Some((_, player)) = &self.target else { return };
        let rows = menu_rows(kind, player, config);
        if rows.is_empty() {
            return;
        }
        ui.clear_children(self.menu);
        let header = ui.add_label(
            self.menu,
            kind.title(),
            TextStyle::Footnote,
            Style {
                margin: Rect {
                    left: length(12.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(4.0),
                },
                ..Default::default()
            },
        );
        if let Some(w) = ui.widget_mut(header) {
            w.set_paint(Paint::Secondary);
        }
        for (i, entry) in rows.iter().enumerate() {
            let row_node = ui.add(
                self.menu,
                Widget::container().with_action(Control::MenuChoice(i).id()).with_radius(10.0),
                Style {
                    size: Size { width: auto(), height: length(MENU_ROW) },
                    padding: Rect {
                        left: length(8.0),
                        right: length(12.0),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    ..row(6.0)
                },
            );
            let slot = ui.add(
                row_node,
                Widget::container(),
                Style { size: square(16.0), flex_shrink: 0.0, ..Default::default() },
            );
            if entry.checked {
                ui.add(slot, Widget::icon(Icon::Check, 16.0).with_paint(Paint::Label), Style::default());
            }
            ui.add_label(
                row_node,
                &entry.label,
                TextStyle::Body,
                Style {
                    flex_shrink: 1.0,
                    min_size: Size { width: length(0.0), height: auto() },
                    ..Default::default()
                },
            );
        }
        self.menu_rows = rows;
        ui.set_visible(self.menu, true);
        self.menu_kind = Some(kind);
    }

    /// What a click on one of the controls does.
    pub fn click(&mut self, ui: &mut Ui, control: Control, config: &Config) -> Outcome {
        self.wake();
        match control {
            Control::Speed => {
                self.toggle_menu(ui, MenuKind::Speed, config);
                return Outcome::Nothing;
            }
            // The fullscreen player lists the tracks; elsewhere (the page's context menu) the
            // button keeps cycling through them.
            Control::Captions if self.mode == Mode::Fullscreen => {
                self.toggle_menu(ui, MenuKind::Captions, config);
                return Outcome::Nothing;
            }
            Control::Quality => {
                self.toggle_menu(ui, MenuKind::Quality, config);
                return Outcome::Nothing;
            }
            Control::AudioTrack => {
                self.toggle_menu(ui, MenuKind::Audio, config);
                return Outcome::Nothing;
            }
            Control::MenuChoice(i) => {
                let action = self.menu_rows.get(i).map(|r| r.action);
                self.close_menu(ui);
                return match (action, &self.target) {
                    (Some(action), Some((view, player))) => {
                        Outcome::Command(*view, Command::new(&player.id, action))
                    }
                    _ => Outcome::Nothing,
                };
            }
            Control::PictureInPicture => {
                self.close_menu(ui);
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
            Control::SpeedChoice(_) => self.close_menu(ui),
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
        self.volume_set_at = Some(Instant::now());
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
            K::MediaCaptions => Action::Caption(next_caption(player)),
            K::MediaSlower => Action::Rate(step_rate(speeds, player.rate, false)),
            K::MediaFaster => Action::Rate(step_rate(speeds, player.rate, true)),
            _ => return None,
        };
        Some((*view, Command::new(&player.id, action)))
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

    /// The scrubber moved: seek there.
    pub fn seek_command(&mut self, value: f32) -> Option<(ViewId, Command)> {
        let (view, player) = self.target.as_ref()?;
        if player.duration <= 0.0 {
            return None;
        }
        self.scrubbed_at = Some(Instant::now());
        Some((*view, Command::new(&player.id, Action::Seek(f64::from(value) * player.duration))))
    }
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
    limit_rows(rows, config.media.menu_max_entries.clamp(2, MENU_SLOTS as usize))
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

/// What a volume slider at `value` (0–1) sends for `player`: the volume, and — as the slider
/// shows 0 while muted — taking it up from there also unmutes.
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

    #[test]
    fn control_ids_round_trip() {
        let more = [
            Control::SpeedChoice(0),
            Control::SpeedChoice(5),
            Control::MenuChoice(0),
            Control::MenuChoice(47),
        ];
        for c in CONTROLS.into_iter().chain(more) {
            assert_eq!(Control::from_id(c.id()), Some(c));
        }
        assert_eq!(Control::from_id(ActionId(MENU_CHOICE_BASE + MENU_SLOTS)), None);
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

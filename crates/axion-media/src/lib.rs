//! The media bridge: a script injected into every frame that finds the page's `<video>` and
//! `<audio>` elements (also in shadow DOM, iframes and never-attached `new Audio()`), reports
//! their state, and plays, seeks or fullscreens them on command. This crate holds the script
//! and both directions of its protocol; the browser draws the controls.
//!
//! Axion's player only takes over videos in fullscreen; inline, pages keep their own controls,
//! and trusted sites (YouTube, Twitch…) keep their player also in fullscreen.
//!
//! Page → browser: a console message `"\u{1}axion:" + JSON` ([`Message`]) from the top frame.
//! Browser → page: JavaScript from [`Command::script`], run in the top frame.

use serde::{Deserialize, Serialize};

pub mod release;
mod source;
pub mod title;
pub use source::{
    Capture, MediaSource, Sniffed, StreamKind, WHY_BLOB, WHY_DASH, capture, capture_dash, classify_response,
    origin_of, replayable_headers,
};

/// Console messages starting with this come from the bridge.
pub const MARKER: &str = "\u{1}axion:";

const SOURCE: &str = include_str!("bridge.js");

/// How the bridge treats the page's players.
#[derive(Clone, Debug, PartialEq)]
pub struct BridgeOptions {
    /// Axion's player takes over videos in fullscreen (the built-in controls of a fullscreen
    /// `<video>` are hidden).
    pub own_fullscreen: bool,
    /// Sites (and their subdomains) whose players are kept as they are, also in fullscreen.
    pub trusted_sites: Vec<String>,
    /// Sites (and their subdomains) whose media elements are calls or chats, not media: the
    /// bridge reports nothing for them.
    pub ignored_sites: Vec<String>,
    /// How long a paused element that left the document is still reported (seconds).
    pub keep_seconds: f32,
    /// Tell hover previews and tiles from real playback (`Player::preview`).
    pub detect_previews: bool,
    /// Part (0–1) of the viewport width below which a controls-less looping/autoplaying video
    /// counts as a preview; 0 turns the size rule off.
    pub preview_max_width: f32,
    /// The page's own `requestPictureInPicture()` opens Axion's PiP window (`media.page_pip`).
    pub page_pip: bool,
    /// A site's Document Picture-in-Picture window is shown as a window of Axion's
    /// (`media.document_pip`). Off: the page does not see the API (`documentPictureInPicture`),
    /// so its player keeps its own controls instead of a placeholder for a window that never
    /// opens.
    pub document_pip: bool,
}

/// The bridge script. `secret` keeps the frames' postMessage traffic apart from the page's.
pub fn bridge_script(secret: &str, options: &BridgeOptions) -> String {
    let secret: String = secret.chars().filter(char::is_ascii_alphanumeric).collect();
    let trusted: Vec<String> = options.trusted_sites.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
    let trusted = serde_json::to_string(&trusted).unwrap_or_else(|_| "[]".into());
    let ignored: Vec<String> = options.ignored_sites.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
    let ignored = serde_json::to_string(&ignored).unwrap_or_else(|_| "[]".into());
    SOURCE
        .replace("__AXION_IGNORED__", &ignored)
        .replace("__AXION_DETECT_PREVIEWS__", if options.detect_previews { "true" } else { "false" })
        .replace("__AXION_PREVIEW_MAX_WIDTH__", &format!("{}", options.preview_max_width.clamp(0.0, 1.0)))
        .replace("__AXION_DOC_PIP__", if options.document_pip { "true" } else { "false" })
        .replace("__AXION_PAGE_PIP__", if options.page_pip { "true" } else { "false" })
        .replace("__AXION_KEEP__", &format!("{}", (options.keep_seconds.max(0.0) * 1000.0).round()))
        .replace("__AXION_SECRET__", &secret)
        .replace("__AXION_TRUSTED__", &trusted)
        .replace("__AXION_OWN_FULLSCREEN__", if options.own_fullscreen { "true" } else { "false" })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Video,
    Audio,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    /// Index into the element's text tracks.
    pub index: i32,
    pub label: String,
}

/// One entry of a choice the player offers: a quality level, an audio track.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// Display name ("1080p", "Auto", "English").
    pub label: String,
}

/// One media element, as the page last reported it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    pub id: String,
    pub kind: Kind,
    /// Position and size in CSS pixels of the top frame's viewport.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The video's own size in pixels (0 while unknown, and for audio).
    pub vw: f32,
    pub vh: f32,
    /// The element's CSS `object-fit` ("contain" for a video unless the page changes it).
    pub fit: String,
    /// The element is not part of the page's layout (`display:none` itself or in an ancestor,
    /// a hidden subtree): an ad's element that was skipped and hidden while it plays on.
    pub hidden: bool,
    pub paused: bool,
    pub ended: bool,
    /// Seconds.
    pub time: f64,
    /// Seconds; 0 while unknown.
    pub duration: f64,
    pub live: bool,
    /// Waiting for data: loading, or buffering (not enough decoded to keep playing).
    pub loading: bool,
    /// The element's `readyState` (0 nothing, 1 metadata, 2 current frame, 3 enough to play on,
    /// 4 enough to play through); `None` while the page's bridge did not say.
    pub ready: Option<u8>,
    /// A muted hover preview or autoplaying tile the page says nothing about: never the player
    /// the Now Playing card or the desktop controls are about.
    pub preview: bool,
    pub volume: f64,
    pub muted: bool,
    pub rate: f64,
    /// End of the buffered range around the current time (seconds).
    pub buffered: f64,
    pub captions: Vec<Caption>,
    /// The showing caption track, -1 for none.
    pub caption: i32,
    /// The text of the caption cue(s) showing now (lines joined by `\n`, markup stripped): from
    /// the enabled text track, else from the site's own caption overlay. Empty for none.
    pub cue: String,
    /// Quality levels the page's player offers (YouTube, hls.js...); empty when it offers none.
    /// The index is what [`Action::Quality`] takes.
    pub qualities: Vec<Choice>,
    /// The chosen entry of `qualities`.
    pub quality: i32,
    /// Audio tracks (languages, commentary) the player offers; empty for a single one.
    pub audio_tracks: Vec<Choice>,
    /// The playing entry of `audio_tracks`.
    pub audio_track: i32,
    /// Playback speeds the page's own player offers (empty: any speed works).
    pub rates: Vec<f64>,
    /// It has the browser's built-in controls (`<video controls>`).
    pub native: bool,
    /// It plays on a trusted site, whose player stays as it is (also in fullscreen).
    pub trusted: bool,
    /// It is (inside) the page's fullscreen element.
    pub fullscreen: bool,
    /// The address the element currently plays (`currentSrc`): a plain file, or `blob:` for
    /// streams the page assembles itself.
    pub src: String,
    /// The `poster` picture of a `<video>`.
    pub poster: String,
    /// The address of the frame the element lives in (an iframe's own, for embedded hosters).
    pub frame: String,
}

impl Player {
    /// Real playback: not a hover preview or an autoplaying tile. The one predicate every
    /// consumer of the player list uses (Now Playing, desktop controls, the Playlist's Add
    /// button, "a media tab is never frozen", the page menu); see [`PageMedia::real_players`].
    pub fn is_real(&self) -> bool {
        !self.preview
    }

    pub fn is_playing(&self) -> bool {
        !self.paused && !self.ended
    }

    /// Sound without a picture: it has played, yet no video frame size is known (music, a
    /// podcast, a "video" that is only its audio track). Axion's players show a cover then.
    pub fn audio_only(&self) -> bool {
        self.vw <= 0.0 && self.time > 1.0
    }

    /// Playing and audible.
    pub fn is_audible(&self) -> bool {
        self.is_playing() && !self.muted && self.volume > 0.0
    }

    /// Width / height of the picture: the video's own, else its element's.
    pub fn aspect(&self) -> f32 {
        if self.vw > 0.0 && self.vh > 0.0 {
            self.vw / self.vh
        } else if self.w > 0.0 && self.h > 0.0 {
            self.w / self.h
        } else {
            16.0 / 9.0
        }
    }

    /// Where the picture is drawn inside the element (CSS px, like `x`/`y`/`w`/`h`): the
    /// element is often bigger than the video, which then sits letterboxed in it (`contain`,
    /// the default). `cover`/`fill`, or an unknown video size, use the whole element. Assumes
    /// the default, centred `object-position`.
    pub fn picture_rect(&self) -> (f32, f32, f32, f32) {
        let whole = (self.x, self.y, self.w, self.h);
        let contained = matches!(self.fit.as_str(), "" | "contain" | "scale-down" | "none");
        if !contained || self.vw <= 0.0 || self.vh <= 0.0 || self.w <= 0.0 || self.h <= 0.0 {
            return whole;
        }
        let aspect = self.vw / self.vh;
        let (mut w, mut h) =
            if self.w / self.h > aspect { (self.h * aspect, self.h) } else { (self.w, self.w / aspect) };
        // `scale-down` and `none` never scale the video up.
        if self.fit != "contain" && !self.fit.is_empty() && w > self.vw {
            (w, h) = (self.vw, self.vh);
        }
        (self.x + (self.w - w) / 2.0, self.y + (self.h - h) / 2.0, w, h)
    }

    /// How much of the element is inside a viewport of `viewport` CSS px (its whole area while
    /// the viewport is unknown): a feed's spare elements wait off-screen above and below.
    pub fn visible_area(&self, viewport: [f32; 2]) -> f32 {
        if viewport[0] <= 0.0 || viewport[1] <= 0.0 {
            return self.area();
        }
        let w = (self.x + self.w).min(viewport[0]) - self.x.max(0.0);
        let h = (self.y + self.h).min(viewport[1]) - self.y.max(0.0);
        w.max(0.0) * h.max(0.0)
    }

    /// A video that plays, is part of the layout, has a picture and is in `viewport`.
    pub fn is_visible_video(&self, viewport: [f32; 2]) -> bool {
        self.kind == Kind::Video
            && self.is_playing()
            && !self.hidden
            && self.vw > 0.0
            && self.visible_area(viewport) >= 4.0
    }

    pub fn area(&self) -> f32 {
        self.w.max(0.0) * self.h.max(0.0)
    }
}

/// What the page says about what is playing (`navigator.mediaSession.metadata`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork: String,
    /// The page handles `previoustrack` / `nexttrack` (`mediaSession.setActionHandler`).
    pub prev: bool,
    pub next: bool,
    /// The page's own position state (`mediaSession.setPositionState`): the track's length and
    /// position in seconds, the playback rate, and when (Unix seconds) the page said so.
    /// `pos_duration` is 0 when the page gave none (or a live stream's endless one).
    pub pos_duration: f64,
    pub pos_time: f64,
    pub pos_rate: f64,
    pub pos_at: f64,
}

/// Where a track is: what the Now Playing card and the desktop controls show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackTime {
    /// Seconds.
    pub time: f64,
    /// Seconds; 0 while unknown.
    pub duration: f64,
    /// Playback rate, for moving `time` on between reports.
    pub rate: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageMedia {
    pub players: Vec<Player>,
    /// The top frame's viewport in CSS pixels (0 while unknown): what is on screen.
    pub viewport: [f32; 2],
    /// CSS pixel → physical pixel (includes page zoom).
    pub dpr: f32,
    pub session: Option<SessionInfo>,
    /// The page's preview picture (`og:image`), reported while it has players.
    pub image: String,
    /// When the browser got this report (set by the app, never sent by the page).
    #[serde(skip)]
    pub received: Option<std::time::Instant>,
}

/// The host of a web address, lower case, without `www.` and a port ("" when it has none).
pub fn url_host(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else { return String::new() };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = authority
        .rsplit_once(':')
        .filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()))
        .map_or(authority, |(h, _)| h);
    let host = host.to_ascii_lowercase();
    host.strip_prefix("www.").unwrap_or(&host).to_owned()
}

/// `host` is `site` (a name like "music.youtube.com", any case, `www.` ignored) or one of its
/// subdomains.
pub fn host_matches(host: &str, site: &str) -> bool {
    let site = site.trim().to_ascii_lowercase();
    let site = site.strip_prefix("www.").unwrap_or(&site);
    !site.is_empty() && (host == site || host.strip_suffix(site).is_some_and(|rest| rest.ends_with('.')))
}

impl PageMedia {
    /// The player the browser's controls are about: the playing one with the biggest area,
    /// else the biggest video, else any audio.
    pub fn primary(&self) -> Option<&Player> {
        // What is on screen and part of the page's layout comes first (a feed keeps spare,
        // preloaded or hidden elements next to the one that plays), then what is heard, then
        // the biggest visible part. The first of equals wins: a stable pick between reports.
        let rank = |p: &Player| {
            let visible = p.visible_area(self.viewport);
            (!p.hidden && visible >= 1.0, p.is_audible(), visible)
        };
        let better = |a: (bool, bool, f32), b: (bool, bool, f32)| {
            (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2))
        };
        let biggest = |filter: &dyn Fn(&Player) -> bool| {
            self.real_players().filter(|p| filter(p)).fold(None::<&Player>, |best, p| match best {
                Some(b) if better(rank(p), rank(b)).is_le() => Some(b),
                _ => Some(p),
            })
        };
        biggest(&|p| p.is_playing())
            .or_else(|| biggest(&|p| p.kind == Kind::Video && p.area() > 0.0))
            .or_else(|| self.real_players().next())
    }

    /// The track's length and position for `player`, `since` seconds after this report: the
    /// element's own, unless the page's position state (`setPositionState`) says the track is
    /// much longer (an MSE/EME element holds a chunk, not the track) or the element knows no
    /// length. The page's position moves on from when it was said, with its rate, while the
    /// player plays. `now` is the Unix time in seconds.
    pub fn track_time(&self, player: &Player, since: f64, now: f64) -> TrackTime {
        let rate = if player.rate > 0.0 { player.rate } else { 1.0 };
        let own = TrackTime {
            time: player.time + if player.is_playing() { rate * since } else { 0.0 },
            duration: player.duration,
            rate,
        };
        let Some(s) = self.session.as_ref().filter(|s| s.pos_duration > 0.0 && s.pos_duration.is_finite())
        else {
            return own;
        };
        let element_is_a_chunk =
            player.duration <= 0.0 || !player.duration.is_finite() || player.duration < 0.5 * s.pos_duration;
        if player.live || !element_is_a_chunk {
            return own;
        }
        let page_rate = if s.pos_rate > 0.0 { s.pos_rate } else { 1.0 };
        let age = if s.pos_at > 0.0 { (now - s.pos_at).max(0.0) } else { since };
        let time = s.pos_time + if player.is_playing() { page_rate * age } else { 0.0 };
        TrackTime { time: time.clamp(0.0, s.pos_duration), duration: s.pos_duration, rate: page_rate }
    }

    /// The players that are real playback (no hover previews or autoplaying tiles). Every
    /// consumer of the list goes through this, never through `players` directly.
    pub fn real_players(&self) -> impl Iterator<Item = &Player> + Clone {
        self.players.iter().filter(|p| p.is_real())
    }

    /// The state of a view Axion plays a video in itself (the Playlist's): nothing there is a
    /// hover preview, whatever its muted state says. Muting its video must never make the
    /// view lose its player.
    pub fn in_own_view(mut self) -> Self {
        for player in &mut self.players {
            player.preview = false;
        }
        self
    }

    pub fn get(&self, id: &str) -> Option<&Player> {
        self.players.iter().find(|p| p.id == id)
    }

    /// The video that takes over from `id` when a player that follows one video (the Picture in
    /// Picture window) must not stay on it: the page swapped its video for another. That is so
    /// when `id` is gone, hidden by the page (a skipped ad whose element plays on, sound
    /// included) or finished, and another real video of the page plays and is part of its layout
    /// (the biggest, one with a picture first). A video the user paused, or one that still
    /// plays, is never replaced.
    pub fn successor_of(&self, id: &str) -> Option<&Player> {
        if let Some(current) = self.get(id)
            && !current.hidden
            && !current.ended
            && current.kind == Kind::Video
            && current.vw > 0.0
        {
            // A feed scrolled on: the element is out of the viewport and another playing video
            // is in it, so the window follows to that one.
            let scrolled_away = self.viewport[0] > 0.0
                && current.visible_area(self.viewport) < 1.0
                && self.real_players().any(|p| p.id != id && p.is_visible_video(self.viewport));
            // Playing, or paused by the user: stays. A video without a picture yet (the next
            // one still loading) is not a reason to wait: see below.
            if !scrolled_away
                && (current.is_playing()
                    || !self.real_players().any(|p| p.id != id && p.is_playing() && !p.hidden))
            {
                return None;
            }
        }
        self.real_players()
            .filter(|p| p.id != id && p.kind == Kind::Video && p.is_playing() && !p.hidden)
            .max_by(|a, b| {
                let visible = |p: &Player| p.visible_area(self.viewport) >= 1.0;
                visible(a)
                    .cmp(&visible(b))
                    .then((a.vw > 0.0).cmp(&(b.vw > 0.0)))
                    .then(a.visible_area(self.viewport).total_cmp(&b.visible_area(self.viewport)))
            })
    }

    /// Whether `player` plays music rather than a video: the Now Playing card is for music
    /// only (unless `media.now_playing_video` says otherwise). Music is:
    /// - an `<audio>` element (or `new Audio()`);
    /// - anything on a site of `music_sites` (YouTube Music, Spotify, SoundCloud...: some of them
    ///   play in a `<video>` element that does have a picture, the album's or the clip's);
    /// - media the page describes with an album (`navigator.mediaSession.metadata.album`; videos
    ///   do not have one);
    /// - a `<video>` element without a visible picture: hidden by the page, shown at no size,
    ///   or one that plays on yet has no video frame size (an audio-only stream, a podcast).
    ///
    /// Everything else (a YouTube video, Twitch, a news clip) is a video. `page_url` is the tab's
    /// address; the frame the element lives in counts as well (an embedded player).
    pub fn is_music(&self, player: &Player, page_url: &str, music_sites: &[String]) -> bool {
        if player.kind == Kind::Audio {
            return true;
        }
        let on_music_site = [page_url, player.frame.as_str()]
            .into_iter()
            .map(url_host)
            .any(|host| !host.is_empty() && music_sites.iter().any(|site| host_matches(&host, site)));
        if on_music_site || self.session.as_ref().is_some_and(|s| !s.album.trim().is_empty()) {
            return true;
        }
        // A visible, playing video with a picture is a video: a spare element next to it (a
        // feed's preloaded one, hidden or sized to nothing) never makes the page music.
        let visible_picture = self.real_players().any(|p| p.is_visible_video(self.viewport));
        !visible_picture
            && (player.hidden
                || player.w < 2.0
                || player.h < 2.0
                || player.audio_only()
                || (player.vw <= 0.0 && !player.loading && player.is_playing()))
    }

    /// Something real plays aloud (a hover preview does not count: it never keeps a tab awake).
    pub fn is_audible(&self) -> bool {
        self.real_players().any(Player::is_audible)
    }

    /// Something real plays (previews do not count).
    pub fn is_playing(&self) -> bool {
        self.real_players().any(Player::is_playing)
    }
}

/// Something the page tells the browser.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    State(PageMedia),
    /// The user double-clicked a video whose controls are ours.
    DoubleClick {
        id: String,
    },
    /// A player's loading state, asked for by [`Action::Probe`] (a debugging aid): its frame,
    /// source, ready/network state, error, and the frame's codec support, as JSON.
    Probe(String),
    /// The dedicated media view could not play its source (`code`: where it failed,
    /// `message`: what the media element or hls.js said).
    Failure {
        code: String,
        message: String,
    },
    /// The page asked for Picture in Picture for a video (`on`), or left it (`!on`) with its
    /// own `requestPictureInPicture()` / `exitPictureInPicture()`.
    PictureInPicture {
        id: String,
        on: bool,
    },
    /// A buffer the page appended to a `MediaSource` while recording (see
    /// [`Command::record`]).
    Record(RecordChunk),
}

/// One buffer of a recorded `MediaSource` stream (`SourceBuffer.appendBuffer`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordChunk {
    /// The frame the `MediaSource` lives in.
    pub frame: String,
    /// Which `SourceBuffer` of the frame (a video and an audio one, usually).
    pub buffer: u32,
    /// What the page said the buffer holds (`video/mp4; codecs="avc1.64001f"`).
    pub mime: String,
    /// The buffer's initialisation segment (its first append, resent when recording starts
    /// later) rather than a media segment.
    pub init: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("not a media bridge message")]
    NotBridge,
    #[error("malformed media bridge message: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Wire {
    State(PageMedia),
    Event {
        event: WireEvent,
    },
    Probe(serde_json::Map<String, serde_json::Value>),
    Failure {
        #[serde(default)]
        code: String,
        #[serde(default)]
        message: String,
    },
    Rec {
        #[serde(default)]
        f: String,
        #[serde(default)]
        sb: u32,
        #[serde(default)]
        mime: String,
        #[serde(default)]
        k: String,
        #[serde(default)]
        d: String,
    },
}

#[derive(Deserialize)]
struct WireEvent {
    e: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    on: bool,
}

/// Parses a console message; [`ParseError::NotBridge`] for the page's own messages.
pub fn parse(console_message: &str) -> Result<Option<Message>, ParseError> {
    let json = console_message.strip_prefix(MARKER).ok_or(ParseError::NotBridge)?;
    Ok(match serde_json::from_str::<Wire>(json)? {
        Wire::State(state) => Some(Message::State(state)),
        Wire::Event { event } if event.e == "dblclick" => Some(Message::DoubleClick { id: event.id }),
        Wire::Event { event } if event.e == "pip" => {
            Some(Message::PictureInPicture { id: event.id, on: event.on })
        }
        Wire::Event { .. } => None,
        Wire::Probe(fields) => Some(Message::Probe(serde_json::Value::Object(fields).to_string())),
        Wire::Failure { code, message } => Some(Message::Failure { code, message }),
        Wire::Rec { f, sb, mime, k, d } => {
            use base64::Engine as _;
            let data =
                base64::engine::general_purpose::STANDARD.decode(d.as_bytes()).ok().filter(|b| !b.is_empty());
            data.map(|data| {
                Message::Record(RecordChunk { frame: f, buffer: sb, mime, init: k == "init", data })
            })
        }
    })
}

/// The pieces of the dedicated media view (`axion://media/`): a blank page with one `<video>`
/// that plays a captured [`MediaSource`] - natively for files, with the bundled hls.js
/// (Apache-2.0, see `media_view/hls.LICENSE`) for HLS - and reports through the bridge.
pub mod media_view {
    /// The page.
    pub const HTML: &str = include_str!("media_view/index.html");
    pub const CSS: &str = include_str!("media_view/media.css");
    /// Starts the source named by the page's `?s=` token (fetched from `/api/source`).
    pub const JS: &str = include_str!("media_view/media.js");
    /// hls.js 1.5.17 (pinned), minified.
    pub const HLS_JS: &str = include_str!("media_view/hls.min.js");
    /// What the page's CSP allows beyond the usual: media, streams and requests from the
    /// network (never scripts from there), the bridge's styles, and hls.js's blob worker.
    pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
        img-src 'self' data: blob:; media-src http: https: blob:; connect-src 'self' http: https:; \
        worker-src blob:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";
    /// The scheme host the page is served under (`axion://media/`).
    pub const HOST: &str = "media";
}

/// Something the browser tells a player to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Play,
    Pause,
    Toggle,
    /// To this second.
    Seek(f64),
    /// By this many seconds.
    Skip(f64),
    Volume(f64),
    Mute(bool),
    Rate(f64),
    /// Show this caption track (-1: none).
    Caption(i32),
    /// Play this entry of [`Player::qualities`].
    Quality(i32),
    /// Play this entry of [`Player::audio_tracks`].
    AudioTrack(i32),
    /// Real fullscreen; needs to run with a user gesture.
    Fullscreen(bool),
    /// Let the video cover the page (used inside a page-made fullscreen).
    Takeover(bool),
    /// The page's `previoustrack` / `nexttrack` handler.
    PreviousTrack,
    NextTrack,
    /// Log the element's loading state from its own frame (debugging).
    Probe,
    /// Start or stop recording what the page appends to its `MediaSource` buffers (all
    /// frames). The last resort for a stream the page assembles itself and that has no
    /// address to download.
    Record(bool),
    /// Stop: pause and go back to the start (a live stream just pauses).
    Stop,
    /// Pause every playing media element of the page, in all its frames, and check after a
    /// moment that it stuck (sites re-create their elements, or start them again).
    PauseAll,
    /// The video is (or no longer is) in Axion's Picture in Picture window: the page's
    /// `pictureInPictureElement` and `enter`/`leavepictureinpicture` follow.
    PipState(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub player: String,
    pub action: Action,
}

impl Command {
    pub fn new(player: &str, action: Action) -> Self {
        Self { player: player.to_owned(), action }
    }

    /// Pause everything that plays in the page (see [`Action::PauseAll`]).
    pub fn pause_all() -> Self {
        Self::new("*", Action::PauseAll)
    }

    /// Start (or stop) recording the page's `MediaSource` buffers, in all its frames.
    pub fn record(on: bool) -> Self {
        Self::new("*", Action::Record(on))
    }

    /// Set the volume of every media element of the page, in all its frames (the tab's volume
    /// slider in the address field).
    pub fn page_volume(volume: f64) -> Self {
        Self::new("*", Action::Volume(volume))
    }

    /// Whether the script must run as if the user had clicked: fullscreen and playback with
    /// sound are refused otherwise. Commands come from the user's clicks and keys, so this
    /// only passes their gesture on.
    pub fn needs_gesture(&self) -> bool {
        !matches!(
            self.action,
            Action::Takeover(_)
                | Action::Pause
                | Action::PauseAll
                | Action::Stop
                | Action::Probe
                | Action::PipState(_)
                | Action::Record(_)
        )
    }

    /// JavaScript for the top frame.
    pub fn script(&self) -> String {
        let (name, value) = match self.action {
            Action::Play => ("play", serde_json::Value::Null),
            Action::Pause => ("pause", serde_json::Value::Null),
            Action::Toggle => ("toggle", serde_json::Value::Null),
            Action::Seek(t) => ("seek", t.into()),
            Action::Skip(t) => ("skip", t.into()),
            Action::Volume(v) => ("volume", v.into()),
            Action::Mute(m) => ("mute", m.into()),
            Action::Rate(r) => ("rate", r.into()),
            Action::Caption(i) => ("caption", i.into()),
            Action::Quality(i) => ("quality", i.into()),
            Action::AudioTrack(i) => ("audiotrack", i.into()),
            Action::Fullscreen(on) => ("fullscreen", on.into()),
            Action::Takeover(on) => ("takeover", on.into()),
            Action::PreviousTrack => ("prev", serde_json::Value::Null),
            Action::NextTrack => ("next", serde_json::Value::Null),
            Action::Probe => ("probe", serde_json::Value::Null),
            Action::Stop => ("stop", serde_json::Value::Null),
            Action::PauseAll => ("pauseall", serde_json::Value::Null),
            Action::PipState(on) => ("pipstate", on.into()),
            Action::Record(on) => ("record", on.into()),
        };
        let command = serde_json::json!({ "id": self.player, "action": name, "value": value });
        format!("window.__axionMedia && window.__axionMedia.cmd({command});")
    }
}

/// "1:05", "1:02:03"; live streams have no duration.
pub fn format_time(seconds: f64) -> String {
    let s = seconds.max(0.0).floor() as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

#[cfg(test)]
mod tests {
    #[test]
    fn recorded_buffers_are_decoded() {
        let line =
            format!("{MARKER}{}", r#"{"t":"rec","f":"abc","sb":1,"mime":"audio/mp4","k":"init","d":"AQID"}"#);
        let Ok(Some(Message::Record(chunk))) = parse(&line) else { panic!("a record message") };
        assert_eq!(
            (chunk.frame.as_str(), chunk.buffer, chunk.mime.as_str(), chunk.init, chunk.data),
            ("abc", 1, "audio/mp4", true, vec![1, 2, 3])
        );
        // A broken or empty payload is no chunk.
        let empty = format!("{MARKER}{}", r#"{"t":"rec","f":"a","sb":0,"k":"data","d":""}"#);
        assert!(matches!(parse(&empty), Ok(None)));
        let command = Command::record(true);
        assert!(!command.needs_gesture());
        assert!(command.script().contains(r#""action":"record""#));
    }

    use super::*;

    #[test]
    fn picture_rect_skips_the_elements_black_bars() {
        // A 16:9 video in a 900×600 element: bars above and below.
        let p = Player { x: 10.0, y: 20.0, w: 900.0, h: 600.0, vw: 1280.0, vh: 720.0, ..Default::default() };
        assert_eq!(p.picture_rect(), (10.0, 20.0 + (600.0 - 506.25) / 2.0, 900.0, 506.25));
        // Bars left and right for a tall element's 4:3 video.
        let p = Player { w: 400.0, h: 400.0, vw: 400.0, vh: 300.0, fit: "contain".into(), ..p };
        assert_eq!(p.picture_rect(), (10.0, 20.0 + 50.0, 400.0, 300.0));
        // `cover` fills the element; so does a video of unknown size.
        let cover = Player { fit: "cover".into(), ..p.clone() };
        assert_eq!(cover.picture_rect(), (10.0, 20.0, 400.0, 400.0));
        let unknown = Player { vw: 0.0, ..p };
        assert_eq!(unknown.picture_rect(), (10.0, 20.0, 400.0, 400.0));
    }

    fn test_options() -> BridgeOptions {
        BridgeOptions {
            own_fullscreen: true,
            trusted_sites: vec![],
            ignored_sites: vec![],
            keep_seconds: 30.0,
            detect_previews: true,
            preview_max_width: 0.4,
            page_pip: true,
            document_pip: true,
        }
    }

    #[test]
    fn script_is_filled_in() {
        let options = BridgeOptions {
            own_fullscreen: true,
            trusted_sites: vec!["YouTube.com".into()],
            ignored_sites: vec!["Discord.com".into()],
            keep_seconds: 30.0,
            detect_previews: true,
            preview_max_width: 0.4,
            page_pip: true,
            document_pip: true,
        };
        let s = bridge_script("abc'; alert(1)//", &options);
        assert!(s.contains(r#"})(location.hostname, ["youtube.com"]);"#));
        assert!(s.contains("var SECRET = 'abcalert1';"), "secret must be sanitised");
        assert!(s.contains("var OWN_FULLSCREEN = true;"));
        assert!(s.contains(r#"["discord.com"]"#));
        assert!(s.contains("var DETECT_PREVIEWS = true;") && s.contains("var PREVIEW_MAX_WIDTH = 0.4;"));
        assert!(s.contains("var PAGE_PIP = true;"));
        assert!(!s.contains("__AXION_"));
    }

    #[test]
    fn parses_page_picture_in_picture_requests() {
        let on = format!("{MARKER}{}", r#"{"t":"event","event":{"e":"pip","id":"a:1","on":true}}"#);
        assert_eq!(parse(&on).unwrap(), Some(Message::PictureInPicture { id: "a:1".into(), on: true }));
        let off = format!("{MARKER}{}", r#"{"t":"event","event":{"e":"pip","id":"a:1","on":false}}"#);
        assert_eq!(parse(&off).unwrap(), Some(Message::PictureInPicture { id: "a:1".into(), on: false }));
        let c = Command::new("a:1", Action::PipState(true));
        assert!(c.script().contains(r#""action":"pipstate""#) && !c.needs_gesture());
    }

    #[test]
    fn parses_state_and_events() {
        let msg = format!(
            "{MARKER}{}",
            r#"{"t":"state","dpr":2,"players":[{"id":"a:1","kind":"video","x":10,"y":20,"w":640,"h":360,
            "paused":false,"time":12.5,"duration":100,"volume":1,"rate":1,"captions":[{"index":0,"label":"English"}],
            "caption":-1,"native":true}],"session":{"title":"Song"}}"#
        );
        let Ok(Some(Message::State(state))) = parse(&msg) else { panic!("{msg}") };
        assert_eq!(state.dpr, 2.0);
        let p = state.primary().unwrap();
        assert!(p.is_audible() && p.native);
        assert_eq!(p.captions[0].label, "English");
        assert_eq!(state.session.unwrap().title, "Song");
        let dbl = format!("{MARKER}{}", r#"{"t":"event","event":{"e":"dblclick","id":"a:1"}}"#);
        assert_eq!(parse(&dbl).unwrap(), Some(Message::DoubleClick { id: "a:1".into() }));
        assert!(matches!(parse("hello"), Err(ParseError::NotBridge)));
        let probe = format!("{MARKER}{}", r#"{"t":"probe","ready":0,"h264":false}"#);
        let Ok(Some(Message::Probe(state))) = parse(&probe) else { panic!("{probe}") };
        assert!(state.contains("\"h264\":false"));
        let failure = format!(
            "{MARKER}{}",
            r#"{"t":"failure","code":"hls","message":"networkError manifestLoadError"}"#
        );
        assert_eq!(
            parse(&failure).unwrap(),
            Some(Message::Failure { code: "hls".into(), message: "networkError manifestLoadError".into() })
        );
        // The frame a player lives in comes with its state (an embedded hoster's own address).
        let framed =
            format!("{MARKER}{}", r#"{"t":"state","players":[{"id":"a:1","frame":"https://h/embed/1"}]}"#);
        let Ok(Some(Message::State(state))) = parse(&framed) else { panic!("{framed}") };
        assert_eq!(state.players[0].frame, "https://h/embed/1");
    }

    #[test]
    fn previews_are_never_the_primary_player() {
        let preview = Player {
            id: "tile".into(),
            paused: false,
            muted: true,
            preview: true,
            w: 300.0,
            h: 170.0,
            ..Default::default()
        };
        let mut m = PageMedia { players: vec![preview], ..Default::default() };
        assert!(m.primary().is_none());
        m.players.push(Player { id: "real".into(), kind: Kind::Audio, paused: true, ..Default::default() });
        assert_eq!(m.primary().map(|p| p.id.as_str()), Some("real"));
    }

    #[test]
    fn bridge_never_flags_muted_own_videos_as_previews() {
        // Guards in `isPreview`: Axion's own view, a heard video and a video the user's
        // volume/mute commands touched are never previews.
        assert!(SOURCE.contains("location.protocol === 'axion:' || el.__axTouched"));
        assert!(SOURCE.contains(
            "if (!c.quiet && (c.action === 'volume' || c.action === 'mute')) el.__axTouched = true;"
        ));
        // The loose rules (muted without controls, small tiles) yield to a heard video.
        let loose = SOURCE.find("if (el.__axOwn) return false;").expect("heard guard");
        let muted_rule =
            SOURCE.find("if (!!el.muted && !meta && !el.controls) return true;").expect("muted rule");
        assert!(loose < muted_rule);
    }

    #[test]
    fn bridge_knows_youtube_previews_and_real_players() {
        // Structural preview places come before the heard guard (an unmuted preview is one too)...
        let places = SOURCE.find("if (closestDeep(el, PREVIEW_PLACES)) return true;").expect("places rule");
        let heard = SOURCE.find("if (el.__axOwn) return false;").expect("heard guard");
        assert!(places < heard);
        for sel in [
            "ytd-video-preview",
            "#inline-preview-player",
            "ytd-thumbnail",
            "ytd-rich-item-renderer",
            "ytd-grid-video-renderer",
            "ytd-compact-video-renderer",
            "ytd-playlist-thumbnail",
            "[data-a-target=\"video-preview\"]",
        ] {
            assert!(SOURCE.contains(sel), "{sel}");
        }
        // ...while Shorts, the miniplayer and the watch page's player stay real.
        for real in ["ytd-reel-video-renderer", "ytd-miniplayer", "ytd-watch-flexy"] {
            assert!(SOURCE.contains(real), "{real}");
        }
        assert!(SOURCE.contains(r"/^\/(watch|shorts|live|embed|clip)(\/|$)/"));
    }

    #[test]
    fn bridge_detects_live_streams_with_a_finite_duration() {
        for needle in [
            "getVideoData",
            "ad-showing",
            "ytp-live-badge",
            "live-indicator-container",
            "ms.duration === Infinity",
            "setPositionState",
            "__axWindow",
        ] {
            assert!(SOURCE.contains(needle), "{needle}");
        }
    }

    #[test]
    fn bridge_takeover_survives_the_sites_inline_styles() {
        // Stylesheet rules with !important cover the video and free its ancestors; the site's
        // resize logic rewrites inline `width`/`top` (a plain declaration replaces our inline
        // !important one), which is what broke fullscreen with YouTube's chat open.
        assert!(SOURCE.contains("[data-axion-takeover]{' + COVER + '}"));
        assert!(SOURCE.contains("[data-axion-anc]{' + FREE + '}"));
        assert!(SOURCE.contains("contain:none!important"));
        assert!(SOURCE.contains("new Event('resize')"));
        assert!(SOURCE.contains("removeAttribute('data-axion-anc')"));
    }

    #[test]
    fn a_preview_never_counts_as_playing_media() {
        let preview = Player {
            id: "tile".into(),
            paused: false,
            muted: false,
            volume: 1.0,
            preview: true,
            ..Default::default()
        };
        let m = PageMedia { players: vec![preview], ..Default::default() };
        assert!(!m.is_audible() && !m.is_playing() && m.primary().is_none());
        // The real video next to it still is, and the preview never takes its place.
        let mut m = m;
        m.players.push(Player {
            id: "main".into(),
            paused: false,
            volume: 1.0,
            w: 800.0,
            h: 450.0,
            ..Default::default()
        });
        assert!(m.is_audible() && m.is_playing());
        assert_eq!(m.primary().map(|p| p.id.as_str()), Some("main"));
    }

    #[test]
    fn real_players_leave_out_previews_for_every_consumer() {
        let tile = Player {
            id: "tile".into(),
            paused: false,
            preview: true,
            w: 300.0,
            h: 170.0,
            ..Default::default()
        };
        let real = Player { id: "real".into(), paused: true, w: 800.0, h: 450.0, ..Default::default() };
        let only_tile = PageMedia { players: vec![tile.clone()], ..Default::default() };
        assert_eq!(only_tile.real_players().count(), 0);
        assert!(!tile.is_real() && real.is_real());
        let both = PageMedia { players: vec![tile, real], ..Default::default() };
        let ids: Vec<&str> = both.real_players().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["real"]);
        // A paused real player does not make the tile count as playing.
        assert!(!both.is_playing() && !both.is_audible());
    }

    #[test]
    fn muting_the_playlists_video_keeps_its_player() {
        // The media view's video: muted, no controls, no media session -- what the bridge
        // calls a preview. In Axion's own view it stays the primary player, playing and muted.
        let muted = Player {
            id: "v:1".into(),
            paused: false,
            muted: true,
            preview: true,
            w: 640.0,
            h: 360.0,
            ..Default::default()
        };
        let state = PageMedia { players: vec![muted], ..Default::default() };
        assert!(state.primary().is_none(), "a page's muted tile is not a player");
        let own = state.in_own_view();
        let p = own.primary().expect("the Playlist's video is still its player");
        assert!(p.muted && p.is_playing());
    }

    #[test]
    fn music_is_sound_without_a_picture_or_on_a_music_site() {
        let sites: Vec<String> =
            ["music.youtube.com", "open.spotify.com", "soundcloud.com"].map(String::from).to_vec();
        let video = Player {
            id: "v".into(),
            kind: Kind::Video,
            paused: false,
            vw: 1920.0,
            vh: 1080.0,
            w: 800.0,
            h: 450.0,
            time: 30.0,
            frame: "https://www.youtube.com/watch?v=x".into(),
            ..Default::default()
        };
        let media = PageMedia { players: vec![video.clone()], ..Default::default() };
        let yt = "https://www.youtube.com/watch?v=x";
        // A video with a picture on a video site is no music.
        assert!(!media.is_music(&video, yt, &sites));
        // An <audio> element always is.
        let audio = Player { kind: Kind::Audio, ..video.clone() };
        assert!(media.is_music(&audio, yt, &sites));
        // A <video> with a picture on a music site is (YouTube Music's song view), also from an
        // embedded frame of one, and subdomains count.
        let ytm = "https://music.youtube.com/watch?v=x";
        assert!(media.is_music(&video, ytm, &sites));
        let embedded = Player { frame: "https://embed.soundcloud.com/x".into(), ..video.clone() };
        assert!(media.is_music(&embedded, yt, &sites));
        assert!(!media.is_music(&video, "https://notsoundcloud.com/", &Vec::new()));
        // No picture: hidden by the page, no size, no video frame size while it plays (the
        // page's only player: a visible one next to it would make it a spare, see `feed`).
        let alone =
            |p: Player| PageMedia { players: vec![p.clone()], ..Default::default() }.is_music(&p, yt, &sites);
        assert!(alone(Player { hidden: true, ..video.clone() }));
        assert!(alone(Player { w: 1.0, h: 1.0, ..video.clone() }));
        assert!(alone(Player { vw: 0.0, vh: 0.0, ..video.clone() }));
        // A video still loading its first frame is not yet known to be a picture-less one.
        let loading = Player { vw: 0.0, vh: 0.0, time: 0.0, loading: true, ..video.clone() };
        assert!(!media.is_music(&loading, yt, &sites));
        // The page names an album: music, whatever the element.
        let album = PageMedia {
            players: vec![video.clone()],
            session: Some(SessionInfo { album: "Discovery".into(), ..Default::default() }),
            ..Default::default()
        };
        assert!(album.is_music(&video, yt, &sites));
        // An artist and a title alone are what any video sets.
        let titled = PageMedia {
            players: vec![video.clone()],
            session: Some(SessionInfo {
                title: "Clip".into(),
                artist: "Channel".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(!titled.is_music(&video, yt, &sites));
    }

    #[test]
    fn hosts_are_compared_by_name() {
        assert_eq!(url_host("https://WWW.Example.com:8443/a?b#c"), "example.com");
        assert_eq!(url_host("https://user@music.youtube.com/x"), "music.youtube.com");
        assert_eq!(url_host("about:blank"), "");
        assert!(host_matches("music.youtube.com", "youtube.com"));
        assert!(host_matches("youtube.com", "www.YouTube.com"));
        assert!(!host_matches("notyoutube.com", "youtube.com"));
        assert!(!host_matches("youtube.com", ""));
    }

    #[test]
    fn pip_follows_the_content_when_the_ad_is_hidden_but_plays_on() {
        let video = |id: &str, w: f32| Player {
            id: id.into(),
            paused: false,
            vw: 1280.0,
            vh: 720.0,
            w,
            h: w * 9.0 / 16.0,
            ..Default::default()
        };
        let mut m =
            PageMedia { players: vec![video("ad", 800.0), video("content", 800.0)], ..Default::default() };
        m.players[1].paused = true;
        // The ad plays: nothing to follow.
        assert!(m.successor_of("ad").is_none());
        // Skipped: the page hides the ad's element (its sound goes on); the content starts.
        m.players[0].hidden = true;
        m.players[1].paused = false;
        assert_eq!(m.successor_of("ad").map(|p| p.id.as_str()), Some("content"));
        // The element is gone altogether.
        m.players.remove(0);
        assert_eq!(m.successor_of("ad").map(|p| p.id.as_str()), Some("content"));
        // The user paused the video: it stays, even with another one playing nowhere.
        let mut paused = PageMedia { players: vec![video("a", 800.0)], ..Default::default() };
        paused.players[0].paused = true;
        assert!(paused.successor_of("a").is_none());
        // A finished video hands over to the one that plays; a playing one never loses it.
        let mut two = PageMedia { players: vec![video("a", 800.0), video("b", 400.0)], ..Default::default() };
        assert!(two.successor_of("a").is_none() && two.successor_of("b").is_none());
        two.players[0].ended = true;
        two.players[0].paused = true;
        assert_eq!(two.successor_of("a").map(|p| p.id.as_str()), Some("b"));
    }

    #[test]
    fn bridge_finds_quality_levels_without_a_known_library() {
        // Players that keep their state out of `window` (bundled players of live sites): their
        // instance on the element's containers, else the page's own quality menu.
        for needle in [
            "function expandoScan(",
            "definitionList",
            "name: 'page-menu'",
            "QUALITY_BOX",
            "domQualityApi(el)",
        ] {
            assert!(SOURCE.contains(needle), "{needle}");
        }
        // Document PiP is hidden from pages when Axion has no window for it.
        let off = bridge_script("s", &BridgeOptions { document_pip: false, ..test_options() });
        assert!(off.contains("if (!false) {") && off.contains("documentPictureInPicture"));
        let on = bridge_script("s", &BridgeOptions { document_pip: true, ..test_options() });
        assert!(on.contains("if (!true) {"));
    }

    #[test]
    fn a_paused_player_stays_the_primary_one() {
        // Pausing on the site must keep the Now Playing card (with a play button), also for audio
        // without a picture.
        let playing = Player { id: "a:1".into(), kind: Kind::Audio, paused: false, ..Default::default() };
        let mut m = PageMedia { players: vec![playing], ..Default::default() };
        assert_eq!(m.primary().map(|p| p.id.as_str()), Some("a:1"));
        m.players[0].paused = true;
        let p = m.primary().expect("a paused audio player is still there");
        assert!(!p.is_playing());
        // A swapped element: the new one (playing) takes over, the old paused one steps back.
        m.players.push(Player { id: "a:2".into(), kind: Kind::Audio, paused: false, ..Default::default() });
        assert_eq!(m.primary().map(|p| p.id.as_str()), Some("a:2"));
    }

    #[test]
    fn primary_prefers_playing_then_big_video() {
        let p =
            |id: &str, kind, w, paused| Player { id: id.into(), kind, w, h: w, paused, ..Default::default() };
        let mut m = PageMedia {
            players: vec![p("small", Kind::Video, 10.0, true), p("big", Kind::Video, 100.0, true)],
            ..Default::default()
        };
        assert_eq!(m.primary().unwrap().id, "big");
        m.players.push(p("music", Kind::Audio, 0.0, false));
        assert_eq!(m.primary().unwrap().id, "music");
    }

    #[test]
    fn new_player_fields_parse_and_default() {
        let msg = format!(
            "{MARKER}{}",
            r#"{"t":"state","players":[{"id":"a:1","qualities":[{"label":"Auto"},{"label":"1080p"}],
            "quality":1,"audio_tracks":[{"label":"English"},{"label":"Deutsch"}],"audio_track":0,
            "rates":[0.5,1,2]}]}"#
        );
        let Ok(Some(Message::State(state))) = parse(&msg) else { panic!("{msg}") };
        let p = &state.players[0];
        assert_eq!((p.qualities.len(), p.quality, p.audio_tracks.len(), p.rates.len()), (2, 1, 2, 3));
        assert_eq!(p.qualities[1].label, "1080p");
        // A page that offers nothing leaves them empty.
        let bare = format!("{MARKER}{}", r#"{"t":"state","players":[{"id":"a:2"}]}"#);
        let Ok(Some(Message::State(state))) = parse(&bare) else { panic!("{bare}") };
        assert!(state.players[0].qualities.is_empty() && state.players[0].audio_tracks.is_empty());
    }

    #[test]
    fn quality_and_page_volume_commands() {
        let quality = Command::new("a", Action::Quality(2)).script();
        assert!(quality.contains(r#""action":"quality""#) && quality.contains(r#""value":2"#));
        assert!(Command::new("a", Action::AudioTrack(1)).script().contains(r#""action":"audiotrack""#));
        let all = Command::page_volume(0.25);
        assert_eq!(all.player, "*");
        let script = all.script();
        assert!(script.contains(r#""id":"*""#) && script.contains(r#""value":0.25"#));
    }

    #[test]
    fn bridge_drives_the_sites_own_player() {
        // Volume, speed, quality, captions and audio go through the page's player API where
        // there is one (YouTube, JW Player, video.js, hls.js), not only the <video> element.
        for needle in [
            "function siteApi(",
            "getAvailableQualityLevels",
            "setPlaybackQualityRange",
            "getAvailablePlaybackRates",
            "setOption('captions', 'track'",
            "getAvailableAudioTracks",
            "jwplayer",
            "audioTracks",
            "case 'quality'",
            "case 'audiotrack'",
            "function ytTracklist(",
            "loadModule('captions')",
            "captionTracks",
            "['addtrack', 'removetrack', 'change']",
            "event: 'captions'",
            "pos_duration: positionState.duration",
            "handlers.seekto({",
        ] {
            assert!(SOURCE.contains(needle), "{needle}");
        }
    }

    #[test]
    fn commands_are_json() {
        let c = Command::new("x\"y", Action::Seek(5.5));
        assert_eq!(
            c.script(),
            r#"window.__axionMedia && window.__axionMedia.cmd({"action":"seek","id":"x\"y","value":5.5});"#
        );
        assert!(Command::new("a", Action::Fullscreen(true)).needs_gesture());
        assert_eq!(format_time(3723.4), "1:02:03");
        assert_eq!(format_time(65.0), "1:05");
    }

    fn spotify(element_duration: f64) -> (PageMedia, Player) {
        let player = Player {
            id: "a:1".into(),
            kind: Kind::Audio,
            time: 3.4,
            duration: element_duration,
            rate: 1.0,
            volume: 1.0,
            ..Default::default()
        };
        let media = PageMedia {
            players: vec![player.clone()],
            session: Some(SessionInfo {
                title: "Fall der Fälle".into(),
                pos_duration: 122.0,
                pos_time: 4.0,
                pos_rate: 1.0,
                pos_at: 1000.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        (media, player)
    }

    #[test]
    fn the_pages_position_state_gives_the_tracks_length_when_the_element_holds_a_chunk() {
        // The element is 7 s long (a chunk), the page says the track is 2:02 and at 0:04.
        let (media, player) = spotify(7.0);
        let t = media.track_time(&player, 0.0, 1000.0);
        assert_eq!(t.duration, 122.0);
        assert!((t.time - 4.0).abs() < 1e-9, "{t:?}");
        // It moves on from when the page said so, with the rate, while it plays.
        let t = media.track_time(&player, 0.0, 1001.5);
        assert!((t.time - 5.5).abs() < 1e-9, "{t:?}");
        // Paused: the position stays.
        let paused = Player { paused: true, ..player.clone() };
        assert!((media.track_time(&paused, 0.0, 1050.0).time - 4.0).abs() < 1e-9);
        // An element without a length (NaN or endless reported as 0) is no better.
        let (media, player) = spotify(0.0);
        assert_eq!(media.track_time(&player, 0.0, 1000.0).duration, 122.0);
        // A matching element keeps its own numbers (and moves on from its report).
        let (media, player) = spotify(122.3);
        let t = media.track_time(&player, 0.5, 1000.0);
        assert_eq!(t.duration, 122.3);
        assert!((t.time - 3.9).abs() < 1e-9, "{t:?}");
        // Without a page position state the element decides.
        let (mut media, player) = spotify(7.0);
        media.session = None;
        assert_eq!(media.track_time(&player, 0.0, 1000.0).duration, 7.0);
    }

    #[test]
    fn the_primary_player_is_the_audible_one_and_stable() {
        let quiet =
            Player { id: "q".into(), kind: Kind::Audio, muted: true, volume: 1.0, ..Default::default() };
        let loud = Player { id: "l".into(), kind: Kind::Audio, volume: 1.0, ..Default::default() };
        let twin = Player { id: "t".into(), ..loud.clone() };
        let media = PageMedia { players: vec![quiet, loud, twin], ..Default::default() };
        assert_eq!(media.primary().map(|p| p.id.as_str()), Some("l"), "audible first, then the first");
    }

    /// A vertical feed (TikTok): the video on screen plays with sound, and spare elements wait
    /// beside it: preloaded ones off-screen, hidden by the page, or sized to nothing, some
    /// of them "playing" too, and later in the page than the real one.
    fn feed() -> PageMedia {
        let video = |id: &str, y: f32| Player {
            id: id.into(),
            x: 420.0,
            y,
            w: 360.0,
            h: 640.0,
            vw: 576.0,
            vh: 1024.0,
            volume: 1.0,
            time: 5.0,
            duration: 30.0,
            rate: 1.0,
            ..Default::default()
        };
        let preloaded = Player { hidden: true, ..video("next", 700.0) };
        let below = video("below", 740.0);
        let nothing = Player { w: 0.0, h: 0.0, vw: 0.0, vh: 0.0, ..video("zero", 0.0) };
        PageMedia {
            players: vec![video("current", 20.0), preloaded, below, nothing],
            viewport: [1200.0, 700.0],
            ..Default::default()
        }
    }

    #[test]
    fn a_feeds_spare_elements_never_make_the_visible_video_music() {
        let media = feed();
        let sites: Vec<String> = Vec::new();
        let primary = media.primary().expect("a player");
        assert_eq!(primary.id, "current", "the visible playing video, not a spare one");
        assert!(!media.is_music(primary, "https://www.tiktok.com/foryou", &sites));
        // Whatever order the page lists them in, and wherever the spare ones sit.
        let mut reversed = feed();
        reversed.players.reverse();
        let primary = reversed.primary().expect("a player");
        assert_eq!(primary.id, "current");
        assert!(!reversed.is_music(primary, "https://www.tiktok.com/foryou", &sites));
        // Even asked about a spare one: a visible playing video is on the page.
        let hidden = &media.players[1];
        assert!(!media.is_music(hidden, "https://www.tiktok.com/foryou", &sites));
    }

    #[test]
    fn a_page_with_only_a_hidden_playing_video_is_still_music() {
        let mut media = feed();
        media.players.retain(|p| p.id == "next");
        let player = &media.players[0];
        assert!(media.is_music(player, "https://example.org/", &[]));
    }

    #[test]
    fn the_pip_window_follows_a_feed_that_scrolls_to_the_next_video() {
        // The feed scrolled: the old element (still "playing") sits above the viewport now, the
        // next one is on screen.
        let mut media = feed();
        media.players[0].y = -700.0;
        let next = &mut media.players[1];
        next.hidden = false;
        next.y = 20.0;
        let next_id = next.id.clone();
        assert_eq!(media.successor_of("current").map(|p| p.id.clone()), Some(next_id));
        // Nothing moves while the playing video stays on screen.
        assert!(feed().successor_of("current").is_none());
    }
}

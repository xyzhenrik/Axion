//! The Now Playing card at the bottom of the sidebar: a compact music player. Artwork (what the
//! page offers, else the site's icon on a neutral tile), title and site or artist, a timeline
//! with elapsed and remaining time that seeks when dragged, and previous / play-pause / next. It
//! shows while something plays; while the account menu is open it moves out of the menu's way.
//! Clicking the artwork or title shows the tab.
//!
//! This is the card's model and its room in the old sidebar layout ([`NowPlayingCard`]); the
//! kit draws it (`browser::screens::now_playing`).

use axion_compositor::Rect as Frame;
use axion_config::Config;
use axion_ui::taffy::prelude::*;
use axion_ui::{Ui, Widget};

use crate::favicons::SiteIcon;

/// After a seek, reports still carry the old time for a moment.
const SCRUB_SETTLE: std::time::Duration = std::time::Duration::from_millis(600);

/// About how wide the timeline is (px): a change of time smaller than half a pixel of it is
/// not drawn.
const TIMELINE_PX: f64 = 240.0;

/// Moves `now`'s time on to `time` (clamped to the track) when it is playing; whether the card
/// would look different.
fn advance(now: &mut NowPlaying, time: f64) -> bool {
    if !now.playing || now.live {
        return false;
    }
    let time = if now.duration > 0.0 { time.clamp(0.0, now.duration) } else { time.max(0.0) };
    let changed = whole_seconds(time) != whole_seconds(now.time)
        || (now.duration > 0.0 && ((time - now.time) / now.duration).abs() * TIMELINE_PX >= 0.5);
    if changed {
        now.time = time;
    }
    changed
}

fn whole_seconds(time: f64) -> i64 {
    time.floor() as i64
}

/// What the card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub subtitle: String,
    pub playing: bool,
    /// Seconds.
    pub time: f64,
    /// Seconds; 0 while unknown.
    pub duration: f64,
    pub live: bool,
    /// The page handles previous / next track.
    pub can_prev: bool,
    pub can_next: bool,
}

/// The picture on the artwork tile.
#[derive(Clone)]
pub enum Art {
    /// The page's artwork, cover-fitted.
    Image(SiteIcon),
    /// The site's icon, on a neutral tile.
    Favicon(SiteIcon),
    /// Neither yet.
    None,
}

/// The card's state and its room in the old sidebar's footer.
pub struct NowPlayingCard {
    /// The room the card takes in the footer (empty: the kit draws the card in it).
    holder: NodeId,
    now: Option<NowPlaying>,
    art: Option<Art>,
    /// Bumped whenever the artwork changes (the kit registers the picture again).
    art_generation: u64,
    /// Gap to the account button below (config), logical px.
    gap: f32,
    art_side: f32,
    /// The card's height (logical px).
    height: f32,
    /// The one-line bar (a low window) instead of the full card.
    compact: bool,
    /// The timeline was moved a moment ago, to this.
    scrubbed: Option<(std::time::Instant, f32)>,
    /// The timeline is held.
    held: bool,
}

/// The card's height for `config` (logical px).
fn card_height(config: &Config) -> f32 {
    let t = &config.controls.media;
    let art = config.media.now_playing_artwork_size.clamp(24.0, 120.0);
    2.0 * t.card_padding + art + 2.0 * t.card_row_gap + t.card_timeline + t.card_button
}

impl NowPlayingCard {
    pub fn build(ui: &mut Ui, footer: NodeId, config: &Config) -> Self {
        let holder = ui.add(
            footer,
            Widget::container(),
            Style {
                flex_shrink: 0.0,
                size: Size { width: auto(), height: length(0.0) },
                ..Default::default()
            },
        );
        ui.set_visible(holder, false);
        Self {
            holder,
            now: None,
            art: None,
            art_generation: 0,
            gap: config.media.now_playing_gap.max(0.0),
            art_side: config.media.now_playing_artwork_size.clamp(24.0, 120.0),
            height: card_height(config),
            compact: false,
            scrubbed: None,
            held: false,
        }
    }

    /// The card is the one-line bar (a low window).
    pub fn compact(&self) -> bool {
        self.compact
    }

    /// What the card shows (`None`: it is away).
    pub fn now(&self) -> Option<&NowPlaying> {
        self.now.as_ref()
    }

    /// The artwork and its generation.
    pub fn art(&self) -> (Option<&Art>, u64) {
        (self.art.as_ref(), self.art_generation)
    }

    pub fn art_side(&self) -> f32 {
        self.art_side
    }

    /// What the timeline shows (0-1).
    pub fn timeline(&self) -> f32 {
        let Some(now) = &self.now else { return 0.0 };
        if now.live {
            return 1.0;
        }
        match self.scrubbed {
            Some((at, value)) if self.held || at.elapsed() < SCRUB_SETTLE => value,
            _ if now.duration > 0.0 => (now.time / now.duration).clamp(0.0, 1.0) as f32,
            _ => 0.0,
        }
    }

    /// Moves the shown time on (between the page's reports); whether what the card draws
    /// changes: the clock's second, or the timeline by a pixel's worth.
    pub fn set_time(&mut self, time: f64) -> bool {
        self.now.as_mut().is_some_and(|now| advance(now, time))
    }

    /// The timeline moved: the second to seek to.
    pub fn seek_to(&mut self, value: f32) -> Option<f64> {
        let now = self.now.as_ref().filter(|n| !n.live && n.duration > 0.0)?;
        self.scrubbed = Some((std::time::Instant::now(), value));
        Some(f64::from(value) * now.duration)
    }

    pub fn set_held(&mut self, held: bool) {
        self.held = held;
    }

    /// Shows what plays (`None` hides the card).
    pub fn set(&mut self, ui: &mut Ui, config: &Config, now: Option<&NowPlaying>, window_height: f32) {
        self.gap = config.media.now_playing_gap.max(0.0);
        self.art_side = config.media.now_playing_artwork_size.clamp(24.0, 120.0);
        self.compact = window_height < config.media.now_playing_compact_below;
        self.height = if self.compact { config.controls.media.card_mini_height } else { card_height(config) };
        // The holder takes the card's room in the footer while something plays.
        let room = if now.is_some() { self.height + self.gap } else { 0.0 };
        let mut style = ui.style(self.holder);
        if style.size.height != length(room) {
            style.size.height = length(room);
            ui.set_style(self.holder, style);
        }
        ui.set_visible(self.holder, now.is_some());
        self.now = now.cloned();
        if now.is_none() {
            self.art = None;
        }
    }

    /// Puts the picture on the artwork tile.
    pub fn set_art(&mut self, art: Art) {
        let same = match (&self.art, &art) {
            (Some(Art::Image(a)), Art::Image(b)) | (Some(Art::Favicon(a)), Art::Favicon(b)) => a.0 == b.0,
            (Some(Art::None), Art::None) => true,
            _ => false,
        };
        if !same {
            self.art = Some(art);
            self.art_generation += 1;
        }
    }

    /// Where the card rests with no lift (logical px); `None` while it is away.
    pub fn rest_frame(&self, ui: &Ui) -> Option<Frame> {
        if self.now.is_none() || !ui.is_visible(self.holder) {
            return None;
        }
        let mut frame = ui.frame(self.holder);
        frame.size.y = self.height;
        (frame.size.x > 1.0).then_some(frame)
    }

    /// Where the card is drawn now.
    pub fn frame(&self, ui: &Ui) -> Option<Frame> {
        self.rest_frame(ui)
    }
}

/// Largest side (px) the artwork is kept at.
const ART_FETCH_SIDE: u32 = 256;
const ART_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

struct Fetched {
    url: String,
    image: Option<image::RgbaImage>,
}

/// The artwork the page offers, fetched in the background (one picture at a time: the one of
/// what plays now).
#[derive(Default)]
pub struct ArtStore {
    wanted: Option<String>,
    image: Option<SiteIcon>,
    failed: std::collections::HashSet<String>,
    incoming: Option<std::sync::mpsc::Receiver<Fetched>>,
}

impl ArtStore {
    /// The artwork of what plays now (`None`: none to show; the site's icon is used).
    pub fn want(&mut self, url: Option<&str>) {
        if self.wanted.as_deref() == url {
            return;
        }
        self.wanted = url.map(str::to_owned);
        self.image = None;
        self.incoming = None;
        let Some(url) = url.filter(|u| !self.failed.contains(*u)) else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        let url = url.to_owned();
        let spawned = std::thread::Builder::new().name("now-playing-art".into()).spawn(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(ART_TIMEOUT))
                .user_agent(concat!("Axion/", env!("CARGO_PKG_VERSION")))
                .build()
                .into();
            let image = agent
                .get(&url)
                .call()
                .ok()
                .and_then(|mut r| r.body_mut().read_to_vec().ok())
                .and_then(|bytes| image::load_from_memory(&bytes).ok())
                .map(|i| {
                    // Square, like the tile it fills.
                    let side = i.width().min(i.height());
                    let (x, y) = ((i.width() - side) / 2, (i.height() - side) / 2);
                    i.crop_imm(x, y, side, side).thumbnail(ART_FETCH_SIDE, ART_FETCH_SIDE).to_rgba8()
                });
            let _ = tx.send(Fetched { url, image });
        });
        match spawned {
            Ok(_) => self.incoming = Some(rx),
            Err(e) => tracing::warn!("fetching artwork failed: {e}"),
        }
    }

    /// Takes what arrived; whether the picture changed.
    pub fn poll(&mut self, favicons: &crate::favicons::Favicons) -> bool {
        let Some(rx) = &self.incoming else { return false };
        let Ok(done) = rx.try_recv() else { return false };
        self.incoming = None;
        match done.image {
            Some(image) if self.wanted.as_deref() == Some(done.url.as_str()) => {
                let (w, h) = image.dimensions();
                self.image = Some(favicons.upload(w, h, image.as_raw()));
                true
            }
            Some(_) => false,
            None => {
                tracing::debug!("no artwork at {}", done.url);
                self.failed.insert(done.url);
                false
            }
        }
    }

    pub fn image(&self) -> Option<SiteIcon> {
        self.image.clone()
    }
}

/// The first address (http or https) of `candidates`.
pub fn first_web_url<'a>(candidates: &[&'a str]) -> Option<&'a str> {
    candidates.iter().copied().find(|u| u.starts_with("https://") || u.starts_with("http://"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_must_be_a_web_address() {
        assert_eq!(first_web_url(&["", "blob:x", "https://a/b.jpg", "http://c"]), Some("https://a/b.jpg"));
        assert_eq!(first_web_url(&["data:image/png;base64,AA", ""]), None);
    }

    #[test]
    fn the_clock_moves_on_between_reports() {
        let now = NowPlaying {
            title: String::new(),
            subtitle: String::new(),
            playing: true,
            time: 4.0,
            duration: 122.0,
            live: false,
            can_prev: false,
            can_next: false,
        };
        let mut now = now;
        // Less than a pixel of the timeline and the same second: nothing to draw.
        assert!(!advance(&mut now, 4.1));
        assert!(advance(&mut now, 5.0), "a new second");
        // Never past the end.
        assert!(advance(&mut now, 500.0));
        assert_eq!(now.time, 122.0);
        // A paused card stands still.
        let mut paused = NowPlaying { playing: false, time: 4.0, ..now };
        assert!(!advance(&mut paused, 10.0));
        assert_eq!(paused.time, 4.0);
    }
}

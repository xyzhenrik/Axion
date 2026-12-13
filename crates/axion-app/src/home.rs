//! Axion's start page, `axion://home/`: the homepage and new tab page.
//!
//! The page is served by Axion itself through the engine's `axion://` scheme handler (see
//! `axion_engine::internal` for the security model): its HTML, CSS and script are embedded
//! here, and its data - top sites, Shields numbers, search engines, which widgets show - is a
//! JSON snapshot that [`HomePage::update`] keeps ready for Chromium's network thread
//! ([`HomeService`]). The page pulls it from `/api/state` and posts what the user does to
//! `/api/message` (only its own top-level document can; the engine checks), which arrives as
//! [`axion_engine::EngineEvent::InternalMessage`] and goes through [`HomePage::handle`].
//! When the data changes, open start pages are asked to pull again with a script that carries
//! no data ([`REFRESH_SCRIPT`]).
//!
//! Private tabs get a private variant: no top sites, history, Shields numbers or background.
//!
//! Background images live in the account's backgrounds directory (see [`backgrounds`]); the
//! page only ever learns their generated file names, and `/api/background` and `/api/thumb`
//! serve nothing but listed files from that directory.

mod backgrounds;
pub mod city;
mod greeting;
pub mod landscapes;
mod model;
mod rotation;
pub mod weather;

pub use rotation::fade_alpha;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use axion_config::{BackgroundRotation, ClockFormat, Color, Config, FaviconContrast, Home, START_PAGE_URL};
use axion_engine::internal::split_internal_url;
use axion_engine::{InternalPages, InternalRequest, InternalResponse};
use axion_store::{Store, registrable_domain, site_host};
use serde_json::{Value, json};

pub use backgrounds::{Arrived, Image, Kind, Textures};
use backgrounds::{LEGACY_FILE, Library, Thumbnails, valid_name};
pub use greeting::{GreetingFacts, choose as choose_greeting};
pub use model::{
    BackgroundEntry, BackgroundFacts, StartModel, clock_text, columns_for, format_bytes, format_count,
    format_seconds, monogram, monogram_color, page_count,
};

use crate::downloads::{Choose, choose_portal, spawn};
use crate::settings::{BACKGROUND_SLOTS, BackgroundCard, SEARCH_ENGINES};
use crate::url::{is_address, resolve_input};

/// The start page's address.
#[allow(dead_code, reason = "the one place other code names the start page by")]
pub const HOME_URL: &str = START_PAGE_URL;
/// Its host under the `axion://` scheme.
const HOST: &str = "home";

/// Whether `url` is the start page (any path, query or fragment).
pub fn is_home_url(url: &str) -> bool {
    split_internal_url(url).is_some_and(|(host, _, _)| host.eq_ignore_ascii_case(HOST))
}

/// Run in an open start page to make it pull its data again (carries none itself, so it is
/// harmless should the tab have navigated elsewhere meanwhile).
pub const REFRESH_SCRIPT: &str = "window.axionHome && window.axionHome.refresh()";

const PAGE_HTML: &str = include_str!("home/index.html");
const PAGE_CSS: &str = include_str!("home/home.css");
const PAGE_JS: &str = include_str!("home/home.js");

/// Brave-style estimates for the Shields card: an average blocked ad or tracker request
/// would have downloaded about this much …
pub const BYTES_PER_BLOCKED_REQUEST: u64 = 50 * 1024;
/// … and cost about this much time to load (Brave uses 50 ms as well).
pub const SECONDS_PER_BLOCKED_REQUEST: f64 = 0.05;

/// What the network thread serves, kept ready by [`HomePage::update`].
#[derive(Default)]
struct Served {
    /// `/api/state` for normal and private tabs.
    state: String,
    private_state: String,
    /// The selected background image and its MIME type, while one is set.
    background: Option<(PathBuf, String)>,
    /// Every background (file name, MIME type) and their thumbnails' directory.
    backgrounds: Vec<(String, String)>,
    backgrounds_dir: PathBuf,
    thumbs_dir: PathBuf,
    favicons: Option<PathBuf>,
    dark: bool,
    /// What the tiles' icons get when they would vanish on the page (`appearance.favicon_contrast`).
    contrast: FaviconContrast,
}

/// Serves the start page (on Chromium's network thread). One per process (it is in the
/// engine's chain of internal pages); every window's [`HomePage`] updates it.
#[derive(Default)]
pub struct HomeService(RwLock<Served>);

impl HomeService {
    /// The service, with site icons read from `favicons` (the cache directory).
    pub fn new(favicons: Option<PathBuf>) -> Arc<Self> {
        let service = Arc::new(Self::default());
        service.0.write().unwrap_or_else(PoisonError::into_inner).favicons = favicons;
        service
    }
}

impl InternalPages for HomeService {
    fn serve(&self, request: &InternalRequest<'_>) -> Option<InternalResponse> {
        if request.host != HOST {
            return None;
        }
        let served = self.0.read().unwrap_or_else(PoisonError::into_inner);
        Some(match request.path {
            "/" | "/index.html" => InternalResponse::ok("text/html", PAGE_HTML),
            "/home.css" => InternalResponse::ok("text/css", PAGE_CSS),
            // The page's own icon: the app icon (also what `Favicons::get` shows for it).
            "/icon.png" => InternalResponse::ok("image/png", crate::favicons::APP_ICON_PNG),
            "/home.js" => InternalResponse::ok("text/javascript", PAGE_JS),
            "/api/state" => InternalResponse::ok(
                "application/json",
                if request.private { served.private_state.as_str() } else { served.state.as_str() },
            ),
            // The selected background, or (for the first frame of a video that has no
            // thumbnail yet) a listed one by `name`.
            "/api/background" if !request.private => {
                let (path, mime) = match query_value(request.query, "name").filter(|n| valid_name(n)) {
                    Some(name) => {
                        let (_, mime) = served.backgrounds.iter().find(|(n, _)| *n == name)?;
                        (served.backgrounds_dir.join(&name), mime)
                    }
                    None => {
                        let (path, mime) = served.background.as_ref()?;
                        (path.clone(), mime)
                    }
                };
                InternalResponse::ok(mime, std::fs::read(path).ok()?)
            }
            // A background's thumbnail by its file name (only listed ones), or the image
            // itself while it has none.
            "/api/thumb" if !request.private => {
                let name = query_value(request.query, "name").filter(|n| valid_name(n))?;
                let (_, mime) = served.backgrounds.iter().find(|(n, _)| *n == name)?;
                match std::fs::read(served.thumbs_dir.join(format!("{name}.png"))) {
                    Ok(bytes) => InternalResponse::ok("image/png", bytes),
                    // Videos have no picture of their own; the page makes their thumbnail.
                    Err(_) if mime.starts_with("video/") => return None,
                    Err(_) => {
                        InternalResponse::ok(mime, std::fs::read(served.backgrounds_dir.join(&name)).ok()?)
                    }
                }
            }
            "/api/favicon" => {
                let host = query_value(request.query, "host")?;
                let dir = served.favicons.as_ref()?;
                let files = [
                    crate::favicons::cache_file(dir, &host, served.dark),
                    crate::favicons::cache_file(dir, &host, !served.dark),
                ];
                let bytes = files
                    .iter()
                    .find_map(|f| std::fs::read(f).ok())
                    .or_else(|| subdomain_icon(dir, &host, served.dark))?;
                // The cache keeps the site's own pixels; a glyph that would vanish on the page
                // (black octocat on the dark start page) is adapted like in the chrome.
                let bytes =
                    crate::favicon_contrast::adapt_png(&bytes, served.dark, served.contrast).unwrap_or(bytes);
                InternalResponse::ok("image/png", bytes)
            }
            _ => return None,
        })
    }
}

fn subdomain_icon(dir: &Path, domain: &str, dark: bool) -> Option<Vec<u8>> {
    let (own, other) = (if dark { ".dark.png" } else { ".png" }, if dark { ".png" } else { ".dark.png" });
    let suffix = format!(".{domain}");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| [own, other].iter().any(|e| n.strip_suffix(e).is_some_and(|h| h.ends_with(&suffix))))
        .collect();
    names.sort_by_key(|n| (!n.ends_with(own) || (!dark && n.ends_with(".dark.png")), n.clone()));
    names.iter().find_map(|n| std::fs::read(dir.join(n)).ok())
}

/// The decoded value of `key` in a URL query.
fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| percent_decode(v))
    })
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What a message from the start page asks the browser to do.
#[derive(Clone, Debug, PartialEq)]
pub enum HomeAction {
    Nothing,
    /// Load what was typed into the page's search field (an address or a search).
    Go(String),
    /// Settings changed (already applied to the config): save them, update the UI.
    ConfigChanged,
    /// Top sites or the backgrounds changed: open start pages should refresh.
    Refresh,
    /// A bookmark was edited or removed: refresh, and the bookmarks bar and lists reload.
    BookmarksChanged,
    /// Open Settings › General.
    OpenSettings,
}

/// Inputs the snapshot was last built from.
#[derive(Clone, PartialEq)]
struct Inputs {
    home: Home,
    search_url: String,
    name: String,
    dark: bool,
    contrast: FaviconContrast,
    accent: Color,
    colors: axion_config::Colors,
}

/// The start page's side in the browser (main thread).
pub struct HomePage {
    service: Arc<HomeService>,
    inputs: Option<Inputs>,
    /// The Shields total last shown, and when.
    blocked_shown: Option<(u64, Instant)>,
    /// The background images, and their thumbnails for Settings.
    library: Library,
    thumbs: Thumbnails,
    /// Bumped when backgrounds are added or removed.
    generation: u64,
    /// A background picked in the desktop's file chooser, waiting to be taken.
    chosen: Arc<Mutex<Option<PathBuf>>>,
    /// Why the last background could not be added (shown on the page and in Settings).
    add_error: Option<String>,
    /// The top sites or the backgrounds changed: rebuild at the next update.
    stale: bool,
    /// Bumped when site icons arrive (the page's icon URLs change with it).
    icons_version: u64,
    /// The top sites last read, when, and for which (count, window days): a site icon arriving
    /// or the Shields total changing rebuilds the page's state but needn't read the history
    /// again (that scan took ~20 ms with a large history). Read again after
    /// `home.top_sites_refresh_seconds` or when the sites were edited.
    top_sites: Option<(Instant, (u32, u32), TopSites)>,
    /// What the background rotation picks by (see `set_rotation_clock`).
    local_secs: i64,
    tab_slot: u64,
    /// Seeds which built-in landscape each start page gets (random per run).
    landscape_seed: u64,
    /// Capture aid (`--open=wallpaper:N`): always this landscape.
    landscape_pin: Option<usize>,
}

/// Whether the start page shuffles the built-in landscapes: the "Axion landscapes" rotation,
/// or no particular picture chosen (the default; an empty value, the old "no picture", counts
/// as shuffle too, since there is no plain ground to choose any more).
fn wants_random_landscape(config: &Config) -> bool {
    config.home.background_rotation == BackgroundRotation::Landscapes
        || config.home.background == landscapes::RANDOM
        || config.home.background.is_empty()
}

/// A seed for the landscape picks that differs between runs and windows.
fn random_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()),
    );
    hasher.write_u32(std::process::id());
    hasher.finish()
}

/// The top sites to show, and how many the user removed.
type TopSites = (Vec<Site>, usize);

/// Moves the old single background in `dir` into `library` (see `HomePage::migrate_legacy`).
fn migrate_into(library: &mut Library, dir: &Path, config: &mut Config) -> bool {
    let Some(name) = library.migrate(&dir.join(LEGACY_FILE)) else { return false };
    let _ = std::fs::remove_file(dir.join("background.tmp"));
    if (config.home.background.is_empty() || config.home.background == landscapes::RANDOM)
        && config.home.legacy_background_shown()
    {
        config.home.background = name;
    }
    true
}

impl HomePage {
    #[cfg(test)]
    pub fn new(profile: &Path, favicons: Option<PathBuf>) -> Self {
        Self::with_service(profile, HomeService::new(favicons))
    }

    /// A window's start page on the process's service.
    pub fn with_service(profile: &Path, service: Arc<HomeService>) -> Self {
        let dir = profile.join("home");
        let library = Library::new(&dir);
        let mut thumbs = Thumbnails::start();
        // Thumbnails are made in the background, so the start page's picker has them soon.
        thumbs.request(&library);
        Self {
            service,
            inputs: None,
            blocked_shown: None,
            library,
            thumbs,
            generation: 1,
            chosen: Arc::default(),
            add_error: None,
            stale: true,
            icons_version: 1,
            top_sites: None,
            local_secs: 0,
            tab_slot: 0,
            landscape_seed: random_seed(),
            landscape_pin: None,
        }
    }

    /// A site icon was cached: open start pages show it at the next update.
    pub fn icons_changed(&mut self) {
        self.icons_version += 1;
        self.stale = true;
    }

    /// Moves the single background image of older versions into the backgrounds directory
    /// (`<profile>/home`), selected if it was shown. Returns whether the config changed. The
    /// process start does it once, before any window's start page exists.
    pub fn migrate_legacy(profile: &Path, config: &mut Config) -> bool {
        let dir = profile.join("home");
        migrate_into(&mut Library::new(&dir), &dir, config)
    }

    /// Lets Settings show the thumbnails as textures.
    pub fn set_gpu(&mut self, textures: Textures) {
        self.thumbs.set_gpu(textures);
        self.thumbs.request(&self.library);
    }

    fn backgrounds_changed(&mut self) {
        self.generation += 1;
        self.stale = true;
        self.thumbs.request(&self.library);
    }

    /// Bumped whenever backgrounds are added or removed.
    pub fn backgrounds_generation(&self) -> u64 {
        self.generation
    }

    /// The background to show: the rotation's pick (`home.background_rotation`), a random
    /// built-in landscape, else the selected one, if it (still) exists.
    fn selected(&self, config: &Config) -> Option<String> {
        let rotated = rotation::pick(
            config.home.background_rotation,
            self.library.names().count(),
            self.local_secs,
            self.tab_slot,
        );
        if let Some(name) = rotated.and_then(|i| self.library.names().nth(i)) {
            return Some(name.to_owned());
        }
        if wants_random_landscape(config) {
            return Some(self.random_landscape().to_owned());
        }
        let name = config.home.background.as_str();
        self.library.is_known(name).then(|| name.to_owned())
    }

    /// The built-in landscape of the start page being shown (see `landscapes::pick`).
    fn random_landscape(&self) -> &'static str {
        let count = landscapes::ALL.len();
        let index = self
            .landscape_pin
            .map_or_else(|| landscapes::pick(self.landscape_seed, self.tab_slot, count), |i| i % count);
        landscapes::ALL[index].name
    }

    /// Capture aid: shows built-in landscape `index` (`None`: the random pick again).
    pub fn pin_landscape(&mut self, index: Option<usize>) {
        self.landscape_pin = index;
        self.stale = true;
    }

    /// A picker that shows the built-in landscapes is open (or not): their thumbnails are made
    /// and held only then.
    pub fn want_landscape_thumbs(&mut self, wanted: bool) {
        self.thumbs.want_landscapes(wanted);
        if wanted {
            self.thumbs.request(&self.library);
        }
    }

    /// Tells the page what the rotation depends on: the local time (seconds since the epoch in
    /// the user's time zone) and the number of the tab being shown. The model is made again
    /// when the pick changed.
    pub fn set_rotation_clock(&mut self, config: &Config, local_secs: i64, tab_slot: u64) {
        let before = self.selected(config);
        self.local_secs = local_secs;
        self.tab_slot = tab_slot;
        if before != self.selected(config) {
            self.stale = true;
        }
    }

    /// The backgrounds as Settings shows them.
    pub fn background_cards(&self) -> Vec<BackgroundCard> {
        let added = self.library.names().take(BACKGROUND_SLOTS).map(|name| (name, false));
        let built_in = landscapes::ALL.iter().map(|l| (l.name, true));
        let mut cards: Vec<BackgroundCard> = built_in
            .chain(added)
            .map(|(name, builtin)| {
                let thumb = self.thumbs.get(name);
                BackgroundCard {
                    name: name.to_owned(),
                    loading: thumb.is_none(),
                    image: thumb.flatten(),
                    builtin,
                }
            })
            .collect();
        // Settings lists the built-in landscapes first, then the added pictures.
        cards.sort_by_key(|c| !c.builtin);
        cards
    }

    /// Settings' preview of the selected background: blurred like the page would be (for a
    /// page `page_width` logical px wide), or its plain thumbnail until that is made.
    pub fn background_preview(&mut self, config: &Config, page_width: f32) -> Option<(String, Image)> {
        let name = self.selected(config)?;
        let plain = self.thumbs.get(&name).flatten();
        if let Some((_, (width, _))) = &plain {
            let sigma = config.home.background_blur * *width as f32 / page_width.max(1.0);
            self.thumbs.request_preview(&self.library, &name, sigma);
        }
        let image = self.thumbs.preview(&name).or(plain)?;
        Some((name, image))
    }

    /// Takes the thumbnails made meanwhile (call every frame).
    pub fn poll_thumbnails(&mut self) -> Arrived {
        self.thumbs.poll(&self.library)
    }

    /// Copies `path` into the backgrounds and selects it. Returns whether the config changed.
    pub fn add_background(&mut self, path: &Path, config: &mut Config) -> bool {
        let max = (config.home.max_backgrounds as usize).min(BACKGROUND_SLOTS);
        let max_bytes = u64::from(config.home.max_background_mb) * 1024 * 1024;
        let name = match self.library.add(path, max, max_bytes) {
            Ok(name) => name,
            Err(e) => {
                // The page and Settings say why (a file that is too big used to fail silently).
                self.add_error = Some(e.to_string());
                self.stale = true;
                return false;
            }
        };
        self.add_error = None;
        self.backgrounds_changed();
        config.home.background = name;
        true
    }

    /// Deletes a background (and selects none if it was selected). Returns whether the
    /// config changed.
    pub fn remove_background(&mut self, name: &str, config: &mut Config) -> bool {
        if !valid_name(name) || !self.library.remove(name) {
            return false;
        }
        self.backgrounds_changed();
        if config.home.background == name {
            config.home.background = landscapes::RANDOM.to_owned();
            return true;
        }
        false
    }

    /// Selects a background by name (`landscapes`, or empty: shuffle the built-in ones).
    /// Choosing a particular picture also ends the "Axion landscapes" rotation, which would
    /// override it. Returns whether the config changed.
    pub fn select_background(&mut self, name: &str, config: &mut Config) -> bool {
        let name = if name.is_empty() { landscapes::RANDOM } else { name };
        if !(name == landscapes::RANDOM || self.library.is_known(name)) {
            return false;
        }
        let home = &mut config.home;
        let mut changed = home.background != name;
        home.background = name.to_owned();
        if name != landscapes::RANDOM && home.background_rotation == BackgroundRotation::Landscapes {
            home.background_rotation = BackgroundRotation::Off;
            changed = true;
        }
        changed
    }

    /// Why the last attempt to add a background failed (cleared by the next success).
    pub fn add_error(&self) -> Option<&str> {
        self.add_error.as_deref()
    }

    /// Opens the desktop's file chooser for a new background (taken by [`Self::poll_chooser`]).
    pub fn choose_background(&self) {
        let chosen = Arc::clone(&self.chosen);
        spawn("choose-background", move || {
            match choose_portal(axion_i18n::tr("Background"), Choose::Image) {
                Ok(Some(path)) => *chosen.lock().unwrap_or_else(PoisonError::into_inner) = Some(path),
                Ok(None) => {}
                Err(e) => tracing::warn!("file chooser unavailable: {e}"),
            }
        });
    }

    /// Rebuilds what the page shows when its inputs changed (the Shields numbers at most every
    /// `home.stats_refresh_seconds`). Returns whether open start pages should pull again.
    pub fn update(
        &mut self,
        config: &Config,
        store: Option<&Store>,
        blocked_total: u64,
        account_name: &str,
        dark: bool,
    ) -> bool {
        let inputs = Inputs {
            home: config.home.clone(),
            search_url: config.general.search_url.clone(),
            name: account_name.to_owned(),
            dark,
            contrast: config.appearance.favicon_contrast,
            accent: config.appearance.accent,
            colors: config.colors.clone(),
        };
        let interval = Duration::from_secs_f32(config.home.stats_refresh_seconds.max(0.0));
        let stats_due =
            self.blocked_shown.is_none_or(|(shown, at)| shown != blocked_total && at.elapsed() >= interval);
        if !self.stale && self.inputs.as_ref() == Some(&inputs) && !stats_due {
            return false;
        }
        if self.inputs.as_ref().is_some_and(|p| p.dark != inputs.dark || p.contrast != inputs.contrast) {
            // The tiles' icons come in the other tone: pages ask for them again.
            self.icons_version += 1;
        }
        self.stale = false;
        self.blocked_shown = Some((blocked_total, Instant::now()));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let sites = store.map(|store| self.cached_top_sites(store, config, now));
        // The HTML page only serves the added pictures.
        let selected_name = self.selected(config).filter(|n| self.library.contains(n));
        let selected = selected_name.as_deref();
        let names: Vec<&str> = self.library.names().collect();
        let mimes: Vec<&str> = self.library.entries().iter().map(|(_, m)| m.as_str()).collect();
        let kinds: Vec<&str> =
            names.iter().map(|n| self.library.kind(n).map_or("image", Kind::as_str)).collect();
        let needs_thumb: Vec<&str> = names
            .iter()
            .zip(&kinds)
            .filter(|(n, k)| **k == "video" && !self.library.thumb_path(n).exists())
            .map(|(n, _)| *n)
            .collect();
        let backgrounds = Backgrounds {
            selected,
            names: &names,
            kinds: &kinds,
            mimes: &mimes,
            needs_thumb: &needs_thumb,
            live: config.home.live_wallpapers,
            live_setting: config.home.live_wallpapers,
            error: self.add_error.as_deref().unwrap_or_default(),
        };
        let state =
            state_json(self.icons_version, config, sites, blocked_total, account_name, false, &backgrounds);
        let private_state =
            state_json(self.icons_version, config, None, 0, account_name, true, &Backgrounds::PRIVATE);
        let background = selected.and_then(|name| self.library.file(name));
        let mut served = self.service.0.write().unwrap_or_else(PoisonError::into_inner);
        served.state = state.to_string();
        served.private_state = private_state.to_string();
        served.background = background;
        served.backgrounds = self.library.entries().to_vec();
        served.backgrounds_dir = self.library.dir().to_path_buf();
        served.thumbs_dir = self.library.thumbs_dir();
        served.dark = dark;
        served.contrast = config.appearance.favicon_contrast;
        self.inputs = Some(inputs);
        true
    }

    /// The top sites, read again only when the last reading is older than
    /// `home.top_sites_refresh_seconds` or was for other limits (see `top_sites` field).
    fn cached_top_sites(&mut self, store: &Store, config: &Config, now: i64) -> TopSites {
        let home = &config.home;
        let key = (home.top_sites_count, home.top_sites_window_days);
        let fresh = Duration::from_secs_f32(home.top_sites_refresh_seconds.max(0.0));
        match &self.top_sites {
            Some((at, k, sites)) if *k == key && at.elapsed() < fresh => sites.clone(),
            _ => {
                let sites = top_sites(store, home.top_sites_count as usize, home.top_sites_window_days, now);
                self.top_sites = Some((Instant::now(), key, sites.clone()));
                sites
            }
        }
    }

    /// What the native start page shows (the model the JSON of the HTML page is made from too).
    pub fn start_model(
        &mut self,
        config: &Config,
        store: Option<&Store>,
        blocked: u64,
        account_name: &str,
        private: bool,
    ) -> StartModel {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let sites = store.filter(|_| !private).map(|store| self.cached_top_sites(store, config, now));
        let entries = self
            .library
            .names()
            .map(|name| BackgroundEntry {
                name: name.to_owned(),
                kind: self.library.kind(name).unwrap_or(Kind::Image),
                builtin: false,
            })
            .collect();
        let selected = self.selected(config);
        let facts = BackgroundFacts {
            selected: selected.as_deref(),
            entries,
            live: config.home.live_wallpapers,
            error: self.add_error.as_deref().unwrap_or_default(),
            random: wants_random_landscape(config)
                && selected.as_ref().is_some_and(|n| landscapes::contains(n)),
        };
        let bookmarks = store
            .filter(|_| !private && config.home.show_bookmarks)
            .map(|store| bookmark_tiles(store, config.home.bookmark_count))
            .unwrap_or_default();
        StartModel::with_sites(config, sites, blocked, account_name, private, &facts)
            .with_bookmarks(bookmarks)
    }

    /// Bumped when site icons arrive or the icon tone changes: tiles ask for their icons again.
    pub fn icons_version(&self) -> u64 {
        self.icons_version
    }

    /// The file of background `name` and the cached thumbnail beside it (it may not exist).
    pub fn background_files(&self, name: &str) -> Option<(PathBuf, PathBuf)> {
        Some((self.library.path_of(name)?, self.library.thumb_path(name)))
    }

    /// The thumbnail texture of background `name`: `None` while it is being made.
    pub fn thumbnail(&self, name: &str) -> Option<Option<Image>> {
        self.thumbs.get(name)
    }

    /// Takes a background picked in the file chooser. Returns whether the config changed.
    pub fn poll_chooser(&mut self, config: &mut Config) -> bool {
        let chosen = self.chosen.lock().unwrap_or_else(PoisonError::into_inner).take();
        chosen.is_some_and(|path| self.add_background(&path, config))
    }

    /// Acts on a message the start page posted (see `home.js`).
    pub fn handle(&mut self, message: &str, config: &mut Config, store: Option<&Store>) -> HomeAction {
        let Ok(message) = serde_json::from_str::<Value>(message) else {
            tracing::debug!("unreadable start page message");
            return HomeAction::Nothing;
        };
        match HomeCommand::parse(&message) {
            Some(command) => self.apply(command, config, store),
            None => {
                tracing::debug!(kind = ?message.get("type"), "unknown start page message");
                HomeAction::Nothing
            }
        }
    }

    /// Does what `command` asks. Shared by the HTML page's messages (`handle`) and the native
    /// start page, so both behave the same.
    pub fn apply(&mut self, command: HomeCommand, config: &mut Config, store: Option<&Store>) -> HomeAction {
        let home = &mut config.home;
        match command {
            HomeCommand::Go(text) => {
                let query = text.trim().to_owned();
                return if query.is_empty() { HomeAction::Nothing } else { HomeAction::Go(query) };
            }
            HomeCommand::Engine(index) => {
                let Some(engine) = SEARCH_ENGINES.get(index) else { return HomeAction::Nothing };
                config.general.search_url = engine.1.to_owned();
            }
            HomeCommand::Widget(widget, on) => match widget {
                Widget::Clock => home.show_clock = on,
                Widget::Greeting => home.show_greeting = on,
                Widget::Search => home.show_search = on,
                Widget::TopSites => home.show_top_sites = on,
                Widget::Bookmarks => home.show_bookmarks = on,
                Widget::Stats => home.show_stats = on,
                Widget::LiveWallpapers => home.live_wallpapers = on,
                Widget::Notes => home.show_notes = on,
                Widget::Weather => home.show_weather = on,
            },
            HomeCommand::ClockFormat(format) => home.clock_format = format,
            HomeCommand::BackgroundLook { dim, blur } => {
                if let Some(dim) = dim {
                    home.background_dim = dim.clamp(0.0, 0.9);
                }
                if let Some(blur) = blur {
                    home.background_blur = blur.clamp(0.0, 40.0);
                }
            }
            // The first frame of a video the page decoded (a data URL), as its thumbnail.
            HomeCommand::BackgroundThumb { name, data } => {
                let bytes = data.split_once(";base64,").and_then(|(_, b64)| base64_decode(b64));
                if bytes.is_some_and(|b| self.library.save_video_thumb(&name, &b)) {
                    self.thumbs.forget(&name);
                    self.backgrounds_changed();
                }
                return HomeAction::Nothing;
            }
            HomeCommand::ChooseBackground => {
                self.choose_background();
                return HomeAction::Nothing;
            }
            HomeCommand::BackgroundPath(_)
            | HomeCommand::SelectBackground(_)
            | HomeCommand::RemoveBackground(_) => {
                let changed = match &command {
                    HomeCommand::BackgroundPath(path) => self.add_background(&expand_home(path), config),
                    HomeCommand::SelectBackground(name) => self.select_background(name, config),
                    HomeCommand::RemoveBackground(name) => self.remove_background(name, config),
                    _ => false,
                };
                // Unchanged: the page shows the truth again (e.g. after an unusable path).
                return if changed { HomeAction::ConfigChanged } else { HomeAction::Refresh };
            }
            HomeCommand::Site(edit) => {
                let Some(store) = store else { return HomeAction::Nothing };
                let search_url = config.general.search_url.clone();
                if let Err(e) = edit_top_sites(store, &edit, &search_url) {
                    tracing::warn!("changing the top sites failed: {e}");
                }
                self.top_sites = None;
                self.stale = true;
                return HomeAction::Refresh;
            }
            HomeCommand::Bookmark(edit) => {
                let Some(store) = store else { return HomeAction::Nothing };
                let search_url = config.general.search_url.clone();
                if let Err(e) = edit_bookmark(store, &edit, &search_url) {
                    tracing::warn!("changing the bookmark failed: {e}");
                }
                self.stale = true;
                return HomeAction::BookmarksChanged;
            }
            HomeCommand::OpenSettings => return HomeAction::OpenSettings,
        }
        HomeAction::ConfigChanged
    }
}

/// The start page's widgets that can be switched on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Widget {
    Clock,
    Greeting,
    Search,
    TopSites,
    Bookmarks,
    Stats,
    LiveWallpapers,
    Notes,
    Weather,
}

/// A change of the top sites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SiteEdit {
    Remove {
        url: String,
    },
    Unpin {
        url: String,
    },
    Pin {
        url: String,
        title: String,
    },
    /// `old` is empty for a new site.
    Edit {
        old: String,
        url: String,
        title: String,
    },
    Restore,
}

/// A change of a bookmark tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookmarkEdit {
    Remove {
        url: String,
    },
    /// `old` is the bookmark's address before the edit.
    Edit {
        old: String,
        url: String,
        title: String,
    },
}

/// What the start page (either front end) asks of the browser.
#[derive(Clone, Debug, PartialEq)]
pub enum HomeCommand {
    Bookmark(BookmarkEdit),
    Go(String),
    /// Index into `SEARCH_ENGINES`.
    Engine(usize),
    Widget(Widget, bool),
    ClockFormat(ClockFormat),
    BackgroundLook {
        dim: Option<f32>,
        blur: Option<f32>,
    },
    BackgroundThumb {
        name: String,
        data: String,
    },
    ChooseBackground,
    BackgroundPath(String),
    SelectBackground(String),
    RemoveBackground(String),
    Site(SiteEdit),
    OpenSettings,
}

impl HomeCommand {
    /// The command a message of the HTML page (see `home.js`) stands for.
    fn parse(message: &Value) -> Option<Self> {
        let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        Some(match text("type").as_str() {
            "go" => Self::Go(text("text")),
            "engine" => Self::Engine(
                usize::try_from(message.get("index").and_then(Value::as_u64)?).unwrap_or(usize::MAX),
            ),
            "widget" => {
                let on = message.get("on").and_then(Value::as_bool).unwrap_or(true);
                let widget = match text("name").as_str() {
                    "clock" => Widget::Clock,
                    "greeting" => Widget::Greeting,
                    "search" => Widget::Search,
                    "topSites" => Widget::TopSites,
                    "stats" => Widget::Stats,
                    "liveWallpapers" => Widget::LiveWallpapers,
                    _ => return None,
                };
                Self::Widget(widget, on)
            }
            "clockFormat" => Self::ClockFormat(match text("format").as_str() {
                "12h" => ClockFormat::H12,
                "24h" => ClockFormat::H24,
                _ => ClockFormat::Auto,
            }),
            "backgroundLook" => Self::BackgroundLook {
                dim: message.get("dim").and_then(Value::as_f64).map(|v| v as f32),
                blur: message.get("blur").and_then(Value::as_f64).map(|v| v as f32),
            },
            "backgroundThumb" => Self::BackgroundThumb { name: text("name"), data: text("data") },
            "chooseBackground" => Self::ChooseBackground,
            "backgroundPath" => Self::BackgroundPath(text("path")),
            "selectBackground" => Self::SelectBackground(text("name")),
            "removeBackground" => Self::RemoveBackground(text("name")),
            "removeSite" => Self::Site(SiteEdit::Remove { url: text("url") }),
            "unpinSite" => Self::Site(SiteEdit::Unpin { url: text("url") }),
            "pinSite" => Self::Site(SiteEdit::Pin { url: text("url"), title: text("title") }),
            "editSite" => {
                Self::Site(SiteEdit::Edit { old: text("old"), url: text("url"), title: text("title") })
            }
            "restoreSites" => Self::Site(SiteEdit::Restore),
            "openSettings" => Self::OpenSettings,
            _ => return None,
        })
    }
}

/// "~/x" → the home directory's "x".
pub fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    }
}

struct Backgrounds<'a> {
    /// The selected one, if any (and it exists).
    selected: Option<&'a str>,
    names: &'a [&'a str],
    /// What each of `names` is (`image`, `animated`, `video`).
    kinds: &'a [&'a str],
    /// Their MIME types.
    mimes: &'a [&'a str],
    /// Videos without a thumbnail: the page makes one from the first frame.
    needs_thumb: &'a [&'a str],
    /// Animated images and videos play (`home.live_wallpapers`).
    live: bool,
    /// The `home.live_wallpapers` setting itself.
    live_setting: bool,
    /// Why the last file could not be added (empty: nothing to report).
    error: &'a str,
}

impl Backgrounds<'_> {
    /// Private start pages show none and list none.
    const PRIVATE: Backgrounds<'static> = Backgrounds {
        selected: None,
        names: &[],
        kinds: &[],
        mimes: &[],
        needs_thumb: &[],
        live: false,
        live_setting: false,
        error: "",
    };
}

/// Decodes standard base64 (padding optional); `None` for anything else.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in text.trim_end_matches('=').bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// `#RRGGBB` for CSS (the accent is opaque).
fn css_color(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

/// Pins, edits, removes or restores top sites.
fn edit_top_sites(store: &Store, edit: &SiteEdit, search_url: &str) -> axion_store::Result<()> {
    let host_of = |url: &str| registrable_domain(url);
    match edit {
        SiteEdit::Remove { url } => {
            if let Some(host) = host_of(url) {
                store.hide_top_site(&host)?;
            }
        }
        SiteEdit::Unpin { url } => {
            if let Some(host) = host_of(url) {
                store.unpin_top_site(&host)?;
            }
        }
        SiteEdit::Pin { url: input, title } | SiteEdit::Edit { url: input, title, .. } => {
            // Only web addresses (a typed "example.com" becomes https://example.com).
            let url =
                resolve_input(input, search_url).filter(|u| is_address(input) && site_host(u).is_some());
            let Some(url) = url else {
                return Ok(());
            };
            let Some(host) = host_of(&url) else { return Ok(()) };
            if let SiteEdit::Edit { old, .. } = edit
                && let Some(old) = host_of(old).filter(|old| *old != host)
            {
                // Edited into another site: the old one doesn't come back from history.
                store.hide_top_site(&old)?;
            }
            store.pin_top_site(&host, &url, title)?;
        }
        SiteEdit::Restore => store.restore_hidden_top_sites()?,
    }
    Ok(())
}

fn edit_bookmark(store: &Store, edit: &BookmarkEdit, search_url: &str) -> axion_store::Result<()> {
    match edit {
        BookmarkEdit::Remove { url } => {
            if let Some(id) = store.bookmark_for(url)? {
                store.remove_bookmark(id)?;
            }
        }
        BookmarkEdit::Edit { old, url, title } => {
            let Some(url) =
                resolve_input(url, search_url).filter(|u| is_address(url) && site_host(u).is_some())
            else {
                return Ok(());
            };
            let Some(current) = store.bookmarks()?.into_iter().find(|b| b.url == *old) else {
                return Ok(());
            };
            let title = if title.is_empty() { url.clone() } else { title.clone() };
            store.update_bookmark(current.id, &title, &url, &current.folder_path)?;
        }
    }
    Ok(())
}

/// One tile of the top sites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub url: String,
    pub title: String,
    pub host: String,
    pub pinned: bool,
}

/// The start page's sites: pinned ones in their order, then the most visited (without removed
/// and pinned domains), `limit` at most. Sites are registrable domains. Also returns how many sites were removed.
pub fn top_sites(store: &Store, limit: usize, window_days: u32, now: i64) -> (Vec<Site>, usize) {
    let overrides = store.top_site_overrides().unwrap_or_else(|e| {
        tracing::warn!("reading the top sites failed: {e}");
        Vec::new()
    });
    let hidden = overrides.iter().filter(|o| o.hidden).count();
    let mut sites: Vec<Site> = overrides
        .iter()
        .filter(|o| !o.hidden && !o.url.is_empty())
        .map(|o| Site { url: o.url.clone(), title: o.title.clone(), host: o.host.clone(), pinned: true })
        .collect();
    let skip = |host: &str| overrides.iter().any(|o| o.host == host);
    let visited = store.top_sites(limit + overrides.len(), now, window_days).unwrap_or_default();
    for site in visited {
        if sites.len() >= limit {
            break;
        }
        if !skip(&site.host) {
            sites.push(Site { url: site.url, title: site.title, host: site.host, pinned: false });
        }
    }
    sites.truncate(limit);
    (sites, hidden)
}

/// The most bookmarks the start page shows (`home.bookmark_count` is clamped to it).
pub const BOOKMARKS_MAX: u32 = 10;

/// The start page's bookmark tiles: the most visited bookmarks, filled up with the most recently
/// added (see [`Store::top_bookmarks`]), `count` at most (1-[`BOOKMARKS_MAX`]).
pub fn bookmark_tiles(store: &Store, count: u32) -> Vec<Site> {
    let limit = count.clamp(1, BOOKMARKS_MAX) as usize;
    store
        .top_bookmarks(limit)
        .unwrap_or_else(|e| {
            tracing::warn!("reading the bookmarks failed: {e}");
            Vec::new()
        })
        .into_iter()
        .map(|b| Site {
            host: crate::url::display_host(&b.url),
            title: if b.title == b.url { String::new() } else { b.title },
            url: b.url,
            pinned: false,
        })
        .collect()
}

/// Whether the locale's clock shows 12 hours (en_US and a few others).
fn locale_uses_12h() -> bool {
    let locale = ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    uses_12h(&locale)
}

fn uses_12h(locale: &str) -> bool {
    let region = locale.split(['.', '@']).next().unwrap_or_default();
    [
        "en_US", "en_CA", "en_AU", "en_NZ", "en_IN", "en_PH", "es_US", "es_MX", "hi_IN", "ar_EG", "ar_SA",
        "ko_KR", "fil_PH",
    ]
    .contains(&region)
}

/// The current language's translations of the texts the page uses (empty for English); rebuilt
/// only when the language changes.
fn page_translations() -> Value {
    static CACHE: Mutex<Option<(u32, Value)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let generation = axion_i18n::generation();
    if let Some((cached, value)) = cache.as_ref()
        && *cached == generation
    {
        return value.clone();
    }
    let map = axion_i18n::page_catalog(&[
        (PAGE_HTML, axion_i18n::scan::Dialect::Html),
        (PAGE_JS, axion_i18n::scan::Dialect::Script),
    ]);
    let value = json!(map);
    *cache = Some((generation, value.clone()));
    value
}

/// `/api/state`: everything the page shows.
#[allow(clippy::too_many_arguments)]
fn state_json(
    icons_version: u64,
    config: &Config,
    sites: Option<TopSites>,
    blocked: u64,
    name: &str,
    private: bool,
    backgrounds: &Backgrounds<'_>,
) -> Value {
    let home = &config.home;
    let h24 = match home.clock_format {
        ClockFormat::Auto => !locale_uses_12h(),
        ClockFormat::H12 => false,
        ClockFormat::H24 => true,
    };
    let current = SEARCH_ENGINES.iter().position(|(_, url)| *url == config.general.search_url);
    let engines: Vec<Value> = SEARCH_ENGINES
        .iter()
        .map(|(name, url)| json!({ "name": name, "host": site_host(url).unwrap_or_default() }))
        .collect();
    let custom_host = site_host(&config.general.search_url).unwrap_or_default();
    let (sites, hidden) = sites.filter(|_| !private).unwrap_or_default();
    let sites: Vec<Value> = sites
        .iter()
        .map(|s| json!({ "url": s.url, "title": s.title, "host": s.host, "pinned": s.pinned }))
        .collect();
    let first_name = name.split_whitespace().next().unwrap_or_default();
    json!({
        "private": private,
        "lang": axion_i18n::language().tag(),
        "i18n": page_translations(),
        "icons": icons_version,
        "accent": css_color(config.appearance.accent),
        "ground": {
            "enabled": config.home.neutral_ground,
            "light": css_color(config.colors.light.ground),
            "dark": css_color(config.colors.dark.ground),
            "lightSurface": css_color(config.colors.light.surface),
            "darkSurface": css_color(config.colors.dark.surface),
        },
        "clock": { "show": home.show_clock, "h24": h24, "format": match home.clock_format {
            ClockFormat::Auto => "auto", ClockFormat::H12 => "12h", ClockFormat::H24 => "24h" } },
        "greeting": { "show": home.show_greeting && !private, "name": first_name },
        "search": {
            "show": home.show_search,
            "engines": engines,
            "current": current.map_or(-1, |i| i as i64),
            "customHost": custom_host,
        },
        "topSites": {
            "show": home.show_top_sites && !private,
            "columns": home.top_sites_columns.max(1),
            "rows": home.top_sites_rows.max(1),
            "count": home.top_sites_count,
            "sites": sites,
            "hidden": hidden,
        },
        "stats": {
            "show": home.show_stats && !private,
            "blocked": blocked,
            "bytes": blocked.saturating_mul(BYTES_PER_BLOCKED_REQUEST),
            "seconds": blocked as f64 * SECONDS_PER_BLOCKED_REQUEST,
        },
        "background": {
            "show": backgrounds.selected.is_some() && !private,
            "selected": backgrounds.selected.unwrap_or_default(),
            "list": backgrounds.names,
            "kinds": backgrounds.kinds,
            "mimes": backgrounds.mimes,
            "liveSetting": backgrounds.live_setting,
            "error": backgrounds.error,
            "needsThumb": backgrounds.needs_thumb,
            "live": backgrounds.live,
            "canAdd": backgrounds.names.len() < (home.max_backgrounds as usize).min(BACKGROUND_SLOTS),
            "dim": home.background_dim,
            "blur": home.background_blur,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_urls() {
        assert!(is_home_url("axion://home/"));
        assert!(is_home_url("axion://home"));
        assert!(is_home_url("axion://HOME/?x#y"));
        assert!(!is_home_url("axion://settings/"));
        assert!(!is_home_url("https://home/"));
    }

    #[test]
    fn base64() {
        assert_eq!(base64_decode("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("aGVsbG8").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("").as_deref(), Some(&b""[..]));
        assert!(base64_decode("a b").is_none());
    }

    #[test]
    fn queries() {
        assert_eq!(query_value("host=a.example&x=1", "host").as_deref(), Some("a.example"));
        assert_eq!(query_value("q=a%20b+c%2", "q").as_deref(), Some("a b c%2"));
        assert_eq!(query_value("", "host"), None);
    }

    #[test]
    fn clock_by_locale() {
        assert!(uses_12h("en_US.UTF-8"));
        assert!(!uses_12h("de_DE.UTF-8"));
        assert!(!uses_12h("en_GB.UTF-8"));
        assert!(!uses_12h(""));
    }

    #[test]
    fn pinned_first_then_visited_without_removed() {
        let store = Store::in_memory().unwrap();
        let now = 1_800_000_000;
        for _ in 0..3 {
            store.record_visit("https://often.example/", "Often", now).unwrap();
        }
        store.record_visit("https://gone.example/", "Gone", now).unwrap();
        store.record_visit("https://pinned.example/x", "P", now).unwrap();
        let mut config = Config::default();
        let mut page = HomePage::new(Path::new("/nonexistent"), None);
        let msg = |v: Value| v.to_string();
        let action = page.handle(
            &msg(json!({"type": "pinSite", "url": "pinned.example", "title": "Pinned"})),
            &mut config,
            Some(&store),
        );
        assert_eq!(action, HomeAction::Refresh);
        page.handle(
            &msg(json!({"type": "removeSite", "url": "https://gone.example/"})),
            &mut config,
            Some(&store),
        );
        let (sites, hidden) = top_sites(&store, 10, 90, now);
        let hosts: Vec<(&str, bool)> = sites.iter().map(|s| (s.host.as_str(), s.pinned)).collect();
        assert_eq!(hosts, [("pinned.example", true), ("often.example", false)]);
        assert_eq!(sites[0].url, "https://pinned.example");
        assert_eq!(hidden, 1);
        // Not a web address: nothing pinned.
        page.handle(
            &msg(json!({"type": "pinSite", "url": "javascript:alert(1)"})),
            &mut config,
            Some(&store),
        );
        assert_eq!(top_sites(&store, 10, 90, now).0.len(), 2);
        page.handle(&msg(json!({"type": "restoreSites"})), &mut config, Some(&store));
        assert_eq!(top_sites(&store, 10, 90, now).0.len(), 3);
        assert_eq!(top_sites(&store, 1, 90, now).0.len(), 1);
    }

    #[test]
    fn bookmark_tiles_follow_the_count_and_fall_back_to_recent() {
        let store = Store::in_memory().expect("store");
        assert!(bookmark_tiles(&store, 5).is_empty(), "no bookmarks, no tiles");
        for i in 0..8 {
            store.add_bookmark(&format!("https://m{i}.example/"), &format!("M{i}"), 100 + i).expect("add");
        }
        store.add_bookmark("https://plain.example/", "https://plain.example/", 1).expect("add");
        for _ in 0..4 {
            store.record_visit("https://m2.example/", "M2", 200).expect("visit");
        }
        store.record_visit("https://m0.example/", "M0", 200).expect("visit");
        let tiles = bookmark_tiles(&store, 5);
        let urls: Vec<&str> = tiles.iter().map(|s| s.url.as_str()).collect();
        // Visited first (most visits first), then the newest.
        assert_eq!(
            urls,
            [
                "https://m2.example/",
                "https://m0.example/",
                "https://m7.example/",
                "https://m6.example/",
                "https://m5.example/"
            ]
        );
        assert_eq!(tiles[0].host, "m2.example");
        assert!(tiles.iter().all(|s| !s.pinned));
        // A title equal to its address is no title; the count is clamped to 1-10.
        assert_eq!(bookmark_tiles(&store, 0).len(), 1);
        assert_eq!(bookmark_tiles(&store, 99).len(), 9);
        let last = bookmark_tiles(&store, 10).pop().expect("tile");
        assert_eq!((last.url.as_str(), last.title.as_str()), ("https://plain.example/", ""));
    }

    #[test]
    fn bookmark_edits_change_the_store() {
        let store = Store::in_memory().expect("store");
        store.add_bookmark("https://a.example/", "A", 1).expect("add");
        let edit = BookmarkEdit::Edit {
            old: "https://a.example/".into(),
            url: "b.example".into(),
            title: "B".into(),
        };
        edit_bookmark(&store, &edit, "https://duckduckgo.com/?q=%s").expect("edit");
        let all = store.bookmarks().expect("list");
        assert_eq!((all[0].url.as_str(), all[0].title.as_str()), ("https://b.example", "B"));
        edit_bookmark(&store, &BookmarkEdit::Remove { url: "https://b.example".into() }, "").expect("remove");
        assert!(store.bookmarks().expect("list").is_empty());
    }

    #[test]
    fn top_sites_are_read_again_only_when_due() {
        let store = Store::in_memory().unwrap();
        store.record_visit("https://a.example/", "A", 100).unwrap();
        let mut page = HomePage::new(Path::new("/nonexistent"), None);
        let mut config = Config::default();
        assert_eq!(page.cached_top_sites(&store, &config, 100).0.len(), 1);
        store.record_visit("https://b.example/", "B", 100).unwrap();
        assert_eq!(page.cached_top_sites(&store, &config, 100).0.len(), 1, "the last reading is reused");
        config.home.top_sites_refresh_seconds = 0.0;
        assert_eq!(page.cached_top_sites(&store, &config, 100).0.len(), 2, "due: read again");
    }

    #[test]
    fn settings_messages() {
        let mut config = Config::default();
        let mut page = HomePage::new(Path::new("/nonexistent"), None);
        let mut send = |v: Value| page.handle(&v.to_string(), &mut config, None);
        assert_eq!(send(json!({"type": "widget", "name": "clock", "on": false})), HomeAction::ConfigChanged);
        assert_eq!(send(json!({"type": "engine", "index": 1})), HomeAction::ConfigChanged);
        assert_eq!(send(json!({"type": "engine", "index": 99})), HomeAction::Nothing);
        assert_eq!(send(json!({"type": "clockFormat", "format": "24h"})), HomeAction::ConfigChanged);
        assert_eq!(send(json!({"type": "go", "text": " rust "})), HomeAction::Go("rust".into()));
        assert_eq!(send(json!({"type": "nonsense"})), HomeAction::Nothing);
        assert_eq!(page.handle("not json", &mut config, None), HomeAction::Nothing);
        assert!(!config.home.show_clock);
        assert_eq!(config.general.search_url, SEARCH_ENGINES[1].1);
        assert_eq!(config.home.clock_format, ClockFormat::H24);
    }

    #[test]
    fn private_state_has_no_history() {
        let store = Store::in_memory().unwrap();
        store.record_visit("https://often.example/", "Often", 100).unwrap();
        let mut config = Config::default();
        config.appearance.accent = Color::rgb(0xE2457A);
        let names = ["bg-1.png"];
        let backgrounds = Backgrounds {
            selected: Some("bg-1.png"),
            names: &names,
            kinds: &[],
            mimes: &[],
            needs_thumb: &[],
            live: true,
            live_setting: true,
            error: "",
        };
        let sites = || Some(top_sites(&store, 5, 90, 100));
        let state = state_json(1, &config, sites(), 7, "Ada Lovelace", true, &Backgrounds::PRIVATE);
        assert_eq!(state["topSites"]["sites"].as_array().map(Vec::len), Some(0));
        assert_eq!(state["stats"]["show"], false);
        assert_eq!(state["background"]["show"], false);
        assert_eq!(state["background"]["list"].as_array().map(Vec::len), Some(0));
        let state = state_json(1, &config, sites(), 7, "Ada Lovelace", false, &backgrounds);
        assert_eq!(state["accent"], "#E2457A");
        assert_eq!(state["background"]["show"], true);
        assert_eq!(state["background"]["selected"], "bg-1.png");
        assert_eq!(state["background"]["list"][0], "bg-1.png");
        assert_eq!(state["topSites"]["sites"][0]["host"], "often.example");
        assert_eq!(state["stats"]["bytes"], 7 * BYTES_PER_BLOCKED_REQUEST);
        assert_eq!(state["greeting"]["name"], "Ada");
        assert!(state["lang"].is_string(), "the page learns the language");
        assert!(state["i18n"].is_object(), "and gets its translations (none for English)");
    }

    #[test]
    fn page_texts_are_found_by_the_scanner() {
        use axion_i18n::scan::{Dialect, keys};
        let found = |text: &str, dialect| keys(text, dialect).into_iter().map(|k| k.key).collect::<Vec<_>>();
        let html = found(PAGE_HTML, Dialect::Html);
        assert!(html.iter().any(|k| k == "trackers & ads blocked"), "{html:?}");
        assert!(html.iter().any(|k| k == "Customize start page"), "{html:?}");
        let script = found(PAGE_JS, Dialect::Script);
        assert!(script.iter().any(|k| k == "Good morning, {name}"), "{script:?}");
    }

    #[test]
    fn the_service_serves_only_its_host() {
        let service = HomeService::default();
        let request = |path: &'static str| InternalRequest {
            host: HOST,
            path,
            query: "",
            private: false,
            from_own_page: true,
        };
        assert_eq!(service.serve(&request("/")).map(|r| r.mime), Some("text/html".into()));
        assert!(service.serve(&request("/nope")).is_none());
        assert!(service.serve(&InternalRequest { host: "other", ..request("/") }).is_none());
    }

    #[test]
    fn landscapes_are_the_default_wallpaper_and_rotate_per_start_page() {
        let tmp = std::env::temp_dir().join(format!("axion-home-landscapes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let mut config = Config::default();
        let mut page = HomePage::new(&tmp, None);
        page.landscape_seed = 99;
        // With no picture of one's own, every start page tab shows a built-in landscape, and
        // never the same one as the tab opened just before.
        let mut shown = Vec::new();
        for slot in 0..30 {
            page.set_rotation_clock(&config, 0, slot);
            let name = page.selected(&config).expect("a landscape");
            assert!(landscapes::contains(&name), "{name}");
            shown.push(name);
        }
        assert!(shown.windows(2).all(|w| w[0] != w[1]));
        assert!(shown.iter().collect::<std::collections::HashSet<_>>().len() > 6, "variety");
        // The same tab keeps its picture.
        page.set_rotation_clock(&config, 5, 3);
        let again = page.selected(&config);
        page.set_rotation_clock(&config, 99, 3);
        assert_eq!(page.selected(&config), again);
        // The picture is written out for the wallpaper worker, with a thumbnail path beside it.
        let (file, thumb) = page.background_files(&shown[0]).expect("files");
        assert!(file.exists() && thumb.parent().unwrap().starts_with(&tmp));
        // Choosing a particular landscape ends the landscapes rotation and sticks.
        config.home.background_rotation = BackgroundRotation::Landscapes;
        assert!(page.select_background(landscapes::ALL[4].name, &mut config));
        assert_eq!(config.home.background_rotation, BackgroundRotation::Off);
        for slot in 0..4 {
            page.set_rotation_clock(&config, 0, slot);
            assert_eq!(page.selected(&config).as_deref(), Some(landscapes::ALL[4].name));
        }
        // There is no "no picture" any more: an empty name means shuffle, so does the shuffle
        // card; garbage is refused.
        assert!(page.select_background("", &mut config));
        assert_eq!(config.home.background, landscapes::RANDOM);
        assert!(page.selected(&config).is_some());
        // An old config with an empty background shuffles too.
        config.home.background = String::new();
        assert!(page.selected(&config).is_some());
        assert!(page.select_background(landscapes::RANDOM, &mut config));
        assert!(page.selected(&config).is_some());
        assert!(!page.select_background("../etc/passwd", &mut config));
        // The capture aid pins one.
        page.pin_landscape(Some(3));
        assert_eq!(page.selected(&config).as_deref(), Some(landscapes::ALL[3].name));
        // Private pages still show it.
        let model = page.start_model(&config, None, 0, "", true);
        assert_eq!(model.background.selected.map(|e| e.name), Some(landscapes::ALL[3].name.to_owned()));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn backgrounds_from_the_page() {
        let tmp = std::env::temp_dir().join(format!("axion-home-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("home")).unwrap();
        let picture = |path: &Path| {
            let image = image::RgbaImage::from_pixel(32, 20, image::Rgba([10, 120, 200, 255]));
            image.save_with_format(path, image::ImageFormat::Png).unwrap();
        };
        // An old single background, shown: migrated and selected.
        picture(&tmp.join("home").join(LEGACY_FILE));
        std::fs::write(tmp.join("config.toml"), "[home]\nshow_background_image = true\n").unwrap();
        let mut config = axion_config::load_config(&axion_config::ConfigPaths::in_dir(tmp.clone())).unwrap();
        // (The process start does this before any window's start page exists.)
        assert!(HomePage::migrate_legacy(&tmp, &mut config));
        let migrated = config.home.background.clone();
        assert!(migrated.starts_with("bg-") && migrated.ends_with(".png"), "{migrated}");
        assert!(!HomePage::migrate_legacy(&tmp, &mut config));
        let mut page = HomePage::new(&tmp, None);

        let outside = tmp.join("outside.png");
        picture(&outside);
        let mut send = |v: Value| page.handle(&v.to_string(), &mut config, None);
        let path = outside.display().to_string();
        assert_eq!(send(json!({"type": "backgroundPath", "path": path})), HomeAction::ConfigChanged);
        assert_eq!(send(json!({"type": "backgroundPath", "path": "/nonexistent.png"})), HomeAction::Refresh);
        assert_eq!(send(json!({"type": "selectBackground", "name": "../outside.png"})), HomeAction::Refresh);
        assert_eq!(send(json!({"type": "removeBackground", "name": "../outside.png"})), HomeAction::Refresh);
        assert!(outside.exists());
        assert_eq!(send(json!({"type": "selectBackground", "name": migrated})), HomeAction::ConfigChanged);
        assert_eq!(send(json!({"type": "selectBackground", "name": ""})), HomeAction::ConfigChanged);
        assert_eq!(send(json!({"type": "selectBackground", "name": migrated})), HomeAction::ConfigChanged);
        assert_eq!(send(json!({"type": "removeBackground", "name": migrated})), HomeAction::ConfigChanged);
        // Deleting the selected picture goes back to the random built-in landscapes.
        assert_eq!(config.home.background, landscapes::RANDOM);
        assert_eq!(page.library.entries().len(), 1);

        // The service serves only listed files, by name.
        page.update(&config, None, 0, "", false);
        let added = page.library.entries()[0].0.clone();
        let service = Arc::clone(&page.service);
        let query = format!("name={added}");
        let request = |path: &'static str, query: &str| {
            service
                .serve(&InternalRequest { host: HOST, path, query, private: false, from_own_page: true })
                .map(|r| r.mime)
        };
        assert_eq!(request("/api/thumb", &query), Some("image/png".into()));
        assert_eq!(request("/api/thumb", "name=..%2Foutside.png"), None);
        assert_eq!(request("/api/thumb", "name=.thumbs"), None);
        assert_eq!(request("/api/background", ""), None, "none selected");
        config.home.background = added;
        page.update(&config, None, 0, "", false);
        assert_eq!(request("/api/background", ""), Some("image/png".into()));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

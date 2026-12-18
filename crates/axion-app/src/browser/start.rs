//! The browser's side of the start page on the kit (`screens/start_page.rs`): when it is shown
//! instead of the tab's web page, the model it shows, the clock and greeting, the wallpaper under
//! it, the pictures it registers with the kit, what its buttons do, and its keyboard.
//!
//! The tab keeps its web view navigated to `axion://home/` (URL, history, session restore and
//! the discard/freeze lifecycle stay the engine's); while the native page is shown that view is
//! hidden and not drawn. Where that changes behaviour (zoom, find, printing, the overview's
//! cards, navigation timing) is noted at the place that handles it.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::SystemTime;

use axion_kit::Ui as KitUi;

use super::screens::Msg as ScreenMsg;
use super::screens::start_page::{self, Editor, Msg as StartMsg, Picture};
use super::*;
use crate::home::{BookmarkEdit, GreetingFacts, HomeCommand, SiteEdit, StartModel, Widget as HomeWidget};
use crate::start_wallpaper::{self, Wallpaper};

/// What the page's model was last built from; a change builds it again.
#[derive(Clone, PartialEq)]
struct Inputs {
    view: ViewId,
    home: axion_config::Home,
    search_url: String,
    name: String,
    private: bool,
    accent: axion_config::Color,
    language: u32,
    icons: u64,
    favicons: u64,
    backgrounds: u64,
    blocked: u64,
    add_error: Option<String>,
}

/// A tab left the native page for a site: the page stays up until the site's first frame.
struct Handoff {
    view: ViewId,
    serial: u64,
    since: Instant,
}

/// The wallpaper under the page: its picture, size (px) and dim.
pub(super) type WallpaperLayer = (wgpu::TextureView, (u32, u32), f32);

/// A time the capture aid `home-time:` shows instead of now: the hour, and the date if given.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TimeOverride {
    hour: u32,
    date: Option<(i16, u8, u8)>,
}

pub(super) struct StartUi {
    /// The page is shown (in the page's place, over its hidden web view).
    pub open: bool,
    wallpaper: Wallpaper,
    inputs: Option<Inputs>,
    model: Option<StartModel>,
    /// The view this page hid (the active tab's, while it shows the start page).
    pub hidden_view: Option<ViewId>,
    /// The page each view last committed (the engine's word, not the optimistic `Tab::url`),
    /// so a tab that was sent elsewhere keeps showing the start page until the site commits.
    pub engine_urls: HashMap<ViewId, String>,
    handoff: Option<Handoff>,
    /// The minute the clock shows, and the hour the greeting was chosen for.
    time: Option<(u32, u32)>,
    clock: (String, Option<String>),
    greeting: String,
    /// The page opened for the first time today (the greeting says so).
    first_visit: bool,
    blocked: (u64, Option<Instant>),
    shown_view: Option<ViewId>,
    pub stale: bool,
    gpu: bool,
    engine_icons_asked: bool,
    /// What the active start tab's page looked like when the tab overview opened over it: that
    /// tab's card picture (its web view is hidden and has none, the page is a native plane).
    /// Dropped once the overview has gone.
    pub(super) card_snapshots: HashMap<ViewId, Snapshot>,
    /// The background fetch of missing tile icons, if one runs.
    tile_fetch: Option<TileFetch>,
    /// Hosts whose icon was asked for this session (a miss is not asked again before the retry
    /// interval, see `tile_icons`).
    tile_asked: HashSet<String>,
    /// What the view edits: the search text, the sites' page, the gear's popover, the dialog.
    pub(super) query: String,
    page: usize,
    pub(super) panel: bool,
    /// The weather card stays open after a click on the pill.
    pub(super) weather_pinned: bool,
    editor: Option<Editor>,
    /// Each tile's icon and the engine's (kit image ids), looked up when the model changed.
    tile_icons: Vec<Picture>,
    /// Each bookmark tile's icon.
    bookmark_icons: Vec<Picture>,
    engine_icon: Picture,
    /// Pictures registered with the kit.
    images: HashMap<u64, wgpu::TextureView>,
    /// The dark ground of private start pages.
    private_ground: [f32; 4],
    /// A horizontal swipe over the sites so far, and when the next may flip a page.
    swipe: f32,
    swipe_locked_until: Option<Instant>,
    /// Capture aids: the time shown, and the thumbnail the pointer rests on.
    time_override: Option<TimeOverride>,
    hover_aid: Option<usize>,
    /// The note, the weather and the background rotation's bookkeeping.
    pub(super) widgets: super::start_widgets::Widgets,
}

/// A still picture of a start page: the texture is kept alive with its view.
pub(super) struct Snapshot {
    _texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub size: (u32, u32),
}

/// Tile icons being fetched on a thread.
struct TileFetch {
    rx: Receiver<crate::engine_icons::EngineIcon>,
    requested: Vec<String>,
    got: HashSet<String>,
}

impl StartUi {
    /// The gear's panel (with the background thumbnails) shows.
    pub fn is_panel_open(&self) -> bool {
        self.open && self.panel
    }

    pub fn build(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            open: false,
            weather_pinned: false,
            wallpaper: Wallpaper::new(device, queue),
            inputs: None,
            model: None,
            hidden_view: None,
            engine_urls: HashMap::new(),
            handoff: None,
            time: None,
            clock: (String::new(), None),
            greeting: String::new(),
            first_visit: false,
            blocked: (0, None),
            shown_view: None,
            stale: true,
            gpu: false,
            engine_icons_asked: false,
            card_snapshots: HashMap::new(),
            tile_fetch: None,
            tile_asked: HashSet::new(),
            query: String::new(),
            page: 0,
            panel: false,
            editor: None,
            tile_icons: Vec::new(),
            bookmark_icons: Vec::new(),
            engine_icon: None,
            images: HashMap::new(),
            private_ground: [0.0, 0.0, 0.0, 1.0],
            swipe: 0.0,
            swipe_locked_until: None,
            time_override: None,
            hover_aid: None,
            widgets: Default::default(),
        }
    }

    /// How long a new wallpaper fades in over the old one (ms; 0: at once).
    pub fn wallpaper_fade(&mut self, ms: u32) {
        self.wallpaper.set_fade(ms);
    }
}

/// `axion://home/?html=1` always opens the HTML page.
pub(super) fn wants_html(url: &str) -> bool {
    url.split_once('?').is_some_and(|(_, q)| q.split('&').any(|p| p == "html=1"))
}

/// The store's note of the day the start page was last shown.
const LAST_VISIT_META: &str = "home.last_visit_day";

/// `home-time:HH` or `home-time:YYYY-MM-DDTHH`.
fn parse_time_override(text: &str) -> Option<TimeOverride> {
    let (date, hour) = match text.split_once('T') {
        Some((date, hour)) => (Some(date), hour),
        None => (None, text),
    };
    let hour = hour.parse::<u32>().ok().filter(|h| *h < 24)?;
    let date = match date {
        Some(d) => {
            let mut parts = d.split('-');
            let y = parts.next()?.parse::<i16>().ok()?;
            let m = parts.next()?.parse::<u8>().ok().filter(|m| (1..=12).contains(m))?;
            let day = parts.next()?.parse::<u8>().ok().filter(|d| (1..=31).contains(d))?;
            Some((y, m, day))
        }
        None => None,
    };
    Some(TimeOverride { hour, date })
}

impl Browser {
    /// Whether the active tab is showing the start page and `home.native` draws it.
    fn start_home_view(&self) -> Option<ViewId> {
        if !self.config.home.native || self.is_locked() {
            return None;
        }
        let tab = self.tabs.active()?;
        let url = self.start_ui.engine_urls.get(&tab.view).unwrap_or(&tab.url);
        (is_home_url(url) && !wants_html(url)).then_some(tab.view)
    }

    /// Something replaces the page area with a plane of its own (the start page then is not
    /// drawn; its web view stays hidden, and is never drawn either, see [`Self::start_view_hidden`]).
    fn start_covered(&self) -> bool {
        self.overview.is_open() || self.playlist_open()
    }

    /// The active tab's web view is the one hidden under (or instead of) the native page: its
    /// last frame is another page's (the tab navigated here from a site) and is never drawn.
    pub(super) fn start_view_hidden(&self, view: ViewId) -> bool {
        self.start_ui.hidden_view == Some(view)
    }

    /// The native start page is on screen and takes input (no sheet lies over it).
    pub(super) fn start_shown(&self) -> bool {
        self.start_ui.open && !self.any_list_sheet_open()
    }

    /// Every frame: shows or hides the page, keeps its model, clock, pictures and wallpaper
    /// current.
    pub(super) fn update_start_page(&mut self, dt: f32) {
        let home_view = self.start_home_view();
        self.sync_start_view(home_view);
        let visible = home_view.is_some() && !self.start_covered() && !self.is_locked();
        if visible && !self.start_ui.open {
            self.start_ui.open = true;
            self.start_ui.stale = true;
            if self.start_ui.shown_view != home_view {
                self.start_ui.shown_view = home_view;
                self.start_ui.page = 0;
                self.start_ui.query.clear();
            }
            self.start_ui.first_visit = self.note_start_visit();
            self.start_ui.time = None;
            self.start_ui.widgets.reopen();
        } else if !visible && self.start_ui.open {
            self.finish_handoff();
        }
        if !self.start_ui.open {
            return;
        }
        if let Some(view) = home_view {
            self.update_start_model(view);
        }
        self.update_start_clock();
        self.update_start_widgets(home_view);
        self.update_wallpaper(dt);
        self.sync_start_images();
        self.start_hover_aid();
    }

    /// Whether this is the first time today the start page shows (and notes today). Private
    /// tabs keep no note.
    fn note_start_visit(&mut self) -> bool {
        if self.tabs.active().is_some_and(|t| t.private) {
            return false;
        }
        let Some(store) = self.store.as_ref() else { return false };
        let today = jiff::Zoned::now().date().to_string();
        let last = store.meta(LAST_VISIT_META).ok().flatten();
        if last.as_deref() == Some(today.as_str()) {
            return false;
        }
        if let Err(e) = store.set_meta(LAST_VISIT_META, Some(&today)) {
            tracing::debug!("noting the start page visit failed: {e}");
        }
        true
    }

    /// Hides the web view of the start tab while the native page stands in for it, and hands
    /// it back (see [`Handoff`]) when the tab goes elsewhere.
    fn sync_start_view(&mut self, home_view: Option<ViewId>) {
        let current = self.start_ui.hidden_view;
        if current != home_view {
            if let Some(old) = current
                && Some(old) == self.active_view()
                && !self.playlist_open()
            {
                // The tab left the start page for a site: the view shows again, but the native
                // page stays until the site's first frame is there (no flash of the hidden page).
                self.engine.set_hidden(old, false);
                self.engine.resize(old, self.view_size());
                self.engine.set_focus(old, true);
                let serial = self.engine.frame(old).map_or(0, |f| f.serial);
                self.start_ui.handoff = Some(Handoff { view: old, serial, since: Instant::now() });
            }
            if let Some(new) = home_view {
                self.engine.set_focus(new, false);
                self.engine.set_hidden(new, true);
                self.start_ui.handoff = None;
            }
            self.start_ui.hidden_view = home_view;
        }
        let views: std::collections::HashSet<ViewId> =
            self.tabs.all().iter().chain(self.parked.all()).map(|t| t.view).collect();
        self.start_ui.engine_urls.retain(|v, _| views.contains(v));
    }

    /// Closes the page unless a handoff to a site is still waiting for its frame.
    fn finish_handoff(&mut self) {
        if let Some(h) = &self.start_ui.handoff {
            let arrived = self.engine.frame(h.view).is_some_and(|f| f.serial > h.serial);
            let waited =
                h.since.elapsed() >= Duration::from_millis(u64::from(self.config.home.native_handoff_ms));
            let gone = Some(h.view) != self.active_view();
            if !(arrived || waited || gone) {
                return;
            }
        }
        self.start_ui.handoff = None;
        self.close_start_page();
    }

    fn close_start_page(&mut self) {
        let s = &mut self.start_ui;
        s.open = false;
        s.panel = false;
        s.editor = None;
        s.hover_aid = None;
        if self.context_menus.is_open_for(MenuOwner::StartPage) {
            self.context_menus.close();
        }
        // The keyboard leaves the page's widgets (a half-typed query stays with the page).
        if let Some(focused) = self.kit.ui_ref().focused()
            && self.kit.ui_ref().key_path(focused).is_some_and(|p| p.starts_with(start_page::ROOT))
        {
            self.kit.set_focus(None);
        }
    }

    fn update_start_model(&mut self, view: ViewId) {
        let private = self.tabs.active().is_some_and(|t| t.private);
        let interval = Duration::from_secs_f32(self.config.home.stats_refresh_seconds.max(0.0));
        let total = self.shields.total();
        let due = self.start_ui.blocked.1.is_none_or(|at| at.elapsed() >= interval);
        if total != self.start_ui.blocked.0 && due {
            self.start_ui.blocked = (total, Some(Instant::now()));
        }
        if !self.start_ui.gpu {
            // The thumbnails are textures from the home page's thumbnail thread.
            self.start_ui.gpu = true;
            self.home.set_gpu(crate::home::Textures::new(self.device.clone(), self.queue.clone()));
        }
        if !std::mem::replace(&mut self.start_ui.engine_icons_asked, true) {
            self.fetch_engine_icons();
        }
        let name = self.account().map(|a| a.name.clone()).unwrap_or_default();
        let inputs = Inputs {
            view,
            home: self.config.home.clone(),
            search_url: self.config.general.search_url.clone(),
            name,
            private,
            accent: self.config.appearance.accent,
            language: axion_i18n::generation(),
            icons: self.home.icons_version(),
            favicons: self.favicons.generation(),
            backgrounds: self.home.backgrounds_generation(),
            blocked: self.start_ui.blocked.0,
            add_error: self.home.add_error().map(str::to_owned),
        };
        let stale = std::mem::take(&mut self.start_ui.stale);
        if !stale && self.start_ui.inputs.as_ref() == Some(&inputs) {
            return;
        }
        let store = if private { None } else { self.store.as_ref() };
        let model: StartModel =
            self.home.start_model(&self.config, store, inputs.blocked, &inputs.name, private);
        if private {
            self.start_ui.private_ground = axion_ui::Theme::new(&self.config, true).color(Paint::Ground);
        }
        // The pictures: each tile's site icon and the engine's.
        let mut views = Vec::new();
        self.start_ui.tile_icons = model
            .sites
            .sites
            .iter()
            .map(|site| {
                let (view, (w, h)) = self.favicons.get_site(&site.url)?;
                let id = start_page::tile_image(&site.url);
                views.push((id, view));
                Some((id, [w as f32, h as f32]))
            })
            .collect();
        self.start_ui.bookmark_icons = model
            .bookmarks
            .bookmarks
            .iter()
            .map(|site| {
                let (view, (w, h)) = self.favicons.get_site(&site.url)?;
                let id = start_page::tile_image(&site.url);
                views.push((id, view));
                Some((id, [w as f32, h as f32]))
            })
            .collect();
        let host = model.search.icon_host().to_owned();
        self.start_ui.engine_icon = (!host.is_empty())
            .then(|| self.favicons.get(&format!("https://{host}/")))
            .flatten()
            .map(|(view, (w, h))| {
                let id = start_page::engine_image(&host);
                views.push((id, view));
                (id, [w as f32, h as f32])
            });
        for (id, view) in views {
            self.register_start_image(id, view);
        }
        let pages = start_page::SitesLayout::new(
            &model,
            &self.config.controls.start_page,
            self.config.controls.start_page.sites_width,
        )
        .pages;
        self.start_ui.page = self.start_ui.page.min(pages.saturating_sub(1));
        self.start_ui.model = Some(model);
        self.start_ui.time = None;
        self.start_ui.inputs = Some(inputs);
        self.schedule_tile_icons();
    }

    /// Hands a picture to the kit (again only when it changed).
    fn register_start_image(&mut self, id: u64, view: wgpu::TextureView) {
        if self.start_ui.images.get(&id) != Some(&view) {
            // Site icons and thumbnails hold sRGB-encoded values in a linear format.
            self.kit.set_image(id, view.clone(), false);
            self.start_ui.images.insert(id, view);
        }
    }

    /// The background thumbnails that are ready go to the kit (they arrive from the thumbnail
    /// thread).
    fn sync_start_images(&mut self) {
        let Some(model) = &self.start_ui.model else { return };
        let ready: Vec<(u64, wgpu::TextureView)> = model
            .background
            .list
            .iter()
            .filter_map(|e| {
                let (view, _) = self.home.thumbnail(&e.name).flatten()?;
                Some((start_page::thumb_image(&e.name), view))
            })
            .collect();
        for (id, view) in ready {
            self.register_start_image(id, view);
        }
    }

    /// The thumbnails as the view shows them.
    pub(super) fn start_thumbs(&self) -> Vec<Picture> {
        let Some(model) = &self.start_ui.model else { return Vec::new() };
        model
            .background
            .list
            .iter()
            .map(|e| {
                let id = start_page::thumb_image(&e.name);
                let (_, (w, h)) = self.home.thumbnail(&e.name).flatten()?;
                self.start_ui.images.contains_key(&id).then_some((id, [w as f32, h as f32]))
            })
            .collect()
    }

    /// The hosts of the tiles that show a letter because no icon is cached for them.
    fn sites_without_icon(&self) -> Vec<String> {
        let Some(model) = &self.start_ui.model else { return Vec::new() };
        let sites = model.sites.show.then_some((&model.sites.sites, &self.start_ui.tile_icons));
        let bookmarks =
            model.bookmarks.show.then_some((&model.bookmarks.bookmarks, &self.start_ui.bookmark_icons));
        let mut hosts: Vec<String> = Vec::new();
        for (list, icons) in sites.into_iter().chain(bookmarks) {
            for (site, icon) in list.iter().zip(icons) {
                let host = crate::url::display_host(&site.url);
                if icon.is_none() && !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
        }
        hosts
    }

    /// Fetches the icons of the tiles that show a letter because no cache has theirs: off the UI
    /// thread, for hosts on a direct route only (a routed site's icon arrives when it is
    /// visited: a request from here must not bypass the connection), and not again before the
    /// retry interval after a miss.
    fn schedule_tile_icons(&mut self) {
        let cfg = &self.config.home;
        if !cfg.fetch_missing_site_icons || self.start_ui.tile_fetch.is_some() {
            return;
        }
        let Some(dir) = self.favicons.dir().map(std::path::Path::to_path_buf) else { return };
        let missing: Vec<String> = self
            .sites_without_icon()
            .into_iter()
            .filter(|host| {
                self.net.borrow().route_of(&self.config, &format!("https://{host}/"), false).is_direct()
            })
            .collect();
        let retry = Duration::from_secs(u64::from(cfg.site_icon_retry_hours) * 3600);
        let hosts = crate::tile_icons::hosts_to_fetch(
            &missing,
            &self.start_ui.tile_asked,
            |host| crate::tile_icons::noted_at(&dir, host),
            SystemTime::now(),
            retry,
            cfg.site_icon_fetch_limit as usize,
        );
        if hosts.is_empty() {
            return;
        }
        tracing::debug!("fetching tile icons for {hosts:?}");
        self.start_ui.tile_asked.extend(hosts.iter().cloned());
        let rx = crate::engine_icons::fetch(hosts.clone());
        self.start_ui.tile_fetch = Some(TileFetch { rx, requested: hosts, got: HashSet::new() });
    }

    /// Tile icons that arrived: cached like any site's and shown at once; hosts that gave none
    /// are noted as misses when the fetch ends.
    pub(super) fn take_tile_icons(&mut self) {
        let Some(fetch) = &mut self.start_ui.tile_fetch else { return };
        let mut arrived = Vec::new();
        let mut finished = false;
        loop {
            match fetch.rx.try_recv() {
                Ok(icon) => arrived.push(icon),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        for icon in &arrived {
            self.favicons.insert(&icon.site, &icon.url, icon.width, icon.height, &icon.rgba, true);
            fetch.got.insert(crate::url::display_host(&icon.site));
        }
        if !arrived.is_empty() {
            self.home.icons_changed();
        }
        if !finished {
            return;
        }
        if let (Some(fetch), Some(dir)) = (self.start_ui.tile_fetch.take(), self.favicons.dir()) {
            for host in fetch.requested.iter().filter(|h| !fetch.got.contains(*h)) {
                crate::tile_icons::note_miss(dir, host);
            }
        }
        self.schedule_tile_icons();
    }

    /// The clock's text and the greeting, again when the minute (or the hour) changes.
    fn update_start_clock(&mut self) {
        let now = jiff::Zoned::now();
        let o = self.start_ui.time_override;
        let hour = o.map_or(now.hour() as u32, |o| o.hour);
        let minute = if o.is_some() { 0 } else { now.minute() as u32 };
        if self.start_ui.time == Some((hour, minute)) {
            return;
        }
        self.start_ui.time = Some((hour, minute));
        let Some(model) = &self.start_ui.model else { return };
        let (digits, mark) = crate::home::clock_text(hour, minute, model.clock_24h);
        self.start_ui.clock = (digits, mark.map(str::to_owned));
        let date = now.date();
        let (year, month, day, weekday) = match o.and_then(|o| o.date) {
            Some((y, m, d)) => {
                let weekday = jiff::civil::Date::new(y, m as i8, d as i8)
                    .map_or(date.weekday(), |d| d.weekday())
                    .to_monday_one_offset() as u8;
                (y, m, d, weekday)
            }
            None => (
                date.year(),
                date.month() as u8,
                date.day() as u8,
                date.weekday().to_monday_one_offset() as u8,
            ),
        };
        let facts = GreetingFacts {
            year,
            month,
            day,
            hour,
            weekday,
            first_visit: self.start_ui.first_visit,
            variety: model.greeting_variety,
        };
        self.start_ui.greeting = crate::home::choose_greeting(&facts).text(&model.greeting_name);
    }

    /// Asks for the selected wallpaper, takes what was baked, plays an animated one.
    fn update_wallpaper(&mut self, dt: f32) {
        let model = self.start_ui.model.as_ref();
        let selected = model.and_then(|m| m.background.selected.clone());
        let (blur, live) = model.map_or((0.0, false), |m| (m.background.blur, m.background.live));
        let animated_kind = selected.as_ref().is_some_and(|e| e.kind == crate::home::Kind::Animated);
        match selected.and_then(|e| self.home.background_files(&e.name).map(|f| (e.name, e.kind, f))) {
            Some((name, kind, (source, thumb))) => {
                let rect = self.page_rect();
                let edge = start_wallpaper::edge_for(self.logical_size().max_element() * self.scale());
                let key = start_wallpaper::Key {
                    name,
                    blur: (blur * 10.0).round() as u32,
                    edge,
                    animated: kind == crate::home::Kind::Animated,
                };
                let limits = start_wallpaper::AnimationLimits {
                    max_edge: self.config.home.animated_wallpaper_max_edge.max(64),
                    max_bytes: u64::from(self.config.home.animated_wallpaper_max_mb) * 1024 * 1024,
                };
                self.start_ui.wallpaper.request(key, source, thumb, (rect.size.x, rect.size.y), limits);
            }
            None => self.start_ui.wallpaper.clear(),
        }
        self.start_ui.wallpaper.poll();
        // Playback priority 1: a wallpaper that moves pauses while anything plays media.
        let media_playing = self.tabs.all().iter().chain(self.parked.all()).any(|t| t.playing_media)
            || self.playlist.playback.is_some()
            || self.pip.as_ref().is_some_and(|p| p.is_active());
        let play = start_wallpaper::should_play(start_wallpaper::PlayInputs {
            live: live && animated_kind,
            // A minimized window pauses it (capture runs are minimized on purpose: they play).
            shown: self.start_ui.open
                && (self.capture.is_some() || !self.window.is_minimized().unwrap_or(false)),
            media_playing,
            frozen: false,
        });
        self.start_ui.wallpaper.set_playing(play);
        self.start_ui.wallpaper.advance(Duration::from_secs_f32(dt.clamp(0.0, 0.25)));
        // A new picture fades in over the old one: frames until it is there.
        if self.start_ui.wallpaper.step_fade(dt.clamp(0.0, 0.25) * 1000.0) {
            self.request_redraw();
        }
    }

    /// The colour under the start page: the chrome's ground, or the dark one in private tabs.
    pub(super) fn start_ground(&self) -> [f32; 4] {
        if self.start_ui.model.as_ref().is_some_and(|m| m.private) {
            self.start_ui.private_ground
        } else {
            self.ui.theme().color(Paint::Ground)
        }
    }

    /// What the compositor draws under the page's kit widgets: the ground, and over it the
    /// wallpaper (cover-fitted, with the page card's corners) and its dim. `None` while the page
    /// is not shown.
    pub(super) fn start_backdrop(&self) -> Option<([f32; 4], Option<WallpaperLayer>)> {
        if !self.start_ui.open {
            return None;
        }
        let picture = self.start_ui.wallpaper.view().map(|(view, size)| {
            let private = self.start_ui.model.as_ref().is_some_and(|m| m.private);
            let dim = start_wallpaper::scrim(&self.config.home, self.start_ui.wallpaper.luma(), private);
            (view.clone(), size, dim)
        });
        Some((self.start_ground(), picture))
    }

    /// The picture fading out under the wallpaper and the new one's opacity, while a new
    /// background fades in.
    pub(super) fn start_wallpaper_crossfade(&self) -> Option<(wgpu::TextureView, (u32, u32), f32)> {
        self.start_ui.wallpaper.crossfade().map(|(view, size, alpha)| (view.clone(), size, alpha))
    }

    /// The start tab `view`'s card in the overview: its page as the overview found it (exactly
    /// the page's shape), else the wallpaper. The flag tells the wallpaper, which has the
    /// picture's own shape and is cover-cropped to the card.
    pub(super) fn start_card_picture(&self, view: ViewId) -> Option<(wgpu::TextureView, (u32, u32), bool)> {
        if let Some(s) = self.start_ui.card_snapshots.get(&view) {
            return Some((s.view.clone(), s.size, false));
        }
        let (view, size) = self.start_ui.wallpaper.view()?;
        Some((view.clone(), size, true))
    }

    /// Before the overview covers the start page: keeps a picture of the page as it is on screen
    /// (wallpaper, clock, search, sites), so its card zooms like a web page and its content does
    /// not vanish when the native page is hidden. Nothing when a sheet lies over the page, or
    /// while the overview is still zooming back into the page (the frame shows the overview).
    pub(super) fn snapshot_start_page(&mut self) {
        let Some(view) = self.start_home_view() else { return };
        if !self.start_ui.open || !self.start_shown() || self.overview.is_open() {
            return;
        }
        let rect = self.page_rect();
        let s = self.scale();
        let region = axion_compositor::Rect { origin: rect.origin * s, size: rect.size * s };
        if let Some((texture, size)) = self.compositor.copy_region(region) {
            let picture =
                Snapshot { view: texture.create_view(&Default::default()), _texture: texture, size };
            self.start_ui.card_snapshots.insert(view, picture);
        }
    }

    /// What the kit view shows (see `screens::start_page::state`).
    pub(super) fn start_view_state(&self) -> start_page::State {
        let s = &self.start_ui;
        if !s.open {
            return start_page::State::default();
        }
        let private = s.model.as_ref().is_some_and(|m| m.private);
        start_page::State {
            area: Some(self.page_rect()),
            model: s.model.clone(),
            clock: s.clock.clone(),
            greeting: s.greeting.clone(),
            over_picture: private || s.wallpaper.view().is_some(),
            query: s.query.clone(),
            voice: self.voice_button(crate::voice::Target::Start),
            page: s.page,
            panel: s.panel,
            editor: s.editor.clone(),
            tile_icons: s.tile_icons.clone(),
            bookmark_icons: s.bookmark_icons.clone(),
            engine_icon: s.engine_icon,
            thumbs: self.start_thumbs(),
            ground: self.ui.theme().color(Paint::Ground),
            note: s.widgets.note.clone(),
            weather: s.widgets.weather_view.clone(),
            weather_pinned: s.weather_pinned,
            city: s.widgets.city.shown.clone(),
        }
    }

    /// What the view edited in a kit frame: the search text, the popover, the dialog's fields.
    pub(super) fn start_after_kit(&mut self, s: &start_page::State) {
        if !self.start_ui.open || s.area.is_none() {
            return;
        }
        self.start_ui.query.clone_from(&s.query);
        self.start_ui.panel = s.panel;
        self.start_ui.widgets.edited(&s.note);
        self.start_ui.weather_pinned = s.weather_pinned;
        if self.city_edited(&s.city.text) {
            self.kit.invalidate();
        }
        if let (Some(mine), Some(theirs)) = (&mut self.start_ui.editor, &s.editor) {
            mine.name.clone_from(&theirs.name);
            mine.url.clone_from(&theirs.url);
        }
    }

    // ---- commands ----

    /// Runs a command of the start page on the active tab (what the HTML page's messages do).
    pub(super) fn start_command(&mut self, command: HomeCommand) {
        let Some(tab) = self.tabs.active() else { return };
        let (view, private) = (tab.view, tab.private);
        let mut scratch = self.config.clone();
        let (config, store) =
            if private { (&mut scratch, None) } else { (&mut self.config, self.store.as_ref()) };
        let action = self.home.apply(command, config, store);
        self.home_action(view, private, action);
    }

    fn start_site(&self, i: usize) -> Option<crate::home::Site> {
        self.start_ui.model.as_ref().and_then(|m| m.sites.sites.get(i)).cloned()
    }

    fn start_bookmark(&self, i: usize) -> Option<crate::home::Site> {
        self.start_ui.model.as_ref().and_then(|m| m.bookmarks.bookmarks.get(i)).cloned()
    }

    /// Opens the edit dialog for the bookmark at `url` (its tile menu's "Edit…").
    pub(super) fn start_bookmark_edit(&mut self, url: &str) {
        let Some(site) =
            self.start_ui.model.as_ref().and_then(|m| m.bookmarks.bookmarks.iter().find(|s| s.url == url))
        else {
            return;
        };
        let (name, url) = (site.title.clone(), site.url.clone());
        self.start_ui.panel = false;
        self.start_ui.editor = Some(Editor { old: url.clone(), name, url, bookmark: true });
        self.kit.invalidate();
    }

    /// What a widget of the page asked for.
    pub(super) fn start_message(&mut self, msg: StartMsg) {
        match msg {
            StartMsg::Engine => self.start_engine_menu(),
            StartMsg::Voice => self.voice_toggle(crate::voice::Target::Start),
            StartMsg::Search => {
                let text = std::mem::take(&mut self.start_ui.query);
                if !text.trim().is_empty() {
                    self.start_command(HomeCommand::Go(text));
                }
            }
            StartMsg::Open(i, background) => {
                if let Some(site) = self.start_site(i) {
                    if background {
                        self.start_open_background(&site.url);
                    } else {
                        self.navigate_to(site.url);
                    }
                }
            }
            StartMsg::TileMenu(i, at) => {
                if let Some(site) = self.start_site(i) {
                    let target = crate::context_registry::Target::Tile { url: site.url, pinned: site.pinned };
                    self.open_registry_menu(target, at);
                }
            }
            StartMsg::BookmarkOpen(i, background) => {
                if let Some(site) = self.start_bookmark(i) {
                    if background {
                        self.start_open_background(&site.url);
                    } else {
                        self.navigate_to(site.url);
                    }
                }
            }
            StartMsg::BookmarkMenu(i, at) => {
                if let Some(site) = self.start_bookmark(i) {
                    self.open_registry_menu(
                        crate::context_registry::Target::BookmarkTile { url: site.url },
                        at,
                    );
                }
            }
            StartMsg::BookmarkEdit(i) => {
                if let Some(site) = self.start_bookmark(i) {
                    self.start_bookmark_edit(&site.url);
                }
            }
            StartMsg::BookmarkRemove(i) => {
                if let Some(site) = self.start_bookmark(i) {
                    self.start_command(HomeCommand::Bookmark(BookmarkEdit::Remove { url: site.url }));
                }
            }
            StartMsg::Pin(i) => {
                if let Some(site) = self.start_site(i) {
                    let url = site.url;
                    self.start_command(HomeCommand::Site(if site.pinned {
                        SiteEdit::Unpin { url }
                    } else {
                        SiteEdit::Pin { url, title: site.title }
                    }));
                }
            }
            StartMsg::Edit(i) => {
                if let Some(site) = self.start_site(i) {
                    self.start_ui.panel = false;
                    self.start_ui.editor = Some(Editor {
                        old: site.url.clone(),
                        name: site.title,
                        url: site.url,
                        bookmark: false,
                    });
                }
            }
            StartMsg::Remove(i) => {
                if let Some(site) = self.start_site(i) {
                    self.start_command(HomeCommand::Site(SiteEdit::Remove { url: site.url }));
                }
            }
            StartMsg::AddSite => {
                self.start_ui.panel = false;
                self.start_ui.editor = Some(Editor::default());
            }
            StartMsg::Page(p) => self.start_ui.page = p,
            StartMsg::CityPick(i) => self.city_pick(i),
            StartMsg::CitySubmit => self.city_submit(),
            StartMsg::OpenPanel => self.start_ui.panel = true,
            StartMsg::Widget(widget, on) => self.start_command(HomeCommand::Widget(widget, on)),
            StartMsg::Format(format) => self.start_command(HomeCommand::ClockFormat(format)),
            StartMsg::Restore => self.start_command(HomeCommand::Site(SiteEdit::Restore)),
            StartMsg::MoreSettings => {
                self.start_ui.panel = false;
                self.start_command(HomeCommand::OpenSettings);
            }
            StartMsg::ChooseBackground => self.start_command(HomeCommand::ChooseBackground),
            StartMsg::SelectRandom => {
                self.start_command(HomeCommand::SelectBackground(crate::home::landscapes::RANDOM.to_owned()))
            }
            StartMsg::SelectBackground(index) => {
                let name = match index {
                    None => Some(String::new()),
                    Some(i) => self.start_background_name(i),
                };
                if let Some(name) = name {
                    self.start_command(HomeCommand::SelectBackground(name));
                }
            }
            StartMsg::RemoveBackground(i) => {
                if let Some(name) = self.start_background_name(i) {
                    self.start_command(HomeCommand::RemoveBackground(name));
                }
            }
            StartMsg::Dim(dim) => {
                self.start_command(HomeCommand::BackgroundLook { dim: Some(dim), blur: None })
            }
            StartMsg::Blur(blur) => {
                self.start_command(HomeCommand::BackgroundLook { dim: None, blur: Some(blur) })
            }
            StartMsg::EditorSave => {
                if let Some(e) = self.start_ui.editor.clone() {
                    let (url, title) = (e.url.trim().to_owned(), e.name.trim().to_owned());
                    if !url.is_empty() {
                        self.start_command(if e.bookmark {
                            HomeCommand::Bookmark(BookmarkEdit::Edit { old: e.old, url, title })
                        } else {
                            HomeCommand::Site(SiteEdit::Edit { old: e.old, url, title })
                        });
                        self.start_ui.editor = None;
                    }
                }
            }
            StartMsg::EditorCancel => self.start_ui.editor = None,
            StartMsg::NoteEnter(i) => {
                let max = self.config.home.notes_max_lines.max(1) as usize;
                self.start_ui.widgets.note_enter(i, max);
            }
            StartMsg::NoteClear => self.start_ui.widgets.note_clear(),
        }
    }

    fn start_background_name(&self, i: usize) -> Option<String> {
        self.start_ui.model.as_ref().and_then(|m| m.background.list.get(i)).map(|e| e.name.clone())
    }

    /// The engine menu under the engine button (a second click closes it).
    fn start_engine_menu(&mut self) {
        if self.context_menus.is_open_for(MenuOwner::StartPage) {
            self.context_menus.close();
            return;
        }
        self.start_ui.panel = false;
        let Some(model) = &self.start_ui.model else { return };
        let items: Vec<MenuItem> = model
            .search
            .engines
            .iter()
            .enumerate()
            .map(|(i, e)| {
                MenuItem::new(axion_compositor::Icon::Globe, e.name, MenuAction::StartEngine(i))
                    .checked(model.search.current == Some(i))
            })
            .collect();
        let r = self.kit_rect_of(start_page::ENGINE);
        let anchor = Rect::new(r.x, r.y, r.w, r.h);
        self.context_menus.open(MenuAnchor::Below(anchor), items, MenuOwner::StartPage);
    }

    /// A tile opened in a new background tab (Ctrl+click, middle click).
    fn start_open_background(&mut self, url: &str) {
        if let Err(e) = self.open_tab(url, false) {
            tracing::error!("opening {url} failed: {e:#}");
        }
    }

    /// Esc: closes the dialog, the engine menu or the popover, or takes the keyboard from the
    /// page. Returns whether it did any.
    pub(super) fn start_escape(&mut self) -> bool {
        if !self.start_shown() {
            return false;
        }
        if self.start_ui.editor.is_some() {
            self.start_ui.editor = None;
        } else if self.context_menus.is_open_for(MenuOwner::StartPage) {
            self.context_menus.close();
        } else if self.start_ui.panel {
            self.start_ui.panel = false;
        } else {
            return false;
        }
        self.kit.invalidate();
        true
    }

    /// A horizontal swipe over the top sites flips a page. Returns whether it was used.
    pub(super) fn start_wheel(&mut self, p: Vec2, delta: Vec2) -> bool {
        if !self.start_shown() || delta.x.abs() <= delta.y.abs() {
            return false;
        }
        let r = self.kit_rect_of(start_page::SITES);
        if !(p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h) {
            return false;
        }
        let Some(model) = &self.start_ui.model else { return false };
        let t = &self.config.controls.start_page;
        let pages = start_page::SitesLayout::new(model, t, r.w.max(t.face)).pages;
        if pages < 2 {
            return false;
        }
        let now = Instant::now();
        if self.start_ui.swipe_locked_until.is_some_and(|t| now < t) {
            return true;
        }
        self.start_ui.swipe += delta.x;
        if self.start_ui.swipe.abs() > self.config.home.top_sites_swipe_px {
            let forward = self.start_ui.swipe < 0.0;
            self.start_ui.swipe = 0.0;
            self.start_ui.swipe_locked_until =
                Some(now + Duration::from_millis(u64::from(self.config.home.top_sites_swipe_lock_ms)));
            let page = self.start_ui.page;
            self.start_ui.page = if forward { (page + 1).min(pages - 1) } else { page.saturating_sub(1) };
        }
        true
    }

    /// Keys for the page while no kit widget has the keyboard: Tab goes to the search field, a
    /// typed character starts a search with it. Returns whether the key was used.
    pub(super) fn start_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        if !self.start_shown()
            || !event.state.is_pressed()
            || self.start_ui.editor.is_some()
            || self.kit.ui_ref().focused().is_some()
            || self.ui.focused().is_some()
        {
            return false;
        }
        let Some(model) = &self.start_ui.model else { return false };
        if !model.search.show {
            return false;
        }
        let tab = input::key(event) == Some(Key::Named("Tab".into()));
        let typed = matches!(input::key(event), Some(Key::Char(_)))
            && !self.modifiers.ctrl
            && !self.modifiers.alt
            && !self.modifiers.logo
            && event.text.as_ref().is_some_and(|t| !t.chars().all(char::is_control));
        if !tab && !typed {
            return false;
        }
        self.kit.set_focus(Some(KitUi::<ScreenMsg>::key_for(start_page::SEARCH)));
        if typed && let Some(chord) = crate::input::chord(event, self.modifiers) {
            self.kit.key(chord, true, event.text.as_deref());
        }
        self.idle_redraw_at = None;
        true
    }

    /// Arrow keys move the keyboard between the tiles (a key no kit widget used). Returns
    /// whether it did.
    pub(super) fn start_kit_key(&mut self, chord: &axion_config::Chord) -> bool {
        if !self.start_shown() || chord.modifiers != Default::default() {
            return false;
        }
        let axion_config::Key::Named(name) = &chord.key else { return false };
        if name == "Escape" {
            if self.start_escape() {
                return true;
            }
            // Esc in the search field takes the keyboard from the page.
            let ui = self.kit.ui_ref();
            let in_page =
                ui.focused().and_then(|k| ui.key_path(k)).is_some_and(|p| p.starts_with(start_page::ROOT));
            if in_page {
                self.kit.set_focus(None);
            }
            return in_page;
        }
        let (dx, dy): (i64, i64) = match name.as_str() {
            "Left" => (-1, 0),
            "Right" => (1, 0),
            "Up" => (0, -1),
            "Down" => (0, 1),
            _ => return false,
        };
        let Some(focused) = self.kit.ui_ref().focused() else { return false };
        let Some(path) = self.kit.ui_ref().key_path(focused) else { return false };
        let Some(index) = tile_of(&path) else { return false };
        let Some(model) = &self.start_ui.model else { return false };
        let t = &self.config.controls.start_page;
        let width = self.kit_rect_of(start_page::SITES).w.max(t.face);
        let layout = start_page::SitesLayout::new(model, t, width);
        let sites = model.sites.sites.len() as i64;
        let next = (index as i64 + dx + dy * layout.columns as i64).clamp(0, (sites - 1).max(0)) as usize;
        if next == index {
            return true;
        }
        self.start_ui.page = next / layout.per_page.max(1);
        let row = (next % layout.per_page.max(1)) / layout.columns.max(1);
        let path = format!("{}/grid/row-{row}/tile-{next}/face", start_page::SITES);
        self.kit_focus_after_build = Some(path);
        self.kit.invalidate();
        true
    }

    /// Capture aid `start-hover-thumb:N`: the pointer rests on background thumbnail N.
    fn start_hover_aid(&mut self) {
        let Some(n) = self.start_ui.hover_aid else { return };
        let suffix = format!("/thumb-{n}");
        let ui = self.kit.ui_ref();
        let Some(rect) = ui
            .key_paths()
            .into_iter()
            .find(|p| p.starts_with(start_page::PANEL) && p.ends_with(&suffix))
            .and_then(|p| ui.rect_of(KitUi::<ScreenMsg>::key_for(&p)))
        else {
            self.kit.invalidate();
            return;
        };
        let p = Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        if self.kit.ui_ref().pointer() != Some([p.x, p.y]) {
            self.kit.pointer_moved(p, true);
        }
    }

    /// Capture aids (`--open=…`): `start-panel`, `start-edit`, `start-engine`, `start-focus`,
    /// `start-page-next`, `start-seed:N` (N visited sites in the throwaway profile), `start-seed-bookmarks:N[:S]`,
    /// `start-hover-thumb:N`, `start-do:NAME`, and `home-time:HH` / `home-time:YYYY-MM-DDTHH`
    /// (the clock and greeting at that time).
    pub(super) fn start_aid(&mut self, aid: &str) -> bool {
        tracing::info!(aid, shown = self.start_shown(), "start page aid");
        match aid {
            "start-panel" => self.start_ui.panel = true,
            // Shows built-in landscape N (counting from 0) instead of the random pick.
            pin if pin.starts_with("wallpaper:") => {
                self.home.pin_landscape(pin["wallpaper:".len()..].parse().ok());
                self.start_ui.stale = true;
            }
            "start-edit" => self.start_message(StartMsg::AddSite),
            "start-engine" => self.start_message(StartMsg::Engine),
            "start-focus" => self.kit.set_focus(Some(KitUi::<ScreenMsg>::key_for(start_page::SEARCH))),
            "start-page-next" => self.start_ui.page += 1,
            time if time.starts_with("home-time:") => {
                self.start_ui.time_override = parse_time_override(&time["home-time:".len()..]);
                self.start_ui.time = None;
            }
            hover if hover.starts_with("start-hover-thumb:") => {
                self.start_ui.panel = true;
                self.start_ui.hover_aid = hover["start-hover-thumb:".len()..].parse().ok();
            }
            seed if seed.starts_with("start-seed:") && std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                let n = seed["start-seed:".len()..].parse::<usize>().unwrap_or(0);
                if let Some(store) = self.store.as_ref() {
                    let now = unix_now();
                    for i in 0..n {
                        let url = format!("https://site{i}.example/");
                        for _ in 0..(n - i) {
                            let _ = store.record_visit(&url, &format!("Site {i}"), now);
                        }
                    }
                }
                self.start_ui.stale = true;
            }
            // `start-seed-bookmarks:N`: N bookmarks; the first ones are visited most.
            seed if seed.starts_with("start-seed-bookmarks:")
                && std::env::var_os("AXION_PROFILE_DIR").is_some() =>
            {
                // `start-seed-bookmarks:N[:S]`: also S visited sites (steps of one `--open` list
                // need the page to redraw between them, which a static page does not).
                let mut parts = seed["start-seed-bookmarks:".len()..].split(':');
                let n = parts.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                let sites = parts.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                if let Some(store) = self.store.as_ref() {
                    let now = unix_now();
                    for i in 0..sites {
                        let url = format!("https://site{i}.example/");
                        for _ in 0..(sites - i) {
                            let _ = store.record_visit(&url, &format!("Site {i}"), now);
                        }
                    }
                    for i in 0..n {
                        let url = format!("https://mark{i}.example/");
                        let _ = store.add_bookmark(&url, &format!("Mark {i}"), now - i as i64);
                        for _ in 0..n.saturating_sub(i + 3) {
                            let _ = store.record_visit(&url, &format!("Mark {i}"), now);
                        }
                    }
                }
                self.bookmarks_changed = true;
                self.start_ui.stale = true;
            }
            // Capture aid: both widgets on, a note in the store and a forecast of Berlin.
            "start-widgets" if std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                use crate::home::weather::{Day, Forecast, Kind};
                self.config.home.show_notes = true;
                self.config.home.show_weather = true;
                self.config.home.weather_city = "Berlin".into();
                if let Some(store) = self.store.as_ref() {
                    let body = "Call the dentist\nBuy oat milk\nBook the train to Hamburg";
                    let _ = store.set_note(1, "This week", body, unix_now());
                }
                let day = |date: &str, kind, min, max| Day { date: date.into(), min, max, kind };
                self.start_ui.widgets.seed(Forecast {
                    place: "Berlin, Germany".into(),
                    now: 4.2,
                    feels: 2.1,
                    low: -1.0,
                    high: 5.0,
                    kind: Kind::PartlyCloudy,
                    days: vec![
                        day("2026-12-14", Kind::Rain, 1.0, 5.0),
                        day("2026-12-15", Kind::Snow, -2.0, 1.0),
                        day("2026-12-16", Kind::Clear, -3.0, 4.0),
                    ],
                });
                self.start_ui.stale = true;
            }
            weather
                if weather.starts_with("start-weather:")
                    && std::env::var_os("AXION_PROFILE_DIR").is_some() =>
            {
                if !self.weather_aid(&weather["start-weather:".len()..]) {
                    return false;
                }
            }
            "start-pin-first" => self.start_message(StartMsg::Pin(0)),
            // `start-do:KIND:N` runs a page action as a click on it would (hover buttons and
            // popover controls have no real click aid): pin, edit, remove, dot, tile, bedit, bremove (the bookmark tiles').
            act if act.starts_with("start-do:") => {
                let mut parts = act["start-do:".len()..].split(':');
                let (kind, n) = (
                    parts.next().unwrap_or(""),
                    parts.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0),
                );
                let msg = match kind {
                    "pin" => StartMsg::Pin(n),
                    "edit" => StartMsg::Edit(n),
                    "remove" => StartMsg::Remove(n),
                    "dot" => StartMsg::Page(n),
                    "tile" => StartMsg::Open(n, false),
                    "bedit" => StartMsg::BookmarkEdit(n),
                    "bremove" => StartMsg::BookmarkRemove(n),
                    "restore" => StartMsg::Restore,
                    "save" => StartMsg::EditorSave,
                    "widget" => {
                        let on = parts.next() == Some("1");
                        let widget = match n {
                            0 => HomeWidget::Clock,
                            1 => HomeWidget::Greeting,
                            2 => HomeWidget::Search,
                            3 => HomeWidget::TopSites,
                            5 => HomeWidget::Bookmarks,
                            6 => HomeWidget::Notes,
                            7 => HomeWidget::Weather,
                            _ => HomeWidget::Stats,
                        };
                        StartMsg::Widget(widget, on)
                    }
                    "dim" => StartMsg::Dim(n as f32 / 10.0),
                    "blur" => StartMsg::Blur(n as f32),
                    _ => return false,
                };
                self.start_message(msg);
            }
            "start-clock-off" => self.start_message(StartMsg::Widget(HomeWidget::Clock, false)),
            _ => return false,
        }
        self.kit.invalidate();
        true
    }
}

/// The site index of a tile's face path (`…/tile-N/face`).
fn tile_of(path: &str) -> Option<usize> {
    let rest = path.strip_prefix(start_page::SITES)?;
    let face = rest.strip_suffix("/face")?;
    face.rsplit('/').next()?.strip_prefix("tile-")?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_escape_hatch() {
        assert!(wants_html("axion://home/?html=1"));
        assert!(wants_html("axion://home/?a=2&html=1"));
        assert!(!wants_html("axion://home/"));
        assert!(!wants_html("axion://home/?panel=1"));
    }

    #[test]
    fn time_override_aid() {
        assert_eq!(parse_time_override("7"), Some(TimeOverride { hour: 7, date: None }));
        assert_eq!(
            parse_time_override("2026-12-24T18"),
            Some(TimeOverride { hour: 18, date: Some((2026, 12, 24)) })
        );
        assert_eq!(parse_time_override("25"), None);
        assert_eq!(parse_time_override("2026-13-01T10"), None);
    }

    #[test]
    fn tile_paths() {
        assert_eq!(tile_of("start/main/lists/sites/grid/row-1/tile-7/face"), Some(7));
        assert_eq!(tile_of("start/main/lists/sites/grid/row-0/add/face"), None);
        assert_eq!(tile_of("start/main/search"), None);
    }
}

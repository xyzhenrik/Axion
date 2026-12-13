//! The browser's side of Axion Playlist: the Add button and its popover, saving videos with
//! their thumbnails, downloads, the Playlist page and its player, and the saved positions.
//! The model is `playlist`, the page `screens::playlist_page`, the popover
//! `screens::popovers::playlist`.

use std::collections::HashMap;

use axion_config::PlaylistSort;
use axion_engine::{DownloadInfo, DownloadState, MediaViewOptions, ResourceKind, ResourceRequest};
use axion_media::{
    Action as MediaAction, Capture, Command as MediaCommand, MediaSource, PageMedia, Sniffed, format_time,
};
use axion_store::{PlaylistItem, dl};

use super::*;
use crate::media_view;
use axion_i18n::{tr, tr_fmt, tr_mark};

use super::screens::playlist_page::{self as page, Msg as PageAction, Player as PlayerView};
use super::screens::popovers::{Kind as PopoverKind, PlaylistAction as AddAction, VideoInfo};
use crate::menu::MenuItem;
use crate::playlist::{
    self, Added, Candidate, Command, DownloadPlan, Failure, Pending, Playback, Repeat, Resolving, Sleep,
    Source,
};

type Thumb = (wgpu::TextureView, (u32, u32));

/// Thumbnails as GPU textures, loaded from the profile a few per frame.
pub(super) struct ThumbCache {
    device: wgpu::Device,
    queue: wgpu::Queue,
    loaded: HashMap<i64, Option<Thumb>>,
    budget: u32,
}

impl ThumbCache {
    fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self { device, queue, loaded: HashMap::new(), budget: 0 }
    }

    /// Allows `n` more decodes (once per frame).
    fn refill(&mut self, n: u32) {
        self.budget = n;
    }

    fn forget(&mut self, id: i64) {
        self.loaded.remove(&id);
    }

    /// The thumbnail of item `id` stored at `path`; `None` while it isn't loaded (the budget
    /// of this frame is spent: `pending` is set) or has none.
    fn get(&mut self, id: i64, path: &str, pending: &mut bool) -> Option<Thumb> {
        if path.is_empty() {
            return None;
        }
        if let Some(found) = self.loaded.get(&id) {
            return found.clone();
        }
        if self.budget == 0 {
            *pending = true;
            return None;
        }
        self.budget -= 1;
        let image = image::open(path).ok().map(|i| i.to_rgba8());
        let uploaded = image.map(|img| {
            let (w, h) = img.dimensions();
            let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("playlist thumbnail"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.queue.write_texture(
                texture.as_image_copy(),
                img.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * w),
                    rows_per_image: Some(h),
                },
                size,
            );
            (texture.create_view(&Default::default()), (w, h))
        });
        self.loaded.insert(id, uploaded.clone());
        uploaded
    }
}

/// A row of the page, as the model gives it (the page shows the ones in view).
pub(super) struct RowModel {
    pub id: i64,
    pub title: String,
    /// The address whose site icon stands in for a missing thumbnail.
    pub site_url: String,
    /// "12:05 · Downloaded · 120 MB".
    pub detail: String,
    pub thumb: Option<Thumb>,
    pub downloaded: bool,
    pub watched: bool,
    pub playing: bool,
    pub selected: bool,
    /// A download in progress (0–1), or `Some(None)` when its size is unknown.
    pub progress: Option<Option<f32>>,
    pub failed: bool,
}

/// The video's picture: a frame of the view showing it.
struct VideoPicture {
    view: wgpu::TextureView,
    /// The part of the frame that is the video (0–1).
    uv: Rect,
    /// Width / height of the picture.
    aspect: f32,
}

/// What the player column shows, before it is put into words.
struct PlayerModel<'a> {
    title: &'a str,
    site: &'a str,
    elapsed: f64,
    duration: f64,
    /// A live stream: the timeline is full and says *Live*.
    live: bool,
    /// Waiting for the video (loading or buffering): the loading ring turns.
    loading: bool,
    playing: bool,
    shuffle: bool,
    repeat: Repeat,
    rate: f64,
    sleep: bool,
    /// The Playlist's shared volume (0–1) and mute state.
    volume: f32,
    muted: bool,
    /// Text over the black area instead of a picture (loading, a failure, …).
    note: Option<&'a str>,
    /// The note comes with *Open Page* and *Retry*.
    open_page: bool,
    /// The reason under a failure's headline.
    detail: Option<&'a str>,
    video: Option<VideoPicture>,
    /// The item's thumbnail, faint behind the spinner while the video loads.
    backdrop: Option<VideoPicture>,
    /// The item the area is about (its download shows under the video).
    current: Option<i64>,
}

/// "1", "1.25", "0.5".
fn trim_rate(rate: f64) -> String {
    let text = format!("{rate:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// How long the timeline and the volume keep the value the user set before following the
/// video again (its reports lag behind a seek).
const SETTLE: Duration = Duration::from_millis(600);

/// The Playlist's UI state in the browser.
pub(super) struct PlaylistUi {
    /// The page is open (it hides while the fullscreen player covers it).
    pub open: bool,
    /// Where the page lies (logical px) and its corner radius.
    pub rect: Rect,
    pub radius: f32,
    /// The scroll view's generation: opening the page starts at the top.
    pub epoch: u64,
    /// The header: the list's name and size.
    pub name: String,
    pub summary: String,
    /// The rows matching the search, in order.
    pub rows: Vec<RowModel>,
    /// The player column.
    pub player: PlayerView,
    /// The video's picture as registered with the kit (image id, view).
    pub video_texture: Option<(u64, wgpu::TextureView)>,
    /// The kit images the page registered.
    pub images: std::collections::HashSet<u64>,
    /// The video area's size from the last kit frame (pt).
    pub video_area: Vec2,
    /// A row to scroll into view after the next kit frame.
    pub reveal: Option<i64>,
    /// The timeline and the volume the user set a moment ago, and when.
    scrubbed: Option<(f32, Instant)>,
    volume_set: Option<(f32, Instant)>,
    /// The play button over the picture asked for the fullscreen player before a video played.
    fullscreen_when_ready: bool,
    thumbs: ThumbCache,
    /// The active tab's videos (what the Add button offers).
    pub candidates: Vec<Candidate>,
    /// What the address field's button last showed.
    button: Option<Option<bool>>,
    /// What the fullscreen player's button last showed.
    player_button: Option<Option<bool>>,
    /// The ids of the rows shown, in order.
    pub shown: Vec<i64>,
    pub query: String,
    /// The size the playback view was last given (logical px).
    view_size: Vec2,
    /// How far the page's header keeps clear of the sidebar button.
    pub inset: f32,
    /// The tab that was shown when the page opened (its view rests meanwhile).
    resting: Option<ViewId>,
}

impl PlaylistUi {
    pub fn build(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            open: false,
            rect: Rect::default(),
            radius: 0.0,
            epoch: 0,
            name: String::new(),
            summary: String::new(),
            rows: Vec::new(),
            player: PlayerView::default(),
            video_texture: None,
            images: Default::default(),
            video_area: Vec2::ZERO,
            reveal: None,
            scrubbed: None,
            volume_set: None,
            fullscreen_when_ready: false,
            thumbs: ThumbCache::new(device, queue),
            candidates: Vec::new(),
            button: None,
            player_button: None,
            shown: Vec::new(),
            query: String::new(),
            view_size: Vec2::ZERO,
            inset: 0.0,
            resting: None,
        }
    }
}

/// What a row says under its title.
fn item_detail(item: &PlaylistItem, progress: Option<Option<f32>>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let length = playlist::duration_label(item.duration);
    if !length.is_empty() {
        parts.push(length);
    }
    let reason = first_sentence(&item.dl_note);
    match (item.dl_state.as_str(), progress) {
        (dl::QUEUED, _) => parts.push(tr("Queued").to_owned()),
        (dl::DOWNLOADING, Some(Some(p))) => {
            parts.push(tr_fmt!("Downloading {percent} %", percent = format!("{:.0}", p * 100.0)))
        }
        (dl::DOWNLOADING, _) => parts.push(tr("Downloading").to_owned()),
        (dl::MERGING, _) => parts.push(tr("Merging").to_owned()),
        (dl::RECORDING, _) => parts.push(tr("Recording while playing").to_owned()),
        (dl::DONE, _) => {
            parts.push(downloads::human_size(item.dl_size));
            if !reason.is_empty() {
                parts.push(reason);
            }
        }
        (dl::FAILED, _) if !reason.is_empty() => {
            parts.push(tr_fmt!("Download failed: {reason}", reason = reason))
        }
        (dl::FAILED, _) => parts.push(tr("Download failed").to_owned()),
        // Protected content and live streams say so; other streams are simply online only.
        (dl::STREAMING, _)
            if item.dl_note == axion_mediadl::Failure::Protected.text()
                || item.dl_note == axion_mediadl::Failure::Live.text() =>
        {
            parts.push(reason)
        }
        (dl::STREAMING, _) => parts.push(tr(playlist::STATE_NOT_DOWNLOADED).to_owned()),
        _ => {}
    }
    if item.watched {
        parts.push(tr("Watched").to_owned());
    }
    if parts.is_empty() {
        parts.push(display_host(&item.page_url));
    }
    parts.join(" · ")
}

/// The address an item's download fetches (for the Downloads list).
fn item_source_url(item: &PlaylistItem) -> String {
    MediaSource::from_json(&item.source).map(|s| s.url).or_else(|| item.media_url.clone()).unwrap_or_default()
}

/// The first sentence of a note (up to a full stop or a colon), without the full stop.
fn first_sentence(note: &str) -> String {
    let end = note.find(". ").or_else(|| note.find(": ")).unwrap_or(note.len());
    note[..end].trim().trim_end_matches('.').to_owned()
}

fn downloaded_file(item: &PlaylistItem) -> Option<PathBuf> {
    (item.dl_state == dl::DONE && !item.dl_path.is_empty())
        .then(|| PathBuf::from(&item.dl_path))
        .filter(|p| p.exists())
}

/// What plays in the player area for an item.
enum Target {
    /// A file on this computer (downloaded, or the user's own).
    Local(PathBuf),
    /// A captured source, in the media view.
    Source(MediaSource),
    /// A source exists but can't be played here; the text says why.
    Unplayable(&'static str),
    /// Nothing captured yet: the page is loaded hidden to find it.
    Find,
}

impl Browser {
    // ---- starting up ----

    /// Reads the list from the profile (once the store is open).
    pub(super) fn playlist_start(&mut self) {
        // A second window of the process only reads the list: its downloads are the first's.
        if !self.drives_process() {
            self.playlist.reload(self.store.as_ref(), &self.config);
            return;
        }
        self.migrate_list_name();
        self.playlist.reload(self.store.as_ref(), &self.config);
        // A download that was running when Axion quit is not running now: its partial files
        // stay, and downloading again continues them.
        let stale: Vec<i64> = self
            .playlist
            .items
            .iter()
            .filter(|i| {
                matches!(i.dl_state.as_str(), dl::QUEUED | dl::DOWNLOADING | dl::MERGING | dl::RECORDING)
            })
            .map(|i| i.id)
            .collect();
        for id in stale {
            self.set_item_download(id, dl::NONE, "", 0, "");
        }
    }

    /// The old default list name, from before the list was simply "Playlist".
    const OLD_LIST_NAME: &'static str = "Play Later";

    /// Profiles from when the list was called "Play Later": show it as "Playlist" and move the
    /// stored items along, so they stay visible.
    fn migrate_list_name(&mut self) {
        let old = Self::OLD_LIST_NAME;
        let new = axion_config::Playlist::default().list_name;
        if self.config.playlist.list_name == old {
            self.config.playlist.list_name = new.clone();
        }
        if let Some(store) = self.store.as_ref()
            && let Err(e) = store.rename_playlist(old, &new)
        {
            tracing::warn!("renaming the old Playlist failed: {e}");
        }
    }

    // ---- the Add button ----

    /// Candidates for `tab`: nothing in private tabs or on pages without a video.
    pub(super) fn tab_candidates(&self, tab: &Tab) -> Vec<Candidate> {
        if tab.private {
            return Vec::new();
        }
        let Some(media) = &tab.media else { return Vec::new() };
        let sniffed = self.playlist.sniffed.get(&tab.view).map_or(&[][..], Vec::as_slice);
        playlist::candidates(
            &tab.url,
            &tab.label(),
            media,
            sniffed,
            self.config.playlist.max_title_chars as usize,
        )
    }

    /// Keeps the address field's Playlist button and the fullscreen player's in step with the
    /// page (called every frame; changes the chrome only when something changed).
    pub(super) fn update_playlist_buttons(&mut self) {
        let shown = !self.playlist_ui.open && !self.is_locked();
        let candidates = match self.tabs.active() {
            Some(tab) if shown && self.config.playlist.quick_action && self.store.is_some() => {
                self.tab_candidates(tab)
            }
            _ => Vec::new(),
        };
        let state =
            (!candidates.is_empty()).then(|| candidates.iter().any(|c| self.playlist.contains(c).is_some()));
        self.playlist_ui.candidates = candidates;
        if Some(state) != self.playlist_ui.button {
            self.playlist_ui.button = Some(state);
            self.toolbar_ui.playlist = state;
            if state.is_none() {
                self.close_popover(PopoverKind::Playlist);
            }
        }
        // The fullscreen player's own button: for the video it plays, never in private tabs.
        let player_state = self.player.target().and_then(|(view, player)| {
            let tab = find_tab(&self.tabs, &self.parked, view)?;
            if tab.private || self.store.is_none() {
                return None;
            }
            let c = self.tab_candidates(tab).into_iter().find(|c| c.player == player.id)?;
            Some(self.playlist.contains(&c).is_some())
        });
        if Some(player_state) != self.playlist_ui.player_button {
            self.playlist_ui.player_button = Some(player_state);
            self.player.set_playlist_button(player_state);
        }
    }

    pub(in crate::browser) fn video_infos(&self) -> Vec<VideoInfo> {
        self.playlist_ui
            .candidates
            .iter()
            .map(|c| {
                let length = playlist::duration_label(c.duration);
                let host = display_host(&c.page_url);
                let note = match &c.source {
                    Source::Streaming(why) => Some(tr(why).to_owned()),
                    _ => None,
                };
                VideoInfo {
                    title: c.title.clone(),
                    subtitle: if length.is_empty() { host } else { format!("{host} · {length}") },
                    can_download: matches!(c.source, Source::Direct(_)),
                    note,
                    added: self.playlist.contains(c).is_some(),
                }
            })
            .collect()
    }

    pub(super) fn toggle_playlist_popover(&mut self) {
        if self.popover_open(PopoverKind::Playlist) {
            self.close_popover(PopoverKind::Playlist);
        } else {
            self.close_popups();
            self.open_playlist_popover();
        }
    }

    pub(super) fn open_playlist_popover(&mut self) {
        if !self.playlist_ui.candidates.is_empty() {
            self.open_popover(PopoverKind::Playlist);
        }
    }

    pub(super) fn playlist_popover_action(&mut self, action: AddAction) {
        match action {
            AddAction::Add { video, download } => {
                if let (Some(c), Some(view)) =
                    (self.playlist_ui.candidates.get(video).cloned(), self.active_view())
                {
                    self.close_popover(PopoverKind::Playlist);
                    self.add_to_playlist(view, c, download);
                }
            }
            AddAction::Remove(video) => {
                if let Some(id) =
                    self.playlist_ui.candidates.get(video).and_then(|c| self.playlist.contains(c))
                {
                    self.close_popover(PopoverKind::Playlist);
                    self.remove_playlist_items(&[id]);
                }
            }
            AddAction::OpenPlaylist => {
                self.close_popover(PopoverKind::Playlist);
                self.open_playlist();
            }
        }
    }

    /// The keymap's `playlist_add`: the page's video, or a choice between several.
    pub(super) fn playlist_add_action(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        if tab.private {
            return;
        }
        let Some(view) = self.active_view() else { return };
        match self.playlist_ui.candidates.len() {
            0 => {}
            1 => {
                let c = self.playlist_ui.candidates[0].clone();
                self.add_to_playlist(view, c, false);
            }
            _ => self.toggle_playlist_popover(),
        }
    }

    /// The fullscreen player's button: its video, or off the list again.
    pub(super) fn playlist_add_player(&mut self, view: ViewId, player: &axion_media::Player) {
        let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { return };
        if tab.private {
            return;
        }
        let Some(c) = self.tab_candidates(tab).into_iter().find(|c| c.player == player.id) else {
            return;
        };
        match self.playlist.contains(&c) {
            Some(id) => {
                self.remove_playlist_items(&[id]);
            }
            None => self.add_to_playlist(view, c, false),
        }
    }

    /// Saves a video. `download` (or `playlist.auto_download`) also fetches the file when it
    /// is a plain one.
    pub(super) fn add_to_playlist(&mut self, view: ViewId, c: Candidate, download: bool) {
        let Some(store) = self.store.as_ref() else { return };
        if find_tab(&self.tabs, &self.parked, view).is_some_and(|t| t.private) {
            return;
        }
        match playlist::add(store, &self.config, &c, unix_now()) {
            Added::New(id) => {
                self.playlist.reload(self.store.as_ref(), &self.config);
                self.start_thumbnail(id, view, &c);
                if download || self.config.playlist.auto_download {
                    self.playlist_download_or_record(id, view, &c);
                }
            }
            Added::Existing(id) => {
                // Saved before its source was known: keep it now.
                if let Capture::Found(source) = &c.capture
                    && self.playlist.item(id).is_some_and(|i| i.source.is_empty())
                {
                    self.set_item_source(id, source);
                }
                if download {
                    self.playlist_download_or_record(id, view, &c);
                }
            }
            Added::Full | Added::Failed => {}
        }
        self.playlist_ui.button = None;
    }

    // ---- thumbnails ----

    /// Gets a picture for a new item: the page's own (poster, preview image) through the
    /// engine's network stack, else a frame of the video from the tab's picture.
    fn start_thumbnail(&mut self, id: i64, view: ViewId, c: &Candidate) {
        if let Some(url) = &c.thumb_url {
            self.engine.fetch_favicon(view, url, self.config.playlist.thumbnail_max_px);
            self.playlist.thumb_jobs.push(playlist::ThumbJob {
                item: id,
                view,
                url: url.clone(),
                started: Instant::now(),
            });
            return;
        }
        self.thumbnail_from_tab(id, view, c);
    }

    /// A frame of the video as the tab shows it.
    fn thumbnail_from_tab(&mut self, id: i64, view: ViewId, c: &Candidate) {
        let Some(frame) = self.engine.frame(view) else { return };
        let tex = Vec2::new(frame.texture.width() as f32, frame.texture.height() as f32);
        let dpr = if c.dpr > 0.0 { c.dpr } else { self.scale() };
        let (x, y, w, h) = c.rect;
        let (min, max) = (Vec2::new(x, y) * dpr / tex, Vec2::new(x + w, y + h) * dpr / tex);
        let (min, max) = (min.clamp(Vec2::ZERO, Vec2::ONE), max.clamp(Vec2::ZERO, Vec2::ONE));
        if max.x - min.x < 0.01 || max.y - min.y < 0.01 {
            return;
        }
        let uv = Rect { origin: min, size: max - min };
        self.save_thumbnail_from_texture(id, &frame.texture, uv);
    }

    /// Reads part of a texture back, scales it down and keeps it as the item's thumbnail.
    fn save_thumbnail_from_texture(&mut self, id: i64, texture: &wgpu::Texture, uv: Rect) {
        let Some(image) = self.read_texture(texture, uv, self.config.playlist.thumbnail_max_px) else {
            return;
        };
        self.save_thumbnail(id, image);
    }

    fn save_thumbnail(&mut self, id: i64, image: image::RgbaImage) {
        let dir = self.playlist.thumb_dir.clone();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::warn!("can't create the Playlist's thumbnail folder: {e}");
            return;
        }
        let path = dir.join(format!("{id}.png"));
        if let Err(e) = image.save(&path) {
            tracing::warn!("saving a Playlist thumbnail failed: {e}");
            return;
        }
        if let Some(store) = self.store.as_ref()
            && let Err(e) = store.set_playlist_thumbnail(id, &path.to_string_lossy())
        {
            tracing::warn!("{e}");
        }
        self.playlist_ui.thumbs.forget(id);
        self.playlist.reload(self.store.as_ref(), &self.config);
    }

    /// Copies the part `uv` of `texture` to the CPU, scaled so its long side is `max_px`.
    pub(super) fn read_texture(
        &self,
        texture: &wgpu::Texture,
        uv: Rect,
        max_px: u32,
    ) -> Option<image::RgbaImage> {
        let (tw, th) = (texture.width(), texture.height());
        let x0 = ((uv.origin.x * tw as f32).floor() as u32).min(tw.saturating_sub(1));
        let y0 = ((uv.origin.y * th as f32).floor() as u32).min(th.saturating_sub(1));
        let w = ((uv.size.x * tw as f32).round() as u32).clamp(1, tw - x0);
        let h = ((uv.size.y * th as f32).round() as u32).clamp(1, th - y0);
        let row = (4 * w).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("playlist thumbnail read back"),
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut source = texture.as_image_copy();
        source.origin = wgpu::Origin3d { x: x0, y: y0, z: 0 };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            source,
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = buffer.slice(..).get_mapped_range().ok()?;
        let bgra =
            matches!(texture.format(), wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut pixels = Vec::with_capacity((4 * w * h) as usize);
        for y in 0..h as usize {
            let line = &data[y * row as usize..y * row as usize + 4 * w as usize];
            if bgra {
                for px in line.as_chunks::<4>().0 {
                    pixels.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
            } else {
                pixels.extend_from_slice(line);
            }
        }
        drop(data);
        let image = image::RgbaImage::from_raw(w, h, pixels)?;
        let longest = w.max(h);
        if longest <= max_px || max_px == 0 {
            return Some(image);
        }
        let k = max_px as f32 / longest as f32;
        let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        Some(image::imageops::resize(&image, nw, nh, image::imageops::FilterType::Triangle))
    }

    /// A thumbnail fetched from the network arrived (`true`: it was one of ours).
    pub(super) fn playlist_thumbnail_ready(
        &mut self,
        view: ViewId,
        url: &str,
        size: (u32, u32),
        rgba: &[u8],
    ) -> bool {
        let Some(at) = self.playlist.thumb_jobs.iter().position(|j| j.view == view && j.url == url) else {
            return false;
        };
        let job = self.playlist.thumb_jobs.remove(at);
        if let Some(image) = image::RgbaImage::from_raw(size.0, size.1, rgba.to_vec()) {
            let max = self.config.playlist.thumbnail_max_px;
            let image = if image.width().max(image.height()) > max && max > 0 {
                let k = max as f32 / image.width().max(image.height()) as f32;
                image::imageops::resize(
                    &image,
                    ((image.width() as f32 * k).round() as u32).max(1),
                    ((image.height() as f32 * k).round() as u32).max(1),
                    image::imageops::FilterType::Triangle,
                )
            } else {
                image
            };
            self.save_thumbnail(job.item, image);
        }
        true
    }

    /// The picture couldn't be fetched: take a frame of the video instead.
    pub(super) fn playlist_thumbnail_failed(&mut self, view: ViewId, url: &str) -> bool {
        let Some(at) = self.playlist.thumb_jobs.iter().position(|j| j.view == view && j.url == url) else {
            return false;
        };
        let job = self.playlist.thumb_jobs.remove(at);
        self.thumbnail_fallback(job.item, view);
        true
    }

    fn thumbnail_fallback(&mut self, item: i64, view: ViewId) {
        let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { return };
        let Some(media) = &tab.media else { return };
        let sniffed = self.playlist.sniffed.get(&tab.view).map_or(&[][..], Vec::as_slice);
        let Some(c) = playlist::candidates(&tab.url, &tab.label(), media, sniffed, 200)
            .into_iter()
            .find(|c| self.playlist.item(item).is_some_and(|i| playlist::same_video(i, c)))
        else {
            return;
        };
        self.thumbnail_from_tab(item, view, &c);
    }

    /// Called from the engine pump: thumbnails that never arrived fall back to a frame.
    pub(super) fn playlist_housekeeping(&mut self) {
        let wait = Duration::from_secs_f32(self.config.playlist.thumbnail_wait_seconds.max(0.5));
        let expired: Vec<(i64, ViewId)> = self
            .playlist
            .thumb_jobs
            .iter()
            .filter(|j| j.started.elapsed() > wait)
            .map(|j| (j.item, j.view))
            .collect();
        self.playlist.thumb_jobs.retain(|j| j.started.elapsed() <= wait);
        for (item, view) in expired {
            self.thumbnail_fallback(item, view);
        }
    }

    // ---- downloads ----

    /// Downloads an item for offline use: a plain file, an HLS or DASH stream (the item's row
    /// says why when it can't). The download runs on a thread (`axion-mediadl`) with what the
    /// tab's own requests carried: Referer, Origin and the profile's cookies.
    pub(super) fn playlist_download(&mut self, id: i64) {
        let Some(item) = self.playlist.item(id).cloned() else { return };
        if self.playlist.jobs.is_running(id)
            || self.playlist.recordings.contains_key(&id)
            || self.playlist.waiting.iter().any(|w| w.item == id)
        {
            return;
        }
        match playlist::plan_download(&item) {
            DownloadPlan::Done => {}
            DownloadPlan::Unavailable(note) => {
                tracing::info!(id, %note, "a Playlist item can't be downloaded");
                self.set_item_download(id, dl::STREAMING, "", 0, &note);
            }
            DownloadPlan::Start(source) => {
                // Shields decide as they do for the page's own requests.
                let verdict = self.shields.policy().check_request(&ResourceRequest {
                    url: &source.url,
                    page_url: &item.page_url,
                    kind: ResourceKind::Media,
                });
                if verdict != axion_engine::RequestVerdict::Allow {
                    self.set_item_download(id, dl::FAILED, "", 0, tr_mark("Shields blocked this download."));
                    return;
                }
                let directory = playlist::download_directory(&self.config, &self.playlist.download_dir);
                let mut request = self.playlist_download_request(&item, &source, &directory);
                self.playlist.progress.insert(id, None);
                self.set_item_download(id, dl::QUEUED, "", 0, "");
                // Cookies a site's Shields policy refuses are not sent.
                let cookies_allowed = self.shields.policy().allow_cookies(&source.url, &item.page_url);
                // The right way: Chromium's own network stack does the requests, with the profile's
                // cookie store, user agent and TLS, as the page's own request would.
                if let Some(transport) = crate::media_transport::BrowserTransport::shared(cookies_allowed) {
                    request.identity.transport = Some(transport);
                    self.playlist_start_job(id, request);
                    return;
                }
                // Without the engine (never in the running browser): the cookies of the profile come
                // from the engine's list, asked by the view playing this very item (or any shown page
                // of the normal profile).
                let view = self
                    .playlist
                    .playback
                    .as_ref()
                    .filter(|p| p.item == id)
                    .map(|p| p.view)
                    .or_else(|| self.tabs.all().iter().find(|t| !t.private).map(|t| t.view))
                    .filter(|_| cookies_allowed);
                match view {
                    Some(view) => {
                        self.engine.request_cookies(view);
                        self.playlist.waiting.push(playlist::WaitingJob {
                            item: id,
                            view,
                            request,
                            since: Instant::now(),
                        });
                    }
                    None => self.playlist_start_job(id, request),
                }
            }
        }
    }

    /// Downloads an item just added from the tab `view`. A stream the page assembles itself
    /// with nothing to fetch (`blob:` and no manifest or file seen) is recorded while it plays
    /// instead.
    fn playlist_download_or_record(&mut self, id: i64, view: ViewId, c: &Candidate) {
        let assembled = matches!(&c.capture, Capture::Unsupported(_)) && c.dash.is_none();
        let fetchable = self.playlist.item(id).is_some_and(|i| {
            matches!(playlist::plan_download(i), DownloadPlan::Start(_) | DownloadPlan::Done)
        });
        if assembled && !fetchable {
            self.playlist_start_recording(id, view);
        } else {
            self.playlist_download(id);
        }
    }

    /// Starts saving what the page's player appends to its `MediaSource`.
    fn playlist_start_recording(&mut self, id: i64, view: ViewId) {
        if self.playlist.recordings.contains_key(&id) || self.playlist.jobs.is_running(id) {
            return;
        }
        let Some(item) = self.playlist.item(id).cloned() else { return };
        let entry = self.playlist.jobs.reserve_entry();
        let dir = playlist::download_directory(&self.config, &self.playlist.download_dir)
            .join(format!(".p{id}.rec"));
        let _ = std::fs::remove_dir_all(&dir);
        self.playlist.recordings.insert(id, crate::mediajobs::Recording::new(view, dir, entry));
        self.media_command(view, &axion_media::Command::record(true));
        tracing::info!(id, ?view, "recording a stream while it plays");
        let info = self.job_info(&item, entry, &item.page_url, None);
        self.downloads.borrow_mut().update(info, self.store.as_ref(), &self.config, unix_now(), false);
        self.downloads.borrow_mut().set_status(entry, tr("Recording while playing").to_owned());
        self.set_item_download(id, dl::RECORDING, "", 0, "");
    }

    /// A buffer the page appended while recording arrived.
    pub(super) fn playlist_record_chunk(&mut self, view: ViewId, chunk: &axion_media::RecordChunk) {
        let Some((&id, _)) = self.playlist.recordings.iter().find(|(_, r)| r.view == view) else {
            tracing::debug!(
                ?view,
                buffer = chunk.buffer,
                init = chunk.init,
                bytes = chunk.data.len(),
                "recorded buffer, nobody records"
            );
            return;
        };
        let Some(rec) = self.playlist.recordings.get_mut(&id) else { return };
        if let Err(e) = rec.write(chunk) {
            tracing::warn!("writing a recording failed: {e}");
            self.playlist_finish_recording(id);
            return;
        }
        // The Downloads list follows (not on every buffer).
        if rec.last_report.elapsed() >= Duration::from_millis(300) {
            rec.last_report = Instant::now();
            let (entry, bytes) = (rec.entry, rec.bytes);
            if let Some(item) = self.playlist.item(id).cloned() {
                let mut info = self.job_info(&item, entry, &item.page_url, None);
                info.received_bytes = bytes as i64;
                self.downloads.borrow_mut().update(
                    info,
                    self.store.as_ref(),
                    &self.config,
                    unix_now(),
                    false,
                );
                self.downloads.borrow_mut().set_status(
                    entry,
                    tr_fmt!("Recording while playing - {size}", size = downloads::human_size(bytes as i64)),
                );
            }
        }
    }

    /// The recorded video ended, its page went away, or the user stopped it: what was recorded
    /// is joined into a file (on a thread).
    pub(super) fn playlist_finish_recording(&mut self, id: i64) {
        let Some(rec) = self.playlist.recordings.remove(&id) else { return };
        let view = rec.view;
        if find_tab(&self.tabs, &self.parked, view).is_some() {
            self.media_command(view, &axion_media::Command::record(false));
        }
        let Some(item) = self.playlist.item(id).cloned() else { return };
        let entry = rec.entry;
        let (tracks, scratch) = rec.into_tracks();
        let directory = playlist::download_directory(&self.config, &self.playlist.download_dir);
        let ffmpeg = self.playlist_ffmpeg();
        let name = item.title.clone();
        let started = self.playlist.jobs.start_task(id, move |cancel, report| {
            report(axion_mediadl::Progress {
                phase: axion_mediadl::Phase::Merging,
                received: 0,
                total: None,
                fraction: None,
            });
            let result =
                axion_mediadl::finish_recording(&tracks, &directory, &name, &scratch, &ffmpeg, cancel);
            let _ = std::fs::remove_dir_all(&scratch);
            result
        });
        // The recording's list entry hands over to the joining job's.
        let mut gone = self.job_info(&item, entry, &item.page_url, None);
        gone.state = DownloadState::Cancelled;
        self.downloads.borrow_mut().clear_status(entry);
        self.downloads.borrow_mut().update(gone, self.store.as_ref(), &self.config, unix_now(), false);
        let info = self.job_info(&item, started, &item.page_url, None);
        self.downloads.borrow_mut().update(info, self.store.as_ref(), &self.config, unix_now(), false);
        self.downloads.borrow_mut().set_status(started, tr("Merging…").to_owned());
        self.set_item_download(id, dl::MERGING, "", 0, "");
    }

    /// Recordings whose page is gone or whose video ended finish.
    pub(super) fn playlist_recordings_check(&mut self, view: ViewId, media: Option<&PageMedia>, gone: bool) {
        let finished: Vec<i64> = self
            .playlist
            .recordings
            .iter()
            .filter(|(_, r)| r.view == view)
            // A video that reports "ended" before anything was recorded has not started yet
            // (an empty `MediaSource` has no length).
            .filter(|(_, r)| gone || r.bytes > 0 && media.is_some_and(|m| m.real_players().any(|p| p.ended)))
            .map(|(id, _)| *id)
            .collect();
        for id in finished {
            tracing::info!(id, gone, "a recording ends");
            self.playlist_finish_recording(id);
        }
    }

    fn playlist_ffmpeg(&self) -> axion_mediadl::Ffmpeg {
        let media = &self.config.media;
        if !media.download_use_ffmpeg {
            axion_mediadl::Ffmpeg::Off
        } else if media.ffmpeg_path.trim().is_empty() {
            axion_mediadl::Ffmpeg::Auto
        } else {
            axion_mediadl::Ffmpeg::Path(PathBuf::from(media.ffmpeg_path.trim()))
        }
    }

    /// What the downloader needs for an item's source, from the settings.
    fn playlist_download_request(
        &self,
        item: &PlaylistItem,
        source: &MediaSource,
        directory: &std::path::Path,
    ) -> axion_mediadl::Request {
        let media = &self.config.media;
        let mut request =
            axion_mediadl::Request::new(&source.url, directory, &item.title, &format!("p{}", item.id));
        request.kind = Some(source.kind);
        request.identity.referer =
            if source.referer.is_empty() { item.page_url.clone() } else { source.referer.clone() };
        // After a refusal the page's own address is the second try (the frame's was the first).
        if item.page_url.starts_with("http") && item.page_url != request.identity.referer {
            request.identity.fallback_referers.push(item.page_url.clone());
        }
        // What the page's player sent with its own request for the video.
        request.identity.headers.clone_from(&source.request_headers);
        request.identity.user_agent = axion_engine::fetch::browser_user_agent();
        request.identity.accept_language =
            crate::settings::accept_languages(&self.config.preferences.languages.accept);
        request.max_height = media.download_max_height;
        request.parallel = media.download_parallel.max(1) as usize;
        request.retries = media.download_retries;
        request.retry_pause = Duration::from_secs_f32(media.download_retry_seconds.max(0.0));
        request.ffmpeg = self.playlist_ffmpeg();
        request
    }

    /// The engine listed the profile's cookies: the downloads that waited for them start.
    pub(super) fn playlist_cookies(&mut self, view: ViewId, cookies: &[axion_engine::CookieData]) {
        let (ready, waiting): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.playlist.waiting).into_iter().partition(|w| w.view == view);
        self.playlist.waiting = waiting;
        for mut job in ready {
            let hosts: Vec<String> = [job.request.url.as_str(), job.request.identity.referer.as_str()]
                .iter()
                .filter_map(|u| u.split_once("://"))
                .map(|(_, rest)| {
                    rest.split(['/', '?', '#', ':']).next().unwrap_or_default().to_ascii_lowercase()
                })
                .collect();
            // Only the cookies of the hosts involved (and their parent domains) travel.
            job.request.identity.cookies = cookies
                .iter()
                .filter(|c| {
                    let domain = c.domain.trim_start_matches('.').to_ascii_lowercase();
                    hosts.iter().any(|h| h == &domain || h.ends_with(&format!(".{domain}")))
                })
                .map(|c| axion_mediadl::Cookie {
                    name: c.name.clone(),
                    value: c.value.clone(),
                    domain: c.domain.clone(),
                    path: c.path.clone(),
                    secure: c.secure,
                    same_site: c.same_site,
                })
                .collect();
            self.playlist_start_job(job.item, job.request);
        }
    }

    fn playlist_start_job(&mut self, id: i64, request: axion_mediadl::Request) {
        let Some(item) = self.playlist.item(id).cloned() else { return };
        let url = request.url.clone();
        let entry = self.playlist.jobs.start(id, request);
        let info = self.job_info(&item, entry, &url, None);
        self.downloads.borrow_mut().update(info, self.store.as_ref(), &self.config, unix_now(), false);
        self.downloads.borrow_mut().set_status(entry, tr("Preparing…").to_owned());
    }

    /// The Downloads list's view of a job: the list shows running downloads from engine-style
    /// infos. A stream has no known size, so its bar runs on a scale of its own.
    fn job_info(
        &self,
        item: &PlaylistItem,
        entry: u32,
        url: &str,
        progress: Option<&axion_mediadl::Progress>,
    ) -> DownloadInfo {
        const SCALE: i64 = 1_000_000;
        let (received, total) = match progress {
            Some(p) => match (p.total, p.fraction) {
                (Some(total), _) => (p.received as i64, total as i64),
                (None, Some(f)) => ((f64::from(f) * SCALE as f64) as i64, SCALE),
                (None, None) => (p.received as i64, -1),
            },
            None => (0, -1),
        };
        DownloadInfo {
            id: entry,
            url: url.to_owned(),
            original_url: url.to_owned(),
            path: PathBuf::new(),
            file_name: axion_mediadl::sanitize(&item.title),
            mime_type: "video/mp4".into(),
            received_bytes: received,
            total_bytes: total,
            speed: 0,
            state: DownloadState::InProgress,
        }
    }

    /// Stops an item's download (also one that still waits for the cookies).
    pub(super) fn playlist_cancel_download(&mut self, id: i64) {
        // A recording is stopped, not thrown away: what was recorded is saved.
        if self.playlist.recordings.contains_key(&id) {
            self.playlist_finish_recording(id);
            return;
        }
        self.playlist.jobs.cancel(id);
        if self.playlist.waiting.iter().any(|w| w.item == id) {
            self.playlist.waiting.retain(|w| w.item != id);
            self.playlist.progress.remove(&id);
            self.set_item_download(id, dl::NONE, "", 0, "");
        }
    }

    /// News of the download threads (once per frame): progress, and how each one ended.
    pub(super) fn playlist_job_events(&mut self) {
        for event in self.playlist.jobs.poll() {
            match event {
                crate::mediajobs::Event::Progress { item: id, entry, progress } => {
                    self.playlist_job_progress(id, entry, &progress)
                }
                crate::mediajobs::Event::Finished { item: id, entry, result } => {
                    self.playlist_job_finished(id, entry, *result)
                }
            }
        }
        // Waiting for cookies the engine never answered: go on without.
        let patience = Duration::from_secs_f32(self.config.playlist.cookie_wait_seconds.max(0.1));
        let (late, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.playlist.waiting)
            .into_iter()
            .partition(|w| w.since.elapsed() > patience);
        self.playlist.waiting = waiting;
        for job in late {
            tracing::warn!(item = job.item, "no cookies came, downloading without");
            self.playlist_start_job(job.item, job.request);
        }
    }

    fn playlist_job_progress(&mut self, id: i64, entry: u32, p: &axion_mediadl::Progress) {
        let Some(item) = self.playlist.item(id).cloned() else { return };
        let state = match p.phase {
            axion_mediadl::Phase::Merging => dl::MERGING,
            _ => dl::DOWNLOADING,
        };
        // The numbers of the player's progress bar (it redraws with the next frame).
        let now = self.playlist.clock.elapsed().as_secs_f64();
        self.playlist.stats.entry(id).or_insert_with(|| crate::transfer::Stat::new(now)).update(now, p);
        self.playlist.dirty = true;
        let percent = p.fraction.map(|f| format!("{:.0}", f * 100.0));
        let status = match (p.phase, &percent) {
            (axion_mediadl::Phase::Preparing, _) => tr("Preparing…").to_owned(),
            (axion_mediadl::Phase::Merging, _) => tr("Merging…").to_owned(),
            // A plain file's status is the byte count the list writes by itself.
            (_, Some(percent)) if p.total.is_none() => tr_fmt!(
                "Downloading {percent} % - {size}",
                percent = percent,
                size = downloads::human_size(p.received as i64)
            ),
            _ => String::new(),
        };
        let url = item_source_url(&item);
        let info = self.job_info(&item, entry, &url, Some(p));
        self.downloads.borrow_mut().update(info, self.store.as_ref(), &self.config, unix_now(), false);
        self.downloads.borrow_mut().set_status(entry, status);
        if item.dl_state != state {
            self.playlist.progress.insert(id, p.fraction);
            self.set_item_download(id, state, "", 0, "");
            return;
        }
        self.playlist.progress.insert(id, p.fraction);
        // The row's detail line and bar follow (the page copies the rows every kit frame).
        if let Some(row) = self.playlist_ui.rows.iter_mut().find(|r| r.id == id) {
            row.detail = item_detail(&item, Some(p.fraction));
            row.progress = Some(p.fraction);
        } else {
            self.playlist.dirty = true;
        }
    }

    fn playlist_job_finished(
        &mut self,
        id: i64,
        entry: u32,
        result: Result<axion_mediadl::Output, axion_mediadl::Failure>,
    ) {
        use axion_mediadl::Failure as F;
        self.playlist.progress.remove(&id);
        self.playlist.stats.remove(&id);
        let Some(item) = self.playlist.item(id).cloned() else {
            // Removed while it ran: its files are not wanted.
            if let Ok(out) = &result {
                let _ = std::fs::remove_file(&out.path);
            }
            return;
        };
        let url = item_source_url(&item);
        let mut info = self.job_info(&item, entry, &url, None);
        self.downloads.borrow_mut().clear_status(entry);
        match result {
            Ok(out) => {
                info.state = DownloadState::Complete;
                info.file_name =
                    out.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                info.path = out.path.clone();
                info.received_bytes = out.size as i64;
                info.total_bytes = out.size as i64;
                self.downloads.borrow_mut().update_noted(
                    info,
                    &out.note,
                    self.store.as_ref(),
                    &self.config,
                    unix_now(),
                    false,
                );
                self.set_item_download(id, dl::DONE, &out.path.to_string_lossy(), out.size as i64, &out.note);
            }
            Err(F::Cancelled) => {
                info.state = DownloadState::Cancelled;
                self.downloads.borrow_mut().update(
                    info,
                    self.store.as_ref(),
                    &self.config,
                    unix_now(),
                    false,
                );
                self.set_item_download(id, dl::NONE, "", 0, "");
            }
            Err(failure) => {
                tracing::info!(id, "a Playlist download failed: {failure}");
                let text = failure.text();
                info.state = DownloadState::Failed;
                self.downloads.borrow_mut().update_noted(
                    info,
                    &text,
                    self.store.as_ref(),
                    &self.config,
                    unix_now(),
                    false,
                );
                // DRM and live streams never work: the item is online only, with the reason.
                let state =
                    if matches!(failure, F::Protected | F::Live) { dl::STREAMING } else { dl::FAILED };
                self.set_item_download(id, state, "", 0, &text);
                // One desktop notification (never for a download the user cancelled).
                self.notify_download_failed(&item, &text);
            }
        }
    }

    /// Tells the desktop that a download failed (`media.download_failure_notification`).
    fn notify_download_failed(&mut self, item: &PlaylistItem, reason: &str) {
        if !self.config.media.download_failure_notification {
            return;
        }
        let group = Duration::from_secs_f32(self.config.media.download_failure_group_seconds.max(0.0));
        let notifier =
            self.download_notice.get_or_insert_with(|| crate::download_notice::Notifier::desktop(group));
        notifier.failed(crate::download_notice::Failed {
            file: axion_mediadl::sanitize(&item.title),
            reason: reason.to_owned(),
        });
    }

    /// A click on the notification shows the downloads.
    pub(super) fn handle_download_notice(&mut self) {
        let Some(notifier) = &self.download_notice else { return };
        if notifier.reactions().is_empty() {
            return;
        }
        self.window.focus_window();
        self.show_all_downloads();
    }

    fn set_item_download(&mut self, id: i64, state: &str, path: &str, size: i64, note: &str) {
        if let Some(store) = self.store.as_ref()
            && let Err(e) = store.set_playlist_download(id, state, path, size, note)
        {
            tracing::warn!("saving a Playlist download failed: {e}");
        }
        self.playlist.reload(self.store.as_ref(), &self.config);
    }

    // ---- removing ----

    /// Removes items from the list; their downloaded files go too when
    /// `playlist.delete_files_on_remove` says so (never a file that was the user's own).
    pub(super) fn remove_playlist_items(&mut self, ids: &[i64]) {
        for &id in ids {
            let Some(item) = self.playlist.item(id).cloned() else { continue };
            if self.playlist.playback.as_ref().is_some_and(|p| p.item == id) {
                self.stop_playlist_playback(false);
            }
            self.playlist_cancel_download(id);
            if self.config.playlist.delete_files_on_remove {
                self.delete_item_file(&item);
            }
            if !item.thumbnail.is_empty() {
                let _ = std::fs::remove_file(&item.thumbnail);
            }
            self.playlist_ui.thumbs.forget(id);
            if let Some(store) = self.store.as_ref()
                && let Err(e) = store.remove_playlist_item(id)
            {
                tracing::error!("removing from the Playlist failed: {e}");
            }
            self.playlist.selected.remove(&id);
        }
        self.playlist.reload(self.store.as_ref(), &self.config);
        self.playlist_ui.button = None;
    }

    fn delete_item_file(&self, item: &PlaylistItem) {
        let own = item.media_url.as_deref().is_some_and(|u| u.starts_with("file://"));
        if own || item.dl_path.is_empty() {
            return;
        }
        if let Err(e) = std::fs::remove_file(&item.dl_path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(path = %item.dl_path, "deleting a downloaded video failed: {e}");
        }
    }

    /// Deletes only the downloaded file, keeping the item.
    fn remove_item_download(&mut self, id: i64) {
        let Some(item) = self.playlist.item(id).cloned() else { return };
        self.delete_item_file(&item);
        // Downloadable again when it was (also a `blob:` player's captured file).
        let (state, note) = match playlist::plan_download(&PlaylistItem { dl_state: dl::NONE.into(), ..item })
        {
            DownloadPlan::Unavailable(why) => (dl::STREAMING, why),
            _ => (dl::NONE, String::new()),
        };
        self.set_item_download(id, state, "", 0, &note);
    }

    /// Removes the downloaded files `playlist.keep_downloads_days` and
    /// `playlist.remove_watched_downloads` let go (the items stay).
    pub(super) fn prune_playlist_downloads(&mut self) {
        let expired = playlist::expired_downloads(
            &self.playlist.items,
            &self.config.playlist,
            std::time::SystemTime::now(),
        );
        for id in expired {
            tracing::info!(id, "a Playlist download is removed (old or watched)");
            self.remove_item_download(id);
        }
    }

    // ---- the page ----

    pub(super) fn playlist_open(&self) -> bool {
        self.playlist_ui.open
    }

    pub(super) fn open_playlist(&mut self) {
        if self.playlist_open() {
            return;
        }
        if self.is_locked() {
            self.show_unlock_alert();
            return;
        }
        self.close_popups();
        self.close_popover(PopoverKind::Playlist);
        self.close_overview_instantly();
        self.close_find();
        self.playlist.reload(self.store.as_ref(), &self.config);
        self.prune_playlist_downloads();
        self.playlist.editing = false;
        self.playlist.selected.clear();
        self.playlist_ui.query.clear();
        let window = self.logical_size();
        let rect = self.chrome.playlist_rect(&self.config, window);
        let inset = self.playlist_toggle_inset();
        self.playlist_ui.inset = inset;
        self.playlist_ui.rect = rect;
        self.playlist_ui.radius = self.config.layout.page_corner_radius;
        self.playlist_ui.open = true;
        self.playlist_ui.epoch += 1;
        self.playlist_ui.fullscreen_when_ready = false;
        self.chrome.set_playlist_page(&mut self.ui, &self.config, true);
        self.tabs_changed = true;
        // The page below rests while the Playlist covers it.
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, false);
            self.engine.set_hidden(view, true);
            self.playlist_ui.resting = Some(view);
        }
        self.end_address_editing();
        self.playlist.dirty = true;
        self.playlist_ui.button = None;
        // The topmost video starts, unless one plays already (kept, e.g. from Picture in
        // Picture). An empty list shows "No Videos".
        if self.config.playlist.autoplay_on_open
            && self.playlist.playback.is_none()
            && let Some(first) = self.playlist.items.first().map(|i| i.id)
        {
            self.playlist_play(first);
        }
    }

    pub(super) fn close_playlist(&mut self) {
        if !self.playlist_open() {
            return;
        }
        self.playlist_set_fullscreen(false);
        self.cancel_resolve();
        self.playlist.failure = None;
        // Picture in Picture goes on playing without the page.
        let in_pip = self
            .playlist
            .playback
            .as_ref()
            .is_some_and(|p| self.pip.as_ref().is_some_and(|w| w.is_active() && w.view == Some(p.view)));
        if !in_pip {
            self.stop_playlist_playback(true);
        }
        self.playlist_ui.open = false;
        self.playlist_ui.fullscreen_when_ready = false;
        self.playlist_ui.query.clear();
        self.playlist_ui.video_texture = None;
        self.chrome.set_playlist_page(&mut self.ui, &self.config, false);
        self.tabs_changed = true;
        if let Some(view) = self.playlist_ui.resting.take()
            && Some(view) == self.active_view()
        {
            self.engine.set_hidden(view, false);
            self.engine.resize(view, self.view_size());
            self.engine.set_focus(view, true);
            // A start tab's view goes back under the native page.
            if self.start_ui.hidden_view == Some(view) {
                self.start_ui.hidden_view = None;
            }
        }
        self.playlist_ui.button = None;
        self.tabs_changed = true;
        self.update_layout();
    }

    /// Keeps clear of the toolbar's sidebar button while the sidebar is closed.
    fn playlist_toggle_inset(&self) -> f32 {
        if self.chrome.sidebar_open() { 0.0 } else { self.sidebar_button_room() }
    }

    /// The page follows the window and the sliding sidebar.
    fn place_playlist(&mut self) {
        let rect = self.chrome.playlist_rect(&self.config, self.logical_size());
        let inset = self.playlist_toggle_inset();
        self.playlist_ui.rect = rect;
        self.playlist_ui.inset = inset;
        self.playlist_ui.radius = self.config.layout.page_corner_radius;
    }

    /// The rows for the current search.
    fn playlist_rows(&mut self) -> Vec<RowModel> {
        let query = self.playlist_ui.query.clone();
        let shown = self.playlist.matching(&query);
        self.playlist_ui.shown = shown.iter().map(|&i| self.playlist.items[i].id).collect();
        let playing = self.playlist_current_item();
        let mut pending = false;
        let rows = shown
            .iter()
            .map(|&i| {
                let item = &self.playlist.items[i];
                let progress = self.playlist.progress.get(&item.id).copied();
                let thumb = self.playlist_ui.thumbs.get(item.id, &item.thumbnail, &mut pending);
                RowModel {
                    id: item.id,
                    title: item.title.clone(),
                    site_url: item.page_url.clone(),
                    detail: item_detail(item, progress),
                    thumb,
                    downloaded: item.dl_state == dl::DONE,
                    watched: item.watched,
                    playing: playing == Some(item.id),
                    selected: self.playlist.selected.contains(&item.id),
                    progress: progress.filter(|_| {
                        matches!(item.dl_state.as_str(), dl::DOWNLOADING | dl::QUEUED | dl::MERGING)
                    }),
                    failed: item.dl_state == dl::FAILED,
                }
            })
            .collect();
        // Thumbnails that didn't fit the frame's budget: draw again next frame.
        self.playlist.dirty = pending;
        rows
    }

    /// Everything the page shows, once per frame while it is open.
    pub(super) fn update_playlist_page(&mut self) {
        self.place_playlist();
        self.playlist_ui.thumbs.refill(self.config.playlist.thumbnails_per_frame.max(1));
        if self.playlist.dirty {
            self.playlist_ui.rows = self.playlist_rows();
            self.playlist_ui.name = self.config.playlist.list_name.clone();
            self.playlist_ui.summary = playlist::summary(&self.playlist.items);
        }
        self.playlist_playback_tick();
    }

    /// The player column for the page (the user's own timeline and volume win for a moment).
    fn set_player_view(&mut self, m: PlayerModel<'_>) {
        let remaining = if m.live {
            tr("Live").to_owned()
        } else if m.duration > 0.0 {
            format!("−{}", format_time(m.duration - m.elapsed))
        } else {
            String::new()
        };
        let mut position = if m.live {
            1.0
        } else if m.duration > 0.0 {
            (m.elapsed / m.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        if let Some((value, at)) = self.playlist_ui.scrubbed {
            if at.elapsed() < SETTLE {
                position = value;
            } else {
                self.playlist_ui.scrubbed = None;
            }
        }
        let mut volume = if m.muted { 0.0 } else { m.volume };
        if let Some((value, at)) = self.playlist_ui.volume_set {
            if at.elapsed() < SETTLE {
                volume = value;
            } else {
                self.playlist_ui.volume_set = None;
            }
        }
        let video = m.video.map(|v| {
            let image = page::image_id("video", &v.view);
            if self.playlist_ui.video_texture.as_ref().is_none_or(|(id, _)| *id != image) {
                self.playlist_ui.video_texture = Some((image, v.view.clone()));
            }
            let uv = axion_kit::Rect::new(v.uv.origin.x, v.uv.origin.y, v.uv.size.x, v.uv.size.y);
            page::Video { image, uv, aspect: v.aspect }
        });
        // The thumbnail behind the spinner takes the picture's place among the kit's images
        // (the area shows one or the other).
        let backdrop = m.backdrop.filter(|_| video.is_none()).map(|v| {
            let image = page::image_id("backdrop", &v.view);
            if self.playlist_ui.video_texture.as_ref().is_none_or(|(id, _)| *id != image) {
                self.playlist_ui.video_texture = Some((image, v.view.clone()));
            }
            let uv = axion_kit::Rect::new(v.uv.origin.x, v.uv.origin.y, v.uv.size.x, v.uv.size.y);
            page::Video { image, uv, aspect: v.aspect }
        });
        if video.is_none() && backdrop.is_none() {
            self.playlist_ui.video_texture = None;
        }
        let transfer = self.playlist_transfer(m.current);
        self.playlist_ui.player = PlayerView {
            title: m.title.to_owned(),
            site: m.site.to_owned(),
            elapsed: format_time(m.elapsed),
            remaining,
            position,
            loading: m.loading && !m.open_page,
            playing: m.playing,
            shuffle: m.shuffle,
            repeat: m.repeat,
            rate: format!("{}×", trim_rate(m.rate)),
            sleep: m.sleep,
            volume,
            muted: m.muted || m.volume <= 0.0,
            note: m.note.map(str::to_owned),
            open_page: m.open_page,
            detail: m.detail.map(str::to_owned),
            video,
            backdrop,
            transfer,
        };
    }

    /// The download under the video: the item in the player (running or failed), else the
    /// first item that downloads in the background.
    fn playlist_transfer(&self, current: Option<i64>) -> Option<page::Transfer> {
        let running = |id: i64| -> Option<page::Transfer> {
            let item = self.playlist.item(id)?;
            match item.dl_state.as_str() {
                dl::QUEUED | dl::DOWNLOADING | dl::MERGING => {
                    let stat = self.playlist.stats.get(&id);
                    let queued = item.dl_state == dl::QUEUED;
                    Some(page::Transfer {
                        item: id,
                        title: (current != Some(id)).then(|| item.title.clone()),
                        fraction: stat.and_then(crate::transfer::Stat::bar),
                        text: match stat {
                            Some(s) => s.text(),
                            None if queued => tr("Queued").to_owned(),
                            None => tr("Preparing…").to_owned(),
                        },
                        failed: false,
                    })
                }
                _ => None,
            }
        };
        if let Some(id) = current {
            if let Some(t) = running(id) {
                return Some(t);
            }
            let item = self.playlist.item(id)?;
            if item.dl_state == dl::FAILED {
                let reason = first_sentence(&item.dl_note);
                return Some(page::Transfer {
                    item: id,
                    title: None,
                    fraction: None,
                    text: if reason.is_empty() {
                        tr("Download failed").to_owned()
                    } else {
                        tr_fmt!("Download failed: {reason}", reason = reason)
                    },
                    failed: true,
                });
            }
        }
        self.playlist.items.iter().find_map(|i| running(i.id))
    }

    /// The item the player area is about: playing, being looked for, or failed.
    fn playlist_current_item(&self) -> Option<i64> {
        self.playlist
            .playback
            .as_ref()
            .map(|p| p.item)
            .or_else(|| self.playlist.resolving.as_ref().map(|r| r.item))
            .or_else(|| self.playlist.failure.as_ref().map(|f| f.item))
    }

    /// The item's thumbnail as the faint backdrop of the loading area.
    fn playlist_backdrop(&mut self, item: &PlaylistItem) -> Option<VideoPicture> {
        let mut pending = false;
        let thumb = self.playlist_ui.thumbs.get(item.id, &item.thumbnail, &mut pending);
        if pending {
            self.playlist.dirty = true;
        }
        thumb.map(|(view, size)| VideoPicture {
            view,
            uv: Rect { origin: Vec2::ZERO, size: Vec2::ONE },
            aspect: size.0 as f32 / size.1.max(1) as f32,
        })
    }

    /// A video that stays unplayable gives up after `playlist.load_timeout_seconds`: the player
    /// shows the load failure with *Retry* instead of a spinner that never ends.
    fn playlist_load_watchdog(&mut self, view: ViewId, loading: bool) {
        let limit = self.config.playlist.load_timeout_seconds;
        let Some(pb) = self.playlist.playback.as_mut() else { return };
        if !loading {
            pb.loading_since = None;
            return;
        }
        let since = *pb.loading_since.get_or_insert_with(Instant::now);
        // (The clock of a buffering stall restarts whenever frames play again.)
        if limit > 0.0 && since.elapsed().as_secs_f32() > limit {
            self.playlist_view_failed(view, "timeout", "the video never became playable");
        }
    }

    /// The player half with nothing playing: idle, looking for a video, or a message with
    /// *Open page*.
    fn playlist_player_idle(&mut self) {
        self.playlist_views.clear();
        let current = self.playlist_current_item().and_then(|id| self.playlist.item(id)).cloned();
        let site = current.as_ref().map(|i| display_host(&i.page_url)).unwrap_or_default();
        let loading = self.playlist.resolving.is_some();
        let (note, detail, open_page) = if loading {
            (Some(tr("Finding video…").to_owned()), None, false)
        } else if let Some(f) = &self.playlist.failure {
            // A headline and the reason under it, with Retry and Open Page.
            (Some(playlist::load_failed_headline().to_owned()), Some(f.message.clone()), true)
        } else {
            (None, None, false)
        };
        let backdrop = current.as_ref().filter(|_| loading).and_then(|i| self.playlist_backdrop(i));
        let model = PlayerModel {
            title: current.as_ref().map_or("", |i| i.title.as_str()),
            site: &site,
            elapsed: current.as_ref().map_or(0.0, |i| i.position),
            duration: current.as_ref().map_or(0.0, |i| i.duration),
            live: false,
            loading,
            playing: false,
            shuffle: self.playlist.shuffle,
            repeat: self.playlist.repeat,
            rate: self.playlist.rate,
            sleep: self.playlist.sleep != Sleep::Off,
            volume: self.config.playlist.volume,
            muted: self.config.playlist.muted,
            note: note.as_deref(),
            open_page,
            detail: detail.as_deref(),
            video: None,
            backdrop,
            current: current.as_ref().map(|i| i.id),
        };
        self.set_player_view(model);
        // Nothing left to show full screen.
        if self.playlist.fullscreen {
            self.playlist_set_fullscreen(false);
        }
    }

    /// The player half of the page, the saved position, the end of a video, the sleep timer.
    fn playlist_playback_tick(&mut self) {
        let now = Instant::now();
        // Sleep timer.
        if let Sleep::At(at) = self.playlist.sleep
            && now >= at
        {
            self.playlist.sleep = Sleep::Off;
            self.playlist_media(MediaAction::Pause);
        }
        self.playlist_resolve_tick();
        let fullscreen = self.playlist.fullscreen;
        let box_size = if fullscreen { self.page_rect().size } else { self.playlist_ui.video_area };
        let item = self.playlist.playback.as_ref().and_then(|p| self.playlist.item(p.item)).cloned();
        let Some(item) = item else {
            self.playlist_player_idle();
            return;
        };
        let Some(pb) = self.playlist.playback.as_ref() else { return };
        let view = pb.view;
        let player = pb.player().cloned();
        // The view follows the video area (the window in fullscreen).
        if box_size.x > 1.0 && (box_size - self.playlist_ui.view_size).abs().max_element() > 1.0 {
            self.playlist_ui.view_size = box_size;
            self.engine.resize(view, ViewSize { logical: box_size, scale: self.scale() });
        }
        self.engine.request_frame(view);
        let frame = self.engine.frame(view);
        let picture = frame.as_ref().map(|f| {
            let tex = Vec2::new(f.texture.width() as f32, f.texture.height() as f32);
            // The view is the video on black: its picture is the video's part of the frame.
            let (aspect, uv) = match &player {
                Some(p) if p.vw > 0.0 => (p.aspect(), letterbox(tex, p.aspect())),
                _ => (tex.x / tex.y.max(1.0), Rect { origin: Vec2::ZERO, size: Vec2::ONE }),
            };
            VideoPicture { view: self.playlist_views.view(view, &f.texture), uv, aspect }
        });
        // Sound without a picture (music, a podcast, a "video" that is only its audio track): the
        // area shows the item's cover instead of black.
        let audio_only = player.as_ref().is_some_and(|p| p.audio_only() && p.is_playing());
        let mut cover_pending = false;
        let picture = if audio_only {
            let cover = self.playlist_ui.thumbs.get(item.id, &item.thumbnail, &mut cover_pending);
            cover.map(|(view, size)| VideoPicture {
                view,
                uv: Rect { origin: Vec2::ZERO, size: Vec2::ONE },
                aspect: size.0 as f32 / size.1.max(1) as f32,
            })
        } else {
            picture
        };
        if cover_pending {
            self.playlist.dirty = true;
        }
        // A live stream's timer starts at 0:00 when watching begins, not at its server clock.
        let live_origin = match (&player, self.playlist.playback.as_mut()) {
            (Some(p), Some(pb)) if p.live => Some(*pb.live_origin.get_or_insert(p.time)),
            _ => None,
        };
        let (elapsed, duration, playing) =
            player.as_ref().map_or((item.position, item.duration, false), |p| {
                let time = live_origin.map_or(p.time, |origin| (p.time - origin).max(0.0));
                (time, if p.live { 0.0 } else { p.duration.max(item.duration) }, p.is_playing())
            });
        // Loading, ready or failed, from what the media view reports (not from the picture:
        // pausing, or a thumbnail, must not look like a video that is there).
        let phase = playlist::load_phase(&playlist::LoadInput {
            failed: false,
            reported: player.is_some(),
            ended: player.as_ref().is_some_and(|p| p.ended),
            ready_state: player.as_ref().and_then(|p| p.ready),
            buffering: player.as_ref().is_some_and(|p| p.loading),
            has_size: player.as_ref().is_some_and(|p| p.vw > 0.0 || p.kind == axion_media::Kind::Audio),
            audio_only,
        });
        let loading = phase == playlist::LoadPhase::Loading;
        // A frame of the video itself stays under a buffering spinner; before the first frame
        // the area is dark with the item's thumbnail faint behind the spinner.
        let has_frame = player.as_ref().is_some_and(|p| p.vw > 0.0);
        let show_video = player.is_some() && (!loading || has_frame);
        let backdrop = if loading && !show_video { self.playlist_backdrop(&item) } else { None };
        let note = if audio_only && picture.is_none() {
            Some(tr("Audio only"))
        } else if loading && !show_video {
            Some(tr("Loading…"))
        } else {
            None
        };
        self.playlist_load_watchdog(view, loading);
        let model = PlayerModel {
            title: &item.title,
            site: &display_host(&item.page_url),
            elapsed,
            duration,
            live: player.as_ref().is_some_and(|p| p.live),
            loading,
            playing,
            shuffle: self.playlist.shuffle,
            repeat: self.playlist.repeat,
            rate: player.as_ref().map_or(self.playlist.rate, |p| p.rate),
            sleep: self.playlist.sleep != Sleep::Off,
            volume: self.config.playlist.volume,
            muted: self.config.playlist.muted,
            note,
            open_page: false,
            detail: None,
            video: if show_video { picture } else { None },
            backdrop,
            current: Some(item.id),
        };
        self.set_player_view(model);

        let Some(player) = player else { return };
        // The play button over the picture asked for the fullscreen player.
        if self.playlist_ui.fullscreen_when_ready && !loading {
            self.playlist_ui.fullscreen_when_ready = false;
            self.playlist_set_fullscreen(true);
        }
        // The first time the player is ready: take over (local), speed, resume, play.
        self.playlist_start_playback(view, &player);
        self.playlist_follow_playback(&item, &player, frame.as_ref());
    }

    /// What goes with a playing video: its saved position, its length, a thumbnail from its
    /// own picture, and its end.
    fn playlist_follow_playback(
        &mut self,
        item: &PlaylistItem,
        player: &axion_media::Player,
        frame: Option<&axion_engine::Frame>,
    ) {
        let now = Instant::now();
        // The saved position, now and then.
        let interval = Duration::from_secs_f32(self.config.playlist.position_save_seconds.max(0.5));
        let due = self.playlist.playback.as_ref().is_some_and(|p| p.saved_at.elapsed() >= interval);
        let paused = self.playlist.playback.as_ref().is_some_and(|p| p.was_playing) && !player.is_playing();
        if due && player.is_playing() || player.ended || paused {
            self.save_item_progress(item.id, player);
            if let Some(pb) = &mut self.playlist.playback {
                pb.saved_at = now;
            }
        }
        if let Some(pb) = &mut self.playlist.playback {
            pb.was_playing = player.is_playing();
        }
        if player.duration > 0.0 && (item.duration - player.duration).abs() > 1.0 {
            if let Some(store) = self.store.as_ref() {
                let _ = store.set_playlist_duration(item.id, player.duration);
            }
            if let Some(i) = self.playlist.items.iter_mut().find(|i| i.id == item.id) {
                i.duration = player.duration;
            }
            self.playlist.dirty = true;
        }
        // A picture for the row from the video itself (the view shows nothing else).
        let waited = self.playlist.playback.as_ref().is_some_and(|p| !p.thumb_done);
        if waited
            && item.thumbnail.is_empty()
            && player.time >= f64::from(self.config.playlist.thumbnail_frame_after_seconds)
            && player.vw > 0.0
            && let Some(f) = frame
        {
            let tex = Vec2::new(f.texture.width() as f32, f.texture.height() as f32);
            let uv = letterbox(tex, player.aspect());
            self.save_thumbnail_from_texture(item.id, &f.texture, uv);
            self.mark_thumb_done();
        } else if waited && !item.thumbnail.is_empty() {
            self.mark_thumb_done();
        }
        // The end: sleep, repeat, the next.
        let ended = player.ended && self.playlist.playback.as_ref().is_some_and(|p| !p.ended_handled);
        if ended {
            if let Some(pb) = &mut self.playlist.playback {
                pb.ended_handled = true;
            }
            self.playlist_ended(item.id);
        }
    }

    /// While Picture in Picture plays the video without the page: the position keeps being
    /// saved, and the end of the video ends it.
    pub(super) fn playlist_background_tick(&mut self) {
        let Some(pb) = self.playlist.playback.as_ref() else { return };
        let (item, player) = (pb.item, pb.player().cloned());
        let Some(player) = player else { return };
        let interval = Duration::from_secs_f32(self.config.playlist.position_save_seconds.max(0.5));
        let paused = pb.was_playing && !player.is_playing();
        if pb.saved_at.elapsed() >= interval && player.is_playing() || player.ended || paused {
            self.save_item_progress(item, &player);
            if let Some(pb) = &mut self.playlist.playback {
                pb.saved_at = Instant::now();
            }
        }
        if let Some(pb) = &mut self.playlist.playback {
            pb.was_playing = player.is_playing();
        }
        if player.ended {
            self.stop_playlist_playback(false);
            if let Some(pip) = &mut self.pip {
                pip.hide();
            }
        }
    }

    fn mark_thumb_done(&mut self) {
        if let Some(pb) = &mut self.playlist.playback {
            pb.thumb_done = true;
        }
    }

    /// Saves where `player` is in item `id`.
    fn save_item_progress(&mut self, id: i64, player: &axion_media::Player) {
        // A live stream has no position to come back to (and is never "watched").
        if player.live {
            return;
        }
        let (position, watched) = playlist::progress(player.time, player.duration, &self.config.playlist);
        tracing::debug!(item = id, media_time = player.time, position, watched, "Playlist position saved");
        let watched = watched || self.playlist.item(id).is_some_and(|i| i.watched);
        if let Some(store) = self.store.as_ref()
            && let Err(e) = store.set_playlist_progress(id, position, watched)
        {
            tracing::warn!("saving the playback position failed: {e}");
        }
        let mut now_watched = false;
        if let Some(i) = self.playlist.items.iter_mut().find(|i| i.id == id) {
            if i.watched != watched {
                self.playlist.dirty = true;
                now_watched = watched;
            }
            i.position = position;
            i.watched = watched;
        }
        // `playlist.remove_watched_downloads`: its file goes once it was watched.
        if now_watched && self.config.playlist.remove_watched_downloads {
            self.prune_playlist_downloads();
        }
    }

    /// Sends the commands a freshly loaded playback view needs, once.
    fn playlist_start_playback(&mut self, view: ViewId, player: &axion_media::Player) {
        let Some(pb) = &mut self.playlist.playback else { return };
        if pb.started || (player.duration <= 0.0 && player.src.is_empty()) {
            return;
        }
        pb.started = true;
        tracing::info!(item = pb.item, seek = ?pb.seek, autoplay = pb.autoplay, "Playlist playback started");
        let (local, autoplay, seek) = (pb.local, pb.autoplay, pb.seek.take());
        let rate = self.playlist.rate;
        let id = player.id.clone();
        let mut commands = Vec::new();
        if local || self.playlist.fullscreen {
            commands.push(MediaAction::Takeover(true));
        }
        // Every Playlist video plays at the shared volume.
        commands.extend(crate::playlist::volume_actions(&self.config.playlist));
        if (rate - 1.0).abs() > 0.01 {
            commands.push(MediaAction::Rate(rate));
        }
        if let Some(seek) = seek.filter(|&s| s > 0.0) {
            commands.push(MediaAction::Seek(seek));
        }
        if autoplay {
            commands.push(MediaAction::Play);
        }
        for action in commands {
            self.media_command(view, &MediaCommand::new(&id, action));
        }
    }

    /// A video of the page's player ended.
    fn playlist_ended(&mut self, id: i64) {
        if self.playlist.sleep == Sleep::EndOfVideo {
            self.playlist.sleep = Sleep::Off;
            return;
        }
        if !self.config.playlist.autoadvance && self.playlist.repeat != Repeat::One {
            return;
        }
        let shown = self.playlist_ui.shown.clone();
        let current = shown.iter().position(|&i| i == id);
        let random = self.playlist.random();
        match playlist::step_index(
            shown.len(),
            current,
            true,
            self.playlist.shuffle,
            self.playlist.repeat,
            random,
        ) {
            Some(next) if Some(next) == current => {
                // The same video again.
                self.playlist_media(MediaAction::Seek(0.0));
                self.playlist_media(MediaAction::Play);
                if let Some(pb) = &mut self.playlist.playback {
                    pb.ended_handled = false;
                }
            }
            Some(next) => {
                let start = shown[next];
                self.playlist_play(start);
            }
            None => {}
        }
    }

    /// A command to the page's player.
    pub(super) fn playlist_media(&mut self, action: MediaAction) {
        let Some(pb) = &self.playlist.playback else { return };
        let Some(id) = pb.player().map(|p| p.id.clone()) else { return };
        let view = pb.view;
        self.media_command(view, &MediaCommand::new(&id, action));
    }

    /// What plays in the player area for an item.
    fn playlist_target(&self, item: &PlaylistItem) -> Target {
        if let Some(file) = downloaded_file(item) {
            return Target::Local(file);
        }
        if let Some(path) = item.media_url.as_deref().and_then(playlist::path_from_file_url)
            && path.exists()
        {
            return Target::Local(path);
        }
        if let Some(source) = MediaSource::from_json(&item.source) {
            // A live channel's address is signed for minutes: look at the page again.
            if source.live && item.page_url.starts_with("http") {
                return Target::Find;
            }
            return if source.playable() {
                Target::Source(source)
            } else {
                Target::Unplayable(axion_media::WHY_DASH)
            };
        }
        // Saved before sources were captured: a plain file's address is the source.
        if let Some(url) = item.media_url.as_deref().filter(|u| u.starts_with("http"))
            && let Source::Direct(url) = playlist::classify(url)
        {
            return Target::Source(MediaSource::new(&url, axion_media::StreamKind::File, &item.page_url));
        }
        Target::Find
    }

    /// Plays an item in the page's player: its downloaded file or captured source in a media
    /// view; an item without a source gets it found first. Never the page itself.
    pub(super) fn playlist_play(&mut self, id: i64) {
        let Some(item) = self.playlist.item(id).cloned() else { return };
        self.stop_playlist_playback(true);
        self.cancel_resolve();
        self.playlist.failure = None;
        self.playlist.dirty = true;
        self.pause_resting_page();
        self.playlist_ui.reveal = Some(id);
        match self.playlist_target(&item) {
            Target::Local(path) => self.playlist_open_view(&item, &playlist::file_url(&path), None, true),
            Target::Source(source) => {
                let fresh = false;
                self.playlist_open_source(&item, source, fresh);
            }
            Target::Unplayable(why) => self.playlist_fail(id, playlist::unsupported_text(why)),
            Target::Find => self.playlist_resolve_start(&item),
        }
    }

    /// The page below the Playlist stops playing (its video would play along with the one
    /// the Playlist starts).
    fn pause_resting_page(&mut self) {
        let Some(view) = self.playlist_ui.resting else { return };
        let Some(player) = self.primary_player(view).filter(|p| p.is_playing()).map(|p| p.id.clone()) else {
            return;
        };
        let pause = MediaCommand::new(&player, MediaAction::Pause);
        self.engine.run_script(view, &pause.script(), false);
    }

    fn playlist_open_source(&mut self, item: &PlaylistItem, source: MediaSource, fresh: bool) {
        let token = self.media_service.register(&source);
        let url = media_view::view_url(&token);
        self.playlist_open_view(item, &url, Some((source, token)), fresh);
    }

    /// Opens the media view at `url`: a saved file, or `axion://media/` with a source.
    fn playlist_open_view(
        &mut self,
        item: &PlaylistItem,
        url: &str,
        source: Option<(MediaSource, String)>,
        fresh: bool,
    ) {
        let size = {
            let s = self.playlist_ui.video_area;
            if self.playlist.fullscreen {
                self.page_rect().size
            } else if s.x > 1.0 {
                s
            } else {
                Vec2::new(640.0, 360.0)
            }
        };
        let options = MediaViewOptions {
            headers: source.as_ref().map(|(s, _)| s.headers()).unwrap_or_default(),
            page_url: item.page_url.clone(),
            allow_prefix: if source.is_some() { media_view::view_prefix() } else { url.to_owned() },
        };
        match self.engine.create_view(url, ViewSize { logical: size, scale: self.scale() }, false) {
            Ok(view) => {
                // Before anything is requested: no navigation away, the source's headers.
                self.engine.set_media_view(view, Some(options));
                self.playlist_ui.view_size = size;
                self.engine.set_hidden(view, false);
                let local = source.is_none();
                let token = source.map(|(_, token)| token);
                self.playlist.playback = Some(Playback {
                    live_origin: None,
                    item: item.id,
                    view,
                    media: None,
                    seek: Some(playlist::resume_position(item, &self.config.playlist)),
                    autoplay: true,
                    thumb_done: !item.thumbnail.is_empty(),
                    local,
                    token,
                    fresh,
                    started: false,
                    saved_at: Instant::now(),
                    ended_handled: false,
                    was_playing: false,
                    loading_since: None,
                });
                // This is the video to continue watching next time.
                if let Some(store) = self.store.as_ref()
                    && let Err(e) = store.mark_playlist_played(item.id, unix_now())
                {
                    tracing::warn!("remembering the last played video failed: {e}");
                }
                if let Some(i) = self.playlist.items.iter_mut().find(|i| i.id == item.id) {
                    i.played_at = unix_now();
                }
                tracing::info!(item = item.id, resume = ?self.playlist.playback.as_ref().and_then(|p| p.seek), "Playlist playback opened");
                self.playlist.dirty = true;
            }
            Err(e) => {
                tracing::error!("opening a video failed: {e:#}");
                self.playlist_fail(item.id, tr("Couldn’t open this video."));
            }
        }
    }

    /// Ends the page's playback (saving where it was).
    pub(super) fn stop_playlist_playback(&mut self, save: bool) {
        let Some(pb) = self.playlist.playback.take() else { return };
        if save && let Some(player) = pb.player() {
            self.save_item_progress(pb.item, player);
        }
        if let Some(token) = &pb.token {
            self.media_service.forget(token);
        }
        self.engine.close_view(pb.view);
        self.playlist.dirty = true;
    }

    // ---- finding the source of an item saved without one ----

    /// Loads the item's page in a view nobody sees, muted, just long enough for the bridge and
    /// the network to show where the video comes from. The player area says so meanwhile.
    fn playlist_resolve_start(&mut self, item: &PlaylistItem) {
        if !item.page_url.starts_with("http") {
            self.playlist_fail(item.id, tr("This video has no address to play from."));
            return;
        }
        let size = ViewSize { logical: Vec2::new(1280.0, 720.0), scale: self.scale() };
        match self.engine.create_view(&item.page_url, size, false) {
            Ok(view) => {
                self.engine.set_audio_muted(view, true);
                self.playlist.sniffed.remove(&view);
                self.playlist.resolving = Some(Resolving {
                    item: item.id,
                    view,
                    started: Instant::now(),
                    media: None,
                    unsupported: None,
                    clicked_at: None,
                });
                self.playlist.dirty = true;
            }
            Err(e) => {
                tracing::error!("opening {} to find its video failed: {e:#}", item.page_url);
                self.playlist_fail(item.id, tr("Couldn’t open this video’s page."));
            }
        }
    }

    pub(super) fn cancel_resolve(&mut self) {
        if let Some(r) = self.playlist.resolving.take() {
            self.engine.close_view(r.view);
            self.playlist.sniffed.remove(&r.view);
            self.playlist.dirty = true;
        }
    }

    /// Checks whether the hidden page has shown its video yet (once per frame).
    fn playlist_resolve_tick(&mut self) {
        let Some(r) = &self.playlist.resolving else { return };
        let (id, view, started) = (r.item, r.view, r.started);
        let Some(item) = self.playlist.item(id).cloned() else {
            self.cancel_resolve();
            return;
        };
        let cfg = self.config.playlist.clone();
        let sniffed = self.playlist.sniffed.get(&view).map_or(&[][..], Vec::as_slice);
        let found = playlist::resolve_capture(r.media.as_ref(), &item.page_url, sniffed);
        let now = Instant::now();
        match found {
            Capture::Found(source) => {
                let was_live = MediaSource::from_json(&item.source).is_some_and(|s| s.live);
                let seen_live = r.media.as_ref().and_then(|m| m.primary()).is_some_and(|p| p.live);
                let source = source.with_live(was_live || seen_live);
                self.set_item_source(id, &source);
                self.cancel_resolve();
                self.playlist_open_source(&item, source, true);
                return;
            }
            Capture::Unsupported(why) => {
                if let Some(r) = &mut self.playlist.resolving {
                    let since = r.unsupported.filter(|(_, w)| *w == why).map_or(now, |(t, _)| t);
                    r.unsupported = Some((since, why));
                }
            }
            Capture::Nothing => {
                if let Some(r) = &mut self.playlist.resolving {
                    r.unsupported = None;
                }
            }
        }
        let Some(r) = &self.playlist.resolving else { return };
        if let Some((since, why)) = r.unsupported
            && since.elapsed().as_secs_f32() >= cfg.resolve_settle_seconds
        {
            self.playlist_fail(id, playlist::unsupported_text(why));
            return;
        }
        if started.elapsed().as_secs_f32() >= cfg.resolve_timeout_seconds {
            self.playlist_fail(id, tr("Couldn’t find a video on this page."));
            return;
        }
        // Site players often load their video only after a click.
        let wait = Duration::from_secs_f32(cfg.resolve_click_seconds.max(0.2));
        let due = r.clicked_at.is_none_or(|t| t.elapsed() >= wait);
        let click = r.media.as_ref().and_then(|m| {
            m.real_players()
                .filter(|p| {
                    p.kind == axion_media::Kind::Video && !p.native && p.area() > 0.0 && !p.is_playing()
                })
                .max_by(|a, b| a.area().total_cmp(&b.area()))
                .map(|p| Vec2::new(p.x + p.w / 2.0, p.y + p.h / 2.0))
        });
        if due && let Some(at) = click {
            if let Some(r) = &mut self.playlist.resolving {
                r.clicked_at = Some(now);
            }
            self.click_page(view, at);
        }
    }

    /// Capture aid (`--open=playlist-fail[:code]`): opens the page and shows the failure state of
    /// the first item (a made-up one when the list is empty).
    pub(super) fn capture_playlist_failure(&mut self, code: &str) {
        self.open_playlist();
        if self.playlist.items.is_empty()
            && let Some(store) = self.store.as_ref()
        {
            let c = Candidate {
                player: "capture:1".into(),
                title: "A video that does not play".into(),
                page_url: "https://example.com/watch".into(),
                media_url: Some("https://example.com/video.mp4".into()),
                source: playlist::classify("https://example.com/video.mp4"),
                thumb_url: None,
                duration: 125.0,
                position: 0.0,
                rect: (0.0, 0.0, 1.0, 1.0),
                dpr: 1.0,
                capture: Capture::Nothing,
                dash: None,
            };
            playlist::add(store, &self.config, &c, 1);
            self.playlist.reload(self.store.as_ref(), &self.config);
        }
        if let Some(id) = self.playlist.items.first().map(|i| i.id) {
            self.playlist_fail(id, playlist::failure_text(code));
        }
    }

    /// Capture aid (`playlist-state:download:45`, `playlist-state:failed`): the first item shows
    /// a download at 45 % (with bytes and speed), or a failed one with its reason. Seed items
    /// first (`playlist-seed:6`).
    pub(super) fn capture_playlist_state(&mut self, what: &str) {
        self.open_playlist();
        let Some(id) = self.playlist.items.first().map(|i| i.id) else { return };
        match what.split_once(':').unwrap_or((what, "")) {
            ("download", percent) => {
                let fraction = percent.parse::<f32>().unwrap_or(45.0).clamp(0.0, 100.0) / 100.0;
                let total = 27_300_000u64;
                let mut stat = crate::transfer::Stat::new(0.0);
                stat.update(
                    4.0,
                    &axion_mediadl::Progress {
                        phase: axion_mediadl::Phase::Downloading,
                        received: (total as f32 * fraction) as u64,
                        total: Some(total),
                        fraction: Some(fraction),
                    },
                );
                self.playlist.stats.insert(id, stat);
                self.playlist.progress.insert(id, Some(fraction));
                self.set_item_download(id, dl::DOWNLOADING, "", 0, "");
                // A second item waits in the queue.
                if let Some(second) = self.playlist.items.get(1).map(|i| i.id) {
                    self.playlist.progress.insert(second, None);
                    self.set_item_download(second, dl::QUEUED, "", 0, "");
                }
            }
            ("failed", _) => {
                let note = axion_mediadl::Failure::Forbidden(403).text();
                self.set_item_download(id, dl::FAILED, "", 0, &note);
            }
            (other, _) => tracing::warn!("playlist-state:{other} is not a known state"),
        }
        self.playlist.dirty = true;
    }

    /// Capture aid (`playlist-seed:N`): N made-up videos with painted thumbnails (some
    /// downloaded, watched or half seen), for pictures of the page.
    pub(super) fn capture_playlist_seed(&mut self, n: usize) {
        const TITLES: [&str; 6] = [
            "Morning light over the harbour",
            "How a mechanical watch works",
            "Ten minutes of rain on a tin roof",
            "Cooking risotto the slow way",
            "The night train to the north",
            "A short history of typefaces",
        ];
        const SITES: [&str; 4] =
            ["video.example.com", "media.example.org", "clips.example.net", "example.com"];
        let Some(store) = self.store.as_ref() else { return };
        let mut added = Vec::new();
        for i in 0..n {
            let site = SITES[i % SITES.len()];
            let url = format!("https://{site}/watch/{i}");
            let c = Candidate {
                player: format!("capture:{i}"),
                // The first two carry release-style file names (the title cleaner's case).
                title: match i {
                    0 => "Magic.Repo.Man.S01E11.German.Subbed.1080p.AAC.WebRip.x264-GSD.mp4".to_owned(),
                    1 => "The.Office.S02E01.The.Dundies.720p.WEB-DL.DD5.1.H.264.mkv".to_owned(),
                    _ => format!("{} {}", TITLES[i % TITLES.len()], i / TITLES.len() + 1),
                },
                page_url: url.clone(),
                media_url: Some(format!("{url}.mp4")),
                source: playlist::classify(&format!("{url}.mp4")),
                thumb_url: None,
                duration: 95.0 + 211.0 * i as f64,
                position: 0.0,
                rect: (0.0, 0.0, 1.0, 1.0),
                dpr: 1.0,
                capture: Capture::Nothing,
                dash: None,
            };
            if let Added::New(id) = playlist::add(store, &self.config, &c, i as i64 + 1) {
                if i % 4 == 1 {
                    let _ = store.set_playlist_progress(id, c.duration * 0.4, i % 8 == 1);
                }
                if i % 5 == 2 {
                    let _ =
                        store.set_playlist_download(id, dl::DONE, "", 48_000_000 + i as i64 * 1_000_000, "");
                }
                added.push((id, i));
            }
        }
        for (id, i) in added {
            // A diagonal gradient in a colour of its own, with a lighter disc.
            let hue = i as f32 / n.max(1) as f32;
            let base = |shift: f32| ((hue + shift).fract() * std::f32::consts::TAU).cos() * 0.5 + 0.5;
            let (r, g, b) = (base(0.0), base(1.0 / 3.0), base(2.0 / 3.0));
            let image = image::RgbaImage::from_fn(320, 180, |x, y| {
                let t = (x as f32 / 320.0 + y as f32 / 180.0) / 2.0;
                let d = ((x as f32 - 200.0).powi(2) + (y as f32 - 80.0).powi(2)).sqrt();
                let light = if d < 46.0 { 0.35 } else { 0.0 };
                let px = |c: f32| (((c * (0.55 + 0.45 * t)) + light).min(1.0) * 255.0) as u8;
                image::Rgba([px(r), px(g), px(b), 255])
            });
            self.save_thumbnail(id, image);
        }
        self.playlist.reload(self.store.as_ref(), &self.config);
        self.playlist.dirty = true;
    }

    /// The item can't play in the player area; it says why, with a button to open the page.
    pub(super) fn playlist_fail(&mut self, item: i64, message: &str) {
        self.cancel_resolve();
        self.playlist.failure = Some(Failure { item, message: message.to_owned() });
        self.playlist.dirty = true;
    }

    /// The media view could not play its source.
    pub(super) fn playlist_view_failed(&mut self, view: ViewId, code: &str, detail: &str) {
        let Some(pb) = self.playlist.playback.as_ref().filter(|p| p.view == view) else { return };
        let (id, fresh, local) = (pb.item, pb.fresh, pb.local);
        tracing::warn!(%code, %detail, fresh, "the Playlist's media view failed");
        self.stop_playlist_playback(true);
        let item = self.playlist.item(id).cloned();
        match item {
            // A saved link may have expired (signed addresses): look at the page once more.
            // (A video that can't be decoded won't be any better from a fresh address.)
            Some(item) if !fresh && !local && code != "codec" => {
                self.playlist.failure = None;
                self.playlist_resolve_start(&item);
            }
            _ => self.playlist_fail(id, playlist::failure_text(code)),
        }
    }

    fn set_item_source(&mut self, id: i64, source: &MediaSource) {
        if let Some(store) = self.store.as_ref()
            && let Err(e) = store.set_playlist_source(id, &source.to_json())
        {
            tracing::warn!("saving a Playlist item's source failed: {e}");
        }
        self.playlist.reload(self.store.as_ref(), &self.config);
    }

    // ---- engine reports ----

    /// A media response passed a view's network stack.
    pub(super) fn playlist_sniffed(
        &mut self,
        view: ViewId,
        url: String,
        mime: String,
        referer: String,
        headers: Vec<(String, String)>,
    ) {
        tracing::debug!(?view, %url, %mime, %referer, "media response sniffed");
        let limit = self.config.playlist.sniff_limit as usize;
        let list = self.playlist.sniffed.entry(view).or_default();
        playlist::remember_sniffed(list, Sniffed { url, mime, referer, headers }, limit);
    }

    /// A view starts a new page: what its network showed before is no longer about it.
    pub(super) fn playlist_forget_sniffed(&mut self, view: ViewId) {
        self.playlist_recordings_check(view, None, true);
        if self.playlist.resolving.as_ref().is_some_and(|r| r.view == view) {
            return;
        }
        self.playlist.sniffed.remove(&view);
    }

    // ---- Axion's fullscreen player on the playback ----

    /// Whether `view` is the Playlist's playback view.
    pub(super) fn is_playback_view(&self, view: ViewId) -> bool {
        self.playlist.playback.as_ref().is_some_and(|p| p.view == view)
    }

    /// The cover Axion's fullscreen player and PiP show for sound without a picture: the
    /// Playlist item's thumbnail, else the Now Playing artwork, else the site's icon.
    pub(super) fn audio_cover(&mut self, view: ViewId) -> Option<Thumb> {
        if let Some(item) = self
            .playlist
            .playback
            .as_ref()
            .filter(|p| p.view == view)
            .and_then(|p| self.playlist.item(p.item))
            .cloned()
        {
            // The thumbnail cache is refilled by the page, which is not open in fullscreen.
            self.playlist_ui.thumbs.refill(1);
            let mut pending = false;
            let cover = self.playlist_ui.thumbs.get(item.id, &item.thumbnail, &mut pending);
            return cover.or_else(|| self.favicons.get(&item.page_url));
        }
        if self.now_playing == Some(view)
            && let Some(art) = self.now_art.image()
        {
            return Some(art);
        }
        let url = find_tab(&self.tabs, &self.parked, view)?.url.clone();
        self.favicons.get(&url)
    }

    /// The media state Axion's players (fullscreen, PiP) use for a view: a tab's, or the
    /// Playlist playback's.
    pub(super) fn media_of(&self, view: ViewId) -> Option<(&PageMedia, f32)> {
        if let Some(pb) = self.playlist.playback.as_ref().filter(|p| p.view == view) {
            let media = pb.media.as_ref()?;
            return Some((media, if media.dpr > 0.0 { media.dpr } else { self.scale() }));
        }
        let media = find_tab(&self.tabs, &self.parked, view)?.media.as_ref()?;
        Some((media, if media.dpr > 0.0 { media.dpr } else { self.scale() }))
    }

    /// Axion's fullscreen player takes over the playback directly (no tab, no page), at the
    /// same position; leaving goes back to the Playlist page.
    pub(super) fn playlist_set_fullscreen(&mut self, on: bool) {
        if on == self.playlist.fullscreen {
            return;
        }
        // The controls change under the pointer: nothing stays held.
        self.release_pointer_holds();
        if on {
            if self.playlist.playback.is_none() || !self.playlist_open() {
                return;
            }
            self.playlist.fullscreen = true;
            self.chrome.set_page_fullscreen(true);
            // The player is for the video covering its view.
            self.playlist_media(MediaAction::Takeover(true));
        } else {
            self.playlist.fullscreen = false;
            self.chrome.set_page_fullscreen(false);
            if self.playlist_open() {
                self.playlist.dirty = true;
            }
        }
        let window = on || self.chrome.presentation();
        self.window.set_fullscreen(window.then_some(Fullscreen::Borderless(None)));
        self.update_layout();
        self.player.wake();
    }

    /// Picture in Picture for the playback: the video keeps playing in its view.
    fn playlist_picture_in_picture(&mut self) {
        let Some(pb) = &self.playlist.playback else { return };
        let (view, player) = (pb.view, pb.player().cloned());
        if let Some(player) = player {
            self.playlist_set_fullscreen(false);
            self.start_pip(view, player);
        }
    }

    /// Picture in Picture ended: its × stops the video, "back" shows the Playlist again.
    pub(super) fn playlist_pip_ended(&mut self, show: bool) {
        if show {
            self.open_playlist();
        } else if !self.playlist_open() {
            self.stop_playlist_playback(true);
        }
    }

    // ---- the page's buttons ----

    pub(super) fn playlist_action(&mut self, action: PageAction) {
        let ids = self.playlist_ui.shown.clone();
        let below = |r: axion_kit::Rect| crate::menu::MenuAnchor::Below(Rect::new(r.x, r.y, r.w, r.h));
        if !matches!(action, PageAction::Seek(_) | PageAction::Volume(_)) {
            self.context_menus.close_for(crate::menu::MenuOwner::Playlist);
        }
        match action {
            PageAction::Close => self.close_playlist(),
            PageAction::PlayAll => {
                if let Some(&first) = ids.first() {
                    self.playlist_play(first);
                }
            }
            PageAction::Edit => {
                self.playlist.editing = !self.playlist.editing;
                self.playlist.selected.clear();
                self.playlist.dirty = true;
            }
            PageAction::Sort(anchor) => {
                let items = playlist::SORTS
                    .iter()
                    .map(|&(sort, name, icon)| {
                        let mut item =
                            MenuItem::new(icon, tr(name), MenuAction::Playlist(Command::Sort(sort)));
                        item.checked = self.config.playlist.sort == sort;
                        item
                    })
                    .collect();
                self.context_menus.open(below(anchor), items, crate::menu::MenuOwner::Playlist);
            }
            PageAction::Add(anchor) => self.open_add_menu(below(anchor)),
            PageAction::PictureInPicture => self.playlist_picture_in_picture(),
            PageAction::Fullscreen => {
                if self.playlist.playback.is_some() {
                    if !self.playlist_ui.player.playing {
                        self.playlist_media(MediaAction::Play);
                    }
                    self.playlist_set_fullscreen(true);
                } else if let Some(id) = self.playlist_current_item().or_else(|| ids.first().copied()) {
                    self.playlist_ui.fullscreen_when_ready = true;
                    self.playlist_play(id);
                }
            }
            PageAction::Retry => {
                if let Some(id) = self.playlist.failure.as_ref().map(|f| f.item) {
                    self.playlist_play(id);
                }
            }
            PageAction::CancelDownload(id) => self.playlist_cancel_download(id),
            PageAction::RetryDownload(id) => self.playlist_download(id),
            PageAction::OpenPage => {
                if let Some(id) = self.playlist.failure.as_ref().map(|f| f.item) {
                    self.playlist_open_in_tab(id, false);
                }
            }
            PageAction::Mute => self.playlist_volume(&[MediaAction::Mute(!self.config.playlist.muted)]),
            PageAction::Shuffle => self.playlist.shuffle = !self.playlist.shuffle,
            PageAction::Repeat => self.playlist.repeat = self.playlist.repeat.next(),
            PageAction::Previous | PageAction::Next => {
                let current =
                    self.playlist.playback.as_ref().and_then(|p| ids.iter().position(|&i| i == p.item));
                let random = self.playlist.random();
                let forward = action == PageAction::Next;
                // Wrapping at the ends is what the buttons do (repeat only matters when a
                // video ends).
                let next = playlist::step_index(
                    ids.len(),
                    current,
                    forward,
                    self.playlist.shuffle,
                    Repeat::All,
                    random,
                );
                if let Some(&id) = next.and_then(|n| ids.get(n)) {
                    self.playlist_play(id);
                }
            }
            PageAction::PlayPause => {
                if self.playlist.playback.is_some() {
                    self.playlist_media(MediaAction::Toggle);
                } else if let Some(&first) = ids.first() {
                    self.playlist_play(first);
                }
            }
            PageAction::Speed(anchor) => {
                let mut speeds: Vec<(usize, f32)> =
                    self.config.media.playback_speeds.iter().copied().enumerate().collect();
                speeds.sort_by(|a, b| b.1.total_cmp(&a.1));
                let rate = self.playlist.rate;
                let items = speeds
                    .into_iter()
                    .map(|(i, s)| {
                        let mut item = MenuItem::new(
                            Icon::Gauge,
                            &format!("{s}×"),
                            MenuAction::Playlist(Command::Speed(i)),
                        );
                        item.checked = (f64::from(s) - rate).abs() < 0.01;
                        item
                    })
                    .collect();
                self.context_menus.open(below(anchor), items, crate::menu::MenuOwner::Playlist);
            }
            PageAction::Sleep(anchor) => {
                let sleep = self.playlist.sleep;
                let mut items =
                    vec![MenuItem::new(Icon::Moon, tr("Off"), MenuAction::Playlist(Command::SleepOff))];
                items[0].checked = sleep == Sleep::Off;
                for (i, minutes) in self.config.playlist.sleep_timer_minutes.iter().enumerate() {
                    items.push(MenuItem::new(
                        Icon::History,
                        &playlist::sleep_label(*minutes),
                        MenuAction::Playlist(Command::SleepAfter(i)),
                    ));
                }
                let mut end =
                    MenuItem::new(Icon::Media, tr("End of video"), MenuAction::Playlist(Command::SleepEnd));
                end.checked = sleep == Sleep::EndOfVideo;
                items.push(end);
                self.context_menus.open(below(anchor), items, crate::menu::MenuOwner::Playlist);
            }
            PageAction::SelectAll => {
                if self.playlist.selected.len() == ids.len() {
                    self.playlist.selected.clear();
                } else {
                    self.playlist.selected = ids.iter().copied().collect();
                }
                self.playlist.dirty = true;
            }
            PageAction::DeleteSelected => {
                let selected: Vec<i64> =
                    ids.iter().copied().filter(|i| self.playlist.selected.contains(i)).collect();
                self.remove_playlist_items(&selected);
            }
            PageAction::DownloadSelected => {
                let selected: Vec<i64> =
                    ids.iter().copied().filter(|i| self.playlist.selected.contains(i)).collect();
                for id in selected {
                    self.playlist_download(id);
                }
                self.playlist.selected.clear();
                self.playlist.dirty = true;
            }
            PageAction::Row(id) => {
                if self.playlist.editing {
                    self.playlist_toggle_selected(id);
                } else {
                    self.playlist_play(id);
                }
            }
            PageAction::RowSelect(id) => self.playlist_toggle_selected(id),
            PageAction::RowUp(id) | PageAction::RowDown(id) => {
                if let Some(store) = self.store.as_ref() {
                    let up = matches!(action, PageAction::RowUp(_));
                    // Arranging by hand: what is shown now becomes the manual order.
                    let shown: Vec<i64> = self.playlist.items.iter().map(|i| i.id).collect();
                    if let Err(e) =
                        store.set_playlist_order(&shown).and_then(|()| store.move_playlist_item(id, up))
                    {
                        tracing::warn!("moving a Playlist item failed: {e}");
                    }
                    if self.config.playlist.sort != PlaylistSort::Manual {
                        self.config.playlist.sort = PlaylistSort::Manual;
                        self.config_dirty_since.get_or_insert(Instant::now());
                    }
                    self.playlist.reload(self.store.as_ref(), &self.config);
                    self.playlist_ui.reveal = Some(id);
                }
            }
            PageAction::RowMenu(id, at) => self.open_row_menu(id, Vec2::new(at[0], at[1])),
            PageAction::Seek(value) => self.playlist_seek(value),
            PageAction::Volume(value) => self.playlist_set_volume(value),
        }
    }

    /// The page's Add button: the videos of the tab under the page (never a private tab's).
    fn open_add_menu(&mut self, anchor: crate::menu::MenuAnchor) {
        let candidates = match self.tabs.active() {
            Some(tab) if self.store.is_some() => self.tab_candidates(tab),
            _ => Vec::new(),
        };
        let mut items = Vec::new();
        for (i, c) in candidates.iter().enumerate() {
            let saved = self.playlist.contains(c).is_some();
            let mut add = MenuItem::new(
                Icon::PlaylistAdd,
                tr("Add Video"),
                MenuAction::Playlist(Command::AddVideo { video: i, download: false }),
            );
            if candidates.len() > 1 {
                add.caption = Some(c.title.clone());
            }
            add.disabled = saved;
            items.push(add);
            let mut download = MenuItem::new(
                Icon::Download,
                tr("Add and Download"),
                MenuAction::Playlist(Command::AddVideo { video: i, download: true }),
            );
            download.disabled = saved;
            items.push(download);
        }
        if items.is_empty() {
            let mut none =
                MenuItem::new(Icon::Media, tr("No video on this page"), MenuAction::Playlist(Command::Add));
            none.disabled = true;
            items.push(none);
        }
        self.context_menus.open(anchor, items, crate::menu::MenuOwner::Playlist);
    }

    /// Test aids (`--open=playlist-…`): add the shown tab's first video, with or without
    /// downloading it, or log what the Playlist holds.
    pub(super) fn playlist_aid(&mut self, aid: &str) {
        let found =
            self.tabs.active().map(|t| (self.tab_candidates(t).len(), t.media.is_some(), t.url.clone()));
        tracing::info!(aid, ?found, "Playlist test aid");
        match aid {
            // Opens the page and plays the first item, or item N (`playlist-start:N`, counting
            // from 1).
            play if play == "playlist-start" || play.starts_with("playlist-start:") => {
                let n =
                    play.strip_prefix("playlist-start:").and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
                self.open_playlist();
                if let Some(id) = self.playlist.items.get(n.saturating_sub(1)).map(|i| i.id) {
                    self.playlist_play(id);
                }
            }
            state if state.starts_with("playlist-state:") => {
                self.capture_playlist_state(&state["playlist-state:".len()..]);
            }
            "playlist-add" => self.playlist_add_resting(0, false),
            "playlist-add-download" => self.playlist_add_resting(0, true),
            "playlist-status" => {
                for item in &self.playlist.items {
                    tracing::info!(
                        id = item.id,
                        state = %item.dl_state,
                        path = %item.dl_path,
                        size = item.dl_size,
                        note = %item.dl_note,
                        detail = %item_detail(item, self.playlist.progress.get(&item.id).copied()),
                        "playlist item"
                    );
                }
            }
            other => tracing::warn!("{other} is not a Playlist test aid"),
        }
    }

    /// Adds video `video` of the tab under the page (the Add menu's choice).
    fn playlist_add_resting(&mut self, video: usize, download: bool) {
        let Some(tab) = self.tabs.active() else { return };
        if tab.private {
            return;
        }
        let Some(c) = self.tab_candidates(tab).into_iter().nth(video) else { return };
        if let Some(view) = self.active_view() {
            self.add_to_playlist(view, c, download);
            self.playlist.reload(self.store.as_ref(), &self.config);
        }
    }

    fn playlist_toggle_selected(&mut self, id: i64) {
        if !self.playlist.selected.remove(&id) {
            self.playlist.selected.insert(id);
        }
        self.playlist.dirty = true;
    }

    fn open_row_menu(&mut self, id: i64, at: Vec2) {
        let Some(item) = self.playlist.item(id) else { return };
        let item = item.clone();
        let mut items = vec![MenuItem::new(Icon::Play, tr("Play"), MenuAction::Playlist(Command::Play(id)))];
        let file = downloaded_file(&item);
        match playlist::plan_download(&item) {
            _ if file.is_some() => {
                items.push(MenuItem::new(
                    Icon::Trash,
                    tr("Remove Download"),
                    MenuAction::Playlist(Command::RemoveDownload(id)),
                ));
                items.push(MenuItem::new(
                    Icon::Folder,
                    tr("Show in Folder"),
                    MenuAction::Playlist(Command::Reveal(id)),
                ));
            }
            _ if self.playlist.jobs.is_running(id)
                || self.playlist.recordings.contains_key(&id)
                || self.playlist.waiting.iter().any(|w| w.item == id) =>
            {
                let label = if self.playlist.recordings.contains_key(&id) {
                    tr("Stop Recording")
                } else {
                    tr("Cancel Download")
                };
                items.push(MenuItem::new(
                    Icon::Close,
                    label,
                    MenuAction::Playlist(Command::CancelDownload(id)),
                ));
            }
            DownloadPlan::Start(_) => {
                // A failed download is tried again (a stopped one continues where it was).
                let label = if item.dl_state == dl::FAILED {
                    tr("Retry Download")
                } else {
                    tr(playlist::DOWNLOAD_ACTION)
                };
                items.push(MenuItem::new(Icon::Download, label, MenuAction::Playlist(Command::Download(id))));
            }
            _ => {
                // A stream: the row is dimmed (nothing to fetch) and says so at its end; the
                // reason in full is the row's note under the title.
                let mut stream = MenuItem::new(
                    Icon::Download,
                    tr(playlist::DOWNLOAD_ACTION),
                    MenuAction::Playlist(Command::Download(id)),
                );
                stream.detail = Some(tr(playlist::DOWNLOAD_UNAVAILABLE_DETAIL).to_owned());
                stream.disabled = true;
                items.push(stream);
            }
        }
        items.push(
            MenuItem::new(Icon::Globe, tr("Open Page"), MenuAction::Playlist(Command::OpenPage(id)))
                .separated(),
        );
        items.push(MenuItem::new(Icon::Close, tr("Remove"), MenuAction::Playlist(Command::Remove(id))));
        self.context_menus.open(crate::menu::MenuAnchor::Point(at), items, crate::menu::MenuOwner::Playlist);
    }

    /// A choice in one of the Playlist's menus.
    pub(super) fn playlist_command(&mut self, command: Command) {
        match command {
            Command::Play(id) => self.playlist_play(id),
            Command::Download(id) => self.playlist_download(id),
            Command::CancelDownload(id) => self.playlist_cancel_download(id),
            Command::RemoveDownload(id) => self.remove_item_download(id),
            Command::OpenPage(id) => self.playlist_open_in_tab(id, false),
            Command::Reveal(id) => {
                if let Some(path) = self.playlist.item(id).and_then(downloaded_file) {
                    downloads::show_in_folder(&path);
                }
            }
            Command::Remove(id) => self.remove_playlist_items(&[id]),
            Command::Speed(i) => {
                if let Some(&speed) = self.config.media.playback_speeds.get(i) {
                    self.playlist.rate = f64::from(speed);
                    self.playlist_media(MediaAction::Rate(f64::from(speed)));
                }
            }
            Command::SleepOff => self.playlist.sleep = Sleep::Off,
            Command::SleepEnd => self.playlist.sleep = Sleep::EndOfVideo,
            Command::SleepAfter(i) => {
                if let Some(&minutes) = self.config.playlist.sleep_timer_minutes.get(i) {
                    self.playlist.sleep =
                        Sleep::At(Instant::now() + Duration::from_secs(u64::from(minutes) * 60));
                }
            }
            Command::Add => self.playlist_add_action(),
            Command::AddVideo { video, download } => self.playlist_add_resting(video, download),
            Command::Show => self.open_playlist(),
            Command::Sort(sort) => {
                self.config.playlist.sort = sort;
                self.config_dirty_since.get_or_insert(Instant::now());
                self.playlist.reload(self.store.as_ref(), &self.config);
            }
        }
    }

    /// Opens an item in a real tab: its page (or, with `file`, the downloaded copy), resuming
    /// where it stopped. The only way the Playlist ever shows a video's page.
    fn playlist_open_in_tab(&mut self, id: i64, file: bool) {
        let Some(item) = self.playlist.item(id).cloned() else { return };
        let position = self
            .playlist
            .playback
            .as_ref()
            .filter(|p| p.item == id)
            .and_then(|p| p.player().map(|pl| pl.time))
            .unwrap_or_else(|| playlist::resume_position(&item, &self.config.playlist));
        let url = match downloaded_file(&item).filter(|_| file) {
            Some(path) => playlist::file_url(&path),
            None => item.page_url.clone(),
        };
        self.close_playlist();
        if self.private_mode {
            self.toggle_private_mode();
        }
        if let Err(e) = self.open_tab(&url, true) {
            tracing::error!("opening {url} failed: {e:#}");
            return;
        }
        if let Some(view) = self.active_view() {
            self.playlist.pending.insert(view, Pending { position });
        }
    }

    // ---- tabs showing saved videos ----

    /// A state report from a tab: pending resumes and the saved position of a saved video.
    pub(super) fn playlist_tab_media(&mut self, view: ViewId, media: &PageMedia) {
        self.playlist_recordings_check(view, Some(media), false);
        let Some(player) = media.primary().cloned() else { return };
        if let Some(pending) = self.playlist.pending.get(&view).copied()
            && (player.duration > 0.0 || !player.src.is_empty())
        {
            self.playlist.pending.remove(&view);
            if pending.position > 0.0 {
                self.media_command(view, &MediaCommand::new(&player.id, MediaAction::Seek(pending.position)));
                self.media_command(view, &MediaCommand::new(&player.id, MediaAction::Play));
            }
        }
        let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { return };
        if tab.private || self.store.is_none() {
            return;
        }
        let Some(item) = self.playlist.item_for_url(&tab.url).cloned() else { return };
        let interval = f64::from(self.config.playlist.position_save_seconds.max(0.5));
        let due = self.playlist.tracked.get(&view).is_none_or(|t| {
            t.item != item.id
                || (player.time - t.last_time).abs() >= interval
                    && t.saved_at.elapsed().as_secs_f64() >= interval
        });
        if due && (player.is_playing() || player.ended) && player.time > 0.0 {
            self.save_item_progress(item.id, &player);
            self.playlist.tracked.insert(
                view,
                playlist::Tracked { item: item.id, saved_at: Instant::now(), last_time: player.time },
            );
        }
    }

    /// Quitting (or the window closing): every position being tracked is written now.
    pub(super) fn playlist_flush_all(&mut self) {
        let playing = self.playlist.playback.as_ref().and_then(|p| Some((p.item, p.player()?.clone())));
        if let Some((item, player)) = playing {
            self.save_item_progress(item, &player);
            tracing::info!(item, time = player.time, "Playlist position saved on quit");
        }
        let views: Vec<ViewId> = self.playlist.tracked.keys().copied().collect();
        for view in views {
            self.playlist_flush_tab(view);
        }
    }

    /// A tab closes or leaves its page: the position it reached is kept.
    pub(super) fn playlist_flush_tab(&mut self, view: ViewId) {
        let Some(tracked) = self.playlist.tracked.remove(&view) else { return };
        let player =
            find_tab(&self.tabs, &self.parked, view).and_then(|t| t.media.as_ref()?.primary().cloned());
        if let Some(player) = player {
            self.save_item_progress(tracked.item, &player);
        }
    }

    /// A message from the bridge of a view the Playlist owns (the playback, or the hidden page
    /// being searched); `true` if it was one of those.
    pub(super) fn playlist_playback_media(&mut self, view: ViewId, media: &PageMedia) -> bool {
        if let Some(pb) = self.playlist.playback.as_mut().filter(|p| p.view == view) {
            // Axion's own view: its video is never a "muted preview" (muting must not unload it).
            let media = media.clone().in_own_view();
            if media.primary().is_none() {
                tracing::debug!(players = media.players.len(), "Playlist view reports no primary player");
            } else if let Some(p) = media.primary()
                && pb.player().is_some_and(|old| old.muted != p.muted || (old.volume - p.volume).abs() > 1e-6)
            {
                tracing::debug!(
                    muted = p.muted,
                    volume = p.volume,
                    paused = p.paused,
                    "Playlist video volume changed"
                );
            }
            pb.media = Some(media);
            return true;
        }
        if let Some(r) = self.playlist.resolving.as_mut().filter(|r| r.view == view) {
            r.media = Some(media.clone());
            return true;
        }
        false
    }

    /// Whether the Playlist owns the view (its new tabs and popups are refused).
    pub(super) fn playlist_owns_view(&self, view: ViewId) -> bool {
        self.is_playback_view(view) || self.playlist.resolving.as_ref().is_some_and(|r| r.view == view)
    }

    /// In fullscreen the pointer only wakes the controls; the video has no page to click.
    pub(super) fn playlist_pointer(
        &mut self,
        p: Vec2,
        _button: Option<(winit::event::MouseButton, bool)>,
    ) -> bool {
        if !self.playlist.fullscreen {
            return false;
        }
        // Anything the controls cover (buttons, the sliders) takes the pointer.
        if self.ui.covers(p) {
            return false;
        }
        self.player.wake();
        true
    }

    /// Media keys while the page is open and nothing has the keyboard focus.
    pub(super) fn playlist_media_key(&mut self, action: Action) {
        let skip = f64::from(self.config.media.skip_seconds);
        match action {
            Action::MediaPlayPause => self.playlist_action(PageAction::PlayPause),
            Action::MediaFullscreen => self.playlist_set_fullscreen(!self.playlist.fullscreen),
            Action::MediaExitFullscreen if self.playlist.fullscreen => self.playlist_set_fullscreen(false),
            Action::MediaSeekBack => self.playlist_media(MediaAction::Skip(-skip)),
            Action::MediaSeekForward => self.playlist_media(MediaAction::Skip(skip)),
            Action::MediaMute => {
                let muted = self.playlist.playback.as_ref().and_then(|p| p.player()).is_some_and(|p| p.muted);
                self.playlist_media(MediaAction::Mute(!muted));
            }
            _ => {}
        }
    }

    /// The page's volume slider moved: the shared volume follows (taking it up from muted
    /// unmutes), on the playing video too.
    pub(super) fn playlist_set_volume(&mut self, value: f32) {
        self.playlist_ui.volume_set = Some((value, Instant::now()));
        let muted = self.config.playlist.muted;
        let mut actions = vec![MediaAction::Volume(f64::from(value.clamp(0.0, 1.0)))];
        if muted && value > 0.0 {
            actions.push(MediaAction::Mute(false));
        }
        self.playlist_volume(&actions);
    }

    /// Sets the Playlist's shared volume / mute state, and the playing video to it.
    fn playlist_volume(&mut self, actions: &[MediaAction]) {
        for action in actions {
            if crate::playlist::remember_volume(&mut self.config.playlist, action) {
                self.config_dirty_since.get_or_insert(Instant::now());
            }
            self.playlist_media(*action);
        }
    }

    /// The scrubber moved.
    pub(super) fn playlist_seek(&mut self, value: f32) {
        let duration = self
            .playlist
            .playback
            .as_ref()
            .and_then(|p| p.player().map(|pl| pl.duration))
            .unwrap_or_default();
        if duration > 0.0 {
            self.playlist_ui.scrubbed = Some((value, Instant::now()));
            self.playlist_media(MediaAction::Seek(f64::from(value) * duration));
        }
    }

    /// Whether the page's search field has the keyboard.
    fn playlist_search_focused(&self) -> bool {
        let key = axion_kit::Ui::<super::screens::Msg>::key_for(page::SEARCH);
        self.kit.ui_ref().focused() == Some(key)
    }

    /// Esc: closes a menu, the search, or the page. Returns whether it did something.
    pub(super) fn playlist_escape(&mut self) -> bool {
        if !self.playlist_open() {
            return false;
        }
        if self.playlist.fullscreen {
            self.playlist_set_fullscreen(false);
        } else if self.context_menus.is_open_for(crate::menu::MenuOwner::Playlist) {
            self.context_menus.close();
        } else if !self.playlist_ui.query.is_empty() || self.playlist_search_focused() {
            // The search empties and lets go of the keyboard.
            self.playlist_ui.query.clear();
            self.playlist.dirty = true;
            self.kit.set_focus(None);
        } else if self.playlist.editing {
            self.playlist.editing = false;
            self.playlist.selected.clear();
            self.playlist.dirty = true;
        } else {
            self.close_playlist();
        }
        true
    }
}

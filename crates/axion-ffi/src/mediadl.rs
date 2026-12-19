//! Downloading Playlist videos for offline use on the Apple apps: `axion-mediadl` (plain files,
//! HLS, DASH) behind UniFFI, plus the Playlist's download rules the desktop has in `axion-app`
//! (what an item's download would be, which downloaded files have expired, where files go).
//!
//! The network is the app's: the Apple apps build no TLS stack into the core (`axion-mediadl`
//! runs here without its `ureq` client). Every request goes through a [`MediaFetcher`] that the
//! app implements on `URLSession`: it opens one GET without following redirects (the downloader
//! follows them itself, so every hop carries its own host's cookies) and hands the body out in
//! chunks. The cookies, Referer, user agent and the page's own headers come in the
//! [`DownloadJob`]; the downloader builds the browser-like request headers from them.
//!
//! A download is one blocking [`MediaDownload::run`] (the app calls it off the main thread);
//! [`MediaDownload::progress`] can be read from any thread meanwhile and [`MediaDownload::cancel`]
//! stops it. `ffmpeg` is never used here (an iOS app cannot start programs): a fragmented-MP4
//! HLS or DASH stream with one track is saved as `.mp4`, MPEG-TS as `.ts`, and a separate audio
//! track is left out (the note says so).

use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use axion_media::{MediaSource, StreamKind};
use axion_mediadl::{Cookie, Failure, Ffmpeg, Identity, Phase, Request, Transport, WireReply};
use axion_store::{PlaylistItem, dl};

use crate::{FfiError, Profile, lock};

/// A request or response header.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct HeaderPair {
    pub name: String,
    pub value: String,
}

/// What a request to the network came back with: the head of the response, the body to be read
/// with [`MediaFetcher::read`].
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FetchHead {
    pub status: u16,
    pub headers: Vec<HeaderPair>,
    /// Names the open response in `read` and `close`.
    pub handle: u64,
}

/// Why the app's network request failed.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FetchError {
    #[error("{message}")]
    Failed { message: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for FetchError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { message: e.reason }
    }
}

/// The app's network stack (`URLSession` in the Apple apps). Calls come from the download's
/// own thread, several at once; the methods block.
#[uniffi::export(with_foreign)]
pub trait MediaFetcher: Send + Sync {
    /// Sends one GET with exactly these headers and waits for the response head. Redirects are
    /// NOT followed (the answer is the 3xx with its `Location`), and no cookies are added.
    // Not `open`: UniFFI escapes that Swift keyword with backticks even in the C header.
    fn open_request(&self, url: String, headers: Vec<HeaderPair>) -> Result<FetchHead, FetchError>;

    /// The next piece of the body, at most `max_bytes` (empty: the body has ended).
    fn read(&self, handle: u64, max_bytes: u32) -> Result<Vec<u8>, FetchError>;

    /// The response is not needed any more (read to the end or not); frees it.
    fn close(&self, handle: u64);
}

/// A cookie of the browsing profile (what `WKHTTPCookieStore` lists).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MediaCookie {
    pub name: String,
    pub value: String,
    /// With a leading `.` a domain cookie (subdomains too), else a host cookie.
    pub domain: String,
    pub path: String,
    pub secure: bool,
    /// 0 unspecified, 1 none, 2 lax, 3 strict.
    pub same_site: i32,
}

/// Everything one download needs.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DownloadJob {
    pub url: String,
    /// `file`, `hls` or `dash`; empty: look at the address (and its first bytes).
    pub kind: String,
    pub referer: String,
    /// Tried after a 401/403 (the page's own address when the frame's did not work).
    pub fallback_referers: Vec<String>,
    pub user_agent: String,
    pub accept_language: String,
    pub cookies: Vec<MediaCookie>,
    /// Headers the page's own request for the video carried, replayed on every request.
    pub headers: Vec<HeaderPair>,
    /// The folder the finished file goes to.
    pub directory: String,
    /// The finished file's name without extension.
    pub name: String,
    /// Names the work files; the same key continues an earlier try.
    pub key: String,
    /// The tallest picture wanted (0: the best there is).
    pub max_height: u32,
    pub parallel: u32,
    pub retries: u32,
    pub retry_seconds: f32,
}

/// How far a download is.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DownloadProgress {
    /// `idle` (not started), `preparing`, `downloading` or `merging`.
    pub phase: String,
    pub received: u64,
    /// The whole size in bytes, when known (plain files); 0 when not.
    pub total: u64,
    /// 0-1 when known.
    pub fraction: Option<f32>,
}

/// A finished download.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DownloadOutput {
    pub path: String,
    pub size: u64,
    /// What a person should know about the result (empty when nothing).
    pub note: String,
}

/// A download that did not complete.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum DownloadError {
    #[error("cancelled")]
    Cancelled,
    /// DRM: never works, so the item is online only.
    #[error("{message}")]
    Protected { message: String },
    /// A live stream has no end: online only.
    #[error("{message}")]
    Live { message: String },
    /// Anything else; `message` is for people, in the UI language.
    #[error("{message}")]
    Failed { message: String },
}

impl From<Failure> for DownloadError {
    fn from(f: Failure) -> Self {
        match f {
            Failure::Cancelled => Self::Cancelled,
            Failure::Protected => Self::Protected { message: f.text() },
            Failure::Live => Self::Live { message: f.text() },
            other => Self::Failed { message: other.text() },
        }
    }
}

// ---- the transport ----

struct ForeignTransport {
    fetcher: Arc<dyn MediaFetcher>,
}

impl std::fmt::Debug for ForeignTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ForeignTransport")
    }
}

impl Transport for ForeignTransport {
    /// The app's `URLSession` adds nothing of the page's (cookies are set by the downloader).
    fn managed(&self) -> bool {
        false
    }

    fn get(&self, url: &str, headers: &[(String, String)], cancel: &AtomicBool) -> Result<WireReply, String> {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let pairs = headers.iter().map(|(n, v)| HeaderPair { name: n.clone(), value: v.clone() }).collect();
        let head = self.fetcher.open_request(url.to_owned(), pairs).map_err(|e| e.to_string())?;
        let headers = head.headers.into_iter().map(|h| (h.name.to_ascii_lowercase(), h.value)).collect();
        let body = ForeignBody {
            fetcher: Arc::clone(&self.fetcher),
            handle: head.handle,
            pending: Vec::new(),
            at: 0,
            ended: false,
        };
        Ok(WireReply { status: head.status, headers, body: Box::new(body) })
    }
}

/// The most the downloader asks the app for at once.
const CHUNK: usize = 64 * 1024;

struct ForeignBody {
    fetcher: Arc<dyn MediaFetcher>,
    handle: u64,
    /// What the app sent beyond what was asked (it should not, but must not be lost).
    pending: Vec<u8>,
    at: usize,
    ended: bool,
}

impl Read for ForeignBody {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.at >= self.pending.len() {
            if self.ended {
                return Ok(0);
            }
            let ask = u32::try_from(buf.len().min(CHUNK)).unwrap_or(u32::MAX);
            self.pending =
                self.fetcher.read(self.handle, ask).map_err(|e| std::io::Error::other(e.to_string()))?;
            self.at = 0;
            if self.pending.is_empty() {
                self.ended = true;
                return Ok(0);
            }
        }
        let n = buf.len().min(self.pending.len() - self.at);
        buf[..n].copy_from_slice(&self.pending[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

impl Drop for ForeignBody {
    fn drop(&mut self) {
        self.fetcher.close(self.handle);
    }
}

// ---- the download ----

/// One download. Make it, call `run` on a thread of its own, and watch `progress`.
#[derive(uniffi::Object)]
pub struct MediaDownload {
    job: DownloadJob,
    fetcher: Arc<dyn MediaFetcher>,
    cancel: Arc<AtomicBool>,
    progress: Mutex<DownloadProgress>,
}

fn kind_of(text: &str) -> Option<StreamKind> {
    match text {
        "file" => Some(StreamKind::File),
        "hls" => Some(StreamKind::Hls),
        "dash" => Some(StreamKind::Dash),
        _ => None,
    }
}

fn idle() -> DownloadProgress {
    DownloadProgress { phase: "idle".into(), received: 0, total: 0, fraction: None }
}

impl MediaDownload {
    fn request(&self) -> Request {
        let job = &self.job;
        let mut request = Request::new(&job.url, &PathBuf::from(&job.directory), &job.name, &job.key);
        request.kind = kind_of(&job.kind);
        request.identity = Identity {
            referer: job.referer.clone(),
            fallback_referers: job.fallback_referers.clone(),
            user_agent: job.user_agent.clone(),
            accept_language: job.accept_language.clone(),
            cookies: job
                .cookies
                .iter()
                .map(|c| Cookie {
                    name: c.name.clone(),
                    value: c.value.clone(),
                    domain: c.domain.clone(),
                    path: c.path.clone(),
                    secure: c.secure,
                    same_site: c.same_site,
                })
                .collect(),
            headers: job.headers.iter().map(|h| (h.name.clone(), h.value.clone())).collect(),
            transport: Some(Arc::new(ForeignTransport { fetcher: Arc::clone(&self.fetcher) })),
        };
        request.max_height = job.max_height;
        request.parallel = job.parallel.max(1) as usize;
        request.retries = job.retries;
        request.retry_pause = Duration::from_secs_f32(job.retry_seconds.max(0.0));
        request.ffmpeg = Ffmpeg::Off;
        request
    }
}

#[uniffi::export]
impl MediaDownload {
    #[uniffi::constructor]
    pub fn new(job: DownloadJob, fetcher: Arc<dyn MediaFetcher>) -> Arc<Self> {
        Arc::new(Self {
            job,
            fetcher,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Mutex::new(idle()),
        })
    }

    /// Runs the download and blocks until it ends. Call it off the main thread.
    pub fn run(&self) -> Result<DownloadOutput, DownloadError> {
        let request = self.request();
        let report = |p: axion_mediadl::Progress| {
            let phase = match p.phase {
                Phase::Preparing => "preparing",
                Phase::Downloading => "downloading",
                Phase::Merging => "merging",
            };
            *lock(&self.progress) = DownloadProgress {
                phase: phase.into(),
                received: p.received,
                total: p.total.unwrap_or(0),
                fraction: p.fraction,
            };
        };
        match axion_mediadl::download(&request, &self.cancel, &report) {
            Ok(out) => Ok(DownloadOutput {
                path: out.path.to_string_lossy().into_owned(),
                size: out.size,
                note: out.note,
            }),
            // A request that broke off because the app cancelled it is a cancel, not a failure.
            Err(_) if self.cancel.load(Ordering::Relaxed) => Err(DownloadError::Cancelled),
            Err(failure) => Err(failure.into()),
        }
    }

    /// Stops the download (`run` ends with `Cancelled`). The app also cancels its own requests.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// The latest progress; cheap, from any thread.
    pub fn progress(&self) -> DownloadProgress {
        lock(&self.progress).clone()
    }
}

// ---- the Playlist's rules ----

/// What a download of a Playlist item would be.
// One value per call; boxing the job would only change the Swift shape of the enum.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum PlaylistDownloadPlan {
    /// Fetch this. The app adds the user agent, language and the cookies, then runs it.
    Start { job: DownloadJob },
    /// The file is on disk already.
    Done,
    /// It cannot be downloaded; the note says why (the item stays online only).
    Unavailable { note: String },
}

const NOTE_ASSEMBLED: &str =
    axion_i18n::tr_mark("The page streams this video itself, so it can only be watched online.");
const NOTE_BLOB: &str = axion_i18n::tr_mark(
    "This video is a stream the page assembles itself, so it can only be watched online.",
);
const NOTE_LIVE: &str = axion_i18n::tr_mark("A live stream can't be downloaded.");

/// The source of an item's download: the captured one, else the media address by its kind.
fn source_of(item: &PlaylistItem) -> Result<MediaSource, String> {
    let captured = MediaSource::from_json(&item.source);
    let Some(media) = item.media_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) else {
        return match captured {
            Some(source) if source.live => Err(axion_i18n::tr(NOTE_LIVE).to_owned()),
            Some(source) => Ok(source),
            None if item.dl_note.is_empty() => Err(axion_i18n::tr(NOTE_BLOB).to_owned()),
            None => Err(item.dl_note.clone()),
        };
    };
    if !(media.starts_with("http://") || media.starts_with("https://")) {
        return Err(axion_i18n::tr(NOTE_ASSEMBLED).to_owned());
    }
    // The captured source of the same address knows the Referer (and headers) best.
    if let Some(source) = captured.filter(|s| s.url == media) {
        return if source.live { Err(axion_i18n::tr(NOTE_LIVE).to_owned()) } else { Ok(source) };
    }
    let kind = axion_media::classify_response(media, "").unwrap_or(StreamKind::File);
    Ok(MediaSource::new(media, kind, &item.page_url))
}

fn kind_name(kind: StreamKind) -> &'static str {
    match kind {
        StreamKind::File => "file",
        StreamKind::Hls => "hls",
        StreamKind::Dash => "dash",
    }
}

/// Whether the downloaded file of an item may be deleted by Axion (never a file the user had).
fn deletable(item: &PlaylistItem) -> bool {
    let own = item.media_url.as_deref().is_some_and(|u| u.starts_with("file://"));
    !own && !item.dl_path.is_empty()
}

#[uniffi::export]
impl Profile {
    /// The folder Playlist downloads go to: `playlist.directory`, else `<profile>/playlist` (the
    /// account's own data). Changing the setting only affects new downloads.
    pub fn playlist_download_directory(&self) -> String {
        let configured = lock(&self.config).playlist.directory.trim().to_owned();
        if configured.is_empty() {
            self.profile_dir.join("playlist").to_string_lossy().into_owned()
        } else {
            configured
        }
    }

    /// What downloading an item would be, with the job filled in from the settings
    /// (`media.download_*`) and what the item knows (its page as the Referer). The app adds the
    /// user agent, language and the profile's cookies.
    pub fn playlist_download_plan(&self, id: i64) -> Result<PlaylistDownloadPlan, FfiError> {
        let Some(item) = lock(&self.store).playlist_item(id)? else {
            return Err(FfiError::InvalidInput { message: format!("no Playlist item {id}") });
        };
        if item.dl_state == dl::DONE && std::path::Path::new(&item.dl_path).exists() {
            return Ok(PlaylistDownloadPlan::Done);
        }
        let source = match source_of(&item) {
            Ok(source) => source,
            Err(note) => return Ok(PlaylistDownloadPlan::Unavailable { note }),
        };
        let referer = if source.referer.is_empty() { item.page_url.clone() } else { source.referer.clone() };
        // After a refusal the page's own address is the second try (the frame's was the first).
        let fallback_referers = if item.page_url.starts_with("http") && item.page_url != referer {
            vec![item.page_url.clone()]
        } else {
            vec![]
        };
        let media = lock(&self.config).media.clone();
        Ok(PlaylistDownloadPlan::Start {
            job: DownloadJob {
                url: source.url.clone(),
                kind: kind_name(source.kind).into(),
                referer,
                fallback_referers,
                user_agent: String::new(),
                accept_language: String::new(),
                cookies: Vec::new(),
                headers: source
                    .request_headers
                    .iter()
                    .map(|(name, value)| HeaderPair { name: name.clone(), value: value.clone() })
                    .collect(),
                directory: self.playlist_download_directory(),
                name: item.title.clone(),
                key: format!("p{id}"),
                max_height: media.download_max_height,
                parallel: media.download_parallel.max(1),
                retries: media.download_retries,
                retry_seconds: media.download_retry_seconds,
            },
        })
    }

    /// Records a download's state (`none`, `queued`, `downloading`, `merging`, `done`, `failed`
    /// or `streaming`), its file and size, and a note for people.
    pub fn set_playlist_download(
        &self,
        id: i64,
        state: String,
        path: String,
        size: i64,
        note: String,
    ) -> Result<(), FfiError> {
        Ok(lock(&self.store).set_playlist_download(id, &state, &path, size.max(0), &note)?)
    }

    /// A download that was running when the app ended is not running now (its partial files stay,
    /// downloading again continues them): resets those items to `none`. Returns how many.
    pub fn reset_interrupted_playlist_downloads(&self) -> Result<u32, FfiError> {
        let store = lock(&self.store);
        let mut count = 0;
        for list in store.playlist_lists()? {
            for item in store.playlist_items(&list)? {
                if matches!(
                    item.dl_state.as_str(),
                    dl::QUEUED | dl::DOWNLOADING | dl::MERGING | dl::RECORDING
                ) {
                    store.set_playlist_download(item.id, dl::NONE, "", 0, "")?;
                    count += 1;
                }
            }
        }
        Ok(count)
    }

    /// Deletes only the downloaded file of an item (it stays in the Playlist and can be
    /// downloaded again). A file the user had before is never deleted.
    pub fn delete_playlist_download(&self, id: i64) -> Result<(), FfiError> {
        let store = lock(&self.store);
        let Some(item) = store.playlist_item(id)? else { return Ok(()) };
        if deletable(&item) {
            let _ = std::fs::remove_file(&item.dl_path);
        }
        store.set_playlist_download(id, dl::NONE, "", 0, "")?;
        Ok(())
    }

    /// The items whose downloaded file goes now: older than `playlist.keep_downloads_days` (by
    /// the file's time), or watched with `playlist.remove_watched_downloads` on. The caller
    /// deletes the files with `delete_playlist_download`.
    pub fn expired_playlist_downloads(&self) -> Result<Vec<i64>, FfiError> {
        let (days, watched_too) = {
            let config = lock(&self.config);
            (config.playlist.keep_downloads_days, config.playlist.remove_watched_downloads)
        };
        let max_age = (days > 0).then(|| Duration::from_secs(u64::from(days) * 24 * 60 * 60));
        let store = lock(&self.store);
        let now = SystemTime::now();
        let mut out = Vec::new();
        for list in store.playlist_lists()? {
            for item in store.playlist_items(&list)? {
                if item.dl_state != dl::DONE || item.dl_path.is_empty() {
                    continue;
                }
                let old = max_age.is_some_and(|max| {
                    std::fs::metadata(&item.dl_path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| now.duration_since(t).ok())
                        .is_some_and(|age| age > max)
                });
                if (watched_too && item.watched) || old {
                    out.push(item.id);
                }
            }
        }
        Ok(out)
    }

    /// Whether downloads start by themselves when a video is added (`playlist.auto_download`).
    pub fn playlist_auto_download(&self) -> bool {
        lock(&self.config).playlist.auto_download
    }
}

#[cfg(test)]
mod tests;

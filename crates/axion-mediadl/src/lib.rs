//! Axion's media downloader: what the Playlist's Download button runs for every kind of source.
//!
//! | source | what happens |
//! |---|---|
//! | plain file (mp4, webm, mp3, ogg, m4a …) | one request with the tab's Referer / Origin / User-Agent / cookies, redirects followed, written to a `.part` file that a range request continues |
//! | HLS (`.m3u8`) | master playlist: the best variant under `max_height` and its default audio rendition; media playlist: every segment (parallel, retried, `AES-128` decrypted, `EXT-X-MAP` init segments, byte ranges); joined by `ffmpeg -c copy` into an `.mp4`; without ffmpeg a single MPEG-TS track is saved as the `.ts` concatenation and fragmented MP4 as init + segments in an `.mp4`; a separate audio track needs ffmpeg (else the video is saved alone and the note says so) |
//! | DASH (`.mpd`) | the best video representation under `max_height` and the best audio one (`SegmentTemplate`, `SegmentTimeline`, `SegmentList`, `BaseURL`), joined like HLS |
//! | DRM (`SAMPLE-AES`, a key format other than `identity`, `ContentProtection`) | refused: [`Failure::Protected`], nothing is fetched |
//! | live streams | refused: [`Failure::Live`] |
//!
//! The crate has no UI and no global state. A download is one blocking call, [`download`], that
//! the app runs on a thread of its own; it reports [`Progress`] as it goes and stops when the
//! cancel flag is set. Segments of a stream are kept in a work folder next to the result until
//! the download succeeds, so a stopped one continues where it was.

mod dash;
mod error;
mod hls;
mod http;
mod identity;
mod mux;
mod plain;
mod record;
mod segments;
mod transport;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use axion_media::StreamKind;
pub use dash::{Manifest, Rep, TrackKind, expand as expand_template, parse as parse_dash, parse_duration};
pub use error::Failure;
pub use hls::{
    Key, Master, MediaPlaylist, Piece, Playlist, Rendition, Variant, attributes, parse as parse_hls,
    pick_audio, pick_variant, resolve,
};
pub use http::Reply;
pub use identity::{Cookie, DEFAULT_USER_AGENT, Identity, cross_site, host_of, site_of};
pub use mux::{Ffmpeg, find_on_path};
pub use record::{RecordedTrack, finish as finish_recording};
pub use segments::{decrypt, iv_of};
#[cfg(feature = "ureq")]
pub use transport::UreqTransport;
pub use transport::{NoTransport, Transport, WireReply};

use axion_i18n::{tr, tr_mark};
use http::Http;
use segments::{Counter, Fetcher, Keys};

/// What a [`download`] needs.
#[derive(Clone, Debug)]
pub struct Request {
    pub url: String,
    /// What the address is; `None` looks at it (the file's name, then its first bytes).
    pub kind: Option<StreamKind>,
    pub identity: Identity,
    /// Where the finished file goes.
    pub directory: PathBuf,
    /// The finished file's name without extension (made safe, and unique within `directory`).
    pub name: String,
    /// Names the download's work files (`.{key}.part`, `.{key}.parts/`): the same key resumes.
    pub key: String,
    /// The tallest picture wanted (0: the best there is).
    pub max_height: u32,
    /// Segments fetched at once.
    pub parallel: usize,
    /// Tries after a failed request.
    pub retries: u32,
    /// The pause before the first retry (it grows with each).
    pub retry_pause: Duration,
    pub ffmpeg: Ffmpeg,
}

impl Request {
    pub fn new(url: &str, directory: &Path, name: &str, key: &str) -> Self {
        Self {
            url: url.to_owned(),
            kind: None,
            identity: Identity::default(),
            directory: directory.to_path_buf(),
            name: name.to_owned(),
            key: key.to_owned(),
            max_height: 0,
            parallel: 4,
            retries: 3,
            retry_pause: Duration::from_millis(500),
            ffmpeg: Ffmpeg::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Reading playlists and manifests.
    Preparing,
    Downloading,
    /// Joining tracks.
    Merging,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub phase: Phase,
    pub received: u64,
    /// The whole size in bytes, when known (plain files).
    pub total: Option<u64>,
    /// 0-1 when known (bytes for files, segments for streams).
    pub fraction: Option<f32>,
}

/// A finished download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub path: PathBuf,
    pub size: u64,
    /// What a person should know about the result (empty when nothing).
    pub note: String,
}

pub const NOTE_NO_AUDIO: &str =
    tr_mark("Saved without sound: ffmpeg is needed to join the video and audio tracks.");
pub const NOTE_MUX_FAILED: &str =
    tr_mark("ffmpeg could not join the parts, so the raw stream was saved instead.");

/// A file name safe on every file system.
pub fn sanitize(name: &str) -> String {
    let cleaned: String =
        name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned: String =
        cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace()).chars().take(120).collect();
    if cleaned.is_empty() { "video".to_owned() } else { cleaned }
}

/// `name.ext` in `dir`, or `name (1).ext`, `name (2).ext` … when that exists.
pub fn unique_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{name}.{ext}"));
    if !first.exists() {
        return first;
    }
    (1..).map(|n| dir.join(format!("{name} ({n}).{ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// The extension a plain file gets: its address's, else its content type's, else `mp4`.
fn file_extension(url: &str, content_type: &str) -> &'static str {
    const KNOWN: [(&str, &str); 12] = [
        ("mp4", "mp4"),
        ("m4v", "m4v"),
        ("webm", "webm"),
        ("mkv", "mkv"),
        ("mov", "mov"),
        ("ogv", "ogv"),
        ("mp3", "mp3"),
        ("ogg", "ogg"),
        ("opus", "opus"),
        ("m4a", "m4a"),
        ("flac", "flac"),
        ("wav", "wav"),
    ];
    let path = url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    if let Some((_, ext)) = KNOWN.iter().find(|(e, _)| path.ends_with(&format!(".{e}"))) {
        return ext;
    }
    let mime = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    match mime.as_str() {
        "video/webm" => "webm",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/mp4" | "audio/x-m4a" | "audio/aac" => "m4a",
        "audio/opus" => "opus",
        "audio/flac" => "flac",
        "audio/wav" | "audio/x-wav" => "wav",
        "video/x-matroska" => "mkv",
        "video/quicktime" => "mov",
        "video/ogg" => "ogv",
        _ => "mp4",
    }
}

/// Runs one download. Blocks; call it from a thread. `cancel` stops it (`Failure::Cancelled`).
pub fn download(
    request: &Request,
    cancel: &Arc<AtomicBool>,
    report: &(dyn Fn(Progress) + Sync),
) -> Result<Output, Failure> {
    std::fs::create_dir_all(&request.directory).map_err(Failure::from)?;
    let http = Http::new(request.identity.clone(), request.retries, request.retry_pause, Arc::clone(cancel));
    report(Progress { phase: Phase::Preparing, received: 0, total: None, fraction: None });
    let kind = match request.kind {
        Some(kind) => kind,
        None => detect(&http, &request.url)?,
    };
    match kind {
        StreamKind::File => download_file(request, &http, report),
        StreamKind::Hls => stream_download(request, &http, report, StreamKind::Hls),
        StreamKind::Dash => stream_download(request, &http, report, StreamKind::Dash),
    }
}

/// What an address is: by its name, else by the start of what it serves.
fn detect(http: &Http, url: &str) -> Result<StreamKind, Failure> {
    if let Some(kind) = axion_media::classify_response(url, "") {
        return Ok(kind);
    }
    let mut reply = http.open(url, Some((0, Some(1023))))?;
    let mime = reply.content_type.clone();
    if let Some(kind) = axion_media::classify_response(url, &mime) {
        return Ok(kind);
    }
    let mut head = vec![0u8; 1024];
    let n = std::io::Read::read(&mut reply.body, &mut head).unwrap_or(0);
    let head = String::from_utf8_lossy(&head[..n]);
    if head.trim_start().starts_with("#EXTM3U") {
        Ok(StreamKind::Hls)
    } else if head.contains("<MPD") {
        Ok(StreamKind::Dash)
    } else {
        Ok(StreamKind::File)
    }
}

fn download_file(
    request: &Request,
    http: &Http,
    report: &(dyn Fn(Progress) + Sync),
) -> Result<Output, Failure> {
    let part = request.directory.join(format!(".{}.part", sanitize(&request.key)));
    let fetched = plain::fetch(http, &request.url, &part, request.retries, &|received, total| {
        report(Progress {
            phase: Phase::Downloading,
            received,
            total,
            fraction: total.filter(|t| *t > 0).map(|t| received as f32 / t as f32),
        });
    })?;
    let ext = file_extension(&request.url, &fetched.content_type);
    let path = unique_path(&request.directory, &sanitize(&request.name), ext);
    std::fs::rename(&part, &path).map_err(Failure::from)?;
    Ok(Output { path, size: fetched.size, note: String::new() })
}

/// One track of a stream, ready to fetch.
struct Track {
    init: Option<Piece>,
    pieces: Vec<Piece>,
    /// Fragmented MP4 (else MPEG-TS).
    mp4: bool,
}

/// What a stream's manifest led to.
struct Plan {
    video: Track,
    audio: Option<Track>,
}

fn plan_hls(request: &Request, http: &Http) -> Result<Plan, Failure> {
    let (text, url) = http.text_at(&request.url)?;
    let media_of = |text: &str, url: &str| -> Result<Track, Failure> {
        match hls::parse(text, url)? {
            Playlist::Media(m) => {
                if m.protected {
                    return Err(Failure::Protected);
                }
                if !m.ended {
                    return Err(Failure::Live);
                }
                if m.segments.is_empty() {
                    return Err(Failure::Invalid("the playlist has no segments".into()));
                }
                let mp4 = m.fragmented_mp4();
                Ok(Track { init: m.map, pieces: m.segments, mp4 })
            }
            Playlist::Master(_) => Err(Failure::Invalid("a master playlist inside a master playlist".into())),
        }
    };
    match hls::parse(&text, &url)? {
        Playlist::Media(_) => Ok(Plan { video: media_of(&text, &url)?, audio: None }),
        Playlist::Master(master) => {
            if master.protected {
                return Err(Failure::Protected);
            }
            let variant = pick_variant(&master.variants, request.max_height)
                .ok_or_else(|| Failure::Invalid("the master playlist lists no stream".into()))?;
            let (vtext, vurl) = http.text_at(&variant.uri)?;
            let video = media_of(&vtext, &vurl)?;
            let audio = match pick_audio(&master, variant).and_then(|r| r.uri.as_deref()) {
                Some(uri) => {
                    let (atext, aurl) = http.text_at(uri)?;
                    Some(media_of(&atext, &aurl)?)
                }
                None => None,
            };
            Ok(Plan { video, audio })
        }
    }
}

fn plan_dash(request: &Request, http: &Http) -> Result<Plan, Failure> {
    let (text, url) = http.text_at(&request.url)?;
    let manifest = dash::parse(&text, &url)?;
    if manifest.live {
        return Err(Failure::Live);
    }
    let (video, audio) = dash::pick(&manifest, request.max_height);
    let track_of = |rep: &Rep| -> Result<Track, Failure> {
        if rep.protected {
            return Err(Failure::Protected);
        }
        if rep.segments.is_empty() {
            return Err(Failure::Invalid("the manifest lists no segments".into()));
        }
        Ok(Track { init: rep.init.clone(), pieces: rep.segments.clone(), mp4: true })
    };
    // Protection anywhere in what would be downloaded refuses the whole download.
    for rep in [video, audio].into_iter().flatten() {
        if rep.protected {
            return Err(Failure::Protected);
        }
    }
    match (video, audio) {
        (Some(v), a) => Ok(Plan { video: track_of(v)?, audio: a.map(track_of).transpose()? }),
        // Sound only: the audio is the main track.
        (None, Some(a)) => Ok(Plan { video: track_of(a)?, audio: None }),
        (None, None) => Err(Failure::Invalid("the manifest lists no video or audio".into())),
    }
}

fn stream_download(
    request: &Request,
    http: &Http,
    report: &(dyn Fn(Progress) + Sync),
    kind: StreamKind,
) -> Result<Output, Failure> {
    let plan = match kind {
        StreamKind::Dash => plan_dash(request, http)?,
        _ => plan_hls(request, http)?,
    };
    let work = request.directory.join(format!(".{}.parts", sanitize(&request.key)));
    let result = stream_tracks(request, http, report, &plan, &work);
    // A stopped or failed download keeps its pieces (the next try continues); a finished one
    // and one that can never work (DRM, a refused address) do not.
    if result.is_ok() {
        let _ = std::fs::remove_dir_all(&work);
    }
    result
}

fn stream_tracks(
    request: &Request,
    http: &Http,
    report: &(dyn Fn(Progress) + Sync),
    plan: &Plan,
    work: &Path,
) -> Result<Output, Failure> {
    let count = |t: &Track| t.pieces.len() + usize::from(t.init.is_some());
    let tick = |counter: &Counter| {
        report(Progress {
            phase: Phase::Downloading,
            received: counter.bytes.load(Ordering::Relaxed),
            total: None,
            fraction: Some(counter.fraction()),
        });
    };
    let fetcher = Fetcher {
        http,
        keys: Keys::default(),
        counter: Counter::new(count(&plan.video) + plan.audio.as_ref().map_or(0, count)),
        parallel: request.parallel,
        tick: &tick,
    };
    let fetch = |track: &Track, dir: &str, file: &str| -> Result<PathBuf, Failure> {
        let parts = fetcher.all(&work.join(dir), track.init.as_ref(), &track.pieces)?;
        let out = work.join(file);
        segments::concat(&parts, &out)?;
        Ok(out)
    };
    let ext = |t: &Track| if t.mp4 { "mp4" } else { "ts" };
    let video_file = fetch(&plan.video, "video", &format!("video.{}", ext(&plan.video)))?;
    let audio_file = match &plan.audio {
        Some(a) => Some(fetch(a, "audio", &format!("audio.{}", ext(a)))?),
        None => None,
    };
    report(Progress {
        phase: Phase::Merging,
        received: fetcher.counter.bytes.load(Ordering::Relaxed),
        total: None,
        fraction: None,
    });
    let name = sanitize(&request.name);
    let raw_ext = ext(&plan.video);
    let mut note = String::new();
    // Joined (or converted) by ffmpeg when there is one.
    let program = request.ffmpeg.program();
    let joined = program.as_deref().and_then(|ffmpeg| {
        let tmp = work.join("joined.mp4");
        let inputs: Vec<&Path> = std::iter::once(video_file.as_path()).chain(audio_file.as_deref()).collect();
        match mux::run(ffmpeg, &inputs, &tmp, &http.cancel_flag()) {
            Ok(()) => Some(tmp),
            Err(why) => {
                tracing::warn!("ffmpeg failed: {why}");
                None
            }
        }
    });
    http.check()?;
    let (source, final_ext) = match joined {
        Some(tmp) => (tmp, "mp4"),
        None => {
            if program.is_some() {
                note = tr(NOTE_MUX_FAILED).to_owned();
            } else if audio_file.is_some() {
                note = tr(NOTE_NO_AUDIO).to_owned();
            }
            // Without ffmpeg: the concatenation as it is. A lone fMP4 track plays as `.mp4`,
            // MPEG-TS as `.ts`. (Audio on a track of its own is not in it.)
            (video_file, raw_ext)
        }
    };
    let path = unique_path(&request.directory, &name, final_ext);
    std::fs::rename(&source, &path)
        .or_else(|_| std::fs::copy(&source, &path).map(|_| ()))
        .map_err(Failure::from)?;
    let size = std::fs::metadata(&path).map_or(0, |m| m.len());
    Ok(Output { path, size, note })
}

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod hotlink;

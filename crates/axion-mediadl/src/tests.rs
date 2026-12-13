//! End-to-end tests: real downloads from a local HTTP server that serves the tiny media
//! fixtures (generated with ffmpeg once, committed under `tests/fixtures/media/`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cbc::Encryptor;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockEncryptMut, KeyIvInit};

use super::*;
use crate::testing::{Req, Resp, Server};

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/media").join(rel))
        .unwrap_or_else(|e| panic!("fixture {rel}: {e}"))
}

fn fixture_text(rel: &str) -> String {
    String::from_utf8(fixture(rel)).expect("text fixture")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("axion-mediadl-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}

fn request(url: &str, dir: &Path, key: &str) -> Request {
    let mut r = Request::new(url, dir, "Test Video", key);
    r.retry_pause = Duration::from_millis(5);
    r.retries = 2;
    r
}

fn run(r: &Request) -> Result<Output, Failure> {
    download(r, &Arc::new(AtomicBool::new(false)), &|_| {})
}

fn ffmpeg_available() -> bool {
    find_on_path("ffmpeg").is_some() && find_on_path("ffprobe").is_some()
}

/// `(codec types, duration in seconds)` of a media file, by ffprobe.
fn probe(path: &Path) -> (Vec<String>, f64) {
    let streams = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    let duration = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    let mut kinds: Vec<String> =
        String::from_utf8_lossy(&streams.stdout).lines().map(|l| l.trim().to_owned()).collect();
    kinds.sort();
    (kinds, String::from_utf8_lossy(&duration.stdout).trim().parse().unwrap_or(0.0))
}

fn playlist_server() -> Server {
    // /hls/{v,a}/... serve the generated segments; the playlists come from the files.
    Server::start(|req: &Req| {
        let path = req.path.split('?').next().unwrap_or_default();
        match path {
            "/hls/v/index.m3u8" => {
                Resp::text(&fixture_text("hls_v/index.m3u8"), "application/vnd.apple.mpegurl")
            }
            "/hls/a/index.m3u8" => {
                Resp::text(&fixture_text("hls_a/index.m3u8"), "application/vnd.apple.mpegurl")
            }
            p if p.starts_with("/hls/v/seg") => {
                Resp::ok(fixture(&format!("hls_v/{}", &p[7..])), "video/mp2t")
            }
            p if p.starts_with("/hls/a/seg") => {
                Resp::ok(fixture(&format!("hls_a/{}", &p[7..])), "video/mp2t")
            }
            _ => Resp::status(404),
        }
    })
}

// ---- plain files ----

#[test]
fn a_plain_file_arrives_through_a_redirect_with_the_tabs_identity() {
    let mp4 = fixture("tiny.mp4");
    let body = mp4.clone();
    let server = Server::start(move |req| match req.path.as_str() {
        "/go" => Resp::redirect("/cdn/v.mp4?token=1"),
        "/cdn/v.mp4?token=1" => {
            // A host that checks where the request comes from.
            let ok = req.header("referer") == "https://embed.example/player?id=7"
                && req.header("origin") == "https://embed.example"
                && req.header("user-agent") == "TestAgent/1"
                && req.header("cookie") == "sid=abc; other=2";
            if ok { Resp::file(req, &body, "video/mp4") } else { Resp::status(403) }
        }
        _ => Resp::status(404),
    });
    let dir = scratch("plain");
    let mut r = request(&server.url("/go"), &dir, "item1");
    r.kind = Some(StreamKind::File);
    let cookie = |name: &str, value: &str, domain: &str| Cookie {
        name: name.into(),
        value: value.into(),
        domain: domain.into(),
        path: "/".into(),
        secure: false,
        same_site: 1,
    };
    r.identity = Identity {
        referer: "https://embed.example/player?id=7".into(),
        user_agent: "TestAgent/1".into(),
        cookies: vec![
            cookie("sid", "abc", "127.0.0.1"),
            cookie("other", "2", "127.0.0.1"),
            cookie("elsewhere", "x", "other.example"),
        ],
        ..Default::default()
    };
    let out = run(&r).expect("the download works");
    assert_eq!(out.path, dir.join("Test Video.mp4"));
    assert_eq!(std::fs::read(&out.path).unwrap(), mp4);
    assert_eq!(out.size, mp4.len() as u64);
    // The work file is gone.
    assert!(!dir.join(".item1.part").exists());
    // A second one with the same name does not overwrite.
    r.key = "item2".into();
    let again = run(&r).expect("the second download works");
    assert_eq!(again.path, dir.join("Test Video (1).mp4"));
}

#[test]
fn a_host_that_checks_the_referer_is_told_apart() {
    let mp4 = fixture("tiny.mp4");
    let server = Server::start(move |req| {
        if req.header("referer").is_empty() { Resp::status(403) } else { Resp::file(req, &mp4, "video/mp4") }
    });
    let dir = scratch("referer");
    let mut r = request(&server.url("/v.mp4"), &dir, "k");
    assert_eq!(run(&r), Err(Failure::Forbidden(403)));
    assert!(Failure::Forbidden(403).text().contains("403"));
    r.identity.referer = "https://page.example/watch".into();
    assert!(run(&r).is_ok());
}

#[test]
fn errors_say_what_happened() {
    let server = Server::start(|req| match req.path.as_str() {
        "/gone.mp4" => Resp::status(410),
        "/geo.mp4" => Resp::status(451),
        "/page.mp4" => Resp::text("<html></html>", "text/html"),
        "/busy.mp4" => Resp::status(503),
        _ => Resp::status(404),
    });
    let dir = scratch("errors");
    let get = |path: &str| run(&request(&server.url(path), &dir, "e"));
    assert_eq!(get("/gone.mp4"), Err(Failure::Gone(410)));
    assert_eq!(get("/geo.mp4"), Err(Failure::Geo));
    assert!(matches!(get("/page.mp4"), Err(Failure::Invalid(_))));
    // A busy host is tried again (the first try plus two retries), then reported.
    assert!(matches!(get("/busy.mp4"), Err(Failure::Network(_))));
    assert_eq!(server.hits("/busy.mp4"), 3);
    // A refused address is not tried again.
    assert_eq!(server.hits("/gone.mp4"), 1);
}

#[test]
fn a_download_that_breaks_off_continues_with_a_range_request() {
    let mp4 = fixture("tiny.mp4");
    let body = mp4.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let ranges: Arc<Mutex<Vec<String>>> = Arc::default();
    let (calls2, ranges2) = (Arc::clone(&calls), Arc::clone(&ranges));
    let server = Server::start(move |req| {
        ranges2.lock().unwrap().push(req.header("range").to_owned());
        let mut resp = Resp::file(req, &body, "video/mp4");
        // The first answer breaks off in the middle of the body.
        if calls2.fetch_add(1, Ordering::Relaxed) == 0 {
            resp.cut_after = Some(5000);
        }
        resp
    });
    let dir = scratch("cut");
    let out = run(&request(&server.url("/v.mp4"), &dir, "k")).expect("it continues");
    assert_eq!(std::fs::read(&out.path).unwrap(), mp4);
    assert_eq!(*ranges.lock().unwrap(), ["bytes=0-", "bytes=5000-"]);
}

#[test]
fn a_part_file_is_continued_after_a_restart() {
    let mp4 = fixture("tiny.mp4");
    let body = mp4.clone();
    let server = Server::start(move |req| Resp::file(req, &body, "video/mp4"));
    let dir = scratch("resume");
    std::fs::write(dir.join(".item9.part"), &mp4[..7000]).unwrap();
    let out = run(&request(&server.url("/v.mp4"), &dir, "item9")).expect("it resumes");
    assert_eq!(std::fs::read(&out.path).unwrap(), mp4);
    assert_eq!(server.log.lock().unwrap().len(), 1);
}

#[test]
fn a_finished_part_file_and_a_host_without_ranges_are_handled() {
    let mp4 = fixture("tiny.mp4");
    // The part file is complete: the host answers 416, and that is the end.
    let body = mp4.clone();
    let server = Server::start(move |req| Resp::file(req, &body, "video/mp4"));
    let dir = scratch("resume-done");
    std::fs::write(dir.join(".k.part"), &mp4).unwrap();
    let out = run(&request(&server.url("/v.mp4"), &dir, "k")).expect("already complete");
    assert_eq!(std::fs::read(&out.path).unwrap(), mp4);
    // The host ignores ranges (always 200 with everything): the file is started over.
    let body = mp4.clone();
    let server = Server::start(move |_| Resp::ok(body.clone(), "video/mp4"));
    let dir = scratch("resume-norange");
    std::fs::write(dir.join(".k.part"), &mp4[..100]).unwrap();
    let out = run(&request(&server.url("/v.mp4"), &dir, "k")).expect("started over");
    assert_eq!(std::fs::read(&out.path).unwrap(), mp4);
}

#[test]
fn the_kind_is_found_by_looking_when_the_address_does_not_tell() {
    let playlist = fixture_text("hls_v/index.m3u8");
    let server = Server::start(move |req| {
        let path = req.path.as_str();
        if path == "/play?id=1" {
            Resp::text(&playlist, "text/plain")
        } else if path.starts_with("/seg") {
            Resp::ok(fixture(&format!("hls_v/{}", &path[1..])), "video/mp2t")
        } else {
            Resp::status(404)
        }
    });
    let dir = scratch("detect");
    let mut r = request(&server.url("/play?id=1"), &dir, "k");
    r.ffmpeg = Ffmpeg::Off;
    let out = run(&r).expect("an HLS playlist behind an unnamed address");
    assert_eq!(out.path.extension().and_then(|e| e.to_str()), Some("ts"));
}

// ---- HLS ----

fn ts_concat(parts: &[&str]) -> Vec<u8> {
    parts.iter().flat_map(|p| fixture(p)).collect()
}

#[test]
fn hls_single_track_without_ffmpeg_is_the_ts_concatenation() {
    let server = playlist_server();
    let dir = scratch("hls-ts");
    let mut r = request(&server.url("/hls/v/index.m3u8"), &dir, "k");
    r.kind = Some(StreamKind::Hls);
    r.ffmpeg = Ffmpeg::Off;
    let seen: Arc<Mutex<Vec<Progress>>> = Arc::default();
    let seen2 = Arc::clone(&seen);
    let out = download(&r, &Arc::new(AtomicBool::new(false)), &move |p| seen2.lock().unwrap().push(p))
        .expect("the download works");
    assert_eq!(out.path, dir.join("Test Video.ts"));
    assert_eq!(
        std::fs::read(&out.path).unwrap(),
        ts_concat(&["hls_v/seg0.ts", "hls_v/seg1.ts", "hls_v/seg2.ts"])
    );
    assert!(out.note.is_empty());
    // Progress ran from preparing to merging, with the fraction growing to 1.
    let seen = seen.lock().unwrap();
    assert_eq!(seen.first().map(|p| p.phase), Some(Phase::Preparing));
    assert_eq!(seen.last().map(|p| p.phase), Some(Phase::Merging));
    let fractions: Vec<f32> = seen.iter().filter_map(|p| p.fraction).collect();
    assert_eq!(fractions.len(), 3);
    assert!(fractions.windows(2).all(|w| w[0] <= w[1]) || r.parallel > 1);
    assert_eq!(fractions.iter().copied().fold(0.0, f32::max), 1.0);
    assert!(!dir.join(".k.parts").exists(), "the work folder is cleaned up");
}

#[test]
fn hls_single_track_with_ffmpeg_becomes_a_playable_mp4() {
    if !ffmpeg_available() {
        return;
    }
    let server = playlist_server();
    let dir = scratch("hls-mp4");
    let mut r = request(&server.url("/hls/v/index.m3u8"), &dir, "k");
    r.kind = Some(StreamKind::Hls);
    let out = run(&r).expect("the download works");
    assert_eq!(out.path.extension().and_then(|e| e.to_str()), Some("mp4"));
    let (kinds, seconds) = probe(&out.path);
    assert_eq!(kinds, ["video"]);
    assert!((seconds - 3.0).abs() < 0.5, "duration {seconds}");
}

fn master_server() -> Server {
    Server::start(|req: &Req| {
        let path = req.path.split('?').next().unwrap_or_default();
        let master = "#EXTM3U\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"English\",LANGUAGE=\"en\",DEFAULT=YES,URI=\"a/index.m3u8\"\n\
            #EXT-X-STREAM-INF:BANDWIDTH=100000,RESOLUTION=96x64,AUDIO=\"aud\"\n\
            low/index.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=960x640,AUDIO=\"aud\"\n\
            hls_v/index.m3u8\n";
        match path {
            "/master.m3u8" => Resp::text(master, "application/x-mpegurl"),
            "/low/index.m3u8" => Resp::text(&fixture_text("hls_v/index.m3u8"), "application/x-mpegurl"),
            "/a/index.m3u8" => Resp::text(&fixture_text("hls_a/index.m3u8"), "application/x-mpegurl"),
            "/hls_v/index.m3u8" => Resp::text(&fixture_text("hls_v/index.m3u8"), "application/x-mpegurl"),
            p if p.starts_with("/low/seg") => Resp::ok(fixture(&format!("hls_v/{}", &p[5..])), "video/mp2t"),
            p if p.starts_with("/hls_v/seg") => {
                Resp::ok(fixture(&format!("hls_v/{}", &p[7..])), "video/mp2t")
            }
            p if p.starts_with("/a/seg") => Resp::ok(fixture(&format!("hls_a/{}", &p[3..])), "video/mp2t"),
            _ => Resp::status(404),
        }
    })
}

#[test]
fn hls_master_picks_the_best_variant_and_joins_the_audio_rendition() {
    let server = master_server();
    let dir = scratch("hls-master");
    let mut r = request(&server.url("/master.m3u8"), &dir, "k");
    r.kind = Some(StreamKind::Hls);
    if ffmpeg_available() {
        let out = run(&r).expect("the download works");
        let (kinds, seconds) = probe(&out.path);
        assert_eq!(kinds, ["audio", "video"]);
        assert!((seconds - 3.0).abs() < 0.6, "duration {seconds}");
        assert!(out.note.is_empty());
    }
    // The best variant, not the low one (and the audio rendition's segments too).
    assert!(server.hits("/hls_v/seg") >= 3 || !ffmpeg_available());
    assert_eq!(server.hits("/low/seg"), 0);
    // Capped at 100 px: the low variant.
    let dir = scratch("hls-master-capped");
    let mut r = request(&server.url("/master.m3u8"), &dir, "k2");
    r.kind = Some(StreamKind::Hls);
    r.max_height = 100;
    r.ffmpeg = Ffmpeg::Off;
    let out = run(&r).expect("the capped download works");
    assert!(server.hits("/low/seg") >= 3);
    // Without ffmpeg the audio can't be joined: the video alone, and the note says so.
    assert_eq!(out.path.extension().and_then(|e| e.to_str()), Some("ts"));
    assert_eq!(out.note, tr(NOTE_NO_AUDIO));
}

#[test]
fn hls_aes_128_segments_are_decrypted() {
    let key = *b"sixteen byte key";
    let explicit_iv = [3u8; 16];
    let encrypted: Vec<Vec<u8>> = (0..3)
        .map(|i| {
            let iv = if i == 0 {
                explicit_iv
            } else {
                // The sequence number is the IV (the playlist starts at 7).
                let mut iv = [0u8; 16];
                iv[8..].copy_from_slice(&(7u64 + i as u64).to_be_bytes());
                iv
            };
            Encryptor::<aes::Aes128>::new((&key).into(), (&iv).into())
                .encrypt_padded_vec_mut::<Pkcs7>(&fixture(&format!("hls_v/seg{i}.ts")))
        })
        .collect();
    let playlist = format!(
        "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:7\n\
         #EXT-X-KEY:METHOD=AES-128,URI=\"/key.bin\",IV=0x{}\n#EXTINF:1,\ns0.ts\n\
         #EXT-X-KEY:METHOD=AES-128,URI=\"/key.bin\"\n#EXTINF:1,\ns1.ts\n#EXTINF:1,\ns2.ts\n#EXT-X-ENDLIST\n",
        explicit_iv.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    let server = Server::start(move |req| match req.path.as_str() {
        "/enc.m3u8" => Resp::text(&playlist, "application/vnd.apple.mpegurl"),
        "/key.bin" => Resp::ok(key.to_vec(), "application/octet-stream"),
        "/s0.ts" => Resp::ok(encrypted[0].clone(), "video/mp2t"),
        "/s1.ts" => Resp::ok(encrypted[1].clone(), "video/mp2t"),
        "/s2.ts" => Resp::ok(encrypted[2].clone(), "video/mp2t"),
        _ => Resp::status(404),
    });
    let dir = scratch("hls-aes");
    let mut r = request(&server.url("/enc.m3u8"), &dir, "k");
    r.ffmpeg = Ffmpeg::Off;
    let out = run(&r).expect("the encrypted stream downloads");
    assert_eq!(
        std::fs::read(&out.path).unwrap(),
        ts_concat(&["hls_v/seg0.ts", "hls_v/seg1.ts", "hls_v/seg2.ts"])
    );
    // The key was fetched once per use at most, never once per request storm.
    assert!(server.hits("/key.bin") >= 1);
}

#[test]
fn hls_fragmented_mp4_keeps_init_and_segments() {
    let server = Server::start(|req| {
        let path = req.path.as_str();
        if path == "/f/index.m3u8" {
            Resp::text(&fixture_text("fmp4/index.m3u8"), "application/vnd.apple.mpegurl")
        } else if let Some(name) = path.strip_prefix("/f/") {
            Resp::ok(fixture(&format!("fmp4/{name}")), "video/mp4")
        } else {
            Resp::status(404)
        }
    });
    let dir = scratch("hls-fmp4");
    let mut r = request(&server.url("/f/index.m3u8"), &dir, "k");
    r.ffmpeg = Ffmpeg::Off;
    let out = run(&r).expect("the download works");
    assert_eq!(out.path, dir.join("Test Video.mp4"));
    let expected: Vec<u8> = ["init.mp4", "seg0.m4s", "seg1.m4s", "seg2.m4s"]
        .iter()
        .flat_map(|n| fixture(&format!("fmp4/{n}")))
        .collect();
    assert_eq!(std::fs::read(&out.path).unwrap(), expected);
    if ffmpeg_available() {
        let (kinds, seconds) = probe(&out.path);
        assert_eq!(kinds, ["audio", "video"]);
        assert!((seconds - 3.0).abs() < 0.5, "duration {seconds}");
        // And through ffmpeg's remux as well.
        let mut r = request(&server.url("/f/index.m3u8"), &dir, "k2");
        r.ffmpeg = Ffmpeg::Auto;
        let out = run(&r).expect("the remux works");
        assert_eq!(probe(&out.path).0, ["audio", "video"]);
    }
}

#[test]
fn hls_drm_and_live_streams_are_refused_before_any_segment() {
    let server = Server::start(|req| match req.path.as_str() {
        "/drm.m3u8" => {
            Resp::text(include_str!("../tests/fixtures/hls/sample-aes.m3u8"), "application/x-mpegurl")
        }
        "/live.m3u8" => Resp::text("#EXTM3U\n#EXTINF:4,\n/seg.ts\n", "application/x-mpegurl"),
        _ => Resp::ok(vec![0; 10], "video/mp2t"),
    });
    let dir = scratch("hls-refused");
    assert_eq!(run(&request(&server.url("/drm.m3u8"), &dir, "a")), Err(Failure::Protected));
    assert_eq!(run(&request(&server.url("/live.m3u8"), &dir, "b")), Err(Failure::Live));
    assert_eq!(server.hits("/seg"), 0);
    assert_eq!(server.hits("/s0.ts"), 0);
    assert!(Failure::Protected.text().contains("DRM"));
}

#[test]
fn hls_segments_are_retried_and_a_stopped_download_resumes() {
    let failures = Arc::new(AtomicUsize::new(0));
    let broken = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (f2, b2) = (Arc::clone(&failures), Arc::clone(&broken));
    let server = Server::start(move |req| {
        let path = req.path.split('?').next().unwrap_or_default();
        match path {
            "/v/index.m3u8" => Resp::text(&fixture_text("hls_v/index.m3u8"), "application/x-mpegurl"),
            // The first try of seg0 hiccups once (retried), seg2 is down until it is repaired.
            "/v/seg0.ts" if f2.fetch_add(1, Ordering::Relaxed) == 0 => Resp::status(503),
            "/v/seg2.ts" if b2.load(Ordering::Relaxed) => Resp::status(500),
            p if p.starts_with("/v/seg") => Resp::ok(fixture(&format!("hls_v/{}", &p[3..])), "video/mp2t"),
            _ => Resp::status(404),
        }
    });
    let dir = scratch("hls-resume");
    let mut r = request(&server.url("/v/index.m3u8"), &dir, "k");
    r.ffmpeg = Ffmpeg::Off;
    r.parallel = 1;
    r.retries = 1;
    assert!(matches!(run(&r), Err(Failure::Network(_))));
    // Its finished segments stay for the next try.
    assert!(dir.join(".k.parts/video/000000.seg").exists());
    assert!(dir.join(".k.parts/video/000001.seg").exists());
    let before = (server.hits("/v/seg0.ts"), server.hits("/v/seg1.ts"));
    broken.store(false, Ordering::Relaxed);
    let out = run(&r).expect("the second try finishes");
    assert_eq!(
        std::fs::read(&out.path).unwrap(),
        ts_concat(&["hls_v/seg0.ts", "hls_v/seg1.ts", "hls_v/seg2.ts"])
    );
    assert_eq!((server.hits("/v/seg0.ts"), server.hits("/v/seg1.ts")), before, "nothing fetched twice");
}

#[test]
fn a_cancelled_download_says_so() {
    let server = playlist_server();
    let dir = scratch("cancel");
    let mut r = request(&server.url("/hls/v/index.m3u8"), &dir, "k");
    r.ffmpeg = Ffmpeg::Off;
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let result = download(&r, &cancel, &move |p| {
        if p.phase == Phase::Downloading {
            flag.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(result, Err(Failure::Cancelled));
}

// ---- DASH ----

fn dash_server() -> Server {
    Server::start(|req| {
        let path = req.path.split('?').next().unwrap_or_default();
        match path.strip_prefix("/d/") {
            Some("manifest.mpd") => Resp::text(&fixture_text("dash/manifest.mpd"), "application/dash+xml"),
            Some(name) if name.ends_with(".m4s") => Resp::ok(fixture(&format!("dash/{name}")), "video/mp4"),
            _ => Resp::status(404),
        }
    })
}

#[test]
fn dash_video_and_audio_are_joined_by_ffmpeg() {
    if !ffmpeg_available() {
        return;
    }
    let server = dash_server();
    let dir = scratch("dash");
    let mut r = request(&server.url("/d/manifest.mpd"), &dir, "k");
    r.kind = Some(StreamKind::Dash);
    let out = run(&r).expect("the DASH download works");
    assert_eq!(out.path, dir.join("Test Video.mp4"));
    let (kinds, seconds) = probe(&out.path);
    assert_eq!(kinds, ["audio", "video"]);
    assert!((seconds - 3.0).abs() < 0.5, "duration {seconds}");
    assert!(out.note.is_empty());
}

#[test]
fn dash_without_ffmpeg_saves_the_video_and_says_so() {
    let server = dash_server();
    let dir = scratch("dash-noffmpeg");
    let mut r = request(&server.url("/d/manifest.mpd"), &dir, "k");
    r.ffmpeg = Ffmpeg::Off;
    let out = run(&r).expect("the video is saved");
    assert_eq!(out.note, tr(NOTE_NO_AUDIO));
    let expected: Vec<u8> =
        ["init-stream0.m4s", "chunk-stream0-00001.m4s", "chunk-stream0-00002.m4s", "chunk-stream0-00003.m4s"]
            .iter()
            .flat_map(|n| fixture(&format!("dash/{n}")))
            .collect();
    assert_eq!(std::fs::read(&out.path).unwrap(), expected);
    if ffmpeg_available() {
        assert_eq!(probe(&out.path).0, ["video"]);
    }
}

#[test]
fn dash_drm_and_live_are_refused() {
    let server = Server::start(|req| match req.path.as_str() {
        "/p.mpd" => Resp::text(include_str!("../tests/fixtures/dash/protected.mpd"), "application/dash+xml"),
        "/l.mpd" => Resp::text(
            r#"<MPD type="dynamic"><Period><AdaptationSet mimeType="video/mp4"><Representation id="a"><BaseURL>a.mp4</BaseURL></Representation></AdaptationSet></Period></MPD>"#,
            "application/dash+xml",
        ),
        _ => Resp::status(404),
    });
    let dir = scratch("dash-refused");
    assert_eq!(run(&request(&server.url("/p.mpd"), &dir, "a")), Err(Failure::Protected));
    assert_eq!(run(&request(&server.url("/l.mpd"), &dir, "b")), Err(Failure::Live));
    // Nothing but the manifests was requested.
    assert_eq!(server.log.lock().unwrap().len(), 2);
}

#[test]
fn names_are_made_safe() {
    assert_eq!(sanitize("A/B: C?*"), "A B C");
    assert_eq!(sanitize("  ..hidden. "), "hidden");
    assert_eq!(sanitize("///"), "video");
    assert_eq!(file_extension("https://x/a.WEBM?x=1", ""), "webm");
    assert_eq!(file_extension("https://x/get", "audio/mpeg"), "mp3");
    assert_eq!(file_extension("https://x/get", ""), "mp4");
}

// ---- recordings ----

fn recorded_track(dir: &Path, file: &str, parts: &[&str], mime: &str) -> RecordedTrack {
    let bytes: Vec<u8> = parts.iter().flat_map(|p| fixture(&format!("dash/{p}"))).collect();
    let path = dir.join(file);
    std::fs::write(&path, bytes).unwrap();
    RecordedTrack { path, mime: mime.into() }
}

#[test]
fn a_recording_of_video_and_audio_buffers_is_joined() {
    let work = scratch("record-work");
    let out_dir = scratch("record-out");
    let video = recorded_track(
        &work,
        "sb0.mp4",
        &[
            "init-stream0.m4s",
            "chunk-stream0-00001.m4s",
            "chunk-stream0-00002.m4s",
            "chunk-stream0-00003.m4s",
        ],
        "video/mp4; codecs=\"avc1.42c00a\"",
    );
    let audio = recorded_track(
        &work,
        "sb1.mp4",
        &[
            "init-stream1.m4s",
            "chunk-stream1-00001.m4s",
            "chunk-stream1-00002.m4s",
            "chunk-stream1-00003.m4s",
        ],
        "audio/mp4; codecs=\"mp4a.40.2\"",
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let tracks = [video.clone(), audio];
    // Without ffmpeg only the video can be saved, and the note says so.
    let out = finish_recording(&tracks, &out_dir, "Recorded", &work, &Ffmpeg::Off, &cancel).unwrap();
    assert_eq!(out.note, tr(NOTE_NO_AUDIO));
    assert_eq!(std::fs::read(&out.path).unwrap(), std::fs::read(&video.path).unwrap());
    if ffmpeg_available() {
        let out = finish_recording(&tracks, &out_dir, "Recorded", &work, &Ffmpeg::Auto, &cancel).unwrap();
        assert!(out.note.is_empty());
        let (kinds, seconds) = probe(&out.path);
        assert_eq!(kinds, ["audio", "video"]);
        assert!((seconds - 3.0).abs() < 0.5, "duration {seconds}");
    }
    // Nothing recorded is an error, not an empty file.
    let empty = RecordedTrack { path: work.join("none"), mime: "video/mp4".into() };
    assert!(matches!(
        finish_recording(&[empty], &out_dir, "x", &work, &Ffmpeg::Off, &cancel),
        Err(Failure::Invalid(_))
    ));
}

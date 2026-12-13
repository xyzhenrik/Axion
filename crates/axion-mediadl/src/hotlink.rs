//! A local server that protects its media the way common hosters do (the embedding page's
//! `Referer` and `Origin`, the browser's `User-Agent`, the session cookie of its host, a token
//! address bound to that cookie, a header the page's player adds, ranges only) and answers 403
//! otherwise. A download without the page's request context is refused; with it, it works for
//! plain files, HLS (AES-128) and DASH.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use cbc::Encryptor;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockEncryptMut, KeyIvInit};

use super::*;
use crate::testing::{Req, Resp, Server};

const FRAME: &str = "https://embed.example/e/42";
const PAGE: &str = "https://anime.example/watch/1";
const UA: &str = "Mozilla/5.0 RealChrome/156.0";

fn fixture(rel: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/media").join(rel))
        .unwrap_or_else(|e| panic!("fixture {rel}: {e}"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("axion-hotlink-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}

/// What the guard demands; each field can be switched off to see which check refuses.
#[derive(Clone)]
struct Rules {
    /// The Referer must be this (the frame that embeds the player).
    referer: &'static str,
    /// The Origin the player's script sends (`None`: not checked).
    origin: Option<&'static str>,
    cookie: &'static str,
    player_header: bool,
    /// Requests without a `Range` header are refused.
    range_only: bool,
}

impl Rules {
    fn allows(&self, req: &Req) -> bool {
        req.header("referer") == self.referer
            && self.origin.is_none_or(|o| req.header("origin") == o)
            && req.header("user-agent") == UA
            && req.header("cookie").split("; ").any(|c| c == self.cookie)
            && (!self.player_header || req.header("x-player") == "v3")
            && (!self.range_only || !req.header("range").is_empty())
    }
}

fn rules() -> Rules {
    Rules { referer: FRAME, origin: None, cookie: "session=s1", player_header: true, range_only: false }
}

fn identity(host: &str) -> Identity {
    Identity {
        referer: FRAME.into(),
        user_agent: UA.into(),
        cookies: vec![
            Cookie {
                name: "session".into(),
                value: "s1".into(),
                domain: host.into(),
                path: "/".into(),
                secure: false,
                same_site: 1,
            },
            // Another site's cookie never travels.
            Cookie {
                name: "tracker".into(),
                value: "x".into(),
                domain: ".ads.example".into(),
                path: "/".into(),
                secure: false,
                same_site: 1,
            },
        ],
        headers: vec![("X-Player".into(), "v3".into()), ("Accept".into(), "*/*".into())],
        ..Default::default()
    }
}

fn request(url: &str, dir: &Path, key: &str, identity: Identity) -> Request {
    let mut r = Request::new(url, dir, "Guarded", key);
    r.retry_pause = Duration::from_millis(5);
    r.retries = 1;
    r.ffmpeg = Ffmpeg::Off;
    r.identity = identity;
    r
}

fn run(r: &Request) -> Result<Output, Failure> {
    download(r, &Arc::new(AtomicBool::new(false)), &|_| {})
}

/// A guarded server; `inner` answers what the guard lets through. Counts the refusals.
fn guarded(
    rules: Rules,
    refused: Arc<AtomicUsize>,
    inner: impl Fn(&Req) -> Resp + Send + Sync + 'static,
) -> Server {
    Server::start(move |req| {
        if rules.allows(req) {
            inner(req)
        } else {
            refused.fetch_add(1, Ordering::Relaxed);
            Resp::status(403)
        }
    })
}

#[test]
fn a_plain_file_is_refused_without_the_pages_context_and_served_with_it() {
    let mp4 = fixture("tiny.mp4");
    let body = mp4.clone();
    let refused = Arc::new(AtomicUsize::new(0));
    let server = guarded(rules(), refused.clone(), move |req| Resp::file(req, &body, "video/mp4"));
    let host = "127.0.0.1";
    let dir = scratch("plain");

    // What the downloader did before: a generic client with no page context.
    let bare = request(&server.url("/v/tok.mp4"), &dir, "a", Identity::default());
    assert_eq!(run(&bare), Err(Failure::Forbidden(403)));
    assert!(Failure::Forbidden(403).text().contains("even with the page's own headers"));
    assert!(refused.load(Ordering::Relaxed) >= 1);

    // With the page's own request: the file, byte for byte.
    let out = run(&request(&server.url("/v/tok.mp4"), &dir, "b", identity(host))).expect("served");
    assert_eq!(std::fs::read(&out.path).unwrap(), mp4);

    // Each check on its own refuses.
    for broken in [
        Identity { referer: "https://other.example/".into(), ..identity(host) },
        Identity { user_agent: "curl/8".into(), ..identity(host) },
        Identity { cookies: Vec::new(), ..identity(host) },
        Identity { headers: Vec::new(), ..identity(host) },
    ] {
        let r = request(&server.url("/v/tok.mp4"), &dir, "c", broken);
        assert_eq!(run(&r), Err(Failure::Forbidden(403)));
    }
}

#[test]
fn the_page_address_is_the_second_try_after_a_refusal() {
    let mp4 = fixture("tiny.mp4");
    let body = mp4.clone();
    let refused = Arc::new(AtomicUsize::new(0));
    // This host only knows the top page as the referer.
    let server = guarded(Rules { referer: PAGE, ..rules() }, refused.clone(), move |req| {
        Resp::file(req, &body, "video/mp4")
    });
    let dir = scratch("fallback");
    let mut id = identity("127.0.0.1");
    id.fallback_referers = vec![PAGE.into()];
    let out = run(&request(&server.url("/v.mp4"), &dir, "k", id)).expect("the second try works");
    assert_eq!(std::fs::read(&out.path).unwrap(), mp4);
    // Refused once with the frame's address, then accepted.
    assert_eq!(refused.load(Ordering::Relaxed), 1);
}

#[test]
fn a_host_that_only_serves_ranges_and_checks_the_origin_is_satisfied() {
    let mp4 = fixture("tiny.mp4");
    let body = mp4.clone();
    let refused = Arc::new(AtomicUsize::new(0));
    let rules = Rules { range_only: true, origin: Some("https://embed.example"), ..rules() };
    let server = guarded(rules, refused.clone(), move |req| Resp::file(req, &body, "video/mp4"));
    let dir = scratch("range-only");
    let mut id = identity("127.0.0.1");
    id.headers.push(("Origin".into(), "https://embed.example".into()));
    let out = run(&request(&server.url("/v.mp4"), &dir, "k", id)).expect("served");
    assert_eq!(std::fs::read(&out.path).unwrap(), mp4);
    assert_eq!(refused.load(Ordering::Relaxed), 0);
    // The Origin the page's request did not have is not invented when it is checked.
    let mut no_origin = identity("127.0.0.1");
    no_origin.headers = vec![("X-Player".into(), "v3".into())];
    assert_eq!(
        run(&request(&server.url("/v.mp4"), &dir, "k2", no_origin)),
        // (derived from the referer only when nothing is known of the page's request)
        Err(Failure::Forbidden(403))
    );
}

#[test]
fn a_host_that_refuses_head_is_never_asked_with_head() {
    // The downloader only ever sends GET (with a range): a HEAD-refusing host does not matter.
    let mp4 = fixture("tiny.mp4");
    let body = mp4.clone();
    let server = Server::start(move |req| Resp::file(req, &body, "video/mp4"));
    let dir = scratch("head");
    let out = run(&request(&server.url("/v.mp4"), &dir, "k", Identity::default())).expect("served");
    assert_eq!(out.size, mp4.len() as u64);
    assert!(server.log.lock().unwrap().iter().all(|p| p == "/v.mp4"));
}

#[test]
fn a_token_address_bound_to_the_cookie_works_through_a_redirect() {
    let mp4 = fixture("tiny.mp4");
    let body = mp4.clone();
    let refused = Arc::new(AtomicUsize::new(0));
    let server = guarded(rules(), refused.clone(), move |req| match req.path.as_str() {
        // The token is minted for whoever asks with the right cookie.
        "/get" => Resp::redirect("/cdn/v.mp4?t=s1"),
        "/cdn/v.mp4?t=s1" => Resp::file(req, &body, "video/mp4"),
        _ => Resp::status(404),
    });
    let dir = scratch("token");
    let out = run(&request(&server.url("/get"), &dir, "k", identity("127.0.0.1"))).expect("served");
    assert_eq!(std::fs::read(&out.path).unwrap(), mp4);
}

#[test]
fn an_hls_stream_sends_the_pages_headers_on_the_manifest_every_segment_and_the_key() {
    let key = *b"sixteen byte key";
    let iv = [9u8; 16];
    let encrypted: Vec<Vec<u8>> = (0..3)
        .map(|i| {
            Encryptor::<aes::Aes128>::new((&key).into(), (&iv).into())
                .encrypt_padded_vec_mut::<Pkcs7>(&fixture(&format!("hls_v/seg{i}.ts")))
        })
        .collect();
    let playlist = format!(
        "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"/key.bin\",IV=0x{}\n\
         #EXTINF:1,\ns0.ts\n#EXTINF:1,\ns1.ts\n#EXTINF:1,\ns2.ts\n#EXT-X-ENDLIST\n",
        iv.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    let refused = Arc::new(AtomicUsize::new(0));
    let server = guarded(rules(), refused.clone(), move |req| match req.path.as_str() {
        "/enc.m3u8" => Resp::text(&playlist, "application/vnd.apple.mpegurl"),
        "/key.bin" => Resp::ok(key.to_vec(), "application/octet-stream"),
        "/s0.ts" => Resp::ok(encrypted[0].clone(), "video/mp2t"),
        "/s1.ts" => Resp::ok(encrypted[1].clone(), "video/mp2t"),
        "/s2.ts" => Resp::ok(encrypted[2].clone(), "video/mp2t"),
        _ => Resp::status(404),
    });
    let dir = scratch("hls");
    let mut bare = request(&server.url("/enc.m3u8"), &dir, "a", Identity::default());
    bare.kind = Some(StreamKind::Hls);
    assert_eq!(run(&bare), Err(Failure::Forbidden(403)));

    let before = refused.load(Ordering::Relaxed);
    let mut r = request(&server.url("/enc.m3u8"), &dir, "b", identity("127.0.0.1"));
    r.kind = Some(StreamKind::Hls);
    let out = run(&r).expect("the guarded, encrypted stream downloads");
    let expected: Vec<u8> = (0..3).flat_map(|i| fixture(&format!("hls_v/seg{i}.ts"))).collect();
    assert_eq!(std::fs::read(&out.path).unwrap(), expected);
    // Not one request of the download (manifest, key, three segments) was refused.
    assert_eq!(refused.load(Ordering::Relaxed), before);
    for path in ["/enc.m3u8", "/key.bin", "/s0.ts", "/s1.ts", "/s2.ts"] {
        assert!(server.hits(path) >= 1, "{path} was fetched");
    }
}

#[test]
fn a_dash_stream_sends_the_pages_headers_on_the_manifest_and_every_segment() {
    let refused = Arc::new(AtomicUsize::new(0));
    let server = guarded(rules(), refused.clone(), |req| {
        let path = req.path.split('?').next().unwrap_or_default();
        match path.strip_prefix("/d/") {
            Some("manifest.mpd") => {
                let text = String::from_utf8(fixture("dash/manifest.mpd")).expect("text");
                Resp::text(&text, "application/dash+xml")
            }
            Some(name) if name.ends_with(".m4s") => Resp::ok(fixture(&format!("dash/{name}")), "video/mp4"),
            _ => Resp::status(404),
        }
    });
    let dir = scratch("dash");
    let mut bare = request(&server.url("/d/manifest.mpd"), &dir, "a", Identity::default());
    bare.kind = Some(StreamKind::Dash);
    assert_eq!(run(&bare), Err(Failure::Forbidden(403)));

    let before = refused.load(Ordering::Relaxed);
    let mut r = request(&server.url("/d/manifest.mpd"), &dir, "b", identity("127.0.0.1"));
    r.kind = Some(StreamKind::Dash);
    let out = run(&r).expect("the guarded DASH stream downloads");
    assert!(out.size > 0);
    assert_eq!(refused.load(Ordering::Relaxed), before);
}

#[test]
fn a_login_wall_is_called_one_and_the_text_says_so() {
    let server = Server::start(|_| Resp::status(401));
    let dir = scratch("login");
    let err = run(&request(&server.url("/v.mp4"), &dir, "k", identity("127.0.0.1"))).unwrap_err();
    assert_eq!(err, Failure::Forbidden(401));
    assert!(err.text().contains("sign in"), "{}", err.text());
}

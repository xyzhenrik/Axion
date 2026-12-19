//! The downloader through the foreign `MediaFetcher`, with an in-memory "network".

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;

use super::*;
use crate::tests::{profile, temp};

type Page = (u16, Vec<HeaderPair>, Vec<u8>);

/// A fake `URLSession`: pages by address; records the headers of every request.
#[derive(Default)]
struct FakeNet {
    pages: Mutex<HashMap<String, Page>>,
    seen: Mutex<Vec<(String, Vec<HeaderPair>)>>,
    open: Mutex<HashMap<u64, (Vec<u8>, usize)>>,
    next: AtomicU64,
    closed: AtomicU64,
    /// Bigger replies than asked for (an app that does not honour `max_bytes`).
    greedy: AtomicBool,
}

impl FakeNet {
    fn serve(&self, url: &str, body: &[u8]) {
        lock(&self.pages).insert(url.into(), (200, Vec::new(), body.to_vec()));
    }

    fn redirect(&self, url: &str, to: &str) {
        let headers = vec![HeaderPair { name: "Location".into(), value: to.into() }];
        lock(&self.pages).insert(url.into(), (302, headers, Vec::new()));
    }

    fn status(&self, url: &str, status: u16) {
        lock(&self.pages).insert(url.into(), (status, Vec::new(), Vec::new()));
    }

    fn header_of(&self, url: &str, name: &str) -> Option<String> {
        lock(&self.seen)
            .iter()
            .find(|(u, _)| u == url)
            .and_then(|(_, h)| h.iter().find(|p| p.name.eq_ignore_ascii_case(name)).map(|p| p.value.clone()))
    }
}

impl MediaFetcher for FakeNet {
    fn open_request(&self, url: String, headers: Vec<HeaderPair>) -> Result<FetchHead, FetchError> {
        lock(&self.seen).push((url.clone(), headers));
        let Some((status, headers, body)) = lock(&self.pages).get(&url).cloned() else {
            return Err(FetchError::Failed { message: "no route".into() });
        };
        let handle = self.next.fetch_add(1, Ordering::Relaxed);
        lock(&self.open).insert(handle, (body.clone(), 0));
        let mut headers = headers;
        headers.push(HeaderPair { name: "Content-Length".into(), value: body.len().to_string() });
        Ok(FetchHead { status, headers, handle })
    }

    fn read(&self, handle: u64, max_bytes: u32) -> Result<Vec<u8>, FetchError> {
        let mut open = lock(&self.open);
        let Some((body, at)) = open.get_mut(&handle) else {
            return Err(FetchError::Failed { message: "closed".into() });
        };
        let take = if self.greedy.load(Ordering::Relaxed) { body.len() } else { max_bytes as usize };
        let end = (*at + take).min(body.len());
        let chunk = body[*at..end].to_vec();
        *at = end;
        Ok(chunk)
    }

    fn close(&self, handle: u64) {
        lock(&self.open).remove(&handle);
        self.closed.fetch_add(1, Ordering::Relaxed);
    }
}

fn job(url: &str, kind: &str, dir: &std::path::Path) -> DownloadJob {
    DownloadJob {
        url: url.into(),
        kind: kind.into(),
        referer: "https://site.example/watch".into(),
        fallback_referers: vec![],
        user_agent: "TestAgent/1".into(),
        accept_language: "en".into(),
        cookies: vec![MediaCookie {
            name: "sid".into(),
            value: "abc".into(),
            domain: ".cdn.example".into(),
            path: "/".into(),
            secure: true,
            same_site: 1,
        }],
        headers: vec![],
        directory: dir.to_string_lossy().into_owned(),
        name: "My Video".into(),
        key: "p1".into(),
        max_height: 0,
        parallel: 2,
        retries: 0,
        retry_seconds: 0.0,
    }
}

#[test]
fn a_plain_file_is_saved_with_the_pages_identity() {
    let dir = temp();
    let net = Arc::new(FakeNet::default());
    let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    net.serve("https://cdn.example/v.mp4", &body);
    let download = MediaDownload::new(job("https://cdn.example/v.mp4", "file", &dir), net.clone());
    let out = download.run().expect("downloads");
    assert_eq!(std::fs::read(&out.path).unwrap(), body);
    assert_eq!(out.size, body.len() as u64);
    assert!(out.path.ends_with("My Video.mp4"), "{}", out.path);
    // Referer, user agent and the cookie of the host went out; the body was closed.
    let url = "https://cdn.example/v.mp4";
    assert_eq!(net.header_of(url, "referer").as_deref(), Some("https://site.example/watch"));
    assert_eq!(net.header_of(url, "user-agent").as_deref(), Some("TestAgent/1"));
    assert_eq!(net.header_of(url, "cookie").as_deref(), Some("sid=abc"));
    assert!(net.closed.load(Ordering::Relaxed) >= 1);
    assert_eq!(download.progress().received, body.len() as u64);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn redirects_are_followed_and_a_greedy_app_loses_no_bytes() {
    let dir = temp();
    let net = Arc::new(FakeNet::default());
    net.greedy.store(true, Ordering::Relaxed);
    let body = vec![7u8; 300_000];
    net.redirect("https://cdn.example/go", "https://cdn.example/real.mp4");
    net.serve("https://cdn.example/real.mp4", &body);
    let out = MediaDownload::new(job("https://cdn.example/go", "file", &dir), net).run().expect("downloads");
    assert_eq!(std::fs::read(out.path).unwrap(), body);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn an_hls_stream_is_joined_without_ffmpeg() {
    let dir = temp();
    let net = Arc::new(FakeNet::default());
    net.serve(
        "https://cdn.example/a/index.m3u8",
        b"#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXTINF:4,\ns0.ts\n#EXTINF:4,\ns1.ts\n#EXT-X-ENDLIST\n",
    );
    net.serve("https://cdn.example/a/s0.ts", b"AAAA");
    net.serve("https://cdn.example/a/s1.ts", b"BBBB");
    let out = MediaDownload::new(job("https://cdn.example/a/index.m3u8", "hls", &dir), net)
        .run()
        .expect("downloads");
    assert!(out.path.ends_with("My Video.ts"), "{}", out.path);
    assert_eq!(std::fs::read(&out.path).unwrap(), b"AAAABBBB");
    // The work folder is gone.
    assert!(!dir.join(".p1.parts").exists());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_live_stream_and_a_refusal_are_reported() {
    let dir = temp();
    let net = Arc::new(FakeNet::default());
    net.serve("https://cdn.example/live.m3u8", b"#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4,\ns0.ts\n");
    let live = MediaDownload::new(job("https://cdn.example/live.m3u8", "hls", &dir), net.clone()).run();
    assert!(matches!(live, Err(DownloadError::Live { .. })), "{live:?}");
    net.status("https://cdn.example/no.mp4", 403);
    let refused = MediaDownload::new(job("https://cdn.example/no.mp4", "file", &dir), net).run();
    assert!(matches!(refused, Err(DownloadError::Failed { .. })), "{refused:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_cancel_before_the_start_ends_cancelled() {
    let dir = temp();
    let net = Arc::new(FakeNet::default());
    net.serve("https://cdn.example/v.mp4", b"data");
    let download = MediaDownload::new(job("https://cdn.example/v.mp4", "file", &dir), net);
    download.cancel();
    assert!(matches!(download.run(), Err(DownloadError::Cancelled)));
    std::fs::remove_dir_all(dir).ok();
}

fn add(p: &Profile, title: &str, page: &str, media: Option<&str>) -> i64 {
    p.add_playlist_item(title.into(), page.into(), media.map(Into::into), 5.0).unwrap()
}

#[test]
fn the_plan_follows_the_items_source() {
    let dir = temp();
    let p = profile(&dir);
    let file = add(&p, "Clip", "https://site.example/p", Some("https://cdn.example/c.mp4"));
    let PlaylistDownloadPlan::Start { job } = p.playlist_download_plan(file).unwrap() else {
        panic!("a plain file")
    };
    assert_eq!((job.kind.as_str(), job.url.as_str()), ("file", "https://cdn.example/c.mp4"));
    assert_eq!(job.referer, "https://site.example/p");
    assert_eq!(job.key, format!("p{file}"));
    assert_eq!(job.directory, p.playlist_download_directory());
    assert!(job.directory.ends_with("playlist"));

    let hls = add(&p, "Stream", "https://site.example/s", Some("https://cdn.example/s.m3u8?x=1"));
    let PlaylistDownloadPlan::Start { job } = p.playlist_download_plan(hls).unwrap() else {
        panic!("an hls stream")
    };
    assert_eq!(job.kind, "hls");

    let blob = add(&p, "Blob", "https://site.example/b", Some("blob:https://site.example/1"));
    assert!(matches!(p.playlist_download_plan(blob).unwrap(), PlaylistDownloadPlan::Unavailable { .. }));
    let none = add(&p, "Page", "https://site.example/n", None);
    assert!(matches!(p.playlist_download_plan(none).unwrap(), PlaylistDownloadPlan::Unavailable { .. }));
    assert!(p.playlist_download_plan(9999).is_err());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn download_states_files_and_expiry() {
    let dir = temp();
    let p = profile(&dir);
    let id = add(&p, "Clip", "https://site.example/p", Some("https://cdn.example/c.mp4"));
    let file = dir.join("clip.mp4");
    std::fs::write(&file, b"video").unwrap();
    p.set_playlist_download(id, "done".into(), file.to_string_lossy().into_owned(), 5, String::new())
        .unwrap();
    // On disk already.
    assert_eq!(p.playlist_download_plan(id).unwrap(), PlaylistDownloadPlan::Done);
    let record = p.playlist_items(10).unwrap().into_iter().find(|r| r.id == id).unwrap();
    assert_eq!((record.download_state.as_str(), record.download_size), ("done", 5));
    // Watched downloads expire only with the setting on (off by default).
    p.set_playlist_progress(id, 5.0, true).unwrap();
    assert!(p.expired_playlist_downloads().unwrap().is_empty());
    // Deleting the download keeps the item.
    p.delete_playlist_download(id).unwrap();
    assert!(!file.exists());
    let record = p.playlist_items(10).unwrap().into_iter().find(|r| r.id == id).unwrap();
    assert_eq!((record.download_state.as_str(), record.download_path.as_str()), ("none", ""));
    // A download that was running when the app ended is reset.
    p.set_playlist_download(id, "downloading".into(), String::new(), 0, String::new()).unwrap();
    assert_eq!(p.reset_interrupted_playlist_downloads().unwrap(), 1);
    // Removing the item deletes its file (`playlist.delete_files_on_remove` defaults on).
    let kept = dir.join("kept.mp4");
    std::fs::write(&kept, b"video").unwrap();
    p.set_playlist_download(id, "done".into(), kept.to_string_lossy().into_owned(), 5, String::new())
        .unwrap();
    p.remove_playlist_item(id).unwrap();
    assert!(!kept.exists());
    std::fs::remove_dir_all(dir).ok();
}

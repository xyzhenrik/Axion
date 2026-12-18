//! The Whisper speech models: which exist, where they live, and the download.
//!
//! The model is not bundled. On the first use of the microphone button the app asks (naming the
//! size and the source), and only on an explicit yes does [`Download::start`] fetch it from the
//! official whisper.cpp model host (`huggingface.co/ggerganov/whisper.cpp`). The file is checked
//! against a SHA-256 pinned below; a mismatch deletes it. An interrupted download is resumed from
//! its `.part` file, and it can be cancelled at any time.

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::Error;

/// The model host (the official whisper.cpp repository on Hugging Face).
pub const MODEL_HOST: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

/// A model to download: its file name, exact size and SHA-256.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelSpec {
    /// File name on the host and in the data directory.
    pub file_name: &'static str,
    /// Size in bytes.
    pub size: u64,
    /// Lowercase hex SHA-256 of the file.
    pub sha256: &'static str,
}

/// The models Axion offers. Both are multilingual (not the English-only `.en` files).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    /// About 78 MB.
    Tiny,
    /// About 148 MB.
    Base,
}

impl ModelKind {
    /// The pinned file description.
    pub const fn spec(self) -> ModelSpec {
        match self {
            Self::Tiny => ModelSpec {
                file_name: "ggml-tiny.bin",
                size: 77_691_713,
                sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
            },
            Self::Base => ModelSpec {
                file_name: "ggml-base.bin",
                size: 147_951_465,
                sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
            },
        }
    }

    /// Where the model is downloaded from.
    pub fn url(self) -> String {
        format!("{MODEL_HOST}/{}", self.spec().file_name)
    }

    /// Where the model lives inside `dir` (the voice data directory).
    pub fn path_in(self, dir: &Path) -> PathBuf {
        dir.join(self.spec().file_name)
    }

    /// Whether the verified model is in `dir`. A file only gets its final name after the
    /// checksum matched, so presence and the right size are enough here.
    pub fn is_installed(self, dir: &Path) -> bool {
        std::fs::metadata(self.path_in(dir)).is_ok_and(|m| m.len() == self.spec().size)
    }
}

/// How far a download is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadState {
    /// Connecting, or waiting for the first bytes.
    Starting,
    /// `done` of `total` bytes are on disk.
    Downloading { done: u64, total: u64 },
    /// All bytes are there; the checksum is being computed.
    Verifying,
    /// The verified model is in place.
    Finished,
    /// It failed; the message is for the log, the app shows its own text.
    Failed(String),
    /// The user cancelled.
    Cancelled,
}

impl DownloadState {
    /// Whether nothing more will happen.
    pub fn is_over(&self) -> bool {
        matches!(self, Self::Finished | Self::Failed(_) | Self::Cancelled)
    }

    /// Progress from 0 to 1 while downloading.
    pub fn fraction(&self) -> Option<f32> {
        match self {
            Self::Downloading { done, total } if *total > 0 => Some((*done as f32 / *total as f32).min(1.0)),
            Self::Verifying | Self::Finished => Some(1.0),
            _ => None,
        }
    }
}

/// A running download on its own thread.
pub struct Download {
    state: Arc<Mutex<DownloadState>>,
    cancel: Arc<AtomicBool>,
}

impl Download {
    /// Starts downloading `kind` into `dir` from the official host. `wake` is called (from the
    /// download thread) whenever the state changed, so the app can redraw its progress.
    pub fn start(kind: ModelKind, dir: PathBuf, timeout: Duration, wake: impl Fn() + Send + 'static) -> Self {
        Self::start_with_wake(kind.spec(), MODEL_HOST.to_owned(), dir, timeout, wake)
    }

    /// Starts downloading `spec` from `base_url` (tests use a local server).
    pub fn start_from(spec: ModelSpec, base_url: String, dir: PathBuf, timeout: Duration) -> Self {
        Self::start_with_wake(spec, base_url, dir, timeout, || {})
    }

    fn start_with_wake(
        spec: ModelSpec,
        base_url: String,
        dir: PathBuf,
        timeout: Duration,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let state = Arc::new(Mutex::new(DownloadState::Starting));
        let cancel = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_cancel = Arc::clone(&cancel);
        let spawned = std::thread::Builder::new().name("voice-model-download".into()).spawn(move || {
            let url = format!("{}/{}", base_url.trim_end_matches('/'), spec.file_name);
            let progress = |s: DownloadState| {
                set_state(&thread_state, s);
                wake();
            };
            let result = download(&spec, &url, &dir, timeout, &thread_cancel, &progress);
            let last = match result {
                Ok(()) => DownloadState::Finished,
                Err(Error::Cancelled) => DownloadState::Cancelled,
                Err(e) => {
                    tracing::warn!("voice model download failed: {e}");
                    DownloadState::Failed(e.to_string())
                }
            };
            progress(last);
        });
        if let Err(e) = spawned {
            set_state(&state, DownloadState::Failed(e.to_string()));
        }
        Self { state, cancel }
    }

    /// The current state.
    pub fn state(&self) -> DownloadState {
        self.state.lock().map(|s| s.clone()).unwrap_or_else(|e| e.into_inner().clone())
    }

    /// Cancels the download; the `.part` file is kept so a later download resumes.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.is_over() {
            *state = DownloadState::Cancelled;
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        // The thread stops at its next read; the partial file stays for a resume.
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn set_state(state: &Mutex<DownloadState>, new: DownloadState) {
    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    // A cancel is final: a thread that was still reading does not bring the download back.
    if *guard != DownloadState::Cancelled || matches!(new, DownloadState::Cancelled) {
        *guard = new;
    }
}

const CHUNK: usize = 64 * 1024;

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(timeout))
        .timeout_resolve(Some(timeout))
        .timeout_recv_response(Some(timeout))
        .timeout_send_request(Some(timeout))
        .user_agent(concat!("Axion/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// The blocking download: resumes `<file>.part`, verifies, then renames to the final name.
pub fn download(
    spec: &ModelSpec,
    url: &str,
    dir: &Path,
    timeout: Duration,
    cancel: &AtomicBool,
    progress: &dyn Fn(DownloadState),
) -> Result<(), Error> {
    std::fs::create_dir_all(dir)?;
    let target = dir.join(spec.file_name);
    let part = dir.join(format!("{}.part", spec.file_name));
    let mut have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have > spec.size {
        // Not a prefix of this model: start over.
        let _ = std::fs::remove_file(&part);
        have = 0;
    }
    if have < spec.size {
        fetch(spec, url, &part, have, timeout, cancel, progress)?;
    }
    progress(DownloadState::Verifying);
    let actual = hash_file(&part, cancel)?;
    if actual != spec.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(Error::Checksum);
    }
    std::fs::rename(&part, &target)?;
    Ok(())
}

fn fetch(
    spec: &ModelSpec,
    url: &str,
    part: &Path,
    mut have: u64,
    timeout: Duration,
    cancel: &AtomicBool,
    progress: &dyn Fn(DownloadState),
) -> Result<(), Error> {
    let agent = agent(timeout);
    let mut request = agent.get(url);
    if have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let mut response = request.call().map_err(|e| Error::Download(e.to_string()))?;
    let append = if have > 0 && response.status().as_u16() == 206 {
        true
    } else {
        // The server ignored the range (200): take the whole file again.
        have = 0;
        false
    };
    let mut out =
        std::fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(part)?;
    let mut reader = response.body_mut().as_reader();
    let mut buffer = vec![0u8; CHUNK];
    let mut done = have;
    let mut last_report = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            out.flush()?;
            return Err(Error::Cancelled);
        }
        let n = reader.read(&mut buffer).map_err(|e| Error::Download(e.to_string()))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > spec.size {
            drop(out);
            let _ = std::fs::remove_file(part);
            return Err(Error::Checksum);
        }
        out.write_all(&buffer[..n])?;
        // About every 256 KB: the state is a mutex the UI polls.
        if done - last_report >= 256 * 1024 {
            last_report = done;
            progress(DownloadState::Downloading { done, total: spec.size });
        }
    }
    out.sync_all()?;
    if done != spec.size {
        // Cut off: keep the part for a resume.
        return Err(Error::Download(format!("the connection ended after {done} of {} bytes", spec.size)));
    }
    progress(DownloadState::Downloading { done, total: spec.size });
    Ok(())
}

/// The lowercase hex SHA-256 of a file (cancellable).
pub fn hash_file(path: &Path, cancel: &AtomicBool) -> Result<String, Error> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK * 4];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    let mut hex = String::with_capacity(64);
    for byte in hasher.finalize() {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Bytes of the model already downloaded as a partial file (for "resumes at 40 %" text).
pub fn partial_bytes(kind: ModelKind, dir: &Path) -> u64 {
    let part = dir.join(format!("{}.part", kind.spec().file_name));
    std::fs::metadata(part).map(|m| m.len()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    /// A tiny HTTP server for one file. Honours `Range: bytes=N-` when `ranges` is true.
    /// `cut_after` closes the first response early. Returns its base URL.
    fn serve(body: Vec<u8>, ranges: bool, cut_after: Option<usize>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut first = true;
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut start = 0usize;
                let mut line = String::new();
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        start = v.trim().trim_end_matches('-').parse().unwrap_or(0);
                    }
                }
                let (status, from) =
                    if ranges && start > 0 { ("206 Partial Content", start) } else { ("200 OK", 0) };
                let slice = &body[from..];
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    slice.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let send =
                    if first { cut_after.map_or(slice.len(), |c| c.min(slice.len())) } else { slice.len() };
                first = false;
                let _ = stream.write_all(&slice[..send]);
            }
        });
        format!("http://{addr}")
    }

    fn sample() -> (Vec<u8>, ModelSpec) {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let mut hasher = Sha256::new();
        hasher.update(&body);
        let mut hex = String::new();
        for b in hasher.finalize() {
            let _ = write!(hex, "{b:02x}");
        }
        let spec = ModelSpec {
            file_name: "ggml-test.bin",
            size: body.len() as u64,
            // Leaked: the spec wants a 'static str and a test needs one string once.
            sha256: Box::leak(hex.into_boxed_str()),
        };
        (body, spec)
    }

    fn wait(download: &Download) -> DownloadState {
        for _ in 0..500 {
            let state = download.state();
            if state.is_over() {
                return state;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("download did not finish");
    }

    #[test]
    fn pinned_hashes_look_right() {
        for kind in [ModelKind::Tiny, ModelKind::Base] {
            let spec = kind.spec();
            assert_eq!(spec.sha256.len(), 64);
            assert!(spec.sha256.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            assert!(kind.url().starts_with("https://huggingface.co/ggerganov/whisper.cpp/"));
            assert!(spec.file_name.ends_with(".bin") && !spec.file_name.contains(".en"));
        }
        assert!(ModelKind::Tiny.spec().size < ModelKind::Base.spec().size);
    }

    #[test]
    fn downloads_and_verifies() {
        let (body, spec) = sample();
        let dir = tempfile::tempdir().unwrap();
        let url = serve(body.clone(), true, None);
        let d = Download::start_from(spec, url, dir.path().to_path_buf(), Duration::from_secs(5));
        assert_eq!(wait(&d), DownloadState::Finished);
        assert_eq!(std::fs::read(dir.path().join(spec.file_name)).unwrap(), body);
        assert!(!dir.path().join("ggml-test.bin.part").exists());
    }

    #[test]
    fn wrong_checksum_deletes_the_file() {
        let (body, mut spec) = sample();
        spec.sha256 = "00".repeat(32).leak();
        let dir = tempfile::tempdir().unwrap();
        let url = serve(body, true, None);
        let d = Download::start_from(spec, url, dir.path().to_path_buf(), Duration::from_secs(5));
        assert!(matches!(wait(&d), DownloadState::Failed(m) if m.contains("checksum")));
        assert!(!dir.path().join(spec.file_name).exists());
        assert!(!dir.path().join("ggml-test.bin.part").exists());
    }

    #[test]
    fn resumes_a_cut_connection() {
        let (body, spec) = sample();
        let dir = tempfile::tempdir().unwrap();
        let url = serve(body.clone(), true, Some(100_000));
        let first = Download::start_from(spec, url.clone(), dir.path().to_path_buf(), Duration::from_secs(5));
        assert!(matches!(wait(&first), DownloadState::Failed(_)));
        let part = dir.path().join("ggml-test.bin.part");
        assert_eq!(std::fs::metadata(&part).unwrap().len(), 100_000);
        assert_eq!(partial_bytes_of(&spec, dir.path()), 100_000);
        let second = Download::start_from(spec, url, dir.path().to_path_buf(), Duration::from_secs(5));
        assert_eq!(wait(&second), DownloadState::Finished);
        assert_eq!(std::fs::read(dir.path().join(spec.file_name)).unwrap(), body);
    }

    #[test]
    fn a_server_without_ranges_restarts_cleanly() {
        let (body, spec) = sample();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ggml-test.bin.part"), &body[..5000]).unwrap();
        let url = serve(body.clone(), false, None);
        let d = Download::start_from(spec, url, dir.path().to_path_buf(), Duration::from_secs(5));
        assert_eq!(wait(&d), DownloadState::Finished);
        assert_eq!(std::fs::read(dir.path().join(spec.file_name)).unwrap(), body);
    }

    #[test]
    fn a_missing_file_fails() {
        let (_, spec) = sample();
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        drop(listener); // nothing listens: connection refused
        let d = Download::start_from(spec, url, dir.path().to_path_buf(), Duration::from_secs(2));
        assert!(matches!(wait(&d), DownloadState::Failed(_)));
    }

    #[test]
    fn cancel_is_final() {
        let (body, spec) = sample();
        let dir = tempfile::tempdir().unwrap();
        let url = serve(body, true, None);
        let d = Download::start_from(spec, url, dir.path().to_path_buf(), Duration::from_secs(5));
        d.cancel();
        assert_eq!(d.state(), DownloadState::Cancelled);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(d.state(), DownloadState::Cancelled);
    }

    #[test]
    fn an_oversized_part_is_discarded() {
        let (body, spec) = sample();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ggml-test.bin.part"), vec![0u8; body.len() + 10]).unwrap();
        let url = serve(body, true, None);
        let d = Download::start_from(spec, url, dir.path().to_path_buf(), Duration::from_secs(5));
        assert_eq!(wait(&d), DownloadState::Finished);
    }

    #[test]
    fn state_helpers() {
        assert_eq!(DownloadState::Downloading { done: 50, total: 200 }.fraction(), Some(0.25));
        assert_eq!(DownloadState::Starting.fraction(), None);
        assert!(DownloadState::Finished.is_over() && !DownloadState::Verifying.is_over());
    }

    #[test]
    fn install_check_needs_the_exact_size() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!ModelKind::Tiny.is_installed(dir.path()));
        std::fs::write(ModelKind::Tiny.path_in(dir.path()), b"short").unwrap();
        assert!(!ModelKind::Tiny.is_installed(dir.path()));
    }

    fn partial_bytes_of(spec: &ModelSpec, dir: &Path) -> u64 {
        std::fs::metadata(dir.join(format!("{}.part", spec.file_name))).map(|m| m.len()).unwrap_or(0)
    }
}

//! One Axion per account: a second `axion` started on a profile that is already open (a link
//! clicked in another app, `axion URL`, the application menu) hands its URLs to the running
//! window and exits.
//!
//! Why this exists: Chromium keeps a process singleton per profile. A second Chromium process
//! on the same profile does not start; it passes its command line to the first one, whose
//! default answer is to open a browser window of its own (Chromium's UI, not Axion's), and the
//! second process fails to initialize. Axion claims the profile first, before the window or
//! Chromium exist: the first process listens on a Unix socket, later ones connect to it,
//! send the URLs and exit. (`on_already_running_app_relaunch` in the engine is the net below
//! this for launches that reach Chromium anyway.)
//!
//! The socket is named after the profile directory, so another account, or another
//! `AXION_PROFILE_DIR` (test runs), is a separate instance. It lives in `$XDG_RUNTIME_DIR`
//! (private to the user) or else in a private directory under the temp dir. A socket left by a
//! crashed process refuses connections and is replaced.
//!
//! Wire format (one connection per launch, UTF-8 lines): `AXION-OPEN 1`, `focus 0|1`,
//! optionally `window 0|1`, any number of `url <text>` (`%`, CR and LF percent-encoded), `end`;
//! the answer is `ok`, sent once the request is queued. A launcher may add `activation <token>`
//! (its `XDG_ACTIVATION_TOKEN` / `DESKTOP_STARTUP_ID`, which lets the window take the focus on
//! Wayland).
//!
//! Launches racing each other are serialised by a lock file next to the socket, so one never
//! removes the socket another has just bound.
//!
//! A running Axion that hangs: the socket is served by a thread of its own, which would go on
//! answering while the window is frozen, and every later launch would hand its URLs to a dead
//! window and end without a word. So the listener answers `ok` only once the main thread has
//! shown a sign of life ([`beat`], every turn of the event loop) after the launch woke it;
//! otherwise it answers `hung <pid>` and the launch offers to end that process
//! ([`Claim::Unresponsive`], see `crate::stale`). While the instance quits it answers `closing`
//! and the launch waits for the socket to go.
//!
//! More than one window: every window of an account is a window of its one process (see
//! `browser/windows.rs`). A launch that asks for a window (`window 1`, `private 1`) is a request
//! to the running Axion, which opens it in its process; with none running the launch becomes
//! the first window.

use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axion_engine::cef::Waker;

use self::transport::{Listener as UnixListener, Stream as UnixStream};

const HELLO: &str = "AXION-OPEN 1";
const ANSWER: &str = "ok";
/// The answer of an instance that is quitting: the launch waits for its socket to go.
const ANSWER_CLOSING: &str = "closing";
/// The answer of an instance whose main thread showed no sign of life: `hung <pid>`.
const ANSWER_HUNG: &str = "hung";
/// A connection that says nothing for this long is dropped, so one stuck client never blocks
/// the listener.
const IO_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the listener waits for the main thread to come round after a launch woke it. A
/// start in progress beats at each of its stages, so this only has to cover the longest stage.
const LIVENESS_WAIT: Duration = if cfg!(test) { Duration::from_millis(400) } else { Duration::from_secs(10) };
/// How long a launch waits for the running window's answer (the liveness wait and some).
const ANSWER_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a launch waits for a quitting instance to let go of the socket.
const CLOSING_WAIT: Duration = Duration::from_secs(20);
/// How long quitting waits for the listener to catch up with launches that just arrived.
const BARRIER_TIMEOUT: Duration = Duration::from_millis(60);
/// Most URLs one launch may hand over.
const MAX_URLS: usize = 256;
/// Longest line accepted (bytes).
const MAX_LINE: u64 = 64 * 1024;
/// Unix socket paths are limited to about 108 bytes.
#[cfg(unix)]
const MAX_SOCKET_PATH: usize = 100;

/// Turns of the main thread's event loop (and stages of the start): the sign of life the
/// listener waits for before it tells a launch that its URLs are taken.
static BEATS: AtomicU64 = AtomicU64::new(0);

/// The main thread is alive: called at every turn of the event loop and at each start stage.
pub fn beat() {
    BEATS.fetch_add(1, Ordering::Relaxed);
}

/// What a launch asks the running window to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub urls: Vec<String>,
    /// Bring the window to the front (the launching process was not a test run).
    pub focus: bool,
    /// The launcher's xdg-activation token (or X11 startup id), if its environment had one.
    pub token: Option<String>,
    /// Open the URLs (or just a window, without any) in a new window instead of a new tab.
    pub new_window: bool,
    /// With `new_window`: a private window (`--private-window`). An older Axion ignores it
    /// (its line is unknown there) and opens a normal window.
    pub private: bool,
}

impl Request {
    /// The activation token this process was started with (`XDG_ACTIVATION_TOKEN`, else
    /// `DESKTOP_STARTUP_ID`), without removing it from the environment.
    pub fn token_from_env() -> Option<String> {
        token_from(|key| std::env::var(key).ok())
    }
}

/// The activation token among the variables `var` gives: `XDG_ACTIVATION_TOKEN` (Wayland), else
/// `DESKTOP_STARTUP_ID` (X11 startup notification); blank or multi-line values do not count.
fn token_from(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .iter()
        .filter_map(|k| var(k))
        .map(|v| v.trim().to_owned())
        .find(|v| !v.is_empty() && !v.contains(['\n', '\r']))
}

/// What the window-per-process path of Axion 0.4 left in a profile: the extra windows'
/// Chromium data (`window-profiles/<pid>`) and the tab hand-off records (`handoff/`).
const OLD_WINDOW_DIRS: [&str; 2] = ["window-profiles", "handoff"];

/// Removes what the window-per-process path of older versions left in `profile` (see
/// [`OLD_WINDOW_DIRS`]): a window process of an older Axion that still runs keeps its data
/// directory (it removes it itself when it quits).
pub fn remove_old_window_dirs(profile: &Path) {
    for name in OLD_WINDOW_DIRS {
        let dir = profile.join(name);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut kept = false;
        for entry in entries.flatten() {
            let running = name == "window-profiles"
                && entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()).is_some_and(pid_alive);
            let removed = if running {
                false
            } else if entry.path().is_dir() {
                std::fs::remove_dir_all(entry.path()).is_ok()
            } else {
                std::fs::remove_file(entry.path()).is_ok()
            };
            kept |= !removed;
        }
        if !kept && let Err(e) = std::fs::remove_dir(&dir) {
            tracing::debug!(path = %dir.display(), "removing an old window directory failed: {e}");
        }
    }
}

/// The process of another Chromium that holds `profile` (its `SingletonLock`, a link to
/// `host-pid`), if it still runs on this machine. A first window that claimed the socket but
/// finds one started with another `XDG_RUNTIME_DIR` (or socket directory): Chromium then hands
/// this launch's URLs to that process and refuses to start.
#[cfg(unix)]
pub fn profile_holder(profile: &Path) -> Option<u32> {
    let target = std::fs::read_link(profile.join("SingletonLock")).ok()?;
    let (host, pid) = target.to_str()?.rsplit_once('-')?;
    let pid: u32 = pid.parse().ok()?;
    let ours = std::fs::read_to_string("/proc/sys/kernel/hostname").ok()?;
    (host == ours.trim() && pid != std::process::id() && pid_alive(pid)).then_some(pid)
}

/// Chromium on Windows guards the profile with a lock file it holds open, not a link naming the
/// process: another holder is not found this way (a second Axion fails to start Chromium instead).
#[cfg(windows)]
pub fn profile_holder(_profile: &Path) -> Option<u32> {
    None
}

/// Whether process `pid` still runs.
#[cfg(unix)]
pub(crate) fn pid_alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

/// Whether process `pid` still runs.
#[cfg(windows)]
pub(crate) fn pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: plain handle calls; the handle is checked for null, closed once, and `code` is a
    // valid out-pointer.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        ok && code == STILL_ACTIVE as u32
    }
}

/// The URLs among a launch's arguments, as the running window should open them: existing paths
/// (relative to the launching directory `cwd`) become `file://` URLs, everything else (URLs,
/// `about:`, bare hostnames) stays as typed. Switches (`--…`) are not URLs.
pub fn urls_from_args(args: &[String], cwd: &Path) -> Vec<String> {
    args.iter().filter(|a| !a.starts_with('-')).map(|a| url_for_arg(a, cwd)).collect()
}

fn url_for_arg(arg: &str, cwd: &Path) -> String {
    let has_scheme = arg.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    if has_scheme {
        return arg.to_owned();
    }
    let path = cwd.join(arg);
    if path.exists() { file_url(&path) } else { arg.to_owned() }
}

/// `path` as a `file://` URL (percent-encoded; lexically normalised).
pub fn file_url(path: &Path) -> String {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    // A Windows drive (`C:`) stays as it is: `file:///C:/dir/file`.
    let mut drive = String::new();
    for comp in path.components() {
        match comp {
            std::path::Component::Normal(part) => parts.push(os_bytes(part)),
            std::path::Component::ParentDir => {
                parts.pop();
            }
            std::path::Component::Prefix(prefix) => {
                if let std::path::Prefix::Disk(letter) | std::path::Prefix::VerbatimDisk(letter) =
                    prefix.kind()
                {
                    drive = format!("/{}:", char::from(letter));
                }
            }
            _ => {}
        }
    }
    let mut out = String::from("file://");
    out.push_str(&drive);
    for part in parts {
        out.push('/');
        for b in part {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    if out == "file://" { "file:///".to_owned() } else { out }
}

#[cfg(unix)]
fn os_bytes(part: &std::ffi::OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt as _;
    part.as_bytes().to_vec()
}

#[cfg(not(unix))]
fn os_bytes(part: &std::ffi::OsStr) -> Vec<u8> {
    part.to_string_lossy().into_owned().into_bytes()
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '%' => out.push_str("%25"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    text.replace("%0A", "\n").replace("%0D", "\r").replace("%25", "%")
}

/// The request as it goes over the socket.
pub fn encode(request: &Request) -> String {
    let mut out = format!("{HELLO}\nfocus {}\n", u8::from(request.focus));
    if request.new_window {
        out.push_str("window 1\n");
    }
    if request.private {
        out.push_str("private 1\n");
    }
    for url in request.urls.iter().take(MAX_URLS) {
        out.push_str(&format!("url {}\n", escape(url)));
    }
    if let Some(token) = &request.token {
        out.push_str(&format!("activation {}\n", escape(token)));
    }
    out.push_str("end\n");
    out
}

/// One line of at most `max` bytes, without its line break; `None` at the end of the stream.
fn read_line(reader: &mut impl BufRead, max: u64) -> io::Result<Option<String>> {
    use std::io::Read as _;
    let mut line = String::new();
    if reader.by_ref().take(max).read_line(&mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(line.trim_end_matches(['\r', '\n']).to_owned()))
}

/// Reads one request; `None` when the peer did not speak this protocol.
fn decode(reader: &mut impl BufRead) -> io::Result<Option<Request>> {
    match read_line(reader, MAX_LINE)?.as_deref() {
        Some(HELLO) => decode_request(reader),
        _ => Ok(None),
    }
}

/// The lines of a request after its first.
fn decode_request(reader: &mut impl BufRead) -> io::Result<Option<Request>> {
    let mut request = Request::default();
    loop {
        let Some(line) = read_line(reader, MAX_LINE)? else { return Ok(None) };
        let line = line.as_str();
        if line == "end" {
            return Ok(Some(request));
        } else if let Some(flag) = line.strip_prefix("focus ") {
            request.focus = flag == "1";
        } else if let Some(token) = line.strip_prefix("activation ") {
            request.token = Some(unescape(token)).filter(|t| !t.is_empty());
        } else if let Some(flag) = line.strip_prefix("window ") {
            request.new_window = flag == "1";
        } else if let Some(flag) = line.strip_prefix("private ") {
            request.private = flag == "1";
        } else if let Some(url) = line.strip_prefix("url ")
            && request.urls.len() < MAX_URLS
        {
            request.urls.push(unescape(url));
        }
    }
}

/// FNV-1a: stable across runs and builds (unlike `DefaultHasher`).
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The socket of the instance running on `profile`.
pub fn socket_path(profile: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(profile)?;
    let canonical = std::fs::canonicalize(profile)?;
    let name = format!("axion-{:016x}.sock", fnv(canonical.to_string_lossy().as_bytes()));
    Ok(socket_dir(&name)?.join(name))
}

/// Where the sockets live: `$XDG_RUNTIME_DIR` (a private temp directory when that is missing or
/// too long for a socket path).
#[cfg(unix)]
fn socket_dir(name: &str) -> io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _};
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute());
    Ok(match runtime {
        Some(dir) if dir.join(name).as_os_str().len() <= MAX_SOCKET_PATH => dir,
        _ => {
            let uid = std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
            let dir = std::env::temp_dir().join(format!("axion-run-{uid}"));
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
            dir
        }
    })
}

/// Where the endpoint files live: `%LOCALAPPDATA%\Axion\run` (per user, private by its ACL).
#[cfg(windows)]
fn socket_dir(_name: &str) -> io::Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join("Axion").join("run");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Requests that arrived from other launches, waiting for the browser to act on them.
pub struct Inbox {
    queue: Arc<Mutex<Vec<Request>>>,
    path: PathBuf,
    /// The instance is quitting: launches are told to wait for the socket to go.
    closing: Arc<AtomicBool>,
}

impl Inbox {
    /// Takes what has arrived.
    pub fn drain(&self) -> Vec<Request> {
        std::mem::take(&mut *self.queue.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Stops being the instance (the socket goes) and returns the URLs nobody acted on, from
    /// launches that arrived while the window was closing. Call after the browser has shut down,
    /// so a launch in that time still found the socket and was answered.
    pub fn close_and_drain(self) -> Vec<String> {
        self.closing();
        // The listener serves connections in order: once it has answered an empty request of
        // ours, every connection accepted before has been queued. Bounded, a stuck peer must
        // not hold the quit up.
        let barrier = Request::default();
        if let Ok(mut stream) = UnixStream::connect(&self.path) {
            let _ = stream.set_read_timeout(Some(BARRIER_TIMEOUT));
            let _ = stream.set_write_timeout(Some(BARRIER_TIMEOUT));
            if stream.write_all(encode(&barrier).as_bytes()).is_ok() {
                let mut answer = String::new();
                let _ = BufReader::new(stream).read_line(&mut answer);
            }
        }
        let _ = std::fs::remove_file(&self.path);
        self.drain()
            .into_iter()
            .flat_map(|r| r.urls)
            .filter(|u| crate::external_links::is_openable(u))
            .collect()
    }

    /// The instance starts to quit: from now on a launch waits for the socket to go instead of
    /// handing its URLs over (its main thread no longer runs the event loop, so the liveness
    /// check would take it for hung).
    pub fn closing(&self) {
        self.closing.store(true, Ordering::SeqCst);
    }

    /// A handle other threads add requests through (Chromium's relaunch hook).
    pub fn pusher(&self, wake: Option<Waker>) -> impl Fn(Request) + Send + Sync + 'static {
        let queue = self.queue.clone();
        move |request| {
            queue.lock().unwrap_or_else(PoisonError::into_inner).push(request);
            if let Some(wake) = &wake {
                wake.wake();
            }
        }
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        // Only the owner removes it; a failure leaves a stale socket, which the next launch replaces.
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The outcome of [`claim`].
pub enum Claim {
    /// This process is the instance: other launches arrive in the inbox.
    Primary(Inbox),
    /// Another instance owns the profile and has the request; this process should exit.
    Forwarded,
    /// Another instance owns the profile but does not respond (its main thread hangs, or it
    /// does not answer at all): `pid` is its process, when known.
    Unresponsive { pid: Option<u32> },
}

/// The running instance's answer to a launch.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Taken,
    Closing,
    Hung(Option<u32>),
}

/// Becomes the instance of `profile`, or hands `request` to the one that is.
pub fn claim(profile: &Path, request: &Request, wake: Option<Waker>) -> io::Result<Claim> {
    claim_at(&socket_path(profile)?, request, move || {
        if let Some(wake) = &wake {
            wake.wake();
        }
    })
}

/// [`claim`] with the socket named (tests use their own).
pub fn claim_at(
    path: &Path,
    request: &Request,
    wake: impl Fn() + Send + Sync + 'static,
) -> io::Result<Claim> {
    claim_with(path, request, wake, &BEATS, CLOSING_WAIT)
}

/// [`claim_at`] with the sign of life and the wait for a quitting instance named (tests).
fn claim_with(
    path: &Path,
    request: &Request,
    wake: impl Fn() + Send + Sync + 'static,
    beats: &'static AtomicU64,
    closing_wait: Duration,
) -> io::Result<Claim> {
    // One launch at a time decides who the instance is.
    let _lock = ClaimLock::take(path);
    let closing_deadline = Instant::now() + closing_wait;
    // A few rounds: a stale socket is removed after a refusal, and an instance that is just
    // quitting (socket gone between our bind and connect) leaves the socket to us. A quitting
    // instance (`closing`) is waited for apart from the rounds, up to `closing_wait`.
    let mut round = 0;
    loop {
        match UnixListener::bind(path) {
            Ok(listener) => return Ok(Claim::Primary(listen(listener, path, wake, beats))),
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => match send(path, request) {
                Ok(Answer::Taken) => return Ok(Claim::Forwarded),
                Ok(Answer::Hung(pid)) => {
                    tracing::warn!(?pid, "the running Axion does not respond");
                    return Ok(Claim::Unresponsive { pid: pid.or_else(|| endpoint_pid(path)) });
                }
                Ok(Answer::Closing) => {
                    if Instant::now() >= closing_deadline {
                        tracing::warn!("the running Axion has been quitting for too long");
                        return Ok(Claim::Unresponsive { pid: endpoint_pid(path) });
                    }
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound) => {
                    // Nobody listens: left behind by a process that died.
                    let _ = std::fs::remove_file(path);
                }
                Err(e) if round < 3 && is_transient(&e) => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                // Something accepts the connection but never answers: the whole process hangs.
                Err(e) if is_transient(&e) => {
                    tracing::warn!("the running Axion does not answer: {e}");
                    return Ok(Claim::Unresponsive { pid: endpoint_pid(path) });
                }
                Err(e) => return Err(e),
            },
            Err(e) => return Err(e),
        }
        round += 1;
        if round >= 4 {
            return Err(io::Error::new(io::ErrorKind::AddrInUse, "could not take over the instance socket"));
        }
    }
}

/// Gives up the socket of an instance that was ended (`crate::stale`), so the next claim binds
/// it. Only call once that process is gone.
pub fn forget(profile: &Path) {
    if let Ok(path) = socket_path(profile) {
        let _ = std::fs::remove_file(path);
    }
}

/// Errors of a busy or just-closing peer, worth another try.
fn is_transient(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock
            | io::ErrorKind::TimedOut
            | io::ErrorKind::Interrupted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::UnexpectedEof
    )
}

/// An exclusive `flock` on `<socket>.lock` while a launch claims the socket. Best effort: when
/// the lock cannot be had in time the claim goes ahead without it.
struct ClaimLock(#[allow(dead_code)] Option<std::fs::File>);

impl ClaimLock {
    fn take(socket: &Path) -> Self {
        let mut name = socket.as_os_str().to_owned();
        name.push(".lock");
        let Ok(file) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&name)
        else {
            return Self(None);
        };
        for _ in 0..100 {
            match file.try_lock() {
                Ok(()) => return Self(Some(file)),
                Err(std::fs::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
                Err(std::fs::TryLockError::Error(_)) => break,
            }
        }
        Self(None)
    }
}

fn send(path: &Path, request: &Request) -> io::Result<Answer> {
    let pid = endpoint_pid(path);
    tracing::info!(
        ?pid,
        focus = request.focus,
        urls = request.urls.len(),
        "handing the launch over to the running Axion"
    );
    // Windows' foreground lock: this process has the user's input (they just launched it), the
    // running one has not. Say it may take the foreground before it is asked to.
    #[cfg(windows)]
    if request.focus
        && let Some(pid) = pid
    {
        let allowed = crate::platform::windows::allow_foreground(pid);
        tracing::info!(pid, allowed, "letting the running Axion take the foreground");
    }
    let mut stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(ANSWER_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(encode(request).as_bytes())?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    parse_answer(&answer).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "the running Axion did not accept the request")
    })
}

fn parse_answer(line: &str) -> Option<Answer> {
    let line = line.trim();
    if line == ANSWER {
        return Some(Answer::Taken);
    }
    if line == ANSWER_CLOSING {
        return Some(Answer::Closing);
    }
    let rest = line.strip_prefix(ANSWER_HUNG)?;
    Some(Answer::Hung(rest.trim().parse().ok()))
}

/// The process of the instance behind `path`, from its endpoint (Windows; on Unix the socket
/// does not say).
#[cfg(windows)]
fn endpoint_pid(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.split_whitespace().nth(2)?.parse().ok()
}

#[cfg(unix)]
fn endpoint_pid(_path: &Path) -> Option<u32> {
    None
}

fn listen(
    listener: UnixListener,
    path: &Path,
    wake: impl Fn() + Send + Sync + 'static,
    beats: &'static AtomicU64,
) -> Inbox {
    let queue = Arc::new(Mutex::new(Vec::new()));
    let closing = Arc::new(AtomicBool::new(false));
    let inbox = Inbox { queue: queue.clone(), path: path.to_owned(), closing: closing.clone() };
    let spawned = std::thread::Builder::new().name("instance-socket".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            serve(stream, |request| {
                if closing.load(Ordering::SeqCst) {
                    return format!("{ANSWER_CLOSING}\n");
                }
                if !main_thread_alive(&wake, beats, &closing, LIVENESS_WAIT) {
                    if closing.load(Ordering::SeqCst) {
                        return format!("{ANSWER_CLOSING}\n");
                    }
                    tracing::warn!("a launch arrived but the main thread did not come round: answering hung");
                    return format!("{ANSWER_HUNG} {}\n", std::process::id());
                }
                // Queued before the launcher is answered: once it has `ok`, the URLs are ours.
                queue.lock().unwrap_or_else(PoisonError::into_inner).push(request);
                wake();
                format!("{ANSWER}\n")
            });
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("single instance: no listener thread: {e}");
    }
    inbox
}

/// Wakes the main thread and waits up to `limit` for it to [`beat`]. Stops early (false) when
/// the instance starts to quit.
fn main_thread_alive(wake: &impl Fn(), beats: &AtomicU64, closing: &AtomicBool, limit: Duration) -> bool {
    let before = beats.load(Ordering::Relaxed);
    wake();
    let deadline = Instant::now() + limit;
    loop {
        if beats.load(Ordering::Relaxed) != before {
            return true;
        }
        if closing.load(Ordering::SeqCst) || Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn serve(stream: UnixStream, answer: impl FnOnce(Request) -> String) -> Option<()> {
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
    let request = decode(&mut BufReader::new(&stream)).ok()??;
    let line = answer(request);
    // The launching process can exit (or act on a hung instance) now.
    (&stream).write_all(line.as_bytes()).ok()
}

/// The local channel between launches: a Unix socket on Unix.
#[cfg(unix)]
mod transport {
    pub use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};
}

/// The local channel between launches on Windows: a loopback TCP port. The "socket path" is a
/// small file holding the port and a random secret; every connection starts with that secret, so
/// another user's process on the machine cannot hand us links. Mirrors the parts of the Unix
/// socket API this module uses (`bind` fails with `AddrInUse` while the file exists, `connect`
/// with `NotFound` / `ConnectionRefused` for a missing or dead instance).
#[cfg(windows)]
mod transport {
    use std::hash::{BuildHasher as _, Hasher as _};
    use std::io::{self, Read, Write};
    use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
    use std::path::Path;
    use std::time::Duration;

    pub struct Listener {
        inner: TcpListener,
        secret: String,
    }

    pub struct Stream(TcpStream);

    fn random_secret() -> String {
        let state = std::collections::hash_map::RandomState::new();
        (0..2)
            .map(|i| {
                let mut hasher = state.build_hasher();
                hasher.write_u32(std::process::id() ^ i);
                format!("{:016x}", hasher.finish())
            })
            .collect()
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let inner = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
            let secret = random_secret();
            // An existing endpoint file is what a bound Unix socket is to `bind`: "address in
            // use", so `claim_at` asks whether anybody listens and removes a stale one.
            let mut file =
                std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| {
                    if e.kind() == io::ErrorKind::AlreadyExists {
                        io::Error::new(io::ErrorKind::AddrInUse, e)
                    } else {
                        e
                    }
                })?;
            // The process id lets a later launch end this one if it hangs (`crate::stale`).
            write!(file, "{} {secret} {}", inner.local_addr()?.port(), std::process::id())?;
            Ok(Self { inner, secret })
        }

        /// The accepted connections that began with our secret.
        pub fn incoming(&self) -> impl Iterator<Item = io::Result<Stream>> + '_ {
            self.inner.incoming().filter_map(|conn| {
                let mut stream = match conn {
                    Ok(stream) => stream,
                    Err(e) => return Some(Err(e)),
                };
                stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
                let mut got = vec![0u8; self.secret.len() + 1];
                // A peer that closes at once (the "is anybody there" check) or sends something else
                // is dropped without an answer.
                stream.read_exact(&mut got).ok()?;
                (got.ends_with(b"\n") && got.starts_with(self.secret.as_bytes()))
                    .then_some(Ok(Stream(stream)))
            })
        }
    }

    impl Stream {
        pub fn connect(path: &Path) -> io::Result<Self> {
            let text = std::fs::read_to_string(path)?;
            let mut parts = text.split_whitespace();
            let (Some(port), Some(secret)) = (parts.next(), parts.next()) else {
                return Err(io::Error::new(io::ErrorKind::NotFound, "unreadable endpoint file"));
            };
            let port: u16 = port.parse().map_err(|_| io::Error::new(io::ErrorKind::NotFound, "bad port"))?;
            let mut stream = TcpStream::connect_timeout(
                &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
                Duration::from_secs(3),
            )?;
            stream.write_all(format!("{secret}\n").as_bytes())?;
            Ok(Self(stream))
        }

        pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
            self.0.set_read_timeout(timeout)
        }

        pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
            self.0.set_write_timeout(timeout)
        }
    }

    impl Read for Stream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl Write for Stream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    impl Read for &Stream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            (&self.0).read(buf)
        }
    }

    impl Write for &Stream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            (&self.0).write(buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            (&self.0).flush()
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn requests_survive_the_wire() {
        let request = Request {
            urls: vec![
                "https://a.example/?q=50%25&x=1".into(),
                "line\nbreak\r%".into(),
                "file:///tmp/a b.html".into(),
            ],
            focus: true,
            token: Some("tok%en 1".into()),
            new_window: true,
            private: true,
        };
        let text = encode(&request);
        assert_eq!(text.lines().count(), 9, "one line per URL: {text}");
        let back = decode(&mut text.as_bytes()).expect("reads").expect("speaks the protocol");
        assert_eq!(back, request);
    }

    #[test]
    fn the_token_comes_from_the_launch_environment() {
        fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
            move |key| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_owned())
        }
        assert_eq!(token_from(env(&[])), None);
        assert_eq!(token_from(env(&[("XDG_ACTIVATION_TOKEN", " kwin-3 ")])).as_deref(), Some("kwin-3"));
        // Wayland's token wins over an X11 startup id.
        let both = env(&[("DESKTOP_STARTUP_ID", "x11_TIME42"), ("XDG_ACTIVATION_TOKEN", "kwin-3")]);
        assert_eq!(token_from(both).as_deref(), Some("kwin-3"));
        assert_eq!(token_from(env(&[("DESKTOP_STARTUP_ID", "x11_TIME42")])).as_deref(), Some("x11_TIME42"));
        // Blank or broken values are no token (a line break would end the wire line).
        let broken = env(&[("XDG_ACTIVATION_TOKEN", "a\nb"), ("DESKTOP_STARTUP_ID", "  ")]);
        assert_eq!(token_from(broken), None);
    }

    #[test]
    fn strangers_are_refused() {
        assert_eq!(decode(&mut "GET / HTTP/1.1\r\n\r\n".as_bytes()).expect("reads"), None);
        assert_eq!(decode(&mut "".as_bytes()).expect("reads"), None);
        // Cut off before `end`.
        assert_eq!(decode(&mut format!("{HELLO}\nurl x\n").as_bytes()).expect("reads"), None);
    }

    #[test]
    fn arguments_become_urls() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("page one.html"), "x").expect("file");
        let args: Vec<String> =
            ["--capture=a.png", "https://x.example/a", "page one.html", "example.org", "about:blank", "-h"]
                .map(String::from)
                .into();
        let urls = urls_from_args(&args, dir.path());
        let expected_file = format!("file://{}/page%20one.html", dir.path().to_string_lossy());
        assert_eq!(urls, ["https://x.example/a", expected_file.as_str(), "example.org", "about:blank"]);
        assert_eq!(file_url(Path::new("/a/b/../c d")), "file:///a/c%20d");
    }

    #[test]
    fn the_second_launch_hands_its_urls_to_the_first() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("i.sock");
        let woke = Arc::new(AtomicUsize::new(0));
        let counter = woke.clone();
        // The main thread of the first comes round when woken.
        let first = match claim_at(&path, &Request::default(), move || {
            counter.fetch_add(1, Ordering::SeqCst);
            beat();
        })
        .expect("first claim")
        {
            Claim::Primary(inbox) => inbox,
            _ => panic!("the first launch is the instance"),
        };
        let request = Request {
            urls: vec!["https://example.com/".into()],
            focus: true,
            // The launcher's activation token reaches the running window (it raises with it).
            token: Some("kwin-7".into()),
            new_window: false,
            private: false,
        };
        assert!(matches!(claim_at(&path, &request, || {}).expect("second claim"), Claim::Forwarded));
        // The answer comes before the queue is filled: wait for it.
        for _ in 0..100 {
            if woke.load(Ordering::SeqCst) > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(first.drain(), [request]);
        assert!(first.drain().is_empty());
        drop(first);
        assert!(!path.exists(), "the owner removes its socket");
    }

    #[test]
    fn a_live_chromium_on_the_profile_is_found() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(profile_holder(dir.path()), None, "no lock");
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname").expect("hostname");
        let lock = dir.path().join("SingletonLock");
        let link = |pid: u32| {
            let _ = std::fs::remove_file(&lock);
            std::os::unix::fs::symlink(format!("{}-{pid}", host.trim()), &lock).expect("link");
        };
        let parent = std::os::unix::process::parent_id();
        link(parent);
        assert_eq!(profile_holder(dir.path()), Some(parent));
        link(std::process::id());
        assert_eq!(profile_holder(dir.path()), None, "our own");
        link(u32::MAX - 1);
        assert_eq!(profile_holder(dir.path()), None, "left by a process that is gone");
        let _ = std::fs::remove_file(&lock);
        std::os::unix::fs::symlink(format!("elsewhere-{parent}"), &lock).expect("link");
        assert_eq!(profile_holder(dir.path()), None, "another machine's");
    }

    #[test]
    fn a_dead_instances_socket_is_replaced() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("i.sock");
        // A socket file nobody listens on (the listener was dropped without cleanup).
        drop(UnixListener::bind(&path).expect("bind"));
        assert!(path.exists());
        assert!(matches!(claim_at(&path, &Request::default(), || {}).expect("claim"), Claim::Primary(_)));
    }

    #[test]
    fn answers_are_read() {
        assert_eq!(parse_answer("ok\n"), Some(Answer::Taken));
        assert_eq!(parse_answer("closing\n"), Some(Answer::Closing));
        assert_eq!(parse_answer("hung 4242\n"), Some(Answer::Hung(Some(4242))));
        assert_eq!(parse_answer("hung\n"), Some(Answer::Hung(None)));
        assert_eq!(parse_answer("what\n"), None);
    }

    #[test]
    fn a_hung_instance_is_reported_not_fed() {
        // Nobody ever beats: the first instance's main thread hangs.
        static NEVER: AtomicU64 = AtomicU64::new(0);
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("i.sock");
        let first = match claim_with(&path, &Request::default(), || {}, &NEVER, CLOSING_WAIT).expect("first")
        {
            Claim::Primary(inbox) => inbox,
            _ => panic!("the first launch is the instance"),
        };
        let request = Request { urls: vec!["https://example.com/".into()], ..Default::default() };
        match claim_with(&path, &request, || {}, &NEVER, CLOSING_WAIT).expect("second") {
            Claim::Unresponsive { pid } => {
                assert_eq!(pid, Some(std::process::id()), "the hung one names itself")
            }
            _ => panic!("a hung instance must not take the launch"),
        }
        assert!(first.drain().is_empty(), "the URLs did not go to the hung window");
    }

    #[test]
    fn a_quitting_instance_is_waited_for() {
        static BEATING: AtomicU64 = AtomicU64::new(0);
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("i.sock");
        let first = match claim_with(
            &path,
            &Request::default(),
            || {
                BEATING.fetch_add(1, Ordering::Relaxed);
            },
            &BEATING,
            CLOSING_WAIT,
        )
        .expect("first")
        {
            Claim::Primary(inbox) => inbox,
            _ => panic!("the first launch is the instance"),
        };
        first.closing();
        // Too slow to quit: reported once the wait is over.
        let slow = claim_with(&path, &Request::default(), || {}, &BEATING, Duration::from_millis(300));
        assert!(matches!(slow.expect("claim"), Claim::Unresponsive { .. }));
        // Quits in time: the launch becomes the instance.
        let quitter = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(first);
        });
        let next = claim_with(&path, &Request::default(), || {}, &BEATING, Duration::from_secs(10));
        quitter.join().expect("join");
        assert!(matches!(next.expect("claim"), Claim::Primary(_)));
    }

    #[test]
    fn old_window_dirs_go_but_a_live_windows_stays() {
        let dir = tempfile::tempdir().expect("temp dir");
        let mine = dir.path().join("window-profiles").join(std::process::id().to_string());
        let dead = dir.path().join("window-profiles").join((u32::MAX - 1).to_string());
        let record = dir.path().join("handoff").join("1-2-3.axiontab");
        std::fs::create_dir_all(&mine).expect("mine");
        std::fs::create_dir_all(&dead).expect("dead");
        std::fs::create_dir_all(record.parent().expect("parent")).expect("handoff");
        std::fs::write(&record, "{}").expect("record");
        remove_old_window_dirs(dir.path());
        assert!(mine.exists(), "a running window's data stays");
        assert!(!dead.exists());
        assert!(!dir.path().join("handoff").exists());
        std::fs::remove_dir_all(&mine).expect("rm");
        remove_old_window_dirs(dir.path());
        assert!(!dir.path().join("window-profiles").exists(), "the empty directory goes too");
    }

    #[test]
    fn profiles_have_their_own_sockets() {
        let a = tempfile::tempdir().expect("a");
        let b = tempfile::tempdir().expect("b");
        let (pa, pb) = (socket_path(a.path()).expect("a"), socket_path(b.path()).expect("b"));
        assert_ne!(pa, pb);
        assert_eq!(pa, socket_path(a.path()).expect("again"));
        assert!(pa.as_os_str().len() <= MAX_SOCKET_PATH + 10);
    }
}

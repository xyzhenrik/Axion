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
//! More than one window: Chromium allows one process per profile directory, so every further
//! window is a process of its own (`--new-window`, see [`new_window_args`]) that gives Chromium
//! a private cache directory under the profile's `window-profiles/` (removed when it quits) and
//! shares everything of Axion's own (history, bookmarks, settings, passwords). The windows keep
//! their cookies (logins) in step over these sockets (`crate::cookie_sync`: an `AXION-SYNC 1`
//! line, then one line of JSON, answered with `ok`); other site data (localStorage, IndexedDB)
//! stays per window. See docs/macos/multi-window.md for moving all windows into one process.
//! An extra window opens its first web pages once it has the cookies (`general.window_cookie_wait_ms`),
//! and the account's session (tabs, tab groups) stays with the first window. A `--new-window`
//! launch with no first window running (the desktop's "New Window" action while Axion is
//! closed) becomes the first window ([`hub_running`]).

use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axion_engine::cef::Waker;

use self::transport::{Listener as UnixListener, Stream as UnixStream};

const HELLO: &str = "AXION-OPEN 1";
/// A cookie batch between the windows of an account (see `crate::cookie_sync`): this line,
/// then the batch as one line of JSON.
const SYNC_HELLO: &str = "AXION-SYNC 1";
const ANSWER: &str = "ok";
/// Longest cookie batch accepted (bytes): a whole profile's cookies.
const MAX_SYNC_LINE: u64 = 64 * 1024 * 1024;
/// A connection that says nothing for this long is dropped, so one stuck client never blocks
/// the listener; a client waits this long for the running window's answer.
const IO_TIMEOUT: Duration = Duration::from_secs(3);
/// How long quitting waits for the listener to catch up with launches that just arrived.
const BARRIER_TIMEOUT: Duration = Duration::from_millis(60);
/// Most URLs one launch may hand over.
const MAX_URLS: usize = 256;
/// Longest line accepted (bytes).
const MAX_LINE: u64 = 64 * 1024;
/// Unix socket paths are limited to about 108 bytes.
#[cfg(unix)]
const MAX_SOCKET_PATH: usize = 100;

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
        ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .map(|v| v.trim().to_owned())
            .find(|v| !v.is_empty() && !v.contains(['\n', '\r']))
    }
}

/// The directory of the profile under which the extra windows keep their Chromium data.
pub const WINDOW_PROFILES_DIR: &str = "window-profiles";

/// The Chromium data directory of the extra window run by process `pid` on `profile`.
pub fn window_profile_dir(profile: &Path, pid: u32) -> PathBuf {
    profile.join(WINDOW_PROFILES_DIR).join(pid.to_string())
}

/// Removes the data directories of extra windows whose process is gone (a crash left them).
pub fn prune_window_profiles(profile: &Path) {
    let Ok(entries) = std::fs::read_dir(profile.join(WINDOW_PROFILES_DIR)) else { return };
    for entry in entries.flatten() {
        let alive = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
            .is_some_and(|pid| Path::new("/proc").join(pid.to_string()).exists());
        if !alive && let Err(e) = std::fs::remove_dir_all(entry.path()) {
            tracing::debug!(path = %entry.path().display(), "removing a stale window profile failed: {e}");
        }
    }
}

/// The command line of an extra window: this account, about this size, showing `urls`
/// (switches among them are left out: they would be read as options).
pub fn new_window_args(account: &str, size: Option<(f64, f64)>, urls: &[String]) -> Vec<String> {
    let mut args = vec!["--new-window".to_owned(), format!("--account={account}")];
    if let Some(size) = size {
        args.push(format!("--size={:.0}x{:.0}", size.0, size.1));
    }
    args.extend(urls.iter().filter(|u| !u.starts_with('-') && !u.trim().is_empty()).cloned());
    args
}

/// Starts another Axion process for a new window. Its environment (`AXION_PROFILE_DIR`,
/// `AXION_NO_FOCUS` …) carries over; the child is reaped in the background.
pub fn spawn_window(args: &[String], activation_token: Option<&str>) -> io::Result<u32> {
    let mut exe = std::env::current_exe()?;
    // Linux appends " (deleted)" to the path of a binary that was replaced while it runs (an
    // update, a rebuild): start the file that is there now.
    if let Some(name) = exe.to_str().and_then(|p| p.strip_suffix(" (deleted)")) {
        exe = PathBuf::from(name);
    }
    tracing::info!(exe = %exe.display(), ?args, "starting another window");
    let mut command = std::process::Command::new(exe);
    command.args(args);
    // `AXION_TRACE_NEWWINDOW`: the new window counts its stages from the click.
    if let Some(t0) = crate::nwtrace::child_t0() {
        command.env(crate::nwtrace::T0_ENV, t0);
    }
    // The launcher's token lets the new window take the focus (winit reads it at startup).
    if let Some(token) = activation_token {
        command.env("XDG_ACTIVATION_TOKEN", token).env("DESKTOP_STARTUP_ID", token);
    }
    let mut child = command.spawn()?;
    let pid = child.id();
    std::thread::Builder::new().name("axion-window-wait".into()).spawn(move || {
        let _ = child.wait();
    })?;
    Ok(pid)
}

/// The socket an extra window (process `pid`, a child of the instance on `profile`) listens on,
/// so the instance can hand later links to it (see `external_links::LinkWindow`).
pub fn window_socket(profile: &Path, pid: u32) -> io::Result<PathBuf> {
    socket_path(&window_profile_dir(profile, pid))
}

/// Whether a first window (the instance that owns the account's profile) listens on `profile`.
/// An extra window (`--new-window`) is only one with such a window running: started without
/// one (the desktop's "New Window" action while Axion is closed) it would open a Chromium
/// profile of its own without the account's session and logins.
pub fn hub_running(profile: &Path) -> bool {
    socket_path(profile).is_ok_and(|path| listening(&path))
}

/// Whether somebody accepts connections on `socket` (the listener reads nothing from a
/// connection that closes at once).
fn listening(socket: &Path) -> bool {
    UnixStream::connect(socket).is_ok()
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
pub fn pid_alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

/// Whether process `pid` still runs.
#[cfg(windows)]
pub fn pid_alive(pid: u32) -> bool {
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

/// Hands `request` to the window listening on `socket`.
pub fn forward(socket: &Path, request: &Request) -> io::Result<()> {
    send(socket, request)
}

/// Makes this extra window listen on its own socket; its requests arrive in the inbox.
pub fn listen_as_window(socket: &Path, wake: impl Fn() + Send + Sync + 'static) -> io::Result<Inbox> {
    match claim_at(socket, &Request::default(), wake)? {
        Claim::Primary(inbox) => Ok(inbox),
        Claim::Forwarded => Err(io::Error::new(io::ErrorKind::AddrInUse, "the window socket is taken")),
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

/// What arrives on a socket.
#[derive(Debug, PartialEq, Eq)]
enum Message {
    Open(Request),
    /// A cookie batch, still as its line of JSON.
    Sync(String),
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

/// Reads one message; `None` when the peer did not speak this protocol.
fn decode_message(reader: &mut impl BufRead) -> io::Result<Option<Message>> {
    match read_line(reader, MAX_LINE)?.as_deref() {
        Some(HELLO) => Ok(decode_request(reader)?.map(Message::Open)),
        Some(SYNC_HELLO) => Ok(read_line(reader, MAX_SYNC_LINE)?.map(Message::Sync)),
        _ => Ok(None),
    }
}

/// Reads one request; `None` when the peer did not speak this protocol.
#[cfg(test)]
pub fn decode(reader: &mut impl BufRead) -> io::Result<Option<Request>> {
    match decode_message(reader)? {
        Some(Message::Open(request)) => Ok(Some(request)),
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
    /// Cookie batches of the account's other windows (lines of JSON, see `crate::cookie_sync`).
    sync: Arc<Mutex<Vec<String>>>,
    path: PathBuf,
}

impl Inbox {
    /// Takes what has arrived.
    pub fn drain(&self) -> Vec<Request> {
        std::mem::take(&mut *self.queue.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Takes the cookie batches that have arrived.
    pub fn drain_sync(&self) -> Vec<String> {
        std::mem::take(&mut *self.sync.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Stops being the instance (the socket goes) and returns the URLs nobody acted on, from
    /// launches that arrived while the window was closing. Call after the browser has shut down,
    /// so a launch in that time still found the socket and was answered.
    pub fn close_and_drain(self) -> Vec<String> {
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
    // One launch at a time decides who the instance is.
    let _lock = ClaimLock::take(path);
    // A few rounds: a stale socket is removed after a refusal, and an instance that is just
    // quitting (socket gone between our bind and connect) leaves the socket to us.
    for round in 0..4 {
        match UnixListener::bind(path) {
            Ok(listener) => return Ok(Claim::Primary(listen(listener, path, wake))),
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => match send(path, request) {
                Ok(()) => return Ok(Claim::Forwarded),
                Err(e) if matches!(e.kind(), io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound) => {
                    // Nobody listens: left behind by a process that died.
                    let _ = std::fs::remove_file(path);
                }
                Err(e) if round < 3 && is_transient(&e) => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(e),
            },
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AddrInUse, "could not take over the instance socket"))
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

fn send(path: &Path, request: &Request) -> io::Result<()> {
    send_text(path, &encode(request))
}

/// Hands a cookie batch (one line of JSON) to the window listening on `socket`.
pub fn send_sync(socket: &Path, batch: &str) -> io::Result<()> {
    if batch.contains(['\n', '\r']) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a batch is one line"));
    }
    send_text(socket, &format!("{SYNC_HELLO}\n{batch}\n"))
}

fn send_text(path: &Path, text: &str) -> io::Result<()> {
    let mut stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(text.as_bytes())?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    if answer.trim() == ANSWER {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidData, "the running Axion did not accept the request"))
    }
}

fn listen(listener: UnixListener, path: &Path, wake: impl Fn() + Send + Sync + 'static) -> Inbox {
    let queue = Arc::new(Mutex::new(Vec::new()));
    let sync = Arc::new(Mutex::new(Vec::new()));
    let inbox = Inbox { queue: queue.clone(), sync: sync.clone(), path: path.to_owned() };
    let spawned = std::thread::Builder::new().name("instance-socket".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            // Queued before the launcher is answered: once it has `ok`, the URLs are ours.
            serve(stream, |message| {
                match message {
                    Message::Open(request) => {
                        queue.lock().unwrap_or_else(PoisonError::into_inner).push(request)
                    }
                    Message::Sync(batch) => sync.lock().unwrap_or_else(PoisonError::into_inner).push(batch),
                }
                wake();
            });
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("single instance: no listener thread: {e}");
    }
    inbox
}

fn serve(stream: UnixStream, accept: impl FnOnce(Message)) -> Option<()> {
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
    let message = decode_message(&mut BufReader::new(&stream)).ok()??;
    accept(message);
    // The launching process can exit now.
    (&stream).write_all(format!("{ANSWER}\n").as_bytes()).ok()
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
            write!(file, "{} {secret}", inner.local_addr()?.port())?;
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
            let (port, secret) = text
                .trim()
                .split_once(' ')
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unreadable endpoint file"))?;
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
        let first = match claim_at(&path, &Request::default(), move || {
            counter.fetch_add(1, Ordering::SeqCst);
        })
        .expect("first claim")
        {
            Claim::Primary(inbox) => inbox,
            Claim::Forwarded => panic!("the first launch is the instance"),
        };
        let request = Request {
            urls: vec!["https://example.com/".into()],
            focus: true,
            token: None,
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
    fn cookie_batches_arrive_apart_from_launches() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("w.sock");
        let inbox = listen_as_window(&path, || {}).expect("listens");
        send_sync(&path, r#"{"from":7}"#).expect("sent");
        assert!(send_sync(&path, "two\nlines").is_err(), "a batch is one line");
        // `send_sync` returns once the batch is queued.
        assert_eq!(inbox.drain_sync(), [r#"{"from":7}"#]);
        assert!(inbox.drain().is_empty(), "not a launch");
    }

    #[test]
    fn a_running_first_window_is_told_from_a_stale_socket() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("i.sock");
        assert!(!listening(&path), "no socket");
        drop(UnixListener::bind(&path).expect("bind"));
        assert!(!listening(&path), "a socket nobody listens on");
        let _ = std::fs::remove_file(&path);
        let inbox = match claim_at(&path, &Request::default(), || {}).expect("claim") {
            Claim::Primary(inbox) => inbox,
            Claim::Forwarded => panic!("the first launch is the instance"),
        };
        assert!(listening(&path));
        // The probe is no launch: nothing arrives.
        std::thread::sleep(Duration::from_millis(50));
        assert!(inbox.drain().is_empty());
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
    fn new_window_command_line() {
        let urls = ["https://a.example/".to_owned(), "--evil".to_owned(), " ".to_owned()];
        assert_eq!(
            new_window_args("main", Some((1200.4, 800.0)), &urls),
            ["--new-window", "--account=main", "--size=1200x800", "https://a.example/"]
        );
    }

    #[test]
    fn new_window_args_drop_switches_and_blanks() {
        let urls = ["--evil".to_owned(), " ".to_owned(), "https://b.example/".to_owned()];
        assert_eq!(
            new_window_args("main", None, &urls),
            ["--new-window", "--account=main", "https://b.example/"]
        );
    }

    #[test]
    fn new_window_without_a_size_takes_the_default() {
        assert_eq!(new_window_args("main", None, &[]), ["--new-window", "--account=main"]);
    }

    #[test]
    fn stale_window_profiles_are_pruned() {
        let dir = tempfile::tempdir().expect("temp dir");
        let mine = window_profile_dir(dir.path(), std::process::id());
        let dead = window_profile_dir(dir.path(), u32::MAX - 1);
        std::fs::create_dir_all(&mine).expect("mine");
        std::fs::create_dir_all(&dead).expect("dead");
        prune_window_profiles(dir.path());
        assert!(mine.exists());
        assert!(!dead.exists());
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

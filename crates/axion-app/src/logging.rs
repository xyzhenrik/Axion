//! Logging and startup diagnostics of the browser process.
//!
//! Axion is a GUI program on Windows (no stderr), so everything it logs also goes to a file:
//!
//! | Platform | Log folder |
//! |---|---|
//! | Windows | `%LOCALAPPDATA%\axion\logs` (machine local, not roaming) |
//! | Linux | `$XDG_STATE_HOME/axion/logs`, else `~/.local/state/axion/logs` |
//! | macOS | `~/Library/Logs/Axion` |
//!
//! `AXION_LOG_DIR` moves it. The folder does not depend on the account or the settings, so the
//! very first lines of a start (before accounts and settings are read) already land in it.
//!
//! Files: `axion.log` (this process: header block, startup stages, GPU, errors, panics),
//! `chromium.log` (Chromium's own log, see `logging.chromium_level`), `crash-<time>.dmp`
//! (Windows minidumps, see [`crate::platform::crashdump`]), `running-<pid>.marker` (see
//! [`claim_marker`]). `axion.log` is appended to by every Axion start (a second launch that
//! hands its links to the running window writes there too, with its own header), and when it
//! passes `logging.max_file_mb` it is renamed to `axion-<date>-<time>.log`; the newest
//! `logging.keep_files` of those stay. Lines are written unbuffered, one `write` each, so nothing
//! is lost to a crash or a panic and no flushing is needed. Only the browser process logs:
//! Chromium's helper processes exit in `run_subprocess_if_needed`, before this module starts.
//!
//! The level is `AXION_LOG`, else `RUST_LOG`, else `logging.level` (the default until the
//! settings are read: `info,wgpu_core=warn,wgpu_hal=warn`). `AXION_LOG=debug` for troubleshooting.
//! Nothing is ever uploaded.

mod dialog;
mod sysinfo;

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Registry, reload};

pub use dialog::{ask, report_fatal, report_panic};

/// The log of this process.
pub const FILE_NAME: &str = "axion.log";
/// The filter used until `logging.level` is read.
pub const DEFAULT_FILTER: &str = "info,wgpu_core=warn,wgpu_hal=warn";
const MARKER_PREFIX: &str = "running-";
const MARKER_SUFFIX: &str = ".marker";
/// How much of the end of `axion.log` is read for "Copy Diagnostics".
const TAIL_BYTES: u64 = 256 * 1024;
const MIB: u64 = 1024 * 1024;

// ---- where the logs are ----------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
    Mac,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Linux
        }
    }
}

/// What decides the log folder (injected so the rules are testable on every platform).
#[derive(Clone, Debug)]
pub struct DirEnv {
    pub os: Os,
    pub axion_log_dir: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    pub xdg_state_home: Option<PathBuf>,
    /// The home folder (`USERPROFILE` on Windows, `HOME` elsewhere).
    pub home: Option<PathBuf>,
    pub temp: PathBuf,
}

impl DirEnv {
    pub fn current() -> Self {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let os = Os::current();
        Self {
            os,
            axion_log_dir: var("AXION_LOG_DIR"),
            local_app_data: var("LOCALAPPDATA"),
            xdg_state_home: var("XDG_STATE_HOME"),
            home: var(if os == Os::Windows { "USERPROFILE" } else { "HOME" }),
            temp: std::env::temp_dir(),
        }
    }
}

/// The folder of the log files (see the module docs). Never fails: without a home folder the
/// system's temporary folder is used.
pub fn resolve_log_dir(env: &DirEnv) -> PathBuf {
    if let Some(dir) = &env.axion_log_dir {
        return dir.clone();
    }
    let fallback = || env.temp.join("axion").join("logs");
    match env.os {
        Os::Windows => match (&env.local_app_data, &env.home) {
            (Some(local), _) => local.join("axion").join("logs"),
            (None, Some(home)) => home.join("AppData").join("Local").join("axion").join("logs"),
            _ => fallback(),
        },
        Os::Mac => match &env.home {
            Some(home) => home.join("Library").join("Logs").join("Axion"),
            None => fallback(),
        },
        Os::Linux => match (&env.xdg_state_home, &env.home) {
            // The XDG rule: a relative path in the variable is ignored.
            (Some(state), _) if state.is_absolute() => state.join("axion").join("logs"),
            (_, Some(home)) => home.join(".local").join("state").join("axion").join("logs"),
            _ => fallback(),
        },
    }
}

// ---- rotation --------------------------------------------------------------------------------

/// `axion-20261216-101530.log`: the name an `axion.log` that grew too large is renamed to.
pub fn rotated_name(stamp: &str) -> String {
    format!("axion-{stamp}.log")
}

/// Whether `name` is a rotated log (`axion-<yyyymmdd>-<hhmmss>[-n].log`, not `axion.log` or
/// `axion-helper.log`).
fn is_rotated(name: &str) -> bool {
    let Some(stamp) = name.strip_prefix("axion-").and_then(|n| n.strip_suffix(".log")) else {
        return false;
    };
    let mut parts = stamp.splitn(3, '-');
    let digits = |p: Option<&str>, len: Option<usize>| {
        p.is_some_and(|p| {
            !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && len.is_none_or(|l| p.len() == l)
        })
    };
    digits(parts.next(), Some(8))
        && digits(parts.next(), Some(6))
        && parts.next().is_none_or(|n| digits(Some(n), None))
}

/// Which of the files in a log folder to delete so that the newest `keep` rotated logs stay
/// (rotated names sort by time). Other files are never listed.
pub fn files_to_delete(names: &[String], keep: usize) -> Vec<String> {
    let mut rotated: Vec<&String> = names.iter().filter(|n| is_rotated(n)).collect();
    rotated.sort();
    let excess = rotated.len().saturating_sub(keep);
    rotated.into_iter().take(excess).cloned().collect()
}

#[cfg_attr(not(windows), allow(dead_code))] // minidumps are Windows only (tested everywhere)
/// The same for `prefix<anything>suffix` files whose names sort by time (minidumps).
pub fn oldest_beyond(names: &[String], prefix: &str, suffix: &str, keep: usize) -> Vec<String> {
    let mut matching: Vec<&String> = names
        .iter()
        .filter(|n| n.starts_with(prefix) && n.ends_with(suffix) && n.len() > prefix.len() + suffix.len())
        .collect();
    matching.sort();
    let excess = matching.len().saturating_sub(keep);
    matching.into_iter().take(excess).cloned().collect()
}

fn list_names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect()
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Deletes the files of `dir` beyond the newest `keep` matching `prefix`/`suffix`.
pub fn prune_files(dir: &Path, prefix: &str, suffix: &str, keep: usize) {
    for name in oldest_beyond(&list_names(dir), prefix, suffix, keep) {
        let _ = fs::remove_file(dir.join(name));
    }
}

fn stamp_now() -> String {
    jiff::Zoned::now().strftime("%Y%m%d-%H%M%S").to_string()
}

// ---- the log file ----------------------------------------------------------------------------

/// `axion.log` with size rotation. Every write is one unbuffered `write` of a whole line, so a
/// crash loses nothing and several processes appending to the same file do not interleave
/// within a line.
pub struct LogFile {
    dir: PathBuf,
    file: Option<File>,
    written: u64,
    max_bytes: u64,
    keep: usize,
    enabled: bool,
}

impl LogFile {
    /// Opens (creating) `dir/axion.log` for appending; rotates it first when it is already too
    /// large.
    pub fn open(dir: &Path, max_mb: u32, keep: u32) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let mut log = Self {
            dir: dir.to_owned(),
            file: None,
            written: 0,
            max_bytes: u64::from(max_mb.max(1)) * MIB,
            keep: keep as usize,
            enabled: true,
        };
        log.reopen()?;
        if log.written > log.max_bytes {
            log.rotate()?;
        }
        Ok(log)
    }

    fn path(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }

    fn reopen(&mut self) -> io::Result<()> {
        let file = OpenOptions::new().create(true).append(true).open(self.path())?;
        self.written = file.metadata().map_or(0, |m| m.len());
        self.file = Some(file);
        Ok(())
    }

    /// Renames the log to `axion-<stamp>.log`, prunes the old ones and starts a new file.
    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        let stamp = stamp_now();
        let mut target = self.dir.join(rotated_name(&stamp));
        let mut n = 1;
        while target.exists() {
            target = self.dir.join(rotated_name(&format!("{stamp}-{n}")));
            n += 1;
        }
        if fs::rename(self.path(), &target).is_err() {
            // Another process holds it open without sharing for delete: start it over.
            let _ = fs::write(self.path(), b"");
        }
        for name in files_to_delete(&list_names(&self.dir), self.keep) {
            let _ = fs::remove_file(self.dir.join(name));
        }
        self.reopen()?;
        let _ = self.append(b"(continued from the previous log file)\n");
        Ok(())
    }

    /// Appends `bytes` (a whole line or block), rotating first when the file would pass its
    /// limit.
    pub fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if !self.enabled {
            return Ok(());
        }
        if self.written > 0 && self.written + bytes.len() as u64 > self.max_bytes && self.rotate().is_err() {
            return Ok(());
        }
        let Some(file) = &mut self.file else { return Ok(()) };
        file.write_all(bytes)?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    pub fn set_limits(&mut self, max_mb: u32, keep: u32) {
        self.max_bytes = u64::from(max_mb.max(1)) * MIB;
        self.keep = keep as usize;
        for name in files_to_delete(&list_names(&self.dir), self.keep) {
            let _ = fs::remove_file(self.dir.join(name));
        }
    }
}

static SINK: Mutex<Option<LogFile>> = Mutex::new(None);

fn sink() -> MutexGuard<'static, Option<LogFile>> {
    SINK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The `tracing` writer: appends each event to the global [`LogFile`].
#[derive(Clone, Copy)]
struct SinkWriter;

impl Write for SinkWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(file) = sink().as_mut() {
            // A log that cannot be written must never take the browser down.
            let _ = file.append(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SinkWriter {
    type Writer = SinkWriter;

    fn make_writer(&'a self) -> Self::Writer {
        SinkWriter
    }
}

/// Local time with milliseconds and the UTC offset: `2026-12-16 10:15:30.123 +01:00`.
struct LocalTime;

impl tracing_subscriber::fmt::time::FormatTime for LocalTime {
    fn format_time(&self, w: &mut tracing_subscriber::fmt::format::Writer<'_>) -> std::fmt::Result {
        write!(w, "{}", jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S%.3f %:z"))
    }
}

/// Appends a block of text to the log file as it is (no level, no filter).
pub fn write_raw(text: &str) {
    if let Some(file) = sink().as_mut() {
        let _ = file.append(text.as_bytes());
    }
}

// ---- start -----------------------------------------------------------------------------------

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static FILTER: OnceLock<reload::Handle<EnvFilter, Registry>> = OnceLock::new();
/// `AXION_LOG` or `RUST_LOG` is set: the settings do not change the level.
static ENV_FILTER: AtomicBool = AtomicBool::new(false);
static HEADER: OnceLock<String> = OnceLock::new();

/// The filter text of the environment: `AXION_LOG`, else `RUST_LOG`.
fn env_filter_text(axion_log: Option<String>, rust_log: Option<String>) -> Option<String> {
    [axion_log, rust_log].into_iter().flatten().map(|v| v.trim().to_owned()).find(|v| !v.is_empty())
}

/// Starts the log: the folder, `axion.log`, and the global `tracing` subscriber (file, and
/// stderr where there is one). Called first thing in the browser process.
pub fn init() {
    let env = DirEnv::current();
    let mut dir = resolve_log_dir(&env);
    let defaults = axion_config::Logging::default();
    let opened = LogFile::open(&dir, defaults.max_file_mb, defaults.keep_files).or_else(|first| {
        // A folder that cannot be written (read-only profile, odd permissions): the temporary
        // folder, so that there is a log at all.
        let alternative = env.temp.join("axion").join("logs");
        eprintln!(
            "axion: the log folder {} is not usable ({first}); using {}",
            dir.display(),
            alternative.display()
        );
        let file = LogFile::open(&alternative, defaults.max_file_mb, defaults.keep_files);
        if file.is_ok() {
            dir = alternative;
        }
        file
    });
    let file_ok = opened.is_ok();
    *sink() = opened.ok();
    crate::platform::crashdump::install(&dir);
    let _ = LOG_DIR.set(dir);

    let from_env = env_filter_text(std::env::var("AXION_LOG").ok(), std::env::var("RUST_LOG").ok());
    ENV_FILTER.store(from_env.is_some(), Ordering::Relaxed);
    let (filter, bad_filter) = match from_env.as_deref().map(EnvFilter::try_new) {
        Some(Ok(filter)) => (filter, None),
        Some(Err(e)) => (EnvFilter::new(DEFAULT_FILTER), Some(e.to_string())),
        None => (EnvFilter::new(DEFAULT_FILTER), None),
    };
    let (filter, handle) = reload::Layer::new(filter);
    let _ = FILTER.set(handle);
    let file_layer = file_ok.then(|| {
        tracing_subscriber::fmt::layer()
            .with_writer(SinkWriter)
            .with_ansi(false)
            .with_timer(LocalTime)
            .with_thread_names(true)
            .with_thread_ids(true)
    });
    // Without a console (Windows GUI program) the standard library drops writes to the missing
    // stderr silently.
    let stderr_layer = tracing_subscriber::fmt::layer().with_writer(io::stderr);
    let _ = Registry::default().with(filter).with(file_layer).with(stderr_layer).try_init();
    if let Some(e) = bad_filter {
        tracing::warn!("the log filter of AXION_LOG/RUST_LOG is not valid ({e}); using the default");
    }
}

/// The folder of the log files, once [`init`] has run.
pub fn log_dir() -> Option<&'static Path> {
    LOG_DIR.get().map(PathBuf::as_path)
}

/// `axion.log` (where it is, whether or not the file could be opened).
pub fn log_file_path() -> Option<PathBuf> {
    log_dir().map(|d| d.join(FILE_NAME))
}

/// `chromium.log` next to `axion.log`.
pub fn chromium_log_path() -> Option<PathBuf> {
    log_dir().map(|d| d.join("chromium.log"))
}

/// Applies `[logging]` once the settings are known (and again whenever they change).
pub fn apply_config(config: &axion_config::Logging) {
    if !ENV_FILTER.load(Ordering::Relaxed)
        && let Some(handle) = FILTER.get()
    {
        match EnvFilter::try_new(config.level.trim()) {
            Ok(filter) => {
                let _ = handle.reload(filter);
            }
            Err(e) => tracing::warn!(level = %config.level, "logging.level is not a valid filter: {e}"),
        }
    }
    if let Some(file) = sink().as_mut() {
        file.enabled = config.file;
        file.set_limits(config.max_file_mb, config.keep_files);
    }
    crate::platform::crashdump::configure(config.minidumps, config.keep_files as usize);
}

// ---- the header block ------------------------------------------------------------------------

/// What the header block of one start says (strings, so that the layout is testable).
pub struct HeaderInfo {
    pub version: String,
    pub build: String,
    pub profile: &'static str,
    pub target: String,
    pub started: String,
    pub pid: u32,
    pub os: String,
    pub cpu: String,
    pub memory: String,
    pub install: String,
    pub exe: String,
    pub command_line: String,
    pub log_dir: String,
    pub env: String,
}

pub fn format_header(h: &HeaderInfo) -> String {
    let mut out = format!("\n===== Axion {} ({}) started {} =====\n", h.version, h.build, h.started);
    let mut line = |name: &str, value: &str| {
        out.push_str(&format!("{name:<13} {value}\n"));
    };
    line("process:", &format!("browser process, pid {}", h.pid));
    line("build:", &format!("{} build, {}", h.profile, h.target));
    line("os:", &h.os);
    line("cpu:", &h.cpu);
    line("memory:", &h.memory);
    line("install:", &h.install);
    line("executable:", &h.exe);
    line("command line:", &h.command_line);
    line("log folder:", &h.log_dir);
    if !h.env.is_empty() {
        line("environment:", &h.env);
    }
    out.push_str("=====\n");
    out
}

/// The environment variables of Axion and wgpu that are set (names and values: none of them
/// holds a secret).
fn relevant_env(vars: impl Iterator<Item = (OsString, OsString)>) -> String {
    let mut found: Vec<String> = vars
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.to_string_lossy().into_owned())))
        .filter(|(k, _)| {
            (k.starts_with("AXION_") || k.starts_with("WGPU_") || k == "RUST_LOG")
                && k != "AXION_DEVICE_KEY_DIR"
        })
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    found.sort();
    found.join(" ")
}

/// Writes the header block of this start into the log (and keeps it for "Copy Diagnostics").
pub fn write_header(args: &[String]) {
    let system = sysinfo::collect();
    let exe = std::env::current_exe().ok();
    let info = HeaderInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        build: crate::update::BUILD.to_owned(),
        profile: if cfg!(debug_assertions) { "debug" } else { "release" },
        target: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        started: jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S %:z").to_string(),
        pid: std::process::id(),
        os: system.os,
        cpu: system.cpu,
        memory: system.memory,
        install: sysinfo::installation_kind(
            Os::current(),
            exe.as_deref().unwrap_or(Path::new("")),
            &sysinfo::InstallEnv::current(),
        )
        .to_owned(),
        exe: exe.map(|p| p.display().to_string()).unwrap_or_default(),
        command_line: redact_args(args).join(" "),
        log_dir: log_dir().map(|d| d.display().to_string()).unwrap_or_default(),
        env: relevant_env(std::env::vars_os()),
    };
    let text = format_header(&info);
    write_raw(&text);
    // Where the console is the log: the same block on stderr (not on Windows: no console).
    if cfg!(not(windows)) {
        eprint!("{text}");
    }
    let _ = HEADER.set(text);
}

// ---- command line redaction ------------------------------------------------------------------

/// Flags whose values say nothing private.
const PLAIN_FLAGS: &[&str] =
    &["--account", "--size", "--position", "--after", "--lead", "--quit-after", "--open"];

/// The command line as the log shows it: no page addresses beyond their host (a query or path
/// can hold tokens), no file names, no typed text.
pub fn redact_args(args: &[String]) -> Vec<String> {
    args.iter().map(|a| redact_arg(a)).collect()
}

fn redact_arg(arg: &str) -> String {
    if let Some(flag) = arg.strip_prefix("--") {
        return match flag.split_once('=') {
            None => arg.to_owned(),
            Some((name, value)) if PLAIN_FLAGS.contains(&format!("--{name}").as_str()) => {
                format!("--{name}={value}")
            }
            Some((name, _)) => format!("--{name}=<redacted>"),
        };
    }
    if arg.starts_with('-') {
        return arg.to_owned();
    }
    match arg.split_once("://") {
        Some((scheme, rest))
            if !scheme.is_empty()
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) =>
        {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            // `user:password@host` keeps only the host.
            let host = authority.rsplit('@').next().unwrap_or("");
            let more = rest.len() > authority.len();
            format!("{scheme}://{host}{}", if more { "/<redacted>" } else { "" })
        }
        _ if arg.contains(':') && !arg.contains(['/', '\\']) => {
            // `about:blank`, `mailto:x@y`: the scheme is enough.
            let scheme = arg.split(':').next().unwrap_or("");
            format!("{scheme}:<redacted>")
        }
        _ => "<path or address>".to_owned(),
    }
}

// ---- startup stages --------------------------------------------------------------------------

static STAGE: Mutex<&'static str> = Mutex::new("starting");
static STARTED_UP: AtomicBool = AtomicBool::new(false);

/// A step of the start was reached: the last one in a log shows where a start died.
pub fn stage(name: &'static str) {
    *STAGE.lock().unwrap_or_else(PoisonError::into_inner) = name;
    tracing::info!(target: "axion::startup", "startup: {name}");
    // A start that moves on is alive: a launch waiting on the instance socket is answered.
    crate::instance::beat();
}

/// The last startup stage reached.
pub fn last_stage() -> &'static str {
    *STAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The first frame was presented: the start succeeded (a failure after this is no start error).
pub fn startup_done() {
    if !STARTED_UP.swap(true, Ordering::Relaxed) {
        stage("first frame presented");
    }
}

pub fn started_up() -> bool {
    STARTED_UP.load(Ordering::Relaxed)
}

/// Test aid (documented in `docs/troubleshooting.md`): `AXION_TEST_FAIL_STARTUP=window|gpu|cef`
/// makes the start fail with an error at that stage, `window:panic` (etc.) with a panic.
pub fn test_fail(stage: &str) -> anyhow::Result<()> {
    let Ok(wanted) = std::env::var("AXION_TEST_FAIL_STARTUP") else { return Ok(()) };
    fail_matches(&wanted, stage)
}

fn fail_matches(wanted: &str, stage: &str) -> anyhow::Result<()> {
    let (name, how) = wanted.split_once(':').unwrap_or((wanted, "error"));
    if name != stage {
        return Ok(());
    }
    if how == "panic" {
        panic!("AXION_TEST_FAIL_STARTUP={wanted}: a panic on purpose at the {stage} stage");
    }
    anyhow::bail!("AXION_TEST_FAIL_STARTUP={wanted}: failing the {stage} stage on purpose")
}

// ---- the previous run ------------------------------------------------------------------------

/// A run of Axion that left its marker behind: it ended without a clean exit (a crash, a kill,
/// a power cut).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviousRun {
    pub pid: u32,
    /// Unix seconds.
    pub started: u64,
    pub version: String,
}

pub fn marker_name(pid: u32) -> String {
    format!("{MARKER_PREFIX}{pid}{MARKER_SUFFIX}")
}

pub fn marker_text(pid: u32, started: u64, version: &str) -> String {
    format!("pid={pid}\nstarted={started}\nversion={version}\n")
}

pub fn parse_marker(name: &str, text: &str) -> Option<PreviousRun> {
    let name_pid: u32 = name.strip_prefix(MARKER_PREFIX)?.strip_suffix(MARKER_SUFFIX)?.parse().ok()?;
    let field = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='));
    Some(PreviousRun {
        pid: field("pid").and_then(|v| v.trim().parse().ok()).unwrap_or(name_pid),
        started: field("started").and_then(|v| v.trim().parse().ok()).unwrap_or(0),
        version: field("version").unwrap_or("").trim().to_owned(),
    })
}

/// The markers (`(file name, contents)`) of runs that are gone: not this process, and `alive`
/// says their process no longer exists. Newest first.
pub fn stale_markers(
    entries: &[(String, String)],
    own_pid: u32,
    alive: impl Fn(u32) -> bool,
) -> Vec<(String, PreviousRun)> {
    let mut stale: Vec<(String, PreviousRun)> = entries
        .iter()
        .filter_map(|(name, text)| Some((name.clone(), parse_marker(name, text)?)))
        .filter(|(_, run)| run.pid != own_pid && !alive(run.pid))
        .collect();
    stale.sort_by_key(|(_, run)| std::cmp::Reverse(run.started));
    stale
}

static PREVIOUS: OnceLock<Option<PreviousRun>> = OnceLock::new();
static MARKER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Looks for the markers of earlier runs that did not exit cleanly (logs them and removes
/// them), then writes this process's marker. [`clean_exit`] removes it again, so a marker that
/// is still there with no process behind it is a reliable "the last run crashed", also for
/// native crashes that leave nothing else. One marker per process: a second launch that only
/// hands its links to the running window does not touch the running one's.
pub fn claim_marker() {
    let Some(dir) = log_dir() else { return };
    let now = unix_now();
    let entries: Vec<(String, String)> = list_names(dir)
        .into_iter()
        .filter(|n| n.starts_with(MARKER_PREFIX) && n.ends_with(MARKER_SUFFIX))
        .filter_map(|n| {
            let text = fs::read_to_string(dir.join(&n)).ok()?;
            Some((n, text))
        })
        .collect();
    let stale = stale_markers(&entries, std::process::id(), crate::instance::pid_alive);
    for (name, run) in &stale {
        tracing::warn!(
            pid = run.pid,
            version = %run.version,
            started = run.started,
            "the previous run ended abnormally (it did not exit cleanly: a crash, a kill or a power cut); look for crash files in {}",
            dir.display()
        );
        let _ = fs::remove_file(dir.join(name));
    }
    let _ = PREVIOUS.set(stale.into_iter().next().map(|(_, run)| run));
    let path = dir.join(marker_name(std::process::id()));
    if fs::write(&path, marker_text(std::process::id(), now, env!("CARGO_PKG_VERSION"))).is_ok() {
        *MARKER.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
    }
}

/// The run before this one ended without a clean exit.
pub fn previous_run_crashed() -> Option<&'static PreviousRun> {
    PREVIOUS.get().and_then(Option::as_ref)
}

/// This process is ending on purpose (a normal quit, a start error that was shown, a hand-over
/// to the running Axion): removes its marker.
pub fn clean_exit() {
    if let Some(path) = MARKER.lock().unwrap_or_else(PoisonError::into_inner).take() {
        let _ = fs::remove_file(path);
    }
    tracing::info!("exiting");
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ---- reading the log back --------------------------------------------------------------------

/// The last `n` lines of `text`.
pub fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// The end of `axion.log`: the last `n` lines.
pub fn tail(n: usize) -> String {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let Some(path) = log_file_path() else { return String::new() };
    let Ok(mut file) = File::open(path) else { return String::new() };
    let len = file.metadata().map_or(0, |m| m.len());
    let start = len.saturating_sub(TAIL_BYTES);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(start)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    // A read that started mid-line drops its first, partial line.
    let text = if start > 0 { text.split_once('\n').map_or("", |(_, rest)| rest) } else { &text };
    last_lines(text, n)
}

/// "Copy Diagnostics": the header of this start and the last `n` log lines.
pub fn diagnostics_text(n: usize) -> String {
    let mut out = String::new();
    if let Some(header) = HEADER.get() {
        out.push_str(header.trim_start());
    }
    out.push_str(&format!("\n----- last {n} lines of {FILE_NAME} -----\n"));
    out.push_str(&tail(n));
    out.push('\n');
    out
}

/// A panic: written to the log as it is (also when the level would hide an error).
pub fn write_panic(report: &str) {
    write_raw(&format!("{} PANIC {report}\n", jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S%.3f %:z")));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(os: Os) -> DirEnv {
        DirEnv {
            os,
            axion_log_dir: None,
            local_app_data: None,
            xdg_state_home: None,
            home: None,
            temp: PathBuf::from("/tmp"),
        }
    }

    #[test]
    fn the_log_folder_per_platform() {
        let windows = DirEnv {
            local_app_data: Some(r"C:\Users\a\AppData\Local".into()),
            home: Some(r"C:\Users\a".into()),
            ..env(Os::Windows)
        };
        assert_eq!(
            resolve_log_dir(&windows),
            PathBuf::from(r"C:\Users\a\AppData\Local").join("axion").join("logs")
        );
        let no_local = DirEnv { local_app_data: None, ..windows };
        assert_eq!(
            resolve_log_dir(&no_local),
            PathBuf::from(r"C:\Users\a").join("AppData").join("Local").join("axion").join("logs")
        );
        let mac = DirEnv { home: Some("/Users/a".into()), ..env(Os::Mac) };
        assert_eq!(resolve_log_dir(&mac), PathBuf::from("/Users/a/Library/Logs/Axion"));
        let linux = DirEnv { home: Some("/home/a".into()), ..env(Os::Linux) };
        assert_eq!(resolve_log_dir(&linux), PathBuf::from("/home/a/.local/state/axion/logs"));
        let xdg = DirEnv { xdg_state_home: Some("/state".into()), ..linux.clone() };
        assert_eq!(resolve_log_dir(&xdg), PathBuf::from("/state/axion/logs"));
        let relative = DirEnv { xdg_state_home: Some("state".into()), ..linux };
        assert_eq!(resolve_log_dir(&relative), PathBuf::from("/home/a/.local/state/axion/logs"));
        assert_eq!(resolve_log_dir(&env(Os::Linux)), PathBuf::from("/tmp/axion/logs"));
        let moved = DirEnv { axion_log_dir: Some("/elsewhere".into()), ..mac };
        assert_eq!(resolve_log_dir(&moved), PathBuf::from("/elsewhere"));
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn rotation_keeps_the_newest_rotated_files_only() {
        let all = names(&[
            "axion.log",
            "axion-helper.log",
            "chromium.log",
            "axion-20261201-100000.log",
            "axion-20261203-100000.log",
            "axion-20261202-100000.log",
            "axion-20261203-100000-1.log",
            "crash-1.dmp",
        ]);
        assert_eq!(
            files_to_delete(&all, 2),
            names(&["axion-20261201-100000.log", "axion-20261202-100000.log"])
        );
        assert!(files_to_delete(&all, 10).is_empty());
        assert_eq!(files_to_delete(&all, 0).len(), 4);
        assert_eq!(rotated_name("20261216-101530"), "axion-20261216-101530.log");
        let dumps = names(&["crash-3.dmp", "crash-1.dmp", "crash-2.dmp", "axion.log"]);
        assert_eq!(oldest_beyond(&dumps, "crash-", ".dmp", 2), names(&["crash-1.dmp"]));
    }

    #[test]
    fn a_log_file_rotates_by_size_and_prunes() {
        let dir = tempfile::tempdir().expect("dir");
        let mut log = LogFile::open(dir.path(), 1, 2).expect("open");
        // 1 MiB limit: a few large blocks cause rotations.
        let block = vec![b'x'; 400 * 1024];
        for _ in 0..12 {
            log.append(&block).expect("write");
            // Rotated names carry the second: make them distinct (collisions get a counter).
        }
        let listed = list_names(dir.path());
        assert!(listed.contains(&FILE_NAME.to_owned()));
        let rotated = listed.iter().filter(|n| is_rotated(n)).count();
        assert!((1..=2).contains(&rotated), "{listed:?}");
        let current = fs::read(dir.path().join(FILE_NAME)).expect("read");
        assert!(current.len() as u64 <= MIB + 64, "{}", current.len());
        assert!(current.starts_with(b"(continued"), "a new file says it continues the last");
    }

    #[test]
    fn a_disabled_log_file_writes_nothing() {
        let dir = tempfile::tempdir().expect("dir");
        let mut log = LogFile::open(dir.path(), 5, 5).expect("open");
        log.enabled = false;
        log.append(b"hidden\n").expect("ok");
        assert_eq!(fs::read(dir.path().join(FILE_NAME)).expect("read"), b"");
    }

    #[test]
    fn command_lines_lose_their_secrets() {
        let args: Vec<String> = [
            "https://user:pw@example.com/path/x?token=abc#frag",
            "http://example.org",
            "--account=work",
            "--address=secret search",
            "--capture=/home/me/shot.png",
            "--maximized",
            "/home/me/tax.pdf",
            "mailto:me@example.com",
            "about:blank",
            "C:\\Users\\me\\a.html",
        ]
        .map(String::from)
        .into();
        let out = redact_args(&args);
        assert_eq!(
            out,
            [
                "https://example.com/<redacted>",
                "http://example.org",
                "--account=work",
                "--address=<redacted>",
                "--capture=<redacted>",
                "--maximized",
                "<path or address>",
                "mailto:<redacted>",
                "about:<redacted>",
                "<path or address>",
            ]
        );
        let joined = out.join(" ");
        assert!(!joined.contains("token") && !joined.contains("tax") && !joined.contains("pw@"));
    }

    #[test]
    fn markers_of_dead_processes_are_the_previous_crash() {
        let text = marker_text(42, 1000, "0.9.0");
        assert_eq!(
            parse_marker(&marker_name(42), &text),
            Some(PreviousRun { pid: 42, started: 1000, version: "0.9.0".into() })
        );
        assert_eq!(parse_marker("running-x.marker", ""), None);
        assert_eq!(parse_marker("axion.log", ""), None);
        // A marker with no readable content still names its pid in the file name.
        assert_eq!(parse_marker(&marker_name(7), "").map(|r| r.pid), Some(7));
        let entries = vec![
            (marker_name(1), marker_text(1, 10, "a")),
            (marker_name(2), marker_text(2, 30, "b")),
            (marker_name(3), marker_text(3, 20, "c")),
            (marker_name(4), marker_text(4, 40, "d")),
        ];
        // 1 is alive (another Axion), 4 is this process.
        let stale = stale_markers(&entries, 4, |pid| pid == 1);
        assert_eq!(stale.iter().map(|(_, r)| r.pid).collect::<Vec<_>>(), [2, 3]);
        assert!(stale_markers(&[], 4, |_| false).is_empty());
    }

    #[test]
    fn the_header_lists_the_essentials() {
        let text = format_header(&HeaderInfo {
            version: "0.9.0".into(),
            build: "v0.9.0-3-gabc".into(),
            profile: "release",
            target: "windows x86_64".into(),
            started: "2026-12-16 10:00:00 +01:00".into(),
            pid: 99,
            os: "Windows 11 (10.0.26100)".into(),
            cpu: "Test CPU, 8 threads".into(),
            memory: "16 GiB".into(),
            install: "installed (per user)".into(),
            exe: "C:\\axion.exe".into(),
            command_line: "--account=work".into(),
            log_dir: "C:\\logs".into(),
            env: String::new(),
        });
        for needle in [
            "Axion 0.9.0 (v0.9.0-3-gabc)",
            "pid 99",
            "Windows 11",
            "Test CPU",
            "16 GiB",
            "installed",
            "--account=work",
            "C:\\logs",
        ] {
            assert!(text.contains(needle), "{needle} missing in {text}");
        }
        assert!(!text.contains("environment:"));
    }

    #[test]
    fn the_environment_filter_prefers_axion_log() {
        let s = |v: &str| Some(v.to_owned());
        assert_eq!(env_filter_text(s("debug"), s("trace")), s("debug"));
        assert_eq!(env_filter_text(s("  "), s("trace")), s("trace"));
        assert_eq!(env_filter_text(None, None), None);
        let vars = vec![
            (OsString::from("AXION_GPU"), OsString::from("low")),
            (OsString::from("AXION_DEVICE_KEY_DIR"), OsString::from("/secret")),
            (OsString::from("HOME"), OsString::from("/home/a")),
            (OsString::from("WGPU_BACKEND"), OsString::from("vulkan")),
        ];
        assert_eq!(relevant_env(vars.into_iter()), "AXION_GPU=low WGPU_BACKEND=vulkan");
    }

    #[test]
    fn the_test_failure_switch_matches_its_stage() {
        assert!(fail_matches("gpu", "window").is_ok());
        assert!(fail_matches("gpu", "gpu").is_err());
        assert!(fail_matches("gpu:error", "gpu").is_err());
        let panicked = std::panic::catch_unwind(|| fail_matches("cef:panic", "cef"));
        assert!(panicked.is_err());
    }

    #[test]
    fn the_tail_is_the_last_lines() {
        assert_eq!(last_lines("a\nb\nc\nd", 2), "c\nd");
        assert_eq!(last_lines("a\nb", 5), "a\nb");
        assert_eq!(last_lines("", 3), "");
    }

    /// The one test that uses the global log file: lines, a panic report and the tail.
    #[test]
    fn panics_and_lines_reach_the_global_file() {
        let dir = tempfile::tempdir().expect("dir");
        let _ = LOG_DIR.set(dir.path().to_owned());
        *sink() = Some(LogFile::open(dir.path(), 5, 5).expect("open"));
        write_raw("a line\n");
        // Events through the real formatter: timestamp, level, target and thread, no colours.
        let subscriber = tracing_subscriber::fmt()
            .with_writer(SinkWriter)
            .with_ansi(false)
            .with_timer(LocalTime)
            .with_thread_names(true)
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "axion::test", "an event through tracing");
        });
        write_panic("thread 'x' panicked: boom\nbacktrace here");
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).expect("read");
        let event = text.lines().find(|l| l.contains("an event through tracing")).expect("event line");
        assert!(event.contains(" INFO ") && event.contains("axion::test"), "{event}");
        // 2026-12-16 10:15:30.123 +01:00 ...
        assert!(
            event.as_bytes()[4] == b'-' && event.as_bytes()[13] == b':' && event.contains('.'),
            "{event}"
        );
        assert!(!event.contains('\u{1b}'));
        assert!(text.contains("a line") && text.contains("PANIC thread 'x' panicked: boom"), "{text}");
        // LOG_DIR may have been set by another test of this process: only compare when it is ours.
        if log_dir() == Some(dir.path()) {
            assert!(tail(2).contains("backtrace here"));
            assert!(diagnostics_text(5).contains("last 5 lines"));
        }
        *sink() = None;
    }
}

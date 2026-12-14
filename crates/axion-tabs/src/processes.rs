//! The browser's processes, for the task manager: every process below this one (Chromium's
//! renderers, GPU, network service and utilities) with its memory (PSS) and CPU use, read from
//! `/proc` on a background thread.
//!
//! Chromium forks renderers and the GPU process from zygotes and leaves their command line as
//! `--type=zygote`, so those are told apart by what they are (zygotes have one thread, the GPU
//! process has a Viz compositor thread). Which renderer shows which tab is the engine's marker:
//! a renderer renames its main thread `axt-<browser id>` (see `axion_engine::cef::marker`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[cfg(not(windows))]
use crate::memory::kilobytes;
use crate::memory::parent_of;

/// What a process is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessKind {
    /// Axion itself.
    Browser,
    /// A renderer: it runs pages (or extension and DevTools pages).
    Renderer,
    Gpu,
    /// Chromium's network service.
    Network,
    /// Another utility (audio, storage, video decoding ...).
    Utility,
    /// The zygote that forks renderers.
    Zygote,
    Other,
}

impl ProcessKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProcessKind::Browser => "browser",
            ProcessKind::Renderer => "renderer",
            ProcessKind::Gpu => "gpu",
            ProcessKind::Network => "network",
            ProcessKind::Utility => "utility",
            ProcessKind::Zygote => "zygote",
            ProcessKind::Other => "other",
        }
    }
}

/// One process.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent: u32,
    pub kind: ProcessKind,
    /// The utility's sub type (`audio.mojom.AudioService`), empty otherwise.
    pub detail: String,
    /// The process's main thread name (`/proc/<pid>/comm`), where a renderer marks its tab.
    pub comm: String,
    /// Proportional set size in bytes.
    pub pss: u64,
    /// Share of one CPU core since the previous reading (above 100 with several busy threads).
    pub cpu_percent: f32,
    pub threads: u32,
}

/// What the command line says: the kind (zygote children still read as `Zygote`) and a
/// utility's sub type.
pub fn classify(cmdline: &str, is_root: bool) -> (ProcessKind, String) {
    if is_root {
        return (ProcessKind::Browser, String::new());
    }
    let arg = |name: &str| {
        cmdline
            .split('\0')
            .find_map(|a| a.strip_prefix(name).and_then(|v| v.strip_prefix('=')).map(str::to_owned))
    };
    let sub = arg("--utility-sub-type").unwrap_or_default();
    match arg("--type").as_deref() {
        Some("renderer") => (ProcessKind::Renderer, String::new()),
        Some("gpu-process") => (ProcessKind::Gpu, String::new()),
        Some("zygote") => (ProcessKind::Zygote, String::new()),
        Some("utility") if sub.contains("network.mojom.NetworkService") => {
            (ProcessKind::Network, String::new())
        }
        Some("utility") => (ProcessKind::Utility, sub),
        _ => (ProcessKind::Other, String::new()),
    }
}

/// What a process that was forked from a zygote is: the GPU process (it has a Viz compositor
/// or GPU main thread), a utility when its zygote is the unsandboxed one, else a renderer.
#[cfg_attr(windows, allow(dead_code, reason = "Linux (/proc) only"))]
pub fn classify_forked(thread_names: &[String], zygote_unsandboxed: bool) -> ProcessKind {
    if thread_names.iter().any(|n| n.starts_with("VizCompositorTh") || n.starts_with("CrGpuMain")) {
        ProcessKind::Gpu
    } else if zygote_unsandboxed {
        ProcessKind::Utility
    } else {
        ProcessKind::Renderer
    }
}

/// Counters from `/proc/<pid>/stat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    pub parent: u32,
    /// User plus system time in clock ticks.
    pub ticks: u64,
    pub threads: u32,
}

/// Parses `pid (comm) state ppid ... utime stime ... num_threads`; comm may contain anything,
/// so the fields start after the last `)`.
#[cfg_attr(windows, allow(dead_code, reason = "Linux (/proc) only"))]
pub fn parse_stat(stat: &str) -> Option<Stat> {
    let parent = parent_of(stat)?;
    let rest = &stat[stat.rfind(')')? + 1..];
    // After ")": state(0) ppid(1) ... utime(11) stime(12) ... num_threads(17).
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    let threads = fields.get(17)?.parse().ok()?;
    Some(Stat { parent, ticks, threads })
}

/// Clock ticks per second (`USER_HZ`: 100 on every Linux the browser runs on).
const TICKS_PER_SECOND: f32 = 100.0;

/// CPU use in percent of one core between two readings.
pub fn cpu_percent(previous_ticks: u64, ticks: u64, elapsed: Duration) -> f32 {
    let secs = elapsed.as_secs_f32();
    if secs <= 0.0 {
        return 0.0;
    }
    ticks.saturating_sub(previous_ticks) as f32 / TICKS_PER_SECOND / secs * 100.0
}

/// Reads the process tree below `root` from `/proc` (empty where that does not exist).
#[derive(Default)]
pub struct ProcessSampler {
    last: HashMap<u32, u64>,
    at: Option<Instant>,
}

#[cfg(not(windows))]
struct Raw {
    stat: Stat,
    cmdline: String,
    kind: ProcessKind,
    detail: String,
}

impl ProcessSampler {
    /// Windows: the tree from `crate::win`; memory is the private working set, the kind comes
    /// from the command line (no zygotes on Windows), `comm` stays empty (renderers mark their
    /// tab by thread name only on Linux).
    #[cfg(windows)]
    pub fn sample(&mut self, root: u32) -> Vec<ProcessInfo> {
        let now = Instant::now();
        let elapsed = self.at.map(|t| now.duration_since(t));
        let processes = crate::win::tree(root);
        let mut out: Vec<ProcessInfo> = processes
            .iter()
            .map(|p| {
                let (kind, detail) = classify(&crate::win::command_line(p.pid), p.pid == root);
                // Kept in hundredths of a second, as `/proc`'s ticks.
                let ticks = (p.cpu_seconds * f64::from(TICKS_PER_SECOND)) as u64;
                let cpu = match (elapsed, self.last.get(&p.pid)) {
                    (Some(elapsed), Some(&before)) => cpu_percent(before, ticks, elapsed),
                    _ => 0.0,
                };
                ProcessInfo {
                    pid: p.pid,
                    parent: p.parent,
                    kind,
                    detail,
                    comm: String::new(),
                    pss: p.memory,
                    cpu_percent: cpu,
                    threads: p.threads,
                }
            })
            .collect();
        self.last =
            processes.iter().map(|p| (p.pid, (p.cpu_seconds * f64::from(TICKS_PER_SECOND)) as u64)).collect();
        self.at = Some(now);
        out.sort_by_key(|p| p.pid);
        out
    }

    #[cfg(not(windows))]
    pub fn sample(&mut self, root: u32) -> Vec<ProcessInfo> {
        let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
        let now = Instant::now();
        let elapsed = self.at.map(|t| now.duration_since(t));
        let mut stats: HashMap<u32, Stat> = HashMap::new();
        for entry in dir.flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            if let Some(stat) =
                std::fs::read_to_string(entry.path().join("stat")).ok().and_then(|s| parse_stat(&s))
            {
                stats.insert(pid, stat);
            }
        }
        let mut raws: HashMap<u32, Raw> = HashMap::new();
        for (&pid, &stat) in &stats {
            if !in_tree(&stats, pid, root) {
                continue;
            }
            let cmdline = std::fs::read_to_string(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            let (kind, detail) = classify(&cmdline, pid == root);
            raws.insert(pid, Raw { stat, cmdline, kind, detail });
        }
        let mut out = Vec::new();
        for (&pid, raw) in &raws {
            let mut kind = raw.kind;
            if kind == ProcessKind::Zygote
                && raw.stat.threads > 1
                && let Some(zygote) = raws.get(&raw.stat.parent).filter(|z| z.kind == ProcessKind::Zygote)
            {
                kind = classify_forked(&thread_names(pid), zygote.cmdline.contains("--no-zygote-sandbox"));
            }
            let pss = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))
                .ok()
                .and_then(|t| kilobytes(&t, "Pss:"))
                .map_or(0, |kb| kb * 1024);
            let cpu = match (elapsed, self.last.get(&pid)) {
                (Some(elapsed), Some(&before)) => cpu_percent(before, raw.stat.ticks, elapsed),
                _ => 0.0,
            };
            let comm =
                std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default().trim().to_owned();
            out.push(ProcessInfo {
                pid,
                parent: raw.stat.parent,
                kind,
                detail: raw.detail.clone(),
                comm,
                pss,
                cpu_percent: cpu,
                threads: raw.stat.threads,
            });
        }
        self.last = stats.iter().map(|(&pid, s)| (pid, s.ticks)).collect();
        self.at = Some(now);
        out.sort_by_key(|p| p.pid);
        out
    }
}

#[cfg(not(windows))]
fn thread_names(pid: u32) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(format!("/proc/{pid}/task")) else { return Vec::new() };
    dir.flatten()
        .filter_map(|t| std::fs::read_to_string(t.path().join("comm")).ok())
        .map(|n| n.trim().to_owned())
        .collect()
}

#[cfg_attr(windows, allow(dead_code, reason = "Linux (/proc) only"))]
fn in_tree(stats: &HashMap<u32, Stat>, mut pid: u32, root: u32) -> bool {
    // Bounded in case a racy snapshot has a cycle.
    for _ in 0..64 {
        if pid == root {
            return true;
        }
        match stats.get(&pid) {
            Some(s) if s.parent != 0 && s.parent != pid => pid = s.parent,
            _ => return false,
        }
    }
    false
}

/// Samples the processes in the background while somebody looks (the task manager is open).
pub struct ProcessMonitor {
    shared: Arc<Shared>,
}

struct Shared {
    latest: Mutex<Vec<ProcessInfo>>,
    /// When somebody last asked for a reading ([`ProcessMonitor::request`]).
    wanted: Mutex<Option<Instant>>,
    interval_ms: AtomicU32,
}

fn millis(interval: Duration) -> u32 {
    interval.as_millis().try_into().unwrap_or(u32::MAX)
}

impl ProcessMonitor {
    /// Starts the (idle) thread; it reads nothing until [`Self::request`].
    pub fn start(interval: Duration) -> Self {
        let shared = Arc::new(Shared {
            latest: Mutex::new(Vec::new()),
            wanted: Mutex::new(None),
            interval_ms: AtomicU32::new(millis(interval)),
        });
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new().name("process-monitor".into()).spawn(move || {
            let mut sampler = ProcessSampler::default();
            loop {
                // Stops with the browser.
                if Arc::strong_count(&worker) == 1 {
                    return;
                }
                let interval = worker.interval_ms.load(Ordering::Relaxed);
                // Somebody asked within the last three intervals.
                let active = worker
                    .wanted
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(u64::from(interval) * 3));
                if active {
                    let processes = sampler.sample(std::process::id());
                    *worker.latest.lock().unwrap_or_else(PoisonError::into_inner) = processes;
                } else {
                    // The next reading has nothing to compare CPU use with.
                    sampler = ProcessSampler::default();
                }
                let wait = if active { interval } else { 200 };
                std::thread::sleep(Duration::from_millis(u64::from(wait.max(100))));
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("process monitoring unavailable: {e}");
        }
        Self { shared }
    }

    /// Somebody looks at the processes now: they are read until a few intervals pass without
    /// another request (so nothing is read while no task manager is open).
    pub fn request(&self) {
        *self.shared.wanted.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    pub fn set_interval(&self, interval: Duration) {
        self.shared.interval_ms.store(millis(interval), Ordering::Relaxed);
    }

    /// The last reading (empty before the first).
    pub fn latest(&self) -> Vec<ProcessInfo> {
        self.shared.latest.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Windows: the child whose command line says `--type=gpu-process` (`crate::win`).
#[cfg(windows)]
pub fn gpu_process(root: u32) -> Option<u32> {
    crate::win::tree(root)
        .iter()
        .filter(|p| p.pid != root)
        .find(|p| classify(&crate::win::command_line(p.pid), false).0 == ProcessKind::Gpu)
        .map(|p| p.pid)
}

/// The process id of Chromium's GPU process below `root`, read from `/proc` without the
/// memory counters (`None` where there is none, or no `/proc`).
#[cfg(not(windows))]
pub fn gpu_process(root: u32) -> Option<u32> {
    let dir = std::fs::read_dir("/proc").ok()?;
    let mut stats: HashMap<u32, Stat> = HashMap::new();
    for entry in dir.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        if let Some(stat) =
            std::fs::read_to_string(entry.path().join("stat")).ok().and_then(|s| parse_stat(&s))
        {
            stats.insert(pid, stat);
        }
    }
    let kind_of = |pid: u32| {
        let line = std::fs::read_to_string(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        classify(&line, false).0
    };
    for (&pid, &stat) in &stats {
        if pid == root || !in_tree(&stats, pid, root) {
            continue;
        }
        match kind_of(pid) {
            ProcessKind::Gpu => return Some(pid),
            ProcessKind::Zygote
                if stat.threads > 1
                    && stats.contains_key(&stat.parent)
                    && kind_of(stat.parent) == ProcessKind::Zygote
                    && classify_forked(&thread_names(pid), true) == ProcessKind::Gpu =>
            {
                return Some(pid);
            }
            _ => {}
        }
    }
    None
}

/// Watches that Chromium's GPU process keeps running. Chromium starts a new one itself after a
/// crash (and falls back to software after too many); this notices the change so the browser
/// can repaint every page. Reads `/proc` every `interval` on a background thread.
pub struct GpuWatch {
    restarts: Arc<AtomicU32>,
}

impl GpuWatch {
    /// Starts watching every `interval`; nothing runs for a zero interval.
    pub fn start(interval: Duration) -> Self {
        let restarts = Arc::new(AtomicU32::new(0));
        if interval.is_zero() {
            return Self { restarts };
        }
        let shared = Arc::clone(&restarts);
        let spawned = std::thread::Builder::new().name("gpu-watch".into()).spawn(move || {
            let mut known: Option<u32> = None;
            loop {
                // Stops with the browser.
                if Arc::strong_count(&shared) == 1 {
                    return;
                }
                std::thread::sleep(interval);
                let now = gpu_process(std::process::id());
                if let Some(before) = known
                    && now.is_some_and(|n| n != before)
                {
                    tracing::warn!(before, ?now, "Chromium's GPU process ended and was replaced");
                    shared.fetch_add(1, Ordering::Relaxed);
                }
                // A missing process (between the crash and its replacement) keeps the last id,
                // so the replacement counts once.
                if now.is_some() {
                    known = now;
                }
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("GPU process watching unavailable: {e}");
        }
        Self { restarts }
    }

    /// How many times the GPU process was replaced since the start.
    pub fn restarts(&self) -> u32 {
        self.restarts.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_chromium_processes() {
        let renderer = "/x/axion\0--type=renderer\0--lang=en\0";
        assert_eq!(classify(renderer, false), (ProcessKind::Renderer, String::new()));
        assert_eq!(classify("axion\0--type=gpu-process\0", false).0, ProcessKind::Gpu);
        assert_eq!(classify("axion\0--type=zygote\0", false).0, ProcessKind::Zygote);
        assert_eq!(
            classify("axion\0--type=utility\0--utility-sub-type=network.mojom.NetworkService\0", false).0,
            ProcessKind::Network
        );
        assert_eq!(
            classify("axion\0--type=utility\0--utility-sub-type=audio.mojom.AudioService\0", false),
            (ProcessKind::Utility, "audio.mojom.AudioService".into())
        );
        assert_eq!(classify("axion\0", true).0, ProcessKind::Browser);
        assert_eq!(classify("sh\0-c\0x\0", false).0, ProcessKind::Other);
    }

    #[test]
    fn zygote_children_are_told_apart_by_their_threads() {
        let names = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(classify_forked(&names(&["axion", "VizCompositorTh"]), true), ProcessKind::Gpu);
        assert_eq!(classify_forked(&names(&["axion", "ThreadPoolForeg"]), true), ProcessKind::Utility);
        assert_eq!(classify_forked(&names(&["axion", "Compositor"]), false), ProcessKind::Renderer);
        assert_eq!(classify_forked(&[], false), ProcessKind::Renderer);
    }

    #[test]
    fn parses_stat_lines() {
        // pid (comm) state ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt utime stime
        // cutime cstime prio nice threads ...
        let line = "42 (Web (Content)) S 7 42 42 0 -1 4194560 100 0 0 0 150 50 0 0 20 0 9 0 12345 1 2";
        let stat = parse_stat(line).expect("parses");
        assert_eq!(stat, Stat { parent: 7, ticks: 200, threads: 9 });
        assert_eq!(parse_stat("garbage"), None);
    }

    #[test]
    fn cpu_is_the_tick_rate_over_the_interval() {
        // 100 ticks in one second is one full core.
        assert!((cpu_percent(0, 100, Duration::from_secs(1)) - 100.0).abs() < 0.01);
        assert!((cpu_percent(100, 150, Duration::from_secs(2)) - 25.0).abs() < 0.01);
        assert_eq!(cpu_percent(10, 5, Duration::from_secs(1)), 0.0);
        assert_eq!(cpu_percent(0, 5, Duration::ZERO), 0.0);
    }

    #[test]
    fn samples_this_process() {
        if cfg!(target_os = "linux") {
            let mut sampler = ProcessSampler::default();
            let processes = sampler.sample(std::process::id());
            let me = processes.iter().find(|p| p.pid == std::process::id()).expect("self");
            assert_eq!(me.kind, ProcessKind::Browser);
            assert!(me.pss > 0 && me.threads >= 1);
            assert!(!me.comm.is_empty());
        }
    }

    #[test]
    fn trees_stop_at_the_root() {
        let stat = |parent| Stat { parent, ticks: 0, threads: 1 };
        let stats: HashMap<u32, Stat> = [(1, stat(0)), (10, stat(1)), (11, stat(10)), (20, stat(1))].into();
        assert!(in_tree(&stats, 11, 10));
        assert!(in_tree(&stats, 10, 10));
        assert!(!in_tree(&stats, 20, 10));
        assert!(!in_tree(&stats, 1, 10));
    }
}

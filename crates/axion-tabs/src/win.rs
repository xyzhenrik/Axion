//! Windows' view of the browser's processes (there is no `/proc`): the process tree from a
//! Toolhelp snapshot, CPU time from `GetProcessTimes`, memory from `GetProcessMemoryInfo`.
//!
//! Windows has no PSS. The closest figure is the private working set (what Task Manager shows
//! as a process's memory): the pages in RAM that belong to that process alone. Shared pages
//! (Chromium's DLLs, mapped fonts) are left out, so the sum over the tree is a little below what
//! PSS would say on Linux; where Windows does not report it (before Windows 10 1809) the whole
//! working set is used instead.

use std::collections::HashMap;

use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE, UNICODE_STRING};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// One process of the tree.
#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub threads: u32,
    /// User plus kernel time so far, seconds.
    pub cpu_seconds: f64,
    /// Private working set in bytes (the whole working set where that is not reported).
    pub memory: u64,
}

/// Every process: pid -> (parent, threads).
fn all_processes() -> HashMap<u32, (u32, u32)> {
    let mut out = HashMap::new();
    // SAFETY: a process snapshot; the handle is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return out;
    }
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `entry` is a properly sized PROCESSENTRY32W for the snapshot to fill.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        out.insert(entry.th32ProcessID, (entry.th32ParentProcessID, entry.cntThreads));
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: the snapshot handle from above, closed once.
    unsafe { CloseHandle(snapshot) };
    out
}

fn in_tree(all: &HashMap<u32, (u32, u32)>, mut pid: u32, root: u32) -> bool {
    // Bounded: pids are reused on Windows, so a stale parent link may even form a cycle.
    for _ in 0..64 {
        if pid == root {
            return true;
        }
        match all.get(&pid) {
            Some(&(parent, _)) if parent != 0 && parent != pid => pid = parent,
            _ => return false,
        }
    }
    false
}

fn seconds(t: FILETIME) -> f64 {
    ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) as f64 / 10_000_000.0
}

/// A process handle that may read times, memory and the command line; closed on drop.
struct Handle(HANDLE);

impl Handle {
    fn open(pid: u32) -> Option<Self> {
        // SAFETY: opening a process for limited queries; the handle is closed in Drop.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!h.is_null()).then_some(Self(h))
    }

    fn cpu_seconds(&self) -> Option<f64> {
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: a valid process handle and four FILETIME out parameters.
        let ok = unsafe { GetProcessTimes(self.0, &mut created, &mut exited, &mut kernel, &mut user) } != 0;
        ok.then(|| seconds(kernel) + seconds(user))
    }

    fn memory(&self) -> Option<u64> {
        let mut ex2 = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            ..Default::default()
        };
        // SAFETY: a valid handle; the struct's `cb` says how much Windows may fill in (the EX2
        // layout starts with PROCESS_MEMORY_COUNTERS, as the API expects).
        let ok =
            unsafe { GetProcessMemoryInfo(self.0, (&raw mut ex2).cast::<PROCESS_MEMORY_COUNTERS>(), ex2.cb) }
                != 0;
        if ok && ex2.PrivateWorkingSetSize > 0 {
            return Some(ex2.PrivateWorkingSetSize as u64);
        }
        let mut basic =
            PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        // SAFETY: as above, the basic layout.
        let ok = unsafe { GetProcessMemoryInfo(self.0, &mut basic, basic.cb) } != 0;
        ok.then_some(basic.WorkingSetSize as u64)
    }

    /// The command line (`--type=renderer ...`), empty where Windows doesn't tell.
    fn command_line(&self) -> String {
        let mut buffer = vec![0u64; 4096];
        let mut needed = 0u32;
        // SAFETY: the buffer is 8-byte aligned and its size is passed; Windows writes a
        // UNICODE_STRING header followed by the characters it points to, all inside it.
        let status = unsafe {
            NtQueryInformationProcess(
                self.0,
                ProcessCommandLineInformation,
                buffer.as_mut_ptr().cast(),
                (buffer.len() * 8) as u32,
                &mut needed,
            )
        };
        if status < 0 {
            return String::new();
        }
        // SAFETY: on success the buffer starts with the UNICODE_STRING.
        let text = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
        if text.Buffer.is_null() || text.Length == 0 {
            return String::new();
        }
        // SAFETY: `Buffer` points into `buffer` and holds `Length` bytes of UTF-16.
        let chars = unsafe { std::slice::from_raw_parts(text.Buffer, usize::from(text.Length) / 2) };
        String::from_utf16_lossy(chars)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle from OpenProcess, closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// `root` and every process below it.
pub fn tree(root: u32) -> Vec<Process> {
    let all = all_processes();
    all.iter()
        .filter(|&(&pid, _)| in_tree(&all, pid, root))
        .filter_map(|(&pid, &(parent, threads))| {
            let handle = Handle::open(pid)?;
            Some(Process {
                pid,
                parent: if pid == root { 0 } else { parent },
                threads,
                cpu_seconds: handle.cpu_seconds().unwrap_or(0.0),
                memory: handle.memory().unwrap_or(0),
            })
        })
        .collect()
}

/// A process's command line, Chromium's arguments separated by NUL as `/proc/<pid>/cmdline`
/// has them (quotes are dropped; Chromium's switches carry none).
pub fn command_line(pid: u32) -> String {
    let Some(handle) = Handle::open(pid) else { return String::new() };
    handle.command_line().split_whitespace().map(|a| a.trim_matches('"')).collect::<Vec<_>>().join("\0")
}

/// CPU seconds of `root` itself and of everything below it.
pub fn cpu_seconds(root: u32) -> Option<(f64, f64)> {
    let processes = tree(root);
    let main = processes.iter().find(|p| p.pid == root)?.cpu_seconds;
    let children = processes.iter().filter(|p| p.pid != root).map(|p| p.cpu_seconds).sum();
    Some((main, children))
}

/// The memory of one process (see the module docs), bytes.
pub fn process_memory(pid: u32) -> Option<u64> {
    Handle::open(pid)?.memory()
}

/// Total physical memory in bytes.
pub fn system_memory() -> Option<u64> {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a properly sized MEMORYSTATUSEX with `dwLength` set.
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullTotalPhys)
}

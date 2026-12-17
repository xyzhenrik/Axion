//! An Axion that hangs and keeps the profile: found, and ended once the user agrees.
//!
//! Two ways a launch meets one:
//! - the instance socket answers that the running Axion's main thread does not come round, or
//!   nothing answers at all (`instance::Claim::Unresponsive`);
//! - Chromium refuses to start because another process holds the profile
//!   (`EngineError::ProfileInUse`): an Axion that is stuck in its shutdown, or one whose
//!   instance socket is gone.
//!
//! Before this, the only way out was the task manager (which may not manage either). Nothing is
//! ended without a yes in a dialog, and only a process that runs Axion's own program.

use std::path::Path;
use std::time::Duration;

/// How long an ended process is waited for before the start goes on.
const EXIT_WAIT: Duration = Duration::from_secs(5);

/// Why a process is in the way.
#[derive(Clone, Copy, Debug)]
pub enum Why {
    /// The running Axion does not respond on its instance socket.
    NotResponding,
    /// Chromium found the profile held by another process.
    HoldsProfile,
}

/// What became of the process in the way.
#[derive(Debug)]
pub enum Outcome {
    /// It is gone: the start can go on.
    Ended,
    /// The user said no (or no dialog could ask): this launch ends quietly.
    Declined,
    /// It could not be ended (or not found): the message says what to do instead.
    Failed(String),
}

/// Asks the user whether to end `pid`, the Axion in the way, and ends it (with its helper
/// processes) on a yes.
pub fn end(pid: Option<u32>, why: Why) -> Outcome {
    let Some(pid) = pid.filter(|&p| p != std::process::id() && p > 4) else {
        return Outcome::Failed(manual_help(None, why));
    };
    if !platform::alive(pid) {
        // Gone in the meantime.
        return Outcome::Ended;
    }
    let image = platform::image_path(pid);
    if !is_axion(image.as_deref()) {
        tracing::warn!(pid, image = ?image, "the process in the way is not Axion's program: not offered for ending");
        return Outcome::Failed(manual_help(Some(pid), why));
    }
    if !crate::logging::ask(&question(pid, why)) {
        tracing::info!(pid, "the user kept the unresponsive Axion");
        return Outcome::Declined;
    }
    tracing::warn!(pid, ?why, "ending the unresponsive Axion");
    match platform::terminate_tree(pid, EXIT_WAIT) {
        Ok(()) => {
            tracing::info!(pid, "the unresponsive Axion ended");
            Outcome::Ended
        }
        Err(e) => {
            tracing::error!(pid, "ending the unresponsive Axion failed: {e}");
            Outcome::Failed(format!("Axion could not end process {pid}: {e}.\n\n{}", manual_steps()))
        }
    }
}

/// The processes that hold `profile` for Chromium (other than this one).
pub fn profile_holders(profile: &Path) -> Vec<u32> {
    platform::profile_holders(profile).into_iter().filter(|&p| p != std::process::id()).collect()
}

/// Whether `image` is Axion's program: the same file name as this process's (an older install in
/// another folder counts too).
fn is_axion(image: Option<&Path>) -> bool {
    let ours = std::env::current_exe().ok();
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    match (image.and_then(name), ours.as_deref().and_then(name)) {
        (Some(theirs), Some(ours)) => theirs == ours,
        _ => false,
    }
}

fn question(pid: u32, why: Why) -> String {
    let what = match why {
        Why::NotResponding => format!("Axion is already running (process {pid}) but does not respond."),
        Why::HoldsProfile => {
            format!(
                "Axion cannot start: an earlier Axion process ({pid}) still holds the profile and does not respond."
            )
        }
    };
    format!(
        "{what}\n\nEnd that process and start Axion?\n\nTabs are restored from the last saved session; \
         anything that process had not saved yet is lost."
    )
}

fn manual_help(pid: Option<u32>, why: Why) -> String {
    let what = match (why, pid) {
        (Why::NotResponding, Some(pid)) => {
            format!("Axion is already running (process {pid}) but does not respond.")
        }
        (Why::NotResponding, None) => "Axion is already running but does not respond.".to_owned(),
        (Why::HoldsProfile, Some(pid)) => format!("Another process ({pid}) holds Axion's profile."),
        (Why::HoldsProfile, None) => {
            "Another Axion process holds the profile and does not respond.".to_owned()
        }
    };
    format!("{what}\n\n{}", manual_steps())
}

fn manual_steps() -> &'static str {
    if cfg!(windows) {
        "End it in Task Manager (Details tab: right-click axion.exe, End process tree), or run \
         \"taskkill /F /T /IM axion.exe\" in a terminal, then start Axion again. If that does not \
         help, restart Windows."
    } else {
        "End the other Axion process (for example \"pkill -KILL axion\"), then start Axion again."
    }
}

#[cfg(windows)]
mod platform {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::RestartManager::{
        CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources, RmStartSession,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    };

    pub fn alive(pid: u32) -> bool {
        crate::instance::pid_alive(pid)
    }

    /// The full path of `pid`'s program.
    pub fn image_path(pid: u32) -> Option<PathBuf> {
        // SAFETY: plain handle calls; the handle is checked for null and closed once; the buffer
        // and its length describe the same writable memory.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut buf = vec![0u16; 32_768];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(handle);
            ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
        }
    }

    /// `(pid, parent pid, exe file name)` of every process.
    fn processes() -> Vec<(u32, u32, String)> {
        let mut out = Vec::new();
        // SAFETY: the snapshot handle is checked and closed once; the entry's `dwSize` is set
        // as the API requires and the struct outlives the calls.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
                return out;
            }
            let mut entry =
                PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snapshot, &mut entry) != 0;
            while more {
                let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase();
                out.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
                more = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
        }
        out
    }

    /// `root` and the processes it started (Chromium's helpers), with the same program name.
    pub(super) fn tree(root: u32, all: &[(u32, u32, String)]) -> Vec<u32> {
        let Some(name) = all.iter().find(|(pid, _, _)| *pid == root).map(|(_, _, n)| n.clone()) else {
            return vec![root];
        };
        let mut found = vec![root];
        let mut index = 0;
        while index < found.len() {
            let parent = found[index];
            for (pid, ppid, n) in all {
                if *ppid == parent && *n == name && !found.contains(pid) && *pid != std::process::id() {
                    found.push(*pid);
                }
            }
            index += 1;
        }
        found
    }

    fn terminate(pid: u32) -> std::io::Result<HANDLE> {
        // SAFETY: plain handle calls; the handle is checked for null; the caller closes it.
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
            if handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            if TerminateProcess(handle, 1) == 0 {
                let e = std::io::Error::last_os_error();
                CloseHandle(handle);
                return Err(e);
            }
            Ok(handle)
        }
    }

    /// Ends `root` and its helpers, and waits up to `wait` for `root` to be gone.
    pub fn terminate_tree(root: u32, wait: Duration) -> std::io::Result<()> {
        let all = processes();
        let pids = tree(root, &all);
        let handle = terminate(root)?;
        for &pid in pids.iter().skip(1) {
            match terminate(pid) {
                // SAFETY: a valid handle from `terminate`, closed once.
                Ok(h) => unsafe {
                    CloseHandle(h);
                },
                Err(e) => tracing::warn!(pid, "ending a helper of the unresponsive Axion failed: {e}"),
            }
        }
        // SAFETY: a valid handle from `terminate` (with SYNCHRONIZE), closed once.
        let waited = unsafe {
            let waited = WaitForSingleObject(handle, u32::try_from(wait.as_millis()).unwrap_or(u32::MAX));
            CloseHandle(handle);
            waited
        };
        if waited == WAIT_OBJECT_0 {
            Ok(())
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the process did not end in time"))
        }
    }

    /// The processes that have Chromium's profile lock (`<profile>\lockfile`) open, found with
    /// the Restart Manager (the API that says which process holds a file).
    pub fn profile_holders(profile: &Path) -> Vec<u32> {
        let lock = profile.join("lockfile");
        if !lock.exists() {
            return Vec::new();
        }
        let wide: Vec<u16> =
            lock.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let mut out = Vec::new();
        // SAFETY: the session key buffer has the documented size (CCH_RM_SESSION_KEY + 1); the
        // file name is NUL-terminated and outlives the calls; `infos` has room for `count`
        // entries; the session is ended once.
        unsafe {
            let mut session = 0u32;
            let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
            if RmStartSession(&mut session, 0, key.as_mut_ptr()) != ERROR_SUCCESS {
                return out;
            }
            let files = [wide.as_ptr()];
            if RmRegisterResources(session, 1, files.as_ptr(), 0, std::ptr::null(), 0, std::ptr::null())
                == ERROR_SUCCESS
            {
                let mut needed = 0u32;
                let mut count = 0u32;
                let mut reasons = 0u32;
                let first = RmGetList(session, &mut needed, &mut count, std::ptr::null_mut(), &mut reasons);
                if first == ERROR_MORE_DATA && needed > 0 {
                    let mut infos = vec![RM_PROCESS_INFO::default(); needed as usize];
                    count = needed;
                    if RmGetList(session, &mut needed, &mut count, infos.as_mut_ptr(), &mut reasons)
                        == ERROR_SUCCESS
                    {
                        out.extend(infos[..count as usize].iter().map(|i| i.Process.dwProcessId));
                    }
                }
            }
            RmEndSession(session);
        }
        out
    }
}

#[cfg(unix)]
mod platform {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    pub fn alive(pid: u32) -> bool {
        crate::instance::pid_alive(pid)
    }

    pub fn image_path(pid: u32) -> Option<PathBuf> {
        if cfg!(target_os = "linux") {
            std::fs::read_link(format!("/proc/{pid}/exe")).ok()
        } else {
            // No /proc: Chromium's SingletonLock (the only source of a pid here) is trusted.
            std::env::current_exe().ok()
        }
    }

    pub fn terminate_tree(root: u32, wait: Duration) -> std::io::Result<()> {
        let pid = i32::try_from(root)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad process id"))?;
        // Chromium's helpers end by themselves once the browser process is gone.
        rustix::process::kill_process(pid, rustix::process::Signal::KILL)?;
        let started = Instant::now();
        while started.elapsed() < wait {
            if !alive(root) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the process did not end in time"))
    }

    pub fn profile_holders(profile: &Path) -> Vec<u32> {
        crate::instance::profile_holder(profile).into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_axions_own_program_counts() {
        let ours = std::env::current_exe().expect("exe");
        assert!(is_axion(Some(&ours)));
        let elsewhere = Path::new("/somewhere/else").join(ours.file_name().expect("name"));
        assert!(is_axion(Some(&elsewhere)), "an install in another folder is still Axion");
        assert!(!is_axion(Some(Path::new("/usr/bin/explorer"))));
        assert!(!is_axion(None));
    }

    #[test]
    fn this_process_and_unknown_ones_are_never_ended() {
        assert!(matches!(end(None, Why::NotResponding), Outcome::Failed(_)));
        assert!(matches!(end(Some(std::process::id()), Why::NotResponding), Outcome::Failed(_)));
        assert!(matches!(end(Some(0), Why::HoldsProfile), Outcome::Failed(_)));
    }

    #[test]
    fn a_process_that_is_gone_counts_as_ended() {
        assert!(matches!(end(Some(u32::MAX - 1), Why::NotResponding), Outcome::Ended));
    }

    #[test]
    fn the_messages_name_the_process() {
        assert!(question(42, Why::NotResponding).contains("42"));
        assert!(question(42, Why::HoldsProfile).contains("42"));
        assert!(manual_help(Some(7), Why::HoldsProfile).contains('7'));
    }
}

//! What the log header says about the machine: the OS and its version, the CPU, the memory,
//! and how Axion is installed. Read once per start.

use std::path::Path;

use super::Os;

pub struct System {
    pub os: String,
    pub cpu: String,
    pub memory: String,
}

pub fn collect() -> System {
    let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
    let cpu = match cpu_model() {
        Some(model) => format!("{model}, {threads} threads"),
        None => format!("unknown, {threads} threads"),
    };
    let memory = ram_bytes().map_or_else(|| "unknown".to_owned(), |b| format!("{} MiB", b / (1024 * 1024)));
    System { os: os_description(), cpu, memory }
}

// ---- pure parsers ----------------------------------------------------------------------------

/// `PRETTY_NAME` of `/etc/os-release`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_os_release(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let value = l.strip_prefix("PRETTY_NAME=")?;
        Some(value.trim().trim_matches('"').to_owned())
    })
}

/// The first `model name` of `/proc/cpuinfo`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_cpuinfo(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (key, value) = l.split_once(':')?;
        (key.trim() == "model name").then(|| value.trim().to_owned())
    })
}

/// `MemTotal` of `/proc/meminfo`, in bytes.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib * 1024)
}

/// The brand string of the CPU from `cpuid` leaves 0x80000002..4 (x86 only).
pub fn brand_from_registers(regs: &[[u32; 4]; 3]) -> String {
    let mut bytes = Vec::with_capacity(48);
    for r in regs {
        for word in r {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
    }
    String::from_utf8_lossy(&bytes).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_owned()
}

// ---- installation kind -----------------------------------------------------------------------

/// The environment that tells how Axion was installed.
#[derive(Default)]
pub struct InstallEnv {
    pub appimage: bool,
    pub flatpak: bool,
    pub snap: bool,
}

impl InstallEnv {
    pub fn current() -> Self {
        Self {
            appimage: std::env::var_os("APPIMAGE").is_some(),
            flatpak: std::env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").exists(),
            snap: std::env::var_os("SNAP").is_some(),
        }
    }
}

/// How this copy of Axion is installed (from where it runs).
pub fn installation_kind(os: Os, exe: &Path, env: &InstallEnv) -> &'static str {
    let path = exe.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    match os {
        Os::Windows if path.contains("/program files") => "installed for all users (Program Files)",
        Os::Windows if path.contains("/appdata/local/programs/") => "installed for this user",
        Os::Windows => "unpacked folder (portable)",
        Os::Mac if path.contains(".app/contents/") => "app bundle",
        Os::Mac => "unpacked binary",
        Os::Linux if env.appimage => "AppImage",
        Os::Linux if env.flatpak => "Flatpak",
        Os::Linux if env.snap => "Snap",
        Os::Linux if path.starts_with("/usr/") || path.starts_with("/opt/") => "system package or /opt",
        Os::Linux => "unpacked folder or build",
    }
}

// ---- per platform ----------------------------------------------------------------------------

#[cfg(target_os = "linux")]
fn os_description() -> String {
    let name = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| parse_os_release(&t))
        .unwrap_or_else(|| "Linux".to_owned());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let session = if std::env::var_os("WAYLAND_DISPLAY").is_some() { "Wayland" } else { "X11 or none" };
    format!("{name}, kernel {}, session {session}", kernel.trim())
}

#[cfg(target_os = "linux")]
fn ram_bytes() -> Option<u64> {
    parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(target_os = "linux")]
fn cpu_model() -> Option<String> {
    std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|t| parse_cpuinfo(&t)).or_else(cpuid_brand)
}

#[cfg(target_os = "macos")]
fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[cfg(target_os = "macos")]
fn os_description() -> String {
    let version = command_output("sw_vers", &["-productVersion"]).unwrap_or_default();
    let build = command_output("sw_vers", &["-buildVersion"]).unwrap_or_default();
    format!("macOS {version} ({build})")
}

#[cfg(target_os = "macos")]
fn ram_bytes() -> Option<u64> {
    command_output("sysctl", &["-n", "hw.memsize"])?.parse().ok()
}

#[cfg(target_os = "macos")]
fn cpu_model() -> Option<String> {
    command_output("sysctl", &["-n", "machdep.cpu.brand_string"]).or_else(cpuid_brand)
}

#[cfg(windows)]
fn os_description() -> String {
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    // SAFETY: an all-zero OSVERSIONINFOW is a valid value (plain integers and an array).
    let mut info: OSVERSIONINFOW = unsafe { std::mem::zeroed() };
    info.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
    // SAFETY: `info` is a valid, correctly sized OSVERSIONINFOW; ntdll is always loaded. (The
    // call is the one that is not lied to by compatibility manifests, unlike GetVersionEx.)
    let status = unsafe { RtlGetVersion(&mut info) };
    if status != 0 {
        return "Windows (version unknown)".to_owned();
    }
    let name =
        if info.dwMajorVersion == 10 && info.dwBuildNumber >= 22000 { "Windows 11" } else { "Windows" };
    format!("{name} {}.{}.{}", info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
}

#[cfg(windows)]
fn ram_bytes() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: an all-zero MEMORYSTATUSEX is valid; `dwLength` is set as the call requires and
    // the pointer is to a live local.
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut status) != 0).then_some(status.ullTotalPhys)
    }
}

#[cfg(windows)]
fn cpu_model() -> Option<String> {
    cpuid_brand()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn os_description() -> String {
    std::env::consts::OS.to_owned()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn ram_bytes() -> Option<u64> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn cpu_model() -> Option<String> {
    cpuid_brand()
}

#[cfg(target_arch = "x86_64")]
fn cpuid_brand() -> Option<String> {
    use std::arch::x86_64::__cpuid;
    // `cpuid` exists on every x86_64 CPU; leaf 0x8000_0000 reports the highest extended leaf,
    // and the brand leaves are read only when it covers them.
    let highest = __cpuid(0x8000_0000).eax;
    let read = |leaf| {
        let r = __cpuid(leaf);
        [r.eax, r.ebx, r.ecx, r.edx]
    };
    let regs = [read(0x8000_0002), read(0x8000_0003), read(0x8000_0004)];
    (highest >= 0x8000_0004).then(|| brand_from_registers(&regs)).filter(|b| !b.is_empty())
}

#[cfg(not(target_arch = "x86_64"))]
fn cpuid_brand() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_files_are_parsed() {
        assert_eq!(
            parse_os_release("NAME=Arch\nPRETTY_NAME=\"CachyOS Linux\"\n"),
            Some("CachyOS Linux".into())
        );
        assert_eq!(parse_os_release("NAME=x"), None);
        assert_eq!(
            parse_cpuinfo("processor\t: 0\nmodel name\t: AMD Ryzen 7 6800U\n"),
            Some("AMD Ryzen 7 6800U".into())
        );
        assert_eq!(parse_meminfo("MemTotal:       16384000 kB\nMemFree: 1 kB\n"), Some(16_384_000 * 1024));
    }

    #[test]
    fn the_cpu_brand_string_is_trimmed() {
        let word = |s: &[u8; 4]| u32::from_le_bytes(*s);
        let regs = [[word(b"Test"), word(b" CPU"), word(b" 9  "), word(b"    ")], [0; 4], [0; 4]];
        assert_eq!(brand_from_registers(&regs), "Test CPU 9");
    }

    #[test]
    fn the_installation_kind_comes_from_the_place() {
        let none = InstallEnv::default();
        let kind = |os, path: &str, env: &InstallEnv| installation_kind(os, Path::new(path), env);
        assert_eq!(
            kind(Os::Windows, r"C:\Program Files\Axion\axion.exe", &none),
            "installed for all users (Program Files)"
        );
        assert_eq!(
            kind(Os::Windows, r"C:\Users\a\AppData\Local\Programs\Axion\axion.exe", &none),
            "installed for this user"
        );
        assert_eq!(kind(Os::Windows, r"D:\tools\axion\axion.exe", &none), "unpacked folder (portable)");
        assert_eq!(kind(Os::Mac, "/Applications/Axion.app/Contents/MacOS/axion", &none), "app bundle");
        assert_eq!(kind(Os::Linux, "/usr/bin/axion", &none), "system package or /opt");
        assert_eq!(
            kind(Os::Linux, "/tmp/.mount_x/axion", &InstallEnv { appimage: true, ..Default::default() }),
            "AppImage"
        );
        assert_eq!(kind(Os::Linux, "/home/a/axion/axion", &none), "unpacked folder or build");
    }

    #[test]
    fn this_machine_can_be_described() {
        let system = collect();
        assert!(!system.os.is_empty() && system.cpu.contains("threads"));
    }
}

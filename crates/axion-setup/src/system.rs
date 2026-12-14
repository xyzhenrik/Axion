//! The Windows calls: the registry below `HKEY_CURRENT_USER`, the Start-menu shortcut, the
//! shell's notification that associations changed, opening Windows Settings, message boxes.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
};
use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_SETFOREGROUND, MESSAGEBOX_STYLE, MessageBoxW, SW_SHOWNORMAL,
};

use crate::SetupError;
use crate::entries::{self, Data, Removal, Value};

/// A NUL-terminated UTF-16 string for the API.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn win32(what: &'static str, code: u32) -> Result<(), SetupError> {
    if code == ERROR_SUCCESS { Ok(()) } else { Err(SetupError::Win32 { what, code }) }
}

/// Writes `values` below `HKEY_CURRENT_USER` (keys are created as needed).
pub fn write_values(values: &[Value]) -> Result<(), SetupError> {
    for v in values {
        let key = wide(&v.key);
        let mut handle: HKEY = std::ptr::null_mut();
        // SAFETY: `key` is NUL-terminated; `handle` receives the opened key, closed below.
        let code = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                std::ptr::null(),
                &mut handle,
                std::ptr::null_mut(),
            )
        };
        win32("RegCreateKeyExW", code)?;
        let name = v.name.map(wide);
        let name_ptr = name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr());
        let (kind, bytes): (_, Vec<u8>) = match &v.data {
            Data::Str(s) => (REG_SZ, wide(s).iter().flat_map(|c| c.to_le_bytes()).collect()),
            Data::Dword(n) => (REG_DWORD, n.to_le_bytes().to_vec()),
        };
        // SAFETY: `handle` is the key opened above; `name_ptr` is NUL-terminated or null (the
        // default value); `bytes` holds `bytes.len()` bytes of the given type (REG_SZ with its
        // terminating NUL).
        let code = unsafe { RegSetValueExW(handle, name_ptr, 0, kind, bytes.as_ptr(), bytes.len() as u32) };
        // SAFETY: closes the key opened above.
        unsafe { RegCloseKey(handle) };
        win32("RegSetValueExW", code)?;
    }
    Ok(())
}

/// Removes keys and values (missing ones are fine).
pub fn remove(removal: &Removal) {
    for tree in &removal.trees {
        let key = wide(tree);
        // SAFETY: `key` is NUL-terminated; deletes that subtree of HKCU only.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
    }
    for (key, name) in &removal.values {
        let (key, name) = (wide(key), wide(name));
        // SAFETY: both NUL-terminated; deletes one value of that HKCU key.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
    }
}

/// A string value below `HKEY_CURRENT_USER` (`name` `None`: the default value).
pub fn read_string(key: &str, name: Option<&str>) -> Option<String> {
    let key = wide(key);
    let name = name.map(wide);
    let name_ptr = name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr());
    let mut len = 0u32;
    // SAFETY: asks for the size only (null buffer).
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name_ptr,
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut len,
        )
    };
    if code != ERROR_SUCCESS || len == 0 {
        return None;
    }
    let mut buf = vec![0u16; (len as usize).div_ceil(2)];
    // SAFETY: `buf` has room for `len` bytes, which `len` says.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name_ptr,
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if code != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// Whether Axion's capabilities are registered (by the installer or by an earlier
/// "make default").
pub fn is_registered() -> bool {
    read_string(entries::REGISTERED_APPLICATIONS_KEY, Some(entries::APP_NAME)).is_some()
        && read_string(&format!(r"Software\Classes\{}\shell\open\command", entries::URL_PROGID), None)
            .is_some()
}

/// The ProgId the user chose for `https` links (`None`: none chosen, Windows' default).
pub fn https_handler() -> Option<String> {
    read_string(&entries::user_choice_key("https"), Some("ProgId"))
}

/// Registers `exe` as a browser (the handler entries, no uninstall entry): what the app does
/// when it runs without an installer and is asked to become the default. The icon is
/// `axion.ico` next to the exe if there is one, else the exe's own.
pub fn register_handlers(exe: &Path) -> Result<(), SetupError> {
    let ico = exe.with_file_name("axion.ico");
    let exe_s = entries::windows_path(exe);
    let icon = if ico.is_file() { entries::windows_path(&ico) } else { format!("{exe_s},0") };
    write_values(&entries::registration(&exe_s, &icon))?;
    notify_associations_changed();
    Ok(())
}

/// Tells the shell that file and URL associations changed.
pub fn notify_associations_changed() {
    // SAFETY: no items are passed (null), as SHCNE_ASSOCCHANGED requires.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}

/// Opens `target` (a file, folder or URI such as `ms-settings:`) the way the shell does.
pub fn shell_open(target: &str) -> Result<(), SetupError> {
    let (verb, target) = (wide("open"), wide(target));
    // SAFETY: both strings NUL-terminated; no parameters or directory (null).
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute's HINSTANCE: greater than 32 on success, else an error code.
    let code = result as usize;
    if code > 32 { Ok(()) } else { Err(SetupError::Win32 { what: "ShellExecuteW", code: code as u32 }) }
}

/// Opens Windows Settings at Axion's Default apps page.
pub fn open_default_apps() -> Result<(), SetupError> {
    shell_open(&entries::default_apps_uri())
}

/// A message box in front of other windows (the uninstaller's copy in %TEMP% has none of its
/// own to come from); returns the button pressed (`IDOK`, `IDCANCEL`...).
pub fn message_box(text: &str, caption: &str, style: MESSAGEBOX_STYLE) -> i32 {
    let (text, caption) = (wide(text), wide(caption));
    // SAFETY: both strings NUL-terminated; no owner window.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), style | MB_SETFOREGROUND) }
}

/// Writes a shortcut (`.lnk`) to `target`.
pub fn create_shortcut(lnk: &Path, target: &Path, icon: &Path, description: &str) -> Result<(), SetupError> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface as _};
    let fail = |e: windows::core::Error| SetupError::Win32 { what: "IShellLinkW", code: e.code().0 as u32 };
    // SAFETY: COM is used on this thread only, between CoInitializeEx and CoUninitialize; the
    // interface calls get valid HSTRINGs (converted to PCWSTR by the bindings).
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(fail)?;
            link.SetPath(&HSTRING::from(target.as_os_str())).map_err(fail)?;
            if let Some(dir) = target.parent() {
                link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str())).map_err(fail)?;
            }
            link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0).map_err(fail)?;
            link.SetDescription(&HSTRING::from(description)).map_err(fail)?;
            let file: IPersistFile = link.cast().map_err(fail)?;
            file.Save(&HSTRING::from(lnk.as_os_str()), true).map_err(fail)
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

/// The account names `icacls` grants read and execute on the program folder: all
/// AppContainers (`S-1-15-2-1`) and all restricted, "less privileged" AppContainers
/// (`S-1-15-2-2`). Chromium runs some sandboxed processes (the network service among them) in
/// such containers; they load `libcef.dll` and read the resources from the program folder, which
/// a folder in the user's profile does not let them do. CEF's own build sets the same ACL
/// (`SET_LPAC_ACLS`); Chrome's installer sets both.
pub const APP_CONTAINER_GRANTS: [&str; 2] = ["*S-1-15-2-1:(OI)(CI)(RX)", "*S-1-15-2-2:(OI)(CI)(RX)"];

/// Lets Chromium's AppContainer-sandboxed processes read `dir` (see [`APP_CONTAINER_GRANTS`]),
/// with `icacls`, which also hands the inheritable entries down to what is already in it.
pub fn grant_app_containers(dir: &Path) -> Result<(), SetupError> {
    use std::os::windows::process::CommandExt as _;
    /// `CREATE_NO_WINDOW`: no console window flashes up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = std::process::Command::new("icacls.exe");
    command.arg(dir).arg("/grant").args(APP_CONTAINER_GRANTS).arg("/Q").creation_flags(CREATE_NO_WINDOW);
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(SetupError::Win32 { what: "icacls", code: status.code().unwrap_or(-1) as u32 })
    }
}

/// A folder from the environment (`LOCALAPPDATA`, `APPDATA`, `TEMP`).
pub fn env_dir(name: &'static str) -> Result<PathBuf, SetupError> {
    std::env::var_os(name).map(PathBuf::from).ok_or(SetupError::NoEnv(name))
}

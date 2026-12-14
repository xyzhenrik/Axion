//! The native Windows file dialogs (Common Item Dialog: `IFileOpenDialog`, `IFileSaveDialog`)
//! for pages' `<input type=file>`, downloads that ask where to save, and the app's own pickers.
//!
//! A dialog's `Show` runs its own modal loop, so [`run`] is meant for a thread of its own (every
//! caller already is on one); the thread gets a single-threaded COM apartment for the duration.
//! The dialog is owned by Axion's window when that is the foreground window, so it stays in
//! front of it and disables it while open.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HWND, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`: what `Show` answers when the user cancels.
const CANCELLED: i32 = 0x8007_04C7_u32 as i32;

/// What to ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Open,
    OpenMultiple,
    Folder,
    Save,
}

/// A file type shown in the dialog's type list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub label: String,
    /// Glob patterns such as `*.png`.
    pub globs: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Spec {
    pub kind: Kind,
    pub title: String,
    /// The suggested file name (save dialogs).
    pub name: String,
    /// The folder the dialog starts in (the system's choice when `None`).
    pub folder: Option<PathBuf>,
    pub filters: Vec<Filter>,
    /// The label of the closing "All files" entry (empty: none).
    pub all_files: String,
}

/// The comdlg filter pattern list for `globs`: `*.png;*.jpg`.
pub fn pattern_of(globs: &[String]) -> String {
    globs.join(";")
}

/// The default extension (without dot) of a suggested name.
pub fn extension_of(name: &str) -> Option<&str> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty() && !ext.contains(['/', '\\', ' '])).then_some(ext)
}

/// Shows the dialog. `Ok(vec![])`: cancelled; `Err`: the dialog could not be shown.
pub fn run(spec: &Spec) -> Result<Vec<PathBuf>, String> {
    // SAFETY: plain COM calls on this thread; the apartment is released again below (only when
    // this call initialised it), and every interface pointer is owned by a `windows` wrapper.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // A thread that already has another apartment model keeps it.
        let initialised = hr.is_ok();
        if !initialised && hr != RPC_E_CHANGED_MODE {
            return Err(format!("COM initialisation failed: {hr:?}"));
        }
        let result = show(spec);
        if initialised {
            CoUninitialize();
        }
        result
    }
}

/// Axion's own window, when it is the foreground window.
fn owner() -> Option<HWND> {
    // SAFETY: both calls only read window state.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut process = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut process));
        (process == std::process::id()).then_some(hwnd)
    }
}

fn item_of(path: &Path) -> Option<IShellItem> {
    let wide = HSTRING::from(path.as_os_str());
    // SAFETY: `wide` outlives the call.
    unsafe { SHCreateItemFromParsingName(&wide, None).ok() }
}

fn path_of(item: &IShellItem) -> Result<PathBuf, String> {
    // SAFETY: the name is a CoTaskMem string that is copied and freed here.
    unsafe {
        let name: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| e.to_string())?;
        let text = name.to_string();
        CoTaskMemFree(Some(name.0.cast()));
        text.map(PathBuf::from).map_err(|e| e.to_string())
    }
}

/// # Safety
/// Needs an initialised COM apartment on this thread.
unsafe fn show(spec: &Spec) -> Result<Vec<PathBuf>, String> {
    // The wide strings of the filter list live until the dialog is closed.
    let mut names: Vec<HSTRING> = Vec::new();
    let mut patterns: Vec<HSTRING> = Vec::new();
    for filter in spec.filters.iter().filter(|f| !f.globs.is_empty()) {
        let shown = pattern_of(&filter.globs).replace(';', ", ");
        names.push(HSTRING::from(format!("{} ({shown})", filter.label)));
        patterns.push(HSTRING::from(pattern_of(&filter.globs)));
    }
    if !spec.all_files.is_empty() {
        names.push(HSTRING::from(format!("{} (*.*)", spec.all_files)));
        patterns.push(HSTRING::from("*.*"));
    }
    let specs: Vec<COMDLG_FILTERSPEC> = names
        .iter()
        .zip(&patterns)
        .map(|(n, p)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) })
        .collect();

    // SAFETY: caller's contract (COM apartment); all strings outlive the calls.
    unsafe {
        let (dialog, open, save): (IFileDialog, Option<IFileOpenDialog>, Option<IFileSaveDialog>) =
            if spec.kind == Kind::Save {
                let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| e.to_string())?;
                (d.clone().into(), None, Some(d))
            } else {
                let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| e.to_string())?;
                (d.clone().into(), Some(d), None)
            };
        let mut options =
            dialog.GetOptions().map_err(|e| e.to_string())? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
        match spec.kind {
            Kind::Folder => options |= FOS_PICKFOLDERS,
            Kind::OpenMultiple => options |= FOS_ALLOWMULTISELECT,
            Kind::Save => options |= FOS_OVERWRITEPROMPT,
            Kind::Open => {}
        }
        dialog.SetOptions(options).map_err(|e| e.to_string())?;
        if !spec.title.is_empty() {
            let _ = dialog.SetTitle(&HSTRING::from(spec.title.as_str()));
        }
        if spec.kind != Kind::Folder && !specs.is_empty() {
            dialog.SetFileTypes(&specs).map_err(|e| e.to_string())?;
            dialog.SetFileTypeIndex(1).map_err(|e| e.to_string())?;
        }
        if spec.kind == Kind::Save {
            if !spec.name.is_empty() {
                let _ = dialog.SetFileName(&HSTRING::from(spec.name.as_str()));
            }
            if let Some(ext) = extension_of(&spec.name) {
                let _ = dialog.SetDefaultExtension(&HSTRING::from(ext));
            }
        }
        if let Some(folder) = spec.folder.as_deref().and_then(item_of) {
            let _ = dialog.SetFolder(&folder);
        }
        if let Err(e) = dialog.Show(owner()) {
            return if e.code().0 == CANCELLED { Ok(Vec::new()) } else { Err(e.to_string()) };
        }
        if let Some(save) = save {
            let item = save.GetResult().map_err(|e| e.to_string())?;
            return Ok(vec![path_of(&item)?]);
        }
        let Some(open) = open else { return Ok(Vec::new()) };
        let items = open.GetResults().map_err(|e| e.to_string())?;
        let count = items.GetCount().map_err(|e| e.to_string())?;
        let mut paths = Vec::new();
        for i in 0..count {
            paths.push(path_of(&items.GetItemAt(i).map_err(|e| e.to_string())?)?);
        }
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_and_extensions() {
        assert_eq!(pattern_of(&["*.png".into(), "*.jpg".into()]), "*.png;*.jpg");
        assert_eq!(extension_of("report.final.pdf"), Some("pdf"));
        assert_eq!(extension_of("README"), None);
        assert_eq!(extension_of(".bashrc"), None);
        assert_eq!(extension_of("x."), None);
    }
}

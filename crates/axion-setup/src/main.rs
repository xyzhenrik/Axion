//! `axion-setup.exe`: installs Axion for the current user (no administrator rights), or with
//! `--uninstall` removes it again. See the crate docs.
//!
//! ```text
//! axion-setup.exe [--silent] [--no-launch]     install (or update) into %LOCALAPPDATA%\Programs\Axion
//! uninstall.exe --uninstall [--silent]         remove Axion (profiles and settings are kept)
//! ```
// No console window for the installer (it talks through message boxes).
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod setup {
    use std::path::{Path, PathBuf};

    use axion_setup::entries::{self, UninstallInfo};
    use axion_setup::system::{self, message_box};
    use axion_setup::{SetupError, ico, payload};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDOK, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_OKCANCEL,
    };

    const TITLE: &str = "Axion Setup";
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    /// `CREATE_NO_WINDOW`: the clean-up command runs without a console window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    struct Args {
        uninstall: bool,
        silent: bool,
        launch: bool,
        /// The uninstaller's copy in %TEMP% runs with the confirmation already given.
        confirmed: bool,
        /// The install folder, as the uninstaller's copy is told.
        dir: Option<PathBuf>,
    }

    fn args() -> Args {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let has = |flag: &str| args.iter().any(|a| a == flag);
        Args {
            uninstall: has("--uninstall"),
            silent: has("--silent") || has("/S"),
            launch: !has("--no-launch"),
            confirmed: has("--confirmed"),
            dir: args.iter().find_map(|a| a.strip_prefix("--dir=")).map(PathBuf::from),
        }
    }

    /// `%LOCALAPPDATA%\Programs\Axion`, where per-user apps go.
    fn install_dir() -> Result<PathBuf, SetupError> {
        Ok(system::env_dir("LOCALAPPDATA")?.join("Programs").join("Axion"))
    }

    fn shortcut() -> Result<PathBuf, SetupError> {
        Ok(system::env_dir("APPDATA")?.join(r"Microsoft\Windows\Start Menu\Programs\Axion.lnk"))
    }

    pub fn main() {
        let args = args();
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(e) => return fail(&args, &SetupError::Io(e)),
        };
        // The uninstaller is the setup without its payload: started without arguments it
        // offers to uninstall.
        let has_payload = payload::open(&exe).is_ok();
        let removing = args.uninstall || !has_payload;
        let result = if removing { uninstall(&args, &exe) } else { install(&args, &exe) };
        // The uninstaller's copy in %TEMP% goes, whatever the outcome.
        if args.confirmed {
            remove_self_later(&exe);
        }
        if let Err(e) = result {
            let what = if removing { "removed" } else { "installed" };
            if !args.silent {
                message_box(&format!("Axion could not be {what}.\n\n{e}"), TITLE, MB_OK | MB_ICONERROR);
            }
            std::process::exit(1);
        }
    }

    fn fail(args: &Args, e: &SetupError) {
        if !args.silent {
            message_box(&format!("Axion Setup could not start.\n\n{e}"), TITLE, MB_OK | MB_ICONERROR);
        }
        std::process::exit(1);
    }

    fn install(args: &Args, exe: &Path) -> Result<(), SetupError> {
        let dir = install_dir()?;
        if !args.silent {
            let text = format!(
                "Install Axion {VERSION} for your user account?\n\nIt goes to {}.\nNo administrator rights are needed; an installed Axion is updated in place (close it first).",
                dir.display()
            );
            if message_box(&text, TITLE, MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
                return Ok(());
            }
        }
        let parent = dir.parent().ok_or(SetupError::NoEnv("LOCALAPPDATA"))?;
        std::fs::create_dir_all(parent)?;
        // Unpacked next to the old version first: a failure leaves the installed one alone.
        let fresh = parent.join("Axion.new");
        let old = parent.join("Axion.old");
        let _ = std::fs::remove_dir_all(&fresh);
        let _ = std::fs::remove_dir_all(&old);
        let (reader, program_len) = payload::open(exe)?;
        let written = payload::unpack(reader, &fresh)?;
        // axion.exe is CEF's sandbox bootstrap, the browser is axion.dll next to it.
        if !fresh.join("axion.exe").is_file() || !fresh.join("axion.dll").is_file() {
            let _ = std::fs::remove_dir_all(&fresh);
            return Err(SetupError::NoPayload);
        }
        // Chromium's AppContainer-sandboxed processes must be able to read the folder.
        if let Err(e) = system::grant_app_containers(&fresh) {
            let _ = std::fs::remove_dir_all(&fresh);
            return Err(e);
        }
        std::fs::write(fresh.join("axion.ico"), ico::axion())?;
        // The uninstaller: this program without the payload.
        let program = std::fs::read(exe)?;
        let program = program.get(..program_len as usize).ok_or(SetupError::NoPayload)?;
        std::fs::write(fresh.join("uninstall.exe"), program)?;
        if dir.exists() && std::fs::rename(&dir, &old).is_err() {
            let _ = std::fs::remove_dir_all(&fresh);
            return Err(SetupError::InUse(dir.display().to_string()));
        }
        std::fs::rename(&fresh, &dir)?;
        let _ = std::fs::remove_dir_all(&old);

        let axion = dir.join("axion.exe");
        let icon = dir.join("axion.ico");
        let (exe_s, icon_s) = (entries::windows_path(&axion), entries::windows_path(&icon));
        let mut values = entries::registration(&exe_s, &icon_s);
        values.extend(entries::uninstall_entry(&UninstallInfo {
            version: VERSION,
            dir: &entries::windows_path(&dir),
            uninstaller: &entries::windows_path(&dir.join("uninstall.exe")),
            icon: &icon_s,
            size_kib: u32::try_from(written / 1024).unwrap_or(u32::MAX),
        }));
        system::write_values(&values)?;
        let lnk = shortcut()?;
        if let Some(parent) = lnk.parent() {
            std::fs::create_dir_all(parent)?;
        }
        system::create_shortcut(&lnk, &axion, &icon, "Axion web browser")?;
        system::notify_associations_changed();
        if args.launch {
            std::process::Command::new(&axion).current_dir(&dir).spawn()?;
        } else if !args.silent {
            message_box(
                "Axion is installed. Start it from the Start menu.",
                TITLE,
                MB_OK | MB_ICONINFORMATION,
            );
        }
        Ok(())
    }

    fn uninstall(args: &Args, exe: &Path) -> Result<(), SetupError> {
        let dir = match &args.dir {
            Some(dir) => dir.clone(),
            None => install_dir()?,
        };
        if !args.confirmed && !args.silent {
            let text = format!(
                "Remove Axion from {}?\n\nYour profiles, bookmarks, passwords and settings are kept.",
                dir.display()
            );
            if message_box(&text, "Uninstall Axion", MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
                return Ok(());
            }
        }
        // Running from inside the folder it removes: a copy in %TEMP% does it.
        if exe.starts_with(&dir) {
            let copy = system::env_dir("TEMP")?.join(format!("axion-uninstall-{}.exe", std::process::id()));
            std::fs::copy(exe, &copy)?;
            let mut cmd = std::process::Command::new(&copy);
            cmd.arg("--uninstall").arg("--confirmed").arg(format!("--dir={}", dir.display()));
            if args.silent {
                cmd.arg("--silent");
            }
            cmd.spawn()?;
            return Ok(());
        }
        // Renaming fails while Axion runs from the folder (its files are open).
        let removing = dir.with_file_name("Axion.removing");
        let _ = std::fs::remove_dir_all(&removing);
        if dir.exists() && std::fs::rename(&dir, &removing).is_err() {
            return Err(SetupError::InUse(dir.display().to_string()));
        }
        system::remove(&entries::removal());
        let _ = std::fs::remove_file(shortcut()?);
        system::notify_associations_changed();
        let _ = std::fs::remove_dir_all(&removing);
        if !args.silent {
            message_box("Axion was removed.", "Uninstall Axion", MB_OK | MB_ICONINFORMATION);
        }
        Ok(())
    }

    /// The temporary uninstaller cannot delete itself while it runs: a hidden `cmd` does it a
    /// moment after it has exited.
    fn remove_self_later(exe: &Path) {
        use std::os::windows::process::CommandExt as _;
        let line = format!("ping -n 3 127.0.0.1 >nul & del /f /q \"{}\"", exe.display());
        let _ = std::process::Command::new("cmd.exe")
            .arg("/c")
            .raw_arg(line)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

fn main() {
    #[cfg(windows)]
    setup::main();
    #[cfg(not(windows))]
    {
        eprintln!("axion-setup installs Axion on Windows; on this system there is nothing to do");
        std::process::exit(2);
    }
}

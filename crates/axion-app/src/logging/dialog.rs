//! The native error dialog for a start that fails. Axion is a GUI program on Windows: with no
//! console, a start that dies would otherwise leave nothing but a window that flashes and goes.
//! The dialog says what failed, how far the start got, and where the log is (Windows: Ctrl+C in
//! the dialog copies the whole text). Never shown for `--capture` runs (tests), with
//! `AXION_NO_ERROR_DIALOG` set, or when a terminal shows the error anyway.
//!
//! Windows: `MessageBoxW` (user32 is delay-loaded by `axion.dll` for the sandboxed helpers; this
//! runs in the browser process only). Linux: `zenity` or `kdialog`, macOS: `osascript`, all
//! best effort and never waiting longer than [`TIMEOUT`].

use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(windows))]
use std::time::Duration;

use super::{last_stage, log_file_path, started_up};

/// The longest a dialog tool is waited for (it is killed after that).
#[cfg(not(windows))]
const TIMEOUT: Duration = Duration::from_secs(60);
const TITLE: &str = "Axion";
/// The error text is cut here (a long chain would not fit on the screen).
const MAX_ERROR_CHARS: usize = 700;

static SHOWN: AtomicBool = AtomicBool::new(false);

/// `a: b: c` for an error and its causes, one line, cut at [`MAX_ERROR_CHARS`].
pub fn error_chain(error: &anyhow::Error) -> String {
    let text = format!("{error:#}");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > MAX_ERROR_CHARS {
        let cut: String = text.chars().take(MAX_ERROR_CHARS).collect();
        format!("{cut}...")
    } else {
        text
    }
}

/// The dialog's text.
pub fn message(started: bool, what: &str, stage: &str, log: Option<&std::path::Path>) -> String {
    let headline = if started { "Axion stopped unexpectedly." } else { "Axion could not start." };
    let mut out = format!("{headline}\n\n{what}\n\nThe last step reached: {stage}\n");
    match log {
        Some(path) => {
            out.push_str(&format!("\nDetails are in the log file:\n{}\n", path.display()));
            out.push_str(
                "\nPlease send this file when you ask for help. Nothing is ever sent by Axion itself.",
            );
        }
        None => out.push_str("\nNo log file could be written."),
    }
    if cfg!(windows) {
        out.push_str("\n\n(Press Ctrl+C to copy this text.)");
    }
    out
}

/// Whether a dialog may be shown for this run.
pub fn allowed(args: &[String], no_dialog_env: bool, is_test: bool) -> bool {
    !(no_dialog_env || is_test || args.iter().any(|a| a.starts_with("--capture=")))
}

fn dialog_allowed() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    allowed(&args, std::env::var_os("AXION_NO_ERROR_DIALOG").is_some(), cfg!(test))
}

/// `run()` returned an error: logs it with its causes and shows the dialog.
pub fn report_fatal(error: &anyhow::Error) {
    tracing::error!(
        stage = last_stage(),
        "Axion {}: {error:#}",
        if started_up() { "stopped" } else { "could not start" }
    );
    show(&error_chain(error));
}

/// A panic (`what` is its one-line message): shown as a dialog while the start is going on.
pub fn report_panic(what: &str) {
    if !started_up() {
        show(what);
    }
}

fn show(what: &str) {
    if SHOWN.swap(true, Ordering::Relaxed) {
        return;
    }
    if !dialog_allowed() {
        tracing::info!("no error dialog (a capture run, or AXION_NO_ERROR_DIALOG)");
        return;
    }
    let log = log_file_path();
    let text = message(started_up(), what, last_stage(), log.as_deref());
    let outcome = native(&text);
    tracing::info!("error dialog: {outcome}");
}

/// Asks a yes/no question in a native dialog (the default answer is no). False when no dialog
/// may or can be shown, so nothing is ever done without the user's answer.
pub fn ask(text: &str) -> bool {
    if !dialog_allowed() {
        tracing::info!("no question dialog (a capture run, or AXION_NO_ERROR_DIALOG): answering no");
        return false;
    }
    let yes = ask_native(text);
    tracing::info!(yes, "question dialog answered");
    yes
}

#[cfg(windows)]
fn ask_native(text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW,
    };
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (text, title) = (wide(text), wide(TITLE));
    // SAFETY: both buffers are NUL-terminated UTF-16 that outlive the call; no owner window.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST,
        ) == IDYES
    }
}

#[cfg(not(windows))]
fn ask_native(text: &str) -> bool {
    for (program, args) in question_commands(text) {
        match std::process::Command::new(program).args(&args).stdin(std::process::Stdio::null()).spawn() {
            Ok(mut child) => {
                let started = std::time::Instant::now();
                while started.elapsed() < TIMEOUT {
                    match child.try_wait() {
                        Ok(Some(status)) => return status.success(),
                        Ok(None) => std::thread::park_timeout(Duration::from_millis(100)),
                        Err(_) => return false,
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            Err(_) => continue,
        }
    }
    false
}

/// The question programs to try, in order (exit status 0: yes).
#[cfg(target_os = "macos")]
fn question_commands(text: &str) -> Vec<(&'static str, Vec<String>)> {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    vec![(
        "osascript",
        vec![
            "-e".to_owned(),
            format!(
                "display dialog \"{escaped}\" with title \"{TITLE}\" buttons {{\"No\", \"Yes\"}} default button 1 cancel button 1 with icon caution"
            ),
        ],
    )]
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn question_commands(text: &str) -> Vec<(&'static str, Vec<String>)> {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none() {
        return Vec::new();
    }
    vec![
        (
            "zenity",
            vec![
                "--question".to_owned(),
                "--no-markup".to_owned(),
                "--default-cancel".to_owned(),
                format!("--title={TITLE}"),
                format!("--text={text}"),
                "--width=520".to_owned(),
            ],
        ),
        (
            "kdialog",
            vec!["--title".to_owned(), TITLE.to_owned(), "--warningyesno".to_owned(), text.to_owned()],
        ),
    ]
}

#[cfg(windows)]
fn native(text: &str) -> &'static str {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
    };
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (text, title) = (wide(text), wide(TITLE));
    // SAFETY: both buffers are NUL-terminated UTF-16 that outlive the call; no owner window.
    // Runs in the browser process only, where user32 may load (see the module docs).
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST,
        );
    }
    "shown with MessageBox"
}

#[cfg(not(windows))]
fn native(text: &str) -> &'static str {
    // A terminal shows the error already (Rust prints a returned error, the log goes to stderr).
    if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
        return "skipped: a terminal shows the error";
    }
    let tools = tool_commands(text);
    if tools.is_empty() {
        eprintln!("{text}");
        return "no display or dialog tool; printed to stderr";
    }
    for (program, args) in tools {
        match std::process::Command::new(program).args(&args).stdin(std::process::Stdio::null()).spawn() {
            Ok(mut child) => {
                wait_with_timeout(&mut child, TIMEOUT);
                return program_name(program);
            }
            Err(_) => continue,
        }
    }
    eprintln!("{text}");
    "no dialog tool found (zenity, kdialog, osascript); printed to stderr"
}

#[cfg(not(windows))]
fn program_name(program: &str) -> &'static str {
    match program {
        "zenity" => "shown with zenity",
        "kdialog" => "shown with kdialog",
        _ => "shown with osascript",
    }
}

/// The dialog programs to try, in order, with their arguments.
#[cfg(target_os = "macos")]
fn tool_commands(text: &str) -> Vec<(&'static str, Vec<String>)> {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    vec![(
        "osascript",
        vec![
            "-e".to_owned(),
            format!(
                "display dialog \"{escaped}\" with title \"{TITLE}\" buttons {{\"OK\"}} default button 1 with icon stop giving up after {}",
                TIMEOUT.as_secs()
            ),
        ],
    )]
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn tool_commands(text: &str) -> Vec<(&'static str, Vec<String>)> {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none() {
        return Vec::new();
    }
    vec![
        (
            "zenity",
            vec![
                "--error".to_owned(),
                "--no-markup".to_owned(),
                format!("--title={TITLE}"),
                format!("--text={text}"),
                "--width=520".to_owned(),
                format!("--timeout={}", TIMEOUT.as_secs()),
            ],
        ),
        ("kdialog", vec!["--title".to_owned(), TITLE.to_owned(), "--error".to_owned(), text.to_owned()]),
    ]
}

/// Waits for `child` for at most `limit`, then kills it. (Polls: there is no portable timed wait.)
#[cfg(not(windows))]
fn wait_with_timeout(child: &mut std::process::Child, limit: Duration) {
    let started = std::time::Instant::now();
    while started.elapsed() < limit + Duration::from_secs(5) {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => std::thread::park_timeout(Duration::from_millis(100)),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_error_chain_is_one_short_line() {
        let error =
            anyhow::anyhow!("no adapter").context("creating the GPU device").context("starting\nAxion");
        assert_eq!(error_chain(&error), "starting Axion: creating the GPU device: no adapter");
        let long = anyhow::anyhow!("x".repeat(2000));
        let text = error_chain(&long);
        assert!(text.chars().count() <= MAX_ERROR_CHARS + 3 && text.ends_with("..."));
    }

    #[test]
    fn the_message_names_the_error_the_stage_and_the_log() {
        let path = std::path::Path::new("/logs/axion.log");
        let text = message(false, "no adapter", "window created", Some(path));
        assert!(text.starts_with("Axion could not start."));
        for needle in ["no adapter", "window created", "/logs/axion.log"] {
            assert!(text.contains(needle), "{needle} missing");
        }
        assert!(message(true, "x", "y", None).starts_with("Axion stopped unexpectedly."));
        assert!(message(true, "x", "y", None).contains("No log file"));
    }

    #[test]
    fn capture_runs_and_the_switch_suppress_the_dialog() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(allowed(&args(&["https://example.com"]), false, false));
        assert!(!allowed(&args(&["--capture=a.png"]), false, false));
        assert!(!allowed(&[], true, false));
        assert!(!allowed(&[], false, true));
    }
}

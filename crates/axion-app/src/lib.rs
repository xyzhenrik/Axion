//! Axion - a web browser.
//!
//! ```bash
//! axion --check-update   # asks the configured update source once, prints the answer and exits
//! axion --update-rollback   # goes back to the version the last update replaced, then exits
//! axion [url…] [--account=ID] [--capture=out.png] [--size=1440x900] [--position=X,Y] [--maximized] [--overview] [--address=TEXT] [--open=menu|history|bookmarks|settings|private|private-locked|account-menu|…] [--lead=MS] [--quit-after=SECS] [--onboarding]
//! ```
//!
//! Environment (they win over Settings › Hardware): `AXION_GPU=low|high|<name>` picks the
//! graphics card, `AXION_OSR=software|gpu` sets GPU frame sharing, `AXION_NO_SANDBOX=1` disables Chromium's sandbox, `AXION_CONFIG_DIR` and
//! `AXION_PROFILE_DIR` move the bases of settings and browsing data (each account has its own
//! directory in them, see `axion-accounts`), `AXION_DEVICE_KEY_DIR` moves the password vault's
//! device key (default `~/.local/share/axion`), `AXION_MONITOR=HDMI-A-1` opens the window on
//! that monitor (X11/XWayland only). `AXION_LOG=debug` raises the log level and `AXION_LOG_DIR`
//! moves the log folder (see `logging`); `AXION_NO_ERROR_DIALOG=1` suppresses the dialog a failed
//! start shows; `AXION_TEST_FAIL_STARTUP=window|gpu|cef[:panic]` fails the start on purpose (tests).

//!
//! The browser is this library; [`run`] is its `main`. Two programs start it: `axion` (the
//! binary of this crate, `src/main.rs`) and, on Windows with the Chromium sandbox, CEF's
//! `bootstrap.exe` renamed to `axion.exe`, which loads `axion.dll` (crate `axion-winmain`) and
//! calls its `RunWinMain`.

mod a11y;
mod accounts;
mod action_ids;
mod app_icon;
mod autofill;
mod avatars;
mod browser;
mod captions;
mod chrome;
mod circuit_popover;
mod city_picker;
mod click_probe;
mod context_menu;
mod context_registry;
mod crash_report;
mod default_browser;
mod desktop;
mod desktop_icon;
mod desktop_integration;
mod dialogs;
mod doc_pip;
mod download_notice;
mod downloads;
mod dragimage;
mod dropdown;
mod engine_icons;
mod exchange;
mod extension_popup;
mod extensions;
mod external_links;
mod favicon_contrast;
mod favicons;
mod file_icons;
mod filechooser;
mod filedrop;
mod find;
mod frame_rate;
mod gestures;
mod gpu;
mod group_sheet;
mod hardware;
mod history;
mod home;
mod import;
mod input;
mod instance;
mod internal;
mod interstitial;
mod kit_host;
mod lifecycle;
mod link_preview;
mod list_sheet;
mod list_worker;
mod locale;
mod lockscreen;
mod logging;
mod media_transport;
mod media_view;
mod mediajobs;
mod menu;
mod mpris;
mod nav_watch;
mod network;
mod now_playing;
mod nwtrace;
mod onboarding;
mod page_access;
mod page_color;
mod page_ime;
mod page_menu;
mod palette;
mod passkeys;
mod passkeys_panel;
mod passwords;
mod passwords_panel;
mod perf_log;
mod permission_prompt;
mod permissions;
mod pip;
mod pip_ink;
mod platform;
mod player;
mod playlist;
mod popover;
#[cfg(test)]
mod press_test;
mod print_dialog;
mod private;
mod resize_bench;
mod responsive;
mod safe_browsing;
mod screenshot;
mod search_panel;
mod session_guard;
mod settings;
mod shields;
mod shutdown;
#[cfg(windows)]
mod smtc;
mod spellcheck;
mod stale;
mod stall;
mod start_wallpaper;
mod suggest_worker;
mod suggestions;
mod svg_icons;
mod sync;
mod tabclose;
mod tabdrag;
mod tabs;
mod texture_views;
mod tile_icons;
mod toolbar_items;
mod tooltip;
mod transfer;
mod typing_probe;
mod update;
mod update_alert;
mod url;
mod voice;
mod web_select;
mod window_frame;
mod window_resize;
mod worker_port;
mod zoom;

use std::time::Duration;

use anyhow::{Context as _, Result};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

use browser::{Browser, CaptureDone, Forwarded, Options};

/// How long `--capture` waits for the page to load before saving.
const CAPTURE_AFTER: Duration = Duration::from_secs(8);

/// The browser's `main`: runs a Chromium helper process or the browser itself, until it quits.
/// The program calls it first thing: Chromium re-runs the program for its helper processes,
/// which must not start anything of the browser.
pub fn run() -> Result<()> {
    let entered = nwtrace::now_ns();
    // Chromium re-runs this binary for its helper processes; they must exit right here (they
    // log nothing: only the browser process writes the log files, see `logging`).
    if let Some(code) = axion_engine::cef::run_subprocess_if_needed() {
        std::process::exit(code);
    }
    let subprocess_checked = nwtrace::now_ns();

    logging::init();
    install_panic_hook();
    let args: Vec<String> = std::env::args().skip(1).collect();
    logging::write_header(&args);
    logging::stage("process started");
    // A start that fails is logged and shown (Windows has no console to print it to).
    match run_browser(entered, subprocess_checked, &args) {
        Ok(()) => {
            logging::clean_exit();
            Ok(())
        }
        Err(e) => {
            logging::report_fatal(&e);
            logging::clean_exit();
            Err(e)
        }
    }
}

fn run_browser(entered: u64, subprocess_checked: u64, args: &[String]) -> Result<()> {
    // Test aid for the crash report: `AXION_TEST_PANIC_AFTER_MS=N` panics a helper thread after
    // N milliseconds (the process goes on; the panic hook writes its report).
    if let Some(ms) = std::env::var("AXION_TEST_PANIC_AFTER_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
        let _ = std::thread::Builder::new().name("test-panic".into()).spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            panic!("AXION_TEST_PANIC_AFTER_MS: a panic on purpose");
        });
    }
    stall::start_from_env();
    nwtrace::init(entered);
    nwtrace::mark_at("main.enter", entered);
    nwtrace::mark_at("main.subprocess_checked", subprocess_checked);
    nwtrace::mark("main.tracing_ready");

    if args.iter().any(|a| a == "--check-update") {
        std::process::exit(check_update_cli(args));
    }
    if args.iter().any(|a| a == "--update-rollback") {
        std::process::exit(update::rollback_cli());
    }
    // From here on a run that does not end cleanly is a crash (see `logging::claim_marker`).
    logging::claim_marker();
    let mut options = Options {
        urls: instance::urls_from_args(args, &std::env::current_dir().unwrap_or_default()),
        overview: args.iter().any(|a| a == "--overview"),
        address: args.iter().find_map(|a| a.strip_prefix("--address=")).map(str::to_owned),
        open: args.iter().find_map(|a| a.strip_prefix("--open=")).map(str::to_owned),
        lead: args.iter().find_map(|a| a.strip_prefix("--lead=")?.parse().ok()).map(Duration::from_millis),
        capture: args.iter().find_map(|a| a.strip_prefix("--capture=")).map(Into::into),
        capture_after: args
            .iter()
            .find_map(|a| a.strip_prefix("--after=")?.parse().ok())
            .map_or(CAPTURE_AFTER, Duration::from_secs_f32),
        size: args.iter().find_map(|a| a.strip_prefix("--size=")).and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        }),
        position: args.iter().find_map(|a| a.strip_prefix("--position=")).and_then(|s| {
            let (x, y) = s.split_once(',')?;
            Some((x.parse().ok()?, y.parse().ok()?))
        }),
        maximized: args.iter().any(|a| a == "--maximized"),
        new_window: args.iter().any(|a| a == "--new-window"),
        private_window: args.iter().any(|a| a == "--private-window"),
        account: args.iter().find_map(|a| a.strip_prefix("--account=")).map(str::to_owned),
        onboarding: args.iter().any(|a| a == "--onboarding"),
        bench_resize: args.iter().any(|a| a == "--bench-resize"),
        quit_after: args
            .iter()
            .find_map(|a| a.strip_prefix("--quit-after=")?.parse().ok())
            .map(Duration::from_secs_f32),
        waker: None,
        in_process: false,
        adopting: false,
    };
    let mut builder = EventLoop::builder();
    // Test aid: `AXION_WINDOW_X11=1` puts the window on X11 (XWayland, where it can be placed
    // and resized by `--bench-resize`) while Chromium stays on Wayland, so pages keep sharing
    // GPU frames as in a normal Wayland session.
    #[cfg(target_os = "linux")]
    if std::env::var_os("AXION_WINDOW_X11").is_some() {
        use winit::platform::x11::EventLoopBuilderExtX11 as _;
        builder.with_x11();
    }
    let event_loop =
        builder.build().map_err(anyhow::Error::from).context("creating the window system's event loop")?;
    nwtrace::mark("main.event_loop_built");
    logging::stage("event loop created");
    // Chromium's message loop is pumped from ours: the engine wakes it when it has work, and
    // says when it wants to run next (see `App::about_to_wait`).
    let proxy = event_loop.create_proxy();
    options.waker = Some(axion_engine::cef::Waker::new(move || {
        // Fails only once the event loop is gone.
        let _ = proxy.send_event(());
    }));
    let mut app = App { options: Some(options), windows: Vec::new(), error: None };
    event_loop.run_app(&mut app).map_err(anyhow::Error::from).context("running the event loop")?;
    // The windows still open when the loop ended: all but the driver close as windows do; the
    // driver (the process's work) quits the process below.
    let mut browser = app.take_quitting_window();
    let mut relaunch = browser.as_mut().and_then(Browser::take_relaunch);
    let inbox = browser.as_mut().and_then(Browser::take_inbox);
    // From here on the main thread no longer turns the event loop: a launch now waits for the
    // socket to go instead of being told this instance hangs.
    if let Some(inbox) = &inbox {
        inbox.closing();
    }
    // Dropping the browser saves everything, then shuts Chromium down; a watchdog ends the
    // process if that takes longer than `window.shutdown_timeout_ms`.
    let pending_swap = browser.as_ref().and_then(Browser::pending_swap);
    let quit_started = std::time::Instant::now();
    let had_browser = browser.is_some();
    if let Some(mut browser) = browser.take() {
        let guard = shutdown::arm(browser.shutdown_limit(), relaunch.clone());
        browser.set_shutdown_guard(guard.clone());
        browser.quit();
        guard.finished();
    }
    shutdown::mark("shut down");
    tracing::info!(ms = quit_started.elapsed().as_millis() as u64, "shut down");
    // Links other apps handed over while this window was closing: not lost, Axion starts again.
    let late_urls = inbox.map(instance::Inbox::close_and_drain).unwrap_or_default();
    if !late_urls.is_empty() {
        tracing::info!(count = late_urls.len(), "opening links that arrived while quitting");
        match &mut relaunch {
            Some(relaunch) => relaunch.urls.extend(late_urls),
            None if !args.iter().any(|a| a.starts_with("--capture=")) => {
                match axion_update::install::current_exe() {
                    Some(exe) => {
                        if let Err(e) = std::process::Command::new(exe).args(&late_urls).spawn() {
                            tracing::error!("starting Axion for the late links failed: {e}");
                        }
                    }
                    None => tracing::error!("finding Axion's executable failed"),
                }
            }
            None => {}
        }
    }
    // Switching accounts or finishing an update: Axion starts again.
    if let Some(relaunch) = relaunch {
        relaunch.spawn()?;
    } else if let Some(staged) = pending_swap {
        // An update that was unpacked but not restarted into: it takes effect at the next start.
        match axion_update::tarball::apply_staged(&staged) {
            Ok(backup) => {
                tracing::info!(version = %staged.version, backup = %backup.display(), "installed the update")
            }
            Err(e) => tracing::error!("installing the update failed: {e}"),
        }
    }
    match app.error {
        Some(e) if e.downcast_ref::<CaptureDone>().is_none() && e.downcast_ref::<Forwarded>().is_none() => {
            Err(e)
        }
        // A normal quit: everything is written and Chromium is down; the exit handlers and
        // the event loop's teardown would only add time.
        _ if had_browser => {
            logging::clean_exit();
            axion_engine::cef::exit_now(0)
        }
        _ => Ok(()),
    }
}

/// The event loop's state: the windows of this account process (see `browser/windows.rs`). The process's own work
/// runs in the driver window, which the loop pumps first.
struct App {
    options: Option<Options>,
    windows: Vec<Browser>,
    error: Option<anyhow::Error>,
}

impl App {
    /// The window that quits the process once the loop has ended (the driver; the others
    /// close first). A relaunch one of them asked for goes with it.
    fn take_quitting_window(&mut self) -> Option<Browser> {
        if self.windows.is_empty() {
            return None;
        }
        let driver = self.windows.iter().position(Browser::is_driver).unwrap_or(0);
        let mut browser = self.windows.remove(driver);
        for mut other in self.windows.drain(..) {
            if let Some(relaunch) = other.take_relaunch() {
                browser.set_relaunch(relaunch);
            }
            other.close_window(None);
        }
        Some(browser)
    }

    /// Window `index` wants to go (closed, its last tab gone, Quit, an account switch): the
    /// process quits with its last window or when the whole app was asked to quit (every
    /// window hides, the loop ends, `main` saves and shuts Chromium down); otherwise only this
    /// window closes and, if it ran the process's work, the next one takes that over. Returns
    /// whether the process quits.
    fn window_wants_exit(&mut self, event_loop: &ActiveEventLoop, index: usize) -> bool {
        if self.windows.len() <= 1 || self.windows[index].quits_app() {
            for browser in &mut self.windows {
                browser.begin_quit();
            }
            event_loop.exit();
            return true;
        }
        let closing = self.windows.remove(index);
        closing.close_window(self.windows.first_mut());
        false
    }

    /// Opens the windows that windows asked for: only the loop can make
    /// native windows.
    fn open_requested_windows(&mut self, event_loop: &ActiveEventLoop) {
        let mut index = 0;
        while index < self.windows.len() {
            for request in self.windows[index].take_window_requests() {
                // A tab of another window chosen in a search: that window shows it.
                if let Some(view) = request.shows_tab() {
                    if !self.windows.iter_mut().any(|b| b.show_tab(view)) {
                        tracing::debug!(?view, "the tab to show is gone");
                    }
                    continue;
                }
                match Browser::open_requested(event_loop, &mut self.windows[index], request) {
                    Ok(browser) => {
                        self.windows.push(browser);
                        event_loop.set_control_flow(ControlFlow::Poll);
                    }
                    Err(e) => {
                        tracing::error!("opening a window failed: {e:#}");
                        self.windows[index].window_open_failed();
                    }
                }
            }
            index += 1;
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some(options) = self.options.take() else { return };
        let _op = stall::op("startup");
        nwtrace::mark("new.enter");
        log_monitors(event_loop);
        logging::stage("starting the browser (accounts, settings, window)");
        match Browser::new(event_loop, options) {
            Ok(browser) => {
                nwtrace::mark("new.done");
                self.windows.push(browser);
            }
            Err(e) => {
                self.error = Some(e);
                event_loop.exit();
            }
        }
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, _cause: winit::event::StartCause) {
        stall::busy();
        // The sign of life the single-instance listener waits for (see `instance`).
        instance::beat();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(index) = self.windows.iter().position(|b| b.has_window(id)) else { return };
        let browser = &mut self.windows[index];
        if browser.is_pip_window(id) {
            browser.pip_window_event(event);
            return;
        }
        if browser.is_doc_pip_window(id) {
            browser.doc_pip_window_event(event);
            return;
        }
        // Late events of a closed PiP window: never the browser window's (its CloseRequested
        // would quit).
        if !browser.is_main_window(id) {
            return;
        }
        match browser.window_event(event) {
            Ok(true) => {}
            Ok(false) => {
                if self.window_wants_exit(event_loop, index) {
                    return;
                }
            }
            Err(e) => {
                self.error = Some(e);
                event_loop.exit();
                return;
            }
        }
        self.open_requested_windows(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            nwtrace::mark_once("loop.first_about_to_wait");
            // The driver drains the engine for every window (`ViewOwners::route`): it goes first.
            if let Some(driver) = self.windows.iter().position(Browser::is_driver)
                && driver != 0
            {
                self.windows.swap(0, driver);
            }
            let mut index = 0;
            while index < self.windows.len() {
                if !self.windows[index].wants_exit() {
                    index += 1;
                } else if self.window_wants_exit(event_loop, index) {
                    return;
                }
            }
            // The earliest wakeup over the windows; `None`: one wants to run again at once.
            let mut until = None;
            let mut poll = false;
            // With several windows each paces its own frames (no window's swapchain wait holds
            // up the others, see `Browser::redraw_at`).
            let several = self.windows.len() > 1;
            for browser in &mut self.windows {
                browser.set_several_windows(several);
                {
                    let _op = stall::op("typing probe");
                    browser.tick_probe();
                }
                {
                    let _op = stall::op("window sync (PiP)");
                    browser.sync_windows(event_loop);
                }
                browser.pump();
                // Sleep until the next frame (requested below; the compositor's frame callback
                // wakes us), input, or Chromium's next work, whichever comes first. After a
                // frame that was skipped (nothing changed, nothing presented) the next one is
                // due a display refresh later instead of at once.
                let plan = frame_rate::wake_plan(
                    std::time::Instant::now(),
                    browser.redraw_at(),
                    browser.next_wakeup(),
                );
                match plan.until {
                    Some(at) => until = Some(until.map_or(at, |u: std::time::Instant| u.min(at))),
                    None => poll = true,
                }
                if plan.redraw {
                    browser.request_redraw();
                }
            }
            let until = until.filter(|_| !poll);
            event_loop.set_control_flow(until.map_or(ControlFlow::Poll, ControlFlow::WaitUntil));
            self.open_requested_windows(event_loop);
        }
        // The loop sleeps now (until the next event, frame or Chromium wakeup).
        stall::idle();
    }
}

/// The monitors the window system reports (a start that dies on a odd display setup shows it).
fn log_monitors(event_loop: &ActiveEventLoop) {
    let monitors: Vec<_> = event_loop.available_monitors().collect();
    tracing::info!(count = monitors.len(), "monitors");
    for (i, m) in monitors.iter().enumerate() {
        let size = m.size();
        let position = m.position();
        tracing::info!(
            "monitor {}: {} {}x{} at {},{} scale {:.2} refresh {} mHz",
            i + 1,
            m.name().unwrap_or_else(|| "<unnamed>".to_owned()),
            size.width,
            size.height,
            position.x,
            position.y,
            m.scale_factor(),
            m.refresh_rate_millihertz().unwrap_or(0),
        );
    }
}

thread_local! {
    /// This thread runs a call whose panic is caught (see [`survive`]).
    static SURVIVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f`, which may panic in code we do not own (a platform adapter): the panic is caught and
/// only logged (no crash report, no dialog), and the result is `None`.
pub(crate) fn survive<R>(f: impl FnOnce() -> R) -> Option<R> {
    let before = SURVIVING.with(|s| s.replace(true));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    SURVIVING.with(|s| s.set(before));
    result.ok()
}

/// A panic is logged with its thread, place and backtrace (tracing, and `last-panic.txt` in the
/// settings directory), so a crash report has something to go on even when stderr is gone.
/// The default hook still runs after it. Panics unwind: the browser's `Drop` saves the session.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A panic of a call that is allowed to fail (see `survive`) is a warning, no crash.
        if SURVIVING.with(std::cell::Cell::get) {
            tracing::warn!("a panic was caught and the start goes on: {info}");
            return;
        }
        let thread = std::thread::current();
        let backtrace = std::backtrace::Backtrace::force_capture();
        let report =
            format!("thread '{}' panicked: {info}\n{backtrace}", thread.name().unwrap_or("<unnamed>"));
        // Into the log file as it is (unbuffered: nothing to flush), whatever the level.
        logging::write_panic(&report);
        if let Ok(bases) = axion_accounts::Bases::discover() {
            // Best effort: the process is already going down.
            let _ = std::fs::create_dir_all(&bases.config);
            let _ = std::fs::write(bases.config.join("last-panic.txt"), &report);
        }
        // The crash report in the profile (`data.crash_reports`), offered at the next start.
        crash_report::write_panic(&report);
        // A panic before the first frame is a start that fails: say so in a dialog.
        logging::report_panic(&format!("{info}"));
        previous(info);
    }));
}

/// `--check-update`: the account's `[updates]` settings, one check, the answer on stdout.
fn check_update_cli(args: &[String]) -> i32 {
    let load = || -> Result<axion_config::Config> {
        let mut accounts = axion_accounts::Accounts::load(
            axion_accounts::Bases::discover()?,
            i64::try_from(update::now()).unwrap_or(0),
        )?;
        let wanted = args.iter().find_map(|a| a.strip_prefix("--account=")).map(str::to_owned);
        let id = accounts.select(wanted.as_deref())?;
        let paths = axion_config::ConfigPaths::in_dir(accounts.paths(&id)?.config);
        Ok(axion_config::load_config(&paths)?)
    };
    match load() {
        Ok(config) => update::check_cli(&config),
        Err(e) => {
            tracing::error!("could not read the settings: {e:#}");
            1
        }
    }
}

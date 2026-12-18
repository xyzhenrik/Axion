//! The part of a browser start that belongs to the whole process (one account), as opposed to
//! one window: [`Process::start`] builds it, [`Browser::open`](super::Browser) builds a window
//! on it. `Browser::new` is `Process::start` followed by `Browser::open`, one window as before.
//!
//! Steps 1 and 2 of "one process per account, windows inside it"
//! (docs/macos/multi-window-plan.md): `Process::start` returns the [`Process`], which lives for
//! the whole run behind an `Rc` (`Browser::process`), and a one-shot [`Startup`] for the first
//! window. Every window holds handles to the process state under the `Browser` field names the
//! code always used (`self.engine` is a [`WindowEngine`], `self.store` a `StoreHandle`,
//! `self.downloads` a `Shared<Downloads>` ...; see `shared.rs`), keeps its own copy of the
//! settings that the process's `ConfigHub` keeps in step (`config_hub.rs`), and the process's own
//! work runs from one window, the driver, until the `App` loop takes it (`process_work.rs`).
//!
//! # The contract for steps 2-4
//!
//! **Process state** (one per account process; built here, shared by every window):
//! the accounts file and the selected account, the config paths, the loaded `Config` (each
//! window will keep a copy; the process is the single writer), the keymap and the config file
//! watcher, the single-instance claim and its inbox (`single`, the `launches` field), the wgpu
//! instance, adapter, device and queue, the hardware status, the profile, the store (SQLite) and its list/suggest workers, muted sites, Shields,
//! Safe Browsing, the HTTPS-first state, downloads, extensions, the engine (`CefEngine`: CEF
//! initialize, request policy, network route, download options, page script), the privacy
//! network (`net`), the vault (`passwords`), the media service and the internal-page hub with
//! its process monitor, the
//! updater and its first check time, MPRIS, the memory monitor, passkeys, the exchanger, folder
//! sync, the importer and the default-browser check.
//!
//! **Window state** (built by `Browser::open`): the winit window, its wgpu surface and
//! configuration, the compositor, the old `axion-ui` tree and chrome, the kit host, the tab sets
//! (`tabs`, `parked`), selection, popovers, sheets, panels, drags, pointer and keyboard state,
//! frame pacing, captures and probes, and the per-window texture caches.
//!
//! **Shared later** (built by `Browser::open` because they are tied to the window's UI or its
//! light/dark, but they hold account data every window must see the same way): favicons, site
//! permissions, the playlist, site zoom, avatars, the desktop theme watcher, the clipboard. The
//! start page and the reader are split already: their services (`home_service`,
//! `translation_models` and the engine's chain of internal pages) are the process's, their UI
//! state the window's. Per-view state (page colours, page IME, autofill forms,
//! page dialogs) follows its view when step 3 moves views between windows. The full field list
//! is in docs/macos/multi-window-plan.md, "Step 2 done".
//!
//! Deviation from the plan's step list: the **first window's** winit window and surface are
//! made here, in the middle of the process start, and handed to `Browser::open` in
//! [`FirstWindow`]. The code requires it: the GPU adapter is picked for that surface
//! (`gpu::init`), the swapchain format chosen from it feeds the compositor, and CEF's maximum
//! frame rate is the window's monitor refresh (`page_frame_rate`). Later windows make their own
//! window and surface on the process's device.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use axion_accounts::{Accounts, Bases};
use axion_config::{Config, ConfigPaths, ConfigWatcher, Keymap};
use axion_engine::Engine;
use axion_engine::cef::{CefEngine, CefOptions};
use axion_tabs::MemoryMonitor;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use super::config_hub::ConfigHub;
use super::shared::{Handle, Shared, StoreHandle, ViewOwners};
use super::window_engine::WindowEngine;
use super::{
    DEFAULT_WINDOW_SIZE, Forwarded, Options, bridge_secret, default_browser, focus_allowed, frame,
    load_keymap, migrate_keymap, page_frame_rate, page_script, place_on_monitor, restored_placement,
    tabgroups, transparent_windows, unix_now,
};
use crate::downloads::Downloads;
use crate::extensions::Extensions;
use crate::import::Importer;
use crate::mpris::Mpris;
use crate::passwords::Passwords;
use crate::perf_log::PerfLog;
use crate::private::PrivateLock;
use crate::shields::ShieldsState;
use crate::update::Updater;

/// The first window's native window and surface, made during the process start (see the
/// module docs) and taken over by `Browser::open`.
pub(super) struct FirstWindow {
    pub(super) window: Arc<Window>,
    pub(super) surface: wgpu::Surface<'static>,
    pub(super) surface_config: wgpu::SurfaceConfiguration,
    /// The swapchain format (the compositor draws in it).
    pub(super) format: wgpu::TextureFormat,
    pub(super) surface_alpha: axion_compositor::SurfaceAlpha,
    /// The swapchain's present mode as configured, for the perf log.
    pub(super) present_mode: String,
    pub(super) perf_log: Option<PerfLog>,
    /// What `window.toml` held at the start, and whether the window's place, panels and
    /// fullscreen are restored from it.
    pub(super) saved_window: axion_config::WindowState,
    pub(super) restore: bool,
    /// Screen reader support (`crate::a11y`), when on.
    pub(super) access: Option<crate::a11y::WindowAccess>,
}

/// The process state that lives for the whole run (one per account process): every window
/// holds handles to it (`Browser::process` and the fields of the same names). See the module
/// docs for the classification.
pub(crate) struct Process {
    /// When the first automatic update check runs (a moment after the start; none when not
    /// due); taken by the window that runs it.
    pub(super) update_check_at: Cell<Option<Instant>>,
    /// The account this process shows (switching accounts relaunches).
    pub(super) account_id: String,
    /// The settings: the process is their single writer; each window applies its copy's
    /// changes through it (see `config_hub.rs`).
    pub(super) config_hub: ConfigHub,
    /// The single-instance claim's inbox (`Browser::launches`): taken out by `main` at quit.
    pub(super) launches: Shared<Option<crate::instance::Inbox>>,
    /// The GPU every window draws with (one device, one queue).
    pub(super) instance: wgpu::Instance,
    pub(super) adapter: wgpu::Adapter,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    /// The account's profile directory (Chromium's too).
    pub(super) profile: PathBuf,
    /// HTTPS-first: the sites that fell back to HTTP (shared with the request policy).
    pub(super) https_state: crate::interstitial::HttpsState,
    /// The start page's service (`axion://home`): every window's `HomePage` updates it.
    pub(super) home_service: Arc<crate::home::HomeService>,
    /// The translation models on disk (the reader's engine page serves them).
    pub(super) translation_models: axion_translate::models::ModelStore,
    /// The engine (one Chromium per account); windows reach it through a `WindowEngine`.
    pub(super) engine: Shared<CefEngine>,
    /// Which window owns each view.
    pub(super) views: Rc<ViewOwners>,
    /// The session's window list, the one tab planner, the media controls' window and the
    /// link window (see `process_windows.rs`).
    pub(super) windows: super::process_windows::ProcessWindows,
    /// The desktop's light/dark preference, followed once for every window (a new window
    /// knows it at once: its first frame has the right scheme).
    pub(super) desktop_theme: std::cell::OnceCell<crate::desktop::DesktopTheme>,
    // The services every window uses, under the names of the `Browser` fields that hold the
    // window's handles to them (their docs are there).
    pub(super) store: StoreHandle,
    pub(super) list_worker: Option<crate::list_worker::ListPort>,
    pub(super) suggest_worker: Option<crate::suggest_worker::SuggestPort>,
    pub(super) muted_sites: Shared<std::collections::HashSet<String>>,
    /// The sites' permission decisions and the tabs' permission state (every window's
    /// `PermissionsUi::model`), and the sites' page zoom.
    pub(super) site_permissions: Shared<crate::permissions::SitePermissions>,
    pub(super) site_zoom: Shared<crate::zoom::SiteZoom>,
    /// Bumped whenever a window re-reads the sites' own settings (Settings' rows): the other
    /// windows read them again (`SitePrefs::rows`).
    pub(super) site_rows: Cell<u64>,
    /// Bumped whenever a window changed the bookmarks: every window's start page reads its
    /// bookmark tiles again (`Browser::bookmarks_seen`).
    pub(super) bookmarks_generation: Cell<u64>,
    pub(super) shields: Handle<ShieldsState>,
    pub(super) safe: Arc<axion_safebrowsing::SafeBrowsing>,
    pub(super) downloads: Shared<Downloads>,
    pub(super) extensions: Shared<Extensions>,
    pub(super) net: Shared<crate::network::NetworkState>,
    pub(super) passwords: Shared<Passwords>,
    pub(super) passkeys: Shared<crate::passkeys::Passkeys>,
    pub(super) updater: Shared<Updater>,
    pub(super) importer: Shared<Importer>,
    pub(super) exchanger: Shared<crate::exchange::Exchanger>,
    pub(super) sync: Shared<crate::sync::SyncRunner>,
    pub(super) default_browser: Shared<default_browser::DefaultBrowser>,
    pub(super) accounts: Shared<Accounts>,
    pub(super) mpris: Option<Shared<Mpris>>,
    pub(super) memory: Handle<MemoryMonitor>,
    pub(super) gpu_watch: Handle<axion_tabs::GpuWatch>,
    pub(super) internal: Shared<crate::internal::State>,
    pub(super) hardware_status: Shared<crate::hardware::Status>,
    pub(super) media_service: Arc<crate::media_view::MediaService>,
}

/// What a process start hands to its first window once (`Browser::open` takes it apart):
/// the first window's native window and surface, and the state that is not shared by handle
/// yet. The field names are those of the `Browser` fields they end up in (or of the locals
/// `Browser::new` used for them).
pub(super) struct Startup {
    /// Whether `accounts.toml` and the account's `config.toml` existed before this start
    /// (the welcome tour shows on a first start).
    pub(super) accounts_file: bool,
    pub(super) config_file: bool,
    /// The shortcuts of the settings as loaded (a later window loads its own).
    pub(super) keymap: Keymap,
    pub(super) first_window: FirstWindow,
}

/// `logging.chromium_level` as the engine's setting.
fn chromium_log_level(level: axion_config::ChromiumLogLevel) -> axion_engine::cef::ChromiumLogLevel {
    use axion_config::ChromiumLogLevel as Config;
    use axion_engine::cef::ChromiumLogLevel as Engine;
    match level {
        Config::Verbose => Engine::Verbose,
        Config::Info => Engine::Info,
        Config::Warning => Engine::Warning,
        Config::Error => Engine::Error,
        Config::Fatal => Engine::Fatal,
        Config::Disabled => Engine::Disabled,
    }
}

/// Chromium found `profile` held by another process: offers to end it and starts Axion again
/// (Chromium cannot be started twice in one process). The error to end this start with:
/// [`Forwarded`] (quiet) once the new start is on its way or the user said no.
fn profile_in_use(profile: &std::path::Path) -> anyhow::Error {
    let holders = crate::stale::profile_holders(profile);
    tracing::warn!(?holders, profile = %profile.display(), "the profile is held by another process");
    match crate::stale::end(holders.first().copied(), crate::stale::Why::HoldsProfile) {
        crate::stale::Outcome::Ended => {
            crate::instance::forget(profile);
            let started = std::env::current_exe()
                .and_then(|exe| std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn());
            match started {
                Ok(child) => {
                    tracing::info!(
                        pid = child.id(),
                        "started Axion again after ending the process in the way"
                    );
                    Forwarded.into()
                }
                Err(e) => {
                    anyhow::anyhow!("the process in the way was ended, but starting Axion again failed: {e}")
                }
            }
        }
        crate::stale::Outcome::Declined => Forwarded.into(),
        crate::stale::Outcome::Failed(message) => anyhow::anyhow!(message),
    }
}

impl Process {
    /// The process start, in the order `Browser::new` always did it: accounts and config, the
    /// single-instance claim, keymap and watcher, the first window and the GPU, the store and its
    /// workers, Shields, Safe Browsing, downloads, extensions, CEF, the request policy, the
    /// network route, the page script; then the vault, media service, internal pages' hub, the
    /// updater and the other services (these came later, between the window's
    /// UI pieces, before the split: their order among themselves is kept).
    ///
    /// A launch on a profile another Axion holds hands its URLs over and returns [`Forwarded`].
    pub(super) fn start(event_loop: &ActiveEventLoop, options: &mut Options) -> Result<(Self, Startup)> {
        let bases = Bases::discover()?;
        let accounts_file = bases.config.join(axion_accounts::ACCOUNTS_FILE).exists();
        let mut accounts = Accounts::load(bases, unix_now())?;
        let account_id = accounts.select(options.account.as_deref())?;
        let account_paths = accounts.paths(&account_id)?;
        let account_name = accounts.get(&account_id).map(|a| a.name.clone()).unwrap_or_default();
        tracing::info!(account = %account_id, profile = %account_paths.profile.display(), "opening account");
        let paths = ConfigPaths::in_dir(account_paths.config.clone());
        let config_file = paths.config.exists();
        crate::nwtrace::mark("new.accounts_loaded");
        let mut config = axion_config::load_config(&paths).unwrap_or_else(|e| {
            tracing::error!("{e}; using defaults");
            Config::default()
        });
        crate::nwtrace::mark("new.config_loaded");
        // `[logging]`: the log level, size limits and the minidump switch of this account.
        crate::logging::apply_config(&config.logging);
        crate::logging::stage("accounts and settings loaded");
        // A launch that asks for a window (`--new-window`, the desktop's New Window action,
        // `--private-window`) is a request to the running Axion, which opens the window in its
        // process. With no Axion running on the account it is the first window (a private one
        // stays private: the account's session is neither restored nor written by it).
        let window_request = (options.new_window || options.private_window) && config.general.single_instance;
        if window_request {
            tracing::info!("a window was asked for: the running Axion opens it in its process");
        }
        tracing::info!(pid = std::process::id(), private = options.private_window, "instance role");
        // One Axion per account: a launch on an open profile hands its URLs over and ends here,
        // before it makes a window (and before Chromium could answer with a window of its own).
        let single = if config.general.single_instance {
            let request = crate::instance::Request {
                urls: options.urls.clone(),
                focus: focus_allowed(),
                new_window: window_request
                    || config.general.launch_new_window
                    || (options.urls.is_empty() && config.general.launch_empty_new_window),
                private: window_request && options.private_window,
                token: crate::instance::Request::token_from_env(),
            };
            // A second round only after an unresponsive Axion was ended.
            let mut ended_one = false;
            loop {
                match crate::instance::claim(&account_paths.profile, &request, options.waker.clone()) {
                    Ok(crate::instance::Claim::Primary(inbox)) => {
                        if let Some(pid) = crate::instance::profile_holder(&account_paths.profile) {
                            tracing::warn!(
                                pid,
                                "another Axion holds this profile but did not answer on the instance socket \
                                 (started with another XDG_RUNTIME_DIR?): Chromium will hand this launch to it"
                            );
                        }
                        break Some(inbox);
                    }
                    Ok(crate::instance::Claim::Forwarded) => {
                        // Whether the launcher gave a token decides how the window can come to the
                        // front on Wayland (see `platform::activation`).
                        tracing::info!(
                            activation_token = request.token.is_some(),
                            "Axion is already open on this profile; the URLs went to its window"
                        );
                        return Err(Forwarded.into());
                    }
                    // The running Axion hangs: before, every launch handed its URLs to it and
                    // ended without a word. Offer to end it, then take its place.
                    Ok(crate::instance::Claim::Unresponsive { pid }) if !ended_one => {
                        match crate::stale::end(pid, crate::stale::Why::NotResponding) {
                            crate::stale::Outcome::Ended => {
                                ended_one = true;
                                crate::instance::forget(&account_paths.profile);
                            }
                            crate::stale::Outcome::Declined => return Err(Forwarded.into()),
                            crate::stale::Outcome::Failed(message) => anyhow::bail!(message),
                        }
                    }
                    Ok(crate::instance::Claim::Unresponsive { pid }) => {
                        anyhow::bail!(
                            "another Axion on this profile (process {pid:?}) still does not respond after the \
                             unresponsive one was ended"
                        );
                    }
                    Err(e) => {
                        tracing::warn!("single instance unavailable: {e}");
                        break None;
                    }
                }
            }
        } else {
            None
        };
        crate::nwtrace::mark("new.instance_claimed");
        crate::logging::stage("single-instance claim done");
        crate::locale::apply(config.general.language);
        migrate_keymap(&paths, &mut config);
        let keymap = load_keymap(&config);
        let watcher = ConfigWatcher::new(&paths)
            .inspect_err(|e| tracing::warn!("live config reload unavailable: {e}"))
            .ok();

        crate::nwtrace::mark("new.keymap_watcher");
        // Wayland shows the icon of `axion.desktop` (matched by the app id below): make sure a
        // current one exists before the window does (not for capture runs: they are test runs).
        crate::desktop_integration::ensure(config.general.desktop_integration && options.capture.is_none());
        crate::nwtrace::mark("new.desktop_integration");
        // Where the window was last time (not for runs that name a size or place, nor captures).
        let saved_window = axion_config::WindowState::load(&account_paths.profile);
        let restore = config.window.restore_geometry
            && options.capture.is_none()
            && options.size.is_none()
            && options.position.is_none()
            && !options.maximized;
        let placement =
            if restore { restored_placement(event_loop, &saved_window, &config.window) } else { None };
        let min_size = crate::window_frame::min_inner_size(&config.window);
        let size = options.size.or(placement.as_ref().map(|p| p.size)).unwrap_or(DEFAULT_WINDOW_SIZE);
        let size = (size.0.max(min_size.0), size.1.max(min_size.1));
        tracing::info!(?size, restored = ?placement.as_ref().map(|p| p.position), maximized = saved_window.maximized, "opening the window");
        let mut attributes = Window::default_attributes()
            .with_title("Axion")
            .with_inner_size(winit::dpi::LogicalSize::<f64>::from(size))
            .with_min_inner_size(winit::dpi::LogicalSize::new(min_size.0, min_size.1))
            // Custom decorations: no title bar from the desktop (Axion draws the window buttons)
            // and a transparent window, so the corners can be rounded.
            .with_decorations(config.window.decorations != axion_config::WindowDecorations::Custom)
            // (Wayland only: an X11 window with an alpha visual but an opaque surface can come up
            // see-through, and X11 has no surface alpha to round the corners with anyway.)
            .with_transparent(
                config.window.decorations == axion_config::WindowDecorations::Custom
                    && transparent_windows(event_loop),
            )
            // Test runs (`--capture`, `AXION_NO_FOCUS=1`) must not steal the focus from the user.
            .with_active(options.capture.is_none() && std::env::var_os("AXION_NO_FOCUS").is_none());
        if let Some((x, y)) = placement.as_ref().and_then(|p| p.position) {
            attributes = attributes.with_position(winit::dpi::PhysicalPosition::new(x, y));
        }
        // Wayland app id / X11 class: matches `axion.desktop`, so the shell shows our icon.
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland as _;
            attributes.with_name("axion", "axion")
        };
        #[cfg(windows)]
        let attributes = crate::platform::windows::frame_attributes(
            attributes,
            config.window.decorations == axion_config::WindowDecorations::Custom,
        );
        let show = crate::a11y::plan_for(
            event_loop,
            &config,
            options.maximized || (restore && saved_window.maximized),
        );
        let attributes = crate::a11y::attributes(attributes, show);
        let attributes = crate::app_icon::with_icon(
            attributes,
            crate::app_icon::Variant::startup(config.appearance.app_icon),
        );
        crate::logging::test_fail("window")?;
        let window = Arc::new(event_loop.create_window(attributes).context("creating the browser window")?);
        crate::nwtrace::mark("new.window_created");
        crate::logging::stage("window created");
        #[cfg(windows)]
        crate::platform::windows::install_frame_hook(
            &window,
            config.window.decorations == axion_config::WindowDecorations::Custom,
        );
        // Screen readers: the adapter is attached before the window shows (`reveal` shows it).
        let access = crate::a11y::attach(event_loop, &window, &config);

        match options.position {
            Some((x, y)) => window.set_outer_position(winit::dpi::PhysicalPosition::new(x, y)),
            None if placement.as_ref().is_some_and(|p| p.position.is_some()) => {}
            None => place_on_monitor(event_loop, &window),
        }
        #[cfg(windows)]
        // (A remembered place is already fitted to its monitor's work area.)
        if options.position.is_none()
            && placement.as_ref().is_none_or(|p| p.position.is_none())
            && std::env::var_os("AXION_MONITOR").is_none()
        {
            crate::platform::windows::fit_to_work_area(&window);
        }
        crate::a11y::reveal(&window, show);
        // Test runs go straight to the taskbar: neither focus nor a visible window for the user.
        if options.capture.is_some() || std::env::var_os("AXION_NO_FOCUS").is_some() {
            minimize_test_window(&window);
        }
        let hardware_env = crate::hardware::Overrides::from_env();
        let adapter_choice = crate::hardware::adapter_choice(&config.hardware, &hardware_env);
        crate::logging::test_fail("gpu")?;
        let (instance, surface, adapter, device, queue) =
            crate::gpu::init(event_loop, &window, &adapter_choice)
                .context("starting the graphics (GPU) for the window")?;
        crate::nwtrace::mark("new.gpu_init");
        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        // Pages arrive as 8-bit sRGB-encoded BGRA and the compositor blends in that space, so
        // the swapchain must not re-encode: prefer a non-sRGB format.
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
        let (alpha_mode, surface_alpha) = frame::pick_alpha_mode(
            &caps.alpha_modes,
            config.window.decorations == axion_config::WindowDecorations::Custom,
        );
        tracing::info!(modes = ?caps.alpha_modes, chosen = ?alpha_mode, rounded = surface_alpha != axion_compositor::SurfaceAlpha::Opaque, "surface alpha");
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &surface_config);
        tracing::info!(
            format = ?format,
            size = ?(surface_config.width, surface_config.height),
            alpha = ?alpha_mode,
            present_mode = ?surface_config.present_mode,
            "surface configured"
        );
        crate::logging::stage("surface configured");
        // `AutoVsync` is what wgpu turns into FifoRelaxed where the surface has it, else Fifo.
        crate::nwtrace::mark("new.surface_configured");
        let present_mode = match surface_config.present_mode {
            wgpu::PresentMode::AutoVsync if caps.present_modes.contains(&wgpu::PresentMode::FifoRelaxed) => {
                "FifoRelaxed".to_owned()
            }
            wgpu::PresentMode::AutoVsync => "Fifo".to_owned(),
            mode => format!("{mode:?}"),
        };
        let mut perf_log = PerfLog::from_env();
        if let Some(log) = &mut perf_log {
            log.enable_gpu_timer(&device, &queue);
            tracing::info!(modes = ?caps.present_modes, chosen = %present_mode, "perf log on: present modes");
        }

        let info = adapter.get_info();
        crate::nwtrace::mark("new.perf_log");
        let can_import = adapter.features().contains(axion_engine::cef::required_features());
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        // Zero-copy import is only verified on NVIDIA's driver so far. On RADV (AMD) it
        // currently triggers a GPU memory fault and context loss, so other drivers use
        // software paint until that is understood (see plan.md, Phase 0 follow-ups).
        // Under X11/XWayland Chromium has no GBM device for shared buffers at all.
        // `hardware::frame_mode` holds the rule (and the setting and AXION_OSR on top).
        let (frame_mode, frames_source) = crate::hardware::frame_mode(
            &config.hardware,
            &hardware_env,
            crate::hardware::Session { vendor: info.vendor, wayland, can_import },
        );
        let accelerated = frame_mode == crate::hardware::FrameMode::Gpu;
        let hardware_status = crate::hardware::Status {
            adapters: crate::gpu::adapters(&instance),
            in_use: crate::hardware::AdapterLine::of(&info),
            frames: frame_mode,
            frames_source,
            video_decoding: crate::hardware::video_decoding(&config),
            cef_version: axion_engine::cef::cef_version(),
            wayland,
            env: hardware_env,
            startup: crate::hardware::Startup::of(&config),
        };
        crate::nwtrace::mark("new.hardware_status");
        if !accelerated {
            tracing::info!(driver = %info.driver, "using software paint for pages (set AXION_OSR=gpu to force GPU sharing)");
        }
        let profile = account_paths.profile;
        crate::crash_report::configure(&profile, config.data.crash_reports, config.data.crash_reports_keep);
        // What the window-per-process path of older versions left in the profile.
        crate::instance::remove_old_window_dirs(&profile);
        // (A file another process holds is waited for only `data.db_busy_timeout_ms`; when it
        // still cannot be opened the session is not touched, see `session_guard`.)
        let store = axion_store::Store::open_with_busy_timeout(
            &profile.join("axion.sqlite"),
            Duration::from_millis(u64::from(config.data.db_busy_timeout_ms)),
        )
        .inspect_err(|e| tracing::error!("history unavailable: {e}"))
        .ok();
        if let Some(store) = &store
            && let Err(e) =
                store.set_busy_timeout(Duration::from_millis(u64::from(config.data.db_busy_timeout_ms)))
        {
            tracing::warn!("setting the database timeout failed: {e}");
        }
        crate::nwtrace::mark("new.store_open");
        let store_path = store.as_ref().map(|_| profile.join("axion.sqlite"));
        let list_worker = store_path.clone().map(|path| {
            crate::list_worker::ListWorker::spawn(
                path,
                Duration::from_millis(u64::from(config.data.db_busy_timeout_ms)),
                options.waker.clone(),
            )
        });
        let suggest_worker = store_path.clone().map(|path| {
            crate::suggest_worker::SuggestWorker::spawn(
                path,
                Duration::from_millis(u64::from(config.data.db_busy_timeout_ms)),
                options.waker.clone(),
            )
        });
        crate::nwtrace::mark("new.workers");
        PrivateLock::drop_old_password(store.as_ref());
        let muted_sites = tabgroups::load_muted_sites(store.as_ref());
        let site_permissions = super::permissions::load_site_permissions(store.as_ref());
        let site_zoom = crate::zoom::SiteZoom::load(store.as_ref());
        crate::nwtrace::mark("new.muted_sites");
        let shields = ShieldsState::new(&profile, &config, store.as_ref());
        crate::nwtrace::mark("new.shields");
        let safe = axion_safebrowsing::SafeBrowsing::new(
            profile.join("safe-browsing"),
            crate::safe_browsing::settings(&config),
        );
        let downloads = Downloads::new(profile.clone());
        let extensions = Extensions::new(&profile, store.as_ref(), &config.extensions);
        crate::nwtrace::mark("new.extensions");
        let vault_path = profile.join("vault.sqlite");
        // Chromium reads its custom dictionary when it starts: from Axion's own list.
        crate::spellcheck::write_custom_dictionary(&profile, &config.preferences.languages.custom_words);
        crate::logging::test_fail("cef")?;
        crate::logging::stage("starting Chromium (CEF)");
        let engine = CefEngine::new(
            device.clone(),
            queue.clone(),
            CefOptions {
                profile_dir: profile.clone(),
                // Chromium's own log: a file that exists where there is no stderr (Windows).
                log_file: crate::logging::chromium_log_path(),
                log_level: chromium_log_level(config.logging.chromium_level),
                accelerated,
                render_node: if std::env::var_os("AXION_NO_RENDER_NODE").is_some()
                    || !crate::hardware::pin_render_node(&config.hardware)
                {
                    None
                } else {
                    axion_engine::cef::render_node_for(info.vendor, info.device)
                },
                no_sandbox: std::env::var_os("AXION_NO_SANDBOX").is_some()
                    || (cfg!(windows) && !config.hardware.windows_sandbox),
                max_frame_rate: page_frame_rate(&config, &window),
                frame_settle: Duration::from_secs_f32(
                    std::env::var("AXION_FRAME_SETTLE_MS")
                        .ok()
                        .and_then(|v| v.parse::<f32>().ok())
                        .unwrap_or(config.tabs.gpu_frame_settle_ms)
                        .max(0.0)
                        / 1000.0,
                ),
                partial_uploads: config.hardware.partial_page_uploads,
                hardware_video_decoding: crate::hardware::video_decoding(&config),
                drm: axion_engine::drm::DrmOptions {
                    auto_register: config.media.widevine_auto_register,
                    path: Some(config.media.widevine_path.trim())
                        .filter(|p| !p.is_empty())
                        .map(std::path::PathBuf::from),
                },
                extra_switches: {
                    let mut switches = crate::hardware::chromium_switches(&config.hardware);
                    switches.extend(crate::network::startup_switches(&config.network));
                    switches.extend(crate::settings::startup_switches(&config.preferences));
                    switches.extend(axion_config::flag_switches(&config.internal));
                    switches
                },
                extensions_enabled: config.extensions.enabled,
                load_extensions: extensions.load_dirs(),
                block_web_store: !config.extensions.web_store,
                waker: options.waker.clone(),
                real_popups: config.tabs.popups_keep_opener,
                page_copy: match config.clipboard.page_copy {
                    axion_config::PageCopy::Auto => axion_engine::PageCopyMode::Auto,
                    axion_config::PageCopy::Always => axion_engine::PageCopyMode::Always,
                    axion_config::PageCopy::Never => axion_engine::PageCopyMode::Never,
                },
                max_page_copy_bytes: config.clipboard.max_page_copy_kb as usize * 1024,
                page_read_wait_ms: config.clipboard.page_read_wait_ms,
                page_read_ask_ms: config.clipboard.page_read_ask_ms,

                on_relaunch: single.as_ref().map(|inbox| {
                    let push = inbox.pusher(options.waker.clone());
                    axion_engine::cef::RelaunchHandler::new(move |urls| {
                        push(crate::instance::Request { urls, focus: true, ..Default::default() });
                    })
                }),
            },
        );
        let mut engine = match engine {
            Ok(engine) => engine,
            // A Chromium of an earlier Axion on this profile took the launch over: it shows it.
            Err(axion_engine::EngineError::HandedOver) => {
                tracing::info!("another Axion on this profile took the launch over (through Chromium)");
                return Err(Forwarded.into());
            }
            // A process that is not this Axion's instance holds the profile (stuck in its
            // shutdown, or its instance socket is gone): Chromium cannot start here.
            Err(axion_engine::EngineError::ProfileInUse) => {
                // Our claim goes first, so the next start can take the socket.
                drop(single);
                return Err(profile_in_use(&profile));
            }
            Err(e) => return Err(anyhow::Error::new(e).context("starting Chromium (CEF)")),
        };
        crate::nwtrace::mark("new.cef_init");
        crate::logging::stage("Chromium ready");
        let https_state = crate::interstitial::HttpsState::new(
            config.security.https_mode,
            Duration::from_secs(u64::from(config.security.https_fallback_minutes) * 60),
        );
        engine.set_request_policy(Some(Arc::new(crate::safe_browsing::SafePolicy {
            inner: Arc::new(crate::interstitial::UpgradePolicy {
                inner: shields.policy(),
                state: https_state.clone(),
            }),
            safe: Arc::clone(&safe),
        })));
        // The privacy network: every request waits for the route, never goes around it.
        let mut net = crate::network::NetworkState::new(&config, &profile);
        net.start_default_route(&config);
        net.apply_to_engine(&mut engine, &config);
        crate::nwtrace::mark("new.network");
        engine.set_download_options(Downloads::options(&config));
        engine.set_restore_options(crate::lifecycle::restore_options(&config));
        Downloads::prune(store.as_ref(), &config, unix_now());
        // What the last quit should have removed, in case it didn't get to (a crash).
        Downloads::on_quit(store.as_ref(), &config, &mut engine);
        engine.set_page_script(Some(page_script(&config, &extensions.ids())));

        crate::nwtrace::mark("new.downloads_page_script");
        // (Moved here from between the window's UI pieces: the vault.)
        // The vault's second key factor: this device's key (TPM-sealed or a private file in
        // the user's data directory, never in the profile).
        let device_key: std::sync::Arc<dyn axion_vault::DeviceKey> =
            match axion_vault::SystemDeviceKey::system() {
                Ok(key) => std::sync::Arc::new(key),
                Err(e) => {
                    tracing::error!("no device key: {e}");
                    std::sync::Arc::new(axion_vault::device::NoDeviceKey)
                }
            };
        let passwords = Passwords::new(&vault_path, device_key, &account_name);
        crate::nwtrace::mark("new.vault");
        // (Moved here: the media service and the internal pages' hub. The chain of internal
        // pages is given to the engine by `Browser::open`: it holds the start page's and the
        // reader's services, which are still built with the window.)
        let media_service = Arc::new(crate::media_view::MediaService::default());
        media_service.set_bridge(axion_media::bridge_script(
            &bridge_secret(),
            &axion_media::BridgeOptions {
                own_fullscreen: false,
                trusted_sites: Vec::new(),
                ignored_sites: config.media.ignored_media_sites.clone(),
                keep_seconds: config.media.now_playing_keep_seconds,
                detect_previews: config.media.detect_previews,
                preview_max_width: config.media.preview_max_width,
                page_pip: config.media.page_pip,
                document_pip: config.media.document_pip,
            },
        ));
        let internal = crate::internal::State::new(&config);
        // (Moved here from `Browser::open`: the start page's service, the translation models
        // and the chain of internal pages, given to the engine once per process.)
        let migrated = crate::home::HomePage::migrate_legacy(&profile, &mut config);
        let home_service = crate::home::HomeService::new(Some(profile.join("favicons")));
        let translation_models = axion_translate::models::ModelStore::new(profile.join("translations"));
        engine.set_internal_pages(Some(Arc::new(crate::media_view::Chain(vec![
            internal.hub.clone(),
            home_service.clone(),
            media_service.clone(),
            Arc::new(crate::network::NetworkPages),
            Arc::new(crate::media_view::TranslatePages(axion_translate::helper::HelperService::new(
                translation_models.clone(),
            ))),
        ]))));
        crate::nwtrace::mark("new.internal_pages");
        // (Moved here: the first update check's time.)
        let update_check_at = axion_update::auto_check_due(&config.updates, &axion_update::SystemClock)
            .then(|| Instant::now() + Duration::from_secs(u64::from(config.updates.startup_delay_seconds)));
        // (Moved here from the `Browser` literal, in its order: the services built there.)
        let updater = Updater::new();
        let mpris = if config.media.desktop_integration { Mpris::start(&window) } else { None };
        let memory =
            MemoryMonitor::start(Duration::from_secs_f32(config.tabs.check_interval_seconds.max(0.5)));
        let gpu_watch = axion_tabs::GpuWatch::start(Duration::from_millis(u64::from(
            config.hardware.gpu_watch_interval_ms,
        )));
        let passkeys = crate::passkeys::Passkeys::new(crate::passkeys::bridge_key().to_owned());
        let exchanger = crate::exchange::Exchanger::new(store_path.clone(), Some(profile.join("favicons")));
        let sync = crate::sync::SyncRunner::new(&profile, store_path.clone());
        let importer = Importer::new(store_path, Some(profile.join("favicons")));
        let default_browser = default_browser::DefaultBrowser::new();
        let process = Self {
            update_check_at: Cell::new(update_check_at),
            home_service,
            translation_models,
            account_id,
            config_hub: ConfigHub::new(Handle::new(paths), config, watcher),
            launches: Shared::new("launches", single),
            instance,
            adapter,
            device,
            queue,
            profile,
            https_state,
            engine: Shared::new("engine", engine),
            views: Rc::default(),
            windows: Default::default(),
            desktop_theme: std::cell::OnceCell::new(),
            store: StoreHandle::new(store),
            list_worker: list_worker.map(crate::list_worker::ListPort::new),
            suggest_worker: suggest_worker.map(crate::suggest_worker::SuggestPort::new),
            muted_sites: Shared::new("muted_sites", muted_sites),
            site_permissions: Shared::new("site_permissions", site_permissions),
            site_zoom: Shared::new("site_zoom", site_zoom),
            site_rows: Cell::new(0),
            bookmarks_generation: Cell::new(0),
            shields: Handle::new(shields),
            safe,
            downloads: Shared::new("downloads", downloads),
            extensions: Shared::new("extensions", extensions),
            net: Shared::new("net", net),
            passwords: Shared::new("passwords", passwords),
            passkeys: Shared::new("passkeys", passkeys),
            updater: Shared::new("updater", updater),
            importer: Shared::new("importer", importer),
            exchanger: Shared::new("exchanger", exchanger),
            sync: Shared::new("sync", sync),
            default_browser: Shared::new("default_browser", default_browser),
            accounts: Shared::new("accounts", accounts),
            mpris: mpris.map(|m| Shared::new("mpris", m)),
            memory: Handle::new(memory),
            gpu_watch: Handle::new(gpu_watch),
            internal: Shared::new("internal", internal),
            hardware_status: Shared::new("hardware_status", hardware_status),
            media_service,
        };
        let startup = Startup {
            accounts_file,
            config_file,
            keymap,
            first_window: FirstWindow {
                window,
                surface,
                surface_config,
                format,
                surface_alpha,
                present_mode,
                perf_log,
                saved_window,
                restore,
                access,
            },
        };
        if migrated {
            // (Written a moment later by the process's work, as the first window did it.)
            process.config_hub.mark_dirty();
        }
        Ok((process, startup))
    }

    /// Whether no window borrows the process's shared state now (debug assertions).
    pub(super) fn is_free(&self) -> bool {
        self.engine.is_free()
            && self.muted_sites.is_free()
            && self.site_permissions.is_free()
            && self.site_zoom.is_free()
            && self.downloads.is_free()
            && self.extensions.is_free()
            && self.net.is_free()
            && self.passwords.is_free()
            && self.passkeys.is_free()
            && self.updater.is_free()
            && self.importer.is_free()
            && self.exchanger.is_free()
            && self.sync.is_free()
            && self.default_browser.is_free()
            && self.accounts.is_free()
            && self.mpris.as_ref().is_none_or(Shared::is_free)
            && self.internal.is_free()
            && self.hardware_status.is_free()
            && self.launches.is_free()
    }

    /// A new window's handle to the engine.
    pub(super) fn window_engine(&self) -> WindowEngine {
        WindowEngine::new(self.engine.clone(), self.views.new_window(), Rc::clone(&self.views))
    }

    /// The native window and surface of a later window of the process (see `windows.rs`), on the process's GPU: as the first window's in [`Process::start`]
    /// (attributes, app id, decorations, surface format and alpha), with `size` (logical px; the
    /// default size without), placed at `position` (physical px, where the display server lets
    /// a client place windows) or on the monitor test runs ask for.
    pub(super) fn open_window(
        &self,
        event_loop: &ActiveEventLoop,
        config: &Config,
        size: Option<(f64, f64)>,
        position: Option<(i32, i32)>,
        maximized: bool,
        activation: Option<&str>,
    ) -> Result<FirstWindow> {
        let min_size = crate::window_frame::min_inner_size(&config.window);
        let size = size.unwrap_or(DEFAULT_WINDOW_SIZE);
        let size = (size.0.max(min_size.0), size.1.max(min_size.1));
        let test_run = std::env::var_os("AXION_NO_FOCUS").is_some();
        let custom = config.window.decorations == axion_config::WindowDecorations::Custom;
        let mut attributes = Window::default_attributes()
            .with_title("Axion")
            .with_inner_size(winit::dpi::LogicalSize::<f64>::from(size))
            .with_min_inner_size(winit::dpi::LogicalSize::new(min_size.0, min_size.1))
            .with_decorations(!custom)
            .with_transparent(custom && transparent_windows(event_loop))
            .with_active(!test_run);
        if let Some((x, y)) = position {
            attributes = attributes.with_position(winit::dpi::PhysicalPosition::new(x, y));
        }
        #[cfg(target_os = "linux")]
        let mut attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland as _;
            attributes.with_name("axion", "axion")
        };
        // Another app's launch: the window takes the focus with its activation token.
        #[cfg(not(target_os = "linux"))]
        let _ = activation;
        #[cfg(target_os = "linux")]
        if let Some(token) = activation.filter(|_| !test_run) {
            use winit::platform::startup_notify::WindowAttributesExtStartupNotify as _;
            attributes =
                attributes.with_activation_token(winit::window::ActivationToken::from_raw(token.to_owned()));
        }
        #[cfg(windows)]
        let attributes = crate::platform::windows::frame_attributes(attributes, custom);
        let show = crate::a11y::plan_for(event_loop, config, maximized);
        let attributes = crate::a11y::attributes(attributes, show);
        let attributes = crate::app_icon::with_icon(
            attributes,
            crate::app_icon::Variant::startup(config.appearance.app_icon),
        );
        let window = Arc::new(event_loop.create_window(attributes)?);
        crate::nwtrace::mark("inproc.window_created");
        #[cfg(windows)]
        crate::platform::windows::install_frame_hook(&window, custom);
        let access = crate::a11y::attach(event_loop, &window, config);
        if position.is_none() {
            place_on_monitor(event_loop, &window);
            #[cfg(windows)]
            if std::env::var_os("AXION_MONITOR").is_none() {
                crate::platform::windows::fit_to_work_area(&window);
            }
        }
        crate::a11y::reveal(&window, show);
        // Test runs go straight to the taskbar, as the first window does.
        if test_run {
            minimize_test_window(&window);
        }
        let surface = self.instance.create_surface(window.clone())?;
        let inner = window.inner_size();
        let caps = surface.get_capabilities(&self.adapter);
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
        let (alpha_mode, surface_alpha) = frame::pick_alpha_mode(&caps.alpha_modes, custom);
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: inner.width.max(1),
            height: inner.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&self.device, &surface_config);
        crate::nwtrace::mark("inproc.surface_configured");
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::FifoRelaxed) {
            "FifoRelaxed".to_owned()
        } else {
            "Fifo".to_owned()
        };
        // `AXION_PERF_LOG`: every window of the process logs its own line (with its id).
        let mut perf_log = PerfLog::from_env();
        if let Some(log) = &mut perf_log {
            log.enable_gpu_timer(&self.device, &self.queue);
        }
        Ok(FirstWindow {
            window,
            surface,
            surface_config,
            format,
            surface_alpha,
            present_mode,
            perf_log,
            // Its panels start as the account's saved window has them; its place is not saved.
            saved_window: axion_config::WindowState::load(&self.profile),
            restore: false,
            access,
        })
    }
}

/// Sends a test run's window (`--capture`, `AXION_NO_FOCUS`) to the taskbar. Not on Windows: a
/// minimized window there has no client area (the surface shrinks to the taskbar button's size),
/// so the capture would be empty; it stays an inactive window behind the user's.
fn minimize_test_window(window: &Window) {
    if cfg!(windows) {
        return;
    }
    window.set_minimized(true);
}

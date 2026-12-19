//! Chromium backend, via the Chromium Embedded Framework in off-screen rendering mode.
//!
//! Usage: call [`run_subprocess_if_needed`] first thing in `main` (Chromium re-launches the
//! browser binary for its renderer, GPU and utility processes), then create a wgpu device with
//! [`required_features`] and build a [`CefEngine`] on the main thread.

mod accessibility;
mod client;
mod cookies;
mod devtools_call;
mod dialogs;
#[cfg(target_os = "linux")]
mod dmabuf;
#[cfg(not(target_os = "linux"))]
#[path = "dmabuf_stub.rs"]
mod dmabuf;
mod download;
mod drag;
pub mod fetch;
mod flags;
mod gpu;
mod history;
mod input;
mod mediaproxy;
mod netprefs;
mod network;
mod paste;
mod permission;
mod prefs;
mod processes;
mod request;
mod schedule;
mod scheme;
mod settle;
mod snapshot;
mod stats;
mod substitute;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use cef::*;

pub use gpu::render_node_for;
pub use processes::{browser_of_marker, marker, terminate_process};
pub use schedule::{RelaunchHandler, Waker};
pub use stats::Counters;

use crate::{
    ContentKind, ContentValue, DevToolsOptions, DevToolsPanel, DropData, Engine, EngineError, EngineEvent,
    FindRequest, Frame, InputEvent, MediaViewOptions, Modifiers, NavEntry, NavHistory, PasteData,
    PermissionAnswer, PermissionId, PermissionKind, ProxyLogin, ProxySetting, RequestPolicy, RestoreOptions,
    ViewDisplay, ViewId, ViewSize,
};
use client::{
    ClipboardForward, CreatedPopup, FaviconRequest, Shared, ViewContext, ViewFrames, ViewGeometry,
    build_client, favicon_callback,
};
use input::InputState;
use network::Network;
use schedule::{BrowserProcessHandlerBuilder, PumpSchedule};

/// How long a new page waits for its context to accept the proxy settings.
const PROXY_READY_TIMEOUT: Duration = Duration::from_secs(5);
/// How long [`CefEngine::shutdown`] waits for views to close before giving up.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
/// `browser_id` of a view without a page: matches no CEF browser.
const NO_BROWSER: i32 = i32::MIN;
/// Opaque white, ARGB.
const PAGE_BACKGROUND: u32 = 0xFFFF_FFFF;

#[derive(Clone)]
struct ProcessFlags {
    no_sandbox: bool,
    render_node: Option<PathBuf>,
    hardware_video_decoding: bool,
    extensions_enabled: bool,
    /// Unpacked extensions to load (`--load-extension`).
    load_extensions: Vec<PathBuf>,
    /// Chromium switches from the settings (`[hardware]`, see `CefOptions::extra_switches`).
    extra_switches: Vec<(String, Option<String>)>,
    /// The browser process's message pump schedule (`None` in helper processes).
    schedule: Option<Arc<PumpSchedule>>,
}

wrap_app! {
    struct AppBuilder {
        flags: ProcessFlags,
    }

    impl App {
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            let schedule = self.flags.schedule.clone()?;
            Some(BrowserProcessHandlerBuilder::new(schedule))
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(processes::RendererHandlerBuilder::new())
        }

        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            if let Some(registrar) = registrar {
                scheme::register_scheme(registrar);
            }
        }

        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefStringUtf16>,
            command_line: Option<&mut CommandLine>,
        ) {
            // Only the browser process; it forwards relevant switches to its children.
            if process_type.is_some_and(|t| !t.to_string().is_empty()) {
                return;
            }
            let Some(command_line) = command_line else { return };
            command_line.append_switch(Some(&"noerrdialogs".into()));
            command_line.append_switch(Some(&"hide-crash-restore-bubble".into()));
            // Chromium would keep its cookie encryption key in the desktop keyring (KWallet,
            // GNOME Keyring) and pop up the wallet's unlock dialog. Axion has its own vault for
            // passwords, so the key stays in the profile instead.
            command_line.append_switch_with_value(Some(&"password-store".into()), Some(&"basic".into()));
            if self.flags.no_sandbox {
                command_line.append_switch(Some(&"no-sandbox".into()));
            }
            // Without a Wayland display (e.g. forced onto XWayland), Chromium must use X11 too.
            if on_x11() {
                command_line.append_switch_with_value(Some(&"ozone-platform".into()), Some(&"x11".into()));
            }
            // Screen sharing on Wayland goes through the desktop's screen cast portal and
            // PipeWire (the portal shows its own picker), and a shared screen's sound is the
            // PulseAudio (PipeWire) monitor of the output.
            // `PdfUseShowSaveFilePicker`: the PDF viewer saves a PDF with the user's changes (form
            // entries, annotations) through `showSaveFilePicker`, which Axion answers with the
            // desktop's chooser. Without it the viewer asks the extension API's file picker,
            // which dereferences the missing native window of an off-screen tab and crashes.
            let mut features =
                vec!["WebRTCPipeWireCapturer", "PulseaudioLoopbackForScreenShare", "PdfUseShowSaveFilePicker"];
            if self.flags.hardware_video_decoding {
                // VA-API video decoding (Chromium's Linux names for it since M131).
                features.extend(["AcceleratedVideoDecodeLinuxGL", "AcceleratedVideoDecodeLinuxZeroCopyGL"]);
            }
            command_line
                .append_switch_with_value(Some(&"enable-features".into()), Some(&features.join(",").as_str().into()));
            // Windows: Chromium would register its own System Media Transport Controls session
            // (a second "axion.exe" entry in the media flyout) and take the media keys; Axion's
            // own SMTC session (`axion-app`'s `smtc`) is the one that drives the player.
            #[cfg(windows)]
            flags::append_feature_switch(command_line, "disable-features", "HardwareMediaKeyHandling");
            // Test aid only: Chromium's fake camera and microphone (a test pattern and a beep)
            // instead of the real devices, so test runs never record anyone. The permission
            // flow stays the real one.
            if fake_media_devices() {
                tracing::warn!("AXION_FAKE_MEDIA_DEVICES: pages get Chromium's fake camera and microphone");
                command_line.append_switch(Some(&"use-fake-device-for-media-stream".into()));
            }
            for (name, value) in &self.flags.extra_switches {
                if flags::is_feature_list(name) {
                    // The flags page's features join the ones Axion turns on itself.
                    flags::append_feature_switch(command_line, name, value.as_deref().unwrap_or_default());
                    continue;
                }
                match value {
                    Some(value) => command_line
                        .append_switch_with_value(Some(&name.as_str().into()), Some(&value.as_str().into())),
                    None => command_line.append_switch(Some(&name.as_str().into())),
                }
            }
            // Debugging aid: extra Chromium switches, e.g. "autoplay-policy=no-user-gesture-required".
            if let Ok(extra) = std::env::var("AXION_CHROMIUM_SWITCHES") {
                for switch in extra.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    match switch.split_once('=') {
                        Some((name, value)) => command_line
                            .append_switch_with_value(Some(&name.into()), Some(&value.into())),
                        None => command_line.append_switch(Some(&switch.into())),
                    }
                }
            }
            for (name, value) in extension_switches(self.flags.extensions_enabled, &self.flags.load_extensions) {
                match value {
                    Some(value) => {
                        command_line.append_switch_with_value(Some(&name.into()), Some(&value.as_str().into()))
                    }
                    None => command_line.append_switch(Some(&name.into())),
                }
            }
            if let Some(node) = &self.flags.render_node {
                let node = node.to_string_lossy();
                command_line.append_switch_with_value(Some(&"render-node-override".into()), Some(&node.as_ref().into()));
            }
        }
    }
}

/// The Chromium switches for the extension system. Off: the whole system is off (external
/// extensions, e.g. a desktop's browser integration, stay unloaded). On: Chromium runs the
/// extensions Axion installed, loaded unpacked with `--load-extension` (CEF 156 has no
/// `LoadExtension` call). The Web Store's own install dialog needs a native window, so Axion's
/// page script replaces it, or the store is blocked, see `network.rs`. Extensions can only be
/// added or removed by restarting.
fn extension_switches(enabled: bool, load: &[PathBuf]) -> Vec<(&'static str, Option<String>)> {
    if !enabled {
        return vec![
            ("disable-extensions", None),
            ("disable-component-extensions-with-background-pages", None),
        ];
    }
    if load.is_empty() {
        return Vec::new();
    }
    // The switch is a comma separated list with no way to escape a comma.
    let (ok, bad): (Vec<_>, Vec<_>) = load.iter().partition(|p| !p.to_string_lossy().contains(','));
    for path in bad {
        tracing::warn!(path = %path.display(), "extension skipped: its folder name contains a comma");
    }
    if ok.is_empty() {
        return Vec::new();
    }
    let list = ok.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join(",");
    vec![("load-extension", Some(list))]
}

/// Whether pages' copies go through Axion: always where Chromium cannot reach the desktop
/// clipboard itself (see `Engine::has_system_clipboard`).
fn clipboard_forwarded(mode: crate::PageCopyMode) -> bool {
    match mode {
        crate::PageCopyMode::Always => true,
        crate::PageCopyMode::Never => false,
        crate::PageCopyMode::Auto => !on_x11(),
    }
}

/// The script that reports copies of pages (`clipboard.js`) with this run's secret.
/// What a view about to be discarded keeps of its page.
fn keep_page(browser: &Browser, ctx: &ViewContext, options: &RestoreOptions) -> Saved {
    let mut restore = ctx.restore.replace(history::ViewRestore::default());
    let host = browser.host();
    let history = options
        .history
        .then(|| host.as_ref().and_then(history::read))
        .flatten()
        .and_then(|(page, current)| restore.list.whole(&page, current))
        .and_then(NavHistory::without_unloadable)
        .map(|mut h| {
            h.limit(options.max_entries);
            h
        });
    let zoom = host.as_ref().map(|h| h.zoom_level()).filter(|z| options.zoom && z.abs() > 1e-6);
    let extras = history::PageExtras {
        scroll: restore.scroll.filter(|_| options.scroll),
        form: restore.form.take().filter(|_| options.forms),
    };
    tracing::debug!(
        view = ?ctx.view,
        entries = history.as_ref().map_or(0, |h| h.entries.len()),
        scroll = extras.scroll.is_some(),
        form = extras.form.is_some(),
        "unloading a tab: its page state is kept"
    );
    Saved { history, extras, zoom }
}

/// Hands what a discarded view kept to its new page; returns the address to load when the
/// kept list says which.
fn give_back(ctx: &ViewContext, saved: Saved) -> Option<String> {
    let mut restore = ctx.restore.borrow_mut();
    *restore = history::ViewRestore::default();
    let mut url = None;
    if let Some((list, current)) =
        saved.history.as_ref().and_then(crate::nav_history::RestoredHistory::restore)
    {
        restore.list = list;
        url = Some(current);
    }
    restore.zoom_due = saved.zoom;
    let extras = saved.extras;
    if extras.scroll.is_some() || extras.form.is_some() {
        restore.on_load = Some(extras);
    }
    url
}

/// A secret for the reports of the engine's page scripts (128 bits, hex).
fn random_nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    // `RandomState` is seeded by the operating system, differently for every instance.
    let random = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", random(), random())
}

fn clipboard_forward(
    max_bytes: usize,
    read_wait_ms: u32,
    ask_wait_ms: u32,
    copies: bool,
) -> ClipboardForward {
    let nonce = random_nonce();
    let script = include_str!("clipboard.js")
        .replace("__AXION_NONCE__", &nonce)
        .replace("__AXION_MAX__", &max_bytes.to_string())
        .replace("__AXION_READ_WAIT__", &read_wait_ms.to_string())
        .replace("__AXION_READ_ASK__", &ask_wait_ms.to_string())
        .replace("__AXION_COPIES__", &copies.to_string());
    ClipboardForward { script, nonce, max_bytes, copies }
}

/// `AXION_FAKE_MEDIA_DEVICES=1`: tests use Chromium's fake capture devices.
fn fake_media_devices() -> bool {
    std::env::var("AXION_FAKE_MEDIA_DEVICES").is_ok_and(|v| v == "1")
}

/// Whether Chromium's screen capture goes through the screen cast portal (with the desktop's
/// own picker): what WebRTC checks, a Wayland session with a Wayland display.
fn screen_cast_portal() -> bool {
    std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Whether Chromium runs on X11 (`--ozone-platform=x11`, see `on_before_command_line_processing`)
/// rather than its default, Wayland.
fn on_x11() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some()
}

/// The Windows sandbox information CEF's bootstrap handed to `RunWinMain` (null: none, the
/// program is the plain `axion.exe`, which cannot sandbox Chromium's processes).
static SANDBOX_INFO: std::sync::atomic::AtomicPtr<std::ffi::c_void> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

/// Windows: the sandbox information CEF's `bootstrap.exe` passed to the client DLL's
/// `RunWinMain` (see the `axion-winmain` crate). Call it before [`run_subprocess_if_needed`];
/// the pointer is only handed on to CEF, which owns it for the life of the process.
pub fn set_sandbox_info(info: *mut std::ffi::c_void) {
    SANDBOX_INFO.store(info, std::sync::atomic::Ordering::Release);
}

/// Whether Chromium's processes can run sandboxed: always on Linux (Chromium sets its sandbox up
/// itself), on Windows only when started through CEF's bootstrap ([`set_sandbox_info`]).
pub fn sandbox_available() -> bool {
    cfg!(not(windows)) || !sandbox_info().is_null()
}

fn sandbox_info() -> *mut std::ffi::c_void {
    SANDBOX_INFO.load(std::sync::atomic::Ordering::Acquire)
}

/// If this process was launched by Chromium as a helper, runs it and returns its exit code;
/// the caller must then exit. Returns `None` in the browser process.
pub fn run_subprocess_if_needed() -> Option<i32> {
    // Windows Chromium opens itself (the DevTools window) take their class / Wayland app id from
    // this desktop entry, which matches `axion.desktop`: the shell shows Axion's icon and
    // groups them with the browser. The environment may carry another program's (the one
    // that launched us).
    // SAFETY: the first thing `main` does, before this process starts any thread.
    unsafe { std::env::set_var("CHROME_DESKTOP", "axion.desktop") };
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = args::Args::new();
    let is_helper = args.as_cmd_line().is_some_and(|cmd| cmd.has_switch(Some(&"type".into())) == 1);
    if !is_helper {
        return None;
    }
    let mut app = AppBuilder::new(ProcessFlags {
        no_sandbox: false,
        render_node: None,
        hardware_video_decoding: false,
        extensions_enabled: false,
        load_extensions: Vec::new(),
        extra_switches: Vec::new(),
        schedule: None,
    });
    // Windows: a sandboxed helper (renderer, GPU, utility) locks itself down in here, with the
    // target side of the sandbox the bootstrap set up.
    Some(execute_process(Some(args.as_main_args()), Some(&mut app), sandbox_info().cast()))
}

/// The Chromium Embedded Framework version this build links (for diagnostics).
pub fn cef_version() -> String {
    sys::CEF_VERSION.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect()
}

/// wgpu features the device must have for zero-copy GPU frames.
pub fn required_features() -> wgpu::Features {
    wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF
}

/// How much of Chromium's own log is written (CEF's `log_severity`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChromiumLogLevel {
    Verbose,
    Info,
    #[default]
    Warning,
    Error,
    Fatal,
    /// Nothing is written to the log file.
    Disabled,
}

impl ChromiumLogLevel {
    fn severity(self) -> sys::cef_log_severity_t {
        match self {
            Self::Verbose => sys::cef_log_severity_t::LOGSEVERITY_VERBOSE,
            Self::Info => sys::cef_log_severity_t::LOGSEVERITY_INFO,
            Self::Warning => sys::cef_log_severity_t::LOGSEVERITY_WARNING,
            Self::Error => sys::cef_log_severity_t::LOGSEVERITY_ERROR,
            Self::Fatal => sys::cef_log_severity_t::LOGSEVERITY_FATAL,
            Self::Disabled => sys::cef_log_severity_t::LOGSEVERITY_DISABLE,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CefOptions {
    /// Profile data (cookies, cache, local storage).
    pub profile_dir: PathBuf,
    /// Chromium's own log file (`chromium.log` in Axion's log folder). `None`: Chromium's
    /// default, which is `debug.log` next to the executable (not wanted: the install folder
    /// may be read-only).
    pub log_file: Option<PathBuf>,
    /// How much Chromium logs into `log_file`.
    pub log_level: ChromiumLogLevel,
    /// Share frames as GPU textures. Needs [`required_features`] on the device; falls back to
    /// software paint automatically if importing fails.
    pub accelerated: bool,
    /// Pin Chromium's GPU process to this DRM render node (see [`render_node_for`]).
    pub render_node: Option<PathBuf>,
    pub no_sandbox: bool,
    /// Frames per second views render at most (see `Engine::set_frame_rate`).
    pub max_frame_rate: u32,
    /// How long after Chromium hands over a GPU frame it is copied (see `ViewContext::submit_gpu_frame`).
    pub frame_settle: std::time::Duration,
    /// Software frames upload only what Chromium repainted (see `ViewContext::upload`).
    pub partial_uploads: bool,
    /// Decode video on the GPU (VA-API).
    pub hardware_video_decoding: bool,
    /// Run Chromium's extension system (see [`extension_switches`]).
    pub extensions_enabled: bool,
    /// Folders of the unpacked extensions to load; ignored unless `extensions_enabled`.
    pub load_extensions: Vec<PathBuf>,
    /// Refuse to open the Chrome Web Store (installing from it is switched off).
    pub block_web_store: bool,
    /// Which Widevine module to register (see [`crate::drm`]).
    pub drm: crate::drm::DrmOptions,
    /// More Chromium command line switches (name, value), e.g. from Settings › Hardware.
    pub extra_switches: Vec<(String, Option<String>)>,
    /// Wakes the embedder's event loop when Chromium has work (see [`Engine::next_pump`]).
    pub waker: Option<Waker>,
    /// Windows a page opens with `window.open()` keep their opener (see [`EngineEvent::PopupOpened`]).
    pub real_popups: bool,
    /// Who puts what pages copy on the desktop clipboard.
    pub page_copy: crate::PageCopyMode,
    /// Text a page copies is cut off at this size.
    pub max_page_copy_bytes: usize,
    /// How long a page's clipboard read waits for the browser's answer (milliseconds).
    pub page_read_wait_ms: u32,
    /// How long it waits when the user is asked first (milliseconds).
    pub page_read_ask_ms: u32,

    /// Takes the URLs of a launch that Chromium's process singleton handed over (instead of
    /// Chromium opening a window of its own).
    pub on_relaunch: Option<RelaunchHandler>,
}

struct ViewState {
    /// `None` while discarded.
    browser: Option<Browser>,
    private: bool,
    browser_id: i32,
    ctx: ViewContext,
    url: String,
    closing: bool,
    /// This view is the DevTools window of that view (it has no page of its own).
    devtools_of: Option<ViewId>,
    /// The view of this view's DevTools window while it is open.
    devtools: Option<ViewId>,
    /// The page's site is exempt from force dark mode (`Engine::set_force_dark_exempt`).
    dark_exempt: bool,
    /// What a discarded view gets back when it is restored.
    saved: Option<Saved>,
}

/// What a discarded view keeps of its page (see `RestoreOptions`).
#[derive(Default)]
struct Saved {
    history: Option<NavHistory>,
    extras: history::PageExtras,
    zoom: Option<f64>,
}

pub struct CefEngine {
    device: wgpu::Device,
    queue: wgpu::Queue,
    shared: Rc<Shared>,
    views: BTreeMap<ViewId, ViewState>,
    accelerated: bool,
    max_frame_rate: u32,
    input: InputState,
    /// In-memory profile shared by private views, created on first use.
    private_context: Option<RequestContext>,
    /// Proxy and leak protection of the account's and the private context (applied again
    /// when the private context is created).
    proxy_settings: [(ProxySetting, bool); 2],
    /// Whether each context has taken its `proxy_settings` (a context accepts them only once
    /// Chromium has initialized it).
    proxy_applied: [bool; 2],
    /// A context has been given a non-default setting at some point (so going back to the
    /// default must be applied too).
    proxy_touched: [bool; 2],
    /// Preferences and content settings set so far (replayed into the private context).
    prefs: prefs::Applied,
    net: Arc<Network>,
    /// Pages' colour scheme (`None` until the browser sets one: Chromium's default).
    dark: Option<bool>,
    /// Force dark mode is wanted (`Engine::set_force_dark`): pages without a dark theme of
    /// their own are darkened while the scheme is dark.
    force_dark: bool,
    schedule: Arc<PumpSchedule>,
    shut_down: bool,
    /// What a discarded view keeps (`Engine::set_restore_options`).
    restore_options: RestoreOptions,
    /// How long `shutdown` waits for the pages to close.
    close_timeout: Duration,
}

impl CefEngine {
    /// Initializes CEF. Must be called on the main thread, once per process.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, options: CefOptions) -> Result<Self, EngineError> {
        // Windows: the Chromium sandbox needs CEF's `bootstrap.exe` (the browser then runs as
        // `axion.dll` inside it, which hands over the sandbox information). Started as the plain
        // `axion.exe` there is none, and Chromium must be told: with a null sandbox info and
        // `no_sandbox` off it refuses to start (`ContentMainInitialize` exit code 38, invalid
        // sandbox state).
        let options = CefOptions { no_sandbox: options.no_sandbox || !sandbox_available(), ..options };
        if cfg!(windows) {
            tracing::info!(
                sandbox = !options.no_sandbox,
                bootstrap = sandbox_available(),
                "Chromium sandbox"
            );
        }
        let args = args::Args::new();
        let schedule = Arc::new(PumpSchedule::default());
        schedule.set_waker(options.waker.clone());
        schedule.set_relaunch(options.on_relaunch.clone());
        let mut app = AppBuilder::new(ProcessFlags {
            no_sandbox: options.no_sandbox,
            render_node: options.render_node.clone(),
            hardware_video_decoding: options.hardware_video_decoding,
            extensions_enabled: options.extensions_enabled,
            load_extensions: options.load_extensions.clone(),
            extra_switches: options.extra_switches.clone(),
            schedule: Some(schedule.clone()),
        });
        // Before Chromium starts: it reads the Widevine hint file once, at startup.
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        crate::drm::prepare(&options.profile_dir, &home, &options.drm);
        crate::drm::scan_codecs_in_background();
        let profile = options.profile_dir.to_string_lossy().into_owned();
        let settings = Settings {
            windowless_rendering_enabled: 1,
            external_message_pump: 1,
            no_sandbox: options.no_sandbox as _,
            root_cache_path: profile.as_str().into(),
            cache_path: profile.as_str().into(),
            persist_session_cookies: 1,
            // Chromium's ERROR lines (GPU process, sandbox, ANGLE/D3D11) go to a file that also
            // exists where there is no stderr (Windows GUI program). Helper processes append to
            // the same file.
            log_file: options
                .log_file
                .as_ref()
                .map_or_else(Default::default, |p| p.to_string_lossy().as_ref().into()),
            log_severity: options.log_level.severity().into(),
            ..Default::default()
        };
        tracing::info!(log_file = ?options.log_file, level = ?options.log_level, "Chromium log");
        if initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), sandbox_info().cast()) != 1
        {
            // Windows: started elevated (as administrator), Chromium relaunches the browser
            // without elevation and leaves this process with exit code 38
            // (`CEF_RESULT_CODE_NORMAL_EXIT_AUTO_DE_ELEVATED`). The new process is the browser:
            // this one just ends.
            #[cfg(windows)]
            {
                const NORMAL_EXIT_AUTO_DE_ELEVATED: i32 = 38;
                if get_exit_code() == NORMAL_EXIT_AUTO_DE_ELEVATED {
                    tracing::info!("started elevated: Chromium relaunched Axion without elevation");
                    std::process::exit(0);
                }
            }
            // The profile's process singleton: another Chromium (an Axion that hangs, is still
            // shutting down, or did not answer on Axion's own instance socket) holds it.
            const PROFILE_IN_USE: i32 = 21;
            const NORMAL_EXIT_PROCESS_NOTIFIED: i32 = 24;
            match get_exit_code() {
                PROFILE_IN_USE => return Err(EngineError::ProfileInUse),
                NORMAL_EXIT_PROCESS_NOTIFIED => return Err(EngineError::HandedOver),
                _ => {}
            }
            return Err(EngineError::Init("cef_initialize returned an error; see the log above".into()));
        }
        tracing::info!(accelerated = options.accelerated, render_node = ?options.render_node, "Chromium ready");
        fetch::set_ready(true);
        let net = Arc::<Network>::default();
        scheme::install(&net, None, false);
        // The Web Store's own install dialog crashes without a native window. Axion's page script
        // intercepts "Add to Chrome" (see `axion-extensions`); with that switched off the store
        // is not opened at all.
        net.block_web_store.store(options.block_web_store, std::sync::atomic::Ordering::Relaxed);
        let shared = Rc::new(Shared {
            frame_settle: options.frame_settle,
            partial_uploads: options.partial_uploads,
            restore_nonce: random_nonce(),
            ..Default::default()
        });
        shared.next_view.set(1);
        shared.accelerated.set(options.accelerated);
        shared.max_frame_rate.set(options.max_frame_rate);
        shared.real_popups.set(options.real_popups);
        // Always there: `navigator.share()` goes through it, copies and reads only where Chromium
        // cannot reach the desktop clipboard.
        *shared.clipboard.borrow_mut() = Some(clipboard_forward(
            options.max_page_copy_bytes,
            options.page_read_wait_ms,
            options.page_read_ask_ms,
            clipboard_forwarded(options.page_copy),
        ));
        Ok(Self {
            device,
            queue,
            shared,
            views: BTreeMap::new(),
            accelerated: options.accelerated,
            max_frame_rate: options.max_frame_rate,
            input: InputState::default(),
            private_context: None,
            proxy_settings: [(ProxySetting::Direct, false), (ProxySetting::Direct, false)],
            proxy_applied: [true, true],
            proxy_touched: [false, false],
            prefs: prefs::Applied::default(),
            net,
            dark: None,
            force_dark: false,
            schedule,
            shut_down: false,
            restore_options: RestoreOptions::default(),
            close_timeout: SHUTDOWN_TIMEOUT,
        })
    }

    /// Running totals of frame and resize work (benchmarks).
    pub fn counters(&self) -> Counters {
        self.shared.stats.counters()
    }

    /// The frame rate views render at now (see `Engine::set_frame_rate`).
    pub fn frame_rate(&self) -> u32 {
        self.max_frame_rate
    }

    /// Whether page frames come as shared GPU buffers (false after the software fallback).
    pub fn is_accelerated(&self) -> bool {
        self.accelerated
    }

    /// Diagnostics: views open, bytes of page-frame textures held over all views, and
    /// Chromium buffers imported.
    pub fn frame_memory(&self) -> (usize, u64, usize) {
        self.views.values().fold((0, 0, 0), |(n, bytes, imports), v| {
            let (b, i) = v.ctx.frames.memory();
            (n + 1, bytes + b, imports + i)
        })
    }

    /// Hands the colour scheme and force dark mode to every open page.
    /// The colour scheme of a view's page: its window's, else the engine's.
    fn view_dark(&self, ctx: &ViewContext) -> Option<bool> {
        ctx.geometry.display.get().dark.or(self.dark)
    }

    fn sync_page_themes(&self) {
        for state in self.views.values().filter(|v| !v.closing && v.devtools_of.is_none()) {
            let Some(dark) = self.view_dark(&state.ctx) else { continue };
            if let Some(host) = state.browser.as_ref().and_then(|b| b.host()) {
                apply_page_theme(&host, dark, darkens(self.force_dark, state.dark_exempt));
            }
        }
    }

    fn private_context(&mut self) -> Option<RequestContext> {
        if self.private_context.is_none() {
            // An empty cache path makes the context in-memory only.
            let settings = RequestContextSettings { persist_session_cookies: 0, ..Default::default() };
            self.private_context = request_context_create_context(Some(&settings), None);
            if let Some(context) = &self.private_context {
                scheme::install(&self.net, Some(context), true);
                self.prefs.replay(context);
            }
            match (&self.private_context, self.dark) {
                (Some(context), Some(dark)) => apply_color_scheme(context, dark),
                (None, _) => tracing::error!("could not create the private browsing context"),
                _ => {}
            }
        }
        self.private_context.clone()
    }

    /// Gives a context its proxy settings if it takes them now.
    fn try_apply_proxy(&mut self, private: bool) -> bool {
        let slot = usize::from(private);
        if self.proxy_applied[slot] {
            return true;
        }
        let context =
            if private { self.private_context.clone() } else { request_context_get_global_context() };
        let Some(context) = context else { return false };
        let (setting, protect) = &self.proxy_settings[slot];
        self.proxy_applied[slot] = netprefs::apply(&context, setting, *protect);
        self.proxy_applied[slot]
    }

    /// No page may load before its context has the route: waits (pumping Chromium so the
    /// context can finish initializing) until the settings are taken. Fails closed.
    fn ensure_proxy(&mut self, private: bool) -> Result<(), EngineError> {
        let started = Instant::now();
        while !self.try_apply_proxy(private) {
            if started.elapsed() > PROXY_READY_TIMEOUT {
                tracing::error!("the proxy settings were not accepted in time; not loading anything");
                return Err(EngineError::CreateView("the network route could not be applied".into()));
            }
            do_message_loop_work();
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    fn create_browser(
        &mut self,
        ctx: &ViewContext,
        url: &str,
        private: bool,
    ) -> Result<(Browser, i32), EngineError> {
        let mut context = if private {
            Some(self.private_context().ok_or_else(|| EngineError::CreateView("no private context".into()))?)
        } else {
            None
        };
        self.ensure_proxy(private)?;
        let mut client = build_client(ctx);
        let window_info = WindowInfo {
            windowless_rendering_enabled: 1,
            shared_texture_enabled: self.accelerated as _,
            // Chromium paces frames itself, at `windowless_frame_rate`. With begin frames sent
            // from our render loop instead, its compositor drew each one at once, so a page's
            // frame showed only on the next begin frame and the page's own frame rate (its
            // main thread: scripts, `requestAnimationFrame`) halved as soon as a frame took
            // more than a moment to make.
            external_begin_frame_enabled: 0,
            ..Default::default()
        };
        let settings = BrowserSettings {
            windowless_frame_rate: ctx.geometry.display.get().frame_rate_or(self.max_frame_rate) as _,
            // Off-screen views are transparent by default; pages without a background of
            // their own must get white, as in any browser.
            background_color: PAGE_BACKGROUND,
            ..Default::default()
        };
        let browser = browser_host_create_browser_sync(
            Some(&window_info),
            Some(&mut client),
            Some(&url.into()),
            Some(&settings),
            None,
            context.as_mut(),
        )
        .ok_or_else(|| EngineError::CreateView(format!("Chromium refused to open {url}")))?;
        let id = browser.identifier();
        self.net.set_browser(id, Some(ctx.view));
        Ok((browser, id))
    }

    /// Closes the view's page (or forgets it if it has none).
    fn close_browser_of(&mut self, view: ViewId) {
        let Some(state) = self.views.get_mut(&view) else { return };
        match &state.browser {
            None => {
                self.views.remove(&view);
            }
            Some(browser) if !state.closing => {
                state.closing = true;
                state.ctx.frames.release_shared();
                if let Some(host) = browser.host() {
                    host.close_browser(1);
                }
            }
            Some(_) => {}
        }
    }

    /// Takes the popups Chromium created since the last pump into views of their own and
    /// reports them (before any event of their own).
    fn adopt_popups(&mut self, events: &mut Vec<EngineEvent>) {
        let created = std::mem::take(&mut *self.shared.popups.borrow_mut());
        for CreatedPopup { ctx, browser } in created {
            let id = browser.identifier();
            let Some(popup) = ctx.popup.clone() else { continue };
            if self.views.contains_key(&ctx.view) {
                // The view has its tab already: this is its page made again (restored after
                // it was unloaded, or the software fallback), not a new window. The view keeps
                // its state (the caller fills in the browser) and gets no second tab.
                tracing::debug!(view = ?ctx.view, browser = id, "a popup's page made again");
                continue;
            }
            let opener = self.views.get(&popup.opener).filter(|v| !v.closing);
            let Some(private) = opener.map(|v| v.private) else {
                // The opener is gone: nobody could take the window.
                if let Some(host) = browser.host() {
                    host.close_browser(1);
                }
                continue;
            };
            if let (Some(dark), Some(host)) = (self.view_dark(&ctx), browser.host()) {
                apply_page_theme(&host, dark, darkens(self.force_dark, false));
            }
            tracing::debug!(view = ?ctx.view, browser = id, "popup created");
            self.views.insert(
                ctx.view,
                ViewState {
                    browser: Some(browser),
                    private,
                    browser_id: id,
                    url: popup.url.clone(),
                    closing: false,
                    devtools_of: None,
                    devtools: None,
                    dark_exempt: false,
                    saved: None,
                    // Only this first browser is the page's window: a browser made for the
                    // view later (`restore`, the software fallback) is an ordinary one, so it
                    // is never reported (and given a tab) as a new popup again.
                    ctx: ViewContext { popup: None, ..ctx.clone() },
                },
            );
            events.push(EngineEvent::PopupOpened {
                view: ctx.view,
                opener: popup.opener,
                url: popup.url,
                document_pip: popup.document_pip,
            });
        }
    }

    /// Takes the DevTools browsers Chromium created since the last pump into their views.
    fn adopt_devtools_browsers(&mut self) {
        let created = std::mem::take(&mut *self.shared.devtools_created.borrow_mut());
        for (view, browser) in created {
            let id = browser.identifier();
            match self.views.get_mut(&view) {
                Some(state) if !state.closing => {
                    tracing::debug!(?view, browser = id, "DevTools frontend created");
                    state.browser_id = id;
                    state.browser = Some(browser);
                    self.net.set_browser(id, Some(view));
                }
                _ => {
                    // Closed before Chromium finished creating it.
                    if let Some(host) = browser.host() {
                        host.close_browser(1);
                    }
                }
            }
        }
    }

    /// Takes the view's GPU frames whose copy has finished (see `ViewContext::resolve_frames`);
    /// asks Chromium to paint again if one never got drawn.
    fn resolve_frames(&self, state: &ViewState) {
        state.ctx.resolve_frames();
        if state.ctx.frames.wants_repaint.take()
            && !state.closing
            && let Some(host) = state.browser.as_ref().and_then(|b| b.host())
        {
            host.invalidate(PaintElementType::default());
        }
    }

    fn host(&self, view: ViewId) -> Option<BrowserHost> {
        self.browser(view).and_then(|b| b.host())
    }

    fn browser(&self, view: ViewId) -> Option<&Browser> {
        self.views.get(&view).filter(|v| !v.closing).and_then(|v| v.browser.as_ref())
    }

    /// If GPU frames can't be imported on this system, re-create every view with software paint.
    fn fall_back_to_software_if_needed(&mut self) {
        let broken = self.accelerated
            && self
                .views
                .values()
                .any(|v| v.ctx.frames.import_failures.get() > 0 && !v.ctx.frames.imported_any.get());
        if !broken {
            return;
        }
        tracing::warn!("GPU frame sharing doesn't work on this system; switching to software paint");
        self.accelerated = false;
        self.shared.accelerated.set(false);
        let ids: Vec<ViewId> = self.views.keys().copied().collect();
        for id in ids {
            let Some(state) = self.views.get(&id) else { continue };
            if state.closing {
                continue;
            }
            let Some(host) = state.browser.as_ref().and_then(|b| b.host()) else { continue };
            host.close_browser(1);
            let ctx = state.ctx.clone();
            let url = state.url.clone();
            let private = state.private;
            let exempt = state.dark_exempt;
            ctx.frames.import_failures.set(0);
            ctx.frames.release_shared();
            self.shared.permissions.drop_view(id);
            match self.create_browser(&ctx, &url, private) {
                Ok((browser, browser_id)) => {
                    if let (Some(dark), Some(host)) = (self.view_dark(&ctx), browser.host()) {
                        apply_page_theme(&host, dark, darkens(self.force_dark, exempt));
                    }
                    if let Some(state) = self.views.get_mut(&id) {
                        state.browser = Some(browser);
                        state.browser_id = browser_id;
                    }
                }
                Err(error) => tracing::error!(%error, "re-creating a view with software paint failed"),
            }
        }
    }

    /// Back (`back`) or Forward of a restored view at the end of Chromium's own list: loads
    /// the next entry Axion holds. Returns whether it did (or one is on its way).
    fn restored_step(&mut self, view: ViewId, back: bool) -> bool {
        let Some(state) = self.views.get(&view).filter(|v| !v.closing) else { return false };
        let Some(browser) = state.browser.as_ref() else { return false };
        let mut restore = state.ctx.restore.borrow_mut();
        let held = if back { restore.list.has_back() } else { restore.list.has_forward() };
        if !held {
            return false;
        }
        let Some(host) = browser.host() else { return false };
        let Some((page, current)) = history::read(&host) else { return false };
        let at_end = if back { current == 0 } else { current + 1 >= page.len() };
        if !at_end {
            return false;
        }
        let step = if back { restore.list.step_back(&page) } else { restore.list.step_forward(&page) };
        drop(restore);
        let Some(url) = step else {
            // A step is on its way already.
            return true;
        };
        tracing::debug!(?view, back, "restored tab: loading an entry Axion holds");
        if let Some(frame) = browser.main_frame() {
            frame.load_url(Some(&url.as_str().into()));
        }
        true
    }

    /// Cuts Chromium's list of each view whose step of a restored list committed, and tells
    /// the browser what Back and Forward can do now.
    fn cut_restored_lists(&self, events: &mut Vec<EngineEvent>) {
        for (view, state) in &self.views {
            let mut restore = state.ctx.restore.borrow_mut();
            if !restore.reset_due {
                continue;
            }
            restore.reset_due = false;
            let Some(host) = state.browser.as_ref().and_then(|b| b.host()) else { continue };
            history::reset(&host);
            let left = history::read(&host).map_or(0, |(page, _)| page.len());
            tracing::debug!(?view, entries_left = left, "restored tab: Chromium's list cut");
            // After the cut Chromium's list holds the current entry alone.
            let (can_go_back, can_go_forward) = restore.flags(false, false);
            events.push(EngineEvent::NavigationStateChanged { view: *view, can_go_back, can_go_forward });
        }
    }

    /// Closes all views and shuts Chromium down. Called automatically on drop.
    pub fn shutdown(&mut self) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        // Asks for the cookie store to be written now, so a forced exit later in the quit does
        // not cost the latest cookies (logins). It runs on Chromium's own thread meanwhile.
        if let Some(manager) = request_context_get_global_context().and_then(|c| c.cookie_manager(None)) {
            manager.flush_store(None);
        }
        // Discarded views have no page to close.
        self.views.retain(|_, v| v.browser.is_some());
        // DevTools windows close through their page; closing their browsers directly hangs.
        let inspected: Vec<ViewId> =
            self.views.iter().filter(|(_, v)| v.devtools.is_some()).map(|(k, _)| *k).collect();
        for view in inspected {
            self.close_devtools(view);
        }
        for state in self.views.values_mut().filter(|v| v.devtools_of.is_none()) {
            if !state.closing {
                state.closing = true;
                if let Some(host) = state.browser.as_ref().and_then(|b| b.host()) {
                    host.close_browser(1);
                }
            }
        }
        let started = Instant::now();
        let deadline = started + self.close_timeout;
        while !self.views.is_empty() && Instant::now() < deadline {
            self.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        if !self.views.is_empty() {
            tracing::warn!(open = self.views.len(), "views did not close in time");
        }
        self.views.clear();
        let closed = started.elapsed();
        fetch::set_ready(false);
        cef::shutdown();
        tracing::info!(
            pages_ms = closed.as_millis() as u64,
            total_ms = started.elapsed().as_millis() as u64,
            "Chromium shut down"
        );
    }

    /// How long quitting waits for the pages to close before it stops waiting for them.
    pub fn set_close_timeout(&mut self, timeout: Duration) {
        self.close_timeout = timeout;
    }
}

/// Ends the process at once, without running exit handlers (Chromium's, the graphics driver's,
/// Rust's) or destructors: for a quit whose state is all written and whose Chromium has shut
/// down, where they only cost time. Output already written stays (stderr is unbuffered).
pub fn exit_now(code: i32) -> ! {
    // SAFETY: `_exit` takes no pointers and never returns; the caller has flushed everything
    // that must survive.
    unsafe { libc::_exit(code) }
}

impl Drop for CefEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Engine for CefEngine {
    fn create_view(&mut self, url: &str, size: ViewSize, private: bool) -> Result<ViewId, EngineError> {
        let view = self.create_discarded_view(url, size, private);
        if let Err(e) = self.restore(view) {
            self.views.remove(&view);
            return Err(e);
        }
        Ok(view)
    }

    fn create_discarded_view(&mut self, url: &str, size: ViewSize, private: bool) -> ViewId {
        let view = self.shared.alloc_view();
        let ctx = ViewContext {
            view,
            device: self.device.clone(),
            queue: self.queue.clone(),
            geometry: Rc::new(ViewGeometry {
                logical: size.logical.into(),
                scale: size.scale.into(),
                ..Default::default()
            }),
            frames: Rc::new(ViewFrames::default()),
            shared: self.shared.clone(),
            net: self.net.clone(),
            drag: Rc::default(),
            devtools: false,
            devtools_panel: Rc::default(),
            popup: None,
            restore: Rc::default(),
        };
        let state = ViewState {
            browser: None,
            private,
            browser_id: NO_BROWSER,
            ctx,
            url: url.to_owned(),
            closing: false,
            devtools_of: None,
            devtools: None,
            dark_exempt: false,
            saved: None,
        };
        self.views.insert(view, state);
        view
    }

    fn close_view(&mut self, view: ViewId) {
        devtools_call::forget(view);
        // The tools go with their page.
        self.close_devtools(view);
        self.close_browser_of(view);
    }

    fn set_color_scheme(&mut self, dark: bool) {
        if self.dark == Some(dark) {
            return;
        }
        self.dark = Some(dark);
        let contexts = [request_context_get_global_context(), self.private_context.clone()];
        for context in contexts.iter().flatten() {
            apply_color_scheme(context, dark);
        }
        self.sync_page_themes();
    }

    fn set_force_dark(&mut self, enabled: bool) {
        if self.force_dark != enabled {
            self.force_dark = enabled;
            self.sync_page_themes();
        }
    }

    fn set_force_dark_exempt(&mut self, view: ViewId, exempt: bool) {
        let Some(state) = self.views.get_mut(&view) else { return };
        if state.dark_exempt == exempt {
            return;
        }
        state.dark_exempt = exempt;
        let Some(dark) = state.ctx.geometry.display.get().dark.or(self.dark) else { return };
        if let Some(host) = state.browser.as_ref().and_then(|b| b.host()) {
            apply_page_theme(&host, dark, darkens(self.force_dark, exempt));
        }
    }

    fn set_proxy(&mut self, private: bool, setting: ProxySetting, leak_protection: bool) {
        let slot = usize::from(private);
        let untouched_default =
            setting == ProxySetting::Direct && !leak_protection && !self.proxy_touched[slot];
        self.proxy_settings[slot] = (setting, leak_protection);
        if untouched_default {
            return;
        }
        self.proxy_touched[slot] = true;
        self.proxy_applied[slot] = false;
        // A context that is not ready yet (or not created) takes it in `ensure_proxy`, which
        // every page waits for.
        self.try_apply_proxy(private);
    }

    fn set_proxy_logins(&mut self, logins: Vec<ProxyLogin>) {
        *self.net.proxy_logins.write().unwrap_or_else(PoisonError::into_inner) = logins;
    }

    fn set_download_options(&mut self, options: crate::DownloadOptions) {
        self.shared.downloads.options.replace(Some(options));
    }

    fn download_action(&mut self, id: u32, action: crate::DownloadAction) -> bool {
        let control = self.shared.downloads.controls.borrow().get(&id).cloned();
        let Some(control) = control else {
            tracing::warn!(
                id,
                ?action,
                "download action: no control callback (the item is gone or never reported)"
            );
            return false;
        };
        tracing::debug!(id, ?action, "download action");
        match action {
            crate::DownloadAction::Cancel => control.cancel(),
            crate::DownloadAction::Pause => control.pause(),
            crate::DownloadAction::Resume => control.resume(),
        }
        true
    }

    fn start_download(&mut self, view: ViewId, url: &str, directory: std::path::PathBuf) {
        let Some(host) = self.host(view) else { return };
        self.shared.downloads.targets.borrow_mut().insert(url.to_owned(), directory);
        host.start_download(Some(&url.into()));
    }

    fn clear_data(&mut self, what: &crate::ClearData) {
        let Some(context) = request_context_get_global_context() else { return };
        if what.cache {
            download::clear_cache(&context);
        }
        if what.all_site_data {
            download::delete_cookies(&context, &[], &self.shared.downloads);
        } else {
            download::delete_cookies(&context, &what.sites, &self.shared.downloads);
        }
        // Local storage, IndexedDB, service workers … per origin, through any open page.
        let host =
            self.views.values().filter(|v| !v.closing && !v.private).find_map(|v| v.browser.as_ref()?.host());
        if let Some(host) = host {
            for site in &what.sites {
                for origin in
                    [format!("https://{site}"), format!("https://www.{site}"), format!("http://{site}")]
                {
                    let Some(mut params) = dictionary_value_create() else { continue };
                    params.set_string(Some(&"origin".into()), Some(&origin.as_str().into()));
                    params.set_string(Some(&"storageTypes".into()), Some(&"all".into()));
                    host.execute_dev_tools_method(
                        0,
                        Some(&"Storage.clearDataForOrigin".into()),
                        Some(&mut params),
                    );
                }
            }
        }
        if what.all_site_data || !what.sites.is_empty() {
            tracing::info!(
                all = what.all_site_data,
                sites = what.sites.len(),
                "cleared cookies and site data"
            );
        }
    }

    fn request_site_data(&mut self) {
        match request_context_get_global_context() {
            Some(context) => download::visit_cookies(&context, &self.shared.downloads),
            None => self.shared.downloads.cookie_visit_done.set(true),
        }
    }

    fn set_audio_muted(&mut self, view: ViewId, muted: bool) {
        if let Some(host) = self.host(view) {
            host.set_audio_muted(muted as _);
        }
    }

    fn set_frozen(&mut self, view: ViewId, frozen: bool) {
        let Some(host) = self.host(view) else { return };
        let Some(mut params) = dictionary_value_create() else { return };
        let state = if frozen { "frozen" } else { "active" };
        params.set_string(Some(&"state".into()), Some(&state.into()));
        // Id 0: CEF assigns one; the result isn't needed.
        host.execute_dev_tools_method(0, Some(&"Page.setWebLifecycleState".into()), Some(&mut params));
    }

    fn process_marker(&self, view: ViewId) -> Option<String> {
        self.browser(view).map(|b| processes::marker(b.identifier()))
    }

    fn set_page_script(&mut self, script: Option<String>) {
        self.shared.page_script.replace(script);
    }

    fn set_internal_pages(&mut self, pages: Option<Arc<dyn crate::InternalPages>>) {
        *self.net.internal.write().unwrap_or_else(PoisonError::into_inner) = pages;
    }

    fn exit_fullscreen(&mut self, view: ViewId) {
        if let Some(host) = self.host(view) {
            // The page area changes size as the bars come back.
            host.exit_fullscreen(1);
        }
    }

    fn run_script(&mut self, view: ViewId, script: &str, user_gesture: bool) {
        if !user_gesture {
            if let Some(frame) = self.browser(view).and_then(|b| b.main_frame()) {
                frame.execute_java_script(Some(&script.into()), None, 0);
            }
            return;
        }
        // Only DevTools can run a script as if the user had clicked (fullscreen, play).
        let Some(host) = self.host(view) else { return };
        let Some(mut params) = dictionary_value_create() else { return };
        params.set_string(Some(&"expression".into()), Some(&script.into()));
        params.set_bool(Some(&"userGesture".into()), 1);
        host.execute_dev_tools_method(0, Some(&"Runtime.evaluate".into()), Some(&mut params));
    }

    fn open_devtools(&mut self, view: ViewId, options: &DevToolsOptions) -> Result<(), EngineError> {
        let Some(host) = self.host(view) else { return Ok(()) };
        let Some(inspected) = self.views.get(&view) else { return Ok(()) };
        if inspected.devtools_of.is_some() {
            // The tools of the tools: not supported.
            return Ok(());
        }
        let point = options.inspect_at.map(|(x, y)| Point { x, y });
        if let Some(tools) = inspected.devtools.and_then(|t| self.views.get(&t)) {
            // Open already: switch the panel; Chromium selects the element and raises the window.
            if let Some(panel) = devtools_panel_name(options.panel) {
                match tools.browser.as_ref().and_then(|b| b.main_frame()) {
                    Some(frame) => client::show_devtools_panel(&frame, panel),
                    None => *tools.ctx.devtools_panel.borrow_mut() = Some(panel),
                }
            }
            if point.is_some() {
                host.show_dev_tools(None, None, None, point.as_ref());
            }
            return Ok(());
        }
        let private = inspected.private;
        let tools = self.shared.alloc_view();
        let ctx = ViewContext {
            view: tools,
            device: self.device.clone(),
            queue: self.queue.clone(),
            geometry: Rc::new(ViewGeometry {
                logical: DEVTOOLS_SIZE.into(),
                scale: 1.0.into(),
                ..Default::default()
            }),
            frames: Rc::new(ViewFrames::default()),
            shared: self.shared.clone(),
            net: self.net.clone(),
            drag: Rc::default(),
            devtools: true,
            devtools_panel: Rc::new(std::cell::RefCell::new(devtools_panel_name(options.panel))),
            popup: None,
            restore: Rc::default(),
        };
        // Chromium's own window (windowless DevTools are not supported by the Chrome runtime);
        // our client only watches it open and close.
        let mut client = build_client(&ctx);
        let window_info = WindowInfo {
            window_name: "Axion Developer Tools".into(),
            bounds: Rect { x: 0, y: 0, width: DEVTOOLS_SIZE.x as _, height: DEVTOOLS_SIZE.y as _ },
            ..Default::default()
        };
        self.views.insert(
            tools,
            ViewState {
                browser: None,
                private,
                browser_id: NO_BROWSER,
                ctx,
                url: String::new(),
                closing: false,
                devtools_of: Some(view),
                devtools: None,
                dark_exempt: false,
                saved: None,
            },
        );
        if let Some(state) = self.views.get_mut(&view) {
            state.devtools = Some(tools);
        }
        host.show_dev_tools(Some(&window_info), Some(&mut client), None, point.as_ref());
        tracing::info!(?view, "developer tools opened");
        Ok(())
    }

    fn close_devtools(&mut self, view: ViewId) {
        if let Some(host) = self.host(view) {
            host.close_dev_tools();
        }
    }

    fn devtools_open(&self, view: ViewId) -> bool {
        self.host(view).is_some_and(|h| h.has_dev_tools() == 1)
    }

    fn discard(&mut self, view: ViewId) {
        let Some(state) = self.views.get_mut(&view).filter(|v| !v.closing) else { return };
        if state.devtools.is_some() {
            // The planner keeps these awake; the tools can't follow a page that is rebuilt.
            return;
        }
        let Some(browser) = state.browser.take() else { return };
        state.saved = Some(keep_page(&browser, &state.ctx, &self.restore_options));
        // Keep the last frame as the tab's snapshot. Chromium's shared GPU buffers are
        // recycled once the page closes, so those are copied; software frames are ours.
        let frames = &state.ctx.frames;
        let snapshot = frames.texture.borrow().as_ref().map(|t| keep_frame(&self.device, &self.queue, t));
        frames.texture.replace(snapshot);
        frames.release_shared();
        // Events of the closed page (its `Closed` included) no longer match and are dropped.
        state.browser_id = NO_BROWSER;
        self.shared.permissions.drop_view(view);
        self.shared.screen_approvals.borrow_mut().remove(&view);
        if let Some(host) = browser.host() {
            host.close_browser(1);
        }
    }

    fn restore(&mut self, view: ViewId) -> Result<(), EngineError> {
        let Some(state) = self.views.get_mut(&view).filter(|v| v.browser.is_none()) else { return Ok(()) };
        if let Some(saved) = state.saved.take()
            && let Some(url) = give_back(&state.ctx, saved)
        {
            state.url = url;
        }
        let (ctx, url, private) = (state.ctx.clone(), state.url.clone(), state.private);
        let exempt = state.dark_exempt;
        let (browser, browser_id) = self.create_browser(&ctx, &url, private)?;
        if let (Some(dark), Some(host)) = (self.view_dark(&ctx), browser.host()) {
            apply_page_theme(&host, dark, darkens(self.force_dark, exempt));
        }
        if let Some(state) = self.views.get_mut(&view) {
            state.browser = Some(browser);
            state.browser_id = browser_id;
        }
        Ok(())
    }

    fn is_discarded(&self, view: ViewId) -> bool {
        self.views.get(&view).is_some_and(|v| v.browser.is_none())
    }

    fn navigate(&mut self, view: ViewId, url: &str) {
        if let Some(state) = self.views.get_mut(&view)
            && state.browser.is_none()
        {
            // Loads when the view is restored: a new entry of the list it keeps.
            state.url = url.to_owned();
            if let Some(saved) = state.saved.as_mut() {
                if let Some(history) = saved.history.as_mut() {
                    history.entries.truncate(history.current + 1);
                    history.entries.push(NavEntry { url: url.to_owned(), title: String::new() });
                    history.current = history.entries.len() - 1;
                }
                // Not this page's.
                saved.extras = history::PageExtras::default();
            }
            return;
        }
        if let Some(frame) = self.browser(view).and_then(|b| b.main_frame()) {
            frame.load_url(Some(&url.into()));
        }
    }

    fn go_back(&mut self, view: ViewId) {
        if !self.restored_step(view, true)
            && let Some(b) = self.browser(view)
        {
            b.go_back();
        }
    }

    fn go_forward(&mut self, view: ViewId) {
        if !self.restored_step(view, false)
            && let Some(b) = self.browser(view)
        {
            b.go_forward();
        }
    }

    fn set_restore_options(&mut self, options: RestoreOptions) {
        self.restore_options = options;
    }

    fn navigation_history(&self, view: ViewId) -> Option<NavHistory> {
        let state = self.views.get(&view).filter(|v| v.devtools_of.is_none())?;
        let Some(browser) = state.browser.as_ref() else {
            return state.saved.as_ref().and_then(|s| s.history.clone());
        };
        let (page, current) = history::read(&browser.host()?)?;
        state.ctx.restore.borrow().list.whole(&page, current)
    }

    fn set_navigation_history(&mut self, view: ViewId, history: NavHistory) {
        let Some(state) = self.views.get_mut(&view).filter(|v| v.browser.is_none()) else { return };
        let Some(url) = history.current_entry().map(|e| e.url.clone()) else { return };
        state.url = url;
        state.saved.get_or_insert_with(Saved::default).history = Some(history);
    }

    fn reload(&mut self, view: ViewId, ignore_cache: bool) {
        if let Some(b) = self.browser(view) {
            if ignore_cache { b.reload_ignore_cache() } else { b.reload() }
        }
    }

    fn stop(&mut self, view: ViewId) {
        if let Some(b) = self.browser(view) {
            b.stop_load();
        }
    }

    fn request_cookies(&mut self, view: ViewId) {
        let Some(state) = self.views.get(&view).filter(|v| !v.closing) else { return };
        let context =
            if state.private { self.private_context.clone() } else { request_context_get_global_context() };
        let (ctx, browser_id) = (state.ctx.clone(), state.browser_id);
        cookies::request(context.as_ref(), ctx, browser_id);
    }

    fn set_cookies(&mut self, private: bool, list: &[crate::CookieData]) {
        let context = if private { self.private_context() } else { request_context_get_global_context() };
        if let Some(context) = context {
            cookies::set(&context, list);
        }
    }

    fn set_zoom_level(&mut self, view: ViewId, level: f64) {
        if let Some(host) = self.host(view) {
            host.set_zoom_level(level);
        }
    }

    fn resize(&mut self, view: ViewId, size: ViewSize) {
        let Some(state) = self.views.get(&view) else { return };
        let geometry = &state.ctx.geometry;
        let scale_changed = geometry.scale.get() != size.scale;
        tracing::trace!(?view, from = ?geometry.logical.get(), to = ?size.logical, "resize view");
        if geometry.logical.get() == size.logical && !scale_changed {
            // Chromium has this size: telling it again would only make it lay out and paint.
            return;
        }
        state.ctx.frames.resized();
        geometry.logical.set(size.logical);
        geometry.scale.set(size.scale);
        if let Some(host) = self.host(view) {
            if scale_changed {
                host.notify_screen_info_changed();
            }
            self.shared.stats.count(|c| c.view_resizes += 1);
            host.was_resized();
        }
    }

    fn set_hidden(&mut self, view: ViewId, hidden: bool) {
        let Some(host) = self.host(view) else { return };
        if hidden && let Some(state) = self.views.get(&view) {
            state.ctx.drag.cancel(&host);
            // Where the page stands, in case it is unloaded while hidden.
            let options = &self.restore_options;
            if (options.scroll || options.forms)
                && state.devtools_of.is_none()
                && let Some(frame) = state.browser.as_ref().and_then(|b| b.main_frame())
            {
                let nonce = &self.shared.restore_nonce;
                if options.scroll {
                    let script = crate::nav_history::scroll_probe_script(nonce);
                    frame.execute_java_script(Some(&script.as_str().into()), None, 0);
                }
                if options.forms {
                    let script = crate::nav_history::form_probe_script(nonce);
                    frame.execute_java_script(Some(&script.as_str().into()), None, 0);
                }
            }
        }
        host.was_hidden(hidden as _);
    }

    fn repaint(&mut self, view: ViewId) {
        if let Some(host) = self.host(view) {
            host.invalidate(PaintElementType::default());
        }
    }

    fn set_page_accessibility(&mut self, view: ViewId, on: bool) -> bool {
        let Some(host) = self.host(view) else { return false };
        tracing::debug!(?view, on, "page accessibility");
        accessibility::set_state(&host, on);
        true
    }

    fn set_focus(&mut self, view: ViewId, focused: bool) {
        if let Some(host) = self.host(view) {
            host.set_focus(focused as _);
        }
    }

    fn send_input(&mut self, view: ViewId, event: &InputEvent) {
        let Some(host) = self.host(view) else { return };
        let Some(state) = self.views.get(&view) else { return };
        self.shared.stats.input_sent();
        if !state.ctx.drag.page_input(&host, &mut self.input, event) {
            self.input.send(&host, event);
        }
    }

    fn find(&mut self, view: ViewId, request: &FindRequest) {
        let Some(host) = self.host(view) else { return };
        if request.text.is_empty() {
            host.stop_finding(1);
            return;
        }
        host.find(
            Some(&request.text.as_str().into()),
            request.forward.into(),
            request.match_case.into(),
            request.next.into(),
        );
    }

    fn stop_finding(&mut self, view: ViewId) {
        if let Some(host) = self.host(view) {
            // Keep the selected match selected, as browsers do when find closes.
            host.stop_finding(0);
        }
    }

    fn drag_enter(&mut self, view: ViewId, data: &DropData, pos: glam::Vec2, modifiers: Modifiers) {
        let (Some(host), Some(state)) = (self.host(view), self.views.get(&view)) else { return };
        state.ctx.drag.external_enter(&host, &self.input, &data.files, pos, modifiers);
    }

    fn drag_over(&mut self, view: ViewId, pos: glam::Vec2, modifiers: Modifiers) {
        let (Some(host), Some(state)) = (self.host(view), self.views.get(&view)) else { return };
        state.ctx.drag.external_over(&host, &self.input, pos, modifiers);
    }

    fn drag_leave(&mut self, view: ViewId) {
        let (Some(host), Some(state)) = (self.host(view), self.views.get(&view)) else { return };
        state.ctx.drag.external_leave(&host);
    }

    fn drag_drop(&mut self, view: ViewId, pos: glam::Vec2, modifiers: Modifiers) {
        let (Some(host), Some(state)) = (self.host(view), self.views.get(&view)) else { return };
        state.ctx.drag.external_drop(&host, &self.input, pos, modifiers);
    }

    fn has_system_clipboard(&self) -> bool {
        // On Wayland only the client with keyboard focus sees the clipboard (and may set it),
        // and off-screen Chromium has no surface to get focus.
        on_x11()
    }

    fn paste(&mut self, view: ViewId, data: &PasteData) {
        if data.is_empty() {
            return;
        }
        // The frame with focus: the field may be inside an iframe.
        let Some(frame) = self.browser(view).and_then(|b| b.focused_frame().or_else(|| b.main_frame()))
        else {
            return;
        };
        frame.execute_java_script(Some(&paste::script(data).as_str().into()), None, 0);
    }

    fn clipboard_reply(&mut self, view: ViewId, id: &str, data: Option<&PasteData>) {
        let script = paste::reply_script(id, data);
        let Some(browser) = self.browser(view) else { return };
        // The asking frame is not known: the main frame and the focused one get it, and each
        // ignores ids it did not ask for.
        for frame in [browser.main_frame(), browser.focused_frame()].into_iter().flatten() {
            frame.execute_java_script(Some(&script.as_str().into()), None, 0);
        }
    }

    fn fetch_favicon(&mut self, view: ViewId, url: &str, max_size: u32) {
        let Some(state) = self.views.get(&view).filter(|v| !v.closing) else { return };
        let Some(host) = state.browser.as_ref().and_then(|b| b.host()) else { return };
        let mut callback = favicon_callback(FaviconRequest {
            ctx: state.ctx.clone(),
            browser_id: state.browser_id,
            scale: state.ctx.geometry.scale.get(),
            page_image: false,
        });
        host.download_image(Some(&url.into()), 1, max_size, 0, Some(&mut callback));
    }

    fn fetch_image(&mut self, view: ViewId, url: &str, max_px: u32) {
        let Some(state) = self.views.get(&view).filter(|v| !v.closing) else { return };
        let Some(host) = state.browser.as_ref().and_then(|b| b.host()) else { return };
        let mut callback = favicon_callback(FaviconRequest {
            ctx: state.ctx.clone(),
            browser_id: state.browser_id,
            // Pixels as the image has them, not as the display would scale them.
            scale: 1.0,
            page_image: true,
        });
        // Not a favicon: the page's cookies go along (an image behind a login).
        host.download_image(Some(&url.into()), 0, max_px, 0, Some(&mut callback));
    }

    fn print_to_pdf(&mut self, view: ViewId, path: PathBuf, options: &crate::PdfOptions) {
        let Some(state) = self.views.get(&view).filter(|v| !v.closing) else { return };
        let Some(host) = state.browser.as_ref().and_then(|b| b.host()) else {
            let event = EngineEvent::PdfSaved { view, path, ok: false };
            self.shared.events.borrow_mut().push((state.browser_id, event));
            return;
        };
        let mut callback = snapshot::PdfCallbackBuilder::new(snapshot::PdfJob {
            ctx: state.ctx.clone(),
            browser_id: state.browser_id,
        });
        let settings = snapshot::pdf_settings(options);
        host.print_to_pdf(
            Some(&path.to_string_lossy().as_ref().into()),
            Some(&settings),
            Some(&mut callback),
        );
    }

    fn capture_screenshot(&mut self, view: ViewId, id: u32) {
        let Some(state) = self.views.get(&view).filter(|v| !v.closing) else { return };
        let Some(host) = state.browser.as_ref().and_then(|b| b.host()) else {
            let event = EngineEvent::ScreenshotFailed { view, id };
            self.shared.events.borrow_mut().push((state.browser_id, event));
            return;
        };
        snapshot::capture(host, state.ctx.clone(), state.browser_id, id);
    }

    fn devtools_call(&mut self, view: ViewId, method: &str, params: &str) -> u32 {
        let Some(state) = self.views.get(&view).filter(|v| !v.closing) else { return 0 };
        let Some(host) = state.browser.as_ref().and_then(|b| b.host()) else { return 0 };
        devtools_call::call(&host, &state.ctx, state.browser_id, method, params)
    }

    fn context_command(&mut self, view: ViewId, command: crate::ContextCommand) {
        use crate::ContextCommand as C;
        let Some(frame) = self.browser(view).and_then(|b| b.focused_frame().or_else(|| b.main_frame()))
        else {
            return;
        };
        match command {
            C::Undo => frame.undo(),
            C::Redo => frame.redo(),
            C::Cut => frame.cut(),
            C::Copy => frame.copy(),
            C::Paste => frame.paste(),
            C::Delete => frame.del(),
            C::SelectAll => frame.select_all(),
        }
    }

    fn set_request_policy(&mut self, policy: Option<Arc<dyn RequestPolicy>>) {
        *self.shared.downloads.policy.borrow_mut() = policy.clone();
        *self.net.policy.write().unwrap_or_else(PoisonError::into_inner) = policy;
    }

    fn set_media_view(&mut self, view: ViewId, options: Option<MediaViewOptions>) {
        self.net.set_media_view(view, options);
    }

    fn answer_dialog(&mut self, view: ViewId, id: crate::DialogId, answer: crate::DialogAnswer) {
        if let Some(url) = dialogs::answer(view, id, answer) {
            self.navigate(view, &url);
        }
    }

    fn security_info(&self, view: ViewId) -> Option<crate::SecurityInfo> {
        request::security_info(self.browser(view)?)
    }

    fn set_privacy_headers(&mut self, dnt: bool, gpc: bool) {
        request::set_privacy_headers(dnt, gpc);
    }

    fn answer_permission(&mut self, view: ViewId, id: PermissionId, answer: PermissionAnswer) {
        self.shared.permissions.answer(view, id, answer);
    }

    fn set_site_permission(
        &mut self,
        origin: &str,
        kind: PermissionKind,
        allow: Option<bool>,
        private: bool,
    ) {
        let context = if private { self.private_context() } else { request_context_get_global_context() };
        if let Some(context) = context {
            permission::set_site_setting(&context, origin, kind, allow);
        }
    }

    fn set_permission_default(&mut self, kind: PermissionKind, blocked: bool) {
        if let Some(context) = request_context_get_global_context() {
            permission::set_default_setting(&context, kind, blocked);
        }
    }

    fn set_content_setting(
        &mut self,
        origin: Option<&str>,
        kind: ContentKind,
        value: ContentValue,
        private: bool,
    ) {
        if private {
            if let Some(context) = self.private_context() {
                prefs::set_content(&context, origin, kind, value);
            }
            return;
        }
        self.prefs.remember_content(origin, kind, value);
        if let Some(context) = request_context_get_global_context() {
            prefs::set_content(&context, origin, kind, value);
        }
        // The private profile follows the normal one, unless it has been created yet.
        if let Some(context) = self.private_context.clone() {
            prefs::set_content(&context, origin, kind, value);
        }
    }

    fn set_preference(&mut self, name: &str, json: &str) -> bool {
        self.prefs.remember_pref(name, json);
        if let Some(context) = self.private_context.clone() {
            netprefs::set_pref(&context, name, json);
        }
        request_context_get_global_context().is_some_and(|context| netprefs::set_pref(&context, name, json))
    }

    fn add_dictionary_word(&mut self, word: &str) {
        let host = self.views.values().filter(|v| !v.closing).find_map(|v| v.browser.as_ref()?.host());
        if let Some(host) = host {
            host.add_word_to_dictionary(Some(&word.into()));
        }
    }

    fn replace_misspelling(&mut self, view: ViewId, word: &str) {
        if let Some(host) = self.browser(view).and_then(|b| b.host()) {
            host.replace_misspelling(Some(&word.into()));
        }
    }

    fn stop_capture(&mut self, view: ViewId, kinds: &[PermissionKind]) {
        let Some(browser) = self.browser(view) else { return };
        let mut names: Vec<&str> = kinds
            .iter()
            .filter_map(|kind| match kind {
                PermissionKind::Microphone => Some("'microphone'"),
                PermissionKind::Camera => Some("'camera'"),
                PermissionKind::ScreenShare | PermissionKind::ScreenAudio => Some("'screen'"),
                _ => None,
            })
            .collect();
        names.dedup();
        if names.is_empty() {
            return;
        }
        let function = client::STOP_CAPTURE_FUNCTION;
        let script = format!("window.{function} && window.{function}([{}]);", names.join(","));
        // Every frame: a call (or a shared screen) can live in an iframe.
        let mut ids = CefStringList::new();
        browser.frame_identifiers(Some(&mut ids));
        for id in client::string_list(&mut ids) {
            if let Some(frame) = browser.frame_by_identifier(Some(&id.as_str().into())) {
                frame.execute_java_script(Some(&script.as_str().into()), None, 0);
            }
        }
        tracing::info!(?view, ?kinds, "stopping capture");
    }

    fn screen_share_has_picker(&self) -> bool {
        screen_cast_portal() && !on_x11()
    }

    fn set_screen_picker(&mut self, on: bool) {
        self.shared.own_screen_picker.set(on);
    }

    fn answer_screen_pick(&mut self, view: ViewId, token: u64, pick: Option<crate::ScreenPick>) {
        let (id, audio) = match &pick {
            // The id is a desktop media id; anything that could leave the string is dropped.
            Some(p) => (format!("'{}'", p.id.replace(['\\', '\''], "")), p.audio),
            None => ("null".to_owned(), false),
        };
        if pick.is_some() {
            *self.shared.screen_approvals.borrow_mut().entry(view).or_insert(0) += 1;
        }
        let script = format!("window.__axionPicked && window.__axionPicked({token}, {id}, {audio});");
        let Some(browser) = self.browser(view) else { return };
        let mut ids = CefStringList::new();
        browser.frame_identifiers(Some(&mut ids));
        for frame_id in client::string_list(&mut ids) {
            if let Some(frame) = browser.frame_by_identifier(Some(&frame_id.as_str().into())) {
                frame.execute_java_script(Some(&script.as_str().into()), None, 0);
            }
        }
        tracing::info!(?view, token, shared = pick.is_some(), "screen pick answered");
    }

    fn request_frame(&mut self, _view: ViewId) {
        // Chromium renders on its own timer (see `create_browser`).
    }

    fn set_frame_rate(&mut self, fps: u32) {
        self.shared.max_frame_rate.set(fps);
        let fps = fps.max(1);
        if fps == self.max_frame_rate {
            return;
        }
        tracing::debug!(fps, "page frame rate");
        self.max_frame_rate = fps;
        // (Views whose window set a rate of its own keep it.)
        for state in
            self.views.values().filter(|v| !v.closing && v.ctx.geometry.display.get().frame_rate == 0)
        {
            if let Some(host) = state.browser.as_ref().and_then(|b| b.host()) {
                host.set_windowless_frame_rate(fps as _);
            }
        }
    }

    fn set_view_display(&mut self, view: ViewId, wanted: ViewDisplay) {
        let Some(state) = self.views.get(&view) else { return };
        let before = state.ctx.geometry.display.replace(wanted);
        if before == wanted {
            return;
        }
        let Some(host) = state.browser.as_ref().and_then(|b| b.host()).filter(|_| !state.closing) else {
            return;
        };
        let fps = wanted.frame_rate_or(self.max_frame_rate);
        if before.frame_rate_or(self.max_frame_rate) != fps {
            tracing::debug!(?view, fps, "page frame rate of a view");
            host.set_windowless_frame_rate(fps as _);
        }
        if before.dark != wanted.dark
            && state.devtools_of.is_none()
            && let Some(dark) = self.view_dark(&state.ctx)
        {
            apply_page_theme(&host, dark, darkens(self.force_dark, state.dark_exempt));
        }
    }

    fn frame(&self, view: ViewId) -> Option<Frame> {
        let state = self.views.get(&view)?;
        // Frames whose copy has finished since the last pump show now.
        self.resolve_frames(state);
        let frames = &state.ctx.frames;
        let texture = frames.texture.borrow().clone()?;
        Some(Frame { texture, serial: frames.serial.get() })
    }

    fn next_pump(&self) -> Option<Instant> {
        // A frame waiting to be copied is due sooner than Chromium's own schedule.
        let due = self.views.values().filter_map(|v| v.ctx.frames.copy_due()).min();
        Some(due.map_or(self.schedule.next(), |d| d.min(self.schedule.next())))
    }

    fn pump(&mut self) -> Vec<EngineEvent> {
        let started = Instant::now();
        self.schedule.pumping();
        do_message_loop_work();
        dispatch_glib_sources();
        // A route that was refused while its context was still starting is retried.
        for private in [false, true] {
            if !self.proxy_applied[usize::from(private)] {
                self.try_apply_proxy(private);
            }
        }
        self.shared.stats.pump(started.elapsed());
        let mut events = Vec::new();
        self.adopt_devtools_browsers();
        self.adopt_popups(&mut events);
        self.fall_back_to_software_if_needed();
        for state in self.views.values() {
            self.resolve_frames(state);
        }
        for state in self.views.values().filter(|v| !v.closing && v.ctx.drag.is_waiting()) {
            if let Some(host) = state.browser.as_ref().and_then(|b| b.host()) {
                state.ctx.drag.flush(&host);
            }
        }

        let mut raw = std::mem::take(&mut *self.shared.events.borrow_mut());
        raw.extend(self.net.take_events());
        events.reserve(raw.len());
        for (browser_id, event) in raw {
            let view = match &event {
                EngineEvent::NewViewRequested { opener, .. } => *opener,
                EngineEvent::ClipboardWrite { view, .. }
                | EngineEvent::AddressChanged { view, .. }
                | EngineEvent::TitleChanged { view, .. }
                | EngineEvent::LoadingStateChanged { view, .. }
                | EngineEvent::NavigationStateChanged { view, .. }
                | EngineEvent::LoadProgress { view, .. }
                | EngineEvent::FaviconUrlsChanged { view, .. }
                | EngineEvent::PageMetaChanged { view, .. }
                | EngineEvent::InternalMessage { view, .. }
                | EngineEvent::FaviconReady { view, .. }
                | EngineEvent::FaviconFailed { view, .. }
                | EngineEvent::ContextMenu { view, .. }
                | EngineEvent::ImageReady { view, .. }
                | EngineEvent::ImageFailed { view, .. }
                | EngineEvent::PdfSaved { view, .. }
                | EngineEvent::ScreenshotReady { view, .. }
                | EngineEvent::ScreenshotFailed { view, .. }
                | EngineEvent::DevToolsResult { view, .. }
                | EngineEvent::CursorChanged { view, .. }
                | EngineEvent::TextInputChanged { view, .. }
                | EngineEvent::ImeBoundsChanged { view, .. }
                | EngineEvent::LinkHover { view, .. }
                | EngineEvent::PageTooltip { view, .. }
                | EngineEvent::ShareRequested { view, .. }
                | EngineEvent::ClipboardReadRequested { view, .. }
                | EngineEvent::FullscreenRequested { view, .. }
                | EngineEvent::PageMessage { view, .. }
                | EngineEvent::Cookies { view, .. }
                | EngineEvent::RequestBlocked { view, .. }
                | EngineEvent::ProxyFailed { view, .. }
                | EngineEvent::ExternalProtocol { view, .. }
                | EngineEvent::LoadFailed { view, .. }
                | EngineEvent::NavigationCommitted { view, .. }
                | EngineEvent::MediaSniffed { view, .. }
                | EngineEvent::NavigationBlocked { view, .. }
                | EngineEvent::RendererGone { view, .. }
                | EngineEvent::FindResult { view, .. }
                | EngineEvent::PermissionRequest { view, .. }
                | EngineEvent::Dialog { view, .. }
                | EngineEvent::DialogCancelled { view, .. }
                | EngineEvent::ScreenPickRequested { view, .. }
                | EngineEvent::PermissionCancelled { view, .. }
                | EngineEvent::CaptureChanged { view, .. }
                | EngineEvent::PageAccessibility { view, .. }
                | EngineEvent::Closed { view } => *view,
                // Not tied to a view (and never queued here).
                EngineEvent::DownloadUpdated(_)
                | EngineEvent::DownloadBlocked { .. }
                | EngineEvent::SiteData(_)
                | EngineEvent::PopupOpened { .. } => {
                    events.push(event);
                    continue;
                }
            };
            let Some(state) = self.views.get_mut(&view) else { continue };
            // Events from a browser we replaced (software fallback) are stale. (The
            // accessibility handler is not told its browser: it reports for the view.)
            if state.browser_id != browser_id && !matches!(event, EngineEvent::PageAccessibility { .. }) {
                continue;
            }
            let tools_of = state.devtools_of;
            match &event {
                EngineEvent::AddressChanged { url, .. } => state.url.clone_from(url),
                EngineEvent::Closed { .. } => {
                    self.net.set_media_view(view, None);
                    self.shared.permissions.drop_view(view);
                    dialogs::drop_view(view);
                    self.shared.screen_approvals.borrow_mut().remove(&view);
                    self.views.remove(&view);
                    if let Some(inspected) = tools_of.and_then(|v| self.views.get_mut(&v)) {
                        inspected.devtools = None;
                        tracing::info!("developer tools closed");
                    }
                }
                _ => {}
            }
            // The tools are no tab: the browser hears nothing of them.
            if tools_of.is_none() {
                events.push(event);
            }
        }
        self.cut_restored_lists(&mut events);
        // Downloads go on when their tab closes, so they aren't filtered by view.
        let downloads = &self.shared.downloads;
        events.extend(downloads.updates.borrow_mut().drain(..).map(EngineEvent::DownloadUpdated));
        events.extend(
            downloads
                .blocked_events
                .borrow_mut()
                .drain(..)
                .map(|(url, reason)| EngineEvent::DownloadBlocked { url, reason }),
        );
        if downloads.cookie_visit_done.replace(false) || downloads.cookie_visit_was_empty() {
            downloads.cookie_visit_started.set(None);
            let sites = downloads.cookie_sites.borrow().iter().map(|(h, n)| (h.clone(), *n)).collect();
            events.push(EngineEvent::SiteData(sites));
        }
        events
    }
}

#[cfg(target_os = "linux")]
#[link(name = "glib-2.0")]
unsafe extern "C" {
    fn g_main_context_iteration(context: *mut std::ffi::c_void, may_block: i32) -> i32;
}

/// Runs whatever is ready on GLib's default main context without blocking. Chromium's
/// Wayland connection (windows it opens itself, like DevTools) is watched by a GLib source
/// that only fires when somebody iterates that context; CEF's external message pump does
/// not, so without this such windows never receive a configure event and never appear.
#[cfg(target_os = "linux")]
fn dispatch_glib_sources() {
    // Bounded: a source that is always ready must not stall the pump.
    for _ in 0..16 {
        // SAFETY: a null context means the default one; may_block = 0 never blocks. Called
        // on the UI thread, which owns the default context's iteration here.
        if unsafe { g_main_context_iteration(std::ptr::null_mut(), 0) } == 0 {
            break;
        }
    }
}

/// No GLib main loop off Linux (Windows: Chromium's own windows run on its message loop).
#[cfg(not(target_os = "linux"))]
fn dispatch_glib_sources() {}

/// The initial size of Chromium's DevTools window (logical pixels).
const DEVTOOLS_SIZE: glam::Vec2 = glam::Vec2::new(1100.0, 760.0);

/// The frontend's name of a panel to start on (`None`: its default).
fn devtools_panel_name(panel: DevToolsPanel) -> Option<&'static str> {
    match panel {
        DevToolsPanel::Default => None,
        DevToolsPanel::Console => Some("console"),
    }
}

/// A copy of `frame` that stays valid after Chromium recycles it (software frames are already
/// our own textures and are returned as they are).
fn keep_frame(device: &wgpu::Device, queue: &wgpu::Queue, frame: &wgpu::Texture) -> wgpu::Texture {
    if frame.usage().contains(wgpu::TextureUsages::COPY_DST)
        || !frame.usage().contains(wgpu::TextureUsages::COPY_SRC)
    {
        return frame.clone();
    }
    let copy = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("discarded view snapshot"),
        size: frame.size(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: frame.format(),
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("snapshot") });
    encoder.copy_texture_to_texture(frame.as_image_copy(), copy.as_image_copy(), frame.size());
    queue.submit([encoder.finish()]);
    copy
}

/// Sets a profile's colour scheme; Chromium passes it to its pages' `prefers-color-scheme`
/// at once, without a reload.
fn apply_color_scheme(context: &RequestContext, dark: bool) {
    use cef::sys::cef_color_variant_t;
    let variant = if dark {
        cef_color_variant_t::CEF_COLOR_VARIANT_DARK
    } else {
        cef_color_variant_t::CEF_COLOR_VARIANT_LIGHT
    };
    // Colour 0: keep Chromium's default accent; only the light/dark mode matters here.
    context.set_chrome_color_scheme(variant.into(), 0);
}

/// Gives a page its colour scheme and force dark mode through DevTools: off-screen views
/// follow neither the profile's scheme nor Chromium's start-up switches by themselves. Both
/// apply at once (pages get a `change` event) and stay for later navigations of the view,
/// across process swaps. Force dark mode only runs while the scheme is dark.
fn apply_page_theme(host: &BrowserHost, dark: bool, darken: bool) {
    emulate_color_scheme(host, dark);
    emulate_force_dark(host, dark && darken);
}

/// Whether a view gets force dark mode: wanted, and its site is not an exception.
fn darkens(force_dark: bool, exempt: bool) -> bool {
    force_dark && !exempt
}

fn emulate_color_scheme(host: &BrowserHost, dark: bool) {
    let (Some(mut params), Some(mut features), Some(mut feature)) =
        (dictionary_value_create(), list_value_create(), dictionary_value_create())
    else {
        return;
    };
    feature.set_string(Some(&"name".into()), Some(&"prefers-color-scheme".into()));
    feature.set_string(Some(&"value".into()), Some(&(if dark { "dark" } else { "light" }).into()));
    features.set_dictionary(0, Some(&mut feature));
    params.set_list(Some(&"features".into()), Some(&mut features));
    host.execute_dev_tools_method(0, Some(&"Emulation.setEmulatedMedia".into()), Some(&mut params));
}

/// Turns Blink's auto dark mode on for the page, or takes the override away (no `enabled`
/// parameter) so the page is as Chromium was started.
fn emulate_force_dark(host: &BrowserHost, on: bool) {
    let Some(mut params) = dictionary_value_create() else { return };
    if on {
        params.set_bool(Some(&"enabled".into()), 1);
    }
    host.execute_dev_tools_method(0, Some(&"Emulation.setAutoDarkModeOverride".into()), Some(&mut params));
}

#[cfg(test)]
mod tests {
    use super::{clipboard_forward, clipboard_forwarded, darkens, extension_switches, on_x11};
    use std::path::PathBuf;

    #[test]
    fn force_dark_skips_the_exempt_sites() {
        assert!(darkens(true, false));
        assert!(!darkens(true, true));
        assert!(!darkens(false, false));
    }

    #[test]
    fn the_clipboard_script_carries_its_secret_and_limit() {
        let forward = clipboard_forward(1234, 500, 900, true);
        assert!(forward.script.contains(&forward.nonce));
        assert!(forward.script.contains("var MAX = 1234;"));
        assert!(!forward.script.contains("__AXION_"));
        // Every run has its own secret.
        assert_ne!(forward.nonce, clipboard_forward(1234, 500, 900, true).nonce);
        assert_eq!(forward.nonce.len(), 32);
    }

    #[test]
    fn the_clipboard_script_sees_copy_events_pages_stop() {
        // Pages stop the `copy` event (the `copy-to-clipboard` package does), so the listener
        // must be in the capture phase to see it at all.
        let script = clipboard_forward(1234, 500, 900, true).script;
        assert!(script.contains("window.addEventListener('copy', begin, true);"));
        assert!(script.contains("window.addEventListener('cut', begin, true);"));
    }

    #[test]
    fn page_copies_are_forwarded_where_chromium_cannot_set_the_clipboard() {
        assert!(clipboard_forwarded(crate::PageCopyMode::Always));
        assert!(!clipboard_forwarded(crate::PageCopyMode::Never));
        assert_eq!(clipboard_forwarded(crate::PageCopyMode::Auto), !on_x11());
    }

    #[test]
    fn extensions_off_disable_the_system() {
        let off = extension_switches(false, &[PathBuf::from("/x")]);
        assert!(off.contains(&("disable-extensions", None)));
        assert!(off.iter().any(|(n, _)| *n == "disable-component-extensions-with-background-pages"));
        // Nothing may re-enable an extension.
        assert!(off.iter().all(|(n, _)| *n != "load-extension" && *n != "disable-extensions-except"));
    }

    #[test]
    fn enabled_extensions_load_the_installed_folders() {
        assert!(extension_switches(true, &[]).is_empty());
        let on = extension_switches(true, &[PathBuf::from("/a"), PathBuf::from("/b"), PathBuf::from("/c,d")]);
        assert_eq!(on, vec![("load-extension", Some("/a,/b".to_owned()))]);
    }
}

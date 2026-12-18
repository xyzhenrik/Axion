//! One browser window: owns the GPU surface, the engine, the UI and the tabs, and routes input
//! between the chrome and the page.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use axion_accounts::Accounts;
use axion_compositor::Icon;
use axion_compositor::{Compositor, ImageDraw, Layer, Rect, Scene};
use axion_config::{Action, Config, ConfigPaths, Key, Keymap, Modifiers, TabBarStyle, ThemeMode, UiLanguage};
use axion_engine::{
    CursorKind, DevToolsOptions, DevToolsPanel, Engine, EngineEvent, InputEvent, MouseButton, NewViewKind,
    ViewId, ViewSize,
};
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_shields::Level;
use axion_tabs::{Lifecycle, MemoryMonitor, TabInfo, Transition};
use axion_ui::{Paint, Theme, Ui, UiCursor, UiEvent, UiInput};
use glam::Vec2;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Fullscreen, Window};

use crate::accounts::{AddAccountSheet, Relaunch, SheetAction};
use crate::avatars::{Avatars, PhotoChooser, PhotoFor};
use crate::chrome::{Chrome, ChromeAction, NowPlaying, PanelItem, Surface, TabItem};
use crate::click_probe;
use crate::desktop::DesktopTheme;
use crate::doc_pip::{DocPipOutcome, DocPipWindow};
use crate::downloads::{self, Downloads};
use crate::dropdown::Dropdown;
use crate::extension_popup::ExtensionPopupCard;
use crate::extensions::Extensions;
use crate::favicons::{FETCH_SIZE, Favicons};
use crate::filedrop::{DropOutcome, FileDrop};
use crate::find::{FindAction, FindBar};
use crate::frame_rate::{self, RefreshWatch};
use crate::group_sheet::GroupSheet;
use crate::home::{HomeAction, HomePage, REFRESH_SCRIPT, is_home_url};
use crate::import::Importer;
use crate::input::{self, ClickCounter};
use crate::lifecycle;
use crate::link_preview::LinkPreview;
use crate::lockscreen::LockScreen;
use crate::menu::{ContextMenus, MenuAction, MenuAnchor, MenuItem, MenuOwner};
use crate::mpris::{Mpris, MprisCommand, Track};
use crate::now_playing::{Art, ArtStore, first_web_url};
use crate::onboarding::Tour;
use crate::page_color::{BandFade, PageTint, TintParams, band_grid, band_lift, band_mix, lightness};
use crate::palette::CommandPalette;
use crate::passwords::{Outcome as PasswordsOutcome, Passwords};
use crate::passwords_panel::{Outcome as WindowOutcome, PasswordsPanel};
use crate::perf_log::{FrameOutcome, PerfLog};
use crate::pip::{PipControl, PipOutcome, PipWindow};
use crate::platform::clipboard::ClipboardReader;
use crate::platform::dragout::{DragOut, Payload};
use crate::platform::pointer::PointerProbe;
use crate::player::{Context as PlayerContext, Control as PlayerControl, Mode as PlayerMode, PlayerModel};
use crate::print_dialog::PrintDialog;
use crate::private::{PrivateLock, TabDrop};
use crate::resize_bench::{self, FrameTimes, Recorder, ResizeBench, ResizeCounters};
use crate::screenshot::{Phase as ShotPhase, ShotTool};
use crate::search_panel::SearchPanel;
use crate::settings::{AccountEntry, AccountInfo, Category, Outcome, PaneId, SettingsPanel};
use crate::shields::ShieldsState;
use crate::suggestions::SuggestionList;
use crate::tabdrag::{TabDrag, Target};
use crate::tabs::{Tab, Tabs};
use crate::tooltip::Tooltip;
use crate::typing_probe;
use crate::update::{InstallMode, Notice, Phase, Updater};
use crate::update_alert::{AlertAction, AlertView, Tone, UpdateAlert};
use crate::url::display_host;
use crate::url::resolve_input;
use crate::window_resize::{Debounce, ResizePacer};
use crate::zoom::{self, SiteZoom};
use screens::playlist_page::Msg as PlaylistMsg;
use screens::popovers::{ExtensionsAction, Kind as PopoverKind};
use shared::{Handle, Shared, StoreHandle};

mod autofill;
mod capture;
mod circuit;
mod city;
mod clear;
mod config_hub;
mod context;
mod crash;
mod data_sync;
mod default_browser;
mod dialogs;
mod ext_popup;
mod file_drag;
mod frame;
mod gestures;
mod import;
mod internal_pages;
mod load_error;
mod network;
mod network_popup;
mod network_requests;
mod onboarding;
mod page_access;
mod page_context;
mod page_fullscreen;
mod page_ime;
mod passkeys;
mod permissions;
mod playlist;
mod process;
mod process_windows;
mod process_work;
mod reading;
mod reading_list;
pub(crate) use reading_list::can_save as reading_list_can_save;
mod registry;
mod responsive;
mod safe_browsing;
pub(crate) mod screens;
mod search;
mod shared;
mod sheets;
mod site_settings;
mod spelling;
mod start;
mod start_widgets;
mod tabgroups;
mod voice;
mod volume;
mod web_select;
mod window_engine;
mod windows;

const DEFAULT_WINDOW_SIZE: (f64, f64) = (1440.0, 900.0);
/// `AXION_RESIZE_LOG`: a resize's timings are logged once no resize came for this long.
/// The least time quitting waits for Chromium while "clear cookies on quit" is on.
const CLEAR_ON_QUIT_LIMIT: Duration = Duration::from_secs(3);

const RESIZE_LOG_QUIET: Duration = Duration::from_millis(500);
/// How long before a `--capture --overview` screenshot the overview opens.
const OVERVIEW_CAPTURE_LEAD: Duration = Duration::from_secs(2);
/// Settings changes are written to disk once they've been still for this long.
const CONFIG_SAVE_DELAY: Duration = Duration::from_millis(250);
/// Saving the open tabs waits until they stop changing for this long.
/// Frame times, logged at debug level every few seconds (`RUST_LOG=axion::browser=debug`).
#[derive(Default)]
struct FrameStats {
    count: u32,
    total: Duration,
    worst: Duration,
    since: Option<Instant>,
    first_serial: Option<u64>,
    /// Time spent applying engine events (`Browser::pump`, without Chromium's own work).
    events: u32,
    events_total: Duration,
    events_worst: Duration,
}

impl FrameStats {
    fn record(&mut self, took: Duration, page_serial: u64) {
        let since = *self.since.get_or_insert_with(Instant::now);
        let first = *self.first_serial.get_or_insert(page_serial);
        self.count += 1;
        self.total += took;
        self.worst = self.worst.max(took);
        if since.elapsed() >= Duration::from_secs(2) {
            tracing::debug!(
                fps = self.count as f32 / since.elapsed().as_secs_f32(),
                avg_ms = self.total.as_secs_f32() * 1000.0 / self.count.max(1) as f32,
                worst_ms = self.worst.as_secs_f32() * 1000.0,
                page_fps = page_serial.saturating_sub(first) as f32 / since.elapsed().as_secs_f32(),
                events_per_s = self.events as f32 / since.elapsed().as_secs_f32(),
                events_ms_per_s = self.events_total.as_secs_f32() * 1000.0 / since.elapsed().as_secs_f32(),
                events_worst_ms = self.events_worst.as_secs_f32() * 1000.0,
                "frames"
            );
            *self = Self::default();
        }
    }
}

/// A running typing probe.
struct ProbeRun {
    spec: typing_probe::Spec,
    started: Instant,
    tracker: typing_probe::Tracker,
    baseline: Option<Vec<u8>>,
    last_serial: u64,
    reported: bool,
}

impl ProbeRun {
    fn new(spec: typing_probe::Spec) -> Self {
        Self {
            spec,
            started: Instant::now(),
            tracker: Default::default(),
            baseline: None,
            last_serial: 0,
            reported: false,
        }
    }

    fn char_due(&self, now: Instant) -> Option<char> {
        let i = self.tracker.sent_count();
        let at = self.started + self.spec.start_after + self.spec.interval * i as u32;
        self.spec.text.chars().nth(i).filter(|_| now >= at)
    }
}

/// A click into a site player that should start it.
struct SiteClick {
    view: ViewId,
    player: String,
    tries: u32,
    at: Instant,
}

/// How long a click into a site player gets to start it before we click again.
/// How long after a pause it is checked that nothing plays again.
const PAUSE_CHECK: Duration = Duration::from_millis(700);
const SITE_CLICK_RETRY: Duration = Duration::from_millis(1200);
const SITE_CLICK_TRIES: u32 = 3;
const DAY_SECONDS: i64 = 24 * 60 * 60;

/// While the page's frame is smaller than its rectangle, the column this far (logical px)
/// from the frame's right edge fills the rest: just left of a classic scrollbar.
const EDGE_SAMPLE_INSET: f32 = 20.0;

/// Time between the steps of a capture's `--open=a,b`.
const OPEN_STEP_INTERVAL: Duration = Duration::from_millis(2500);
const SESSION_SAVE_DELAY: Duration = Duration::from_secs(2);
/// A window that does not write the session hands its part to the driver this often (half
/// the save delay: a change is written within about 1.5 save delays).
const SESSION_PUBLISH_DELAY: Duration = Duration::from_secs(1);

/// What a background read of the session brings (see [`Browser::session_tick`]).
struct SessionFetch {
    /// The database, opened by the read because the start could not open it.
    store: Option<axion_store::Store>,
    read: crate::session_guard::SessionRead,
}

/// The session as it is written: see [`Browser::save_session_if_due`].
#[derive(Clone, Debug, PartialEq, Eq)]
struct SessionSnapshot {
    tabs: Vec<axion_store::SessionTab>,
    active: usize,
    groups: Vec<axion_store::SessionGroup>,
    folded: bool,
    private_folded: bool,
    /// The process's other windows as they last published themselves (the driver's
    /// snapshot only; see `process_windows.rs`).
    windows: Vec<axion_store::SessionWindow>,
}
/// How many of the saved session's tabs are pinned (they come first), in the profile's meta.
/// A page whose renderer ends is reloaded at most this often.
const RENDERER_RELOAD_GAP: Duration = Duration::from_secs(10);
/// Most bookmarks a sidebar search lists.
const PANEL_SEARCH_LIMIT: usize = 1000;
/// The History panel's clear button, and what it says while asking to confirm.
const CLEAR_HISTORY: &str = tr_mark("Clear History…");
const CLEAR_HISTORY_CONFIRM: &str = tr_mark("Click Again to Clear");
/// Pixels per wheel notch.
pub(crate) const LINE_SCROLL: f32 = 100.0;

/// The chrome turns dark on pages whose colour is darker than this.
const DARK_BELOW: f32 = 0.5;

/// The toolbar's and tab bar's tint from the page's top band (see `Browser::tint_bars`).
struct BarTint {
    /// The colours shown (per band cell), easing toward the page's.
    fade: BandFade,
    /// The page's top band as last measured and blurred (per cell), on the tab `view`.
    page: Option<Vec<[f32; 3]>>,
    view: Option<ViewId>,
    /// The tab, frame and grid size last sent to the probe (measured again when it changes).
    measured: Option<(ViewId, u64, u32, u32)>,
    /// Columns of the grid in `shown` (its rows follow from the length).
    cols: u32,
    /// The tab a measurement is in flight for.
    probing: Option<ViewId>,
    /// When the colours last stepped.
    stepped: Instant,
    /// The colours in the texture (sRGB bytes), and the texture (none while all neutral).
    shown: Vec<[u8; 3]>,
    texture: Option<wgpu::TextureView>,
    /// Counts changes of `shown`: the frame skip compares it (the texture keeps its identity).
    version: u64,
    /// `shown` changed since the glass last captured beside it; `settled`: it stopped changing.
    changed: bool,
    settled: bool,
}

impl BarTint {
    fn new() -> Self {
        Self {
            fade: BandFade::default(),
            page: None,
            view: None,
            measured: None,
            cols: 1,
            probing: None,
            stepped: Instant::now(),
            shown: Vec::new(),
            texture: None,
            version: 0,
            changed: false,
            settled: false,
        }
    }
}

pub struct Options {
    /// Tabs to open; the first one is active. Empty opens the homepage.
    pub urls: Vec<String>,
    /// Open the tab overview shortly before `--capture` (for screenshots of it).
    pub overview: bool,
    /// Type this into the address field shortly before `--capture` (for screenshots of it).
    pub address: Option<String>,
    /// Open this UI (`menu`, `history`, `bookmarks`) shortly before `--capture`.
    pub open: Option<String>,
    /// How long before the capture `--open`/`--address`/`--overview` happen (default 2 s);
    /// short leads catch animations mid-way.
    pub lead: Option<Duration>,
    /// Save a screenshot here after `capture_after`, then quit.
    pub capture: Option<PathBuf>,
    pub capture_after: Duration,
    /// Initial window size in logical pixels.
    pub size: Option<(f64, f64)>,
    /// Initial window position (physical px; X11 only), and whether it starts maximized.
    pub position: Option<(i32, i32)>,
    pub maximized: bool,
    /// The account to open (`--account=ID`); the last one used otherwise.
    pub account: Option<String>,
    /// A new window was asked for (`--new-window`, the desktop's New Window action): a request
    /// to the running Axion, which opens it in its process (with none running, this is the
    /// first window).
    pub new_window: bool,
    /// The window shows private tabs and closes with the last one (`--private-window`).
    pub private_window: bool,
    /// Show the first-run introduction (`--onboarding`), whatever the profile says.
    pub onboarding: bool,
    /// Run the scripted resize benchmark (`--bench-resize`, see `resize_bench`), then quit.
    pub bench_resize: bool,
    /// Wakes the event loop when the engine has work.
    pub waker: Option<axion_engine::cef::Waker>,
    /// Test aid (`--quit-after=SECS`): closes the window like the user would, after this long.
    pub quit_after: Option<Duration>,
    /// A window opened in a running process (see `browser/windows.rs`): it never restores the
    /// session or runs the process's start work.
    pub in_process: bool,
    /// With `in_process`: the window is made for a tab that moves into it, and opens no tab
    /// of its own.
    pub adopting: bool,
}

pub struct Browser {
    window: Arc<Window>,
    /// Screen reader support for the window's interface (`crate::a11y`), when on.
    access: Option<crate::a11y::WindowAccess>,
    /// The visible tab's page for screen readers (`crate::page_access`), while one listens.
    page_access: Option<crate::page_access::PageAccess>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface_config: wgpu::SurfaceConfiguration,
    compositor: Compositor,
    /// The `axion-kit` screens and their compositor (see `screens` and `crate::kit_host`).
    kit: crate::kit_host::KitHost<screens::Msg>,
    /// What the kit screens showed last (a change builds them again).
    kit_view: Option<screens::View>,
    /// Whether the kit was last told the window is in front.
    kit_window_active: Option<bool>,
    /// Whether the window lets the IME in (a kit text input has the focus).
    kit_ime_allowed: bool,
    /// The area last given to the input method (logical px), to tell it only what changed.
    ime_area: Option<(Vec2, Vec2)>,
    /// Which page fields take input-method text, and where their carets are.
    page_ime: crate::page_ime::PageIme,
    /// The toolbar's state that is not layout: the address being edited, the indicators.
    toolbar_ui: screens::ToolbarUi,
    /// The address text as of the last kit frame (what was typed, for inline completion).
    address_typed: String,
    /// The kit's address field had the focus at the end of the last kit frame.
    kit_address_seen_focus: bool,
    /// A tab of the kit tab bar being dragged, and one whose drag was cancelled (Escape).
    bar_drag: Option<screens::Dragging>,
    /// The sidebar list's dragged tab (a kit drag).
    sidebar_drag: Option<screens::sidebar::Dragging>,
    bar_drag_out: Option<ViewId>,
    /// A tab of the kit tab bar let go (or put back): it stays lifted while it slides into
    /// place (`true`: let go just now, its slide starts with the next frame).
    bar_settling: Option<(ViewId, bool)>,
    /// Customize Toolbar: the toolbar's edit mode while it is on.
    toolbar_edit: Option<screens::toolbar_edit::EditMode>,
    /// Closed with the pointer on the tab bar: the tabs keep this width until it leaves
    /// (`tabs.keep_width_while_closing`).
    tab_hold: Option<f32>,
    /// The site icons registered with the kit, and the `Favicons` generation they are from.
    kit_images: (u64, std::collections::HashSet<u64>),
    /// The file-type icons registered with the kit (downloads rows).
    file_icons: crate::file_icons::FileIcons,
    /// The images the kit's sidebar has registered (site icons, the account picture).
    sidebar_images: std::collections::HashSet<u64>,
    /// What the old layers under the kit were when last drawn (see `screens::UnderTracker`).
    under: screens::UnderTracker,
    /// The process's engine, as this window reaches it (see `window_engine.rs`).
    engine: window_engine::WindowEngine,
    ui: Ui,
    chrome: Chrome,
    /// The tab overview (`screens::overview`).
    overview: screens::overview::Overview,
    suggestions: SuggestionList,
    shields: Handle<ShieldsState>,
    /// Safe Browsing: the lists, their matching and the user's exceptions.
    safe: Arc<axion_safebrowsing::SafeBrowsing>,
    /// The Safe Browsing list update state last given to Settings.
    safe_status: axion_safebrowsing::UpdateStatus,
    /// Ids for the entries of blocked downloads (they have none from the engine).
    next_blocked_download: u32,
    /// The toolbar's popovers on the kit (`screens::popovers`): which one is open.
    popovers: screens::popovers::PopoverUi,
    /// The privacy network: connections, routes, the kill switch (see `crate::network`).
    net: Shared<crate::network::NetworkState>,
    /// The Tor circuit of the page, from the circuit button.
    /// The Tor circuit popover is open (`browser/screens/circuit.rs`).
    circuit_open: bool,
    circuit_refreshed: Instant,
    /// What the address field's network chip shows now.
    chip_shown: Option<crate::network::ChipState>,
    /// The file chooser for WireGuard configs.
    conf_chooser: crate::network::ConfChooser,
    downloads_ui: screens::downloads::DownloadsUi,
    /// Chrome extensions: the installed list, and the popover of the toolbar's puzzle piece.
    extensions: Shared<Extensions>,
    /// The open extension popup (its own off-screen view) and the card it is drawn in.
    ext_popup: Option<ext_popup::ExtPopup>,
    ext_popup_card: ExtensionPopupCard,
    /// The extension whose details the popover shows (else the list).
    extensions_details: Option<String>,
    /// The details' Remove button was clicked once.
    extensions_confirm_remove: bool,
    /// Site permissions: the prompt, the recording indicator's popover and the decisions.
    permissions: permissions::PermissionsUi,
    /// The language dropdowns of Settings.
    dropdown: Dropdown,
    /// The list of a web page's `<select>` and the page's request it answers.
    select_list: Dropdown,
    web_select: Option<(ViewId, crate::web_select::Open)>,
    autofill: crate::autofill::Autofill,
    updater: Shared<Updater>,
    update_alert: UpdateAlert,
    /// Voice input (the microphone buttons), and whether the alert shown is its question,
    /// progress or error.
    voice: crate::voice::Voice,
    voice_alert: Option<voice::AlertKind>,
    print_dialog: PrintDialog,
    shot: ShotTool,
    snap: capture::CaptureState,
    /// The graphics settings' confirmation (shared GPU memory on AMD) is showing in the alert.
    gpu_confirm: bool,
    /// Crash reports of an earlier run that the alert offers (see `browser/crash.rs`).
    crash_offer: Option<Vec<std::path::PathBuf>>,
    crash_offer_checked: bool,
    /// The list sheet whose "Delete N entries?" confirmation the alert shows.
    sheet_delete_confirm: Option<crate::list_sheet::SheetKind>,
    /// What the GPU session actually uses (Settings › Hardware, diagnostics).
    hardware_status: Shared<crate::hardware::Status>,
    /// The running update's progress lines are refreshed on this schedule (and the bar moves).
    update_progress_at: Instant,
    update_progress_tick: u32,
    /// The filter list update state last given to Settings (to see when it changes).
    filter_status: axion_shields::UpdateStatus,
    /// Where the install stood when the About page was last drawn.
    update_phase: Phase,
    /// The app icon as a texture for the About page (made when first needed, per tile).
    about_icon: Option<crate::home::Image>,
    /// The tile the window icon, About page and welcome tour show now (`appearance.app_icon`
    /// and the effective light/dark of the chrome).
    app_icon: crate::app_icon::Variant,
    tooltip: Tooltip,
    /// The bubble that shows where the hovered link leads.
    link_preview: LinkPreview,
    /// What the sidebar panel's search field held when the list was last built.
    panel_query: String,
    find: FindBar,
    /// Responsive Design Mode's settings of each tab it is on for (`browser/responsive.rs`).
    responsive: std::collections::HashMap<ViewId, crate::responsive::Responsive>,
    /// Its toolbar's width, height and user agent fields while they are edited.
    responsive_edits: responsive::Edits,
    /// The scale the shown tab's device was last emulated at.
    responsive_scale_sent: Option<f32>,
    palette: CommandPalette,
    /// Search Everything (Ctrl+K).
    search_panel: SearchPanel,
    /// The newest lookup the panel asked for.
    panel_generation: u64,
    /// What the suggestion worker was told of the open tabs, Settings and commands.
    search_sent: search::SearchSent,
    /// Files dragged over the window from the desktop.
    file_drop: FileDrop,
    /// Starts drags of a tab's link into other apps (see `platform::dragout`); `None` before it
    /// was connected or where the display server does not allow it.
    drag_out: Option<DragOut>,
    /// Touchpad gestures: swipes through history, pinch zoom (see `gestures.rs`).
    touch: gestures::Touch,
    /// How often connecting `drag_out` was tried, and when last.
    drag_out_tries: u8,
    drag_out_tried_at: Option<Instant>,
    /// Asks the X server where the pointer is during such a drag (made on first use).
    pointer_probe: Option<PointerProbe>,
    /// Test aid: where a simulated file drag is (window, logical px), instead of the pointer.
    file_drag_at: Option<Vec2>,
    /// Clipboard reads for pastes into pages (where the engine can't read it itself).
    clipboard_reader: ClipboardReader,
    /// Pastes into the chrome's text fields (the address, searches), read off the main thread
    /// like the page's: the app owning the clipboard may take long to send it.
    field_paste: ClipboardReader<axion_ui::taffy::NodeId>,
    /// The address field whose pending paste is a "Paste and Go" (its menu row).
    paste_and_go: Option<axion_ui::taffy::NodeId>,
    /// Reads of the clipboard that pages asked for (`navigator.clipboard.readText()`), by page
    /// and request id.
    page_reads: ClipboardReader<(ViewId, String)>,
    player: PlayerModel,
    /// The cover the kit's player was given (`screens::player::COVER_IMAGE`).
    player_cover_shown: Option<wgpu::TextureView>,
    /// The page that holds the window's fullscreen, and when it ends (`page_fullscreen`).
    page_fs: page_fullscreen::PageFullscreen,
    /// The view shown last frame (`media.auto_pip_on_tab_switch`).
    auto_pip_last: Option<ViewId>,
    /// The Now Playing artwork generation the kit was given (`screens::now_playing::ART_IMAGE`).
    now_art_registered: u64,
    /// Reader view and page translation: buttons, popovers, backends.
    reading: reading::ReadingUi,
    /// The Playlist: its videos, and its page, popover and thumbnails.
    playlist: crate::playlist::Playlist,
    playlist_ui: playlist::PlaylistUi,
    start_ui: start::StartUi,
    /// The active page's last reported scroll position (CSS px).
    /// Frames saved so far by the `AXION_CAPTURE_FRAMES` debug aid.
    capture_frame: u32,
    /// Typing latency probe (`AXION_TYPE_PROBE`, see `typing_probe`).
    probe: Option<ProbeRun>,
    /// Clicks still to make into the page (`AXION_CLICK_PROBE`, see `click_probe`), and when
    /// the run started.
    click_probe: (Instant, std::collections::VecDeque<click_probe::Click>),
    /// Those frames, kept in memory until the sequence is complete (saving each one at once
    /// would stall the frame loop and change the timing being looked at).
    captured_frames: Vec<image::RgbaImage>,
    /// Picture in Picture (made with the first one; its window only exists while PiP is on).
    pip: Option<PipWindow>,
    /// A site's own Document Picture-in-Picture window (its popup view), while one is open.
    doc_pip: Option<DocPipWindow>,
    /// When the Now Playing card's clock moves on next (`tick_now_playing`).
    now_tick_at: Option<Instant>,
    /// The last Now Playing pick that was logged.
    now_pick_logged: Option<String>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    site_click: Option<SiteClick>,
    /// The view whose pause is checked a moment later (see `verify_pause`).
    pause_check: Option<(ViewId, Instant)>,
    frame_stats: FrameStats,
    /// The tab whose media the Now Playing card and the desktop (MPRIS) show.
    now_playing: Option<ViewId>,
    /// The Now Playing card's artwork.
    now_art: ArtStore,
    mpris: Option<Shared<Mpris>>,
    /// The desktop notification for failed media downloads (started with the first failure).
    download_notice: Option<crate::download_notice::Notifier>,
    memory: Handle<MemoryMonitor>,
    gpu_watch: Handle<axion_tabs::GpuWatch>,
    /// How many GPU process restarts this window has repainted for.
    gpu_restarts_seen: u32,
    /// Axion's own pages (task manager, bookmark manager, flags ...), see `internal_pages.rs`.
    internal: Shared<crate::internal::State>,
    lifecycle_checked: Instant,
    /// What the profile holds of the session now (`None` before the first write): the session is
    /// written when what is open differs from it, so no change of tabs or groups can be missed.
    saved_session: Option<SessionSnapshot>,
    session_checked: Instant,
    /// Whether the stored session was read in this process: until it was, nothing is written
    /// to it (see [`crate::session_guard`]).
    session_guard: crate::session_guard::SessionGuard,
    /// A background read of the session that failed at the start (and the retry's schedule).
    session_fetch: Option<std::sync::mpsc::Receiver<SessionFetch>>,
    session_retry_at: Option<Instant>,
    /// Background rounds that failed since the start (the backoff grows with it).
    session_rounds: u32,
    session_waker: Option<axion_engine::cef::Waker>,
    /// The unsaved state the last recovery dump held (so a stuck session dumps it once).
    session_dumped: Option<SessionSnapshot>,
    settings: SettingsPanel,
    passwords: Shared<Passwords>,
    /// Passkeys: WebAuthn ceremonies of the tabs (their credentials live in `passwords`).
    passkeys: Shared<crate::passkeys::Passkeys>,
    /// The Passwords panel (in the window's kit; the vault is `passwords`).
    passwords_panel: PasswordsPanel,
    /// History and Downloads as sheets (`general.list_sheets`).
    history_sheet: crate::list_sheet::ListSheet,
    /// Reads, searches and deletes History for its sheet off the UI thread (`list_worker`).
    list_worker: Option<crate::list_worker::ListPort>,
    /// Looks up the address bar's suggestions and inline completion off the UI thread
    /// (`suggest_worker`).
    suggest_worker: Option<crate::suggest_worker::SuggestPort>,
    /// The newest suggestion lookup asked for: older answers are dropped.
    suggest_generation: u64,
    /// The text typed at the end of the address field whose inline completion is on its way.
    completion_wanted: Option<String>,
    /// The newest History load asked for: older answers are dropped.
    list_generation: u64,
    /// Whether the answer to the newest load keeps the scroll position.
    list_keep_scroll: bool,
    /// The History sheet's clear button was clicked once (the second click clears).
    /// The History sheet's clear form while it is shown.
    history_clear: Option<screens::history::ClearForm>,
    /// What the open registry menu is about (see `context_registry`).
    menu_target: Option<crate::context_registry::Target>,
    /// Unsaved settings changes since this time (saving is throttled while dragging).
    config_dirty_since: Option<Instant>,
    /// The process settings' generation this window's `config` is at (see `config_hub.rs`).
    config_seen: u64,
    /// The process's settings this window's copy started from: its unsaved edits are the keys
    /// that differ from it (merged by key, see `config_hub::merge_edits`).
    config_base: Config,
    /// URLs of the open sidebar panel's rows, by index.
    panel_urls: Vec<String>,
    /// The open sidebar panel, and whether its clear button asks for confirmation.
    panel: Option<(Panel, bool)>,
    favicons: Favicons,
    downloads: Shared<Downloads>,
    /// Importing from other browsers into this account's store.
    importer: Shared<Importer>,
    /// Exporting and importing bookmarks and history as files.
    exchanger: Shared<crate::exchange::Exchanger>,
    /// Optional encrypted sync through a folder.
    sync: Shared<crate::sync::SyncRunner>,
    /// History and bookmarks; `None` if the database couldn't be opened (browsing still works).
    store: StoreHandle,
    /// Sites' remembered page zoom (see `zoom`): the process's.
    site_zoom: Shared<SiteZoom>,
    last_frame: Instant,
    tabs: Tabs,
    /// The other tab group (normal tabs while in private mode, and vice versa).
    parked: Tabs,
    private_mode: bool,
    /// The accounts file and the account this window shows.
    accounts: Shared<Accounts>,
    account_id: String,
    add_account: AddAccountSheet,
    /// The sheet that names a tab group.
    group_sheet: GroupSheet,
    /// Page dialogs, certificate errors, HTTPS-first and the page info popover.
    dialogs: dialogs::DialogsUi,
    /// Sites muted by "Mute Site" (hosts).
    muted_sites: Shared<std::collections::HashSet<String>>,
    /// What the preference pages hand to the engine (sites' own choices, languages, fonts...).
    site_prefs: site_settings::SitePrefs,
    /// The tab group whose header menu is open.
    context_group: Option<u32>,
    /// The welcome tour (see `crate::onboarding`; built in the window's kit).
    onboarding: Tour,
    /// Profile pictures as textures, and the file chooser to pick one.
    avatars: Avatars,
    photo_chooser: PhotoChooser,
    /// The picture chosen in the Add Account sheet (already cropped and scaled).
    new_account_photo: Option<image::RgbaImage>,
    /// Set when switching accounts: the window closes and Axion starts again in the other one.
    relaunch: Option<Relaunch>,
    /// Whether the account (its vault) was unlocked last time we looked; private tabs follow.
    account_unlocked: bool,
    lock: PrivateLock,
    lock_screen: LockScreen,
    /// Whether the lock screen is up, and where (to only relayout on change).
    lock_shown: Option<Rect>,
    /// A normal tab dropped into the locked private tabs: it moves there (to this index) once
    /// the account password is entered.
    pending_move: Option<(ViewId, usize)>,
    /// The plane the sidebar is drawn before (its place while nothing is locked).
    sidebar_before: Option<axion_ui::taffy::NodeId>,
    tab_drag: TabDrag,
    /// Capture aid (`--open=close-burst:N`): the shown tab is closed once per frame, N times.
    close_burst: u32,
    /// Right-click menus of tabs and bookmarks, and the tab (view, private) one was opened for.
    context_menus: ContextMenus,
    context_tab: Option<(ViewId, bool)>,
    /// What the open page menu (right click inside the page) is about.
    page_context: Option<page_context::PageContext>,
    /// The view whose "Copy Image" is waiting for its picture.
    copy_image: Option<ViewId>,
    /// Bookmarks were added, edited or removed (the start page's tiles reload).
    bookmarks_changed: bool,
    /// The process's bookmarks generation this window's start page last read at
    /// (`Process::bookmarks_generation`: a change in any window reaches every window).
    bookmarks_seen: u64,
    config: Config,
    keymap: Keymap,
    paths: Handle<ConfigPaths>,
    /// The account's profile directory (`window.toml` lives in it).
    profile_dir: PathBuf,
    /// Launches of Axion on this profile that were handed to this window (`crate::instance`).
    launches: Shared<Option<crate::instance::Inbox>>,
    /// `flush_for_exit` ran.
    exit_flushed: bool,
    /// A private window (`--private-window`, New Private Window, a private tab moved to a
    /// window of its own): it shows private tabs and closes with the last one.
    private_window: bool,
    /// Wakes the event loop when a drag out of the window ends (`Options::waker`).
    drag_waker: Option<axion_engine::cef::Waker>,
    /// Who the system's default browser is, and the hint to change it.
    default_browser: Shared<default_browser::DefaultBrowser>,
    /// What `window.toml` holds (or will hold once `window_state_dirty` is due).
    window_state: axion_config::WindowState,
    /// This window's place among the process's windows: its state is `window.toml` (0) or
    /// `window-N.toml` (see `WindowState::path_of_slot`).
    window_slot: u32,
    window_state_dirty: Option<Instant>,
    /// Tells the shutdown watchdog that our own data is saved (see `shutdown`).
    shutdown_guard: Option<crate::shutdown::Guard>,
    quit_at: Option<Instant>,
    /// When each view's page was last reloaded after its renderer ended.
    renderer_reloads: std::collections::HashMap<ViewId, Instant>,
    /// Pages that could not be loaded and the navigation timeout (see `load_error.rs`).
    load_errors: load_error::LoadErrors,
    dark: bool,
    /// The desktop's light/dark preference (for `theme = "auto"`) and the last value seen.
    desktop_theme: DesktopTheme,
    desktop_dark: Option<bool>,
    modifiers: Modifiers,
    /// Pointer position in logical pixels.
    pointer: Option<Vec2>,
    /// A mouse press that started on the chrome keeps going to the chrome until release.
    pointer_captured_by_ui: bool,
    pointer_on_page: bool,
    clicks: ClickCounter,
    /// The window's own frame: focus, corners, the toolbar as a title bar.
    frame: frame::FrameState,
    page_cursor: CursorKind,
    clipboard: Option<arboard::Clipboard>,
    tabs_changed: bool,
    layout_size: Vec2,
    capture: Option<(PathBuf, Instant)>,
    /// The window colour around the page (`appearance.tint_from_page`), changing between
    /// the pages' colours.
    window_tint: Option<[f32; 4]>,
    /// Each page's own colour (theme colour or measured once per load).
    page_colors: PageTint,
    /// Views whose page paints a dark background of its own (`PageMeta::own_dark`): force dark
    /// mode skips them (`preferences.accessibility.force_dark_skip_dark_pages`).
    own_dark_views: std::collections::HashSet<ViewId>,
    /// The toolbar's and tab bar's colours (`appearance.tint_mode = top`; see `tint_bars`).
    bar_tint: BarTint,
    /// The start page (`axion://home/`).
    home: HomePage,
    /// The Playlist's media view page (`axion://media/`) and its sources.
    media_service: Arc<crate::media_view::MediaService>,
    /// Settings has asked for the start page backgrounds' thumbnails (textures are made from
    /// then on), and the backgrounds generation it last listed.
    home_thumbnails: bool,
    backgrounds_listed: Option<u64>,
    /// When to open the overview for a `--capture --overview` screenshot.
    overview_at: Option<Instant>,
    /// Capture aid `overview-flip:MS:MS…`: the overview toggles again at each of these times
    /// (a zoom reversed mid-flight).
    overview_flips: Vec<Instant>,
    address_at: Option<(Instant, String)>,
    open_at: Option<(Instant, String)>,
    /// Search engine icons being fetched for the start page (once per run).
    engine_icons: Option<std::sync::mpsc::Receiver<crate::engine_icons::EngineIcon>>,
    /// Icons of the saved logins' sites being fetched for the Passwords list.
    password_icons: Option<std::sync::mpsc::Receiver<crate::engine_icons::EngineIcon>>,
    /// SVG site icons being rewritten for the chrome's colour scheme.
    svg_icons: crate::svg_icons::SvgIcons,
    /// Capture aid "sweep:X1:Y1:X2:Y2:N": the pointer moves from one point to the other in N
    /// steps, one per frame (start, end, steps, steps done).
    sweep: Option<(Vec2, Vec2, u32, u32)>,
    /// Capture aid "wheel:N": the page gets a wheel event at its centre every frame for N
    /// frames, down then back up (frames left), to measure scrolling (input → page frame).
    wheel_frames: u32,
    /// F11 fullscreen: when the pointer resting at the top edge brings the bars back.
    fullscreen_reveal_at: Option<Instant>,
    /// `--bench-resize`: the scripted run; `AXION_RESIZE_LOG=1`: frame timings of each real
    /// resize (logged once it has been still for `RESIZE_LOG_QUIET`), and the counters both use.
    resize_bench: Option<ResizeBench>,
    /// What the window shows (see `ui.skip_unchanged_frames`): the presented scene's
    /// fingerprint and its textures (held so no new view takes their identity), when the next
    /// frame is due after a skipped one (no present waited for the display), the display's
    /// frame interval, and the frames skipped so far.
    shown_fingerprint: Option<u64>,
    shown_textures: Vec<wgpu::TextureView>,
    /// The shown page frame's texture and a view of it, kept while the texture is the same.
    page_view: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// Views of the tab overview's thumbnails, kept while their textures are the same (see
    /// `texture_views`).
    overview_views: crate::texture_views::ViewCache<ViewId>,
    /// The same for the Playlist player's picture.
    playlist_views: crate::texture_views::ViewCache<ViewId>,
    /// The shown scene's layer fingerprints (trace logging only).
    shown_layers: Vec<u64>,
    idle_redraw_at: Option<Instant>,
    /// A kit widget (key path) that takes the keyboard once it is built (a sheet's search field).
    kit_focus_after_build: Option<String>,
    /// Frames skipped as unchanged in a row (see `ui.idle_frames_before_slowing`).
    idle_skips: u32,
    /// The page frame count and the time of the earliest timer (a blinking caret, a tooltip
    /// delay) at the last skipped frame. When the next frame is drawn because that timer is due,
    /// with no input or page frame in between, it does not end the idle state (`idle_skips`
    /// stays): a caret blinking twice a second used to bring back thirty frames at the display's
    /// rate after each toggle.
    timer_idle: Option<(u64, Instant)>,
    /// Whether the pointer was hidden with the fullscreen player's controls at the last check.
    player_pointer_hidden: bool,
    frame_interval: Duration,
    /// Notices the window's monitor's refresh rate changing (see `frame_rate`).
    refresh_watch: RefreshWatch,
    /// Pacing with several windows in the loop (`frame_rate::shared_loop_due`): whether the
    /// loop holds more than this window, whether the display server paces this window with
    /// frame callbacks (Wayland), and when its last presented frame got its swapchain image
    /// (with Fifo that is when the display let one go: the refresh's phase).
    several_windows: bool,
    server_paced: bool,
    last_frame_at: Option<Instant>,
    acquired_at: Option<Instant>,
    /// The opening animation of a window made for a moved tab (`windows::GrowIn`).
    grow_in: Option<windows::GrowIn>,
    /// Activation tokens asked for windows this window opened (they arrive as events).
    activation_for: Vec<(winit::event_loop::AsyncRequestSerial, shared::WindowId)>,
    /// When this window, raised for another app's link with the launcher's activation token,
    /// stops waiting for the focus and asks KWin instead (`window.raise_check_ms`).
    raise_check: Option<Instant>,
    frames_skipped: u64,
    frames_presented: u64,
    /// The engine's page frame count at the last pump.
    pumped_page_frames: u64,
    /// The window's newest size, applied by the next frame (see `apply_window_size`).
    pending_window_size: Option<winit::dpi::PhysicalSize<u32>>,
    /// The shown view's resizes, one at a time, and the background tabs' once the window is
    /// still (see `pace_page_resizes`).
    page_pacer: ResizePacer,
    /// The size the shown page was last asked to take (a relayout that keeps it asks nothing).
    shown_size: crate::window_resize::SizeMemo,
    paced_view: Option<ViewId>,
    background_resize: Debounce,
    resize_log: Option<(Recorder, Instant)>,
    resize_log_enabled: bool,
    resize_counters: ResizeCounters,
    frame_times: FrameTimes,
    /// `AXION_PERF_LOG=1`: a line per second about frames, pages, GPU and CPU (see `perf_log`).
    perf_log: Option<PerfLog>,
    /// The swapchain's present mode as configured, for the perf log.
    present_mode: String,
    /// `AXION_TRACE_NEWWINDOW`: the window made for a tab was just revealed; the next present
    /// is logged (see `nwtrace`).
    revealed_trace: bool,
    /// Quit was asked for (the whole app, not only this window).
    quit_app: bool,
    /// Windows this window asked the loop to open in the process (see `windows.rs`).
    window_requests: Vec<windows::WindowRequest>,
    /// A capture of a window opened in the process (test aid): saving it does not quit.
    capture_keeps_running: bool,
    /// The process this window belongs to (its state is shared with the account's other
    /// windows through the handles above; see `browser/process.rs`).
    process: Rc<process::Process>,
}

/// Whether windows can be transparent here (Wayland): X11 drivers offer no alpha for a surface.
fn transparent_windows(event_loop: &ActiveEventLoop) -> bool {
    #[cfg(target_os = "linux")]
    {
        use winit::platform::wayland::ActiveEventLoopExtWayland as _;
        event_loop.is_wayland()
    }
    // Windows: the DX12 swap chain is opaque, so Axion never rounds the corners itself (DWM
    // does, see `platform::windows::frame_attributes`), and a transparent window would only
    // cost DWM a blur-behind surface.
    #[cfg(not(target_os = "linux"))]
    {
        let _ = event_loop;
        !cfg!(windows)
    }
}

impl Browser {
    pub fn new(event_loop: &ActiveEventLoop, mut options: Options) -> Result<Self> {
        let (process, startup) = process::Process::start(event_loop, &mut options)?;
        Self::open(&Rc::new(process), startup, options)
    }

    /// Builds the window on a started process (see `browser/process.rs`: what is process
    /// state and what is window state). Today it also takes what the process start made for
    /// the first window (its native window and surface, and the state not shared by handle yet).
    fn open(process: &Rc<process::Process>, startup: process::Startup, options: Options) -> Result<Self> {
        let process::Startup {
            accounts_file,
            config_file,
            keymap,
            first_window:
                process::FirstWindow {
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
        } = startup;
        if let Some(access) = &access {
            access.set_waker(options.waker.clone());
        }
        let server_paced = crate::platform::is_wayland_window(&window);
        // The window's copies of (and handles to) the process's state.
        let config = process.config_hub.config();
        let config_seen = process.config_hub.generation();
        let paths = process.config_hub.paths().clone();
        let account_id = process.account_id.clone();
        let (instance, adapter, device, queue) = (
            process.instance.clone(),
            process.adapter.clone(),
            process.device.clone(),
            process.queue.clone(),
        );
        let profile = process.profile.clone();
        let https_state = process.https_state.clone();
        let engine = process.window_engine();
        let window_number = engine.window().0;
        let window_slot = process.views.take_slot();
        let desktop_theme = process.desktop_theme.get_or_init(DesktopTheme::start).clone();
        let dark = is_dark(&config, &window, desktop_theme.dark());
        let scale = window.scale_factor() as f32;
        let mut ui = Ui::new(Theme::new(&config, dark), scale);
        crate::nwtrace::mark("new.ui");
        let compositor = Compositor::new(&device, &queue, format, &mut ui.fonts());
        crate::nwtrace::mark("new.compositor");
        crate::logging::stage("compositor ready");
        let queue = queue.clone();
        let mut chrome = Chrome::build(&mut ui, &config);
        if config.window.restore_panels && options.capture.is_none() {
            chrome.restore_panels(&mut ui, &saved_window);
        }
        crate::nwtrace::mark("new.chrome");
        let suggestions = SuggestionList::default();
        let reading = reading::ReadingUi::build(process.translation_models.clone(), &config);
        // The popup's card is a plane of its own on the root, built after the chrome's anchor
        // planes: the kit draws between the anchors and the planes after them, so the card is
        // above the kit's screens (Start page, sidebar, toolbar) and not hidden under them.
        let ext_popup_card = ExtensionPopupCard::build(&mut ui);
        crate::nwtrace::mark("new.reading");
        let permissions = permissions::PermissionsUi::build(process.site_permissions.clone());
        let find = FindBar::default();
        let palette = CommandPalette::default();
        let lock_screen = LockScreen::default();
        let mut settings = SettingsPanel::new();
        settings.set_hardware(process.hardware_status.borrow().clone());
        let history_sheet = crate::list_sheet::ListSheet::new();
        let lock = PrivateLock::new();
        let mut favicons = Favicons::new(device.clone(), queue.clone(), Some(profile.join("favicons")));
        favicons.set_dark(dark);
        favicons.set_contrast(config.appearance.favicon_contrast);
        favicons.set_max_in_memory(config.ui.max_site_icons_in_memory as usize);
        crate::nwtrace::mark("new.favicons");
        // (The process moved an old background image into the backgrounds and gave the engine
        // the internal pages, this start page's service among them.)
        let home = HomePage::with_service(&profile, process.home_service.clone());
        crate::nwtrace::mark("new.home");
        let mut playlist = crate::playlist::Playlist::new(&profile);
        playlist.rate = f64::from(config.media.default_playback_speed.clamp(0.25, 4.0));
        let playlist_ui = playlist::PlaylistUi::build(device.clone(), queue.clone());
        let start_ui = start::StartUi::build(device.clone(), queue.clone());
        crate::nwtrace::mark("new.playlist_start_ui");
        let add_account = AddAccountSheet::default();
        let group_sheet = GroupSheet::default();
        let dialogs = dialogs::DialogsUi::build(https_state.clone(), options.waker.clone());
        let onboarding = Tour::new();
        // Above Settings (and the other sheets), below the alert.
        let dropdown = Dropdown::build(&mut ui);
        let update_alert = UpdateAlert::default();
        let print_dialog = PrintDialog::default();
        let shot = ShotTool::build(&mut ui);
        // The dragged tab's lens above the chrome, and the lock screen's alert above all.
        let tab_drag = TabDrag::build(&mut ui);
        let context_menus = ContextMenus::default();
        let tooltip_parent = ui.root();
        let link_preview = LinkPreview::build(&mut ui, tooltip_parent);
        let tooltip = Tooltip::build(&mut ui, tooltip_parent);
        let select_list = Dropdown::build(&mut ui);
        let root = ui.root();
        let planes = ui.children(root);
        // Where the sidebar goes back to when the lock screen is gone (see `order_lock_planes`).
        let sidebar_before =
            planes.iter().position(|&n| n == chrome.sidebar_node()).and_then(|i| planes.get(i + 1)).copied();

        crate::nwtrace::mark("new.sheets");
        let avatars = Avatars::new(device.clone(), queue.clone());
        let kit = Self::new_kit_host(&device, &queue, &config, dark);
        crate::nwtrace::mark("new.kit_host");
        let mut browser = Self {
            window,
            access,
            page_access: None,
            surface,
            device,
            queue,
            surface_config,
            compositor,
            kit,
            kit_view: None,
            kit_window_active: None,
            kit_ime_allowed: false,
            ime_area: None,
            page_ime: Default::default(),
            toolbar_ui: screens::ToolbarUi { extensions: config.extensions.enabled, ..Default::default() },
            address_typed: String::new(),
            kit_address_seen_focus: false,
            bar_drag: None,
            sidebar_drag: None,
            bar_drag_out: None,
            bar_settling: None,
            toolbar_edit: None,
            tab_hold: None,
            kit_images: (u64::MAX, std::collections::HashSet::new()),
            file_icons: Default::default(),
            sidebar_images: Default::default(),
            under: Default::default(),
            engine,
            ui,
            chrome,
            overview: Default::default(),
            suggestions,
            shields: process.shields.clone(),
            safe: Arc::clone(&process.safe),
            safe_status: axion_safebrowsing::UpdateStatus::Idle,
            next_blocked_download: 0,
            popovers: screens::popovers::PopoverUi::default(),
            net: process.net.clone(),
            circuit_open: false,
            circuit_refreshed: Instant::now(),
            chip_shown: None,
            conf_chooser: crate::network::ConfChooser::default(),
            reading,
            downloads_ui: Default::default(),
            extensions: process.extensions.clone(),
            ext_popup: None,
            ext_popup_card,
            extensions_details: None,
            extensions_confirm_remove: false,
            permissions,
            dropdown,
            select_list,
            web_select: None,
            autofill: crate::autofill::Autofill::new(),
            updater: process.updater.clone(),
            update_alert,
            voice: crate::voice::Voice::new(options.waker.clone().map(|w| {
                let wake: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(move || w.wake());
                wake
            })),
            voice_alert: None,
            print_dialog,
            shot,
            snap: capture::CaptureState::default(),
            gpu_confirm: false,
            crash_offer: None,
            crash_offer_checked: false,
            sheet_delete_confirm: None,
            hardware_status: process.hardware_status.clone(),
            update_progress_at: Instant::now(),
            update_progress_tick: 0,
            filter_status: axion_shields::UpdateStatus::Idle,
            update_phase: Phase::Idle,
            about_icon: None,
            app_icon: crate::app_icon::Variant::startup(config.appearance.app_icon),
            tooltip,
            link_preview,
            panel_query: String::new(),
            find,
            responsive: Default::default(),
            responsive_edits: Default::default(),
            responsive_scale_sent: None,
            palette,
            search_panel: SearchPanel::default(),
            panel_generation: 0,
            search_sent: search::SearchSent::default(),
            file_drop: FileDrop::default(),
            drag_out: None,
            touch: gestures::Touch::new(),
            drag_out_tries: 0,
            drag_out_tried_at: None,
            pointer_probe: None,
            file_drag_at: None,
            clipboard_reader: ClipboardReader::default(),
            field_paste: ClipboardReader::default(),
            paste_and_go: None,
            page_reads: ClipboardReader::default(),
            player: PlayerModel::default(),
            player_cover_shown: None,
            page_fs: Default::default(),
            auto_pip_last: None,
            now_art_registered: 0,
            playlist,
            playlist_ui,
            start_ui,
            capture_frame: 0,
            probe: std::env::var(if options.in_process {
                "AXION_INPROC_TYPE_PROBE"
            } else {
                "AXION_TYPE_PROBE"
            })
            .ok()
            .and_then(|v| typing_probe::Spec::parse(&v))
            .map(ProbeRun::new),
            click_probe: (
                Instant::now(),
                std::env::var("AXION_CLICK_PROBE")
                    .ok()
                    .filter(|_| !options.in_process)
                    .map(|v| click_probe::parse(&v))
                    .unwrap_or_default()
                    .into(),
            ),
            captured_frames: Vec::new(),
            pip: None,
            doc_pip: None,
            now_tick_at: None,
            now_pick_logged: None,
            instance,
            adapter: adapter.clone(),
            site_click: None,
            pause_check: None,
            frame_stats: FrameStats::default(),
            now_playing: None,
            now_art: ArtStore::default(),
            mpris: process.mpris.clone(),
            download_notice: None,
            internal: process.internal.clone(),
            memory: process.memory.clone(),
            gpu_watch: process.gpu_watch.clone(),
            gpu_restarts_seen: process.gpu_watch.restarts(),
            lifecycle_checked: Instant::now(),
            saved_session: None,
            session_checked: Instant::now(),
            session_guard: crate::session_guard::SessionGuard::Unread,
            session_fetch: None,
            session_retry_at: None,
            session_rounds: 0,
            session_waker: options.waker.clone(),
            session_dumped: None,
            settings,
            passwords: process.passwords.clone(),
            passkeys: process.passkeys.clone(),
            passwords_panel: PasswordsPanel::new(),
            history_sheet,
            list_worker: process.list_worker.as_ref().map(|p| p.for_window(window_number)),
            suggest_worker: process.suggest_worker.as_ref().map(|p| p.for_window(window_number)),
            suggest_generation: 0,
            completion_wanted: None,
            list_generation: 0,
            list_keep_scroll: false,
            history_clear: None,
            menu_target: None,
            config_dirty_since: None,
            config_seen,
            config_base: config.clone(),
            panel_urls: Vec::new(),
            panel: None,
            site_zoom: process.site_zoom.clone(),
            store: process.store.clone(),
            favicons,
            downloads: process.downloads.clone(),
            exchanger: process.exchanger.clone(),
            sync: process.sync.clone(),
            importer: process.importer.clone(),
            last_frame: Instant::now(),
            window_tint: None,
            page_colors: PageTint::new(dark),
            own_dark_views: std::collections::HashSet::new(),
            bar_tint: BarTint::new(),
            home,
            media_service: Arc::clone(&process.media_service),
            home_thumbnails: false,
            backgrounds_listed: None,
            tabs: Tabs::default(),
            parked: Tabs::default(),
            private_mode: false,
            accounts: process.accounts.clone(),
            account_id,
            add_account,
            group_sheet,
            dialogs,
            muted_sites: process.muted_sites.clone(),
            site_prefs: Default::default(),
            context_group: None,
            onboarding,
            avatars,
            photo_chooser: PhotoChooser::default(),
            new_account_photo: None,
            relaunch: None,
            account_unlocked: false,
            lock,
            lock_screen,
            lock_shown: None,
            pending_move: None,
            sidebar_before,
            tab_drag,
            close_burst: 0,
            context_menus,
            context_tab: None,
            page_context: None,
            copy_image: None,
            bookmarks_changed: true,
            bookmarks_seen: process.bookmarks_generation.get(),
            config,
            keymap,
            paths,
            profile_dir: profile.clone(),
            launches: process.launches.clone(),
            exit_flushed: false,
            private_window: options.private_window,
            drag_waker: options.waker.clone(),
            default_browser: process.default_browser.clone(),
            window_state: saved_window.clone(),
            window_slot,
            window_state_dirty: None,
            shutdown_guard: None,
            quit_at: options.quit_after.map(|d| Instant::now() + d),
            renderer_reloads: std::collections::HashMap::new(),
            load_errors: load_error::LoadErrors::default(),
            dark,
            desktop_theme,
            desktop_dark: None,
            modifiers: Modifiers::default(),
            pointer: None,
            pointer_captured_by_ui: false,
            pointer_on_page: false,
            clicks: ClickCounter::default(),
            frame: frame::FrameState::new(surface_alpha, options.capture.is_some()),
            page_cursor: CursorKind::Default,
            clipboard: arboard::Clipboard::new().inspect_err(|e| tracing::warn!("no clipboard: {e}")).ok(),
            tabs_changed: true,
            layout_size: Vec2::ZERO,
            capture: options.capture.clone().map(|path| (path, Instant::now() + options.capture_after)),
            sweep: None,
            wheel_frames: 0,
            fullscreen_reveal_at: None,
            resize_bench: options.bench_resize.then(|| ResizeBench::new(options.capture_after)),
            shown_fingerprint: None,
            shown_textures: Vec::new(),
            shown_layers: Vec::new(),
            page_view: None,
            overview_views: Default::default(),
            playlist_views: Default::default(),
            idle_redraw_at: None,
            kit_focus_after_build: None,
            idle_skips: 0,
            timer_idle: None,
            player_pointer_hidden: false,
            frame_interval: frame_rate::display_interval(None),
            refresh_watch: RefreshWatch::default(),
            several_windows: false,
            server_paced,
            last_frame_at: None,
            acquired_at: None,
            activation_for: Vec::new(),
            raise_check: None,
            grow_in: None,
            frames_skipped: 0,
            frames_presented: 0,
            pumped_page_frames: 0,
            pending_window_size: None,
            page_pacer: ResizePacer::default(),
            shown_size: crate::window_resize::SizeMemo::default(),
            paced_view: None,
            background_resize: Debounce::default(),
            resize_log: None,
            resize_log_enabled: std::env::var_os("AXION_RESIZE_LOG").is_some(),
            resize_counters: ResizeCounters::default(),
            frame_times: FrameTimes::default(),
            perf_log,
            present_mode,
            revealed_trace: false,
            quit_app: false,
            window_requests: Vec::new(),
            capture_keeps_running: options.in_process,
            process: Rc::clone(process),
            engine_icons: None,
            password_icons: None,
            svg_icons: crate::svg_icons::SvgIcons::new(),
            open_at: options.open.clone().filter(|_| options.capture.is_some()).map(|what| {
                (
                    Instant::now()
                        + options.capture_after.saturating_sub(options.lead.unwrap_or(OVERVIEW_CAPTURE_LEAD)),
                    what,
                )
            }),
            address_at: options.address.clone().filter(|_| options.capture.is_some()).map(|text| {
                (
                    Instant::now()
                        + options.capture_after.saturating_sub(options.lead.unwrap_or(OVERVIEW_CAPTURE_LEAD)),
                    text,
                )
            }),
            overview_flips: Vec::new(),
            overview_at: (options.overview && options.capture.is_some()).then(|| {
                Instant::now()
                    + options.capture_after.saturating_sub(options.lead.unwrap_or(OVERVIEW_CAPTURE_LEAD))
            }),
        };
        crate::nwtrace::mark("new.struct_built");
        // The first window runs the process's work (see `process_work.rs`).
        process.claim_driver(browser.window_id());
        browser.show_account();
        if browser.drives_process() {
            browser.start_permissions();
        }
        browser.start_site_prefs();
        browser.sync_frame_rate();
        browser.update_layout();
        crate::nwtrace::mark("new.first_layout");
        browser.start_onboarding(&options, accounts_file, config_file);
        if browser.drives_process() {
            browser.start_default_browser_check();
        }
        browser.playlist_start();
        browser.engine.set_color_scheme(browser.dark);
        browser.sync_force_dark();
        browser.sync_app_icon();
        if restore && saved_window.fullscreen {
            browser.set_presentation(true);
        }
        crate::nwtrace::mark("new.post_init");
        // A window made in the process for a tab: the tab comes right after (`windows.rs`).
        if options.adopting {
            return Ok(browser);
        }
        let mut urls = options.urls;
        // A private window (New Private Window) starts in private browsing with its pages
        // (else the homepage).
        if browser.private_window {
            browser.toggle_private_mode();
            // (Switching made a homepage tab: with pages to show it goes again.)
            let homepage = browser.tabs.active().map(|t| t.view).filter(|_| !urls.is_empty());
            for url in urls.iter().rev() {
                browser.open_tab(url, true)?;
            }
            if let Some(index) = homepage.and_then(|view| browser.tabs.index_of(view)) {
                browser.close_tab(index);
            }
            return Ok(browser);
        }
        let plan = crate::settings::startup_plan(&browser.config);
        // The account's window brings its tab groups back whatever the startup setting is;
        // their tabs (and the others) come back only for "reopen the last session", and also
        // when addresses were given (they open on top, as in other browsers).
        let restored = browser.drives_process()
            && browser.restore_session(plan == crate::settings::StartupPlan::Restore);
        if urls.is_empty() && restored {
            tracing::info!(groups = browser.tabs.groups().len(), "the account's tab groups are back");
            return Ok(browser);
        }
        if urls.is_empty()
            && let crate::settings::StartupPlan::Pages(pages) = plan
        {
            urls = pages;
        }
        if urls.is_empty() {
            urls.push(browser.config.general.effective_homepage().to_owned());
        }
        tracing::info!(tabs = urls.len(), "opening the start pages (no session restored)");
        browser.open_tab(&urls[0], true)?;
        // Background tabs go in right after the active one, so add them last-first.
        for url in urls[1..].iter().rev() {
            browser.open_tab(url, false)?;
        }
        Ok(browser)
    }

    /// This window's id in its process (see `browser/shared.rs`, `ViewOwners`).
    #[allow(dead_code)] // step 3: event routing by window
    pub(crate) fn window_id(&self) -> shared::WindowId {
        self.engine.window()
    }

    fn logical_size(&self) -> Vec2 {
        Vec2::new(self.surface_config.width as f32, self.surface_config.height as f32) / self.scale()
    }

    fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    fn page_rect(&self) -> Rect {
        // Responsive Design Mode: the page is the device's screen, inside the page area.
        match self.responsive_placement() {
            Some(p) => p.screen,
            None => self.chrome.page_rect(&self.config, self.logical_size()),
        }
    }

    /// The size pages are given: that of the page rectangle once the tab row has finished
    /// sliding, so a view is resized once per change and not at every frame of the slide
    /// (the compositor shows the last frame, clipped, in the sliding rectangle).
    fn view_size(&self) -> ViewSize {
        let rect = self.chrome.final_page_rect(&self.config, self.logical_size());
        ViewSize { logical: rect.size, scale: self.scale() }
    }

    /// Re-applies the responsive layout and resizes pages when the window or chrome changed.
    fn update_layout(&mut self) {
        self.resize_counters.layouts += 1;
        let size = self.logical_size();
        self.toolbar_ui.extensions = self.config.extensions.enabled;
        self.ui.set_viewport(size, self.scale());
        self.chrome.apply_layout(&mut self.ui, &self.config, size);
        self.update_lock();
        let view_size = self.view_size();
        let shown = self.display_view();
        if let Some(view) = shown
            && let shown_size = self.view_size_for(view)
            && self.shown_size.changed(view, shown_size)
        {
            self.resize_shown_view(view, shown_size);
        }
        // The overview shows every tab: they follow at once there. Elsewhere the tabs in the
        // background follow once the window is still (see `pace_page_resizes`).
        let background: Vec<ViewId> =
            self.tabs.all().iter().map(|t| t.view).filter(|v| Some(*v) != shown).collect();
        if self.overview.is_open() {
            for view in background {
                let size =
                    if self.responsive.contains_key(&view) { self.view_size_for(view) } else { view_size };
                self.engine.resize(view, size);
            }
        } else if !background.is_empty() {
            let delay = Duration::from_secs_f32(self.config.layout.background_resize_delay.max(0.0));
            self.background_resize.touch(Instant::now(), delay);
        }
        self.layout_size = size;
        self.responsive_layout_changed();
    }

    // ---- tabs ----

    /// Opens a tab for a page's link or popup in its opener's group: a background tab of the
    /// other group never puts its tabs among the shown ones (they open in the background).
    fn open_tab_from(&mut self, opener: ViewId, url: &str, activate: bool) -> Result<()> {
        let opener_private = find_tab(&self.tabs, &self.parked, opener).map(|t| t.private);
        let private = crate::private::group_for_new_view(opener_private, self.private_mode);
        if private == self.private_mode {
            return self.open_tab(url, activate);
        }
        let view = self.engine.create_view(url, self.view_size(), private)?;
        let mut tab = Tab::new(view, url);
        tab.private = private;
        tab.needs_snapshot = true;
        self.parked.insert(tab, false);
        self.tabs_changed = true;
        Ok(())
    }

    /// A page navigated to an address another application owns (the `claude://` callback that
    /// ends a desktop app's sign-in). Handed to the desktop when `tabs.external_protocols` allows
    /// the scheme.
    fn external_protocol(&mut self, url: &str) {
        if !self.config.tabs.allows_external(url) {
            tracing::info!(%url, "external protocol not handed to the desktop (tabs.external_protocols)");
            return;
        }
        tracing::info!(%url, "handing an external protocol to the desktop");
        downloads::open_uri(url);
    }

    /// A page opened a window that keeps its opener (a sign-in popup): it becomes the next tab
    /// and is shown, as the click that opened it asked for.
    fn popup_opened(&mut self, view: ViewId, opener: ViewId, url: &str, document_pip: Option<Vec2>) {
        if let Some(asked) = document_pip.filter(|_| self.config.media.document_pip)
            && find_tab(&self.tabs, &self.parked, opener).is_some()
        {
            self.start_doc_pip(view, opener, asked);
            return;
        }
        let Some(private) = find_tab(&self.tabs, &self.parked, opener).map(|t| t.private) else {
            self.engine.close_view(view);
            return;
        };
        // A view is one tab: a second report for a view that has its tab already (its page
        // made again after it was unloaded) must not add a twin that shares its page.
        if find_tab(&self.tabs, &self.parked, view).is_some() {
            tracing::warn!(?view, "a page's window was reported again for a view that has a tab: ignored");
            return;
        }
        tracing::info!(?view, ?opener, "a page opened a window: new tab");
        let mut tab = Tab::new(view, url);
        tab.private = private;
        tab.opener = Some(opener);
        if self.tabs.index_of(opener).is_some() {
            let previous = self.tabs.active().map(|t| t.view);
            self.tabs.insert(tab, true);
            self.on_active_changed(previous);
            self.tab_hold = None;
        } else if let Some((set, _)) = self.tabs.stashed_by_view(opener) {
            // The opener's tab set is not shown: the popup waits in that set (it never goes
            // among the other kind's tabs, where the shown set would lose sight of it).
            tab.needs_snapshot = true;
            self.tabs.push_to_set(set, tab, false);
        } else {
            tab.needs_snapshot = true;
            self.parked.insert(tab, false);
        }
        self.tabs_changed = true;
    }

    /// A popup closed itself (`window.close()`, as sign-in windows do when they are done):
    /// its tab goes, and the page that opened it is shown again.
    fn popup_closed(&mut self, view: ViewId) {
        if self.doc_pip.as_ref().is_some_and(|d| d.view == view) {
            // The page closed its own window (`pipWindow.close()`).
            self.end_doc_pip(false);
            return;
        }
        let Some(index) = self.tabs.index_of(view) else { return };
        let Some(opener) = self.tabs.all()[index].opener else { return };
        let was_active = index == self.tabs.active_index();
        self.close_tab(index);
        if was_active
            && let Some(i) = self.tabs.index_of(opener)
            && i != self.tabs.active_index()
        {
            self.select_tab(i);
        }
    }

    /// A page copied text (a "Copy" button): where Chromium cannot reach the desktop
    /// clipboard, it ends up here.
    fn page_clipboard_write(&mut self, view: ViewId, text: Option<String>, html: Option<String>) {
        // A copy needs a click or key press, so only the page in front can have made one.
        if Some(view) != self.active_view() {
            tracing::debug!(?view, "ignored a copy from a page that is not shown");
            return;
        }
        let Some(clipboard) = &mut self.clipboard else { return };
        let bytes = text.as_ref().map_or(0, String::len) + html.as_ref().map_or(0, String::len);
        let result = match (html, text) {
            (Some(html), text) => clipboard.set_html(html, text),
            (None, Some(text)) => clipboard.set_text(text),
            (None, None) => return,
        };
        match result {
            Ok(()) => tracing::info!(bytes, "a page copied to the clipboard"),
            Err(e) => tracing::warn!("a page's copy could not reach the clipboard: {e}"),
        }
    }

    fn open_tab(&mut self, url: &str, activate: bool) -> Result<()> {
        let mapped = self.mapped_chrome_url(url);
        let url = mapped.as_deref().unwrap_or(url);
        let view = self.engine.create_view(url, self.view_size(), self.private_mode)?;
        let previous = self.tabs.active().map(|t| t.view);
        let mut tab = Tab::new(view, url);
        tab.private = self.private_mode;
        // Background tabs render until they have a thumbnail for the overview.
        tab.needs_snapshot = !activate;
        self.tabs.insert(tab, activate);
        if activate {
            self.on_active_changed(previous);
        }
        // A new tab: the tabs are not held at their widths any more.
        self.tab_hold = None;
        self.tabs_changed = true;
        Ok(())
    }

    fn close_tab(&mut self, index: usize) {
        if let Some(view) = self.tabs.all().get(index).map(|t| t.view) {
            self.playlist_flush_tab(view);
            self.playlist.pending.remove(&view);
        }
        let previous = self.tabs.active().map(|t| t.view);
        let Some(tab) = self.tabs.remove(index) else { return };
        self.passkeys.borrow_mut().view_gone(tab.view);
        self.engine.close_view(tab.view);
        self.tabs_changed = true;
        if self.tabs.is_empty() && self.private_mode && self.private_window {
            // A private window has no normal tabs to go back to.
            self.quit_at = Some(Instant::now());
        } else if self.tabs.is_empty() && self.private_mode {
            // Closing the last private tab leaves private browsing, like Safari.
            self.toggle_private_mode();
        } else if self.tabs.is_empty() {
            let home = self.config.general.effective_homepage().to_owned();
            if let Err(e) = self.open_tab(&home, true) {
                tracing::error!("opening a new tab failed: {e:#}");
            }
        } else if previous != self.tabs.active().map(|t| t.view) || previous == Some(tab.view) {
            self.on_active_changed(None);
        }
    }

    /// Closes every private tab (leaving private browsing if it is shown).
    fn close_private_tabs(&mut self) {
        if self.private_mode {
            self.toggle_private_mode();
        }
        for tab in std::mem::take(&mut self.parked).all() {
            if self.pip.as_ref().is_some_and(|p| p.view == Some(tab.view)) {
                self.end_pip(tab.view, None, false);
            }
            if self.now_playing == Some(tab.view) {
                self.now_playing = None;
            }
            self.engine.close_view(tab.view);
        }
        self.tabs_changed = true;
    }

    fn select_tab(&mut self, index: usize) {
        let previous = self.tabs.active().map(|t| t.view);
        if self.tabs.select(index) {
            self.on_active_changed(previous);
        } else {
            // Picking the tab that is already active still leaves the Playlist page covering it.
            self.close_playlist();
        }
    }

    fn on_active_changed(&mut self, previous: Option<ViewId>) {
        self.close_extension_popup();
        self.close_playlist();
        // Find on Page belongs to the page it was opened on.
        self.close_find();
        self.passwords.borrow_mut().hide_prompt(None, false);
        if let Some(tab) = self.tabs.active_mut() {
            tab.last_viewed = unix_now();
        }
        if let Some(view) = previous {
            self.engine.set_focus(view, false);
            self.engine.set_hidden(view, true);
            self.mark_hidden(view);
        }
        if let Some(tab) = self.tabs.active() {
            let view = tab.view;
            let delay = self.page_color_delay();
            self.page_colors.shown(view, tab.loading, delay);
            if is_home_url(&tab.url) {
                // Fresh Shields numbers and top sites.
                self.engine.run_script(view, REFRESH_SCRIPT, false);
            }
            self.wake(view);
            self.sync_tab_zoom(view);
            if self.overview.is_open() {
                // The overview's zoom shows this tab's last picture: the view stays as it is
                // (no hide/show or resize) until the zoom has ended.
                self.overview.defer_show(view);
            } else {
                self.engine.set_hidden(view, false);
                self.engine.resize(view, self.view_size_for(view));
                self.engine.set_focus(view, true);
            }
        }
        // What is on screen now: `verify_selection` compares it with the selection.
        let shown = self.tabs.active().map(|t| t.view);
        self.tabs.note_shown(shown);
        self.end_address_editing();
        self.tabs_changed = true;
    }

    /// The address field shows the zoom while the page is not at its default.
    fn update_zoom_indicator(&mut self) {
        let text = self
            .tabs
            .active()
            .filter(|t| self.config.zoom.show_indicator && !SiteZoom::is_default(&self.config, t.zoom))
            .map(|t| zoom::label(t.zoom));
        self.toolbar_ui.zoom = text;
    }

    /// Zooms the page to `level` (Chromium zoom level) and remembers it on the tab.
    fn set_tab_zoom(&mut self, view: ViewId, level: f64) {
        if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
            tab.zoom = level;
        }
        self.engine.set_zoom_level(view, level);
    }

    /// Brings a tab's zoom to what its site wants (after it loaded another address, or the
    /// zoom settings changed).
    fn sync_tab_zoom(&mut self, view: ViewId) {
        let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { return };
        // Pages without a site (files, internal pages) keep the zoom the tab has.
        if axion_shields::site::host(&tab.url).is_none() {
            return;
        }
        let want = self.site_zoom.borrow().level(&self.config, &tab.url);
        if (want - tab.zoom).abs() > 1e-6 {
            self.set_tab_zoom(view, want);
        }
    }

    /// Force dark mode (the setting) and each tab's site exception go to the engine.
    fn sync_force_dark(&mut self) {
        self.engine.set_force_dark(self.config.preferences.accessibility.force_dark);
        let views: Vec<ViewId> = self.tabs.all().iter().chain(self.parked.all()).map(|t| t.view).collect();
        for view in views {
            self.sync_view_force_dark(view);
        }
    }

    /// Keeps force dark mode off in the view while its site is one of the exceptions.
    fn sync_view_force_dark(&mut self, view: ViewId) {
        let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { return };
        let access = &self.config.preferences.accessibility;
        let exempt = axion_shields::site::host(&tab.url).is_some_and(|host| access.force_dark_off_for(&host))
            || (access.force_dark_skip_dark_pages && self.own_dark_views.contains(&view));
        self.engine.set_force_dark_exempt(view, exempt);
    }

    /// The page menu's "Don't Darken This Site": adds the active site to the exceptions or
    /// takes it off again.
    pub(crate) fn toggle_site_darkening(&mut self) {
        let Some(host) = self.tabs.active().and_then(|t| axion_shields::site::host(&t.url)) else { return };
        let access = &mut self.config.preferences.accessibility;
        if access.force_dark_off_for(&host) {
            access
                .force_dark_sites_off
                .retain(|site| !axion_shields::site::host_in(&host, std::slice::from_ref(site)));
        } else {
            access.force_dark_sites_off.push(host);
        }
        self.config_dirty_since.get_or_insert(Instant::now());
        self.settings.invalidate();
        self.sync_force_dark();
    }

    fn active_view(&self) -> Option<ViewId> {
        self.tabs.active().map(|t| t.view)
    }

    /// The view whose picture fills the page area: the active tab's, or the Playlist's
    /// playback while Axion's fullscreen player shows it.
    fn display_view(&self) -> Option<ViewId> {
        match &self.playlist.playback {
            Some(pb) if self.playlist.fullscreen => Some(pb.view),
            _ => self.active_view(),
        }
    }

    // ---- commands ----

    fn run(&mut self, action: Action) {
        let view = self.active_view();
        if self.is_locked() && !allowed_while_locked(action) {
            // A new tab in locked private browsing asks for the password first.
            if matches!(action, Action::NewTab | Action::NewPrivateTab) {
                self.show_unlock_alert();
            }
            return;
        }
        if self.playlist_open() && !keeps_playlist(action) {
            self.close_playlist();
        }
        match action {
            Action::TaskManager => self.open_internal_page(crate::internal::Page::Tasks),
            Action::OpenPlaylist => {
                if self.playlist_open() {
                    self.close_playlist();
                } else {
                    self.open_playlist();
                }
            }
            Action::PlaylistAdd => self.playlist_add_action(),
            Action::ToggleReader => self.toggle_reader(),
            Action::TranslatePage => self.translate_page_action(),
            Action::ToggleNetwork => self.toggle_network_for_site(),
            Action::MediaMenu => self.open_media_menu(),
            Action::FocusAddressBar => self.edit_address(),
            Action::CycleFocus => self.cycle_focus(),
            Action::FocusToolbar => self.focus_toolbar(),
            Action::OpenHelp => self.open_internal_page(crate::internal::Page::About),
            Action::RenameGroup => {
                if let Some(id) = self.tabs.current_set() {
                    self.open_group_sheet(crate::group_sheet::GroupSheetPurpose::Edit(id));
                }
            }
            Action::NewTab => {
                let home = self.config.general.effective_homepage().to_owned();
                if let Err(e) = self.open_tab(&home, true) {
                    tracing::error!("opening a new tab failed: {e:#}");
                }
                self.edit_address();
            }
            Action::NewPrivateTab => self.new_private_tab(),
            Action::NewWindow => {
                self.open_new_window(&[], None);
            }
            // Private browsing has windows of its own (decision 5 of docs/macos).
            Action::NewPrivateWindow => self.open_private_window(),
            Action::CloseTab => {
                self.close_tab(self.tabs.active_index());
            }
            Action::ReopenClosedTab => {
                if let Some(url) = self.tabs.pop_closed()
                    && let Err(e) = self.open_tab(&url, true)
                {
                    tracing::error!("reopening a tab failed: {e:#}");
                }
            }
            Action::NextTab | Action::PreviousTab => {
                let previous = self.active_view();
                if self.tabs.select_relative(if action == Action::NextTab { 1 } else { -1 }) {
                    self.on_active_changed(previous);
                } else {
                    self.close_playlist();
                }
            }
            Action::SelectTab(n) => self.select_tab(n as usize - 1),
            Action::SelectLastTab => self.select_tab(self.tabs.len().saturating_sub(1)),
            Action::Reload | Action::HardReload => {
                if let Some(view) = view
                    && !self.reload_crashed_page(view)
                    && !self.reload_error_page(view)
                {
                    self.engine.reload(view, action == Action::HardReload);
                }
            }
            Action::Stop => {
                if let Some(view) = view {
                    self.stop_navigation(view);
                }
            }
            Action::GoHome => {
                // Through the address path: the start page is one of Axion's own addresses.
                let home = self.config.general.effective_homepage().to_owned();
                self.navigate_from_address(&home);
            }
            Action::ShowDownloads => self.toggle_downloads_popover(),
            Action::Back => {
                if let Some(view) = view {
                    self.engine.go_back(view);
                }
            }
            Action::Forward => {
                if let Some(view) = view {
                    self.engine.go_forward(view);
                }
            }
            Action::ToggleSidebar => {
                self.chrome.toggle_sidebar();
                self.update_layout();
            }
            // The native start page is not scaled by page zoom (its web view is hidden).
            Action::ZoomIn | Action::ZoomOut | Action::ZoomReset if self.start_shown() => {}
            Action::ZoomIn | Action::ZoomOut | Action::ZoomReset => {
                if let Some(tab) = self.tabs.active() {
                    let level = match action {
                        Action::ZoomIn => SiteZoom::stepped(&self.config, tab.zoom, 1),
                        Action::ZoomOut => SiteZoom::stepped(&self.config, tab.zoom, -1),
                        _ => SiteZoom::default_level(&self.config),
                    };
                    let (view, url, persist) = (tab.view, tab.url.clone(), !tab.private);
                    self.site_zoom.borrow_mut().set(self.store.as_ref(), &self.config, &url, level, persist);
                    self.set_tab_zoom(view, level);
                }
            }
            Action::ToggleFullscreen => self.set_presentation(!self.chrome.presentation()),
            // Safari's tab search is the overview's Search Tabs field.
            Action::SearchTabs => self.open_overview(),
            Action::TabOverview => self.toggle_overview(),
            Action::OpenSettings => self.open_settings(),
            Action::PinTab => {
                if let Some(tab) = self.tabs.active() {
                    let command = if tab.pinned {
                        crate::context_menu::TabCommand::Unpin
                    } else {
                        crate::context_menu::TabCommand::Pin
                    };
                    self.context_tab = Some((tab.view, self.private_mode));
                    self.tab_command(command);
                }
            }
            Action::BookmarkPage => {
                if let Some(tab) = self.tabs.active()
                    && let Some(store) = self.store.as_ref()
                {
                    let (url, title) = (tab.url.clone(), tab.label());
                    let result = match store.bookmark_for(&url) {
                        Ok(Some(id)) => store.remove_bookmark(id),
                        Ok(None) => store.add_bookmark(&url, &title, unix_now()).map(|_| ()),
                        Err(e) => Err(e),
                    };
                    if let Err(e) = result {
                        tracing::error!("toggling the bookmark failed: {e}");
                    }
                    self.bookmarks_changed = true;
                }
            }
            Action::AddToReadingList => self.add_active_to_reading_list(),
            Action::ShowHistory if self.config.general.list_sheets => {
                self.show_list(crate::list_sheet::SheetKind::History);
            }
            Action::ShowBookmarks | Action::ShowHistory => {
                if !self.chrome.sidebar_open() {
                    self.chrome.toggle_sidebar();
                    self.update_layout();
                }
                let panel = if action == Action::ShowBookmarks { Panel::Bookmarks } else { Panel::History };
                self.show_panel(panel);
            }
            Action::OpenPasswords => self.open_passwords(),
            // The pointer decides what the menu is about (see `open_menu_from_keyboard`).
            Action::ContextMenu => {
                self.open_menu_from_keyboard();
            }
            // The account menu's Lock: only accounts with a password have something to lock.
            Action::Lock => {
                if self.passwords.borrow().has_password() {
                    self.lock_account();
                }
            }
            Action::DevTools => self.toggle_devtools(DevToolsPanel::Default),
            Action::DevToolsConsole => self.toggle_devtools(DevToolsPanel::Console),
            Action::ViewSource => self.view_source(),
            Action::ToggleResponsiveMode => self.toggle_responsive_mode(),
            Action::Print => self.open_print(),
            Action::Screenshot => self.start_screenshot(),
            // The native start page has no text to search (its web view is hidden).
            Action::Find if self.start_shown() => {}
            Action::Find => self.open_find(),
            Action::FindNext | Action::FindPrevious => {
                if self.find.is_open() {
                    self.find.step(&mut self.engine, action == Action::FindNext);
                } else {
                    self.open_find();
                }
            }
            Action::Paste | Action::PastePlainText => {
                if let Some(view) = view {
                    let max = u64::from(self.config.clipboard.max_paste_mb) * 1024 * 1024;
                    self.clipboard_reader.read(view, action == Action::PastePlainText, max);
                }
            }
            Action::Quit => {
                self.quit_app = true;
                self.quit_at = Some(Instant::now());
            }
            Action::CloseWindow | Action::MinimizeWindow | Action::ToggleMaximize => {
                self.window_action(action)
            }
            Action::VoiceSearch => self.voice_search_action(),
            Action::SearchEverything => {
                if self.search_panel.is_open() {
                    self.close_search_panel();
                } else {
                    self.open_search_panel();
                }
            }
            Action::CommandPalette => {
                if self.palette.is_open() {
                    self.close_palette();
                } else {
                    self.open_palette();
                }
            }
            Action::MediaPictureInPicture if !self.playlist_open() => {
                if let Some((view, player)) = self.player.pip_target() {
                    self.player.wake();
                    self.start_pip(view, player);
                }
            }
            media if self.playlist_open() => self.playlist_media_key(media),
            media => {
                if let Some((view, command)) = self.player.key_command(media, &self.config) {
                    self.player.wake();
                    self.media_command(view, &command);
                }
            }
        }
    }

    /// Chromium's developer tools for the shown page, in their own window (see
    /// `Engine::open_devtools`). F12 / Ctrl+Shift+I toggle them; the Console shortcut opens them
    /// on the Console panel (or switches an open window to it).
    fn toggle_devtools(&mut self, panel: DevToolsPanel) {
        if !self.config.devtools.enabled {
            return;
        }
        let Some(view) = self.active_view() else { return };
        if self.engine.devtools_open(view) && panel == DevToolsPanel::Default {
            self.engine.close_devtools(view);
        } else {
            self.open_devtools(view, panel, None);
        }
    }

    /// Opens the developer tools of the tab showing `view`, with the element at `inspect_at`
    /// (page coordinates) selected if given: the entry point for a context menu's "Inspect"
    /// and the page menu.
    fn open_devtools(&mut self, view: ViewId, panel: DevToolsPanel, inspect_at: Option<(i32, i32)>) {
        if !self.config.devtools.enabled {
            return;
        }
        if let Err(e) = self.engine.open_devtools(view, &DevToolsOptions { panel, inspect_at }) {
            tracing::error!("opening the developer tools failed: {e}");
        }
    }

    /// The shown page's source in a new tab.
    fn view_source(&mut self) {
        if !self.config.devtools.enabled {
            return;
        }
        let Some(tab) = self.tabs.active() else { return };
        let url = tab.url.clone();
        // Pages that aren't loaded from the web have no source to show.
        let source = url.strip_prefix("view-source:").unwrap_or(&url);
        if !(source.starts_with("http://") || source.starts_with("https://") || source.starts_with("file:")) {
            return;
        }
        let url = format!("view-source:{source}");
        if let Err(e) = self.open_tab(&url, true) {
            tracing::error!("opening the page source failed: {e:#}");
        }
    }

    /// Private tabs are shown and locked: the lock screen covers them.
    fn is_locked(&self) -> bool {
        self.private_mode && self.private_locked()
    }

    /// Private tabs are locked (shown or not): the lock is on, the account has a password and
    /// the session isn't unlocked.
    fn private_locked(&self) -> bool {
        self.lock.hides_private(self.lock_enabled())
    }

    /// Private tabs have a lock: the setting is on and the account has a password.
    fn lock_enabled(&self) -> bool {
        self.config.privacy.lock_private_tabs && self.passwords.borrow().has_password()
    }

    /// The unlock alert, over the locked view or (from the normal tabs) on its own.
    fn show_unlock_alert(&mut self) {
        // The overview covers the whole window (no sidebar beside it): the card centres there,
        // above the note's Unlock button.
        self.lock_screen.open_alert();
        self.kit.invalidate();
    }

    // ---- accounts ----

    fn account(&self) -> Option<std::cell::Ref<'_, axion_accounts::Account>> {
        std::cell::Ref::filter_map(self.accounts.borrow(), |a| a.get(&self.account_id)).ok()
    }

    /// The texture of account `id`'s profile picture (decoded once; none: the initials show).
    fn picture_of(&self, id: &str) -> Option<crate::home::Image> {
        self.avatars.get(id, || self.accounts.borrow().avatar_path(id))
    }

    fn account_info(&self) -> AccountInfo {
        let account = self.account();
        AccountInfo {
            name: account.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
            initials: account.as_ref().map(|a| a.initials()).unwrap_or_default(),
            color: account.as_ref().map_or(axion_config::ACCENT_SWATCHES[0], |a| a.color),
            has_password: self.passwords.borrow().has_password(),
            picture: self.picture_of(&self.account_id),
            count: self.accounts.borrow().all().len(),
        }
    }

    /// Every account, for Settings › Account.
    fn account_entries(&self) -> Vec<AccountEntry> {
        self.accounts
            .borrow()
            .all()
            .iter()
            .map(|a| AccountEntry {
                id: a.id.clone(),
                name: a.name.clone(),
                initials: a.initials(),
                color: a.color,
                current: a.id == self.account_id,
            })
            .collect()
    }

    /// Shows the current account wherever it appears (account button, lock screen, settings).
    fn show_account(&mut self) {
        let info = self.account_info();
        self.chrome.set_account(&mut self.ui, &info.name, &info.initials, info.color, info.picture.as_ref());
        self.lock_screen.set_account(&info.name);
        self.passwords.borrow_mut().set_account_name(&info.name);
        self.settings.set_account(info);
        let accounts = self.account_entries();
        self.settings.set_accounts(accounts);
    }

    fn toggle_account_menu(&mut self) {
        if self.context_menus.is_open_for(crate::menu::MenuOwner::Account) {
            self.context_menus.close_for(crate::menu::MenuOwner::Account);
            return;
        }
        self.close_popover(PopoverKind::PageMenu);
        self.close_popover(PopoverKind::Shields);
        self.close_downloads_popover();
        self.close_popover(PopoverKind::Extensions);
        let mut items: Vec<MenuItem> = self
            .accounts
            .borrow()
            .all()
            .iter()
            .enumerate()
            .map(|(i, a)| {
                MenuItem::new(Icon::Person, &a.name, MenuAction::SwitchAccount(i))
                    .checked(a.id == self.account_id)
            })
            .collect();
        items.push(MenuItem::new(Icon::PersonAdd, tr("Add Account…"), MenuAction::AddAccount).separated());
        items.push(MenuItem::new(Icon::Settings, tr("Account Settings…"), MenuAction::AccountSettings));
        if self.passwords.borrow().has_password() {
            let chord = self.keymap.chords_for(Action::Lock).first().cloned();
            items.push(MenuItem::new(Icon::Lock, tr("Lock"), MenuAction::LockAccount).with_shortcut(chord));
        }
        // Above the account row at the sidebar's bottom (the menu flips up when there is no room).
        let anchor = self.chrome.account_frame(&self.ui);
        self.context_menus.open(MenuAnchor::Below(anchor), items, MenuOwner::Account);
    }

    fn open_add_account(&mut self) {
        self.context_menus.close_for(crate::menu::MenuOwner::Account);
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, false);
        }
        self.new_account_photo = None;
        self.add_account.open();
        self.kit.invalidate();
    }

    fn add_account_action(&mut self, action: SheetAction) {
        match action {
            SheetAction::Cancel => {
                self.new_account_photo = None;
                self.add_account.close();
            }
            SheetAction::ChoosePhoto => self.photo_chooser.choose(PhotoFor::NewAccount),
            SheetAction::RemovePhoto => {
                self.new_account_photo = None;
                self.add_account.set_photo(None);
            }
            SheetAction::Create => {
                let Some(name) = self.add_account.name() else { return };
                let got = self.accounts.borrow_mut().add(&name, unix_now());
                match got {
                    Ok(id) => {
                        tracing::info!(account = %id, "account added");
                        if let Some(photo) = self.new_account_photo.take()
                            && let Err(e) = self.accounts.borrow_mut().set_avatar(&id, &photo)
                        {
                            tracing::warn!("saving the new account's picture failed: {e}");
                        }
                        self.add_account.close();
                        self.switch_account(&id);
                    }
                    Err(e) => tracing::error!("adding the account failed: {e}"),
                }
            }
        }
    }

    fn open_account_settings(&mut self) {
        self.context_menus.close_for(crate::menu::MenuOwner::Account);
        self.settings.set_category(Category::Account);
        if self.settings.is_open() {
            let account = self.account_info();
            self.settings.set_account(account);
            self.refresh_settings();
        } else {
            self.run(Action::OpenSettings);
        }
    }

    /// Switches to account `id`. For now Axion relaunches into it (one Chromium profile per
    /// process): the window closes, the session is saved and Chromium shuts down, then the
    /// new process starts where this window was (see `crate::accounts`).
    pub fn switch_account(&mut self, id: &str) {
        if id == self.account_id || self.accounts.borrow().get(id).is_none() {
            return;
        }
        self.relaunch_into(id);
    }

    /// Closes this window and starts Axion again in account `id` (the current one too: the
    /// interface language is applied at the start).
    fn relaunch_into(&mut self, id: &str) {
        let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        // Capture aid: the relaunched window takes the screenshot this one would have.
        let capture = self.capture.as_ref().map(|(path, _)| {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("capture");
            path.with_file_name(format!("{stem}-switched.png"))
        });
        self.relaunch = Some(Relaunch {
            account: id.to_owned(),
            size: (size.width, size.height),
            position: self.window.outer_position().ok().map(|p| (p.x, p.y)),
            maximized: self.window.is_maximized(),
            capture,
            exe: None,
            swap: self.updater.borrow().pending_swap(),
            urls: Vec::new(),
        });
        self.capture = None;
        // The next start of a plain `axion` opens it too.
        let got = self.accounts.borrow_mut().select(Some(id));
        if let Err(e) = got {
            tracing::warn!("remembering the account failed: {e}");
        }
        tracing::info!(from = %self.account_id, to = %id, "restarting Axion");
    }

    /// Whether the window should close (an account switch is under way).
    pub fn wants_exit(&self) -> bool {
        self.relaunch.is_some() || self.quit_at.is_some_and(|t| Instant::now() >= t)
    }

    pub fn shutdown_limit(&self) -> Duration {
        let limit = Duration::from_millis(u64::from(self.config.window.shutdown_timeout_ms));
        // Clearing the site data on quit runs inside Chromium: it gets the time it needs
        // (0 stays "never force the exit").
        if self.config.data.clear_cookies_on_quit && !limit.is_zero() {
            return limit.max(CLEAR_ON_QUIT_LIMIT);
        }
        limit
    }

    pub fn set_shutdown_guard(&mut self, guard: crate::shutdown::Guard) {
        self.shutdown_guard = Some(guard);
    }

    /// A tarball update waiting to be swapped in (applied when Axion quits without relaunching).
    pub fn pending_swap(&self) -> Option<axion_update::Staged> {
        self.updater.borrow().pending_swap()
    }

    /// Opens a new window of this process (see `windows.rs`) showing `urls` (the homepage
    /// without any).
    fn open_new_window(&mut self, urls: &[String], token: Option<&str>) {
        self.open_window_with(urls, token, false);
    }

    /// Opens a private window: it shows private tabs only and closes with the last of them.
    fn open_private_window(&mut self) {
        self.open_window_with(&[], None, true);
    }

    /// [`Self::open_new_window`], private or not.
    fn open_window_with(&mut self, urls: &[String], token: Option<&str>, private: bool) {
        tracing::info!(urls = urls.len(), private, "opening a window in this process");
        let token = token.map(str::to_owned);
        self.request_window(windows::WindowRequest::Open {
            urls: urls.to_vec(),
            private,
            token,
            link: false,
        });
    }

    /// The size (logical px) a new window takes over from this one: none for a window that
    /// fills the screen (fullscreen, maximized, tiled to the monitor), so the new one is an
    /// ordinary window of the default size.
    fn new_window_size(&self) -> Option<(f64, f64)> {
        let inner = self.window.inner_size();
        let fills_monitor = self.window.current_monitor().is_some_and(|m| {
            inner.width >= m.size().width.saturating_sub(2)
                && inner.height >= m.size().height.saturating_sub(2)
        });
        let filling = self.window.fullscreen().is_some() || self.window.is_maximized() || fills_monitor;
        (!filling).then(|| {
            let s = inner.to_logical::<f64>(self.window.scale_factor());
            (s.width, s.height)
        })
    }

    /// The relaunch to start once this browser is dropped (Chromium shut down).
    pub fn take_relaunch(&mut self) -> Option<Relaunch> {
        self.relaunch.take()
    }

    /// Locks private tabs and Passwords now: the account menu's Lock, or the Passwords
    /// sheet's lock button. Nothing else locks during a session.
    fn lock_account(&mut self) {
        self.passwords.borrow_mut().lock();
        self.autofill_locked();
        self.passwords_panel.locked();
        self.lock.lock_now();
        self.account_unlocked = false;
        self.pending_move = None;
        tracing::info!("account locked");
        self.private_tabs_locked();
        self.update_lock();
    }

    /// Private tabs just locked: nothing of them may stay in sight.
    fn private_tabs_locked(&mut self) {
        if !self.lock_enabled() {
            return;
        }
        if self.private_mode {
            self.close_overview_instantly();
            self.close_popups();
            self.tab_drag.cancel(&mut self.ui);
        }
        // A private tab's Picture in Picture shows its page: it ends (the video keeps playing).
        if let Some(view) = self.pip_view()
            && find_tab(&self.tabs, &self.parked, view).is_some_and(|t| t.private)
        {
            self.end_pip(view, None, false);
        }
        self.tabs_changed = true;
    }

    /// Private tabs follow the vault: it was unlocked elsewhere (Passwords, a fill prompt).
    fn sync_account_lock(&mut self) {
        let unlocked = self.passwords.borrow().is_unlocked();
        if unlocked == self.account_unlocked {
            return;
        }
        self.account_unlocked = unlocked;
        if self.lock.follow_vault(unlocked) {
            if !unlocked {
                self.private_tabs_locked();
            }
            self.tabs_changed = true;
            self.update_lock();
        }
    }

    // ---- media ----

    fn media_command(&mut self, view: ViewId, command: &axion_media::Command) {
        use axion_media::Action;
        // Every pause (Now Playing, media keys, the fullscreen player, Picture in Picture, the
        // Playlist) takes one path: everything that plays in the page is paused and the result
        // checked, instead of toggling one element the page may have swapped or restarted.
        let playing = self.media_of(view).is_some_and(|(m, _)| m.is_playing());
        let pausing = match command.action {
            Action::Pause => true,
            Action::Toggle => playing,
            _ => false,
        };
        if pausing && command.player != "*" {
            tracing::info!(?view, player = %command.player, ?command.action, playing, "pause: all playing media");
            self.pause_check = Some((view, Instant::now()));
            self.media_command(view, &axion_media::Command::pause_all());
            return;
        }
        tracing::debug!(?view, ?command, "media command");
        // Every volume control of a Playlist video sets the Playlist's one shared volume.
        if self.is_playback_view(view)
            && crate::playlist::remember_volume(&mut self.config.playlist, &command.action)
        {
            self.config_dirty_since.get_or_insert(Instant::now());
        }
        // Axion's fullscreen player on the Playlist's playback is the app's own state.
        if let axion_media::Action::Fullscreen(on) = command.action
            && self.is_playback_view(view)
        {
            self.playlist_set_fullscreen(on);
            return;
        }
        if self.click_site_player(view, command) {
            return;
        }
        self.engine.run_script(view, &command.script(), command.needs_gesture());
    }

    /// Sites' own players (hosters behind JW Player, video.js…) often load their video only
    /// when their play button is clicked, and iframes only play with sound after a click in
    /// them. So play/pause of such a player is a real click at the video's centre - with the
    /// site's UI hidden it lands on the video, which the site player toggles on. Returns false
    /// if this command isn't one (then the bridge carries it out).
    fn click_site_player(&mut self, view: ViewId, command: &axion_media::Command) -> bool {
        use axion_media::Action;
        let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { return false };
        let Some(media) = tab.media.as_ref() else { return false };
        // Only a real, visible picture can be clicked: an `<audio>`, or a video of no size, has
        // no centre to hit (the click would land on whatever else is at its position).
        let Some(player) = media
            .get(&command.player)
            .filter(|p| {
                !p.native && !p.trusted && p.kind == axion_media::Kind::Video && p.w >= 80.0 && p.h >= 45.0
            })
            .cloned()
        else {
            return false;
        };
        let click = match command.action {
            Action::Toggle => true,
            Action::Play => !player.is_playing(),
            Action::Pause => player.is_playing(),
            _ => return false,
        };
        let dpr = if media.dpr > 0.0 { media.dpr } else { self.scale() };
        let center = Vec2::new(player.x + player.w / 2.0, player.y + player.h / 2.0) * dpr / self.scale();
        let size = self.page_rect().size;
        if center.x < 0.0 || center.y < 0.0 || center.x > size.x || center.y > size.y {
            return false;
        }
        if click {
            self.click_page(view, center);
            // Hosters often swallow the first click (for an ad tab); try again if it didn't play.
            self.site_click = (!player.is_playing()).then(|| SiteClick {
                view,
                player: player.id.clone(),
                tries: 1,
                at: Instant::now(),
            });
        }
        true
    }

    fn click_page(&mut self, view: ViewId, pos: Vec2) {
        let modifiers = axion_engine::Modifiers::default();
        self.engine.send_input(view, &InputEvent::MouseMove { pos, modifiers });
        for pressed in [true, false] {
            self.engine.send_input(
                view,
                &InputEvent::MouseButton {
                    pos,
                    button: MouseButton::Left,
                    pressed,
                    click_count: 1,
                    modifiers,
                },
            );
        }
    }

    /// Clicks a site player again while it hasn't started (see `click_site_player`).
    /// A moment after a pause: if something still plays (the page restarted it, or a swapped
    /// element is not the one that was paused), the site's own play/pause is clicked once.
    fn verify_pause(&mut self) {
        let Some((view, at)) = self.pause_check else { return };
        if at.elapsed() < PAUSE_CHECK {
            return;
        }
        self.pause_check = None;
        let Some(player) = self
            .media_of(view)
            .and_then(|(m, _)| {
                m.real_players().filter(|p| p.is_playing()).max_by(|a, b| a.area().total_cmp(&b.area()))
            })
            .cloned()
        else {
            tracing::info!(?view, "pause stuck");
            return;
        };
        tracing::warn!(?view, player = %player.id, kind = ?player.kind, "still playing after pause");
        let toggle = axion_media::Command::new(&player.id, axion_media::Action::Toggle);
        if self.click_site_player(view, &toggle) {
            tracing::info!(?view, "clicked the site's own player to pause it");
        }
    }

    fn retry_site_click(&mut self) {
        let Some(pending) = self.site_click.take() else { return };
        if pending.at.elapsed() < SITE_CLICK_RETRY {
            self.site_click = Some(pending);
            return;
        }
        let player = self.primary_player(pending.view).filter(|p| p.id == pending.player).cloned();
        tracing::debug!(found = player.is_some(), paused = ?player.as_ref().map(|p| p.paused), tries = pending.tries, "site click check");
        let Some(player) = player else { return };
        if !player.paused || pending.tries >= SITE_CLICK_TRIES {
            return;
        }
        let command = axion_media::Command::new(&player.id, axion_media::Action::Play);
        let before = self.site_click.is_none();
        if self.click_site_player(pending.view, &command) && before {
            if let Some(next) = &mut self.site_click {
                next.tries = pending.tries + 1;
            }
            tracing::debug!(tries = pending.tries + 1, "clicked the site player again");
        }
    }

    fn page_message(&mut self, view: ViewId, message: &str) {
        if let Some(verdict) = crate::gestures::parse_ctrl_verdict(message) {
            self.touch_ctrl_verdict(view, verdict);
            return;
        }
        if let Some(free) = crate::gestures::parse_verdict(message) {
            self.touch_verdict(view, free);
            return;
        }
        if self.shot_metrics(view, message) {
            return;
        }
        if crate::web_select::is_message(message) {
            self.web_select_message(view, message);
            return;
        }
        if message.starts_with(axion_extensions::PAGE_MARKER) {
            self.web_store_message(view, message);
            return;
        }
        if crate::passkeys::request::is_message(message) {
            self.passkeys_message(view, message);
            return;
        }
        if axion_vault::autofill::is_message(message) {
            self.autofill_message(view, message);
            return;
        }
        if crate::autofill::Autofill::is_message(message) {
            self.formfill_message(view, message);
            return;
        }
        if self.reading_message(view, message) {
            return;
        }
        let message = match axion_media::parse(message) {
            Ok(Some(message)) => message,
            Ok(None) => return,
            Err(e) => {
                tracing::debug!("{e}");
                return;
            }
        };
        match message {
            axion_media::Message::State(media) if self.playlist_playback_media(view, &media) => {}
            axion_media::Message::State(media) => {
                self.playlist_tab_media(view, &media);
                let playing = media.primary().is_some_and(axion_media::Player::is_playing);
                let menu_wanted = self.config.media.tab_media_menu;
                if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                    let audible = media.is_audible();
                    if audible != tab.playing_media {
                        self.tabs_changed = true;
                    }
                    if volume::page_offers(menu_wanted, tab.media.as_ref())
                        != volume::page_offers(menu_wanted, Some(&media))
                    {
                        self.tabs_changed = true;
                    }
                    tab.playing_media = audible;
                    let mut media = media;
                    media.received = Some(Instant::now());
                    tab.media = Some(media);
                }
                // The tab that started playing last is the one the desktop controls.
                let current_playing =
                    self.now_playing.and_then(|v| self.primary_player(v)).is_some_and(|p| p.is_playing());
                if playing
                    && (self.now_playing != Some(view) && !current_playing || self.now_playing.is_none())
                {
                    self.now_playing = Some(view);
                }
                self.update_now_playing();
            }
            axion_media::Message::PictureInPicture { id, on } => self.page_pip_request(view, &id, on),
            axion_media::Message::Record(chunk) => self.playlist_record_chunk(view, &chunk),
            axion_media::Message::Probe(state) => tracing::info!(%state, "media probe"),
            axion_media::Message::Failure { code, message } => {
                self.playlist_view_failed(view, &code, &message)
            }
            axion_media::Message::DoubleClick { id } => {
                let fullscreen = self.player.mode() != PlayerMode::Fullscreen;
                let command = axion_media::Command::new(&id, axion_media::Action::Fullscreen(fullscreen));
                self.media_command(view, &command);
            }
        }
    }

    /// The autofill script reported a sign-in form or a submitted password. Only the shown,
    /// unlocked tab counts, and logins are matched against the tab's own address.
    fn autofill_message(&mut self, view: ViewId, message: &str) {
        if Some(view) != self.active_view() || self.is_locked() {
            return;
        }
        let Some(url) = self.tabs.active().map(|t| t.url.clone()) else { return };
        let stored = self.passwords.borrow().stored_usernames(&url);
        let Some(event) = axion_vault::autofill::parse(message, &stored) else { return };
        self.passwords.borrow_mut().page_event(&self.config, view, &url, event);
    }

    fn passwords_outcome(&mut self, outcome: PasswordsOutcome) {
        match outcome {
            PasswordsOutcome::Nothing => {}
            PasswordsOutcome::Fill { view, script } => self.engine.run_script(view, &script, false),
            PasswordsOutcome::OpenWindow => self.open_passwords(),
        }
    }

    /// What the Passwords panel asks of the browser.
    fn passwords_panel_outcome(&mut self, outcome: WindowOutcome) {
        match outcome {
            WindowOutcome::Copy(text) => {
                self.passwords.borrow_mut().copy(&self.config, &mut self.clipboard, &text)
            }
            WindowOutcome::LockAccount => self.lock_account(),
            WindowOutcome::ConfigChanged => {
                self.config_dirty_since.get_or_insert(Instant::now());
            }
            WindowOutcome::Unlocked => {
                // Private tabs follow the vault; Settings shows the account's password state.
                self.sync_account_lock();
                let account = self.account_info();
                self.settings.set_account(account);
                self.update_lock();
            }
            WindowOutcome::FetchIcons(hosts) => {
                if self.password_icons.is_none() {
                    self.password_icons = Some(crate::engine_icons::fetch(hosts));
                }
            }
            WindowOutcome::ImportCsv(path) => {
                let status = self.passwords.borrow_mut().import_csv(&path);
                tracing::info!(%status, "password import or export finished");
            }
            WindowOutcome::Restore { path, password } => {
                let (status, _) = self.passwords.borrow_mut().restore(&self.config, &path, &password);
                tracing::info!(%status, "password import or export finished");
            }
            WindowOutcome::Export { path, password } => {
                let status = self.passwords.borrow().export(&path, &password);
                tracing::info!(%status, "password import or export finished");
            }
        }
    }

    /// Opens Passwords (the panel over the window; over Settings' place: Settings closes). Its
    /// lock screen's field takes the keyboard.
    fn open_passwords(&mut self) {
        self.close_popover(PopoverKind::Shields);
        self.close_popover(PopoverKind::PageMenu);
        self.passwords.borrow_mut().hide_prompt(None, true);
        self.close_settings();
        if !self.passwords_panel.is_open() {
            self.kit_focus_after_build = Some(crate::passwords_panel::UNLOCK_FIELD.to_owned());
        }
        self.passwords_panel.open();
        if self.ui.focused().is_some() {
            let events = self.ui.blur();
            self.handle_ui_events(events);
        }
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }

    /// Opens Settings (the panel over the window) with what it shows brought up to date; its
    /// search field takes the keyboard.
    fn open_settings(&mut self) {
        self.close_popover(PopoverKind::PageMenu);
        self.close_popover(PopoverKind::Shields);
        self.context_menus.close_for(crate::menu::MenuOwner::Account);
        let account = self.account_info();
        self.settings.set_account(account);
        let accounts = self.account_entries();
        self.settings.set_accounts(accounts);
        self.sync_about();
        self.settings.set_memory_used(self.memory.used());
        self.settings.set_site_permissions(self.permissions.model.borrow_mut().remembered());
        let view = self.default_browser_view();
        self.settings.set_default_browser(view);
        self.start_default_browser_check();
        self.push_network_state();
        if !self.settings.is_open() {
            self.kit_focus_after_build = Some(crate::settings::SEARCH_FIELD.to_owned());
        }
        // One panel at a time.
        self.close_passwords();
        self.settings.open();
        // The old UI's fields give up the keyboard to the panel.
        if self.ui.focused().is_some() {
            let events = self.ui.blur();
            self.handle_ui_events(events);
        }
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }

    /// Closes Settings.
    fn close_settings(&mut self) {
        self.settings.close();
    }

    /// Closes the Passwords panel.
    fn close_passwords(&mut self) {
        self.passwords_panel.close();
    }

    /// Capture aid: one log line per video Axion has state for.
    fn log_media_state(&self) {
        let tab = self.active_view().and_then(|v| self.primary_player(v));
        let playback = self.playlist.playback.as_ref().and_then(|p| p.player());
        let line = |p: Option<&axion_media::Player>| match p {
            Some(p) => format!(
                "time={:.2} duration={:.2} volume={:.2} muted={} paused={}",
                p.time, p.duration, p.volume, p.muted, p.paused
            ),
            None => "none".to_owned(),
        };
        tracing::info!(
            tab = %line(tab),
            playlist = %line(playback),
            playlist_volume = self.config.playlist.volume,
            playlist_muted = self.config.playlist.muted,
            "media state"
        );
    }

    fn primary_player(&self, view: ViewId) -> Option<&axion_media::Player> {
        find_tab(&self.tabs, &self.parked, view)?.media.as_ref()?.primary()
    }

    /// Selects the tab of `view`, switching between normal and private tabs if needed.
    fn show_view(&mut self, view: ViewId) {
        if !self.tabs.all().iter().any(|t| t.view == view) && self.parked.all().iter().any(|t| t.view == view)
        {
            self.toggle_private_mode();
        }
        // A tab of another tab set: that set comes up.
        if let Some((set, _)) = self.group(false).stashed_by_view(view) {
            self.show_tab_set_with(set, Some(view));
        }
        if let Some(i) = self.tabs.all().iter().position(|t| t.view == view) {
            self.select_tab(i);
        }
    }

    /// Previous: the page's previous-track handler, else the track starts over.
    fn now_playing_previous(&mut self) {
        let Some(view) = self.now_playing else { return };
        let handled = find_tab(&self.tabs, &self.parked, view)
            .and_then(|t| t.media.as_ref())
            .and_then(|m| m.session.as_ref())
            .is_some_and(|s| s.prev);
        self.now_playing_command(if handled {
            axion_media::Action::PreviousTrack
        } else {
            axion_media::Action::Seek(0.0)
        });
    }

    fn now_playing_command(&mut self, action: axion_media::Action) {
        let Some(view) = self.now_playing else {
            tracing::info!(?action, "Now Playing command without a tab");
            return;
        };
        let Some(id) = self.primary_player(view).map(|p| p.id.clone()) else {
            tracing::info!(?view, ?action, "Now Playing command: the tab has no player");
            return;
        };
        tracing::info!(?view, player = %id, ?action, "Now Playing command");
        self.media_command(view, &axion_media::Command::new(&id, action));
    }

    /// Moves the card's time on between the page's reports (they come a few times a second):
    /// the timeline and the clock run smoothly from the player's rate, and a report, a seek or
    /// a pause puts them right again (`update_now_playing`). Only the card's time changes; the
    /// kit redraws when the picture it makes would differ.
    fn tick_now_playing(&mut self) {
        let interval = Duration::from_millis(self.config.media.now_playing_tick_ms.max(16.0) as u64);
        let now = Instant::now();
        if self.now_tick_at.is_some_and(|at| now < at) {
            return;
        }
        let time = self.now_playing.and_then(|view| {
            let media = find_tab(&self.tabs, &self.parked, view)?.media.as_ref()?;
            let player = media.primary().filter(|p| p.is_playing())?;
            let since = media.received.map_or(0.0, |at| at.elapsed().as_secs_f64());
            Some(media.track_time(player, since, unix_now_secs()).time)
        });
        let shown = self.chrome.now_playing().now().is_some();
        let Some(time) = time.filter(|_| shown) else {
            // Nothing plays on the card: no clock to wake for.
            self.now_tick_at = None;
            return;
        };
        self.now_tick_at = Some(now + interval);
        if self.chrome.now_playing_mut().set_time(time) {
            self.kit.invalidate();
        }
    }

    /// Refreshes the sidebar card and the desktop's media controls.
    fn update_now_playing(&mut self) {
        // Private tabs' media stays out of the desktop; the card shows it in private mode only.
        let tab = self.now_playing.and_then(|v| find_tab(&self.tabs, &self.parked, v));
        let tab = tab.filter(|t| t.media.as_ref().and_then(|m| m.primary()).is_some());
        if tab.is_none() {
            if let Some(view) = self.now_playing {
                // Say why the card goes: the tab is gone, or its page reports no player.
                let why = match find_tab(&self.tabs, &self.parked, view) {
                    None => "its tab is gone",
                    Some(t) if t.media.is_none() && t.loading => {
                        "the tab is loading a new page (its media report starts over)"
                    }
                    Some(t) if t.media.is_none() => "the page has not reported media",
                    Some(_) => "the page reports no player any more",
                };
                tracing::info!(?view, why, "Now Playing card dropped");
            }
            self.now_playing = None;
        }
        let info = tab.and_then(|t| {
            let media = t.media.as_ref()?;
            let player = media.primary()?;
            let session = media.session.clone().unwrap_or_default();
            // The track's own length and position (the element's can be a chunk's), moved on
            // from when the page said so.
            let since = media.received.map_or(0.0, |at| at.elapsed().as_secs_f64());
            let track = media.track_time(player, since, unix_now_secs());
            let mut shown = player.clone();
            shown.time = track.time;
            shown.duration = track.duration;
            let title = if session.title.is_empty() { t.label() } else { session.title };
            Some(NowPlayingInfo {
                private: t.private,
                player: shown,
                title,
                artist: session.artist,
                album: session.album,
                artwork: session.artwork,
                image: media.image.clone(),
                url: t.url.clone(),
                host: display_host(&t.url),
                can_prev: session.prev,
                can_next: session.next,
                music: media.is_music(player, &t.url, &self.config.media.music_sites),
            })
        });
        // Why the card shows or not: logged when the pick changes (a debugging aid for reports).
        let pick = info.as_ref().map(|i| {
            let players = self
                .now_playing
                .and_then(|v| find_tab(&self.tabs, &self.parked, v))
                .and_then(|t| t.media.as_ref())
                .map(|m| {
                    m.players
                        .iter()
                        .map(|p| {
                            format!(
                                "{}:{:?}:{}x{} v{}x{} play={} hidden={} preview={} vol={}",
                                p.id,
                                p.kind,
                                p.w as i32,
                                p.h as i32,
                                p.vw as i32,
                                p.vh as i32,
                                p.is_playing(),
                                p.hidden,
                                p.preview,
                                p.volume
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            format!("{} music={} players={players:?}", i.player.id, i.music)
        });
        if pick != self.now_pick_logged {
            if let Some(pick) = &pick {
                tracing::info!(%pick, "Now Playing pick");
            }
            self.now_pick_logged = pick;
        }
        let private_shown = self.private_mode && !self.private_locked();
        let card_on = self.config.media.now_playing_card;
        let card = info.as_ref().filter(|i| card_on && card_shows(&self.config, i, private_shown)).map(|i| {
            NowPlaying {
                title: i.title.clone(),
                subtitle: if i.artist.is_empty() { i.host.clone() } else { i.artist.clone() },
                playing: i.player.is_playing(),
                time: i.player.time,
                duration: i.player.duration,
                live: i.player.live,
                can_prev: i.can_prev,
                can_next: i.can_next,
            }
        });
        let window_height = self.logical_size().y;
        self.chrome.set_now_playing(&mut self.ui, &self.config, card.as_ref(), window_height);
        // Artwork: what the page offers (never fetched for private tabs), else the site's icon.
        let art_url = info
            .as_ref()
            .filter(|i| !i.private && self.config.media.now_playing_artwork)
            .and_then(|i| first_web_url(&[&i.artwork, &i.player.poster, &i.image]).map(str::to_owned));
        self.now_art.want(art_url.as_deref());
        if let Some(i) = info.as_ref().filter(|_| card.is_some()) {
            let art = match (self.now_art.image(), self.favicons.get(&i.url)) {
                (Some(image), _) => Art::Image(image),
                (None, Some(icon)) => Art::Favicon(icon),
                (None, None) => Art::None,
            };
            self.chrome.set_now_playing_art(art);
        }
        if self.mpris.is_some() {
            let track = info.filter(|i| !i.private).map(|i| Track {
                playing: i.player.is_playing(),
                title: i.title,
                artist: i.artist,
                album: i.album,
                art_url: i.artwork,
                length: if i.player.live { 0.0 } else { i.player.duration },
                position: i.player.time,
                volume: if i.player.muted { 0.0 } else { i.player.volume },
                rate: i.player.rate,
                can_next: i.can_next,
                can_previous: i.can_prev,
            });
            // The process picks the window the desktop's controls are about (`sync_mpris`).
            self.process.windows.mpris.borrow_mut().publish(self.window_id(), track);
            self.sync_mpris();
        }
    }

    /// The desktop's media controls show the track of the window they are about (the one in
    /// front if it plays something, `media.desktop_controls_follow_focus`; else the one that
    /// started playing last), and that window takes their commands. Runs in every window.
    pub(super) fn sync_mpris(&mut self) {
        let Some(mpris) = self.mpris.clone() else { return };
        let front = self.process.views.services_window();
        let follow = self.config.media.desktop_controls_follow_focus;
        let before = self.process.windows.mpris.borrow().shown_window();
        let changed = self.process.windows.mpris.borrow_mut().changed(front, follow);
        let picked = self.process.windows.mpris.borrow().pick(front, follow);
        if let Some(track) = changed {
            if before != picked {
                tracing::info!(
                    window = picked.map(|w| w.0),
                    front = front.map(|w| w.0),
                    title = track.as_ref().map(|t| t.title.as_str()),
                    "the desktop's media controls follow a window"
                );
            }
            mpris.borrow_mut().update(track);
        }
        // Without any track the commands are the driver's (as before: a Raise still raises).
        let mine = match picked {
            Some(window) => window == self.window_id(),
            None => self.drives_process(),
        };
        if mine {
            self.handle_mpris();
        }
    }

    fn handle_mpris(&mut self) {
        let Some(commands) = self.mpris.as_ref().map(|m| m.borrow().commands()) else { return };
        if !commands.is_empty() {
            tracing::debug!(
                window = self.window_id().0,
                count = commands.len(),
                "media keys for this window"
            );
        }
        for command in commands {
            use axion_media::Action as A;
            let action = match command {
                MprisCommand::Raise => {
                    self.window.focus_window();
                    if let Some(view) = self.now_playing {
                        self.show_view(view);
                    }
                    continue;
                }
                MprisCommand::Play => A::Play,
                MprisCommand::Pause => A::Pause,
                MprisCommand::PlayPause => A::Toggle,
                MprisCommand::Stop => A::Stop,
                MprisCommand::Next => A::NextTrack,
                MprisCommand::Previous => {
                    self.now_playing_previous();
                    continue;
                }
                MprisCommand::Seek(by) => A::Skip(by),
                MprisCommand::SetPosition(to) => A::Seek(to),
                MprisCommand::Volume(v) => A::Volume(v),
                MprisCommand::Rate(r) => A::Rate(r),
            };
            // The Playlist's video, while it plays, is what the desktop's controls are about.
            if self.playlist.playback.as_ref().is_some_and(|p| p.player().is_some()) {
                self.playlist_media(action);
            } else {
                self.now_playing_command(action);
            }
        }
    }

    /// A page's own Picture-in-Picture button (`video.requestPictureInPicture()`, or
    /// `document.exitPictureInPicture()` with `on` false) asks for Axion's PiP window.
    fn page_pip_request(&mut self, view: ViewId, id: &str, on: bool) {
        let mine = self
            .pip
            .as_ref()
            .is_some_and(|p| p.view == Some(view) && p.player.as_ref().is_some_and(|pl| pl.id == id));
        if !on {
            if mine {
                self.end_pip(view, None, false);
            }
            return;
        }
        if !self.config.media.page_pip || mine || find_tab(&self.tabs, &self.parked, view).is_none() {
            return;
        }
        let player = self.media_of(view).and_then(|(media, _)| media.get(id).cloned());
        match player {
            Some(player) if player.kind == axion_media::Kind::Video => self.start_pip(view, player),
            _ => tracing::debug!(
                id,
                "ignored a page's Picture in Picture request for something that is no video"
            ),
        }
    }

    fn start_pip(&mut self, view: ViewId, player: axion_media::Player) {
        if let Some(old) = self.pip_view().filter(|&v| v != view) {
            self.end_pip(old, None, false);
        }
        // The page's own state follows (`pictureInPictureElement`, `enterpictureinpicture`).
        if !self.is_playback_view(view) {
            self.media_command(
                view,
                &axion_media::Command::new(&player.id, axion_media::Action::PipState(true)),
            );
        }
        if self.chrome.page_fullscreen() {
            let leave = axion_media::Command::new(&player.id, axion_media::Action::Fullscreen(false));
            self.media_command(view, &leave);
        }
        // Its window opens from the event loop (`sync_windows`).
        let (device, queue, config) = (&self.device, &self.queue, &self.config);
        let saved = &self.window_state;
        self.pip
            .get_or_insert_with(|| {
                let mut pip = PipWindow::new(device, queue, config);
                if config.window.restore_pip_size
                    && let (Some(w), Some(h)) = (saved.pip_width, saved.pip_height)
                {
                    pip.set_remembered(Some(Vec2::new(w as f32, h as f32)));
                }
                pip
            })
            .show(view, player);
    }

    /// The size the user gave the PiP window is remembered in `window.toml` (if allowed).
    fn sync_pip_size(&mut self) {
        let Some(size) = self.pip.as_mut().and_then(PipWindow::take_user_size) else { return };
        if !self.config.window.restore_pip_size {
            return;
        }
        let (w, h) = (f64::from(size.x.round()), f64::from(size.y.round()));
        if self.window_state.pip_width != Some(w) || self.window_state.pip_height != Some(h) {
            self.window_state.pip_width = Some(w);
            self.window_state.pip_height = Some(h);
            self.window_state_dirty.get_or_insert_with(Instant::now);
        }
    }

    fn pip_view(&self) -> Option<ViewId> {
        self.pip.as_ref().and_then(|p| p.view)
    }

    /// A page opened its Document Picture-in-Picture window (`view`): it floats in a window
    /// of Axion's, opened from the event loop (`sync_windows`).
    fn start_doc_pip(&mut self, view: ViewId, opener: ViewId, asked: Vec2) {
        // One at a time, like the browser's own.
        self.end_doc_pip(true);
        tracing::info!(?view, ?opener, ?asked, "Document Picture-in-Picture window");
        let pip = DocPipWindow::new(&self.device, &self.queue, &self.config, view, opener, asked);
        // The page's window has its size at once (`pipWindow.innerWidth` is read right after
        // `requestWindow()` resolves, long before the OS window exists); the real size follows
        // when the window opens.
        self.engine.resize(view, ViewSize { logical: pip.initial_size(), scale: self.scale() });
        self.doc_pip = Some(pip);
    }

    /// Ends the Document PiP window; `close_view` also closes the page's window.
    fn end_doc_pip(&mut self, close_view: bool) {
        let Some(mut pip) = self.doc_pip.take() else { return };
        pip.hide();
        if close_view {
            self.engine.close_view(pip.view);
        }
    }

    fn doc_pip_outcomes(&mut self, outcomes: Vec<DocPipOutcome>) {
        for outcome in outcomes {
            match outcome {
                DocPipOutcome::Close => self.end_doc_pip(true),
                DocPipOutcome::BackToTab => {
                    let opener = self.doc_pip.as_ref().map(|d| d.opener);
                    self.end_doc_pip(true);
                    if let Some(opener) = opener {
                        self.show_view(opener);
                    }
                }
                DocPipOutcome::Resized(view, size) => self.engine.resize(view, size),
                DocPipOutcome::Input(view, event) => self.engine.send_input(view, &event),
            }
        }
    }

    pub fn is_doc_pip_window(&self, id: winit::window::WindowId) -> bool {
        self.doc_pip.as_ref().and_then(DocPipWindow::id) == Some(id)
    }

    pub fn doc_pip_window_event(&mut self, event: WindowEvent) {
        let Some(pip) = &mut self.doc_pip else { return };
        let outcomes = pip.window_event(event, &self.config);
        self.doc_pip_outcomes(outcomes);
    }

    /// Keeps the Document PiP window's picture current; it ends with its opener tab.
    fn update_doc_pip(&mut self) {
        let Some(pip) = &self.doc_pip else { return };
        if find_tab(&self.tabs, &self.parked, pip.opener).is_none() {
            self.end_doc_pip(true);
            return;
        }
        let view = pip.view;
        self.engine.set_hidden(view, false);
        self.engine.request_frame(view);
        let picture = self.engine.frame(view).map(|frame| {
            let size = (frame.texture.width(), frame.texture.height());
            (frame.texture.create_view(&Default::default()), size)
        });
        let outcomes = self.doc_pip.as_mut().map(|pip| pip.render(picture)).unwrap_or_default();
        self.doc_pip_outcomes(outcomes);
    }

    /// Opens the windows that need the event loop: Picture in Picture and Document PiP (the
    /// only windows besides the browser's; Settings and Passwords are panels in it).
    pub fn sync_windows(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(pip) = self.doc_pip.as_mut().filter(|p| p.needs_window()) {
            match pip.open(event_loop, &self.instance, &self.adapter, &self.config) {
                Ok(()) => {
                    // The page's window starts at the size the window has.
                    let (view, size) = (pip.view, pip.view_size());
                    if let Some(size) = size {
                        self.engine.resize(view, size);
                    }
                }
                Err(e) => {
                    tracing::error!("Document Picture-in-Picture failed: {e:#}");
                    self.end_doc_pip(true);
                }
            }
        }
        let Some(pip) = self.pip.as_mut().filter(|p| p.needs_window()) else { return };
        if let Err(e) = pip.open(event_loop, &self.instance, &self.adapter, &self.config) {
            tracing::error!("Picture in Picture failed: {e:#}");
            if let Some(view) = pip.view {
                self.end_pip(view, None, false);
            }
        }
    }

    pub fn is_pip_window(&self, id: winit::window::WindowId) -> bool {
        self.pip.as_ref().and_then(PipWindow::id) == Some(id)
    }

    pub fn is_main_window(&self, id: winit::window::WindowId) -> bool {
        self.window.id() == id
    }

    pub fn pip_window_event(&mut self, event: WindowEvent) {
        let Some(pip) = &mut self.pip else { return };
        let outcomes = pip.window_event(event, &self.config);
        self.sync_pip_size();
        self.pip_outcomes(outcomes);
    }

    fn pip_outcomes(&mut self, outcomes: Vec<PipOutcome>) {
        for outcome in outcomes {
            self.pip_outcome(Some(outcome));
        }
    }

    fn pip_outcome(&mut self, outcome: Option<PipOutcome>) {
        match outcome {
            Some(PipOutcome::Command(view, command)) => self.media_command(view, &command),
            Some(PipOutcome::Commands(view, commands)) => {
                for command in commands {
                    self.media_command(view, &command);
                }
            }
            Some(PipOutcome::Close(view, id)) => self.end_pip(view, Some(&id), false),
            Some(PipOutcome::BackToTab(view)) => {
                self.end_pip(view, None, true);
                self.window.focus_window();
            }
            None => {}
        }
    }

    /// Ends PiP; `pause` with the player's id pauses the video (the × button).
    fn end_pip(&mut self, view: ViewId, pause: Option<&str>, show_tab: bool) {
        if self.is_playback_view(view) {
            // The Playlist's playback: no tab to go back to.
            if let Some(id) = pause {
                self.media_command(view, &axion_media::Command::new(id, axion_media::Action::Pause));
            }
            if let Some(pip) = &mut self.pip {
                pip.hide();
            }
            self.playlist_pip_ended(show_tab);
            return;
        }
        if let Some(id) = self.pip.as_ref().and_then(|p| p.player.as_ref()).map(|p| p.id.clone()) {
            self.media_command(view, &axion_media::Command::new(&id, axion_media::Action::PipState(false)));
        }
        let takeover =
            self.pip.as_ref().filter(|p| p.takeover).and_then(|p| p.player.as_ref()).map(|p| p.id.clone());
        if let Some(id) = takeover {
            self.media_command(view, &axion_media::Command::new(&id, axion_media::Action::Takeover(false)));
        }
        if let Some(id) = pause {
            self.media_command(view, &axion_media::Command::new(id, axion_media::Action::Pause));
        }
        if let Some(pip) = &mut self.pip {
            pip.hide();
        }
        if show_tab {
            self.show_view(view);
        } else if Some(view) != self.active_view() {
            self.engine.set_hidden(view, true);
        }
    }

    /// Keeps the PiP picture current: the video's part of its tab while that tab is shown,
    /// otherwise the whole (hidden, still rendering) tab, where the video covers the page.
    fn update_pip(&mut self) {
        let Some(view) = self.pip_view() else { return };
        let mut id =
            self.pip.as_ref().and_then(|p| p.player.as_ref()).map(|p| p.id.clone()).unwrap_or_default();
        // The page swapped its video (an ad that was skipped is hidden and plays on, the content
        // starts in another element): the window follows the video that plays now, else it
        // would show the hidden ad's black picture while its sound goes on.
        let successor = (!self.is_playback_view(view))
            .then(|| self.media_of(view).and_then(|(media, _)| media.successor_of(&id).cloned()))
            .flatten();
        if let Some(next) = successor {
            tracing::info!(from = %id, to = %next.id, "Picture in Picture follows the page's video");
            let covering = self.pip.as_ref().is_some_and(|p| p.takeover);
            self.media_command(view, &axion_media::Command::new(&id, axion_media::Action::PipState(false)));
            if covering {
                self.media_command(
                    view,
                    &axion_media::Command::new(&id, axion_media::Action::Takeover(false)),
                );
            }
            self.media_command(
                view,
                &axion_media::Command::new(&next.id, axion_media::Action::PipState(true)),
            );
            if covering {
                self.media_command(
                    view,
                    &axion_media::Command::new(&next.id, axion_media::Action::Takeover(true)),
                );
            }
            id = next.id.clone();
            if let Some(pip) = &mut self.pip {
                pip.player = Some(next);
            }
        }
        let found = self.media_of(view).map(|(media, dpr)| (media.get(&id).cloned(), dpr));
        let Some((Some(player), dpr)) = found else {
            // The tab closed or its page went away: PiP ends with it.
            if let Some(pip) = &mut self.pip {
                pip.hide();
            }
            return;
        };
        // The Playlist's playback is only the video: nothing to cover, and its view is kept
        // alive and sized by the Playlist.
        let own_view = self.is_playback_view(view);
        let shown = !own_view && Some(view) == self.active_view() && !self.overview.is_open();
        let takeover = self.pip.as_ref().is_some_and(|p| p.takeover);
        if own_view {
            self.engine.request_frame(view);
        } else if shown && takeover {
            self.media_command(view, &axion_media::Command::new(&id, axion_media::Action::Takeover(false)));
        } else if !shown && !takeover {
            self.media_command(view, &axion_media::Command::new(&id, axion_media::Action::Takeover(true)));
            self.engine.set_hidden(view, false);
            // A hidden-then-shown view only renders again after a resize.
            self.engine.resize(view, self.view_size_for(view));
        }
        if !shown && !own_view {
            self.engine.request_frame(view);
        }
        let cover = if player.audio_only() { self.audio_cover(view) } else { None };
        let picture = self.engine.frame(view).map(|frame| {
            let tex = Vec2::new(frame.texture.width() as f32, frame.texture.height() as f32);
            let uv = if !shown {
                letterbox(tex, player.aspect())
            } else {
                // The video itself, not its element's black bars around it.
                let (x, y, w, h) = player.picture_rect();
                let r = Rect::new(x * dpr, y * dpr, w * dpr, h * dpr);
                let min = (r.origin / tex).clamp(Vec2::ZERO, Vec2::ONE);
                let max = ((r.origin + r.size) / tex).clamp(Vec2::ZERO, Vec2::ONE);
                Rect { origin: min, size: (max - min).max(Vec2::splat(0.001)) }
            };
            let size = (frame.texture.width(), frame.texture.height());
            ((frame.texture.create_view(&Default::default()), size), uv)
        });
        if let Some(pip) = &mut self.pip {
            pip.takeover = !shown;
            pip.cover = cover;
            pip.player = Some(player);
            let outcomes = pip.render(picture, &self.config);
            self.pip_outcomes(outcomes);
        }
        self.sync_pip_size();
    }

    /// Whole-page fullscreen (F11): the window goes fullscreen and Axion's chrome gives way
    /// to the page; the page's own element fullscreen (video) is separate and keeps working.
    fn set_presentation(&mut self, on: bool) {
        if !self.chrome.set_presentation(on) {
            return;
        }
        self.fullscreen_reveal_at = None;
        let window = on || self.chrome.page_fullscreen();
        self.window.set_fullscreen(window.then_some(Fullscreen::Borderless(None)));
        self.update_layout();
    }

    /// Whether the bars may be brought back over the F11 fullscreen page now.
    fn fullscreen_reveal_wanted(&self) -> bool {
        self.config.layout.fullscreen_reveal_chrome
            && self.chrome.presentation()
            && !self.chrome.page_fullscreen()
            && !self.playlist.fullscreen
            && !self.overview.is_open()
            && !self.is_locked()
    }

    /// F11 fullscreen, like Safari's and Chrome's: the pointer resting at the window's top
    /// edge (`layout.fullscreen_reveal_edge`, for `fullscreen_reveal_delay`) brings the bars
    /// back over the page, which keeps its size; they go again once the pointer leaves them,
    /// unless a menu, popover or the address field is in use.
    fn fullscreen_reveal_pointer(&mut self, p: Vec2) {
        if !self.fullscreen_reveal_wanted() {
            self.fullscreen_reveal_at = None;
            if self.chrome.fullscreen_revealed() {
                self.chrome.set_fullscreen_reveal(false);
            }
            return;
        }
        let layout = &self.config.layout;
        if self.chrome.fullscreen_revealed() {
            let below = p.y > self.chrome.revealed_bottom(&self.ui) + layout.margin;
            let busy = self.ui.focused().is_some() || (self.tooltips_blocked() && !self.find.is_open());
            if below && !busy {
                self.chrome.set_fullscreen_reveal(false);
            }
            return;
        }
        if p.y <= layout.fullscreen_reveal_edge {
            let delay = Duration::from_secs_f32(layout.fullscreen_reveal_delay.max(0.0));
            self.fullscreen_reveal_at.get_or_insert(Instant::now() + delay);
        } else {
            self.fullscreen_reveal_at = None;
        }
    }

    fn update_player(&mut self) {
        // Another tab shown (a link from a fullscreen player, a tab switch): fullscreen ends.
        self.sync_page_fullscreen();
        self.retry_site_click();
        self.verify_pause();
        self.update_pip();
        self.update_doc_pip();
        let locked = self.is_locked();
        let tab = self.tabs.active().filter(|_| !self.overview.is_open() && !locked);
        // Fullscreen from the Playlist: the player is about its playback view.
        let playback = self.playlist.playback.as_ref().filter(|_| self.playlist.fullscreen);
        let player_view = playback.map(|p| p.view).or(tab.map(|t| t.view));
        // Sound without a picture shows the item's cover (only fetched while something is full screen).
        let cover = match player_view {
            Some(view) if self.chrome.page_fullscreen() || playback.is_some() => self.audio_cover(view),
            _ => None,
        };
        let playback = self.playlist.playback.as_ref().filter(|_| self.playlist.fullscreen);
        let tab = self.tabs.active().filter(|_| !self.overview.is_open() && !locked);
        // What the fullscreen heading falls back on: the playing Playlist item, else the page.
        let (page_title, page_url) = match playback {
            Some(p) => {
                self.playlist.item(p.item).map(|i| (i.title.clone(), i.page_url.clone())).unwrap_or_default()
            }
            None => tab.map(|t| (t.title.clone(), t.url.clone())).unwrap_or_default(),
        };
        let cx = PlayerContext {
            cover,
            view: playback.map(|p| p.view).or(tab.map(|t| t.view)),
            media: match playback {
                Some(p) => p.media.as_ref(),
                None => tab.and_then(|t| t.media.as_ref()),
            },
            page: self.page_rect(),
            pointer: self.pointer,
            page_fullscreen: self.chrome.page_fullscreen(),
            page_title: &page_title,
            page_url: &page_url,
        };
        self.player.update(&self.config, cx);
        self.sync_player_cover();
        // The pointer hides with fullscreen controls that hid, and is back when they return
        // or the fullscreen ends: update it on that change, not only on the next pointer event.
        let pointer_hidden = self.player.mode() == PlayerMode::Fullscreen && !self.player.is_shown();
        if pointer_hidden != self.player_pointer_hidden {
            self.player_pointer_hidden = pointer_hidden;
            self.update_cursor();
        }
        if let Some((view, command)) = self.player.takeover_command() {
            self.media_command(view, &command);
        }
        if let Some((view, command)) = self.player.caption_command(&self.config) {
            self.media_command(view, &command);
        }
        // `media.auto_pip_on_tab_switch`: the video playing in the tab left goes into PiP.
        self.sync_auto_pip();
    }

    // ---- session ----

    /// Reopens the last session. The tab groups (the user's organisation: name, colour, icon,
    /// fold, order) always come back, whatever the startup setting says; with `restore_tabs`
    /// their tabs and the other tabs come back too (the active one loads, the others stay
    /// unloaded until shown), else the groups come back empty. Returns true when the shown
    /// tab set has tabs now; false means the caller opens a fresh tab in it.
    fn restore_session(&mut self, restore_tabs: bool) -> bool {
        let data = &self.config.data;
        let (retries, pause) =
            (data.session_read_retries, Duration::from_millis(u64::from(data.session_read_retry_ms)));
        let read = match self.store.as_ref() {
            Some(store) => crate::session_guard::read_session(store, &SESSION_META_KEYS, retries, pause),
            None => crate::session_guard::SessionRead::Failed {
                attempts: 1,
                error: "the database could not be opened".to_owned(),
            },
        };
        match read {
            crate::session_guard::SessionRead::Ok(state) => {
                self.session_guard.read_ok(state.is_empty());
                self.apply_session(state, restore_tabs, false)
            }
            crate::session_guard::SessionRead::Failed { attempts, error } => {
                self.session_read_failed(attempts, &error);
                false
            }
        }
    }

    /// The backoff before the next background read, from how many failed so far.
    fn session_retry_delay(&self, failed_rounds: u32) -> Duration {
        let data = &self.config.data;
        crate::session_guard::retry_delay(
            failed_rounds,
            Duration::from_millis(u64::from(data.session_read_retry_ms)),
            Duration::from_millis(u64::from(data.session_retry_max_ms)),
        )
    }

    /// The session could not be read: saving stays paused, the rows are copied aside if the
    /// database allows, and the reads go on in the background (see [`Self::session_tick`]).
    fn session_read_failed(&mut self, attempts: u32, error: &str) {
        self.session_guard.read_failed(attempts);
        tracing::warn!(
            attempts,
            "the saved session could not be read ({error}); saving the session is paused until it can be"
        );
        if let Some(store) = self.store.as_ref() {
            match store.backup_session_rows() {
                Ok(n) => tracing::info!(tabs = n, "the session's rows were copied to session_tabs_backup"),
                Err(e) => tracing::warn!("copying the session's rows aside failed too: {e}"),
            }
        }
        self.session_rounds = 0;
        self.session_retry_at = Some(Instant::now() + self.session_retry_delay(0));
    }

    /// While the session is unread (the start failed to read it): tries again in the background
    /// (its own connection, so the window never waits for the lock), and when a read works,
    /// merges the saved tabs and groups into the running window and lifts the write guard.
    fn session_tick(&mut self) {
        if self.private_window || !self.session_guard.needs_read() {
            return;
        }
        if let Some(rx) = &self.session_fetch {
            match rx.try_recv() {
                Ok(fetch) => {
                    self.session_fetch = None;
                    self.on_session_fetch(fetch);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.session_fetch = None;
                    self.session_retry_at =
                        Some(Instant::now() + self.session_retry_delay(self.session_rounds));
                }
            }
            return;
        }
        if self.session_retry_at.is_none_or(|at| Instant::now() < at) {
            return;
        }
        self.session_retry_at = None;
        let path = self.profile_dir.join("axion.sqlite");
        let open = self.store.is_none();
        let data = &self.config.data;
        let (busy, retries, pause) = (
            Duration::from_millis(u64::from(data.db_busy_timeout_ms)),
            data.session_read_retries,
            Duration::from_millis(u64::from(data.session_read_retry_ms)),
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let waker = self.session_waker.clone();
        let spawned = std::thread::Builder::new().name("session-read".into()).spawn(move || {
            let fetch = match axion_store::Store::open_with_busy_timeout(&path, busy) {
                Ok(store) => {
                    let read = crate::session_guard::read_session(&store, &SESSION_META_KEYS, retries, pause);
                    SessionFetch { store: open.then_some(store), read }
                }
                Err(e) => SessionFetch {
                    store: None,
                    read: crate::session_guard::SessionRead::Failed { attempts: 1, error: e.to_string() },
                },
            };
            let _ = tx.send(fetch);
            if let Some(wake) = &waker {
                wake.wake();
            }
        });
        match spawned {
            Ok(_) => self.session_fetch = Some(rx),
            Err(e) => {
                tracing::warn!("starting the session reading thread failed: {e}");
                self.session_retry_at = Some(Instant::now() + self.session_retry_delay(self.session_rounds));
            }
        }
    }

    fn on_session_fetch(&mut self, fetch: SessionFetch) {
        match fetch.read {
            crate::session_guard::SessionRead::Ok(state) => {
                if self.store.is_none()
                    && let Some(store) = fetch.store
                {
                    self.store.set(store);
                }
                tracing::info!(
                    tabs = state.tabs.len(),
                    groups = state.groups.len(),
                    "the saved session can be read now: restoring it into the open window"
                );
                self.session_guard.read_ok(state.is_empty());
                self.session_retry_at = None;
                let restore_tabs =
                    crate::settings::startup_plan(&self.config) == crate::settings::StartupPlan::Restore;
                self.apply_session(state, restore_tabs, true);
                // What is stored and what is open differ: the next check writes the union.
                self.saved_session = None;
                self.session_dumped = None;
            }
            crate::session_guard::SessionRead::Failed { attempts, error } => {
                self.session_guard.read_failed(attempts);
                self.session_rounds = self.session_rounds.saturating_add(1);
                tracing::warn!(
                    attempts = self.session_guard.failed_attempts(),
                    "the saved session still cannot be read ({error}); saving stays paused"
                );
                self.session_retry_at = Some(Instant::now() + self.session_retry_delay(self.session_rounds));
            }
        }
    }

    /// The line for the Task Manager and about:diagnostics while the session is not written.
    pub(crate) fn session_notice(&self) -> Option<String> {
        if self.private_window {
            return None;
        }
        self.session_guard.status_line()
    }

    /// Brings the saved session into the window. At the start (`merge` false) the shown set,
    /// its selected tab and the active tab are the saved ones; later (`merge`, the session
    /// could only be read after the window opened) everything saved is added beside what the
    /// user opened meanwhile, without selecting, loading or closing anything (a tab set that was
    /// empty gets its saved selected tab). The session's other windows open as windows of
    /// their own afterwards (see [`Self::restore_other_windows`]).
    fn apply_session(
        &mut self,
        mut state: axion_store::SessionState,
        restore_tabs: bool,
        merge: bool,
    ) -> bool {
        let others = std::mem::take(&mut state.windows);
        let shown = self.apply_session_tabs(state, restore_tabs, merge);
        self.restore_other_windows(others, restore_tabs);
        shown
    }

    /// [`Self::apply_session`] for this window's own part of the session.
    fn apply_session_tabs(
        &mut self,
        state: axion_store::SessionState,
        restore_tabs: bool,
        merge: bool,
    ) -> bool {
        let axion_store::SessionState {
            tabs: all,
            active: all_active,
            groups: mut saved_groups,
            meta,
            windows: other_windows,
        } = state;
        // (A fold flag that is not given stays as it is: another window's tabs merged in.)
        let flag = |i: usize| meta.get(i).map(|v| v.as_deref() == Some("1"));
        if let Some(folded) = flag(1) {
            self.group_mut(true).ungrouped_collapsed = folded;
        }
        let size = self.view_size();
        // The saved tabs are the normal tabs': also while the window shows private tabs (a late
        // merge), they go into the normal ones.
        if let Some(folded) = flag(0) {
            self.group_mut(false).ungrouped_collapsed = folded;
        }
        debug_assert!(other_windows.is_empty(), "taken out by `apply_session`");
        // The tabs come back per the setting, but the groups (also those only the tabs know
        // of) are the user's and always do, before anything can return early.
        Self::complete_groups(&mut saved_groups, &all);
        // Merging into a running window: the saved groups may share ids with groups made
        // since; they join by name or get new ids, and their tabs follow.
        let remap = if merge {
            Self::merge_saved_groups(self.group_mut(false), saved_groups)
        } else {
            self.restore_groups(saved_groups);
            std::collections::HashMap::new()
        };
        let all: Vec<axion_store::SessionTab> = all
            .into_iter()
            .map(|mut t| {
                t.group = t.group.map(|g| remap.get(&g).copied().unwrap_or(g));
                t
            })
            .collect();
        let (saved, active) = if restore_tabs { (all, all_active) } else { (Vec::new(), 0) };
        let known: Vec<u32> = self.group(false).groups().iter().map(|g| g.id).collect();
        let max_age = i64::from(self.config.tabs.close_after_days) * DAY_SECONDS;
        let plan = Self::plan_restore(&saved, active, &known, max_age, unix_now());
        if !merge {
            self.group_mut(false).switch_set(plan.shown);
        }
        // A merge only picks the selected tab of a set that is empty now and not shown: where
        // the user already works, nothing is selected, loaded or closed behind their back.
        let current = self.group(false).current_set();
        let empty_sets: Vec<Option<u32>> = plan
            .tabs
            .iter()
            .map(|p| p.set)
            .filter(|&set| set != current && self.group(false).set_tabs(set).is_empty())
            .collect();
        let mut kept: usize = 0;
        let mut kept_shown: usize = 0;
        for planned in &plan.tabs {
            let saved_tab = &saved[planned.index];
            let (url, title) = (&saved_tab.url, &saved_tab.title);
            kept += 1;
            if planned.set == plan.shown {
                kept_shown += 1;
            }
            // Every tab starts unloaded with its back/forward list; the one shown loads at
            // once. Merged tabs stay unloaded: the user is working in the window already.
            let view = self.engine.create_discarded_view(url, size, false);
            let history = saved_tab.history.as_ref().filter(|_| self.config.tabs.restore_history);
            if let Some(history) = history.and_then(|h| tabgroups::nav_history(h, url)) {
                self.engine.set_navigation_history(view, history);
            }
            if plan.live == Some(planned.index)
                && !merge
                && let Err(e) = self.engine.restore(view)
            {
                tracing::error!("restoring {url} failed: {e}");
            }
            let mut tab = Tab::new(view, url);
            tab.history = history.cloned();
            tab.title.clone_from(title);
            tab.pinned = saved_tab.pinned;
            if saved_tab.last_viewed > 0 {
                tab.last_viewed = saved_tab.last_viewed;
            }
            if self.engine.is_discarded(view) {
                tab.lifecycle = Lifecycle::Discarded;
                tab.loading = false;
            }
            let select = planned.select && (!merge || empty_sets.contains(&planned.set));
            self.group_mut(false).push_to_set(planned.set, tab, select);
        }
        self.tabs_changed = true;
        if merge {
            tracing::info!(tabs = kept, groups = known.len(), "session merged into the open window");
            return true;
        }
        if kept_shown == 0 {
            tracing::info!(
                tabs = kept,
                groups = known.len(),
                "session restored without tabs in the shown set"
            );
            return false;
        }
        self.on_active_changed(None);
        tracing::info!(tabs = kept, groups = known.len(), "session restored");
        true
    }

    /// What the session holds now: tabs of every set, groups, and the fold flags.
    /// What the session holds now: tabs of every set, groups, and the fold flags; for the
    /// driver also the other windows as they last published themselves.
    fn session_snapshot(&self) -> SessionSnapshot {
        let normal = if self.private_mode { &self.parked } else { &self.tabs };
        let (tabs, active) = Self::session_tabs(normal);
        let mut windows = if self.drives_process() {
            self.process.windows.other_sessions(self.window_id())
        } else {
            Vec::new()
        };
        let mut snapshot = SessionSnapshot {
            tabs,
            active,
            groups: Self::session_groups(normal),
            folded: normal.ungrouped_collapsed,
            private_folded: (if self.private_mode { &self.tabs } else { &self.parked }).ungrouped_collapsed,
            windows: Vec::new(),
        };
        // A private window has no tabs of the session: the next window is the first one.
        if self.private_window && !windows.is_empty() {
            let first = windows.remove(0);
            (snapshot.tabs, snapshot.active, snapshot.groups, snapshot.folded) =
                (first.tabs, first.active, first.groups, first.folded);
        }
        snapshot.windows = windows;
        snapshot
    }

    /// This window's part of the session for the driver to write (`None`: none, a private
    /// window). See `process_windows.rs`.
    fn window_session(&self) -> Option<axion_store::SessionWindow> {
        if self.private_window {
            return None;
        }
        let normal = if self.private_mode { &self.parked } else { &self.tabs };
        let (tabs, active) = Self::session_tabs(normal);
        let state = &self.window_state;
        let bounds = if state.width >= 1.0 && state.height >= 1.0 {
            Some(axion_store::WindowBounds {
                x: state.x,
                y: state.y,
                width: state.width.round() as u32,
                height: state.height.round() as u32,
                maximized: state.maximized,
            })
        } else {
            // Not tracked yet (a window that never changed, or was minimized since it opened):
            // where it is now.
            let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
            let at = self.window.outer_position().ok();
            (size.width >= 1.0 && size.height >= 1.0).then(|| axion_store::WindowBounds {
                x: at.map(|p| p.x),
                y: at.map(|p| p.y),
                width: size.width.round() as u32,
                height: size.height.round() as u32,
                maximized: self.window.is_maximized(),
            })
        };
        Some(axion_store::SessionWindow {
            tabs,
            active,
            groups: Self::session_groups(normal),
            folded: normal.ungrouped_collapsed,
            bounds,
        })
    }

    /// A window that does not write the session hands its part to the driver a moment after
    /// it changed (`force`: now, when it closes with the process or was just restored).
    pub(super) fn publish_session_if_due(&mut self, force: bool) {
        if self.drives_process() {
            return;
        }
        if !force && self.session_checked.elapsed() < SESSION_PUBLISH_DELAY {
            return;
        }
        self.session_checked = Instant::now();
        self.process.windows.publish_session(self.window_id(), self.window_session());
    }

    /// Writes the open (non-private) tabs and groups, together, a moment after they last
    /// changed (`force`: now, when quitting, whether anything seems to have changed or not).
    /// What is written is compared with what is open instead of trusting change flags, so no
    /// edit of tabs or groups can be missed. The driver writes the whole process's session: its
    /// own tabs as the first window, the other windows' as they published them.
    fn save_session_if_due(&mut self, force: bool) {
        // The process's other windows hand theirs to the driver (`publish_session_if_due`).
        if !self.drives_process() {
            return;
        }
        if !force && self.session_checked.elapsed() < SESSION_SAVE_DELAY {
            return;
        }
        self.session_checked = Instant::now();
        let snapshot = self.session_snapshot();
        if !self.session_guard.may_save() {
            // The stored session was never read in this process: whatever is stored stays
            // untouched. On the way out the open tabs go to a recovery file instead.
            if force && !self.private_window {
                self.dump_unsaved_session(&snapshot);
            }
            return;
        }
        if self.saved_session.as_ref() == Some(&snapshot) {
            return;
        }
        let meta = [
            (UNGROUPED_FOLDED_META, snapshot.folded.then_some("1")),
            (PRIVATE_FOLDED_META, snapshot.private_folded.then_some("1")),
        ];
        let data = &self.config.data;
        // Quitting tries a few times (the lock may be a moment's); the 2 s check retries anyway.
        let (retries, pause) = if force {
            (data.session_read_retries, Duration::from_millis(u64::from(data.session_read_retry_ms)))
        } else {
            (0, Duration::ZERO)
        };
        let Some(store) = self.store.as_ref() else {
            if force {
                self.dump_unsaved_session(&snapshot);
            }
            return;
        };
        let mut wait = pause;
        let mut attempt = 0;
        let result = loop {
            let r = store.save_session_windows(
                &snapshot.tabs,
                snapshot.active,
                &snapshot.groups,
                &meta,
                &snapshot.windows,
            );
            match r {
                Err(_) if attempt < retries => {
                    attempt += 1;
                    std::thread::sleep(wait);
                    wait = wait.saturating_mul(2);
                }
                r => break r,
            }
        };
        match result {
            Ok(()) => {
                self.saved_session = Some(snapshot);
                self.session_dumped = None;
            }
            Err(e) => {
                // The snapshot stays unsaved: the next check (2 s) tries again.
                tracing::warn!("saving the session failed ({e}); trying again");
                if force {
                    self.dump_unsaved_session(&snapshot);
                }
            }
        }
    }

    /// Writes the open tabs to `session-recovery-<time>.json` in the profile (the last few
    /// stay) when they could not go into the database; once per distinct state.
    fn dump_unsaved_session(&mut self, snapshot: &SessionSnapshot) {
        if self.session_dumped.as_ref() == Some(snapshot)
            || (snapshot.tabs.is_empty() && snapshot.windows.iter().all(|w| w.tabs.is_empty()))
        {
            return;
        }
        let state = axion_store::SessionState {
            tabs: snapshot.tabs.clone(),
            active: snapshot.active,
            groups: snapshot.groups.clone(),
            meta: vec![
                snapshot.folded.then(|| "1".to_owned()),
                snapshot.private_folded.then(|| "1".to_owned()),
            ],
            windows: snapshot.windows.clone(),
        };
        let keep = self.config.data.session_recovery_keep as usize;
        match axion_store::write_recovery_dump(&self.profile_dir, unix_now(), &state, keep) {
            Ok(path) => {
                tracing::warn!(file = %path.display(), "the open tabs could not be saved: written to a recovery file");
                self.session_dumped = Some(snapshot.clone());
            }
            Err(e) => tracing::warn!("writing the session recovery file failed: {e}"),
        }
    }

    // ---- lifecycle ----

    /// The tab was just hidden: its background time starts now.
    fn mark_hidden(&mut self, view: ViewId) {
        if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view)
            && tab.lifecycle == Lifecycle::Active
        {
            tab.lifecycle = Lifecycle::Background;
            tab.hidden_since = Some(Instant::now());
        }
    }

    /// The tab is about to be shown: reload it if it was unloaded, resume it if frozen.
    fn wake(&mut self, view: ViewId) {
        let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) else { return };
        match tab.lifecycle {
            Lifecycle::Discarded => {
                if let Err(e) = self.engine.restore(view) {
                    tracing::error!("reloading an unloaded tab failed: {e}");
                }
                tab.loading = true;
            }
            Lifecycle::Frozen => self.engine.set_frozen(view, false),
            Lifecycle::Active | Lifecycle::Background => {}
        }
        tab.lifecycle = Lifecycle::Active;
        tab.hidden_since = None;
    }

    /// Chromium replaced its GPU process after a crash: every page of this window is painted
    /// again, so no tab keeps a blank or stale frame. The windows and tabs stay as they are.
    fn repaint_after_gpu_restart(&mut self) {
        let restarts = self.gpu_watch.restarts();
        if restarts == self.gpu_restarts_seen {
            return;
        }
        self.gpu_restarts_seen = restarts;
        tracing::warn!(restarts, "the GPU process was replaced: painting every page again");
        let views: Vec<ViewId> = self.tabs.all().iter().chain(self.parked.all()).map(|t| t.view).collect();
        for view in views {
            self.engine.repaint(view);
        }
        self.kit.invalidate();
    }

    /// Freezes and unloads background tabs as the settings say. Runs every few seconds: every
    /// window publishes its tabs to the process, the driver plans once over all windows'
    /// tabs against the process's memory use (one budget, see `process_windows.rs`), and each
    /// window carries out what was planned for its tabs.
    fn apply_lifecycle(&mut self) {
        self.apply_planned_lifecycle();
        self.repaint_after_gpu_restart();
        self.offer_crash_report();
        let interval = Duration::from_secs_f32(self.config.tabs.check_interval_seconds.max(0.5));
        let now = Instant::now();
        if now.duration_since(self.lifecycle_checked) < interval {
            return;
        }
        self.lifecycle_checked = now;
        let pip_view = self.pip_view();
        let doc_pip_opener = self.doc_pip.as_ref().map(|d| d.opener);
        // The tab in front is never planned, whatever its bookkeeping says.
        let shown = self.active_view();
        // Tabs of tab sets that are not shown too (they still hold memory).
        let infos: Vec<TabInfo<ViewId>> = self
            .tabs
            .every()
            .chain(self.parked.every())
            .map(|t| TabInfo {
                key: t.view,
                lifecycle: if Some(t.view) == shown { Lifecycle::Active } else { t.lifecycle },
                hidden_since: t.hidden_since.filter(|_| Some(t.view) != shown),
                // A tab whose player floats in a page-made window keeps playing there.
                playing_media: t.playing_media || Some(t.view) == pip_view || Some(t.view) == doc_pip_opener,
                // A background tab still waiting for its overview snapshot counts as loading.
                loading: t.loading || t.needs_snapshot,
                // Memory Saver exceptions stay as they are, like tabs with developer tools open.
                devtools_open: self.engine.devtools_open(t.view)
                    || self.config.preferences.performance.memory_saver_exempt(&t.url),
                capturing: t.capture.any(),
            })
            .collect();
        self.close_unused_tabs();
        self.process.windows.publish_tabs(self.window_id(), infos);
        if !self.drives_process() {
            return;
        }
        let used = self.memory.used();
        let windows = &self.process.windows;
        let planned = windows.plan_lifecycle(&lifecycle::policy(&self.config), now, used);
        if planned > 0 {
            tracing::debug!(planned, memory_mb = used.map(|b| b / (1024 * 1024)), "tab lifecycle planned");
        }
        self.apply_planned_lifecycle();
    }

    /// Carries out what the process's planner planned for this window's tabs, for each tab
    /// still as it was planned (the plan may be a check old: a tab shown, playing or closed
    /// since stays as it is).
    fn apply_planned_lifecycle(&mut self) {
        let planned = self.process.windows.take_planned(self.window_id());
        if planned.is_empty() {
            return;
        }
        let keep_media = self.config.tabs.keep_media_awake;
        let used = self.memory.used();
        let shown = self.active_view();
        for planned in planned {
            let transition = planned.transition;
            let view = match transition {
                Transition::Freeze(view) | Transition::Discard(view) => view,
            };
            let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { continue };
            // Hidden since the moment the plan saw: a tab shown (and maybe hidden again) since
            // the window last published keeps running, its background time starts anew.
            let still = tab.hidden_since.is_some()
                && tab.hidden_since == planned.hidden_since
                && Some(view) != shown
                && !matches!(tab.lifecycle, Lifecycle::Active | Lifecycle::Discarded)
                && !(keep_media && tab.playing_media)
                && (matches!(transition, Transition::Discard(_)) || tab.lifecycle == Lifecycle::Background);
            if !still {
                tracing::debug!(?view, ?transition, "a planned tab lifecycle change no longer fits the tab");
                continue;
            }
            let state = match transition {
                Transition::Freeze(view) => {
                    self.engine.set_frozen(view, true);
                    Lifecycle::Frozen
                }
                Transition::Discard(view) => {
                    self.engine.discard(view);
                    Lifecycle::Discarded
                }
            };
            tracing::info!(
                ?view,
                ?state,
                window = self.window_id().0,
                memory_mb = used.map(|b| b / (1024 * 1024)),
                reason = %planned.reason,
                "tab lifecycle"
            );
            if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                tab.lifecycle = state;
                tab.playing_media = false;
            }
        }
    }

    /// Closes background tabs not looked at for longer than `tabs.close_after_days` (Safari's
    /// "Close Tabs"), except ones playing media.
    fn close_unused_tabs(&mut self) {
        let days = self.config.tabs.close_after_days;
        if days == 0 || self.private_mode {
            return;
        }
        let cutoff = unix_now() - i64::from(days) * DAY_SECONDS;
        let active = self.tabs.active_index();
        let stale: Vec<usize> = self
            .tabs
            .all()
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                *i != active && t.last_viewed < cutoff && !t.playing_media && !t.pinned && !t.capture.any()
            })
            .map(|(i, _)| i)
            .collect();
        for i in stale.into_iter().rev() {
            tracing::info!(url = %self.tabs.all()[i].url, "closing a tab not looked at for {days} days");
            self.close_tab(i);
        }
    }

    /// Switches between the normal and the private tab group.
    fn toggle_private_mode(&mut self) {
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, false);
            self.engine.set_hidden(view, true);
            self.mark_hidden(view);
        }
        std::mem::swap(&mut self.tabs, &mut self.parked);
        self.private_mode = !self.private_mode;
        // Exceptions made in private tabs end with them.
        if !self.private_mode && self.parked.is_empty() {
            self.safe.clear_private_exceptions();
        }
        self.close_popover(PopoverKind::PageMenu);
        self.close_popover(PopoverKind::Shields);
        self.end_address_editing();
        if self.tabs.is_empty() && self.overview.is_open() && !self.private_mode {
            // Normal tabs all closed in the overview: it makes one when it is left.
        } else if self.tabs.is_empty() {
            let home = self.config.general.effective_homepage().to_owned();
            if let Err(e) = self.open_tab(&home, true) {
                tracing::error!("opening a tab failed: {e:#}");
            }
        } else {
            self.on_active_changed(None);
        }
        self.apply_theme();
        self.tabs_changed = true;
        self.update_lock();
    }

    /// Shows or hides the lock screen and hides private tab titles while locked.
    fn update_lock(&mut self) {
        let has_lock = self.lock_enabled();
        let hidden = self.private_locked();
        self.chrome.set_private(&mut self.ui, self.private_mode, has_lock, hidden);
        let locked = self.is_locked();
        let page = locked.then(|| self.page_rect());
        if page == self.lock_shown {
            return;
        }
        let was_locked = self.lock_shown.is_some();
        self.lock_shown = page;
        self.chrome.set_locked(&mut self.ui, &self.config, locked);
        if locked {
            if let Some(view) = self.active_view() {
                self.engine.set_focus(view, false);
            }
            self.end_address_editing();
            if !was_locked {
                // Popovers about the page (Shields, the page menu, a fill offer) go with it.
                self.close_popups();
            }
        }
        self.lock_screen.show(page);
        self.kit.invalidate();
        self.order_lock_planes();
        self.tabs_changed = true;
        if locked && !was_locked && self.config.privacy.prompt_unlock_on_open && !self.overview.is_open() {
            // The password card comes up by itself, focused: no extra click to start typing.
            self.show_unlock_alert();
        }
    }

    /// The lock screen's cover lies above the toolbar and its popovers (nothing of a locked
    /// page shows through them). While it is up, the sidebar comes above it, so a floating
    /// sidebar still switches to the normal tabs; otherwise the sidebar stays below the bar.
    fn order_lock_planes(&mut self) {
        let root = self.ui.root();
        let sidebar = self.chrome.sidebar_node();
        let mut planes = self.ui.children(root);
        let original = self.sidebar_before;
        planes.retain(|&n| n != sidebar);
        let at = original.and_then(|next| planes.iter().position(|&n| n == next));
        planes.insert(at.unwrap_or(0).min(planes.len()), sidebar);
        self.ui.set_children(root, &planes);
        self.chrome.restack_sidebar_menus(&mut self.ui);
    }

    /// The lock screen's password: unlocks the account (private tabs and Passwords).
    fn try_unlock(&mut self) {
        let password = zeroize::Zeroizing::new(self.lock_screen.password().to_owned());
        let got = self.passwords.borrow_mut().unlock_with(&self.config, &password);
        match got {
            Ok(()) => {
                self.lock.unlock();
                self.account_unlocked = true;
                // The alert may be up on its own (a tab dropped into the private ones).
                self.lock_screen.close_alert();
                self.tabs_changed = true;
                self.update_lock();
                if let Some((view, index)) = self.pending_move.take()
                    && let Some(from) = self.group(false).index_of(view)
                {
                    self.move_to_other_group(false, from, index);
                }
                if let Some(view) = self.active_view() {
                    self.engine.set_focus(view, true);
                }
            }
            Err(axion_vault::VaultError::WrongPassword) => self.lock_screen.wrong_password(),
            Err(e) => {
                tracing::error!("unlocking the account failed: {e}");
                self.lock_screen.show_error(&crate::passwords::describe(&e));
            }
        }
    }

    fn show_panel(&mut self, panel: Panel) {
        // A freshly opened list starts unfiltered.
        self.ui.set_field_text(self.chrome.panel_search_field(), "");
        self.chrome.reset_panel_groups();
        self.show_panel_with(panel, false);
    }

    /// Re-filters the open sidebar list when its search field changed. Call every frame.
    fn poll_panel_search(&mut self) {
        let Some((panel, _)) = self.panel else { return };
        let text = self.ui.field_text(self.chrome.panel_search_field()).unwrap_or_default();
        if text.trim() != self.panel_query {
            self.show_panel_with(panel, false);
        }
    }

    /// Shows a sidebar panel; `keep_scroll` after a change in it (an entry deleted).
    fn show_panel_with(&mut self, panel: Panel, keep_scroll: bool) {
        let Some(store) = self.store.as_ref() else { return };
        let query =
            self.ui.field_text(self.chrome.panel_search_field()).unwrap_or_default().trim().to_owned();
        let bookmarks = if query.is_empty() {
            store.bookmarks()
        } else {
            store.search_bookmarks(&query, PANEL_SEARCH_LIMIT)
        };
        let items: Vec<PanelItem> = match panel {
            Panel::Bookmarks => bookmarks
                .unwrap_or_default()
                .into_iter()
                .map(|b| PanelItem {
                    // Imported bookmarks keep their old folder ("Dev / Rust · docs.rs").
                    detail: if b.folder_path.is_empty() {
                        display_host(&b.url)
                    } else {
                        format!("{} · {}", b.folder_path, display_host(&b.url))
                    },
                    title: b.title,
                    url: b.url,
                    section: None,
                    deletable: false,
                    ..PanelItem::default()
                })
                .collect(),
            Panel::History => {
                let now = unix_now();
                let mut entries = if query.is_empty() {
                    store.recent_history(self.config.sidebar.history_rows as usize)
                } else {
                    store.search_history(&query, self.config.sidebar.history_rows as usize, now)
                }
                .unwrap_or_default();
                // The list is grouped by day, newest first (search ranks by relevance).
                entries.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
                crate::history::panel_items(entries, now)
            }
            Panel::ReadingList => self.reading_panel_items(&query),
        };
        let title = match panel {
            Panel::Bookmarks => tr("Bookmarks"),
            Panel::History => tr("History"),
            Panel::ReadingList => tr("Reading List"),
        };
        self.panel_urls = items.iter().map(|i| i.url.clone()).collect();
        let clear = match panel {
            Panel::History => (!items.is_empty() && query.is_empty()).then_some(tr(CLEAR_HISTORY)),
            Panel::ReadingList => {
                (query.is_empty() && self.reading_has_read()).then_some(tr(reading_list::CLEAR_READ))
            }
            Panel::Bookmarks => None,
        };
        self.panel = Some((panel, false));
        self.panel_query = query.clone();
        self.chrome.set_panel_searchable(&mut self.ui, true);
        self.chrome.set_panel_empty_text(if query.is_empty() {
            tr("Nothing here yet").into()
        } else {
            tr_fmt!("No results for “{query}”", query = query)
        });
        // History days fold away, except while a search lists its matches.
        let foldable = (panel == Panel::History && query.is_empty())
            .then_some(self.config.sidebar.history_collapse_older);
        self.chrome.set_panel_groups(foldable);
        self.chrome.show_panel(&mut self.ui, title, &items, &self.favicons, clear, keep_scroll);
    }

    /// The clear button of the History panel (and the Reading List's Clear Read Items): the
    /// first click asks, the second clears.
    fn clear_panel(&mut self) {
        let Some((panel @ (Panel::History | Panel::ReadingList), confirming)) = self.panel else { return };
        if !confirming {
            self.panel = Some((panel, true));
            self.chrome.set_panel_clear_label(&mut self.ui, tr(CLEAR_HISTORY_CONFIRM));
            return;
        }
        if panel == Panel::ReadingList {
            self.clear_read_reading_items();
            return self.show_panel_with(Panel::ReadingList, true);
        }
        if let Some(store) = self.store.as_ref()
            && let Err(e) = store.clear_history_since(0)
        {
            tracing::error!("clearing history failed: {e}");
        }
        self.show_panel(Panel::History);
    }

    /// A row's ×: deletes the history entry, removes the reading list page.
    fn delete_panel_item(&mut self, index: usize) {
        let Some((panel, _)) = self.panel else { return };
        let Some(url) = self.panel_urls.get(index).cloned() else { return };
        match panel {
            Panel::ReadingList => self.remove_from_reading_list(&url),
            Panel::History => {
                if let Some(store) = self.store.as_ref()
                    && let Err(e) = store.delete_history_url(&url)
                {
                    tracing::error!("deleting a history entry failed: {e}");
                }
            }
            Panel::Bookmarks => {}
        }
        self.show_panel_with(panel, true);
    }

    /// A row of the open panel was chosen: its page opens (a reading list page is read then).
    fn open_panel_url(&mut self, url: String) {
        if let Some((Panel::ReadingList, _)) = self.panel {
            self.open_reading_item(&url);
        } else {
            self.navigate_to(url);
        }
    }

    // ---- command palette ----

    fn open_palette(&mut self) {
        self.close_popovers();
        self.context_menus.close_for(crate::menu::MenuOwner::Account);
        self.end_address_editing();
        self.palette.open(&self.config, &self.keymap);
        self.kit_focus_after_build = Some(format!("{}/content/search", screens::palette::KEY));
        self.kit.invalidate();
    }

    fn close_palette(&mut self) {
        if !self.palette.is_open() {
            return;
        }
        self.palette.close();
        self.kit.invalidate();
        if self.ui.focused().is_none()
            && let Some(view) = self.active_view()
        {
            self.engine.set_focus(view, true);
        }
    }

    /// Runs the palette's command at `position` of its list (the selected one for `None`).
    fn run_palette_command(&mut self, position: Option<usize>) {
        let Some(action) = self.palette.command_at(position).map(|c| c.action) else { return };
        self.close_palette();
        self.run(action);
    }

    // ---- find on page ----

    /// Opens the find bar out of the address field with the field focused, or focuses it
    /// again (selecting the text) if it is open.
    fn open_find(&mut self) {
        let Some(view) = self.active_view().filter(|_| !self.is_locked()) else { return };
        if self.overview.is_open() {
            return;
        }
        self.close_popovers();
        self.find.open(&self.config, view);
        self.find.update(&mut self.engine);
        self.engine.set_focus(view, false);
        self.kit_focus_after_build = Some(screens::find::FIELD.to_owned());
        self.kit.invalidate();
    }

    fn close_find(&mut self) {
        if !self.find.is_open() {
            return;
        }
        self.find.close(&mut self.engine);
        self.kit.invalidate();
        // Typing goes back to the page.
        if self.ui.focused().is_none()
            && let Some(view) = self.active_view()
        {
            self.engine.set_focus(view, true);
        }
    }

    fn find_action(&mut self, action: FindAction) {
        match action {
            FindAction::Previous | FindAction::Next => {
                self.find.step(&mut self.engine, action == FindAction::Next);
            }
            FindAction::ToggleMatchCase => {
                self.find.toggle_match_case(&mut self.config);
                self.find.update(&mut self.engine);
                self.config_dirty_since.get_or_insert_with(Instant::now);
            }
            FindAction::Close => return self.close_find(),
        }
        // The buttons take the focus away from the field; typing goes on there.
        self.kit_focus_after_build = Some(screens::find::FIELD.to_owned());
    }

    // ---- files dragged in ----

    /// A file drag came over the window.
    fn hover_file(&mut self, path: PathBuf) {
        self.file_drop.hovered(path);
    }

    /// A file was dropped.
    fn drop_file(&mut self, path: PathBuf) {
        self.file_drop.dropped(path);
    }

    /// Moves a file drag from the desktop along with the pointer (every frame while one is
    /// over the window) and finishes its drop.
    fn update_file_drop(&mut self) {
        if !self.file_drop.is_active() {
            return;
        }
        if self.pointer_probe.is_none() && self.file_drag_at.is_none() {
            self.pointer_probe = PointerProbe::connect(&self.window);
        }
        let pointer = self
            .file_drag_at
            .or_else(|| self.pointer_probe.as_ref().and_then(|p| p.position(&self.window)))
            .or(self.pointer);
        let page = self.page_rect();
        let target = pointer
            .filter(|&p| page.contains(p) && !self.ui.covers(p) && !self.is_locked())
            .and_then(|p| Some((self.active_view()?, p - page.origin)));
        let modifiers = input::engine_modifiers(self.modifiers);
        let outcome = self.file_drop.update(&mut self.engine, target, modifiers);
        if !self.file_drop.is_active() {
            self.file_drag_at = None;
        }
        if let Some(DropOutcome::OpenTabs(files)) = outcome
            && !self.is_locked()
        {
            // Dropped on the bar or the sidebar: each file opens in a tab of its own.
            for (i, path) in files.iter().enumerate() {
                let url = format!("file://{}", path.display());
                if let Err(e) = self.open_tab(&url, i == 0) {
                    tracing::error!("opening a dropped file failed: {e:#}");
                }
            }
        }
    }

    fn menu_action(&mut self, action: MenuAction) {
        match action {
            MenuAction::SwitchAccount(i) => {
                let got = self.accounts.borrow().all().get(i).map(|a| a.id.clone());
                if let Some(id) = got {
                    self.switch_account(&id);
                }
                return;
            }
            MenuAction::AddAccount => return self.open_add_account(),
            MenuAction::AccountSettings => return self.open_account_settings(),
            MenuAction::LockAccount => return self.lock_account(),
            MenuAction::Tab(command) => return self.tab_command(command),
            MenuAction::Group(command) => return self.tab_group_command(command),
            MenuAction::Playlist(command) => return self.playlist_command(command),
            MenuAction::Page(command) => return self.page_command(command),
            MenuAction::Context(verb) => return self.context_command(verb),
            MenuAction::StartEngine(i) => return self.start_command(crate::home::HomeCommand::Engine(i)),
            _ => {}
        }
        let Some(tab) = self.tabs.active() else { return };
        let (url, title) = (tab.url.clone(), tab.label());
        match action {
            MenuAction::AddBookmark => {
                if let Some(store) = self.store.as_ref()
                    && let Err(e) = store.add_bookmark(&url, &title, unix_now())
                {
                    tracing::error!("adding a bookmark failed: {e}");
                }
                self.bookmarks_changed = true;
            }
            MenuAction::AddToReadingList => self.add_to_reading_list(&url, &title),
            MenuAction::RemoveBookmark => {
                if let Some(store) = self.store.as_ref()
                    && let Ok(Some(id)) = store.bookmark_for(&url)
                    && let Err(e) = store.remove_bookmark(id)
                {
                    tracing::error!("removing a bookmark failed: {e}");
                }
                self.bookmarks_changed = true;
            }
            MenuAction::CopyLink => self.copy_link(),
            MenuAction::ZoomIn | MenuAction::ZoomOut | MenuAction::ZoomReset => {
                self.run(match action {
                    MenuAction::ZoomIn => Action::ZoomIn,
                    MenuAction::ZoomOut => Action::ZoomOut,
                    _ => Action::ZoomReset,
                });
            }
            MenuAction::HardReload => self.run(Action::HardReload),
            MenuAction::DevTools => {
                self.close_popover(PopoverKind::PageMenu);
                self.run(Action::DevTools);
            }
            MenuAction::ResponsiveMode => {
                self.close_popover(PopoverKind::PageMenu);
                self.run(Action::ToggleResponsiveMode);
            }
            MenuAction::FindOnPage => {
                self.close_popover(PopoverKind::PageMenu);
                self.run(Action::Find);
            }
            MenuAction::Reader => {
                self.close_popover(PopoverKind::PageMenu);
                self.reader_menu_toggle();
            }
            MenuAction::ReaderOptions => {
                self.close_popups();
                self.open_popover(PopoverKind::Reader);
            }
            MenuAction::NewWindow => {
                self.close_popover(PopoverKind::PageMenu);
                self.run(Action::NewWindow);
            }
            MenuAction::Print => {
                self.close_popover(PopoverKind::PageMenu);
                self.run(Action::Print);
            }
            MenuAction::Screenshot => {
                self.close_popover(PopoverKind::PageMenu);
                self.run(Action::Screenshot);
            }
            MenuAction::Settings => {
                self.run(Action::OpenSettings);
            }
            MenuAction::CheckForUpdates => {
                self.close_popover(PopoverKind::PageMenu);
                self.open_about(true);
            }
            MenuAction::SwitchAccount(_)
            | MenuAction::AddAccount
            | MenuAction::AccountSettings
            | MenuAction::LockAccount
            | MenuAction::Tab(_)
            | MenuAction::Group(_)
            | MenuAction::Playlist(_)
            | MenuAction::Page(_)
            | MenuAction::Context(_)
            | MenuAction::StartEngine(_) => {}
        }
    }

    // ---- shields ----

    /// Capture aid: closes every menu, popover and sheet at once (with `--lead` or
    /// `AXION_CAPTURE_FRAMES` it shows them on their way out).
    fn close_popups(&mut self) {
        self.close_popover(PopoverKind::PageMenu);
        self.context_menus.close();
        self.context_menus.close_for(crate::menu::MenuOwner::Account);
        self.close_popover(PopoverKind::Shields);
        self.close_popovers();
        self.close_downloads_popover();
        self.close_popover(PopoverKind::Extensions);
        self.permissions.capture.close();
        self.end_address_editing();
        self.passwords.borrow_mut().hide_prompt(None, false);
        if self.history_sheet.is_open() {
            self.close_list_sheet(crate::list_sheet::SheetKind::History);
        }
        self.downloads_ui.sheet = false;
    }

    // ---- moving tabs ----

    /// The normal (`false`) or private tab group.
    fn group(&self, private: bool) -> &Tabs {
        if private == self.private_mode { &self.tabs } else { &self.parked }
    }

    fn group_mut(&mut self, private: bool) -> &mut Tabs {
        if private == self.private_mode { &mut self.tabs } else { &mut self.parked }
    }

    /// A dragged tab was let go.
    fn tab_dropped(&mut self, view: ViewId, private: bool, target: Option<Target>) {
        // Rows are rebuilt from the tabs either way (the drag only moved them for show).
        self.tabs_changed = true;
        let Some(target) = target else { return };
        let Some(from) = self.group(private).index_of(view) else { return };
        match crate::private::drop_into(private, target.private, self.private_locked()) {
            TabDrop::Reorder => {
                let tabs = self.group_mut(private);
                let moved = if private || tabs.all()[from].pinned {
                    tabs.move_tab(from, target.index)
                } else {
                    tabs.place(from, target.index, target.tab_group).is_some()
                };
                if moved {
                    tracing::info!(from, to = target.index, private, "tab moved");
                }
            }
            TabDrop::Reopen => {
                self.move_to_other_group(private, from, target.index);
            }
            TabDrop::NeedsUnlock => {
                // Into locked private tabs: once the password is entered.
                self.pending_move = Some((view, target.index));
                self.show_unlock_alert();
            }
        }
    }

    /// Moves tab `from` of one group to `index` of the other: the same address opens there
    /// (the private tabs' own cookies and logins, or the normal ones) and the original closes.
    /// A tab moved into private tabs leaves nothing behind (no closed-tab entry, and private
    /// tabs keep no history). The moved tab is shown. Returns its new view.
    fn move_to_other_group(&mut self, from_private: bool, from: usize, index: usize) -> Option<ViewId> {
        let to_private = !from_private;
        let tab = self.group_mut(from_private).take(from)?;
        if self.pip_view() == Some(tab.view) {
            self.end_pip(tab.view, None, false);
        }
        if self.now_playing == Some(tab.view) {
            self.now_playing = None;
        }
        self.engine.close_view(tab.view);
        let view = match self.engine.create_view(&tab.url, self.view_size(), to_private) {
            Ok(view) => view,
            Err(e) => {
                tracing::error!("reopening the tab in the other group failed: {e:#}");
                self.tabs_changed = true;
                return None;
            }
        };
        let mut moved = Tab::new(view, &tab.url);
        moved.title.clone_from(&tab.title);
        moved.private = to_private;
        let previous = self.active_view();
        let index = self.group_mut(to_private).insert_at(index, moved, true);
        tracing::info!(to_private, index, "tab moved to the other group");
        if to_private == self.private_mode {
            self.on_active_changed(previous);
        } else {
            self.toggle_private_mode();
        }
        self.tabs_changed = true;
        Some(view)
    }

    /// The drag's per-frame step before layout (the slot follows the pointer).
    fn update_tab_drag(&mut self) {
        self.connect_drag_out();
        self.tab_drag.update(&mut self.ui, &mut self.chrome);
        // Tabs held at their widths after a close are free once the pointer leaves the bar (the
        // tab bar says so), and at once when a drag starts or one tab is left.
        if self.tab_hold.is_some()
            && crate::tabclose::release_hold_now(
                self.config.tabs.keep_width_while_closing,
                self.tab_drag.is_dragging() || self.bar_drag.is_some() || self.sidebar_drag.is_some(),
                self.tabs.len(),
            )
        {
            self.tab_hold = None;
            tracing::debug!("tab widths released");
        }
    }

    fn toggle_shields_popover(&mut self) {
        if self.tabs.active().is_some() {
            self.toggle_popover(PopoverKind::Shields);
        }
    }

    /// Sets the active page's site level and reloads it, so the change shows at once.
    fn set_shields_level(&mut self, level: Level) {
        let Some(tab) = self.tabs.active() else { return };
        let (url, view) = (tab.url.clone(), tab.view);
        self.shields.set_level(self.store.as_ref(), &url, level, &self.config);
        self.engine.reload(view, false);
        self.tabs_changed = true;
        self.kit.invalidate();
    }

    /// Counts a blocked request once per page (pages often retry the same URL).
    fn count_blocked(&mut self, view: ViewId, url: String) {
        let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) else { return };
        if !tab.blocked_urls.insert(url.clone()) {
            return;
        }
        tab.blocked += 1;
        crate::shields::note_blocked_host(
            &mut tab.blocked_hosts,
            &url,
            self.config.shields.page_list_max as usize,
        );
        self.shields.count_blocked(self.store.as_ref());
        if Some(view) == self.active_view() && self.popover_open(PopoverKind::Shields) {
            self.kit.invalidate();
        }
    }

    fn apply_shields_config(&mut self) {
        self.shields.apply_config(&self.config);
        self.safe.set_settings(crate::safe_browsing::settings(&self.config));
        // Pages loaded from now on get the media bridge with the current setting.
        self.engine.set_page_script(Some(page_script(&self.config, &self.extensions.borrow().ids())));
    }

    /// Fetches the icons of the search engines the start page offers that aren't cached yet,
    /// so its engine menu shows them without the user having visited each engine.
    fn fetch_engine_icons(&mut self) {
        if self.engine_icons.is_some() {
            return;
        }
        let Some(dir) = self.favicons.dir().map(std::path::Path::to_path_buf) else { return };
        let hosts: Vec<String> = crate::settings::SEARCH_ENGINES
            .iter()
            .filter_map(|(_, url)| url.strip_prefix("https://")?.split('/').next())
            .filter(|host| {
                ![false, true].iter().any(|&dark| crate::favicons::cache_file(&dir, host, dark).exists())
            })
            .map(str::to_owned)
            .collect();
        if !hosts.is_empty() {
            self.engine_icons = Some(crate::engine_icons::fetch(hosts));
        }
    }

    /// Search engine icons that arrived: cached like any site's, shown on the start page.
    fn take_engine_icons(&mut self) {
        let Some(rx) = &self.engine_icons else { return };
        let icons: Vec<_> = rx.try_iter().collect();
        for icon in &icons {
            self.favicons.insert(&icon.site, &icon.url, icon.width, icon.height, &icon.rgba, true);
        }
        if !icons.is_empty() {
            self.home.icons_changed();
        }
    }

    /// Takes in the site icons fetched for the Passwords panel (it asks for the ones that
    /// aren't cached, a few at a time, in the background).
    fn sync_password_icons(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let mut finished = false;
        if let Some(rx) = &self.password_icons {
            loop {
                match rx.try_recv() {
                    Ok(icon) => {
                        self.favicons.insert(
                            &icon.site,
                            &icon.url,
                            icon.width,
                            icon.height,
                            &icon.rgba,
                            true,
                        );
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                }
            }
        }
        if finished {
            self.password_icons = None;
        }
    }

    fn navigate_from_address(&mut self, text: &str) {
        if self.open_chrome_url(text) {
            return;
        }
        let url = crate::settings::keyword_url(text, &self.config)
            .or_else(|| resolve_input(text, &self.config.general.search_url));
        let Some(url) = url else { return };
        self.navigate_to(url);
    }

    fn navigate_to(&mut self, url: String) {
        self.close_playlist();
        self.end_address_editing();
        if let Some(tab) = self.tabs.active_mut() {
            tab.url.clone_from(&url);
            let view = tab.view;
            self.engine.navigate(view, &url);
            self.engine.set_focus(view, true);
        }
        self.end_address_editing();
        self.tabs_changed = true;
    }

    fn handle_ui_events(&mut self, events: Vec<UiEvent>) {
        let _op = crate::stall::op("chrome events");
        for event in events {
            match event {
                UiEvent::Clicked { action, .. } if self.select_list.owns(action) => {
                    self.web_select_choose(action)
                }
                UiEvent::Cancelled { node } if node == self.chrome.panel_search_field() => {
                    // Escape clears the list's search.
                    self.ui.set_field_text(node, "");
                }
                UiEvent::Submitted { node, .. } if node == self.chrome.panel_search_field() => {
                    // Enter opens the first match.
                    if self.panel.is_some()
                        && let Some(url) = self.panel_urls.first().cloned()
                    {
                        self.open_panel_url(url);
                    }
                }
                UiEvent::Clicked { action, .. } if self.shot_click(action) => {}
                UiEvent::Clicked { action, .. } => match ChromeAction::from_id(action) {
                    // Locked private browsing: nothing about the page, nothing new in it.
                    Some(action) if self.is_locked() && !chrome_allowed_while_locked(action) => {}
                    // The tabs outside every group come up (from private browsing too).
                    Some(ChromeAction::ToggleTabsSection) => self.show_tab_set(None),
                    // The old sidebar's folding sections (the kit's sidebar has none).
                    Some(
                        ChromeAction::CollapseTabs
                        | ChromeAction::CollapsePrivate
                        | ChromeAction::ToggleSavedSection,
                    ) => {}
                    Some(ChromeAction::ToggleGroup(i)) => self.chrome.toggle_group(i),
                    Some(ChromeAction::Bookmarks) => self.show_panel(Panel::Bookmarks),
                    Some(ChromeAction::History) => {
                        self.show_list(crate::list_sheet::SheetKind::History);
                    }
                    Some(ChromeAction::Passwords) => {
                        self.open_passwords();
                    }
                    Some(ChromeAction::Account) => self.toggle_account_menu(),
                    Some(ChromeAction::ReadingList) => self.show_panel(Panel::ReadingList),
                    Some(ChromeAction::ClosePanel) => {
                        self.panel_urls.clear();
                        self.panel = None;
                        self.panel_query.clear();
                        self.chrome.set_panel_searchable(&mut self.ui, false);
                        self.chrome.close_panel(&mut self.ui);
                    }
                    Some(ChromeAction::ClearPanel) => self.clear_panel(),
                    Some(ChromeAction::DeletePanelItem(i)) => self.delete_panel_item(i),
                    Some(ChromeAction::Downloads) => self.show_all_downloads(),
                    Some(ChromeAction::Playlist) => {
                        if self.playlist_open() {
                            self.close_playlist();
                        } else {
                            self.open_playlist();
                        }
                    }
                    // A reading list row's button marks it read or unread.
                    Some(ChromeAction::PanelButton(i, 0))
                        if matches!(self.panel, Some((Panel::ReadingList, _))) =>
                    {
                        if let Some(url) = self.panel_urls.get(i).cloned() {
                            self.toggle_reading_read(&url);
                        }
                    }
                    Some(ChromeAction::PanelButton(..)) => {}
                    Some(ChromeAction::OpenPanelItem(i)) => {
                        if let Some(url) = self.panel_urls.get(i).cloned() {
                            self.open_panel_url(url);
                        }
                    }
                    // "Private" switches to the private tabs (locked, it asks for the password).
                    Some(ChromeAction::Private) if !self.private_mode => self.toggle_private_mode(),
                    Some(ChromeAction::Private) if self.is_locked() => self.show_unlock_alert(),
                    Some(ChromeAction::Private) => {}
                    Some(ChromeAction::MuteTabAt(i)) => self.toggle_tab_mute_at(false, i),
                    Some(ChromeAction::MuteOtherTabAt(i)) => self.toggle_tab_mute_at(true, i),
                    Some(ChromeAction::ToggleTabGroup(id)) => self.toggle_tab_group(id),
                    Some(ChromeAction::NowPlaying) => {
                        tracing::info!("Now Playing card: shows its tab");
                        if let Some(view) = self.now_playing {
                            self.show_view(view);
                        }
                    }
                    Some(ChromeAction::NowPlayingToggle) => {
                        tracing::info!("Now Playing card: play/pause clicked");
                        self.now_playing_command(axion_media::Action::Toggle)
                    }
                    Some(ChromeAction::NowPlayingPrevious) => {
                        tracing::info!("Now Playing card: previous clicked");
                        self.now_playing_previous()
                    }
                    Some(ChromeAction::NowPlayingNext) => {
                        tracing::info!("Now Playing card: next clicked");
                        self.now_playing_command(axion_media::Action::NextTrack)
                    }
                    Some(ChromeAction::SelectTab(i)) => self.select_tab(i),
                    Some(ChromeAction::SelectOtherTab(i)) => {
                        self.toggle_private_mode();
                        self.select_tab(i);
                    }
                    Some(ChromeAction::CloseTab(i)) => {
                        self.close_tab(i);
                    }
                    None => {}
                },
                UiEvent::Cancelled { .. } => {
                    if let Some(view) = self.active_view() {
                        self.engine.set_focus(view, true);
                    }
                }
                UiEvent::FocusChanged { node: None } => {
                    self.tabs_changed = true;
                }
                UiEvent::Copy(text) => {
                    if let Some(clipboard) = &mut self.clipboard {
                        let _ = clipboard.set_text(text);
                    }
                }
                UiEvent::PasteRequested { node } => {
                    // The text arrives a moment later (see `take_field_pastes`).
                    let max = u64::from(self.config.clipboard.max_paste_mb) * 1024 * 1024;
                    self.field_paste.read(node, true, max);
                }
                _ => {}
            }
        }
    }

    // ---- engine ----

    /// Runs the engine and applies what happened. Call often (every loop iteration).
    pub fn pump(&mut self) {
        let _op = crate::stall::op("pump");
        // No borrow of shared process state outlives the code that took it.
        debug_assert!(self.process.is_free(), "process state still borrowed at the start of a pump");
        let started = Instant::now();
        self.take_activation();
        self.open_forwarded_launches();
        self.check_raise();
        if crate::nwtrace::click_due()
            && let Some(view) = self.active_view()
        {
            self.open_tab_in_new_window(view, self.private_mode);
        }
        self.poll_default_browser();
        self.touch_pump();
        self.pump_engine();
        self.poll_capture();
        let page_frames = self.engine.counters().page_frames;
        if page_frames != self.pumped_page_frames {
            // A page frame came: shown at once, not one refresh after a skipped frame.
            self.pumped_page_frames = page_frames;
            self.idle_redraw_at = None;
        }
        let took = started.elapsed();
        if let Some(log) = &mut self.perf_log {
            log.wakeup(took);
        }
        if self.perf_log.as_ref().is_some_and(PerfLog::due) {
            let snapshot = self.perf_snapshot();
            if let Some(log) = &mut self.perf_log {
                log.log(&snapshot);
            }
        }
        let recorders = [
            self.resize_bench.as_mut().and_then(|b| b.recorder.as_mut()),
            self.resize_log.as_mut().map(|(r, _)| r),
        ];
        for recorder in recorders.into_iter().flatten() {
            recorder.wakeup(took);
        }
    }

    /// Opens what other launches of Axion on this profile handed over: their URLs in new tabs
    /// (the first one shown, always in the normal tab group), and the window brought to the
    /// front, un-minimized (not in test runs). While the window is quitting the requests stay
    /// queued: `take_inbox` hands them to `main`, which starts Axion again for them.
    fn open_forwarded_launches(&mut self) {
        if self.wants_exit() {
            return;
        }
        // Launches the driver handed to this window (the one used last).
        let mut requests = self.process.views.take_launches(self.window_id());
        // (Process work: the driver takes the launches from the inbox.)
        if self.drives_process() {
            let drained = match self.launches.borrow().as_ref() {
                Some(inbox) => inbox.drain(),
                None => Vec::new(),
            };
            // With windows in this process a launch goes to the window used last: its links
            // open there, and it is the one raised.
            let front = self.process.views.services_window();
            for request in drained {
                match front {
                    Some(window) if window != self.window_id() => {
                        self.process.views.forward_launch(window, request)
                    }
                    _ => requests.push(request),
                }
            }
        }
        for mut request in requests {
            // (A launch without links, the icon or the menu entry, always raises the window: it
            // is the only thing it is for.)
            if !self.config.window.raise_on_external_link && !request.urls.is_empty() {
                // Links still open; the window stays where it is.
                request.focus = false;
                request.token = None;
            }
            let urls: Vec<String> =
                request.urls.iter().filter(|u| crate::external_links::is_openable(u)).cloned().collect();
            let fullscreen = self.window.fullscreen().is_some()
                || self.chrome.page_fullscreen()
                || self.playlist.fullscreen;
            let policy = crate::external_links::effective_policy(
                self.config.links.external_in_new_window,
                self.config.general.fullscreen_link_new_window,
            );
            let window = if urls.is_empty() {
                request.new_window
            } else {
                request.new_window
                    || crate::external_links::placement(policy, fullscreen)
                        == crate::external_links::Placement::NewWindow
            };
            if window {
                let shared = !request.new_window
                    && !urls.is_empty()
                    && policy == axion_config::ExternalInNewWindow::FullscreenOnly;
                if shared {
                    self.link_in_process_window(urls, &request);
                } else if request.private && request.new_window {
                    tracing::info!(urls = urls.len(), "opening a private window for another launch");
                    self.open_window_with(&urls, request.token.as_deref(), true);
                } else {
                    tracing::info!(urls = urls.len(), "opening a new window for another launch");
                    self.open_new_window(&urls, request.token.as_deref());
                }
                self.request_redraw();
                continue;
            }
            if !urls.is_empty() {
                // A link is never opened as a (locked) private tab.
                if self.private_mode {
                    self.toggle_private_mode();
                }
                let mut first = true;
                for url in &urls {
                    tracing::info!(%url, window = self.window_id().0, "opening a URL handed over by another launch");
                    if let Err(e) = self.open_tab(url, first) {
                        tracing::warn!(%url, "could not open the URL of another launch: {e:#}");
                    }
                    first = false;
                }
            }
            if request.focus && focus_allowed() {
                self.raise_for_launch(request.token.as_deref());
            }
            self.request_redraw();
        }
    }

    /// Brings this window to the front for another app's launch, with the launcher's activation
    /// token when it sent one. On KDE Plasma (Wayland) a launch without a token asks KWin
    /// directly, and one with a token does so when the focus has not come `raise_check_ms`
    /// later (KWin refuses tokens without an input serial, or older than the user's last
    /// input): see `platform::activation`.
    fn raise_for_launch(&mut self, token: Option<&str>) {
        use crate::platform::activation::{self, Raise};
        let kwin = self.config.window.raise_via_kwin && activation::kwin_available(&self.window);
        let raised = activation::raise(&self.window, token, !kwin);
        tracing::info!(?raised, window = self.window_id().0, "raised the window for another launch");
        match raised {
            Raise::Token if kwin => {
                let wait = Duration::from_millis(u64::from(self.config.window.raise_check_ms));
                self.raise_check = Some(Instant::now() + wait);
            }
            Raise::NoToken if kwin => activation::raise_via_kwin(&self.window),
            _ => {}
        }
    }

    /// A window raised with a launcher's token that still has no focus when its wait is over
    /// asks KWin (see [`Self::raise_for_launch`]).
    fn check_raise(&mut self) {
        if self.raise_check.is_none_or(|at| Instant::now() < at) {
            return;
        }
        self.raise_check = None;
        if !self.window.has_focus() {
            tracing::info!("the window got no focus with the launcher's activation token: asking KWin");
            crate::platform::activation::raise_via_kwin(&self.window);
        }
    }

    /// A link that wants a window while this one is fullscreen: the link window is a window
    /// of the process; links join it as tabs (handed to it as launches), or wait for it while
    /// it opens, or open it.
    fn link_in_process_window(&mut self, urls: Vec<String>, request: &crate::instance::Request) {
        use process_windows::LinkWindow;
        let joining = crate::instance::Request {
            urls,
            focus: request.focus,
            new_window: false,
            private: false,
            token: request.token.clone(),
        };
        match self.process.windows.link_window() {
            LinkWindow::Open(window) => {
                tracing::info!(urls = joining.urls.len(), window = window.0, "a link joins the link window");
                self.process.views.forward_launch(window, joining);
            }
            LinkWindow::Opening => {
                tracing::info!(urls = joining.urls.len(), "a link waits for the link window to open");
                self.process.windows.queue_link(joining);
            }
            LinkWindow::None => {
                tracing::info!(urls = joining.urls.len(), "opening the link window in this process");
                self.process.windows.link_window_requested();
                let crate::instance::Request { urls, token, .. } = joining;
                self.request_window(windows::WindowRequest::Open { urls, private: false, token, link: true });
            }
        }
    }

    /// The instance socket, for `main` to close once everything has shut down (see
    /// `instance::Inbox::close_and_drain`).
    pub fn take_inbox(&mut self) -> Option<crate::instance::Inbox> {
        self.launches.borrow_mut().take()
    }

    /// What the perf log reports about the window and pages (`AXION_PERF_LOG`).
    fn perf_snapshot(&self) -> crate::perf_log::Snapshot {
        let monitor = self.window.current_monitor();
        crate::perf_log::Snapshot {
            window: self.window_id().0,
            surface: (self.surface_config.width, self.surface_config.height),
            scale: self.window.scale_factor(),
            present_mode: self.present_mode.clone(),
            monitor: monitor.as_ref().and_then(|m| m.name()),
            refresh_mhz: monitor.as_ref().and_then(|m| m.refresh_rate_millihertz()),
            page_rate: self.engine.frame_rate(),
            window_fullscreen: self.window.fullscreen().is_some(),
            presentation: self.chrome.presentation(),
            page_fullscreen: self.chrome.page_fullscreen(),
            page_frame: self
                .display_view()
                .and_then(|v| self.engine.frame(v))
                .map(|f| (f.texture.width(), f.texture.height())),
            gpu_frames: self.engine.is_accelerated(),
            engine: self.engine.counters(),
            memory: self.engine.frame_memory(),
            skip_unchanged: self.config.ui.skip_unchanged_frames,
        }
    }

    /// The browser's and the engine's resize/frame counters (benchmarks).
    fn bench_counters(&self) -> ResizeCounters {
        let engine = self.engine.counters();
        ResizeCounters {
            view_resizes: engine.view_resizes,
            frame_textures: engine.frame_textures,
            check_buffers: engine.check_buffers,
            skipped_frames: self.frames_skipped,
            page_frames: engine.page_frames,
            ..self.resize_counters
        }
    }

    /// `--bench-resize` and `AXION_RESIZE_LOG`: advances the script, records the frame.
    fn bench_frame(&mut self) -> Result<()> {
        let counters = self.bench_counters();
        let times = std::mem::take(&mut self.frame_times);
        if let Some((recorder, last)) = &mut self.resize_log {
            recorder.frame(times);
            if last.elapsed() >= RESIZE_LOG_QUIET {
                recorder.log("window resize", counters);
                self.resize_log = None;
            }
        }
        let Some(bench) = &mut self.resize_bench else { return Ok(()) };
        if let Some(recorder) = &mut bench.recorder {
            recorder.frame(times);
        }
        match bench.tick(Instant::now(), counters) {
            resize_bench::Step::Finish => bail!(CaptureDone),
            resize_bench::Step::Resize(sizes) => {
                for size in sizes {
                    let _ = self.window.request_inner_size(winit::dpi::LogicalSize::new(size.x, size.y));
                }
            }
            resize_bench::Step::Nothing => {}
        }
        let scrolls = bench.phase().scrolls();
        if scrolls && self.wheel_frames == 0 {
            self.wheel_frames = u32::MAX / 2;
        } else if !scrolls && self.wheel_frames > 0 {
            self.wheel_frames = 0;
        }
        Ok(())
    }

    /// Clipboard text read for a chrome field: pasted if that field still has the focus.
    fn take_field_pastes(&mut self) {
        while let Some((node, data)) = self.field_paste.poll() {
            let go = self.paste_and_go.take_if(|n| *n == node).is_some();
            if let Some(text) = data.text.filter(|_| self.ui.focused() == Some(node)) {
                if go {
                    // Paste and Go: the old UI has no address field any more.
                    self.ui.paste(&text);
                } else {
                    self.ui.paste(&text);
                }
            }
        }
    }

    fn pump_engine(&mut self) {
        self.watch_refresh_rate();
        // The desktop switched light/dark (winit doesn't report it on most Linux desktops).
        let desktop_dark = self.desktop_theme.dark();
        if desktop_dark != self.desktop_dark {
            self.desktop_dark = desktop_dark;
            if self.config.appearance.theme == ThemeMode::Auto {
                self.apply_theme();
            }
        }
        self.take_field_pastes();
        while let Some(((view, id), data)) = self.page_reads.poll() {
            if !self.is_locked() {
                self.engine.clipboard_reply(view, &id, Some(&data));
            }
        }
        while let Some((view, data)) = self.clipboard_reader.poll() {
            // Only into the page that is still shown (and not locked away meanwhile).
            if Some(view) == self.active_view() && !self.is_locked() {
                tracing::debug!(
                    text = data.text.is_some(),
                    files = data.files.len(),
                    "pasting into the page"
                );
                self.engine.paste(view, &data);
            }
        }
        self.update_file_drop();
        let mut downloads_changed = false;
        let events = {
            let _op = crate::stall::op("chromium pump");
            self.engine.pump()
        };
        let _op = crate::stall::op("engine events");
        let started = Instant::now();
        let count = events.len() as u32;
        if count > 0 {
            // Something happened in a page: the next frame runs at once.
            self.idle_redraw_at = None;
        }
        for event in events {
            match &event {
                // Autofill messages may hold a submitted password: never log their content.
                EngineEvent::PageMessage { view, message }
                    if axion_vault::autofill::is_message(message)
                        || crate::autofill::Autofill::is_message(message) =>
                {
                    tracing::debug!(?view, "engine: autofill message");
                }
                // Page text goes by here: not into the log.
                EngineEvent::PageMessage { view, message }
                    if message.starts_with(axion_translate::page::MARKER)
                        || message.starts_with(axion_translate::local::MARKER) =>
                {
                    tracing::trace!(?view, "engine: translation message");
                }
                // Every Ctrl+wheel event of a page reports one.
                EngineEvent::PageMessage { view, message }
                    if message.starts_with(crate::gestures::CTRL_MARKER) =>
                {
                    tracing::trace!(?view, "engine: ctrl wheel verdict");
                }
                // Every sideways wheel event of a page reports one.
                EngineEvent::PageMessage { view, message }
                    if message.starts_with(crate::gestures::MARKER) =>
                {
                    tracing::trace!(?view, "engine: swipe verdict");
                }
                // Page text, and a lot of it: never logged.
                EngineEvent::PageAccessibility { view, kind, .. } => {
                    tracing::trace!(?view, ?kind, "engine: page accessibility");
                }
                // May hold passkey private keys: never logged.
                EngineEvent::DevToolsResult { view, id, ok, .. } => {
                    tracing::trace!(?view, id, ok, "engine: DevTools result");
                }
                event => tracing::debug!(?event, "engine"),
            }
            if self.ext_popup_event(&event) {
                continue;
            }
            match event {
                EngineEvent::AddressChanged { view, url } => {
                    self.passkeys.borrow_mut().navigated(view, &url);
                    // The fill offer was for the page that was there (a save offer stays).
                    self.passwords.borrow_mut().hide_prompt(Some(view), true);
                    self.passwords.borrow_mut().navigated(view, &url);
                    self.autofill_navigated(view, &url);
                    self.permissions_navigated(view, &url);
                    self.dialogs_navigated(view, &url);
                    self.start_ui.engine_urls.insert(view, url.clone());
                    self.load_error_address(view, &url);
                    if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                        // The page of a load nobody answered stands for the address that failed;
                        // Chromium's own error document keeps the failed address anyway.
                        if let Some(error) = crate::internal::error_page::parse(&url) {
                            tab.url.clone_from(&error.url);
                            tab.error = Some(error);
                        } else if !url.starts_with("chrome-error:") {
                            tab.url = url;
                        }
                        self.tabs_changed = true;
                    }
                    self.sync_tab_zoom(view);
                    self.sync_view_force_dark(view);
                    self.apply_site_mute(view);
                    self.refresh_tab_history(view);
                    self.responsive_navigated(view);
                }
                EngineEvent::TitleChanged { view, title } => {
                    if let (Some(store), Some(tab)) = (
                        self.store.as_ref(),
                        find_tab(&self.tabs, &self.parked, view).filter(|t| t.records_history()),
                    ) && let Err(e) = store.set_title(&tab.url, &title)
                    {
                        tracing::warn!("saving a title failed: {e}");
                    }
                    if let Some(tab) = find_tab(&self.tabs, &self.parked, view)
                        .filter(|t| t.records_history())
                        .map(|t| t.url.clone())
                    {
                        self.reading_title_changed(&tab, &title);
                    }
                    if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                        tab.title = title;
                        self.tabs_changed = true;
                    }
                }
                EngineEvent::LoadingStateChanged { view, loading, can_go_back, can_go_forward } => {
                    self.load_error_loading(view, loading);
                    self.dialogs_load_state(view, loading);
                    if loading {
                        self.playlist_forget_sniffed(view);
                        self.reading_navigated(view);
                    }
                    if !loading
                        && let (Some(store), Some(tab)) = (
                            self.store.as_ref(),
                            find_tab(&self.tabs, &self.parked, view).filter(|t| t.records_history()),
                        )
                        && let Err(e) = store.record_visit(&tab.url, &tab.title, unix_now())
                    {
                        tracing::warn!("saving history failed: {e}");
                    }
                    // Pages often add their icon links late: look once more when loading ends.
                    if !loading
                        // A page that could not be loaded has no icon to ask its host for.
                        && let Some(page) = find_tab(&self.tabs, &self.parked, view)
                            .filter(|t| t.error.is_none())
                            .map(|t| t.url.clone())
                        && let Some(icon) = self.favicons.page_loaded(&page)
                    {
                        tracing::debug!("fetching icon {icon}");
                        self.fetch_icon(view, &page, &icon);
                    }
                    if loading
                        && self.find.view() == Some(view)
                        && find_tab(&self.tabs, &self.parked, view).is_some_and(|t| !t.loading)
                    {
                        // Another page: Find on Page closes, as in Safari.
                        self.close_find();
                    }
                    if let Some(tab) = find_tab(&self.tabs, &self.parked, view) {
                        if loading && !tab.loading {
                            self.page_colors.page_started(view);
                        } else if !loading && tab.loading {
                            let delay = self.page_color_delay();
                            self.page_colors.page_loaded(view, delay);
                            if is_home_url(&tab.url) && !tab.private {
                                self.fetch_engine_icons();
                            }
                        }
                    }
                    if loading {
                        // Leaving a saved video's page keeps the position it reached.
                        self.playlist_flush_tab(view);
                    }
                    if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                        if loading && !tab.loading {
                            // A new page: its count starts over.
                            tab.blocked = 0;
                            tab.blocked_urls.clear();
                            tab.blocked_hosts.clear();
                            tab.media = None;
                            tab.playing_media = false;
                        }
                        tab.loading = loading;
                        tab.can_go_back = can_go_back;
                        tab.can_go_forward = can_go_forward;
                        if loading {
                            tab.progress = 0.0;
                        }
                        self.tabs_changed = true;
                    }
                    if !loading {
                        self.refresh_tab_history(view);
                    }
                }
                EngineEvent::NavigationStateChanged { view, can_go_back, can_go_forward } => {
                    if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                        tab.can_go_back = can_go_back;
                        tab.can_go_forward = can_go_forward;
                        self.tabs_changed = true;
                    }
                    self.refresh_tab_history(view);
                }
                EngineEvent::LoadProgress { view, progress } => {
                    self.load_error_progress(view, progress);
                    if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
                        tab.progress = progress;
                    }
                }
                event @ (EngineEvent::TextInputChanged { .. } | EngineEvent::ImeBoundsChanged { .. }) => {
                    self.page_ime_engine_event(&event);
                }
                EngineEvent::CursorChanged { view, cursor } => {
                    if Some(view) == self.active_view() {
                        self.page_cursor = cursor;
                    }
                }
                EngineEvent::LinkHover { view, url } => {
                    if Some(view) == self.active_view() {
                        self.link_preview.set_hover(&self.config, view, url);
                    }
                }
                EngineEvent::PageTooltip { view, text } => {
                    if Some(view) == self.active_view() {
                        let pointer = self.pointer.unwrap_or_default();
                        let ui = &self.config.ui;
                        self.tooltip.set_page(
                            &mut self.ui,
                            text.as_deref(),
                            pointer,
                            ui.page_tooltip_max_chars as usize,
                            ui.page_tooltip_offset,
                        );
                    }
                }
                EngineEvent::FullscreenRequested { view, fullscreen } => {
                    self.page_fullscreen_event(page_fullscreen::Event::Requested { view, on: fullscreen });
                }
                // The Playlist's own views open no tabs.
                EngineEvent::NewViewRequested { opener, .. } if self.playlist_owns_view(opener) => {}
                EngineEvent::NewViewRequested { opener, url, kind, user_gesture, opener_frame } => {
                    let opener_url = find_tab(&self.tabs, &self.parked, opener).map(|t| t.url.clone());
                    // Axion's own pages open only from the browser or from each other.
                    if url.starts_with("axion:")
                        && !opener_url.as_deref().is_some_and(|u| u.starts_with("axion:"))
                    {
                        tracing::warn!(%url, "refused a page's new tab with an axion:// page");
                        continue;
                    }
                    // `window.open("claude://…")` / `target=_blank` to an app's address: no tab, the
                    // desktop application gets it (when the scheme is allowed).
                    if !url.starts_with("http:") && !url.starts_with("https:") && !url.starts_with("about:") {
                        let scheme_only = url.split_once(':').is_some_and(|(s, _)| !s.is_empty());
                        if scheme_only && self.config.tabs.allows_external(&url) && user_gesture {
                            self.external_protocol(&url);
                            continue;
                        }
                    }
                    // A site's own popup choice (or allowing them everywhere) decides before Shields.
                    let allowed =
                        self.popup_decision(opener_url.as_deref().unwrap_or_default()).unwrap_or_else(|| {
                            self.shields.allow_popup(
                                opener_url.as_deref().unwrap_or_default(),
                                opener_frame.as_deref(),
                                &url,
                                user_gesture,
                            )
                        });
                    if !allowed {
                        tracing::info!(%url, user_gesture, ?opener_frame, "blocked a popup");
                        self.count_blocked(opener, url);
                        continue;
                    }
                    // Ctrl/middle-click opens in the background unless the setting says otherwise.
                    let activate =
                        kind != NewViewKind::BackgroundTab || !self.config.tabs.open_links_in_background;
                    if let Err(e) = self.open_tab_from(opener, &url, activate) {
                        tracing::error!("opening {url} failed: {e:#}");
                    }
                }
                EngineEvent::FaviconUrlsChanged { view, urls } => {
                    if let Some(page) = find_tab(&self.tabs, &self.parked, view)
                        .and_then(|t| t.icon_page().map(str::to_owned))
                        && let Some(icon) = self.favicons.icon_urls(&page, &urls)
                    {
                        tracing::debug!("fetching icon {icon}");
                        self.fetch_icon(view, &page, &icon);
                    }
                }
                EngineEvent::PageMetaChanged { view, meta } => {
                    let delay = self.page_color_delay();
                    self.page_colors.theme_colors(view, &meta.theme_colors, delay);
                    let changed = if meta.own_dark {
                        self.own_dark_views.insert(view)
                    } else {
                        self.own_dark_views.remove(&view)
                    };
                    if changed {
                        self.sync_view_force_dark(view);
                    }
                    if let Some(page) = find_tab(&self.tabs, &self.parked, view)
                        .and_then(|t| t.icon_page().map(str::to_owned))
                        && let Some(icon) = self.favicons.icon_links(&page, &meta.icons)
                    {
                        tracing::debug!("fetching icon {icon}");
                        self.fetch_icon(view, &page, &icon);
                    }
                }
                EngineEvent::ProxyFailed { view, url, code } => self.network_proxy_failed(view, &url, code),
                EngineEvent::InternalMessage { view, host, message } if host == crate::network::HOST => {
                    self.network_page_message(view, &message);
                }
                EngineEvent::InternalMessage { view, host, message } => {
                    self.internal_message(view, &host, &message);
                }
                EngineEvent::ContextMenu { view, params } => self.show_page_menu(view, params),
                EngineEvent::ImageReady { view, width, height, rgba, .. } => {
                    self.image_fetched(view, width, height, rgba);
                }
                EngineEvent::ImageFailed { view, .. } => self.image_failed(view),
                EngineEvent::PdfSaved { path, ok, .. } => self.pdf_saved(&path, ok),
                EngineEvent::ScreenshotReady { view, id, png } => self.screenshot_ready(view, id, &png),
                EngineEvent::ScreenshotFailed { view, id } => self.screenshot_failed(view, id),
                EngineEvent::DevToolsResult { view, id, ok, result } => {
                    if !self.page_access_devtools_result(view, id, ok, &result) {
                        self.passkeys_devtools_result(view, id, ok, result);
                    }
                }
                EngineEvent::FaviconFailed { view, url } if self.playlist_thumbnail_failed(view, &url) => {}
                EngineEvent::FaviconReady { view, url, width, height, rgba }
                    if self.playlist_thumbnail_ready(view, &url, (width, height), &rgba) => {}
                EngineEvent::FaviconFailed { view, url } => {
                    tracing::debug!("no usable icon at {url}");
                    if let Some(page) = find_tab(&self.tabs, &self.parked, view)
                        .and_then(|t| t.icon_page().map(str::to_owned))
                        && let Some(icon) = self.favicons.failed(&page, &url)
                    {
                        tracing::debug!("fetching icon {icon}");
                        self.fetch_icon(view, &page, &icon);
                    }
                }
                EngineEvent::FaviconReady { view, url, width, height, rgba } => {
                    if let Some((page, private)) =
                        find_tab(&self.tabs, &self.parked, view).map(|t| (t.url.clone(), t.private))
                    {
                        // Private tabs leave no icon on disk.
                        self.favicons.insert(&page, &url, width, height, &rgba, !private);
                        if !private {
                            self.home.icons_changed();
                        }
                        self.tabs_changed = true;
                    }
                }
                EngineEvent::Cookies { view, cookies } => self.playlist_cookies(view, &cookies),
                EngineEvent::PageMessage { view, message } => self.page_message(view, &message),
                EngineEvent::RendererGone { view, reason } => {
                    self.page_fullscreen_event(page_fullscreen::Event::Gone(view));
                    self.renderer_gone(view, &reason);
                }
                EngineEvent::RequestBlocked { view, url } | EngineEvent::NavigationBlocked { view, url } => {
                    self.count_blocked(view, url);
                }
                EngineEvent::FindResult { view, active, count, final_update } => {
                    self.find.set_result(&mut self.engine, view, (active, count, final_update));
                    self.kit.invalidate();
                }
                EngineEvent::MediaSniffed { view, url, mime, referer, headers } => {
                    self.playlist_sniffed(view, url, mime, referer, headers);
                }
                EngineEvent::PermissionRequest { view, id, origin, kinds } => {
                    self.permission_requested(view, id, origin, kinds);
                }
                EngineEvent::ScreenPickRequested { view, token, origin, audio } => {
                    self.screen_pick_requested(view, token, origin, audio);
                }
                EngineEvent::PermissionCancelled { view, id } => self.permission_cancelled(view, id),
                EngineEvent::CaptureChanged { view, audio, video } => {
                    self.capture_changed(view, audio, video)
                }
                EngineEvent::PopupOpened { view, opener, url, document_pip } => {
                    self.popup_opened(view, opener, &url, document_pip)
                }
                EngineEvent::ExternalProtocol { url, .. } => self.external_protocol(&url),
                EngineEvent::Dialog { view, id, request } => self.dialog_requested(view, id, request),
                EngineEvent::DialogCancelled { view, id } => self.dialog_cancelled(view, id),
                EngineEvent::LoadFailed { view, url, code } => self.load_failed(view, &url, code),
                EngineEvent::NavigationCommitted { view, url } => self.load_error_committed(view, &url),
                EngineEvent::ShareRequested { view, text } => {
                    if Some(view) == self.active_view()
                        && let Some(clipboard) = &mut self.clipboard
                        && clipboard.set_text(text).is_ok()
                    {
                        tracing::info!("a page shared: copied to the clipboard");
                    }
                }
                EngineEvent::ClipboardReadRequested { view, id, ask } => {
                    self.clipboard_read_requested(view, id, ask)
                }
                EngineEvent::ClipboardWrite { view, text, html } => {
                    self.page_clipboard_write(view, text, html)
                }
                EngineEvent::PageAccessibility { view, kind, data } => {
                    if let Some(page) = self.page_access.as_mut().filter(|p| p.view == view) {
                        page.apply(kind, &data);
                    }
                }
                EngineEvent::Closed { view } => {
                    if self.page_access.as_ref().is_some_and(|p| p.view == view) {
                        self.page_access = None;
                    }
                    self.page_fullscreen_event(page_fullscreen::Event::Gone(view));
                    self.responsive_view_closed(view);
                    self.popup_closed(view);
                    self.permissions_closed(view);
                    self.dialogs_closed(view);
                    self.load_error_closed(view);
                    self.playlist_recordings_check(view, None, true);
                    self.playlist.sniffed.remove(&view);
                    self.page_colors.closed(view);
                    self.own_dark_views.remove(&view);
                    self.reading_view_closed(view);
                }
                EngineEvent::DownloadUpdated(info) => {
                    self.downloads.borrow_mut().update(
                        info,
                        self.store.as_ref(),
                        &self.config,
                        unix_now(),
                        true,
                    );
                    downloads_changed = true;
                }
                EngineEvent::DownloadBlocked { url, reason } => {
                    self.download_blocked(&url, &reason);
                    downloads_changed = true;
                }
                EngineEvent::SiteData(sites) => {
                    tracing::info!(?sites, "website data listed");
                    self.settings.set_site_data(Some(sites));
                    self.refresh_settings();
                }
            }
        }
        self.downloads_pump(downloads_changed);
        self.extensions_pump();
        self.check_capture_stops();
        self.apply_permission_defaults();
        self.apply_preferences();
        self.import_pump();
        self.exchange_pump();
        self.sync_pump();
        self.playlist_housekeeping();
        self.playlist_job_events();
        self.update_home();
        self.update_photos();
        self.network_tick();
        self.network_chooser_tick();
        if count > 0 {
            let took = started.elapsed();
            let stats = &mut self.frame_stats;
            stats.events += count;
            stats.events_total += took;
            stats.events_worst = stats.events_worst.max(took);
        }
        if self.drives_process() {
            self.passwords.borrow_mut().tick(&mut self.clipboard);
        }
        if self.polls_services() {
            self.passkeys_tick();
        }
        self.reload_config_if_changed();
        self.track_window_state(false);
        // Every window publishes its tabs; the driver plans over all windows' tabs at once.
        self.apply_lifecycle();
        // An unlock lasts for the session; only Lock locks again.
        self.sync_account_lock();
        self.process_work();
    }

    fn settings_outcome(&mut self, outcome: Outcome) {
        let _op = crate::stall::op("settings apply");
        match outcome {
            Outcome::Changed => {
                // Apply at once; write to disk a moment later (sliders send many changes).
                self.config_dirty_since.get_or_insert(Instant::now());
                self.keymap = load_keymap(&self.config);
                crate::logging::apply_config(&self.config.logging);
                self.settings.invalidate();
                self.engine.set_download_options(Downloads::options(&self.config));
                self.engine.set_restore_options(crate::lifecycle::restore_options(&self.config));
                self.apply_shields_config();
                self.apply_network_config();
                self.apply_theme();
                self.apply_frame_config();
                self.update_layout();
                self.tabs_changed = true;
                if self.playlist_open() {
                    self.playlist.reload(self.store.as_ref(), &self.config);
                }
            }
            Outcome::OpenConfigFile => self.open_config_file(),
            Outcome::OpenDrmPage => self.open_internal_page(crate::internal::Page::Drm),
            Outcome::ShowWelcomeTour => self.open_onboarding(0),
            Outcome::MakeDefaultBrowser => self.make_default_browser(),
            Outcome::CheckForUpdates => {
                self.updater.borrow_mut().check(&self.config, true);
                self.refresh_about();
            }
            Outcome::InstallUpdate => self.request_update_install(),
            Outcome::OpenReleasePage => self.open_release_page(),
            Outcome::RelaunchNow => self.relaunch_for_update(),
            Outcome::RollbackUpdate => {
                self.updater.borrow_mut().rollback();
                self.refresh_about();
            }
            Outcome::CancelUpdate => {
                self.updater.borrow_mut().cancel();
            }
            Outcome::DismissUpdate => {
                if self.updater.borrow().phase() == Phase::Done {
                    self.updater.borrow_mut().defer();
                } else {
                    self.updater.borrow_mut().dismiss();
                }
                self.refresh_about();
            }
            Outcome::RetryUpdate => {
                self.updater.borrow_mut().retry(&self.config);
                self.refresh_about();
            }
            Outcome::CopyDiagnostics => self.copy_gpu_diagnostics(),
            Outcome::ShowLogs => self.show_logs(),
            Outcome::RestartAxion => self.restart_to_apply_settings(),
            Outcome::ConfirmGpuFrames => self.confirm_gpu_frames(),
            Outcome::SkipUpdate => {
                let got = self.updater.borrow().available().map(|release| release.version.clone());
                if let Some(version) = got {
                    axion_update::skip(&mut self.config.updates, &version);
                    self.config_dirty_since.get_or_insert(Instant::now());
                }
                self.refresh_about();
            }
            Outcome::RemindLater => {
                axion_update::remind_later(&mut self.config.updates, &axion_update::SystemClock);
                self.config_dirty_since.get_or_insert(Instant::now());
                self.refresh_about();
            }
            Outcome::SourceChanged => {
                self.config_dirty_since.get_or_insert(Instant::now());
                self.updater.borrow_mut().reset();
                self.updater.borrow_mut().check(&self.config, true);
                self.refresh_about();
            }
            Outcome::SetAccountPassword { current, new } => {
                let config = &self.config;
                let (result, done) = match &current {
                    Some(old) => (
                        self.passwords.borrow_mut().change_password(config, old, &new),
                        tr("Password changed."),
                    ),
                    None => (self.passwords.borrow_mut().set_up_password(config, &new), tr("Password set.")),
                };
                let status = match result {
                    Ok(()) => {
                        if current.is_some() {
                            // A new password ends the private session (its tabs close).
                            self.close_private_tabs();
                        }
                        self.lock.unlock();
                        self.account_unlocked = true;
                        done.to_owned()
                    }
                    Err(axion_vault::VaultError::WrongPassword) => {
                        tr("The current password is wrong.").to_owned()
                    }
                    Err(e) => {
                        tracing::error!("setting the account password failed: {e}");
                        crate::passwords::describe(&e)
                    }
                };
                self.settings.set_account_status(Some(status));
                let account = self.account_info();
                self.settings.set_account(account);
                self.update_lock();
                self.refresh_settings();
            }
            Outcome::RenameAccount(name) => {
                let got = self.accounts.borrow_mut().rename(&self.account_id, &name);
                match got {
                    Ok(_) => self.show_account(),
                    Err(e) => tracing::error!("renaming the account failed: {e}"),
                }
                self.refresh_settings();
            }
            Outcome::AccountColor(color) => {
                let got = self.accounts.borrow_mut().set_color(&self.account_id, color);
                if let Err(e) = got {
                    tracing::error!("saving the account colour failed: {e}");
                }
                self.show_account();
                self.refresh_settings();
            }
            Outcome::DeleteAccount => {
                let next = self
                    .accounts
                    .borrow()
                    .all()
                    .iter()
                    .find(|a| a.id != self.account_id)
                    .map(|a| a.id.clone());
                let Some(next) = next else { return };
                let id = self.account_id.clone();
                self.close_settings();
                self.switch_account(&next);
                let got = self.accounts.borrow_mut().remove(&id);
                match got {
                    Ok(()) => {
                        tracing::info!(account = %id, "account deleted; its data goes at the next start")
                    }
                    Err(e) => tracing::error!("deleting the account failed: {e}"),
                }
            }
            Outcome::SwitchAccount(id) => self.switch_account(&id),
            Outcome::AddAccount(name) => {
                let got = self.accounts.borrow_mut().add(&name, unix_now());
                match got {
                    Ok(id) => {
                        tracing::info!(account = %id, "account added");
                        self.switch_account(&id);
                    }
                    Err(e) => tracing::error!("adding the account failed: {e}"),
                }
            }
            Outcome::UpdateFilterLists => {
                self.shields.update_lists();
                self.sync_filter_lists();
            }
            Outcome::UpdateSafeLists => {
                self.safe.update_now();
                self.sync_safe_lists();
            }
            Outcome::RefreshFilterLists => self.sync_filter_lists(),
            Outcome::OpenPasswords => self.open_passwords(),
            Outcome::ImportPasswords(path) => {
                let status = self.passwords.borrow_mut().import_csv(&path);
                self.settings.set_passwords_status(status);
                self.settings.invalidate();
            }
            Outcome::ExportPasswords { path, password } => {
                let status = self.passwords.borrow().export(&path, &password);
                self.settings.set_passwords_status(status);
                self.settings.invalidate();
            }
            Outcome::RestorePasswords { path, password } => {
                let (status, now_has_password) =
                    self.passwords.borrow_mut().restore(&self.config, &path, &password);
                if now_has_password {
                    // The export's password became the account password, entered just now.
                    self.lock.unlock();
                    self.account_unlocked = true;
                    let account = self.account_info();
                    self.settings.set_account(account);
                    self.update_lock();
                }
                self.settings.set_passwords_status(status);
                self.settings.invalidate();
            }
            Outcome::ClearHistory => {
                if let Some(store) = self.store.as_ref()
                    && let Err(e) = store.clear_history_since(0)
                {
                    tracing::error!("clearing history failed: {e}");
                }
            }
            Outcome::DataPage => {
                self.downloads.borrow().measure_cache();
                self.engine.request_site_data();
                self.import_page_opened();
            }
            Outcome::Import(request) => self.import_request(request),
            Outcome::Exchange(request) => self.exchange_request(request),
            Outcome::Sync(request) => self.sync_request(request),
            Outcome::Network(request) => self.network_request(request),
            Outcome::Prefs(request) => self.prefs_request(request),
            Outcome::ChooseDownloadFolder => self.downloads.borrow().choose_folder(),
            Outcome::ChoosePlaylistFolder => self.downloads.borrow().choose_playlist_folder(),
            Outcome::ChooseBackground => self.home.choose_background(),
            Outcome::ChooseAccountPhoto => {
                self.settings.set_photo_status(None);
                self.photo_chooser.choose(PhotoFor::Current);
            }
            Outcome::RemoveAccountPhoto => {
                let got = self.accounts.borrow_mut().remove_avatar(&self.account_id);
                if let Err(e) = got {
                    tracing::error!("removing the profile picture failed: {e}");
                }
                self.avatars.forget(&self.account_id);
                self.settings.set_photo_status(None);
                self.show_account();
                self.refresh_settings();
            }
            Outcome::AddBackground(path) => {
                if self.home.add_background(&path, &mut self.config) {
                    self.settings.set_background_status(None);
                    self.settings_outcome(Outcome::Changed);
                } else {
                    let status =
                        self.home.add_error().unwrap_or(tr("That file can't be used as a background."));
                    self.settings.set_background_status(Some(status.to_owned()));
                }
                self.sync_backgrounds();
            }
            Outcome::CityText(text) => {
                if self.city_edited(&text) {
                    self.kit.invalidate();
                }
            }
            Outcome::CityPick(i) => self.city_pick(i),
            Outcome::CitySubmit => self.city_submit(),
            Outcome::RemoveBackground(name) => {
                if self.home.remove_background(&name, &mut self.config) {
                    self.settings_outcome(Outcome::Changed);
                }
                self.sync_backgrounds();
            }
            Outcome::RemoveTranslationModels => {
                self.remove_translation_models();
                self.settings_outcome(Outcome::Changed);
            }
            Outcome::ClearBrowsingData => {
                let config = Box::new(self.config.clone());
                self.clear_data(clear::ClearJob::Browsing { config, now: unix_now() });
                self.settings.set_action_done(
                    crate::settings::privacy::CLEARED,
                    u64::try_from(unix_now()).unwrap_or(0),
                );
                self.settings_outcome(Outcome::DataPage);
            }
            Outcome::RemoveSiteData(site) => {
                let all = site.is_none();
                let hosts = match site {
                    Some(site) => vec![site],
                    None => self.settings.site_data_hosts(),
                };
                self.clear_data(clear::ClearJob::Sites { hosts, all });
            }
            Outcome::ForgetPermissions(which) => self.forget_site_permissions(which),
        }
    }

    /// Downloads: the toolbar indicator, the open list, and background results (cache size,
    /// chosen folder, files sent to the trash).
    fn downloads_pump(&mut self, _changed: bool) {
        self.downloads_watchdog();
        let (shown, progress) = self.downloads.borrow().indicator();
        self.toolbar_ui.downloads = shown.then_some(progress);
        let events = if self.polls_services() { self.downloads.borrow_mut().poll() } else { Vec::new() };
        for event in events {
            match event {
                downloads::Event::CacheSize(size) => self.settings.set_cache_size(Some(size)),
                downloads::Event::FolderChosen(folder) => {
                    self.config.downloads.directory = downloads::short_path(&folder);
                    self.settings_outcome(Outcome::Changed);
                }
                downloads::Event::PlaylistFolderChosen(folder) => {
                    self.config.playlist.directory = downloads::short_path(&folder);
                    self.settings_outcome(Outcome::Changed);
                }
                downloads::Event::Trashed { id, ok } => {
                    self.download_trashed(id, ok);
                    continue;
                }
            }
            self.refresh_settings();
        }
        // The open popover or sheet follows (it reads the list only when it changed).
        self.refresh_download_rows();
    }

    /// Copies the active page's address (the share button).
    fn copy_link(&mut self) {
        let url = self.tabs.active().map(|t| t.url.clone());
        let (Some(url), Some(clipboard)) = (url, &mut self.clipboard) else { return };
        if clipboard.set_text(url).is_ok() {
            tracing::info!("address copied");
        }
    }

    /// Tooltips stay away while a menu, popover, sheet or drag is active.
    fn tooltips_blocked(&self) -> bool {
        self.tab_drag.is_dragging()
            || self.popover_open(PopoverKind::PageMenu)
            || self.context_menus.is_open_for(crate::menu::MenuOwner::Account)
            || self.dropdown.is_open()
            || self.select_list.is_open()
            || self.context_menus.is_open()
            || self.popover_open(PopoverKind::Shields)
            || self.circuit_open
            || self.any_popover_open()
            || self.downloads_ui.popover
            || self.popover_open(PopoverKind::Extensions)
            || self.ext_popup_open()
            || self.permissions.prompt.is_open()
            || self.permissions.capture.is_open()
            || self.suggestions.is_visible()
            || self.find.is_open()
            || self.palette.is_open()
            || self.search_panel.is_open()
            || self.overview.is_open()
            || self.any_list_sheet_open()
            || self.add_account.is_open()
            || self.group_sheet.is_open()
            || self.dialogs.is_open()
            || self.onboarding.is_open()
            || self.update_alert.is_open()
            || self.print_dialog.is_open()
            || self.shot.is_active()
            || self.lock_screen.is_alert_open()
    }

    pub(crate) fn extensions_action(&mut self, action: ExtensionsAction) {
        let current = self.extensions_details.clone();
        let nth = |this: &Self, i: usize| this.extensions.borrow().views().get(i).map(|e| e.id.clone());
        match action {
            ExtensionsAction::InstallFolder => {
                self.extensions.borrow().choose(crate::extensions::Pick::Folder)
            }
            ExtensionsAction::InstallPackage => {
                self.extensions.borrow().choose(crate::extensions::Pick::Package)
            }
            ExtensionsAction::Relaunch => {
                let id = self.account_id.clone();
                self.relaunch_into(&id);
            }
            ExtensionsAction::Activate(i) => {
                // The popup opens under the puzzle piece; without one the details show.
                let got = nth(self, i).and_then(|id| self.extensions.borrow().get(&id).cloned());
                match got {
                    Some(ext) if ext.has_popup() => {
                        let anchor = self.extensions_anchor();
                        self.extension_clicked(&ext.id, anchor);
                        return;
                    }
                    Some(ext) if ext.popup.is_some() && !ext.broken => {
                        // Switched on or installed since the start: it needs a relaunch.
                        self.extensions_details = Some(ext.id);
                    }
                    Some(ext) => self.extensions_details = Some(ext.id),
                    None => {}
                }
            }
            ExtensionsAction::Details(i) => self.extensions_details = nth(self, i),
            ExtensionsAction::Back => {
                self.extensions_details = None;
                self.extensions_confirm_remove = false;
            }
            ExtensionsAction::Toggle(i) => {
                if let Some(id) = nth(self, i) {
                    let on = self.extensions.borrow().get(&id).is_some_and(|e| !e.enabled);
                    self.extensions.borrow_mut().set_enabled(&id, on, self.store.as_ref());
                }
            }
            ExtensionsAction::DetailToggle => {
                if let Some(id) = current {
                    let on = self.extensions.borrow().get(&id).is_some_and(|e| !e.enabled);
                    self.extensions.borrow_mut().set_enabled(&id, on, self.store.as_ref());
                }
            }
            ExtensionsAction::OpenPopup | ExtensionsAction::OpenOptions => {
                let extensions = self.extensions.borrow();
                let page = current.as_deref().and_then(|id| extensions.get(id)).and_then(|e| {
                    let page = if action == ExtensionsAction::OpenPopup { &e.popup } else { &e.options_page };
                    page.as_ref().map(|p| crate::extensions::page_url(&e.id, p))
                });
                drop(extensions);
                if let Some(url) = page {
                    self.close_popover(PopoverKind::Extensions);
                    if let Err(e) = self.open_tab(&url, true) {
                        tracing::warn!("opening the extension page failed: {e}");
                    }
                    return;
                }
            }
            ExtensionsAction::ConfirmInstall => {
                let got = self.extensions.borrow_mut().confirm_pending(self.store.as_ref());
                if let Some(event) = got {
                    self.extension_event(event);
                }
            }
            ExtensionsAction::CancelInstall => self.extensions.borrow_mut().cancel_pending(),
            ExtensionsAction::RowMenu(i, p) => {
                let at = Vec2::new(p[0] as f32, p[1] as f32);
                self.open_registry_menu(crate::context_registry::Target::Extension(i), at);
                return;
            }
            ExtensionsAction::CheckUpdates => {
                let started = self.extensions.borrow_mut().check_updates(
                    self.store.as_ref(),
                    &self.config.extensions,
                    &axion_engine::cef::cef_version(),
                    unix_now(),
                );
                if !started {}
            }
            ExtensionsAction::Remove => {
                if !self.extensions_confirm_remove {
                    self.extensions_confirm_remove = true;
                } else if let Some(id) = current {
                    self.extensions.borrow_mut().remove(&id, self.store.as_ref());
                    self.extensions_details = None;
                    self.extensions_confirm_remove = false;
                    self.web_store_configure_all();
                }
            }
        }
        self.open_popover(PopoverKind::Extensions);
    }

    /// Results of extension installs and updates; keeps an open popover current.
    fn extensions_pump(&mut self) {
        if !self.polls_services() {
            return;
        }
        self.extensions.borrow_mut().tick_updates(
            self.store.as_ref(),
            &self.config.extensions,
            &axion_engine::cef::cef_version(),
            unix_now(),
        );
        let events = self.extensions.borrow_mut().poll(self.store.as_ref());
        if events.is_empty() {
            return;
        }
        for event in events {
            self.extension_event(event);
        }
        if self.popover_open(PopoverKind::Extensions) {
            self.open_popover(PopoverKind::Extensions);
        }
    }

    /// Tells the user what happened to an extension install or update.
    fn extension_event(&mut self, event: crate::extensions::Event) {
        use crate::extensions::Event;
        match event {
            Event::Installed(name) => {
                // Routine: the extensions popover lists it (no notification).
                tracing::info!(%name, "extension installed; used after a relaunch");
                self.web_store_configure_all();
            }
            Event::Failed(why) => {
                tracing::warn!("installing the extension failed: {why}");
            }
            Event::StoreReady if std::env::var_os("AXION_AUTO_CONFIRM_STORE_INSTALL").is_some() => {
                // Test aid: automated runs cannot click the dialog.
                tracing::warn!("AXION_AUTO_CONFIRM_STORE_INSTALL: the install question is answered with yes");
                let got = self.extensions.borrow_mut().confirm_pending(self.store.as_ref());
                if let Some(event) = got {
                    self.extension_event(event);
                }
            }
            Event::StoreReady => {
                // The question comes up under the extensions button, whatever else was open.
                self.close_popover(PopoverKind::Shields);
                self.close_downloads_popover();
                self.close_popover(PopoverKind::PageMenu);
                self.extensions_confirm_remove = false;
                self.open_popover(PopoverKind::Extensions);
            }
            Event::Updated(names) => {
                // Routine: no notification.
                tracing::info!(names = %names.join(", "), "extensions updated; used after a relaunch");
            }
        }
    }

    /// A message of the Web Store script (see `axion-extensions`): any page can print one, so it
    /// counts only for a tab that shows the store, and installing still needs a yes in
    /// Axion's own dialog.
    fn web_store_message(&mut self, view: ViewId, message: &str) {
        use axion_extensions::PageMessage;
        let Some(parsed) = axion_extensions::parse_page_message(message) else { return };
        let on_store = tab_mut(&mut self.tabs, &mut self.parked, view)
            .is_some_and(|tab| axion_extensions::is_store_url(&tab.url));
        if !on_store || !self.config.extensions.enabled || !self.config.extensions.web_store {
            return;
        }
        match parsed {
            PageMessage::Ready => self.web_store_configure(view),
            PageMessage::Probe(found) => tracing::info!(%found, "Web Store page script"),
            PageMessage::Install(id) => {
                match self.extensions.borrow_mut().request_store_install(
                    &id,
                    &axion_engine::cef::cef_version(),
                    &self.config.extensions,
                ) {
                    Ok(()) => {}
                    Err(why) => tracing::warn!(%why, "the Web Store install was refused"),
                }
            }
            PageMessage::Remove(id) => {
                // Removing goes through the popover's details, with its own second click.
                if self.extensions.borrow().get(&id).is_some() {
                    self.extensions_details = Some(id);
                    self.extensions_confirm_remove = false;
                    self.close_popover(PopoverKind::Shields);
                    self.close_downloads_popover();
                    self.close_popover(PopoverKind::PageMenu);
                    self.open_popover(PopoverKind::Extensions);
                }
            }
        }
    }

    /// Tells a Web Store page which extensions are installed (its button reads "Remove" then).
    fn web_store_configure(&mut self, view: ViewId) {
        let script = axion_extensions::configure_script(
            &self.extensions.borrow().ids(),
            tr("Add to Axion"),
            tr("Remove from Axion"),
        );
        self.engine.run_script(view, &script, false);
    }

    fn web_store_configure_all(&mut self) {
        // Store pages opened from now on know the installed extensions from the start.
        self.engine.set_page_script(Some(page_script(&self.config, &self.extensions.borrow().ids())));
        let views: Vec<ViewId> = self
            .tabs
            .all()
            .iter()
            .filter(|t| axion_extensions::is_store_url(&t.url))
            .map(|t| t.view)
            .collect();
        for view in views {
            self.web_store_configure(view);
        }
    }

    // ---- updates ----

    /// Gives Settings the current update state (and the badge on the account button).
    fn sync_about(&mut self) {
        if self.about_icon.is_none() {
            self.about_icon = crate::app_icon::image(self.app_icon).map(|icon| self.avatars.upload(&icon));
        }
        let info = self.updater.borrow().about(&self.config, self.about_icon.clone());
        self.settings.set_about(info);
        self.update_phase = self.updater.borrow().phase();
        let badge = self.updater.borrow().should_badge(&self.config);
        self.chrome.set_update_badge(&mut self.ui, badge);
    }

    /// Like [`Self::sync_about`], and redraws the About page if it is showing.
    fn refresh_about(&mut self) {
        self.sync_about();
        if self.settings.is_open() && self.settings.pane() == PaneId::About {
            self.settings.invalidate();
        }
    }

    /// Opens Settings › About & Updates (checking for updates first, for the menu's row).
    fn open_about(&mut self, check: bool) {
        self.settings.set_category(Category::About);
        if check {
            self.updater.borrow_mut().check(&self.config, true);
        }
        if self.settings.is_open() {
            self.refresh_about();
        } else {
            self.run(Action::OpenSettings);
        }
    }

    /// Runs the startup check when it is due, and takes what the update threads reported.
    fn poll_updates(&mut self) {
        if !self.polls_services() {
            return;
        }
        if self.process.update_check_at.get().is_some_and(|at| Instant::now() >= at) {
            self.process.update_check_at.set(None);
            self.updater.borrow_mut().check(&self.config, false);
            self.refresh_about();
        }
        self.tick_update_progress();
        self.tick_filter_lists();
        let notices = self.updater.borrow_mut().poll();
        if notices.is_empty() {
            return;
        }
        let mut checked = false;
        for notice in notices {
            match notice {
                Notice::Checked { ok, .. } => {
                    checked = true;
                    if ok {
                        axion_update::record_check(&mut self.config.updates, &axion_update::SystemClock);
                        self.config_dirty_since.get_or_insert(Instant::now());
                    }
                }
                Notice::Changed => self.sync_update_alert(),
            }
        }
        // The page redraws when the install starts or ends, not for every progress line.
        if checked || self.updater.borrow().phase() != self.update_phase {
            self.refresh_about();
        }
    }

    /// Tells the open Privacy pane where the filter list update is and when the lists were
    /// downloaded.
    fn sync_filter_lists(&mut self) {
        let view = self.shields.lists_view();
        self.filter_status = view.status.clone();
        self.settings.set_filter_lists(view);
        self.sync_safe_lists();
    }

    /// Tells the open Privacy pane where the Safe Browsing update is and what is loaded.
    fn sync_safe_lists(&mut self) {
        let status = self.safe.update_status();
        self.safe_status = status.clone();
        self.settings.set_safe_lists(crate::settings::status::SafeListsView {
            status,
            updated_at: self.safe.updated_at(),
            lists: self.safe.list_infos(),
        });
    }

    /// While Privacy is open: follows the filter list update (it ends on its own thread).
    fn tick_filter_lists(&mut self) {
        if !(self.settings.is_open() && self.settings.pane() == PaneId::Privacy) {
            return;
        }
        if self.shields.update_status() != self.filter_status {
            self.sync_filter_lists();
        }
        if self.safe.update_status() != self.safe_status {
            self.sync_safe_lists();
        }
    }

    /// While an update runs: the page's step, last output line and bar are changed in place a
    /// few times a second (rebuilding the page for every line would be wasteful).
    fn tick_update_progress(&mut self) {
        if self.updater.borrow().phase() != Phase::Running
            || !(self.settings.is_open() && self.settings.pane() == PaneId::About)
        {
            return;
        }
        let interval = Duration::from_millis(u64::from(self.config.updates.progress_interval_ms.max(50)));
        if self.update_progress_at.elapsed() < interval {
            return;
        }
        self.update_progress_at = Instant::now();
        self.update_progress_tick = self.update_progress_tick.wrapping_add(1);
        let got = self.updater.borrow().run_info();
        if let Some(run) = got {
            self.settings.update_run(&run, self.update_progress_tick);
        }
    }

    /// Shows the alert for the install's current state (or closes it).
    fn sync_update_alert(&mut self) {
        let got = self.updater.borrow().current_alert();
        match got {
            Some(view) => {
                self.update_alert.show(view);
            }
            // The restart notice and the confirmations are not the updater's to close.
            None if self.gpu_confirm
                || self.crash_offer.is_some()
                || self.sheet_delete_confirm.is_some()
                || self.voice_alert.is_some() => {}
            None => self.update_alert.close(),
        }
    }

    /// "Update": asks first (alert); a package-managed install just opens the page.
    fn request_update_install(&mut self) {
        if self.updater.borrow().mode() == InstallMode::Other {
            self.open_release_page();
            return;
        }
        let got = self.updater.borrow_mut().prepare_install();
        if let Some(view) = got {
            self.update_alert.show(view);
        }
    }

    /// The available release's page in a new tab.
    fn open_release_page(&mut self) {
        let Some(url) = self.updater.borrow().release_page() else { return };
        if let Err(e) = self.open_tab(&url, true) {
            tracing::error!("opening the release page failed: {e:#}");
        }
    }

    /// Settings › Hardware and About: copies the GPU summary (adapter, driver, frame mode,
    /// VA-API, CEF), the log header and the last lines of `axion.log`.
    fn copy_gpu_diagnostics(&mut self) {
        // The GPU summary, the header of this start and the end of the log.
        let text = format!(
            "{}\n{}",
            self.hardware_status.borrow().diagnostics(),
            crate::logging::diagnostics_text(self.config.logging.diagnostics_lines as usize)
        );
        let Some(clipboard) = &mut self.clipboard else { return };
        if clipboard.set_text(text).is_ok() {}
    }

    /// Writes the settings now and starts Axion again (the Hardware settings are read at start).
    fn restart_to_apply_settings(&mut self) {
        self.config_dirty_since = None;
        self.publish_config();
        match self.process.config_hub.save(true) {
            Ok(()) => {}
            Err(e) => {
                tracing::error!("saving settings failed: {e}");
                return;
            }
        }
        let account = self.account_id.clone();
        self.relaunch_into(&account);
    }

    /// Settings' "Open in Config File": `config.toml` (written now, so it exists and holds the
    /// latest changes) in the desktop's editor. Saved edits come back by live reload.
    fn open_config_file(&mut self) {
        self.config_dirty_since = None;
        self.publish_config();
        match self.process.config_hub.save(true) {
            Ok(()) => {}
            Err(e) => {
                tracing::error!("saving settings failed: {e}");
                return;
            }
        }
        crate::downloads::open_path(&self.paths.config);
    }

    /// "Shared GPU memory" on AMD graphics asks first: it has crashed the driver there.
    fn confirm_gpu_frames(&mut self) {
        self.gpu_confirm = true;
        self.update_alert.show(AlertView {
            icon: Some(Icon::Info),
            title: tr("Use shared GPU memory on AMD graphics?").to_owned(),
            lines: vec![
                tr("On AMD graphics (RADV) this can crash the graphics driver and freeze the screen \
                        until it recovers. Pages may also turn black.")
                .to_owned(),
                tr("Only continue if you know that it works on this computer. It applies after \
                        restarting Axion.")
                .to_owned(),
            ],
            primary: Some((tr("Use Anyway").to_owned(), Tone::Plain)),
            secondary: Some(tr("Cancel").to_owned()),
            dismissable: true,
            ..Default::default()
        });
    }

    fn update_alert_action(&mut self, action: AlertAction) {
        if self.voice_alert.is_some() {
            self.voice_alert_answered(action);
            return;
        }
        if self.crash_offer.is_some() {
            self.crash_offer_answered(action);
            return;
        }
        if let Some(kind) = self.sheet_delete_confirm.take() {
            self.sheet_delete_answered(kind, action);
            return;
        }
        if self.gpu_confirm {
            self.gpu_confirm = false;
            self.update_alert.close();
            if action == AlertAction::Primary {
                self.config.hardware.page_frames = axion_config::PageFrames::Gpu;
                self.settings_outcome(Outcome::Changed);
                self.refresh_settings();
            }
            return;
        }
        let got = self.updater.borrow().phase();
        match got {
            Phase::Confirm => {
                self.update_alert.close();
                if action == AlertAction::Primary {
                    // The sheet is gone at once; progress, result and errors are on the page.
                    self.updater.borrow_mut().start_install(&self.config);
                    self.show_update_progress();
                } else {
                    self.updater.borrow_mut().dismiss();
                }
            }
            // Only the confirmation is a sheet.
            _ => self.update_alert.close(),
        }
    }

    /// Shows Settings › Info & Updates, where an update that is running reports itself.
    fn show_update_progress(&mut self) {
        self.settings.set_category(Category::About);
        if self.settings.is_open() {
            self.refresh_about();
        } else {
            self.run(Action::OpenSettings);
        }
    }

    /// Starts the updated Axion in this one's place (the window closes, the session is saved
    /// and Chromium shuts down first, as for an account switch).
    fn relaunch_for_update(&mut self) {
        let Some(exe) = self.updater.borrow().relaunch_exe() else { return };
        let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        self.relaunch = Some(Relaunch {
            account: self.account_id.clone(),
            size: (size.width, size.height),
            position: self.window.outer_position().ok().map(|p| (p.x, p.y)),
            maximized: self.window.is_maximized(),
            capture: None,
            exe: Some(exe),
            swap: self.updater.borrow().pending_swap(),
            urls: Vec::new(),
        });
        tracing::info!("relaunching into the updated Axion");
    }

    /// Rebuilds the open settings page (after data it shows arrived).
    fn refresh_settings(&mut self) {
        if self.settings.is_open() {
            self.push_network_state();
            self.settings.invalidate();
        }
    }

    /// Notices changes of the window (place, size, maximized, F11) and the sidebar panels and
    /// writes `window.toml` a moment after the last one (`force`: now, when quitting).
    fn track_window_state(&mut self, force: bool) {
        // Each window of the process saves its own (`window_slot`).
        let behavior = &self.config.window;
        if !(behavior.restore_geometry || behavior.restore_panels || behavior.restore_pip_size) {
            return;
        }
        // A capture run leaves the window's own place and panels alone (a screenshot's window
        // is no user choice); only the PiP size, set by hand, is written.
        let capturing = self.capture.is_some();
        let mut now = self.window_state.clone();
        if !capturing && self.window.is_minimized() != Some(true) {
            let presentation = self.chrome.presentation();
            let fullscreen = self.window.fullscreen().is_some();
            now.fullscreen = presentation;
            // A maximized or fullscreen window keeps the restored size and place.
            if !fullscreen && !self.window.is_maximized() {
                let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
                if size.width >= 1.0 && size.height >= 1.0 {
                    (now.width, now.height) = (size.width.round(), size.height.round());
                }
                if let Ok(p) = self.window.outer_position() {
                    (now.x, now.y) = (Some(p.x), Some(p.y));
                }
            }
            now.maximized = self.window.is_maximized() && !fullscreen;
            if !fullscreen {
                now.monitor = self.window.current_monitor().and_then(|m| m.name());
            }
        }
        if !capturing {
            // (The sections' folding of the old sidebar is kept as it was saved.)
            now.sidebar_open = Some(self.chrome.panel_state());
        }
        if now != self.window_state {
            self.window_state = now;
            self.window_state_dirty.get_or_insert_with(Instant::now);
        }
        let due = self.window_state_dirty.is_some_and(|t| {
            force || t.elapsed() >= Duration::from_millis(u64::from(behavior.save_delay_ms))
        });
        if due {
            self.window_state_dirty = None;
            if let Err(e) = self.window_state.save_slot(&self.profile_dir, self.window_slot) {
                tracing::warn!("saving the window state failed: {e}");
            }
        }
    }

    fn save_config_if_due(&mut self) {
        if self.config_dirty_since.is_some_and(|t| t.elapsed() >= CONFIG_SAVE_DELAY) {
            self.save_config_now();
        }
    }

    /// Hands this window's settings to the process (merged by key with what other windows
    /// saved meanwhile, see `config_hub.rs`). If the merge brought in another window's change,
    /// this window applies the result at its next frame, through the reload path.
    fn publish_config(&mut self) {
        let (generation, merged) = self.process.config_hub.publish(&self.config, &self.config_base);
        let changed = merged != self.config;
        self.config_base = merged;
        self.config_seen = if changed { generation.saturating_sub(1) } else { generation };
    }

    /// Writes unsaved settings now (instead of a moment later).
    pub(crate) fn save_config_now(&mut self) {
        if self.config_dirty_since.take().is_some() {
            // The window's settings become the process's (the other windows follow), then
            // the process writes them.
            self.publish_config();
            if let Err(e) = self.process.config_hub.save(true) {
                tracing::error!("saving settings failed: {e}");
            }
        }
    }

    fn reload_config_if_changed(&mut self) {
        self.save_config_if_due();
        // (Process work: the hub writes its own changes, reads a hand-edited config.toml or an
        // old keymap.toml.)
        self.process_config_work(CONFIG_SAVE_DELAY);
        self.apply_config_changes();
    }

    /// Applies what changed in the process's settings since this window last looked: a reload
    /// of the file, moved shortcuts, or another window's edits.
    fn apply_config_changes(&mut self) {
        let Some((generation, config, change)) = self.process.config_hub.changes_since(self.config_seen)
        else {
            return;
        };
        self.config_seen = generation;
        if change == config_hub::Change::Edited {
            tracing::info!(
                window = self.window_id().0,
                generation,
                "applying settings changed in another window"
            );
        }
        match change {
            config_hub::Change::Edited | config_hub::Change::Reloaded => {
                // Unsaved edits of this window stay: they go on top of the new settings.
                let config = if self.config_dirty_since.is_some() {
                    let mine = config_hub::merge_edits(&self.config_base, &self.config, &config);
                    self.config_base = config;
                    mine
                } else {
                    self.config_base = config.clone();
                    config
                };
                self.config = config;
                self.keymap = load_keymap(&self.config);
                self.settings.invalidate();
                self.engine.set_download_options(Downloads::options(&self.config));
                self.engine.set_restore_options(crate::lifecycle::restore_options(&self.config));
                self.apply_shields_config();
                self.apply_network_config();
                self.apply_theme();
                self.apply_frame_config();
                self.update_layout();
                self.sync_frame_rate();
                self.tabs_changed = true;
            }
            // An old keymap.toml put back into the folder moved into config.toml: its
            // shortcuts join this window's (where it has none of its own).
            config_hub::Change::Keymap => {
                self.config_base = config.clone();
                for (action, chord) in config.keymap {
                    self.config.keymap.entry(action).or_insert(chord);
                }
                self.keymap = load_keymap(&self.config);
                self.settings.invalidate();
                tracing::info!("keyboard shortcuts reloaded");
            }
        }
    }

    /// How long after loading a page's colour is measured.
    fn page_color_delay(&self) -> Duration {
        Duration::from_secs_f32(self.config.appearance.page_color_delay_ms.max(0.0) / 1000.0)
    }

    /// The toolbar and tab bar show a soft, muted hint of what lies at the top of the page
    /// (`appearance.tint_mode = top`, Safari's "colour in tab bar"), like content scrolling
    /// under a frosted bar: whenever the page's frame changes (a scroll, a new page) its top
    /// band (`tint_top_strip`) is averaged on the GPU into a grid of cells (`tint_band_cells`
    /// x `band_rows`, read back a frame later without a stall), blurred (`band_blur_radius`)
    /// into a soft copy of the page's top, each cell mixed into the chrome's grey
    /// (`tint_strength`) and eased toward (`tint_fade_ms`); one small texture, stretched over
    /// the bars and filtered bilinearly, is all that is drawn. A
    /// static page costs nothing: no probe, no frame. Start pages, grey pages, the overview and
    /// locked windows stay neutral, and private windows only take dark colours (their chrome
    /// stays dark). Only the flat bar surface takes it: glass never does (see `bar_tint_layers`).
    fn tint_bars(&mut self, page: Option<&wgpu::TextureView>, frame: Option<&axion_engine::Frame>) {
        let appearance = &self.config.appearance;
        let dark = self.ui.theme().dark;
        let colors = if dark { &self.config.theme.dark } else { &self.config.theme.light };
        let [r, g, b, _] = colors.toolbar_background.to_f32();
        let grey = [r, g, b];
        let band = self.chrome.bar_band(&self.ui);
        let on = appearance.tint_from_page
            && appearance.tint_mode == axion_config::TintMode::Top
            && band.is_some()
            && !self.overview.is_open()
            && !self.is_locked();
        let strength = appearance.tint_strength;
        let strip = appearance.tint_top_strip.max(1.0);
        let cols = appearance.tint_band_cells.clamp(2, 96);
        let rows = appearance.band_rows.clamp(1, 24);
        let radius = appearance.band_blur_radius.min(8);
        let (lift, floor) = (appearance.tint_chroma_lift, appearance.tint_lift_floor);
        let bottom = appearance.band_bottom_weight.clamp(0.0, 1.0);
        let seconds = appearance.tint_fade_ms.max(0.0) / 1000.0;
        let view = self.active_view().filter(|_| on);
        let s = self.scale();
        let page_rect = self.page_rect();
        let private = self.private_mode || self.private_window;
        let t = &mut self.bar_tint;
        // A finished measurement counts for the tab it was taken on.
        if let Some((width, cells)) = self.compositor.take_band()
            && t.probing.take().is_some_and(|v| Some(v) == view)
        {
            let grid = band_grid(&cells, width as usize, radius);
            t.page = Some(grid).filter(|g| !g.is_empty());
        }
        if view != t.view {
            t.view = view;
            t.page = None;
            t.measured = None;
        }
        // Measure again only when the page's frame changed (scrolling, loading).
        if let (Some(view), Some(texture), Some(frame)) = (view, page, frame) {
            let key = (view, frame.serial, cols, rows);
            if t.measured != Some(key) {
                let tex =
                    Vec2::new(frame.texture.width() as f32, frame.texture.height() as f32).max(Vec2::ONE);
                // Left of the page's scrollbar, down `strip` from the page's top.
                let width = ((page_rect.size.x * s).min(tex.x) - EDGE_SAMPLE_INSET * s).max(1.0) / tex.x;
                let height = (strip * s / tex.y).min(1.0);
                let region = Rect::new(0.0, 0.0, width, height);
                if self.compositor.probe_band(texture, region, cols, rows) {
                    t.measured = Some(key);
                    t.probing = Some(view);
                }
            }
        }
        let target: Vec<[f32; 3]> = match t.page.as_ref().filter(|_| view.is_some()) {
            Some(columns) => columns
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    if private && lightness(*c) >= DARK_BELOW {
                        return grey;
                    }
                    // Full strength at the top row, `bottom` of it at the last.
                    let row = (i / cols as usize) as f32 / (rows.max(2) - 1) as f32;
                    let weight = strength * (1.0 + (bottom - 1.0) * row.min(1.0));
                    band_mix(grey, band_lift(*c, lift, floor), weight)
                })
                .collect(),
            None => vec![grey; (cols * rows) as usize],
        };
        t.fade.aim(target);
        let now = Instant::now();
        let dt = now.duration_since(t.stepped).as_secs_f32().min(0.1);
        t.stepped = now;
        let moving = t.fade.step(dt, seconds);
        let bytes: Vec<[u8; 3]> =
            t.fade.colors().iter().map(|c| c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)).collect();
        let neutral = [colors.toolbar_background.r, colors.toolbar_background.g, colors.toolbar_background.b];
        let painted = bytes.iter().any(|c| *c != neutral);
        if bytes != t.shown {
            t.texture = if painted { self.compositor.band_texture(&bytes, cols) } else { None };
            t.cols = cols;
            t.shown = bytes;
            t.version += 1;
            t.changed = true;
        } else if t.changed && !moving {
            // Settled: glass captures what lies beside it once more (see `bar_tint_damage`), in
            // a frame drawn for it.
            t.settled = true;
            t.changed = false;
            t.version += 1;
        }
        if self.chrome.set_bar_painted(painted) {
            self.chrome.sync_bar_backgrounds(&mut self.ui, &self.config);
        }
        let t = &self.bar_tint;
        // Draw on while gliding, and until the latest page frame is measured and back. While a
        // measurement is in flight on the GPU the next look comes a display refresh later (the
        // skipped frame's wakeup, see `render`), not at once: an unchanged frame presents
        // nothing, so nothing would pace the loop (a slow GPU, such as WARP on Windows, kept it
        // spinning at thousands of redraws a second).
        let in_flight = self.compositor.band_pending();
        let unmeasured = t
            .measured
            .is_some_and(|(v, serial, ..)| frame.is_some_and(|f| f.serial != serial) && Some(v) == view);
        if moving || t.changed || (unmeasured && !in_flight) {
            self.request_redraw();
        }
    }

    /// The bars' tint under the toolbar surface (see `tint_bars`): its gradient stretched over
    /// the band, then the chrome's grey again under and around glass (`tint_glass_clearance`),
    /// so glass, which samples what lies under it, never takes on the page's colour.
    fn bar_tint_layers<'a>(&self, texture: &'a wgpu::TextureView, layers: &mut Vec<Layer<'a>>) {
        let Some(band) = self.chrome.bar_band(&self.ui) else { return };
        let s = self.scale();
        let rect = Rect { origin: band.origin * s, size: band.size * s };
        let mut image = ImageDraw::new(texture, rect);
        // Texel centres at the band's edges: a smooth blur with no flat ends.
        let nx = self.bar_tint.cols.max(1) as f32;
        let ny = (self.bar_tint.shown.len() as f32 / nx).max(1.0);
        image.uv = Rect::new(0.5 / nx, 0.5 / ny, (nx - 1.0).max(0.0) / nx, (ny - 1.0).max(0.0) / ny);
        layers.push(Layer::Image(image));
        let dark = self.ui.theme().dark;
        let colors = if dark { &self.config.theme.dark } else { &self.config.theme.light };
        let mut grey = colors.toolbar_background.to_f32();
        // Under glass the chrome's grey only covers what the tint does not (`tint_glass_share`).
        grey[3] *= 1.0 - self.config.appearance.tint_glass_share.clamp(0.0, 1.0);
        let clearance = self.config.appearance.tint_glass_clearance.max(0.0) * s;
        let mut quads = Vec::new();
        let band_kit = axion_kit::Rect::new(rect.origin.x, rect.origin.y, rect.size.x, rect.size.y);
        let list = self.kit.ui_ref().draw_list();
        for layer in list.layers() {
            for shape in layer.glass.shapes.iter().filter(|g| g.lensing > 0.0) {
                let mut r = shape.rect;
                if !r.intersects(&band_kit) {
                    continue;
                }
                let radius = match shape.kind {
                    axion_kit::ShapeKind::RoundedRect { radius } => radius,
                    axion_kit::ShapeKind::Capsule => 0.5 * r.w.min(r.h),
                    axion_kit::ShapeKind::Circle => {
                        // Inscribed in the shorter side, centred.
                        let side = r.w.min(r.h);
                        r = axion_kit::Rect::new(
                            r.x + 0.5 * (r.w - side),
                            r.y + 0.5 * (r.h - side),
                            side,
                            side,
                        );
                        0.5 * side
                    }
                };
                // Solid grey under the glass (crisp by default; with a clearance it reaches past
                // the edge and fades out there).
                if clearance > 0.0 {
                    let grow = 0.5 * clearance;
                    let hole = Rect::new(r.x - grow, r.y - grow, r.w + 2.0 * grow, r.h + 2.0 * grow);
                    quads.push(axion_compositor::Quad::shadow(hole, radius + grow, 0.0, clearance, grey));
                } else {
                    quads.push(axion_compositor::Quad::fill(Rect::new(r.x, r.y, r.w, r.h), radius, grey));
                }
            }
        }
        if !quads.is_empty() {
            layers.push(Layer::Content(axion_compositor::Content {
                quads,
                clip: Some(rect),
                ..Default::default()
            }));
        }
    }

    /// The bars' tint settled after changing: the toolbar's glass captures its backdrop again
    /// (while it glides, glass keeps the one it has: only its clearance's outer edge differs).
    fn bar_tint_damage(&self) -> Option<axion_kit::Rect> {
        if !self.bar_tint.settled {
            return None;
        }
        let band = self.chrome.bar_band(&self.ui)?;
        let s = self.scale();
        Some(axion_kit::Rect::new(band.origin.x * s, band.origin.y * s, band.size.x * s, band.size.y * s))
    }

    /// Tints the window around the page with the page's colour (like Safari) and flips the
    /// chrome light/dark to stay legible on it. The colour is one per page (see `page_color`),
    /// measured on the frame once after loading, so scrolling never changes it.
    fn adapt_appearance(&mut self, page: Option<&wgpu::TextureView>) {
        let params = TintParams::from_config(&self.config.appearance);
        if let Some(cells) = self.compositor.take_palette() {
            self.page_colors.measured(&cells, &params);
        }
        let appearance = &self.config.appearance;
        let adapt = appearance.adapt_to_page && appearance.theme == ThemeMode::Auto;
        let tints = appearance.tint_from_page && appearance.tint_mode != axion_config::TintMode::Neutral;
        let view = self.active_view().filter(|_| !self.is_locked());
        if let (Some(view), Some(page)) = (view, page)
            && (tints || adapt)
            && self.page_colors.wants_measure(view)
            && self.compositor.sample_palette(page)
        {
            self.page_colors.measuring(view);
        }
        let color = view.and_then(|v| self.page_colors.color(v, &params));
        self.window_tint = color.filter(|_| tints).map(|[r, g, b]| [r, g, b, 1.0]);
        let Some(color) = color.filter(|_| adapt) else { return };
        let dark = lightness(color) < DARK_BELOW;
        if dark != self.dark {
            self.dark = dark;
            self.ui.set_theme(Theme::new(&self.config, dark));
            self.kit.set_theme(&self.config, dark);
            self.sync_app_icon();
        }
    }

    // ---- profile pictures ----

    /// Takes a picture chosen in the file chooser: copies it into the account's directory
    /// (current account) or keeps it for the account the sheet creates.
    fn update_photos(&mut self) {
        let Some((target, path)) = self.photo_chooser.poll() else { return };
        self.apply_photo(target, &path);
    }

    fn apply_photo(&mut self, target: PhotoFor, path: &std::path::Path) {
        let (size, max_mb) = (self.config.accounts.avatar_size_px, self.config.accounts.avatar_max_mb);
        let picture = match axion_accounts::load_avatar(path, size, max_mb) {
            Ok(picture) => picture,
            Err(e) => {
                tracing::warn!(path = %path.display(), "profile picture refused: {e}");
                let text = match e {
                    axion_accounts::AccountsError::AvatarTooLarge { .. }
                    | axion_accounts::AccountsError::AvatarUnreadable => e.to_string(),
                    _ => tr("That picture couldn't be read.").to_owned(),
                };
                match target {
                    PhotoFor::NewAccount => self.add_account.show_error(&text),
                    PhotoFor::Current => {
                        self.settings.set_photo_status(Some(text.clone()));
                        self.refresh_settings();
                    }
                }
                return;
            }
        };
        match target {
            PhotoFor::NewAccount => {
                let image = self.avatars.upload(&picture);
                self.add_account.set_photo(Some(&image));
                self.new_account_photo = Some(picture);
            }
            PhotoFor::Current => {
                let got = self.accounts.borrow_mut().set_avatar(&self.account_id, &picture);
                match got {
                    Ok(()) => {
                        self.settings.set_photo_status(None);
                    }
                    Err(e) => {
                        tracing::error!("saving the profile picture failed: {e}");
                        self.settings.set_photo_status(Some(tr("The picture couldn't be saved.").to_owned()));
                    }
                }
                self.avatars.forget(&self.account_id);
                self.show_account();
                self.refresh_settings();
            }
        }
    }

    // ---- the start page ----

    /// Keeps the start page's data current; open start pages pull it again when it changed.
    fn update_home(&mut self) {
        if self.home.poll_chooser(&mut self.config) {
            self.config_dirty_since.get_or_insert(Instant::now());
            self.refresh_settings();
        }
        // A file chooser pick (or the start page's path field) can fail too: Settings says why.
        let add_error = self.home.add_error().map(str::to_owned);
        self.settings.sync_background_status(add_error);
        self.update_background_picker();
        let name = self.account().map(|a| a.name.clone()).unwrap_or_default();
        let dark = is_dark(&self.config, &self.window, self.desktop_theme.dark());
        if self.home.update(&self.config, self.store.as_ref(), self.shields.total(), &name, dark) {
            self.refresh_home_pages();
        }
    }

    /// Keeps Settings' background picker current: its cards (once their thumbnails arrive,
    /// or when backgrounds were added or removed) and the selected one's blurred preview.
    fn update_background_picker(&mut self) {
        // The built-in landscapes' thumbnails exist only while a picker shows them.
        let picker_open = self.settings.is_open() || self.start_ui.is_panel_open();
        self.home.want_landscape_thumbs(picker_open);
        let arrived = self.home.poll_thumbnails();
        if !self.settings.is_open() {
            return;
        }
        if !self.home_thumbnails {
            // Textures only once Settings shows them.
            self.home_thumbnails = true;
            self.home.set_gpu(crate::home::Textures::new(self.device.clone(), self.queue.clone()));
        }
        let generation = self.home.backgrounds_generation();
        if arrived.thumbs || self.backgrounds_listed != Some(generation) {
            self.sync_backgrounds();
            return;
        }
        // Asks for a new preview when the blur or the selection changed.
        let preview = self.home.background_preview(&self.config, self.logical_size().x);
        if arrived.preview {
            self.settings.set_background_preview(preview);
        }
    }

    /// Lists the backgrounds in Settings again and rebuilds its page.
    fn sync_backgrounds(&mut self) {
        self.backgrounds_listed = Some(self.home.backgrounds_generation());
        self.settings.set_backgrounds(self.home.background_cards());
        let preview = self.home.background_preview(&self.config, self.logical_size().x);
        self.settings.set_background_preview(preview);
        self.refresh_settings();
    }

    fn refresh_home_pages(&mut self) {
        let views: Vec<ViewId> = self
            .tabs
            .all()
            .iter()
            .chain(self.parked.all())
            .filter(|t| is_home_url(&t.url))
            .map(|t| t.view)
            .collect();
        for view in views {
            if !self.engine.is_discarded(view) {
                self.engine.run_script(view, REFRESH_SCRIPT, false);
            }
        }
    }

    /// A message from one of Axion's own pages (the engine made sure it came from one).
    fn internal_message(&mut self, view: ViewId, host: &str, message: &str) {
        if self.internal_pages_message(view, host, message) {
            return;
        }
        let Some(tab) = find_tab(&self.tabs, &self.parked, view) else { return };
        if host != "home" || !is_home_url(&tab.url) {
            tracing::debug!(host, "message from an axion:// page that isn't shown");
            return;
        }
        let private = tab.private;
        // Private start pages may search, nothing else: no settings, no history.
        let mut scratch = self.config.clone();
        let (config, store) =
            if private { (&mut scratch, None) } else { (&mut self.config, self.store.as_ref()) };
        let action = self.home.handle(message, config, store);
        self.home_action(view, private, action);
    }

    /// What a start page (the HTML one's message or the native one's command) asked for.
    fn home_action(&mut self, view: ViewId, private: bool, action: HomeAction) {
        self.start_ui.stale = true;
        match action {
            HomeAction::Nothing => {}
            HomeAction::Go(text) => {
                if let Some(url) = resolve_input(&text, &self.config.general.search_url)
                    && let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view)
                {
                    tab.url.clone_from(&url);
                    self.engine.navigate(view, &url);
                    self.engine.set_focus(view, true);
                    self.tabs_changed = true;
                }
            }
            HomeAction::ConfigChanged if !private => {
                self.config_dirty_since.get_or_insert(Instant::now());
                self.refresh_settings();
            }
            HomeAction::Refresh if !private => self.update_home(),
            HomeAction::BookmarksChanged if !private => {
                self.bookmarks_changed = true;
                self.update_home();
            }
            HomeAction::OpenSettings if !private => {
                self.settings.set_category(Category::General);
                if self.settings.is_open() {
                    self.refresh_settings();
                } else {
                    self.run(Action::OpenSettings);
                }
            }
            HomeAction::ConfigChanged
            | HomeAction::Refresh
            | HomeAction::BookmarksChanged
            | HomeAction::OpenSettings => {}
        }
    }

    /// Has Chromium download a site icon. SVGs go through `svg_icons` first: their
    /// `prefers-color-scheme` rules are decided for the chrome.
    fn fetch_icon(&mut self, view: ViewId, page: &str, url: &str) {
        // Icons are fetched by the engine itself, outside the request policy: a site Safe Browsing
        // blocks is not contacted for its icon either.
        let listed = |u: &str| {
            matches!(
                self.safe.decide(u, page, axion_safebrowsing::Context::Download),
                axion_safebrowsing::Action::Block(_)
            )
        };
        if listed(url) || listed(page) {
            return;
        }
        if self.favicons.is_svg(page, url) {
            self.svg_icons.request(view, url, self.favicons.is_dark());
        } else {
            self.engine.fetch_favicon(view, url, FETCH_SIZE);
        }
    }

    /// SVG icons that were rewritten: Chromium rasterises them now.
    fn poll_svg_icons(&mut self) {
        for icon in self.svg_icons.poll() {
            if icon.fetch != icon.url {
                self.favicons.alias(&icon.fetch, &icon.url);
            }
            self.engine.fetch_favicon(icon.view, &icon.fetch, FETCH_SIZE);
        }
    }

    fn apply_theme(&mut self) {
        if let Some(pip) = &mut self.pip {
            pip.set_theme(&self.config);
        }
        if let Some(pip) = &mut self.doc_pip {
            pip.set_theme(&self.config);
        }
        self.dark = is_dark(&self.config, &self.window, self.desktop_theme.dark());
        // Pages follow the chosen scheme live (not the page-adaptive chrome flip below).
        self.engine.set_color_scheme(self.dark);
        self.sync_force_dark();
        let delay = self.page_color_delay();
        self.page_colors.set_dark(self.dark, self.active_view(), delay);
        self.favicons.set_max_in_memory(self.config.ui.max_site_icons_in_memory as usize);
        let contrast_changed = self.favicons.set_contrast(self.config.appearance.favicon_contrast);
        if self.favicons.set_dark(self.dark) {
            // Sites with their own icon for the scheme show it at once.
            let pages: Vec<(ViewId, String)> = self
                .tabs
                .all()
                .iter()
                .chain(self.parked.all())
                .filter(|t| !self.engine.is_discarded(t.view))
                .filter_map(|t| t.icon_page().map(|u| (t.view, u.to_owned())))
                .collect();
            for (view, page) in pages {
                if let Some(icon) = self.favicons.resolve(&page) {
                    self.fetch_icon(view, &page, &icon);
                }
            }
            self.tabs_changed = true;
        } else if contrast_changed {
            self.tabs_changed = true;
        }
        self.update_lock();
        // Private browsing follows the scheme too (only its address field is black glass).
        self.ui.set_theme(Theme::new(&self.config, self.dark));
        self.kit.set_theme(&self.config, self.dark);
        self.sync_app_icon();
    }

    /// Shows the app icon tile that matches the chrome (`appearance.app_icon`): the window icon
    /// where the platform lets a window change it (X11, Windows, macOS; on Wayland winit has no
    /// window icon and the compositor keeps the installed light tile) and the in-app pictures.
    fn sync_app_icon(&mut self) {
        let variant = crate::app_icon::Variant::pick(self.config.appearance.app_icon, self.dark);
        // The dock icon on Wayland is the installed file: keep it on the same tile (also when the
        // window icon is already right, the file may hold the other tile from an earlier run).
        // Debounced and written off-thread, only with an installed per-user entry.
        if self.config.general.desktop_integration && self.capture.is_none() {
            let tile = match variant {
                crate::app_icon::Variant::Light => crate::desktop_integration::Tile::Light,
                crate::app_icon::Variant::Dark => crate::desktop_integration::Tile::Dark,
            };
            crate::desktop_icon::want(tile, self.config.appearance.app_icon_debounce_ms);
        }
        if variant == self.app_icon {
            return;
        }
        self.app_icon = variant;
        crate::app_icon::set_icon(&self.window, variant);
        // The About page makes its texture again from the new tile.
        self.about_icon = None;
        if self.onboarding.is_open() {
            self.register_tour_icon();
        }
    }

    // ---- window events ----

    /// Returns `false` when the window should close.
    pub fn window_event(&mut self, event: WindowEvent) -> Result<bool> {
        let _op = crate::stall::op(match &event {
            WindowEvent::RedrawRequested => "frame",
            WindowEvent::MouseInput { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::MouseWheel { .. } => "input: pointer",
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_) => "input: keyboard",
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => "window resize",
            WindowEvent::Focused(_) => "window focus",
            _ => "window event",
        });
        if !matches!(event, WindowEvent::RedrawRequested) {
            // Input: the next frame runs at once.
            self.idle_redraw_at = None;
            self.timer_idle = None;
        }
        // Screen readers follow the window's focus and bounds.
        if let Some(access) = &mut self.access {
            access.process_event(&self.window, &event);
        }
        match event {
            WindowEvent::CloseRequested => return Ok(false),
            WindowEvent::Resized(size) => {
                self.resize_counters.events += 1;
                if self.resize_log_enabled {
                    let counters = self.bench_counters();
                    let log =
                        self.resize_log.get_or_insert_with(|| (Recorder::new(counters), Instant::now()));
                    log.1 = Instant::now();
                }
                // Applied once, by the next frame: a resize sends a stream of these (dozens
                // between two frames when the window manager catches up), and reconfiguring
                // the swapchain and laying everything out for each one froze the window.
                if size.width > 0 && size.height > 0 {
                    self.pending_window_size = Some(size);
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.update_layout();
                self.sync_frame_rate();
            }
            // Maybe onto another monitor, with another refresh rate.
            WindowEvent::Moved(_) => {
                self.sync_frame_rate();
            }
            WindowEvent::ThemeChanged(_) => {
                if self.config.appearance.theme == ThemeMode::Auto {
                    self.apply_theme();
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = input::modifiers(m.state());
                self.kit.modifiers(self.modifiers);
            }
            WindowEvent::Ime(ime) => self.kit_ime(&ime),
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(drag_out) = &mut self.drag_out {
                    drag_out.pump();
                }
                let p = Vec2::new(position.x as f32, position.y as f32) / self.scale();
                self.pointer_moved(p);
            }
            WindowEvent::CursorLeft { .. } => {
                // A held slider keeps following the pointer outside the window (the compositor
                // grabs it, the button-up still arrives), so the pointer position stays.
                self.kit.pointer_left();
                if self.ui.dragging().is_none() {
                    self.pointer = None;
                    self.ui.handle(UiInput::PointerLeave);
                    self.leave_page();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(drag_out) = &mut self.drag_out {
                    drag_out.pump();
                }
                self.tooltip.cancel(&mut self.ui);
                self.mouse_button(state, button)
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                let raw_delta = delta;
                self.tooltip.cancel(&mut self.ui);
                let kit_delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => Vec2::new(x, y) * LINE_SCROLL,
                    MouseScrollDelta::PixelDelta(p) => Vec2::new(p.x as f32, p.y as f32) / self.scale(),
                };
                let ended = phase == winit::event::TouchPhase::Ended;
                if !ended && self.pointer.is_some_and(|p| self.start_wheel(p, kit_delta)) {
                    // The start page's top sites flipped a page.
                    return Ok(true);
                }
                if self.kit_scroll((!ended).then_some(kit_delta)) {
                    return Ok(true);
                }
                if self.context_menus.page_open() {
                    // Scrolling the page puts its menu away.
                    self.context_menus.close();
                }
                let delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => Vec2::new(x, y) * LINE_SCROLL,
                    MouseScrollDelta::PixelDelta(p) => Vec2::new(p.x as f32, p.y as f32) / self.scale(),
                };
                if self.select_list.is_open()
                    && self.pointer.is_none_or(|p| !self.select_list.contains(&self.ui, p))
                {
                    // A wheel over the page puts a `<select>` list away (the page scrolls on).
                    self.close_web_select();
                }
                if self.select_list.is_open() {
                    // The page's `<select>` list scrolls.
                    self.select_list.scroll_by(&mut self.ui, delta.y);
                } else if self.dropdown.is_open() {
                    // The language list scrolls; the sheet under it rests.
                    if self.pointer.is_some_and(|p| self.dropdown.contains(&self.ui, p)) {
                        self.dropdown.scroll_by(&mut self.ui, delta.y);
                    }
                } else if self.pointer.is_some_and(|p| self.ext_popup_wheel(p, delta)) {
                    // The extension popup scrolled.
                } else if self.playlist_open()
                    && self.pointer.is_some_and(|p| self.playlist_ui.rect.contains(p))
                {
                    // The page below the Playlist rests.
                } else if self.pointer.is_some_and(|p| self.chrome.panel_contains(&self.ui, p)) {
                    self.chrome.scroll_panel(&mut self.ui, delta.y);
                } else if let (Some(p), Some(view)) = (self.pointer, self.active_view())
                    && !self.ui.covers(p)
                    && self.page_rect().contains(p)
                {
                    let touchpad = matches!(raw_delta, MouseScrollDelta::PixelDelta(_));
                    if self.touch_wheel(delta, touchpad, phase) {
                        // A swipe through history or a zoom has it.
                        return Ok(true);
                    }
                    let pos = p - self.page_rect().origin;
                    let modifiers = input::engine_modifiers(self.modifiers);
                    self.engine.send_input(view, &InputEvent::Wheel { pos, delta, modifiers });
                }
            }
            // macOS and iOS only (winit 0.30); the Wayland pinch comes from `platform::gestures`.
            WindowEvent::PinchGesture { delta, phase, .. } => self.touch_pinch_delta(delta, phase),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                if self.keyboard(&event) {
                    return Ok(false);
                }
            }
            WindowEvent::ActivationTokenDone { serial, token } => self.activation_token_done(serial, token),
            WindowEvent::Focused(focused) => {
                if focused {
                    // Raised for a launch: it worked, KWin need not be asked.
                    self.raise_check = None;
                    self.process.views.set_front(self.window_id());
                    self.recheck_default_browser_on_focus();
                }
                self.frame_focus(focused);
                if !focused {
                    self.page_ime_cancel();
                    // The button-up may go to another window: nothing stays held.
                    self.release_pointer_holds();
                }
                if let Some(view) = self.key_view()
                    && self.ui.focused().is_none()
                    && !self.is_locked()
                {
                    self.engine.set_focus(view, focused);
                }
            }
            WindowEvent::RedrawRequested => self.redraw()?,
            WindowEvent::HoveredFile(path) => self.hover_file(path),
            WindowEvent::HoveredFileCancelled => self.file_drop.cancelled(),
            WindowEvent::DroppedFile(path) => self.drop_file(path),
            _ => {}
        }
        Ok(true)
    }

    fn pointer_moved(&mut self, p: Vec2) {
        self.pointer = Some(p);
        if self.tab_drag.is_dragging() {
            // The dragged tab follows (see `update_tab_drag`); nothing else reacts meanwhile.
            let (chrome, favicons) = (&self.chrome, &self.favicons);
            self.tab_drag.pointer_moved(&mut self.ui, chrome, &self.config, None, favicons, p);
            return;
        }
        let pressed_tab = self.tab_drag_tab();
        let tab = pressed_tab.and_then(|view| find_tab(&self.tabs, &self.parked, view).cloned());
        let (chrome, favicons) = (&self.chrome, &self.favicons);
        if self.tab_drag.pointer_moved(&mut self.ui, chrome, &self.config, tab.as_ref(), favicons, p) {
            // The press became a drag: no click when it ends.
            self.ui.cancel_press();
            self.leave_page();
            return;
        }
        // Fullscreen controls that hid come back before the pointer reaches them, so a
        // press right after the move already hits them.
        if self.player.reveal() {
            self.kit_frame();
        }
        self.fullscreen_reveal_pointer(p);
        // The kit's widgets lie above the bars and the page, below the old popovers.
        let over_kit = self.kit_pointer_moved(p);
        let (over_ui, events) =
            self.ui.handle(if over_kit { UiInput::PointerLeave } else { UiInput::PointerMove(p) });
        let over_ui = over_ui || over_kit;
        self.handle_ui_events(events);
        if self.shot.phase() == ShotPhase::Select {
            // Choosing a region: the page doesn't see the pointer.
            self.shot.pointer_move(p);
            self.leave_page();
            return;
        }
        if self.ext_popup_open() {
            self.ext_popup_pointer(p);
        }
        if self.playlist_open() {
            // The Playlist's video area is a page of its own; the one below rests.
            self.playlist_pointer(p, None);
            self.update_cursor();
            return;
        }
        if over_ui || self.pointer_captured_by_ui || self.is_locked() {
            self.leave_page();
        } else if let Some(view) = self.active_view() {
            let pos = p - self.page_rect().origin;
            let modifiers = input::engine_modifiers(self.modifiers);
            self.engine.send_input(view, &InputEvent::MouseMove { pos, modifiers });
            self.pointer_on_page = true;
        }
        self.update_cursor();
    }

    fn leave_page(&mut self) {
        if self.pointer_on_page {
            self.pointer_on_page = false;
            if let Some(view) = self.active_view() {
                let modifiers = input::engine_modifiers(self.modifiers);
                self.engine.send_input(view, &InputEvent::MouseLeave { modifiers });
            }
        }
    }

    fn update_cursor(&self) {
        if let Some(icon) = self.pointer.and_then(|p| self.resize_cursor_at(p)) {
            self.window.set_cursor_visible(true);
            self.window.set_cursor(icon);
            return;
        }
        if let Some(icon) = self.kit_cursor() {
            self.window.set_cursor_visible(true);
            self.window.set_cursor(icon);
            return;
        }
        let popup_cursor = self.ext_popup_cursor();
        let icon = match self.ui.cursor() {
            _ if popup_cursor.is_some() => popup_cursor.and_then(input::cursor_icon),
            Some(UiCursor::Pointer) => Some(winit::window::CursorIcon::Pointer),
            Some(UiCursor::Text) => Some(winit::window::CursorIcon::Text),
            Some(UiCursor::Default) => Some(winit::window::CursorIcon::Default),
            // Fullscreen video: the pointer hides with the controls.
            None if self.player.mode() == PlayerMode::Fullscreen && !self.player.is_shown() => None,
            None => input::cursor_icon(self.page_cursor),
        };
        self.window.set_cursor_visible(icon.is_some());
        if let Some(icon) = icon {
            self.window.set_cursor(icon);
        }
    }

    /// Connects the drag-out source on the first frame (Wayland needs to listen to the pointer
    /// from before a drag starts, to know the serial of its press).
    fn connect_drag_out(&mut self) {
        /// A failed connection (the compositor was not ready, no seat yet) is tried again a few times.
        const MAX_TRIES: u8 = 5;
        const RETRY_AFTER: Duration = Duration::from_secs(2);
        let wanted = self.config.downloads.drag_out;
        if self.drag_out.is_some() || self.drag_out_tries >= MAX_TRIES || !wanted {
            return;
        }
        if self.drag_out_tried_at.is_some_and(|at| at.elapsed() < RETRY_AFTER) {
            return;
        }
        self.drag_out_tries += 1;
        self.drag_out_tried_at = Some(Instant::now());
        self.drag_out = DragOut::connect(&self.window, self.drag_waker.clone());
        if self.drag_out.is_none() {
            tracing::debug!(
                tries = self.drag_out_tries,
                "dragging out of the window is not available (yet) on this display server"
            );
        }
    }

    /// Lets go of whatever the pointer holds in the UI (a slider drag, a held button)
    /// without a click: the button-up got lost (focus lost, Esc, view closed, fullscreen left).
    fn release_pointer_holds(&mut self) {
        if !self.ui.is_holding() || self.tab_drag.is_dragging() {
            return;
        }
        let events = self.ui.end_interaction();
        self.pointer_captured_by_ui = false;
        self.tab_drag.release_press();
        self.handle_ui_events(events);
    }

    fn mouse_button(&mut self, state: ElementState, button: winit::event::MouseButton) {
        let pressed = state.is_pressed();
        let Some(p) = self.pointer else {
            // A button-up without a known pointer (it left the window while held).
            if !pressed && button == winit::event::MouseButton::Left {
                self.release_pointer_holds();
            }
            return;
        };
        let view = self.active_view();
        // The window's edges (resize) come before everything else; the toolbar's free space is
        // checked once menus and popovers had their say (below).
        if pressed
            && button == winit::event::MouseButton::Left
            && self.custom_frame()
            && self.resize_edge_at(p).is_some()
            && self.frame_press(button, p)
        {
            return;
        }
        match button {
            winit::event::MouseButton::Back if pressed => return self.run(Action::Back),
            winit::event::MouseButton::Forward if pressed => return self.run(Action::Forward),
            _ => {}
        }
        if self.shot.phase() == ShotPhase::Select && !self.shot.toolbar_contains(&self.ui, p) {
            let left = button == winit::event::MouseButton::Left;
            if left && pressed && self.page_rect().contains(p) {
                self.shot.pointer_down(p);
            } else if left && !pressed {
                let min = self.config.screenshot.min_selection;
                if let Some(rect) = self.shot.pointer_up(p, min) {
                    self.shot_selected(rect);
                }
            }
            return;
        }
        let page_button = match button {
            winit::event::MouseButton::Left => MouseButton::Left,
            winit::event::MouseButton::Middle => MouseButton::Middle,
            winit::event::MouseButton::Right => MouseButton::Right,
            _ => return,
        };

        if pressed && self.ext_popup_open() && !self.ext_popup_owns(p) {
            // A click outside only dismisses the extension popup (and the list beside it, which
            // has its own check below).
            self.close_extension_popup();
            if !self.popover_open(PopoverKind::Extensions) {
                return;
            }
        }
        if self.ext_popup_open() && self.ext_popup_button(p, button, pressed) {
            return;
        }
        if pressed && self.select_list.is_open() && !self.select_list.contains(&self.ui, p) {
            // A click outside only dismisses the page's `<select>` list.
            self.close_web_select();
            return;
        }
        if pressed && self.dropdown.is_open() && !self.dropdown.contains(&self.ui, p) {
            // A click outside only dismisses the dropdown list.
            self.dropdown.close(&mut self.ui);
            return;
        }
        // The Playlist page covers the toolbar row: its free header space moves the window
        // (a double click maximizes), unless a kit menu or popover is open over it.
        if pressed
            && matches!(button, winit::event::MouseButton::Left | winit::event::MouseButton::Right)
            && self.playlist_page_drag_at(p)
            && self.frame_press(button, p)
        {
            return;
        }
        // The kit's widgets (a press outside an open kit menu closes it: `KitHost::press_outside`) (above the bars and the page, below the old popovers checked above).
        if self.kit_button(button, pressed, p) {
            self.update_cursor();
            return;
        }
        // Right and middle clicks on tabs and bookmarks (never a tab drag: that is the left
        // button's).
        if pressed && button != winit::event::MouseButton::Left && self.secondary_click(button, p) {
            return;
        }
        // A right click on the toolbar row's free space: its menu (Customize Toolbar, Show
        // Hidden Buttons), as in Safari.
        if pressed
            && button == winit::event::MouseButton::Right
            && !self.is_locked()
            && self.chrome.kit_slot(&self.ui, crate::chrome::KitSlot::Toolbar).is_some_and(|s| s.contains(p))
        {
            self.open_registry_menu(crate::context_registry::Target::ToolbarBar, p);
            return;
        }
        // A right click on the tab bar's free space: New Tab, New Private Tab.
        if pressed
            && button == winit::event::MouseButton::Right
            && !self.is_locked()
            && self.config.layout.tab_bar == axion_config::TabBarStyle::Separate
            && self.chrome.kit_slot(&self.ui, crate::chrome::KitSlot::TabBar).is_some_and(|s| s.contains(p))
        {
            self.open_registry_menu(crate::context_registry::Target::TabBar, p);
            return;
        }
        // Free toolbar space: a drag moves the window, a double click maximizes it, a right
        // click elsewhere opens the system window menu (custom decorations).
        if pressed
            && matches!(button, winit::event::MouseButton::Left | winit::event::MouseButton::Right)
            && self.frame_press(button, p)
        {
            return;
        }
        // A left button-up always reaches the UI: a slider/button held in the fullscreen player
        // is let go wherever the pointer is.
        let left_up = button == winit::event::MouseButton::Left && !pressed;
        if self.playlist_open() && !left_up && self.playlist_pointer(p, Some((button, pressed))) {
            return;
        }
        if button == winit::event::MouseButton::Left {
            if pressed {
                let (consumed, events) = self.ui.handle(UiInput::PointerDown);
                self.pointer_captured_by_ui = consumed;
                self.handle_ui_events(events);
                // A press on a tab may become a drag of it (not while editing the address).
                let item = self.ui.pressed_action().and_then(|n| self.chrome.tab_item(n));
                if let Some(item) = item
                    && !self.address_editing()
                    && !self.is_locked()
                {
                    self.tab_drag.press(item, p);
                }
                if consumed {
                    return;
                }
            } else if self.tab_drag.is_dragging() {
                self.pointer_captured_by_ui = false;
                let dropped = self.tab_drag.finish(&mut self.ui);
                // The UI's press was cancelled when the drag began: no click comes of this.
                let _ = self.ui.handle(UiInput::PointerUp);
                if let Some(dropped) = dropped {
                    self.tab_dropped(dropped.item.view, dropped.item.private, dropped.target);
                }
                return;
            } else {
                self.tab_drag.release_press();
                let captured = std::mem::take(&mut self.pointer_captured_by_ui);
                let (_, events) = self.ui.handle(UiInput::PointerUp);
                self.handle_ui_events(events);
                if captured {
                    return;
                }
            }
        } else if self.ui.covers(p) {
            return;
        }

        let Some(view) = view else { return };
        if !self.page_rect().contains(p) && pressed || self.is_locked() {
            return;
        }
        if pressed && self.chrome.dismiss_overlay() {
            // The first click on the page just closes the floating sidebar.
            self.update_layout();
            return;
        }
        let click_count = if pressed { self.clicks.press(button, p) } else { self.clicks.current() };
        if pressed {
            self.engine.set_focus(view, true);
        }
        let pos = p - self.page_rect().origin;
        let modifiers = input::engine_modifiers(self.modifiers);
        self.engine.send_input(
            view,
            &InputEvent::MouseButton { pos, button: page_button, pressed, click_count, modifiers },
        );
    }

    /// Returns `true` if the browser should quit.
    fn keyboard(&mut self, event: &winit::event::KeyEvent) -> bool {
        let pressed = event.state.is_pressed();
        if pressed {
            self.tooltip.cancel(&mut self.ui);
            if input::key(event) == Some(Key::Named("Escape".into())) {
                // Esc ends a held drag (slider, button) before it does anything else.
                self.release_pointer_holds();
                // Esc in the address field also stops a page that is still loading.
                if self.address_editing() {
                    self.escape_stops_loading();
                }
            }
        }
        if self.settings_capture(event) {
            return false;
        }
        // Customize Toolbar: Esc, the arrows, Delete, Return and Tab are the edit mode's.
        if pressed
            && self.toolbar_editing()
            && let Some(chord) = input::chord(event, self.modifiers)
            && self.toolbar_edit_key(&chord)
        {
            return false;
        }
        if self.kit_keyboard(event) {
            return false;
        }
        if pressed && self.select_list.is_open() && self.web_select_key(event) {
            return false;
        }
        if pressed && self.autofill_key(event) {
            return false;
        }
        if pressed && self.dropdown.is_open() {
            match input::key(event) {
                Some(Key::Named(name)) if name == "Escape" => {
                    self.dropdown.close(&mut self.ui);
                    return false;
                }
                Some(Key::Named(name)) if name == "Up" || name == "Down" => {
                    self.dropdown.move_highlight(&mut self.ui, if name == "Up" { -1 } else { 1 });
                    return false;
                }
                Some(Key::Named(name)) if name == "Enter" => {
                    self.dropdown.close(&mut self.ui);
                    return false;
                }
                _ => {}
            }
        }
        // Escape closes what is on top first: the extensions list lies above the popup.
        if pressed
            && self.ext_popup_open()
            && !self.popover_open(PopoverKind::Extensions)
            && input::key(event) == Some(Key::Named("Escape".into()))
        {
            self.close_extension_popup();
            return false;
        }
        // Escape closes Find on Page wherever the focus is (the page after a click on it too).
        if pressed && self.find.is_open() && input::key(event) == Some(Key::Named("Escape".into())) {
            self.close_find();
            return false;
        }
        if pressed
            && self.playlist_open()
            && self.ui.focused().is_none()
            && input::key(event) == Some(Key::Named("Escape".into()))
            && self.playlist_escape()
        {
            return false;
        }
        if pressed
            && self.start_shown()
            && input::key(event) == Some(Key::Named("Escape".into()))
            && self.ui.focused().is_none()
            && self.start_escape()
        {
            return false;
        }
        if pressed && self.tab_drag.is_dragging() && input::key(event) == Some(Key::Named("Escape".into())) {
            self.tab_drag.cancel(&mut self.ui);
            self.tabs_changed = true;
            return false;
        }
        if pressed
            && input::key(event) == Some(Key::Named("Escape".into()))
            && let Some(drag) = self.sidebar_drag.take()
        {
            // The tab stays where it was; the kit's release that follows is no drop.
            self.bar_drag_out = Some(drag.view);
            self.tabs_changed = true;
            return false;
        }
        if pressed
            && input::key(event) == Some(Key::Named("Escape".into()))
            && let Some(drag) = self.bar_drag.take()
        {
            // The tab goes back; the kit's release that follows is no drop.
            self.bar_drag_out = Some(drag.view);
            self.bar_settling = Some((drag.view, true));
            self.tabs_changed = true;
            return false;
        }
        if pressed
            && self.popover_open(PopoverKind::PageMenu)
            && input::key(event) == Some(Key::Named("Escape".into()))
        {
            self.close_popover(PopoverKind::PageMenu);
            return false;
        }
        // The overview: Escape clears its search, then leaves it.
        if pressed && input::key(event) == Some(Key::Named("Escape".into())) && self.overview_escape() {
            return false;
        }
        if pressed && input::key(event) == Some(Key::Named("Escape".into())) && self.shot.is_active() {
            self.close_screenshot();
            return false;
        }
        if pressed
            && self.popover_open(PopoverKind::Extensions)
            && input::key(event) == Some(Key::Named("Escape".into()))
        {
            self.close_popover(PopoverKind::Extensions);
            return false;
        }
        if pressed && input::key(event) == Some(Key::Named("Escape".into())) && self.downloads_escape() {
            return false;
        }
        if pressed && input::key(event) == Some(Key::Named("Escape".into())) && self.permissions_escape() {
            return false;
        }
        // Esc closes the kit's open popover (while the keyboard is the page's or nobody's).
        if pressed && self.any_popover_open() && input::key(event) == Some(Key::Named("Escape".into())) {
            self.close_popovers();
            return false;
        }
        if pressed
            && self.chrome.presentation()
            && !self.chrome.page_fullscreen()
            && self.ui.focused().is_none()
            && input::key(event) == Some(Key::Named("Escape".into()))
        {
            self.set_presentation(false);
            return false;
        }
        if pressed && self.playlist.fullscreen && input::key(event) == Some(Key::Named("Escape".into())) {
            self.playlist_set_fullscreen(false);
            return false;
        }
        // Esc (or what the keymap gives "exit fullscreen") always leaves a page's fullscreen,
        // whatever the page does or which page is shown now; a menu of the player's open over
        // it closes first.
        if pressed
            && self.page_fs.active()
            && !self.kit.ui_ref().light_dismiss_open()
            && (input::key(event) == Some(Key::Named("Escape".into()))
                || input::chord(event, self.modifiers)
                    .is_some_and(|c| self.keymap.action_for(&c) == Some(Action::MediaExitFullscreen)))
        {
            if let Some((view, command)) = self.player.key_command(Action::MediaExitFullscreen, &self.config)
                && Some(view) == self.page_fs.owner()
            {
                self.media_command(view, &command);
            }
            self.page_fullscreen_event(page_fullscreen::Event::Leave);
            return false;
        }
        // The Menu key and Shift+F10: the context menu of what the pointer is over (else the key
        // goes on to the page, which has its own).
        if pressed
            && let Some(chord) = input::chord(event, self.modifiers)
            && self.keymap.action_for(&chord) == Some(Action::ContextMenu)
            && self.open_menu_from_keyboard()
        {
            return false;
        }
        if pressed
            && let Some(chord) = input::chord(event, self.modifiers)
            && let Some(action) = self.keymap.action_for_key(&chord, input::us_char(event))
            && action != Action::ContextMenu
            // Media keys (Space, arrows…) are ours only while a video is fullscreen.
            && (!action.is_media()
                || (self.player.mode() == PlayerMode::Fullscreen || self.playlist_open())
                    && self.ui.focused().is_none())
            // Pasting into the page is ours only where its engine can't reach the clipboard;
            // fields of the chrome paste by themselves.
            && (!matches!(action, Action::Paste | Action::PastePlainText)
                || self.ui.focused().is_none() && !self.engine.has_system_clipboard())
        {
            if action == Action::Quit {
                self.quit_app = true;
                return true;
            }
            self.run(action);
            return false;
        }

        if self.overview.is_open() && self.ui.focused().is_none() {
            // The overview owns the keyboard: Escape leaves it, typing searches, nothing
            // reaches the page.
            if pressed && input::key(event) == Some(Key::Named("Escape".into())) {
                self.overview_escape();
            } else {
                self.overview_type(event);
            }
            return false;
        }

        if self.start_key(event) {
            return false;
        }
        if self.ui.focused().is_some() {
            if pressed {
                if let Some(key) = input::key(event) {
                    let is_text = matches!(key, Key::Char(_)) && !self.modifiers.ctrl && !self.modifiers.logo;
                    if !is_text {
                        let (_, events) = self.ui.handle(UiInput::Key { key, modifiers: self.modifiers });
                        self.handle_ui_events(events);
                    }
                }
                if !self.modifiers.ctrl
                    && !self.modifiers.logo
                    && let Some(text) = event.text.as_ref().filter(|t| !t.chars().all(char::is_control))
                {
                    let (_, events) = self.ui.handle(UiInput::Text(text.to_string()));
                    self.handle_ui_events(events);
                }
            }
            return false;
        }

        // A locked page gets no keys; an open extension popup gets them instead of the page.
        if let Some(view) = self.key_view().filter(|_| !self.is_locked()) {
            for key in input::page_key_events(event, self.modifiers) {
                self.engine.send_input(view, &key);
            }
        }
        false
    }

    /// The tab whose row or segment is pressed (a drag candidate).
    fn tab_drag_tab(&self) -> Option<ViewId> {
        self.ui.pressed_action().and_then(|n| self.chrome.tab_item(n)).map(|i| i.view)
    }

    // ---- drawing ----

    fn redraw(&mut self) -> Result<()> {
        let started = Instant::now();
        if self.paced_until().is_some_and(|due| due > started) {
            // Too soon after this window's last frame (several windows in the loop): drawn
            // when due (`redraw_at`), so its swapchain wait never holds the other windows up.
            return Ok(());
        }
        let (presented, skipped) = (self.frames_presented, self.frames_skipped);
        let result = self.redraw_frame();
        if self.frames_presented != presented {
            self.last_frame_at = self.acquired_at.or(Some(started));
        }
        if self.frames_presented > 0 {
            crate::desktop_icon::mark_first_frame();
            crate::logging::startup_done();
        }
        if let Some(log) = &mut self.perf_log {
            let mut times = self.frame_times;
            times.total = ms_since(started);
            let outcome = if self.frames_presented != presented {
                FrameOutcome::Presented
            } else if self.frames_skipped != skipped {
                FrameOutcome::Skipped
            } else {
                FrameOutcome::NoImage
            };
            log.frame(times, outcome);
        }
        let serial = self.active_view().and_then(|v| self.engine.frame(v)).map_or(0, |f| f.serial);
        self.frame_stats.record(started.elapsed(), serial);
        // Resize events are applied inside the frame (`apply_window_size`).
        self.frame_times.total = ms_since(started);
        result?;
        self.bench_frame()
    }

    /// The window's newest size from its `Resized` events since the last frame.
    fn apply_window_size(&mut self) {
        let Some(size) = self.pending_window_size.take() else { return };
        let started = Instant::now();
        if (size.width, size.height) != (self.surface_config.width, self.surface_config.height) {
            self.resize_counters.configures += 1;
            self.surface_config.width = size.width;
            self.surface_config.height = size.height;
            self.surface.configure(&self.device, &self.surface_config);
        }
        self.frame_times.configure += ms_since(started);
        let laid = Instant::now();
        self.update_layout();
        self.frame_times.layout += ms_since(laid);
        self.sync_frame_rate();
        self.frame_times.resize_events += ms_since(started);
    }

    /// The shown page gets the window's sizes one at a time (see `window_resize`), the
    /// background tabs once the window has been still for `layout.background_resize_delay`.
    fn pace_page_resizes(&mut self, now: Instant) {
        let wait = Duration::from_secs_f32(self.config.layout.window_resize_wait.max(0.0));
        if let Some(view) = self.paced_view {
            if let Some(frame) = self.engine.frame(view) {
                self.page_pacer.frame(frame.texture.width(), frame.texture.height());
            }
            if Some(view) == self.display_view()
                && let Some(size) = self.page_pacer.poll(now, wait)
            {
                self.engine.resize(view, size);
            }
        }
        if self.background_resize.take_due(now) {
            let size = self.view_size();
            let views: Vec<ViewId> = self.tabs.all().iter().map(|t| t.view).collect();
            for view in views {
                if Some(view) != self.paced_view {
                    let size =
                        if self.responsive.contains_key(&view) { self.view_size_for(view) } else { size };
                    self.engine.resize(view, size);
                }
            }
        }
    }

    /// Gives the shown view `size`, paced (see `pace_page_resizes`).
    fn resize_shown_view(&mut self, view: ViewId, size: ViewSize) {
        if self.paced_view != Some(view) {
            self.paced_view = Some(view);
            self.page_pacer.reset();
        }
        let wait = Duration::from_secs_f32(self.config.layout.window_resize_wait.max(0.0));
        if let Some(size) = self.page_pacer.request(size, Instant::now(), wait) {
            self.engine.resize(view, size);
        }
    }

    fn redraw_frame(&mut self) -> Result<()> {
        self.apply_window_size();
        if self.logical_size() != self.layout_size {
            let _op = crate::stall::op("frame: layout");
            let started = Instant::now();
            self.update_layout();
            self.frame_times.layout += ms_since(started);
        }
        if self.sync_tab_options() {
            self.tabs_changed = true;
        }
        self.verify_selection();
        if std::mem::take(&mut self.tabs_changed) {
            self.publish_open_tabs();
            self.update_now_playing();
            let normal_count = if self.private_mode { self.parked.len() } else { self.tabs.len() };
            self.chrome.set_normal_count(normal_count);
            self.chrome.sync_tabs(&mut self.ui, &self.tabs, &self.parked, &self.favicons);
            // The speaker shows for sound, a muted tab, or a player with something to choose.
            let audio = self.tabs.active().map_or((false, false), |t| (t.playing_media, t.muted));
            let offers = self.tab_media_offers();
            self.toolbar_ui.audio = (audio.0 || offers || audio.1).then_some(audio.1);
            if !(audio.0 || audio.1 || offers) {
                self.close_popover(PopoverKind::Volume);
            }
            let capture = self.tabs.active().map(|t| t.capture).unwrap_or_default();
            self.toolbar_ui.capture = crate::permission_prompt::capture_icon(capture);
            let level = self.tabs.active().map(|t| self.shields.level(&t.url));
            self.toolbar_ui.shield_active = level.is_some_and(|l| l != Level::Off);
            self.update_network_chip();
            // A locked private tab's title stays out of the window title too.
            let title =
                self.tabs.active().filter(|_| !self.is_locked()).map(|t| t.label()).unwrap_or_default();
            self.window.set_title(
                if title.is_empty() { "Axion".to_owned() } else { format!("Axion - {title}") }.as_str(),
            );
        }
        // The start page's bookmark tiles read the bookmarks again, in every window of the
        // process (a change made here bumps the process's generation).
        if std::mem::take(&mut self.bookmarks_changed) {
            let generation = &self.process.bookmarks_generation;
            generation.set(generation.get().wrapping_add(1));
        }
        if self.bookmarks_seen != self.process.bookmarks_generation.get() {
            self.bookmarks_seen = self.process.bookmarks_generation.get();
            self.start_ui.stale = true;
        }
        let now = Instant::now();
        if self.fullscreen_reveal_at.take_if(|at| now >= *at).is_some() {
            let at_edge = self.pointer.is_some_and(|p| p.y <= self.config.layout.fullscreen_reveal_edge);
            if at_edge && self.fullscreen_reveal_wanted() {
                self.chrome.set_fullscreen_reveal(true);
            }
        }
        // Typing an address in F11 fullscreen (Ctrl+L): the bar comes to the field.
        if self.address_editing() && !self.chrome.fullscreen_revealed() && self.fullscreen_reveal_wanted() {
            self.chrome.set_fullscreen_reveal(true);
        } else if self.chrome.fullscreen_revealed()
            && let Some(p) = self.pointer
        {
            // Done with the field or a menu while the pointer is elsewhere: they go again.
            self.fullscreen_reveal_pointer(p);
        }
        if self.close_burst > 0 {
            self.close_burst -= 1;
            self.run(Action::CloseTab);
        }
        if self.overview_flips.first().is_some_and(|at| now >= *at) {
            self.overview_flips.remove(0);
            self.toggle_overview();
        }
        if self.overview_at.is_some_and(|at| now >= at) {
            self.overview_at = None;
            self.open_overview();
        }
        if let Some((_, list)) = self.open_at.take_if(|(at, _)| now >= *at) {
            // Several steps ("a,b") run one after another, a moment apart.
            let (what, rest) = list.split_once(',').unwrap_or((list.as_str(), ""));
            if !rest.is_empty() {
                self.open_at = Some((now + OPEN_STEP_INTERVAL, rest.to_owned()));
            }
            match what {
                "menu" => self.open_page_menu(),
                // Test aid: cookies for the website data sheet (domain cookies, subdomains).
                "seed-cookies" => {
                    let cookie = |name: &str, domain: &str| axion_engine::CookieData {
                        name: name.into(),
                        value: "1".into(),
                        domain: domain.into(),
                        path: "/".into(),
                        expires: Some(unix_now() + 86_400),
                        ..Default::default()
                    };
                    let list = [
                        cookie("a", ".google.com"),
                        cookie("b", ".google.com"),
                        cookie("c", "accounts.google.com"),
                        cookie("d", ".accounts.google.com"),
                        cookie("e", "a.gemini.com"),
                        cookie("f", "21st.dev"),
                        cookie("g", ".www.example.org"),
                    ];
                    self.engine.set_cookies(false, &list);
                    self.engine.request_site_data();
                }
                // Capture aids for printing and screenshots: open the print dialog, save the PDF
                // with its current choices, start the screenshot tool, a scripted selection,
                // and the three captures.
                "print" => self.run(Action::Print),
                "print-save" => self.print_save(),
                "print-landscape" => {
                    self.config.print.landscape = true;
                    self.kit.invalidate();
                }
                "screenshot" => self.run(Action::Screenshot),
                "screenshot-select" => {
                    let page = self.page_rect();
                    self.shot.test_selection(Rect::new(
                        page.origin.x + page.size.x * 0.2,
                        page.origin.y + page.size.y * 0.25,
                        page.size.x * 0.5,
                        page.size.y * 0.4,
                    ));
                }
                "screenshot-region" => {
                    let page = self.page_rect();
                    self.shot_selected(Rect::new(
                        page.origin.x + page.size.x * 0.2,
                        page.origin.y + page.size.y * 0.25,
                        page.size.x * 0.5,
                        page.size.y * 0.4,
                    ));
                }
                "screenshot-visible" => {
                    self.shot_click(crate::screenshot::MODE_VISIBLE);
                }
                "screenshot-full" => {
                    self.shot_click(crate::screenshot::MODE_FULL);
                }
                // Capture aids: the developer tools (again: back out of them), on the Console,
                // the page source, and closing the shown tab.
                "devtools" => self.run(Action::DevTools),
                "devtools-console" => self.run(Action::DevToolsConsole),
                "view-source" => self.run(Action::ViewSource),
                // Capture aid: Responsive Design Mode for the shown tab
                // (`responsive:preset=pixel-8+scale=50+rotate`, see `responsive_open_aid`).
                "responsive" => self.run(Action::ToggleResponsiveMode),
                spec if spec.starts_with("responsive:") => {
                    self.responsive_open_aid(&spec["responsive:".len()..])
                }
                "close-tab" => self.run(Action::CloseTab),
                // Capture aid: reload the shown page (emulation that only applies to a new document).
                "reload" => self.run(Action::Reload),
                // Capture aids for the close animation: close tab N (0-based) without the
                // active-tab rules, close the shown tab N times on consecutive frames, put the
                // pointer at X:Y (on a tab: the widths stay held), and close card N of the
                // overview (opening it first).
                at if at.starts_with("close-tab-at:") => {
                    if let Ok(i) = at["close-tab-at:".len()..].parse::<usize>() {
                        self.close_tab(i);
                    }
                }
                burst if burst.starts_with("close-burst:") => {
                    self.close_burst = burst["close-burst:".len()..].parse().unwrap_or(0);
                }
                // Capture aid: the link bubble for URL, as if the pointer rested on that link.
                link if link.starts_with("link-hover:") => {
                    if let Some(view) = self.active_view() {
                        let url = link["link-hover:".len()..].to_owned();
                        self.link_preview.set_hover(&self.config, view, Some(url));
                    }
                }
                // … and "link-hover-at:X:Y:URL" with the pointer at X:Y too (the bubble keeps
                // clear of it).
                link if link.starts_with("link-hover-at:") => {
                    let mut parts = link["link-hover-at:".len()..].splitn(3, ':');
                    if let (Some(x), Some(y), Some(url), Some(view)) =
                        (parts.next(), parts.next(), parts.next(), self.active_view())
                        && let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>())
                    {
                        self.pointer_moved(Vec2::new(x, y));
                        self.link_preview.set_hover(&self.config, view, Some(url.to_owned()));
                    }
                }
                at if at.starts_with("pointer:") => {
                    if let Some((x, y)) = at["pointer:".len()..].split_once(':')
                        && let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>())
                    {
                        self.pointer_moved(Vec2::new(x, y));
                    }
                }
                aid if (aid.starts_with("start-")
                    || aid.starts_with("home-time:")
                    || aid.starts_with("wallpaper:"))
                    && self.start_aid(aid) => {}
                "back" => self.run(Action::Back),
                "overview-open" => self.open_overview(),
                // Capture aids: leave the overview into the shown tab / into card N.
                "overview-done" => self.toggle_overview(),
                flip if flip.starts_with("overview-flip:") => {
                    // Opens now; each number is the milliseconds since the one before at which
                    // it toggles again.
                    self.open_overview();
                    let mut at = now;
                    for ms in flip["overview-flip:".len()..].split(':').filter_map(|m| m.parse::<u64>().ok())
                    {
                        at += Duration::from_millis(ms);
                        self.overview_flips.push(at);
                    }
                }
                select if select.starts_with("overview-select:") => {
                    let n = select["overview-select:".len()..].parse::<usize>().ok();
                    let card = self.kit_view.as_ref().zip(n).and_then(|(v, i)| v.overview.cards.get(i));
                    let view = card.map(|c| c.view);
                    self.close_overview_into(view);
                }
                // Capture aids: the page menu with its zoom submenu open, a zoom step in it,
                // and closing every popup at once (mid-animation with --lead / frame sequences).
                "zoom-menu" | "page-menu" => self.open_popover(PopoverKind::PageMenu),
                // Capture aid: pretends a setting waits for a restart (raises the restart notice).
                "restart-pending" => {
                    self.hardware_status.borrow_mut().startup.video_decoding =
                        !self.config.media.hardware_decoding;
                    self.settings.invalidate();
                }
                "zoom-in" => self.menu_action(MenuAction::ZoomIn),
                // Capture aids: a zoom step as the shortcut does it, and the command palette
                // (with "palette:TEXT": TEXT typed into it).
                "zoom-step" => self.run(Action::ZoomIn),
                "palette" => self.open_palette(),
                // Capture aids for Search Everything: the panel, and with "search-palette:TEXT" TEXT typed into it.
                "search-palette" => self.open_search_panel(),
                typed if typed.starts_with("search-palette:") => {
                    self.open_search_panel();
                    self.search_panel_text(&typed["search-palette:".len()..]);
                }
                // Test aid: opens the panel's row N ("search-pick:N"), as a click on it does.
                pick if pick.starts_with("search-pick:") => {
                    let row = pick["search-pick:".len()..].parse::<usize>().ok();
                    let rows: Vec<String> = self
                        .search_panel
                        .rows()
                        .iter()
                        .map(|r| format!("{:?} {} [{}] {} tag={}", r.kind, r.title, r.detail, r.url, r.tag))
                        .collect();
                    tracing::info!(
                        window = self.window_id().0,
                        ?row,
                        ?rows,
                        "test aid: picking a search row"
                    );
                    self.open_panel_row(row, crate::search_panel::OpenHow::Here);
                }
                // Capture aid: "suggest:QUERY" types QUERY into the address field (its suggestions show).
                typed if typed.starts_with("suggest:") => {
                    self.edit_address();
                    self.set_address_text(&typed["suggest:".len()..]);
                }
                typed if typed.starts_with("palette:") => {
                    self.open_palette();
                    let (_, events) = self.ui.handle(UiInput::Text(typed["palette:".len()..].to_owned()));
                    self.handle_ui_events(events);
                }
                "close-popups" => self.close_popups(),
                // Capture aid: closes the context menus only (a sheet under them stays open).
                "context-close" => self.context_menus.close(),
                // Capture aid: choose the open menu's row that starts with this label.
                pick if pick.starts_with("menu-pick:") => {
                    self.menu_pick_for_test(&pick["menu-pick:".len()..])
                }
                "shields" => self.toggle_shields_popover(),
                "page-info" => self.toggle_page_info(),
                what if what.starts_with("dialog-") => self.open_dialog_for_test(what),
                // Test aids: answer the permission prompt, open the recording indicator's
                // popover and stop everything the tab records.
                answer if answer.starts_with("permission-") => self.answer_permission_for_test(answer),
                "capture-popover" => self.toggle_capture_popover(),
                "capture-stop" => self.capture_action(crate::permission_prompt::CaptureAction::StopAll),
                // Test aid: load "navigate:URL" in the shown tab (after "private": a private one).
                url if url.starts_with("navigate:") => self.navigate_to(url["navigate:".len()..].to_owned()),
                "history" => self.show_list(crate::list_sheet::SheetKind::History),
                "downloads" | "downloads-panel" => self.show_all_downloads(),
                "history-panel" => self.show_panel(Panel::History),
                "seed-lists" if std::env::var_os("AXION_PROFILE_DIR").is_some() => self.seed_lists_for_test(),
                "seed-search" if std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.seed_search_for_test()
                }
                // Test aids for the list sheets: "seed-history:N" adds N history rows over 90 days
                // (needs AXION_PROFILE_DIR), "sheet-scroll:PX" scrolls the open sheet, "sheet-stats"
                // logs its widget count and the time a layout and a rebuild take.
                n if n.starts_with("seed-history:") && std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.seed_history_for_test(&n["seed-history:".len()..]);
                }
                px if px.starts_with("sheet-scroll:") => {
                    self.sheet_scroll_for_test(&px["sheet-scroll:".len()..])
                }
                "sheet-stats" => self.sheet_stats_for_test(),
                // Capture aids: the History sheet's clear form, and the pointer resting on
                // suggestion row N ("suggest-hover:N").
                "history-clear" => {
                    // Opens the History sheet first (it drops any clear form while opening).
                    if !self.history_sheet.is_open() {
                        self.open_list_sheet(crate::list_sheet::SheetKind::History);
                    }
                    self.history_clear = Some(screens::history::ClearForm::default());
                }
                row if row.starts_with("suggest-hover:") => {
                    let n = row["suggest-hover:".len()..].trim().parse::<usize>().unwrap_or(0);
                    let key = axion_kit::Ui::<screens::Msg>::key_for("toolbar/content/address/suggestions")
                        .child(&("row", n));
                    if let Some(r) = self.kit.ui_ref().rect_of(key) {
                        self.kit.pointer_moved(Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0), true);
                        self.kit.invalidate();
                    }
                }
                // Real pointer clicks with Shift or Ctrl held ("shift-click-action:N"), Ctrl+A
                // and the Delete key in the open list sheet.
                id if id.starts_with("shift-click-action:") => {
                    self.modifiers.shift = true;
                    self.click_action_for_test(&id["shift-click-action:".len()..], false);
                    self.modifiers.shift = false;
                }
                id if id.starts_with("ctrl-click-action:") => {
                    self.modifiers.ctrl = true;
                    self.click_action_for_test(&id["ctrl-click-action:".len()..], false);
                    self.modifiers.ctrl = false;
                }
                "sheet-select-all" => self.sheet_select_all(),
                "sheet-delete-key" => self.delete_sheet_selection(),
                // Capture aid: right click at X,Y as a real pointer event ("context:XxY").
                at if at.starts_with("context:") => self.context_click_for_test(&at["context:".len()..]),
                // Capture aids: a real left or right click on the button with this action id.
                id if id.starts_with("click-action:") => {
                    self.click_action_for_test(&id["click-action:".len()..], false);
                }
                id if id.starts_with("context-action:") => {
                    self.click_action_for_test(&id["context-action:".len()..], true);
                }
                "downloads-popover" => self.toggle_downloads_popover(),
                // Test aids for the Playlist: "playlist-add" / "playlist-add-download" add the
                // shown tab's first video (and download it), "playlist-status" logs the items.
                aid if matches!(aid, "playlist-add" | "playlist-add-download" | "playlist-status")
                    || aid.starts_with("playlist-start")
                    || aid.starts_with("playlist-state:") =>
                {
                    self.playlist_aid(aid);
                }
                // Capture aids for the downloads list (`browser/screens/downloads.rs`).
                n if n.starts_with("seed-downloads") && std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.seed_downloads_for_test(n.strip_prefix("seed-downloads:").unwrap_or("0"));
                }
                "downloads-confirm" => self.confirm_first_download_for_test(),
                // Capture aids: the extensions popover, and the details of the first extension.
                "extensions-popover" => self.toggle_extensions_popover(),
                // Test aids: the first extension's popup, a real pointer click or typing in it.
                aid if aid.starts_with("ime:") => self.page_ime_aid(aid),
                aid if aid.starts_with("extension-popup") || aid.starts_with("ext-") => {
                    self.ext_popup_aid(aid);
                }
                "extensions-details" => {
                    self.extensions_details = self.extensions.borrow().views().first().map(|e| e.id.clone());
                    self.toggle_extensions_popover();
                }
                // Test aids: the Share button, and the sidebar list's search text
                // ("panel-search:TEXT", after "history" / "bookmarks").
                "share" => self.copy_link(),
                query if query.starts_with("panel-search:") => {
                    let field = self.chrome.panel_search_field();
                    self.ui.set_field_text(field, &query["panel-search:".len()..]);
                }
                // Capture aid: "Clear Browsing Data" with the configured choices.
                "clear-data" => self.settings_outcome(Outcome::ClearBrowsingData),
                "network-settings" => {
                    self.settings.set_category(Category::Network);
                    self.run(Action::OpenSettings);
                }
                "network-popover" => self.toggle_network_popover(),
                "circuit-popover" => self.toggle_circuit_popover(),
                "volume-popover" => self.audio_button_clicked(),
                "media-menu" => self.open_media_menu(),
                "media-menu-overlay" => self.open_media_menu_in(true),
                "data-settings" => {
                    self.settings.set_category(Category::Data);
                    self.run(Action::OpenSettings);
                }
                // Capture aid: toggle the sidebar.
                "sidebar" => self.run(Action::ToggleSidebar),
                // Capture aid: type "type:TEXT" into the address bar like the keyboard does.
                typed if typed.starts_with("type:") => {
                    self.edit_address();
                    self.set_address_text(&typed["type:".len()..]);
                    self.autocomplete_address();
                }
                // Capture aid: edit the address and right click it (its edit menu).
                "address-edit-menu" => {
                    self.edit_address();
                    self.ui.layout();
                    let c = self.address_frame().center();
                    self.context_click_for_test(&format!("{}x{}", c.x, c.y));
                }
                "bookmarks" => self.show_panel(Panel::Bookmarks),
                // Capture aid: "go:TEXT" commits TEXT as if typed into the address field + Enter.
                go if go.starts_with("go:") => self.navigate_from_address(&go["go:".len()..]),
                "settings" => self.run(Action::OpenSettings),
                // Test aid: flips Settings › Tabs › "Open links in the background" as its switch
                // does (multi-window checks: the other windows must follow).
                "toggle-background-links" => {
                    self.config.tabs.open_links_in_background = !self.config.tabs.open_links_in_background;
                    tracing::info!(
                        window = self.window_id().0,
                        value = self.config.tabs.open_links_in_background,
                        "test aid: changed a setting"
                    );
                    self.settings_outcome(Outcome::Changed);
                }
                // Test aid: flips Settings › Search › "Suggest from history" (with the one above:
                // two windows editing different keys at once must keep both).
                "toggle-suggest-history" => {
                    self.config.address.suggest_history = !self.config.address.suggest_history;
                    tracing::info!(
                        window = self.window_id().0,
                        value = self.config.address.suggest_history,
                        "test aid: changed a setting"
                    );
                    self.settings_outcome(Outcome::Changed);
                }
                // Test aid: this window counts as the one in front (test windows never get the
                // focus), as a `Focused` event would make it (media controls, launches).
                "front" => {
                    tracing::info!(window = self.window_id().0, "test aid: this window is the focused one");
                    self.process.views.set_front(self.window_id());
                }
                // Test aid: a pause between steps (nothing happens in it).
                "wait" => {}
                // Capture aid: the toolbar's edit mode (Customize Toolbar).
                "toolbar-edit" => self.enter_toolbar_edit(),
                // Test aid: Quit (the whole app, every window), as the menu does.
                "quit-app" => self.run(Action::Quit),
                // Capture aids for the updater: Settings › About (and checking), the install
                // asking for confirmation, and answering it.
                "about" => self.open_about(false),
                "about-check" => self.open_about(true),
                "update-install" => self.request_update_install(),
                "update-confirm" => self.update_alert_action(AlertAction::Primary),
                "update-cancel" => self.update_alert_action(AlertAction::Secondary),
                // Capture aids for the page's buttons: Cancel, Later / Close, Try again, Restart.
                "update-stop" => self.updater.borrow_mut().cancel(),
                "update-later" => {
                    self.updater.borrow_mut().defer();
                    self.refresh_about();
                }
                "update-retry" => {
                    self.updater.borrow_mut().retry(&self.config);
                    self.refresh_about();
                }
                "update-restart" => self.relaunch_for_update(),
                // Capture aids for the Playlist: its page, the Add popover, adding the page's
                // video, playing row N, a search, a row's menu, edit mode, the player's menus.
                "playlist" => self.open_playlist(),
                "playlist-popover" => self.toggle_playlist_popover(),
                // Capture aids for Reader view and translation.
                "reader" => self.toggle_reader(),
                "reader-popover" => self.capture_reader_popover(),
                "reader-translate" => self.capture_reader_translate(),
                "shields-seed" => self.capture_shields(),
                "translate" => self.translate_page_action(),
                "translate-auto" => self.capture_translate_auto(),
                "translate-popover" => self.translate_button_clicked(),
                "playlist-add" => self.run(Action::PlaylistAdd),
                "playlist-edit" => self.playlist_action(PlaylistMsg::Edit),
                "playlist-speed" => self.playlist_action(PlaylistMsg::Speed(
                    self.kit_rect_of("playlist-page/player/bottom/speed"),
                )),
                "playlist-sort-menu" => {
                    self.playlist_action(PlaylistMsg::Sort(self.kit_rect_of("playlist-page/list/head/sort")));
                }
                "playlist-add-menu" => {
                    self.playlist_action(PlaylistMsg::Add(self.kit_rect_of("playlist-page/list/head/add")));
                }
                "playlist-select-all" => self.playlist_action(PlaylistMsg::SelectAll),
                select if select.starts_with("playlist-select:") => {
                    let shown = &self.playlist_ui.shown;
                    let ids: Vec<i64> = select["playlist-select:".len()..]
                        .split('+')
                        .filter_map(|i| shown.get(i.parse::<usize>().ok()?).copied())
                        .collect();
                    for id in ids {
                        self.playlist_action(PlaylistMsg::RowSelect(id));
                    }
                }
                sort if sort.starts_with("playlist-sort:") => {
                    let sort = match &sort["playlist-sort:".len()..] {
                        "oldest" => axion_config::PlaylistSort::Oldest,
                        "manual" => axion_config::PlaylistSort::Manual,
                        _ => axion_config::PlaylistSort::Newest,
                    };
                    self.playlist_command(crate::playlist::Command::Sort(sort));
                }
                "playlist-mute" => self.playlist_action(PlaylistMsg::Mute),
                volume if volume.starts_with("playlist-volume:") => {
                    let value = volume["playlist-volume:".len()..].parse().unwrap_or(0.0);
                    self.playlist_set_volume(value);
                }
                "playlist-sleep" => {
                    self.playlist_action(PlaylistMsg::Sleep(
                        self.kit_rect_of("playlist-page/player/bottom/sleep"),
                    ));
                }
                "playlist-popout" => self.playlist_action(PlaylistMsg::Fullscreen),
                "playlist-pip" => self.playlist_action(PlaylistMsg::PictureInPicture),
                "playlist-open-page" => self.playlist_action(PlaylistMsg::OpenPage),
                // Items saved before sources were captured: forget every captured source.
                // Capture aid: the Playlist page with a failed item (`playlist-fail:codec`); an
                // item is made up when the list is empty.
                fail if fail.starts_with("playlist-fail") => {
                    let code = fail.strip_prefix("playlist-fail:").unwrap_or("codec").to_owned();
                    self.capture_playlist_failure(&code);
                }
                "playlist-forget-source" => {
                    let ids: Vec<i64> = self.playlist.items.iter().map(|i| i.id).collect();
                    if let Some(store) = self.store.as_ref() {
                        for id in ids {
                            let _ = store.set_playlist_source(id, "");
                        }
                    }
                    self.playlist.reload(self.store.as_ref(), &self.config);
                }
                play if play.starts_with("playlist-play:") => {
                    if let Some(id) = play["playlist-play:".len()..]
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| self.playlist_ui.shown.get(i).copied())
                    {
                        self.playlist_play(id);
                    }
                }
                menu if menu.starts_with("playlist-menu:") => {
                    if let Some(&id) = menu["playlist-menu:".len()..]
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| self.playlist_ui.shown.get(i))
                    {
                        let at = self.kit_rect_of("playlist-page/list");
                        self.playlist_action(PlaylistMsg::RowMenu(
                            id,
                            [at.x + at.w / 2.0, at.y + at.h / 3.0],
                        ));
                    }
                }
                query if query.starts_with("playlist-search:") => {
                    self.playlist_ui.query = query["playlist-search:".len()..].to_owned();
                    self.playlist.dirty = true;
                }
                seed if seed.starts_with("playlist-seed:") => {
                    let n = seed["playlist-seed:".len()..].parse().unwrap_or(12);
                    self.capture_playlist_seed(n);
                }
                "playlist-download" => {
                    let ids: Vec<i64> = self.playlist.items.iter().map(|i| i.id).collect();
                    for id in ids {
                        self.playlist_command(crate::playlist::Command::Download(id));
                    }
                }
                // Capture aids: adding a background from a path ("home-background:PATH", as the
                // HTML start page sends it) and picking one ("home-select:N", 0: none).
                path if path.starts_with("home-background:") => {
                    let message = serde_json::json!({ "type": "backgroundPath", "path": &path["home-background:".len()..] });
                    if let Some(view) = self.active_view() {
                        self.internal_message(view, "home", &message.to_string());
                    }
                }
                pick if pick.starts_with("home-select:") => {
                    let index = pick["home-select:".len()..].parse::<usize>().unwrap_or(0);
                    let name = index
                        .checked_sub(1)
                        .and_then(|i| self.home.background_cards().get(i).map(|c| c.name.clone()));
                    let message =
                        serde_json::json!({ "type": "selectBackground", "name": name.unwrap_or_default() });
                    if let Some(view) = self.active_view() {
                        self.internal_message(view, "home", &message.to_string());
                    }
                }
                // Capture aids: switch the theme while running.
                "theme-dark" | "theme-light" => {
                    self.config.appearance.theme =
                        if what == "theme-dark" { ThemeMode::Dark } else { ThemeMode::Light };
                    self.apply_theme();
                }
                "next-tab" => self.run(Action::NextTab),
                // Test aid: "Open Tab in New Window" for the shown tab, as the tab's menu does it.
                "tab-new-window" => {
                    if let Some(view) = self.active_view() {
                        self.open_tab_in_new_window(view, self.private_mode);
                    }
                }
                // Debug aid: the main player logs its loading state from its frame (PageMessage log).
                "probe-media" => {
                    let target = self
                        .active_view()
                        .zip(self.active_view().and_then(|v| self.primary_player(v)).map(|p| p.id.clone()));
                    if let Some((view, id)) = target {
                        self.media_command(view, &axion_media::Command::new(&id, axion_media::Action::Probe));
                    }
                }
                // Capture aid: press at window position X1:Y1 and drag to X2:Y2 without releasing
                // ("drag:X1:Y1:X2:Y2", logical px) - shows held controls.
                drag if drag.starts_with("drag:") => {
                    let n: Vec<f32> = drag.split(':').skip(1).filter_map(|v| v.parse().ok()).collect();
                    if let [x1, y1, x2, y2] = n[..] {
                        let (_, _) = self.ui.handle(UiInput::PointerMove(Vec2::new(x1, y1)));
                        let (_, events) = self.ui.handle(UiInput::PointerDown);
                        self.handle_ui_events(events);
                        let (_, events) = self.ui.handle(UiInput::PointerMove(Vec2::new(x2, y2)));
                        self.handle_ui_events(events);
                    }
                }
                // Capture aid: a real click at page position "click:X:Y" (logical px).
                click if click.starts_with("click:") => {
                    let mut parts = click.split(':').skip(1).filter_map(|n| n.parse::<f32>().ok());
                    if let (Some(x), Some(y), Some(view)) = (parts.next(), parts.next(), self.active_view()) {
                        // Test windows are never in front: the page ignores focus without this.
                        self.engine.set_focus(view, true);
                        self.click_page(view, Vec2::new(x, y));
                    }
                }
                // Capture aid: scroll the sidebar by "scroll-sidebar:DY" (negative: down).
                scroll if scroll.starts_with("scroll-sidebar:") => {
                    if let Ok(dy) = scroll["scroll-sidebar:".len()..].parse::<f32>() {
                        self.scroll_sidebar_by(dy);
                    }
                }
                // Capture aid: a real left click on the window at "press:X:Y" (logical px).
                press if press.starts_with("press:") => {
                    let mut parts = press.split(':').skip(1).filter_map(|n| n.parse::<f32>().ok());
                    if let (Some(x), Some(y)) = (parts.next(), parts.next()) {
                        self.pointer_moved(Vec2::new(x, y));
                        for state in [ElementState::Pressed, ElementState::Released] {
                            self.mouse_button(state, winit::event::MouseButton::Left);
                        }
                    }
                }
                // Capture aid: scroll Settings' pane by "settings-scroll:DY" (negative: down).
                scroll if scroll.starts_with("settings-scroll:") => {
                    if let Ok(dy) = scroll["settings-scroll:".len()..].parse::<f32>() {
                        self.kit.pointer_moved(Vec2::new(800.0, 500.0), true);
                        self.kit.scroll(Some(Vec2::new(0.0, -dy)));
                    }
                }
                // Capture aid: search Settings for "settings-search:TEXT".
                query if query.starts_with("settings-search:") => {
                    self.settings.search_for(&query["settings-search:".len()..]);
                    self.open_settings();
                }
                // Capture aid: pick tab N of the other group in the sidebar.
                other if other.starts_with("other-tab:") => {
                    if let Some(i) = other.split(':').nth(1).and_then(|n| n.parse::<usize>().ok()) {
                        self.handle_ui_events(vec![UiEvent::Clicked {
                            action: ChromeAction::SelectOtherTab(i).id(),
                            node: self.ui.root(),
                        }]);
                    }
                }
                // Capture aids: a mouse press that stays down at window position "pressdown:X:Y"
                // (logical px), and letting go ("release") - with "sweep:" in between they drag
                // (tabs). ("press:X:Y" above is a whole click.)
                press if press.starts_with("pressdown:") => {
                    let n: Vec<f32> = press.split(':').skip(1).filter_map(|v| v.parse().ok()).collect();
                    if let [x, y] = n[..] {
                        self.pointer_moved(Vec2::new(x, y));
                        self.mouse_button(ElementState::Pressed, winit::event::MouseButton::Left);
                    }
                }
                "release" => self.mouse_button(ElementState::Released, winit::event::MouseButton::Left),
                // Capture aid: a quick click at "tap:X:Y" (press and release in one step).
                tap if tap.starts_with("tap:") => {
                    let n: Vec<f32> = tap.split(':').skip(1).filter_map(|v| v.parse().ok()).collect();
                    if let [x, y] = n[..] {
                        self.pointer_moved(Vec2::new(x, y));
                        self.mouse_button(ElementState::Pressed, winit::event::MouseButton::Left);
                        self.mouse_button(ElementState::Released, winit::event::MouseButton::Left);
                    }
                }
                // Capture aids: a right ("rtap:X:Y") or middle ("mtap:X:Y") click; pinning tab N
                // ("pin-tab:N") and bookmarking all tabs, as their context menu rows do.
                tap if tap.starts_with("rtap:") || tap.starts_with("mtap:") => {
                    let n: Vec<f32> = tap.split(':').skip(1).filter_map(|v| v.parse().ok()).collect();
                    let button = if tap.starts_with('r') {
                        winit::event::MouseButton::Right
                    } else {
                        winit::event::MouseButton::Middle
                    };
                    if let [x, y] = n[..] {
                        self.pointer_moved(Vec2::new(x, y));
                        self.mouse_button(ElementState::Pressed, button);
                        self.mouse_button(ElementState::Released, button);
                    }
                }
                pin if pin.starts_with("pin-tab:") => {
                    if let Some(view) = pin["pin-tab:".len()..]
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| self.tabs.all().get(i))
                        .map(|t| t.view)
                    {
                        self.context_tab = Some((view, self.private_mode));
                        self.tab_command(crate::context_menu::TabCommand::Pin);
                    }
                }
                "bookmark-all" => {
                    self.context_tab = self.active_view().map(|v| (v, self.private_mode));
                    self.tab_command(crate::context_menu::TabCommand::BookmarkAll);
                }
                // Capture aid: click a sidebar or toolbar control by its action ("chrome:N").
                chrome if chrome.starts_with("chrome:") => {
                    if let Ok(id) = chrome["chrome:".len()..].parse::<u32>() {
                        let node = self.ui.root();
                        self.handle_ui_events(vec![UiEvent::Clicked {
                            action: axion_ui::ActionId(id),
                            node,
                        }]);
                    }
                }
                // Capture aid: the window manager closes the PiP window (Alt+F4, its close button).
                "pip-close" => self.pip_window_event(WindowEvent::CloseRequested),
                // Capture aids: the PiP window's × and "back to the tab" buttons.
                "pip-x" | "pip-back" => {
                    let control = if what == "pip-x" { PipControl::Close } else { PipControl::BackToTab };
                    let outcome = self.pip.as_mut().and_then(|p| p.click(control, &self.config));
                    self.pip_outcome(outcome);
                }
                // Capture aid: resize the PiP window to "pip-size:W:H" (logical px), like the
                // user dragging its edge.
                size if size.starts_with("pip-size:") => {
                    let n: Vec<f64> = size.split(':').skip(1).filter_map(|v| v.parse().ok()).collect();
                    if let (&[w, h], Some(pip)) = (&n[..], &mut self.pip) {
                        pip.request_size(winit::dpi::LogicalSize::new(w, h), &self.config);
                    }
                }
                // Capture aids: an edge drag of the PiP window as the window manager reports it:
                // "pip-grab:se" (n, s, e, w, ne, nw, se, sw), then any number of "pip-pull:DX:DY"
                // (the pointer's distance from the grab, logical px), then "pip-ungrab".
                grab if grab.starts_with("pip-grab:") => {
                    if let Some(pip) = &mut self.pip {
                        pip.grab_edge(&grab["pip-grab:".len()..]);
                    }
                }
                pull if pull.starts_with("pip-pull:") => {
                    let n: Vec<f64> = pull.split(':').skip(1).filter_map(|v| v.parse().ok()).collect();
                    if let (&[dx, dy], Some(pip)) = (&n[..], &mut self.pip) {
                        pip.pull_edge(dx, dy, &self.config);
                    }
                }
                "pip-ungrab" => {
                    if let Some(pip) = &mut self.pip {
                        pip.release_edge();
                    }
                    self.sync_pip_size();
                }
                // Capture aids: the pointer in the PiP window (logical px) as a user drags: move
                // to "pip-move:X:Y", press "pip-press" there, let go with "pip-release". No
                // window-manager grab is started.
                pointer if pointer.starts_with("pip-move:") => {
                    let n: Vec<f32> = pointer.split(':').skip(1).filter_map(|v| v.parse().ok()).collect();
                    if let ([x, y], Some(pip)) = (&n[..], &mut self.pip) {
                        pip.synthetic = true;
                        let outcomes = pip.pointer_moved(Vec2::new(*x, *y), &self.config);
                        self.pip_outcomes(outcomes);
                    }
                }
                "pip-press" | "pip-release" => {
                    if let Some(pip) = &mut self.pip {
                        pip.synthetic = true;
                        let outcomes = pip.button(what == "pip-press", &self.config);
                        self.pip_outcomes(outcomes);
                    }
                }
                // Capture aid: start Picture in Picture for the page's main video.
                "player-pip" => {
                    let target = self
                        .active_view()
                        .zip(self.active_view().and_then(|v| self.primary_player(v)).cloned());
                    if let Some((view, player)) = target {
                        self.start_pip(view, player);
                    }
                }
                // Capture aid: the page's main video goes fullscreen (as its own fullscreen
                // button would; Axion's player takes over), again to leave it.
                "video-fullscreen" => {
                    let target = self
                        .active_view()
                        .zip(self.active_view().and_then(|v| self.primary_player(v)).cloned());
                    if let Some((view, player)) = target {
                        let on = !self.chrome.page_fullscreen();
                        self.media_command(
                            view,
                            &axion_media::Command::new(&player.id, axion_media::Action::Fullscreen(on)),
                        );
                    }
                }
                // Capture aid: open the player's speed menu.
                // Capture aid: scroll the page down by 600 px.
                "toggle-sidebar" => self.run(Action::ToggleSidebar),
                // Capture aids: the window buttons' look: "unfocused" / "focused", and the
                // window counting as "window-maximized" / "window-restored".
                aid if self.frame_capture_aid(aid) => {}
                // Capture aid: F11, whole-page fullscreen (again to leave it).
                // ("hover:X:0" then rests the pointer at the top edge: the bars come back.)
                "presentation" | "fullscreen" => self.run(Action::ToggleFullscreen),
                // Capture aid: move the pointer to window position "hover:X:Y" (logical px).
                hover if hover.starts_with("hover:") => {
                    let mut parts = hover.split(':').skip(1).filter_map(|n| n.parse::<f32>().ok());
                    if let (Some(x), Some(y)) = (parts.next(), parts.next()) {
                        self.pointer_moved(Vec2::new(x, y));
                    }
                }
                sweep if sweep.starts_with("sweep:") => {
                    let n: Vec<f32> = sweep.split(':').skip(1).filter_map(|v| v.parse().ok()).collect();
                    if let [x1, y1, x2, y2, steps] = n[..] {
                        self.sweep = Some((Vec2::new(x1, y1), Vec2::new(x2, y2), steps.max(1.0) as u32, 0));
                    }
                }
                // Test aid: "keys:TEXT" types TEXT into the page as the keyboard does ("\\b" is
                // Backspace).
                keys if keys.starts_with("keys:") => {
                    if let Some(view) = self.active_view() {
                        for key in input::typed_keys(&keys["keys:".len()..].replace("\\b", "\x08")) {
                            self.engine.send_input(view, &key);
                        }
                    }
                }
                wheel if wheel.starts_with("wheel:") => {
                    self.wheel_frames = wheel["wheel:".len()..].parse().unwrap_or(0);
                }
                // Test aids: Find on Page for "find:TEXT" (typed like the keyboard does), its
                // next / previous match, the case toggle and closing it.
                find if find.starts_with("find:") => {
                    self.open_find();
                    self.find.set_text(&find["find:".len()..]);
                    self.find.update(&mut self.engine);
                }
                "find-next" => self.find_action(FindAction::Next),
                "find-previous" => self.find_action(FindAction::Previous),
                "find-case" => self.find_action(FindAction::ToggleMatchCase),
                "find-close" => self.find_action(FindAction::Close),
                // Test aids: a file from the desktop dragged to window position
                // "drag-file:PATH:X:Y" (logical px; it stays there until the next step), then
                // dropped ("drop-file") or taken away ("drag-cancel").
                drag if drag.starts_with("drag-file:") => {
                    let mut parts = drag["drag-file:".len()..].rsplitn(3, ':');
                    let (y, x, path) = (parts.next(), parts.next(), parts.next());
                    if let (Some(Ok(y)), Some(Ok(x)), Some(path)) =
                        (y.map(str::parse::<f32>), x.map(str::parse::<f32>), path)
                    {
                        self.file_drag_at = Some(Vec2::new(x, y));
                        self.file_drop.hovered(PathBuf::from(path));
                    }
                }
                "drop-file" => {
                    if let Some(path) = self.file_drop.files().first().cloned() {
                        self.file_drop.dropped(path);
                    }
                }
                "drag-cancel" => self.file_drop.cancelled(),
                // Test aid: a file dragged in and dropped at once at "drag-drop-file:PATH:X:Y".
                drag if drag.starts_with("drag-drop-file:") => {
                    let mut parts = drag["drag-drop-file:".len()..].rsplitn(3, ':');
                    let (y, x, path) = (parts.next(), parts.next(), parts.next());
                    if let (Some(Ok(y)), Some(Ok(x)), Some(path)) =
                        (y.map(str::parse::<f32>), x.map(str::parse::<f32>), path)
                    {
                        self.file_drag_at = Some(Vec2::new(x, y));
                        self.hover_file(PathBuf::from(path));
                        self.drop_file(PathBuf::from(path));
                    }
                }
                // Test aids: Ctrl+<letter> on the page as the keyboard sends it ("ctrl:v"), and
                // the paste Axion makes itself where the engine has no clipboard ("paste").
                ctrl if ctrl.starts_with("ctrl:") => {
                    if let (Some(view), Some(letter)) =
                        (self.active_view(), ctrl["ctrl:".len()..].chars().next())
                    {
                        for key in input::ctrl_keys(letter) {
                            self.engine.send_input(view, &key);
                        }
                    }
                }
                // Capture aid: type "ui-text:TEXT" into whatever chrome field has the focus.
                typed if typed.starts_with("ui-text:") => {
                    let (_, events) = self.ui.handle(UiInput::Text(typed["ui-text:".len()..].to_owned()));
                    self.handle_ui_events(events);
                }
                // Capture aid: a keyboard shortcut through the keymap, as pressed ("chord:Alt+T").
                chord if chord.starts_with("chord:") => {
                    match chord["chord:".len()..].parse::<axion_config::Chord>() {
                        Ok(c) => match self.keymap.action_for(&c) {
                            Some(action) => {
                                tracing::info!("chord {c:?} runs {action}");
                                self.run(action);
                            }
                            None => tracing::warn!("chord {c:?} is bound to nothing"),
                        },
                        Err(e) => tracing::warn!("bad chord: {e}"),
                    }
                }
                "paste" => self.run(Action::Paste),
                // Capture aid: Ctrl+V in the focused chrome field.
                "ui-paste" => {
                    if let Some(node) = self.ui.focused() {
                        self.handle_ui_events(vec![UiEvent::PasteRequested { node }]);
                    }
                }
                // Capture aid: blocks the main thread for MS milliseconds ("stall:MS"), to check
                // the stall watchdog (`AXION_STALL_LOG`).
                ms if ms.starts_with("stall:") => {
                    if let Ok(ms) = ms["stall:".len()..].parse::<u64>() {
                        let _op = crate::stall::op("capture aid: stall");
                        std::thread::sleep(Duration::from_millis(ms));
                    }
                }
                // Capture aid: switches the tab bar live, the way Settings > Appearance does
                // ("tabbar:separate" / "tabbar:compact").
                style if style.starts_with("tabbar:") => {
                    let style = match &style["tabbar:".len()..] {
                        "separate" => Some(TabBarStyle::Separate),
                        "compact" => Some(TabBarStyle::Compact),
                        _ => None,
                    };
                    if let Some(style) = style {
                        self.config.layout.tab_bar = style;
                        self.settings_outcome(Outcome::Changed);
                    }
                }
                // Capture aid: a click into the address field, then "TEXT" typed into it, as
                // keystrokes ("edit-address:TEXT"; unlike `--address`, which sets the text).
                typed if typed.starts_with("edit-address:") => {
                    self.edit_address();
                    let text = typed["edit-address:".len()..].to_owned();
                    let (_, events) = self.ui.handle(UiInput::Text(text));
                    self.handle_ui_events(events);
                }
                // Capture aid: logs every text of the visible chrome that does not fit its box
                // (a translation too long for its layout).
                "i18n-overflow" => {
                    let clipped = self.ui.clipped_texts();
                    tracing::info!("i18n-overflow: {} clipped texts", clipped.len());
                    for (text, width, wanted) in clipped {
                        tracing::warn!("i18n-overflow: {text:?} needs {wanted:.0} px, box is {width:.0} px");
                    }
                }
                // Capture aid: open Settings on a pane ("settings:tabs", see `PaneId::key`) or
                // one of its sub-pages ("settings:advanced/network").
                // "settings:general@300" scrolls the pane by 300 pt once it is laid out.
                pane if pane.starts_with("settings:") => {
                    let place = &pane["settings:".len()..];
                    let (place, scroll) = place.split_once('@').unwrap_or((place, ""));
                    if let Ok(by) = scroll.parse::<f32>() {
                        self.settings.scroll_later(by);
                    }
                    let (pane, page) = place.split_once('/').unwrap_or((place, ""));
                    let pane = PaneId::from_key_or_general(pane);
                    let page = crate::settings::schema::get(pane).page(page).map(|p| p.key);
                    self.settings.select_page(pane, page);
                    self.open_settings();
                }
                // Capture aid: Settings with one of its sheets open ("settings-sheet:clear-data",
                // see `SettingsPanel::open_sheet`).
                sheet if sheet.starts_with("settings-sheet:") => {
                    if self.settings.open_sheet(&sheet["settings-sheet:".len()..]) {
                        self.open_settings();
                    }
                }
                // Capture aid: Settings › Site Settings on one site's details ("site-settings:example.com").
                site if site.starts_with("site-settings:") => {
                    self.open_site_settings(&format!("https://{}/", &site["site-settings:".len()..]))
                }
                // Capture aids for export/import files and sync ("exchange:…", "sync:…", see
                // `data_sync_capture`).
                data if data.starts_with("exchange:") || data.starts_with("sync:") => {
                    self.data_sync_capture(data)
                }
                // Capture aids for the import group: "import:source:N" (toggle a browser),
                // "import:bookmarks" / "import:history" (toggle), "import:run", "import:file:PATH".
                import if import.starts_with("import:") => self.import_capture(&import["import:".len()..]),
                // Capture aids for Settings › Hardware: a change that needs a restart, and the
                // AMD confirmation.
                "hardware-change" => {
                    self.config.hardware.gpu_rasterization = false;
                    self.settings_outcome(Outcome::Changed);
                    self.refresh_settings();
                }
                // Capture aids for the language restart prompt: "language-change:de|en" picks a
                // language as the picker does, "settings-close" closes the sheet.
                lang if lang.starts_with("language-change:") => {
                    self.config.general.language = match &lang["language-change:".len()..] {
                        "de" => UiLanguage::German,
                        _ => UiLanguage::English,
                    };
                    self.settings_outcome(Outcome::Changed);
                    self.refresh_settings();
                }
                "settings-close" => self.close_settings(),
                "hardware-confirm" => self.confirm_gpu_frames(),
                "player-speed" => {
                    self.player_control(PlayerControl::Speed);
                }
                // Capture aid: scroll the page's main player into view.
                "scroll-player" => {
                    let y = self.tabs.active().and_then(|t| t.media.as_ref()?.primary().map(|p| p.y));
                    if let (Some(view), Some(y)) = (self.active_view(), y) {
                        self.engine.run_script(view, &format!("window.scrollBy(0, {} - 90);", y), false);
                    }
                }
                // Debug aid: "eval:PATH" runs the script in that file (no commas in the path) in
                // the page; it reports with
                // `console.debug("\u0001axion:" + JSON.stringify({t: "probe", ..}))`, which shows
                // in the log as "media probe".
                eval if eval.starts_with("eval:") => {
                    let script = std::fs::read_to_string(&eval["eval:".len()..]).ok();
                    if let (Some(view), Some(script)) = (self.active_view(), script) {
                        self.engine.run_script(view, &script, true);
                    }
                }
                // Capture aid: what a site's own fullscreen button does (its player's frame).
                "page-fullscreen" => {
                    if let Some(view) = self.active_view() {
                        let script = "(document.querySelector('iframe') || document.querySelector('video')).requestFullscreen();";
                        self.engine.run_script(view, script, true);
                    }
                }
                // Capture aids for the media controls: play the page's video (and fullscreen it).
                "media-play" | "media-fullscreen" => {
                    let target = self
                        .active_view()
                        .zip(self.active_view().and_then(|v| self.primary_player(v)).cloned());
                    if let Some((view, player)) = target {
                        let mut actions = vec![axion_media::Action::Play];
                        if what == "media-fullscreen" {
                            actions.push(axion_media::Action::Fullscreen(true));
                        }
                        for action in actions {
                            self.media_command(view, &axion_media::Command::new(&player.id, action));
                        }
                    }
                }
                // Capture aid: logs the media state of the active tab, the Playlist playback and
                // the PiP video ("media-log"), to check what seeks and volume changes did.
                "media-log" => self.log_media_state(),
                "shields-settings" => {
                    self.settings.set_category(Category::Shields);
                    self.run(Action::OpenSettings);
                }
                "appearance-settings" => {
                    self.settings.set_category(Category::Appearance);
                    self.run(Action::OpenSettings);
                }
                "keyboard-settings" => {
                    self.settings.set_category(Category::Keyboard);
                    self.run(Action::OpenSettings);
                }
                "tabs-settings" => {
                    self.settings.set_category(Category::Tabs);
                    self.run(Action::OpenSettings);
                }
                "media-settings" => {
                    self.settings.set_category(Category::Media);
                    self.run(Action::OpenSettings);
                }
                "private" => self.toggle_private_mode(),
                "passwords" => self.open_passwords(),
                "passwords-settings" => {
                    self.settings.set_category(Category::Passwords);
                    self.run(Action::OpenSettings);
                }
                // Capture aids: fake entries in a throwaway profile's vault, then views of them.
                "passwords-test" if std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.passwords.borrow_mut().seed_test_data();
                    self.open_passwords();
                }
                // Capture aid (throwaway profiles only): "wg-test:PATH" sets up the test vault,
                // imports the WireGuard config at PATH like the Settings form does, and makes
                // that connection the account's route.
                wg if wg.starts_with("wg-test:") && std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.passwords.borrow_mut().seed_test_data();
                    self.capture_wireguard(std::path::Path::new(&wg["wg-test:".len()..]));
                }
                step if step.starts_with("passwords-") && self.passwords_panel.is_open() => {
                    let step = &step["passwords-".len()..];
                    let outcomes = self.passwords_panel.capture_step(
                        step,
                        &mut self.passwords.borrow_mut(),
                        &mut self.config,
                    );
                    for outcome in outcomes {
                        self.passwords_panel_outcome(outcome);
                    }
                }
                "prompt-unlock" => {
                    let outcome = self.passwords.borrow_mut().capture_step(&self.config, "unlock");
                    self.passwords_outcome(outcome);
                }
                "prompt-fill" => {
                    let outcome = self.passwords.borrow_mut().capture_step(&self.config, "fill");
                    self.passwords_outcome(outcome);
                }
                "save-prompt"
                | "save-unlocked-prompt"
                | "update-prompt"
                | "unlock-prompt"
                | "unlock-error-prompt"
                | "fill-prompt" => {
                    self.close_passwords();
                    let target = self.tabs.active().map(|t| (t.view, t.url.clone()));
                    if let Some((view, url)) = target {
                        // The test vault is unlocked and has a login for the local test page.
                        if matches!(what, "fill-prompt" | "save-unlocked-prompt" | "update-prompt")
                            && std::env::var_os("AXION_PROFILE_DIR").is_some()
                        {
                            self.passwords.borrow_mut().seed_test_data();
                        }
                        if what == "fill-prompt" {
                            let event = axion_vault::autofill::PageEvent::Form {
                                targets: Default::default(),
                                fillable: true,
                            };
                            self.passwords.borrow_mut().page_event(&self.config, view, &url, event);
                        } else {
                            let what = what.trim_end_matches("-prompt").trim_end_matches("-unlocked");
                            self.passwords.borrow_mut().show_prompt_for_test(what, view, &url);
                        }
                    }
                }
                // Capture aid (throwaway profiles only): give the account a test password, then
                // show the locked private tabs.
                "private-locked" if std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.set_test_password();
                    self.toggle_private_mode();
                    self.lock_account();
                }
                "account-password" if std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.set_test_password()
                }
                // Capture aids: the Now Playing card's buttons, and "now-seek:FRACTION" (its slider).
                "now-prev" => self.now_playing_previous(),
                "now-next" => self.now_playing_command(axion_media::Action::NextTrack),
                seek if seek.starts_with("now-seek:") => {
                    if let Ok(value) = seek["now-seek:".len()..].parse::<f32>()
                        && let Some(to) = self.chrome.now_playing_seek(value)
                    {
                        self.now_playing_command(axion_media::Action::Seek(to));
                    }
                }
                "account-menu" => self.toggle_account_menu(),
                // Capture aids for tab groups and tab search: the search card (type into it with
                // "ui-text:"), the sheet naming a new group for the active tab, and the menus of
                // the first group's header and of sidebar tab N.
                "tab-search" => self.open_overview(),
                aid if self.overview_capture_aid(aid) => {}
                "group-sheet" => {
                    if let Some(view) = self.active_view() {
                        self.open_group_sheet(crate::group_sheet::GroupSheetPurpose::New(Some(view)));
                    }
                }
                // The first group's Change Icon sheet.
                "group-icon-sheet" => {
                    if let Some(id) = self.tabs.groups().first().map(|g| g.id) {
                        self.open_group_sheet_for(crate::group_sheet::GroupSheetPurpose::Edit(id), true);
                    }
                }
                // Capture aids for tab sets: "group:NAME:COLOUR:N[:ICON]" moves the shown set's
                // last N tabs into a new group (not shown) with that icon (`star`, …),
                // "show-set:I" shows the Ith group's tabs ("show-set:0": the tabs outside every
                // group).
                group if group.starts_with("group:") => {
                    let mut parts = group["group:".len()..].split(':');
                    let name = parts.next().unwrap_or_default().to_owned();
                    let color = parts.next().and_then(crate::tabs::GroupColor::from_key);
                    let count: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
                    let color = color.unwrap_or_else(|| self.tabs.next_group_color());
                    let icon = crate::tabs::GroupIcon::from_key(parts.next().unwrap_or_default());
                    let id = self.tabs.create_group(&name, color);
                    if let Some(g) = self.tabs.group_mut(id) {
                        g.icon = icon;
                    }
                    for _ in 0..count.min(self.tabs.len().saturating_sub(1)) {
                        let last = self.tabs.len() - 1;
                        self.move_tab_to_set(last, Some(id));
                    }
                    self.tabs_changed = true;
                }
                // Capture aid: "fold:I" folds or unfolds the Ith set's tabs in the sidebar (0 the tabs
                // outside every group), "fold-private" the private set's.
                fold if fold.starts_with("fold:") => {
                    let i: usize = fold["fold:".len()..].parse().unwrap_or(0);
                    let which = match i.checked_sub(1).and_then(|i| self.group(false).groups().get(i)) {
                        Some(g) => crate::browser::screens::sidebar::Fold::Group(g.id),
                        None => crate::browser::screens::sidebar::Fold::Normal,
                    };
                    self.toggle_fold(which);
                }
                "fold-private" => self.toggle_fold(crate::browser::screens::sidebar::Fold::Private),
                // Capture aid: Settings on Websites with this text in its search field.
                search if search.starts_with("websites-search:") => {
                    self.settings.set_site_search(&search["websites-search:".len()..]);
                    self.settings.select_page(PaneId::Websites, None);
                    self.open_settings();
                }
                set if set.starts_with("show-set:") => {
                    let i: usize = set["show-set:".len()..].parse().unwrap_or(0);
                    let id = i.checked_sub(1).and_then(|i| self.tabs.groups().get(i)).map(|g| g.id);
                    self.show_tab_set(id);
                }
                // Capture aid: the toolbar plus button's context menu (near the toolbar's right).
                "new-tab-menu" => {
                    let at = Vec2::new(self.logical_size().x - 140.0, 40.0);
                    self.open_registry_menu(
                        crate::context_registry::Target::Toolbar(axion_config::ToolbarItem::NewTab),
                        at,
                    );
                }
                // Capture aid: the tab group capsule's popover.
                "tab-groups" => self.open_popover(PopoverKind::TabGroups),
                "group-menu" => {
                    if let Some((id, node, sidebar)) = self.chrome.first_group_header() {
                        self.open_tab_group_menu(id, node, sidebar);
                    }
                }
                menu if menu.starts_with("tab-menu:") => {
                    let n = menu["tab-menu:".len()..].parse::<usize>().ok();
                    if let Some(item) =
                        n.and_then(|n| self.chrome.tab_items(Surface::Sidebar).get(n).copied())
                    {
                        self.open_tab_menu(item);
                    }
                }
                // Capture aid: the menu of a right click on the address field.
                "address-menu" => {
                    if let Some(view) = self.active_view() {
                        self.open_address_menu(view);
                    }
                }
                // The Widevine / codec diagnostics page (`axion://drm/`).
                "drm-probe" => self.open_internal_page(crate::internal::Page::Drm),
                "add-account" => self.open_add_account(),
                // Capture aid: type "add-account-name:NAME" into the open Add Account sheet.
                name if name.starts_with("add-account-name:") => {
                    self.add_account.set_name(&name["add-account-name:".len()..]);
                }
                "add-account-create" => self.add_account_action(SheetAction::Create),
                // Capture aids (throwaway profiles only): "account-avatar:PATH" sets the current
                // account's profile picture, "add-account-avatar:PATH" the Add Account sheet's,
                // "account-avatar-remove" removes it.
                photo
                    if photo.starts_with("account-avatar:")
                        && std::env::var_os("AXION_PROFILE_DIR").is_some() =>
                {
                    self.apply_photo(
                        PhotoFor::Current,
                        std::path::Path::new(&photo["account-avatar:".len()..]),
                    );
                }
                photo
                    if photo.starts_with("add-account-avatar:")
                        && std::env::var_os("AXION_PROFILE_DIR").is_some() =>
                {
                    self.apply_photo(
                        PhotoFor::NewAccount,
                        std::path::Path::new(&photo["add-account-avatar:".len()..]),
                    );
                }
                "account-avatar-remove" if std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.settings_outcome(Outcome::RemoveAccountPhoto);
                }
                "account-settings" => self.open_account_settings(),
                "privacy-settings" => {
                    self.settings.set_category(Category::Privacy);
                    self.run(Action::OpenSettings);
                }
                "lock-account" => self.lock_account(),
                // Capture aid (throwaway profiles only): delete this account (relaunches).
                "delete-account" if std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.settings_outcome(Outcome::DeleteAccount);
                }
                // Capture aid (throwaway profiles only): unlock the lock screen with the test
                // password, as if typed.
                "unlock-private-test" if std::env::var_os("AXION_PROFILE_DIR").is_some() => {
                    self.lock_screen.set_password(crate::passwords::TEST_PASSWORD);
                    self.try_unlock();
                }
                // Capture aid: switch to the account at index N of the list (relaunches).
                switch if switch.starts_with("switch-account:") => {
                    let index = switch["switch-account:".len()..].parse::<usize>().ok();
                    let got = index.and_then(|i| self.accounts.borrow().all().get(i).map(|a| a.id.clone()));
                    if let Some(id) = got {
                        self.switch_account(&id);
                    }
                }
                "unlock-alert" => self.show_unlock_alert(),
                welcome if welcome.starts_with("welcome") && self.onboarding_capture_step(welcome) => {}
                // Capture aids for touchpad gestures ("swipe:back:0.6", "swipe-end", "pinch:1.5").
                gesture if self.touch_aid(gesture) => {}
                aid if aid.starts_with("autofill-") && self.autofill_aid(aid) => {}
                aid if aid.starts_with("reading-") && self.reading_list_aid(aid) => {}
                // Capture aids for navigation errors ("go:http://x/,wait:4000,stop,back"): the
                // address is typed and submitted, `wait:MS` holds the next step back.
                nav if self.nav_aid(nav, now) => {}
                other => tracing::warn!("--open={other} is not a known view"),
            }
        }
        if let Some((_, text)) = self.address_at.take_if(|(at, _)| now >= *at) {
            self.edit_address();
            self.set_address_text(&text);
        }
        if self.wheel_frames > 0
            && let Some(view) = self.active_view()
        {
            self.wheel_frames -= 1;
            // Every other second the other way, so long runs don't stop at the page's end.
            let down = (self.wheel_frames / 120).is_multiple_of(2);
            let delta = Vec2::new(0.0, if down { -LINE_SCROLL } else { LINE_SCROLL });
            let pos = self.page_rect().size / 2.0;
            let modifiers = input::engine_modifiers(self.modifiers);
            self.engine.send_input(view, &InputEvent::Wheel { pos, delta, modifiers });
        }
        if let Some((from, to, steps, done)) = self.sweep.take() {
            let t = done as f32 / steps as f32;
            self.pointer_moved(from + (to - from) * t);
            if done < steps {
                self.sweep = Some((from, to, steps, done + 1));
            }
        }
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        self.chrome.update(&mut self.ui);
        if self.chrome.take_layout_changed() {
            // The tab row came or went (a lone tab): the page's rectangle changed.
            self.update_layout();
        }
        self.sync_page_menu();
        self.dialogs_tick();
        self.voice_tick();
        self.ext_popup_tick();

        self.passwords.borrow_mut().update(&self.config);
        self.update_list_sheets();
        self.update_permissions();
        self.update_player();
        self.update_playlist_buttons();
        self.update_reading();
        self.update_zoom_indicator();
        self.touch_tick(dt);
        if self.playlist_open() {
            self.update_playlist_page();
        } else if self.playlist.playback.is_some() {
            self.playlist_background_tick();
        }
        self.update_start_page(dt);
        self.update_city();
        self.poll_panel_search();
        self.dropdown.update(&mut self.ui, dt);
        self.web_select_follow();
        self.autofill_follow();
        let page = self.page_rect();
        self.shot.update(&mut self.ui, &self.config, page);
        self.poll_updates();
        let blocked = self.tooltips_blocked();
        let window = self.logical_size();
        let pointer = self.pointer;
        self.tooltip.update(&mut self.ui, &self.config, &self.keymap, window, pointer, blocked, dt);
        let (active, pointer) = (self.active_view(), self.pointer);
        // The find bar and the address suggestions do not take the pointer from the page.
        let link_blocked = blocked && !self.find.is_open() && !self.suggestions.is_visible();
        self.link_preview.update(&mut self.ui, &self.config, page, pointer, active, link_blocked, dt);
        self.take_engine_icons();
        self.take_tile_icons();
        self.poll_svg_icons();
        if self.now_art.poll(&self.favicons) {
            self.update_now_playing();
        }
        self.tick_now_playing();
        self.sync_password_icons();
        self.update_suggestions();
        // The lock screen covers the page wherever it is now (the sidebar slides it).
        if self.lock_shown.is_some_and(|shown| shown != self.page_rect()) {
            self.update_lock();
        }
        self.update_frame();
        self.update_tab_drag();
        let started = Instant::now();
        self.pace_page_resizes(now);
        self.frame_times.layout += ms_since(started);
        let started = Instant::now();
        self.ui.layout();
        if self.kit.poll() {
            self.kit.invalidate();
        }
        self.kit_frame();
        self.kit_sync_ime();
        self.frame_times.ui_layout = ms_since(started);
        // The native start page stands in for its tab's (hidden) web view.
        // Its view stays hidden while the page is covered too, and then has nothing to draw: its
        // last frame belongs to the page the tab came from.
        let native = (self.start_ui.open && !self.is_locked())
            || self.display_view().is_some_and(|v| self.start_view_hidden(v));
        if let Some(view) = self.display_view().filter(|_| !native) {
            self.engine.request_frame(view);
        }
        self.snapshot_background_tabs();

        // Locked private pages aren't drawn at all (the lock screen covers their place).
        // The overview covers the page's place (its zoom draws the page while it moves).
        let frame = self
            .display_view()
            .filter(|_| !self.is_locked() && !native && !self.overview.is_open())
            .and_then(|v| self.engine.frame(v));
        self.probe_page_frame(frame.as_ref());
        // The same view while the frame texture stays: an unchanged scene keeps its fingerprint.
        let page_view = frame.as_ref().map(|f| match &self.page_view {
            Some((texture, view)) if *texture == f.texture => view.clone(),
            _ => {
                let view = f.texture.create_view(&Default::default());
                self.page_view = Some((f.texture.clone(), view.clone()));
                view
            }
        });
        let s = self.scale();
        let page = self.page_rect();
        let backdrop = self.start_backdrop();
        let fade = self.start_wallpaper_crossfade();
        let wallpaper_view = backdrop.as_ref().and_then(|(_, w)| w.as_ref()).map(|w| w.0.clone());
        self.tint_bars(page_view.as_ref(), frame.as_ref());
        let bar_tint = self.bar_tint.texture.clone();
        let bar_damage = self.bar_tint_damage();
        self.adapt_appearance(page_view.as_ref().or(wallpaper_view.as_ref()));
        let page_px = Rect { origin: page.origin * s, size: page.size * s };

        // (The opening animation's state for this frame, see below.)
        let grow = self.grow_frame(now);
        let theme = self.ui.theme();
        let mut layers = Vec::new();
        // Responsive Design Mode: the device frame lies under the page (its screen's corners).
        let device_radius = if native { None } else { self.responsive_frame_layers(&mut layers, s) };
        let page_layers_from = layers.len();
        // The page ends where its rectangle ends (below the bar, beside a docked sidebar), with
        // rounded corners; square in page fullscreen (video).
        if let (Some(view), Some(frame)) = (&page_view, &frame) {
            // Drawn at its own pixel size from the page's top-left, never stretched: while the
            // page is resized Chromium's frames lag a little, and stretching the older size into
            // the new rectangle made the page wobble and flicker.
            let tex = Vec2::new(frame.texture.width() as f32, frame.texture.height() as f32);
            tracing::trace!(serial = frame.serial, ?tex, page = ?page_px.size, "page frame composited");
            let shown = page_px.size.min(tex);
            let radius = device_radius.unwrap_or(self.chrome.page_corner_radius(&self.config) * s);
            let texel = Vec2::ONE / tex.max(Vec2::ONE);
            // The rectangle grew faster than Chromium's frames (the first frame of a new size
            // takes a moment; F11 grows it in both directions): the frame's right column and
            // bottom row are stretched over the uncovered part, so it never shows the
            // background. Both lie under the page, the column across the whole rectangle.
            if shown.x < page_px.size.x {
                let mut edge = ImageDraw::new(view, page_px);
                // Left of the page's scrollbar, whose track would paint a grey band.
                let column = (1.0 - EDGE_SAMPLE_INSET * s * texel.x).max(0.0);
                edge.uv =
                    Rect { origin: Vec2::new(column, 0.0), size: Vec2::new(texel.x, shown.y * texel.y) };
                edge.radius = radius;
                layers.push(Layer::Image(edge));
            }
            if shown.y < page_px.size.y {
                let mut edge = ImageDraw::new(
                    view,
                    Rect { origin: page_px.origin, size: Vec2::new(shown.x, page_px.size.y) },
                );
                edge.uv = Rect {
                    origin: Vec2::new(0.0, 1.0 - texel.y),
                    size: Vec2::new(shown.x * texel.x, texel.y),
                };
                edge.radius = radius;
                layers.push(Layer::Image(edge));
            }
            let mut page = ImageDraw::new(view, Rect { origin: page_px.origin, size: shown });
            page.uv = Rect { origin: Vec2::ZERO, size: shown * texel };
            page.radius = radius;
            layers.push(Layer::Image(page));
            // A swipe through history slides the page (and shows the ground and an arrow behind).
            self.touch_slide(&mut layers, page_layers_from, page_px, radius, s);
        }
        // A window made for a moved tab opens with its page picture growing from where the
        // page was (`windows::GrowIn`): the page's layers move from where they lie to the
        // picture's rectangle, above everything (with the bars fading in under them).
        let mut grow_layers = Vec::new();
        if let Some((rect, _)) = grow {
            let to = Rect { origin: rect.origin * s, size: rect.size * s };
            let k = to.size / page_px.size.max(Vec2::ONE);
            for layer in layers.drain(page_layers_from..) {
                grow_layers.push(match layer {
                    Layer::Image(mut image) => {
                        image.rect = Rect {
                            origin: to.origin + (image.rect.origin - page_px.origin) * k,
                            size: image.rect.size * k,
                        };
                        image.radius *= k.min_element();
                        Layer::Image(image)
                    }
                    other => other,
                });
            }
        }
        // The start page's ground and wallpaper lie under its kit widgets (their glass refracts
        // them): the ground fills the page card, the picture covers it, then the dim.
        if native && let Some((ground, _)) = &backdrop {
            let radius = self.chrome.page_corner_radius(&self.config) * s;
            layers.push(Layer::Content(axion_compositor::Content {
                quads: vec![axion_compositor::Quad::fill(page_px, radius, *ground)],
                ..Default::default()
            }));
        }
        if native && let Some((_, Some((view, size, dim)))) = &backdrop {
            let radius = self.chrome.page_corner_radius(&self.config) * s;
            let mut push = |view, size: &(u32, u32), opacity: f32| {
                let mut image = ImageDraw::new(view, page_px);
                let uv = axion_kit::controls::picture::cover_uv(
                    [size.0 as f32, size.1 as f32],
                    page_px.size.into(),
                );
                image.uv = Rect { origin: Vec2::new(uv.x, uv.y), size: Vec2::new(uv.w, uv.h) };
                image.radius = radius;
                image.opacity = opacity;
                layers.push(Layer::Image(image));
            };
            // The picture that is leaving stays under the new one while it fades in.
            if let Some((old, old_size, alpha)) = &fade {
                push(old, old_size, 1.0);
                push(view, size, *alpha);
            } else {
                push(view, size, 1.0);
            }
            if *dim > 0.0 {
                layers.push(Layer::Content(axion_compositor::Content {
                    quads: vec![axion_compositor::Quad::fill(page_px, radius, [0.0, 0.0, 0.0, *dim])],
                    ..Default::default()
                }));
            }
        }
        // The bars' tint lies under the toolbar surface (which then draws no fill).
        if let Some(texture) = &bar_tint {
            self.bar_tint_layers(texture, &mut layers);
        }
        let started = Instant::now();
        // The kit draws between the bars (and what lies under them) and the old popovers.
        let mut over = Vec::new();
        self.ui.paint_split(&self.chrome.kit_anchor_planes(), &mut layers, &mut over);
        self.frame_times.paint = ms_since(started);
        if tracing::enabled!(tracing::Level::TRACE) {
            let kinds: Vec<String> = layers
                .iter()
                .map(|l| match l {
                    Layer::Image(_) => "image".to_owned(),
                    Layer::Content(c) => {
                        format!(
                            "content(q{} i{} icons{} t{})",
                            c.quads.len(),
                            c.images.len(),
                            c.icons.len(),
                            c.text.len()
                        )
                    }
                })
                .collect();
            tracing::trace!(?kinds, "layers");
        }
        let clear = self
            .window_tint
            .filter(|_| !self.overview.is_open() && !self.is_locked())
            .unwrap_or(theme.color(Paint::Ground));
        if let Some((_, bars)) = grow {
            // The bars (everything but the page picture) fade in: the ground covers them
            // less and less; the picture lies on top.
            let window_px =
                Rect::new(0.0, 0.0, self.surface_config.width as f32, self.surface_config.height as f32);
            let mut cover = clear;
            cover[3] *= 1.0 - bars;
            let mut front = vec![Layer::Content(axion_compositor::Content {
                quads: vec![axion_compositor::Quad::fill(window_px, 0.0, cover)],
                ..Default::default()
            })];
            front.append(&mut grow_layers);
            front.append(&mut over);
            over = front;
        }
        let scene = Scene { clear, layers };
        let over = Scene { clear, layers: over };
        let size = (self.surface_config.width, self.surface_config.height);
        // A frame that would look like the one on screen isn't drawn again (see
        // `ui.skip_unchanged_frames`): the scenes' fingerprints, the kit's, the window's size and
        // every page frame so far (pages' textures change content without changing identity).
        let fingerprint = {
            use std::hash::{Hash, Hasher};
            let mut h = std::hash::DefaultHasher::new();
            scene.fingerprint().hash(&mut h);
            over.fingerprint().hash(&mut h);
            self.kit.version().hash(&mut h);
            size.hash(&mut h);
            self.frame.shape.to_bits().hash(&mut h);
            self.engine.counters().page_frames.hash(&mut h);
            // The bars' tint changes its texture's content, not its identity.
            self.bar_tint.version.hash(&mut h);
            h.finish()
        };
        let capture_due = self.capture.as_ref().is_some_and(|(_, at)| Instant::now() >= *at);
        if self.config.ui.skip_unchanged_frames && self.shown_fingerprint == Some(fingerprint) && !capture_due
        {
            drop((scene, over));
            self.frames_skipped += 1;
            self.idle_skips = self.idle_skips.saturating_add(1);
            let mut next = now + self.idle_wait();
            // What set the wake time (the perf log reports it: who keeps an idle window awake).
            let mut source = "idle check";
            let mut timer_at: Option<Instant> = None;
            let mut earlier = |at: Instant, name: &'static str, next: &mut Instant| {
                timer_at = Some(timer_at.map_or(at, |t| t.min(at)));
                if at < *next {
                    *next = at;
                    source = name;
                }
            };
            if self.kit.polling() {
                // Glass probe results may still come: look at the display's rate.
                earlier(now + self.frame_interval, "kit polling", &mut next);
            }
            if let Some(at) = self.kit.wake_at() {
                // A kit timer (tooltip delay, long press, caret blink) is due before the next
                // idle check.
                earlier(at.max(now), "kit timer", &mut next);
            }
            if let Some(wait) = self.tooltip.wake_in(self.config.motion.tooltip.delay) {
                // A page tooltip's wait or fade runs.
                earlier(now + Duration::from_secs_f32(wait.min(0.05)), "page tooltip", &mut next);
            }
            if let Some((at, _)) = &self.open_at {
                // A capture aid's next step (`--open`).
                earlier((*at).max(now), "capture aid", &mut next);
            }
            if let Some(at) = self.load_errors_deadline() {
                // A load that no server answers runs out of time then.
                earlier(at.max(now), "navigation timeout", &mut next);
            }
            if let Some(at) = self.now_tick_at {
                // The Now Playing card's clock runs while its track plays.
                earlier(at.max(now), "now playing clock", &mut next);
            }
            if let Some(at) = self.page_access_wake_at() {
                // A screen reader's page: its scroll position is read again.
                next = next.min(at.max(now));
            }
            if let Some(at) = self.player.hide_at(&self.config) {
                // The fullscreen player's controls hide then (a paused page sends no frames).
                earlier(at.max(now), "player controls", &mut next);
            }
            if self.compositor.band_pending() {
                // The bars' tint measurement comes back: look at the display's rate.
                earlier(now + self.frame_interval, "bar tint", &mut next);
            }
            if let Some(log) = &mut self.perf_log {
                log.skipped_because(source);
            }
            self.timer_idle = timer_at.map(|at| (self.engine.counters().page_frames, at));
            self.idle_redraw_at = Some(next);
            return Ok(());
        }
        let by_timer = self.timer_idle.take().is_some_and(|(frames, at)| {
            frames == self.engine.counters().page_frames && now + Duration::from_millis(2) >= at
        });
        if !by_timer {
            self.idle_skips = 0;
        }
        self.idle_redraw_at = None;
        if tracing::enabled!(tracing::Level::TRACE) {
            // Debug aid: which layers changed since the frame shown (why it was drawn).
            let layers = scene.layer_fingerprints();
            let changed: Vec<usize> = (0..layers.len().max(self.shown_layers.len()))
                .filter(|&i| layers.get(i) != self.shown_layers.get(i))
                .collect();
            tracing::trace!(?changed, count = layers.len(), "frame drawn: layers changed");
            self.shown_layers = layers;
        }
        let started = Instant::now();
        let _op = crate::stall::op("frame: acquire and render");
        let acquired = self.surface.get_current_texture();
        self.frame_times.acquire = ms_since(started);
        self.acquired_at = Some(Instant::now());
        let surface = match acquired {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.surface_config);
                self.shown_fingerprint = None;
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                self.shown_fingerprint = None;
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => bail!("surface validation error"),
        };
        let output = surface.texture.create_view(&Default::default());
        let started = Instant::now();
        if let Some(log) = &mut self.perf_log {
            log.gpu_begin(&self.device, &self.queue);
        }
        self.compositor.render_offscreen(&scene, &mut self.ui.fonts(), size);
        let mut damage = self.under.damage(&scene, page_px, self.engine.counters().page_frames);
        if let Some(rect) = bar_damage {
            damage = damage.chrome(rect);
            self.bar_tint.settled = false;
        }
        screens::present(
            &mut self.compositor,
            &mut self.kit,
            &mut self.ui.fonts(),
            &over.layers,
            &output,
            damage,
        );
        if let Some(log) = &mut self.perf_log {
            log.gpu_end(&self.device, &self.queue);
        }
        self.frame_times.render = ms_since(started);
        // Kept until the next comparison: no new texture view can take one of these identities.
        self.shown_textures = scene.textures();
        self.shown_textures.extend(over.textures());
        drop((scene, over));
        let started = Instant::now();
        self.window.pre_present_notify();
        self.queue.present(surface);
        self.frame_times.present = ms_since(started);
        if self.shown_fingerprint.is_none() && self.frames_presented == 0 {
            tracing::info!("first frame presented");
            crate::nwtrace::mark("frame.first_presented");
        }
        if self.revealed_trace {
            self.revealed_trace = false;
            crate::nwtrace::mark("adopt.first_frame_after_reveal");
        }
        self.frames_presented += 1;
        self.shown_fingerprint = Some(fingerprint);
        self.probe_presented();

        if let Some((path, at)) = &self.capture
            && Instant::now() >= *at
        {
            if self.capture_frame == 0 {
                let (w, h, pixels) = self.compositor.read_back().context("reading back the frame")?;
                image::RgbaImage::from_raw(w, h, pixels)
                    .context("frame has the wrong size")?
                    .save(path)
                    .with_context(|| format!("saving {}", path.display()))?;
            }
            tracing::info!(path = %path.display(), "saved screenshot");
            // Debug aid: AXION_CAPTURE_FRAMES=N also saves the next N frames ("shot-1.png" …).
            let wanted: u32 =
                std::env::var("AXION_CAPTURE_FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
            if self.capture_frame < wanted {
                self.capture_frame += 1;
                if let Some((w, h, pixels)) = self.compositor.read_back()
                    && let Some(img) = image::RgbaImage::from_raw(w, h, pixels)
                {
                    self.captured_frames.push(img);
                }
                return Ok(());
            }
            // A page's Document PiP window ("shot.png" → "shot-docpip.png").
            if let Some((w, h, pixels)) = self.doc_pip.as_ref().and_then(DocPipWindow::read_back)
                && let Some(img) = image::RgbaImage::from_raw(w, h, pixels)
            {
                let _ = img.save(path.with_file_name(format!(
                    "{}-docpip.png",
                    path.file_stem().and_then(|s| s.to_str()).unwrap_or("capture")
                )));
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("capture").to_owned();
            for (i, img) in std::mem::take(&mut self.captured_frames).into_iter().enumerate() {
                let _ = img.save(path.with_file_name(format!("{stem}-{}.png", i + 1)));
            }
            // The PiP window too, next to it ("shot.png" → "shot-pip.png").
            if let Some((w, h, pixels)) =
                self.pip.as_ref().filter(|p| p.is_active()).and_then(PipWindow::read_back)
            {
                let pip_path = path.with_file_name(format!(
                    "{}-pip.png",
                    path.file_stem().and_then(|s| s.to_str()).unwrap_or("capture")
                ));
                if let Some(img) = image::RgbaImage::from_raw(w, h, pixels) {
                    let _ = img.save(&pip_path);
                }
            }
            if self.capture_keeps_running {
                self.capture = None;
                return Ok(());
            }
            bail!(CaptureDone);
        }
        Ok(())
    }

    /// Enter in the address field before the inline completion of `text` arrived: looked up at
    /// once, so what is opened doesn't depend on how fast the lookup was.
    fn finish_completion(&mut self, text: String) -> String {
        if self.completion_wanted.take().is_none_or(|wanted| wanted != text) {
            return text;
        }
        match self.store.as_ref().and_then(|s| s.autocomplete(&text).ok().flatten()) {
            Some(completion) if completion.len() > text.len() && completion.starts_with(&text) => completion,
            _ => text,
        }
    }

    /// Background tabs render until loaded and painted once, then get hidden (throttled).
    fn snapshot_background_tabs(&mut self) {
        let active = self.active_view();
        for tab in self.tabs.all_mut() {
            if !tab.needs_snapshot || Some(tab.view) == active {
                tab.needs_snapshot = false;
                continue;
            }
            if !tab.loading && self.engine.frame(tab.view).is_some() {
                tab.needs_snapshot = false;
                self.engine.set_hidden(tab.view, true);
            } else {
                self.engine.request_frame(tab.view);
            }
        }
    }

    /// Capture aid (throwaway profiles only): the account gets the vault's test password.
    fn set_test_password(&mut self) {
        if !self.passwords.borrow().has_password() {
            let _ =
                self.passwords.borrow_mut().set_up_password(&self.config, crate::passwords::TEST_PASSWORD);
            let account = self.account_info();
            self.settings.set_account(account);
            self.sync_account_lock();
        }
    }

    /// Pages render at the refresh rate of the window's monitor (or the configured rate).
    fn sync_frame_rate(&mut self) {
        let refresh = monitor_refresh(&self.window);
        self.engine.set_frame_rate(self.energy_capped_rate(page_frame_rate(&self.config, &self.window)));
        self.frame_interval = frame_rate::display_interval(refresh);
        self.refresh_watch.applied(refresh, Instant::now());
    }

    /// Follows the refresh rate of the window's monitor: unknown on Wayland until the window
    /// is shown, and it changes when the window moves to another monitor (which Wayland
    /// doesn't report as a move).
    fn watch_refresh_rate(&mut self) {
        let now = Instant::now();
        if self.refresh_watch.due(now) && self.refresh_watch.changed(monitor_refresh(&self.window), now) {
            self.sync_frame_rate();
            tracing::debug!(interval = ?self.frame_interval, "monitor refresh rate changed");
        }
    }

    /// When the next frame should run, if not at once: after a frame that was skipped (nothing
    /// changed, nothing presented, so nothing waited for the display), one display refresh later.
    ///
    /// With several windows in the loop a window that just presented waits most of its own
    /// display's refresh first (`frame_rate::shared_loop_due`), so its next acquire does not
    /// block the loop: each window keeps its own monitor's rate.
    pub fn redraw_at(&self) -> Option<Instant> {
        match self.paced_until().filter(|due| *due > Instant::now()) {
            Some(due) => Some(self.idle_redraw_at.map_or(due, |at| at.max(due))),
            None => self.idle_redraw_at,
        }
    }

    /// When this window's next frame may be drawn with several windows in the loop.
    fn paced_until(&self) -> Option<Instant> {
        frame_rate::shared_loop_due(
            self.last_frame_at,
            self.frame_interval,
            self.config.ui.multi_window_pace,
            self.several_windows,
            self.server_paced,
        )
    }

    /// Whether other windows share the event loop (see `redraw_at`); the `App` tells each
    /// window before it plans the next frames.
    pub fn set_several_windows(&mut self, several: bool) {
        self.several_windows = several;
    }

    /// How long after a skipped frame the next one runs: a display refresh, or once the window
    /// has been idle for a while, `ui.idle_check_interval_ms` (see `frame_rate::idle_wait`).
    fn idle_wait(&self) -> Duration {
        let ui = &self.config.ui;
        frame_rate::idle_wait(
            self.frame_interval,
            self.idle_skips,
            ui.idle_frames_before_slowing,
            Duration::from_millis(u64::from(ui.idle_check_interval_ms)),
            ui.idle_frames_before_deep,
            Duration::from_millis(u64::from(ui.idle_deep_check_interval_ms)),
        )
    }

    /// When the event loop should wake up next at the latest (the engine's next pump).
    pub fn next_wakeup(&self) -> Option<Instant> {
        let pump = match (self.engine.next_pump(), crate::nwtrace::click_at()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        // An open file chooser of Passwords is looked at now and then.
        let pump = match (pump, self.passwords_panel.wake_at()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        // A window raised for a launch looks again whether it got the focus.
        let pump = match (pump, self.raise_check) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        // A full page screenshot waits for the page to scroll and draw.
        match self.snap.next_deadline() {
            Some(at) => Some(pump.map_or(at, |p| p.min(at))),
            None => pump,
        }
    }

    /// Click probe: clicks the page for each entry that is due.
    fn tick_click_probe(&mut self) {
        let (started, queue) = &mut self.click_probe;
        let elapsed = started.elapsed();
        let mut due = Vec::new();
        while queue.front().is_some_and(|c| c.after <= elapsed) {
            due.extend(queue.pop_front());
        }
        // Drags in the chrome go through the window's own pointer handling.
        let (chrome, due): (Vec<_>, Vec<_>) = due.into_iter().partition(|c| c.chrome.is_some());
        for step in chrome {
            self.pointer_moved(Vec2::new(step.x, step.y));
            let state = match step.chrome {
                Some(click_probe::Chrome::Press) => ElementState::Pressed,
                Some(click_probe::Chrome::Release) => ElementState::Released,
                _ => continue,
            };
            tracing::info!(x = step.x, y = step.y, ?state, "chrome drag probe");
            self.mouse_button(state, winit::event::MouseButton::Left);
        }
        let Some(view) = self.active_view() else { return };
        for click in due {
            if let Some(letter) = click.ctrl {
                tracing::info!(%letter, "key probe");
                for key in input::ctrl_keys(letter) {
                    self.engine.send_input(view, &key);
                }
                continue;
            }
            tracing::info!(x = click.x, y = click.y, "click probe");
            let pos = Vec2::new(click.x, click.y);
            let modifiers = axion_engine::Modifiers::default();
            self.engine.send_input(view, &InputEvent::MouseMove { pos, modifiers });
            if click.hover {
                // Where the pointer rests, so a page tooltip is drawn under it.
                self.pointer = Some(pos + self.page_rect().origin);
                continue;
            }
            for pressed in [true, false] {
                self.engine.send_input(
                    view,
                    &InputEvent::MouseButton {
                        pos,
                        button: axion_engine::MouseButton::Left,
                        pressed,
                        click_count: 1,
                        modifiers,
                    },
                );
            }
        }
    }

    /// Typing probe: types the next character when it is due (between frames, as a key event
    /// would arrive), and logs the summary once everything is typed and shown.
    pub fn tick_probe(&mut self) {
        self.tick_click_probe();
        let now = Instant::now();
        let Some(probe) = &self.probe else { return };
        if let Some(c) = probe.char_due(now) {
            let target = probe.spec.target;
            match target {
                typing_probe::Target::Page { .. } => {
                    if let Some(view) = self.active_view() {
                        for key in input::typed_keys(&c.to_string()) {
                            self.engine.send_input(view, &key);
                        }
                    }
                }
                typing_probe::Target::Native => {
                    let (_, events) = self.ui.handle(UiInput::Text(c.to_string()));
                    self.handle_ui_events(events);
                }
            }
            if let Some(probe) = &mut self.probe {
                probe.tracker.sent(now);
            }
            // Like a key event: the next frame runs at once.
            self.idle_redraw_at = None;
            return;
        }
        let total = probe.spec.text.chars().count();
        let last_at = probe.started
            + probe.spec.start_after
            + probe.spec.interval * total as u32
            + std::time::Duration::from_secs(2);
        if !probe.reported && probe.tracker.sent_count() == total && now >= last_at {
            let summary = probe.tracker.summary();
            if let Some(probe) = &mut self.probe {
                probe.reported = true;
            }
            match summary {
                Some(s) => {
                    let ms: Vec<String> = s
                        .latency
                        .iter()
                        .map(|l| l.map_or("never".to_owned(), |d| format!("{:.0}", d.as_secs_f32() * 1000.0)))
                        .collect();
                    tracing::info!(latency_ms = %ms.join(" "), vanished = s.regressions, "typing probe");
                    let frames: Vec<String> = s.shown.iter().map(|(t, n)| format!("{t}:{n}")).collect();
                    tracing::debug!(frames = %frames.join(" "), "typing probe frames");
                }
                None => tracing::info!("typing probe: nothing measured"),
            }
        }
    }

    /// Typing probe, page target: samples the field in every new page frame.
    fn probe_page_frame(&mut self, frame: Option<&axion_engine::Frame>) {
        let Some(probe) = &mut self.probe else { return };
        let typing_probe::Target::Page { region } = probe.spec.target else { return };
        let Some(frame) = frame.filter(|f| f.serial != probe.last_serial) else { return };
        probe.last_serial = frame.serial;
        let Some(pixels) = typing_probe::read_region(&self.device, &self.queue, &frame.texture, region)
        else {
            return;
        };
        let started = probe.started + probe.spec.start_after;
        if Instant::now() < started || probe.tracker.sent_count() == 0 {
            probe.baseline = Some(pixels);
            return;
        }
        if let Some(baseline) = &probe.baseline {
            probe.tracker.sample(Instant::now(), typing_probe::ink(baseline, &pixels));
        }
    }

    /// Typing probe, chrome target: the frame that follows a typed character is presented.
    fn probe_presented(&mut self) {
        let Some(probe) = &mut self.probe else { return };
        if probe.spec.target == typing_probe::Target::Native && probe.tracker.sent_count() > 0 {
            let typed = probe.tracker.sent_count() as u32;
            probe.tracker.sample(Instant::now(), typed);
        }
    }

    pub fn request_redraw(&mut self) {
        if let Some(log) = &mut self.perf_log {
            log.redraw_requested();
        }
        self.window.request_redraw();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Panel {
    Bookmarks,
    History,
    ReadingList,
}

/// Signals that `--capture` finished (not an error for the user).
impl Browser {
    /// The close request (close button, quit action): the window goes at once, before any
    /// teardown, so closing feels instant. Idempotent.
    pub fn begin_quit(&mut self) {
        crate::shutdown::requested();
        self.window.set_visible(false);
        crate::shutdown::mark("windows hidden");
    }

    /// Writes everything of ours to disk, session first (the most valuable state), then lets
    /// the shutdown watchdog end the process whenever it must. Once only.
    fn flush_for_exit(&mut self) {
        if std::mem::replace(&mut self.exit_flushed, true) {
            return;
        }
        let started = Instant::now();
        // The window goes at once; the rest of the shutdown happens unseen.
        self.window.set_visible(false);
        self.save_session_if_due(true);
        crate::shutdown::mark("session saved");
        self.track_window_state(true);
        self.playlist_flush_all();
        if self.config_dirty_since.take().is_some() {
            self.publish_config();
            if let Err(e) = self.process.config_hub.save(false) {
                tracing::error!("saving settings failed: {e}");
            }
        }
        // The process's own unsaved changes (a migration in the first moments).
        self.process.config_hub.save_if_due(Duration::ZERO);
        self.shields.save(self.store.as_ref());
        self.flush_start_note();
        let saved = started.elapsed();
        Downloads::on_quit(self.store.as_ref(), &self.config, &mut self.engine);
        if let Some(guard) = &self.shutdown_guard {
            guard.flushed();
        }
        // The engine (fields drop after this) closes the pages and Chromium; it is bounded.
        self.engine
            .set_close_timeout(Duration::from_millis(u64::from(self.config.window.close_pages_timeout_ms)));
        crate::shutdown::mark("data saved");
        tracing::info!(saved_ms = saved.as_millis() as u64, "browser data saved; closing Chromium");
    }

    /// Quits: saves, shuts Chromium down, and then leaves the rest (GPU resources, textures,
    /// widget trees, workers) to the process exit instead of running their destructors one by
    /// one. Nothing in them is state: everything that must survive was written by
    /// `flush_for_exit`, and SQLite connections need no close (the write-ahead log is replayed
    /// by the next open).
    pub fn quit(mut self) {
        crate::shutdown::mark("event loop ended");
        self.flush_for_exit();
        self.engine.shutdown();
        crate::shutdown::mark("Chromium shut down");
        // Words added for this run only (a private tab, Ignore) leave Chromium's own file.
        crate::spellcheck::write_custom_dictionary(
            &self.profile_dir,
            &self.config.preferences.languages.custom_words,
        );
        std::mem::forget(self);
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.flush_for_exit();
    }
}

#[derive(Debug)]
pub struct CaptureDone;

/// Whether Axion may take the focus (test runs set `AXION_NO_FOCUS`).
fn focus_allowed() -> bool {
    std::env::var_os("AXION_NO_FOCUS").is_none()
}

/// This launch handed its URLs to the Axion that already has the profile open (see
/// `crate::instance`) and has nothing left to do.
#[derive(Debug)]
pub struct Forwarded;

impl std::fmt::Display for Forwarded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("handed over to the running Axion")
    }
}

impl std::error::Error for Forwarded {}

impl std::fmt::Display for CaptureDone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("capture done")
    }
}

impl std::error::Error for CaptureDone {}

/// Where a remembered window opens: its logical inner size and, where the platform lets
/// applications place windows, its outer position.
struct WindowPlacement {
    size: (f64, f64),
    position: Option<(i32, i32)>,
}

/// The remembered window fitted to what is connected now (`axion_config::fit_placement`): a
/// size larger than its monitor (or its work area, where the platform reports one) is cut
/// down, also when the monitor's scale changed since; a position that shows too little of the
/// window on any monitor is dropped on Linux (the window then opens where the platform or
/// `AXION_MONITOR` puts it) and replaced by a centred place on the primary monitor on Windows,
/// where a window reaching past the work area is also moved into it. `None`: nothing
/// remembered.
fn restored_placement(
    event_loop: &ActiveEventLoop,
    saved: &axion_config::WindowState,
    behavior: &axion_config::WindowBehavior,
) -> Option<WindowPlacement> {
    if !saved.has_size() {
        return None;
    }
    let primary = event_loop.primary_monitor();
    let mut monitors: Vec<_> = event_loop.available_monitors().collect();
    // The primary monitor first: a lost window goes there.
    if let Some(i) = primary.and_then(|p| monitors.iter().position(|m| *m == p)) {
        let p = monitors.remove(i);
        monitors.insert(0, p);
    }
    let areas: Vec<axion_config::MonitorArea> = monitors
        .iter()
        .map(|m| {
            let bounds = axion_config::MonitorRect {
                x: m.position().x,
                y: m.position().y,
                width: m.size().width,
                height: m.size().height,
            };
            #[cfg(windows)]
            let work = crate::platform::windows::monitor_work_area(m).unwrap_or(bounds);
            #[cfg(not(windows))]
            let work = bounds;
            axion_config::MonitorArea { bounds, work, scale: m.scale_factor() }
        })
        .collect();
    #[cfg(windows)]
    let frame = crate::platform::windows::system_frame(behavior.decorations);
    #[cfg(not(windows))]
    let frame = (0.0, 0.0);
    let rules = axion_config::FitRules {
        min_size: crate::window_frame::min_inner_size(behavior),
        min_visible_px: behavior.min_visible_px,
        frame,
        contain: cfg!(windows),
    };
    let position = saved.x.zip(saved.y);
    let fitted = axion_config::fit_placement((saved.width, saved.height), position, &areas, &rules);
    if fitted.moved {
        tracing::info!(
            ?position,
            to = ?fitted.position,
            size = ?fitted.size,
            monitor = ?saved.monitor,
            "remembered window place is off the monitors or past the work area; fitted"
        );
    }
    Some(WindowPlacement { size: fitted.size, position: fitted.position })
}

/// Moves the window onto the monitor named by `AXION_MONITOR` (a substring of its name, e.g.
/// "HDMI-A-1"). Only X11 lets applications place windows; on Wayland the compositor decides.
fn place_on_monitor(event_loop: &ActiveEventLoop, window: &Window) {
    let Ok(wanted) = std::env::var("AXION_MONITOR") else { return };
    let monitor = event_loop
        .available_monitors()
        .find(|m| m.name().is_some_and(|n| n.to_lowercase().contains(&wanted.to_lowercase())));
    let Some(monitor) = monitor else {
        let names: Vec<String> = event_loop.available_monitors().filter_map(|m| m.name()).collect();
        tracing::warn!(%wanted, ?names, "AXION_MONITOR matches no monitor");
        return;
    };
    let position = monitor.position();
    let size = monitor.size();
    let window_size = window.outer_size();
    let x = position.x + (size.width.saturating_sub(window_size.width) / 2) as i32;
    let y = position.y + (size.height.saturating_sub(window_size.height) / 2) as i32;
    window.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
}

/// The shortcuts of `config` (its `[keymap]` over the Safari defaults); conflicts are logged.
fn load_keymap(config: &Config) -> Keymap {
    let keymap = axion_config::load_keymap(config);
    for c in keymap.conflicts() {
        tracing::warn!("{} is bound to both {} and {}; using {}", c.chord, c.kept, c.ignored, c.kept);
    }
    keymap
}

/// Moves an older `keymap.toml` into `config.toml` (written at once when something moved).
fn migrate_keymap(paths: &ConfigPaths, config: &mut Config) {
    match axion_config::migrate_keymap_file(paths, config) {
        Ok(true) => {
            if let Err(e) = axion_config::save_config(paths, config) {
                tracing::error!("saving the moved shortcuts failed: {e}");
            }
        }
        Ok(false) => {}
        Err(e) => tracing::error!("{e}; keymap.toml is left as it is"),
    }
}

/// Shortcuts that still work while private browsing is shown locked: nothing that shows,
/// changes or reaches the locked pages (switching to the normal tabs stays possible through
/// the sidebar and the overview).
fn allowed_while_locked(action: Action) -> bool {
    matches!(
        action,
        Action::ToggleSidebar
            | Action::TabOverview
            | Action::OpenSettings
            | Action::ToggleFullscreen
            | Action::Quit
            | Action::CloseWindow
            | Action::MinimizeWindow
            | Action::ToggleMaximize
    )
}

/// Actions that leave the Playlist page open (the others - new tab, address bar, reload … -
/// are about the tab below it, so the page gives way first).
fn keeps_playlist(action: Action) -> bool {
    action.is_media()
        || matches!(
            action,
            Action::ToggleSidebar
                | Action::OpenPlaylist
                | Action::OpenSettings
                | Action::ShowBookmarks
                | Action::ShowHistory
                | Action::OpenPasswords
                | Action::NewWindow
                | Action::Lock
                | Action::ToggleFullscreen
                | Action::Quit
                | Action::CloseWindow
                | Action::MinimizeWindow
                | Action::ToggleMaximize
        )
}

/// Chrome controls that still work while private browsing is shown locked.
fn chrome_allowed_while_locked(action: ChromeAction) -> bool {
    !matches!(action, ChromeAction::MuteTabAt(_) | ChromeAction::SelectTab(_) | ChromeAction::CloseTab(_))
}

/// A tab by view, in either tab group.
/// A tab of either group, shown or in a tab set that is not shown.
fn find_tab<'a>(tabs: &'a Tabs, parked: &'a Tabs, view: ViewId) -> Option<&'a Tab> {
    tabs.all()
        .iter()
        .chain(parked.all())
        .chain(tabs.stashed())
        .chain(parked.stashed())
        .find(|t| t.view == view)
}

fn tab_mut<'a>(tabs: &'a mut Tabs, parked: &'a mut Tabs, view: ViewId) -> Option<&'a mut Tab> {
    if tabs.all().iter().any(|t| t.view == view) {
        tabs.by_view_mut(view)
    } else if parked.all().iter().any(|t| t.view == view) {
        parked.by_view_mut(view)
    } else if tabs.stashed().any(|t| t.view == view) {
        tabs.stashed_by_view_mut(view)
    } else {
        parked.stashed_by_view_mut(view)
    }
}

/// How the media bridge treats page players: Axion's player only in fullscreen, trusted sites
/// keep theirs.
fn media_replace(config: &Config) -> axion_media::BridgeOptions {
    let media = &config.media;
    axion_media::BridgeOptions {
        own_fullscreen: media.fullscreen_player,
        trusted_sites: media.trusted_player_sites.clone(),
        ignored_sites: media.ignored_media_sites.clone(),
        keep_seconds: media.now_playing_keep_seconds,
        detect_previews: media.detect_previews,
        preview_max_width: media.preview_max_width,
        page_pip: media.page_pip,
        document_pip: media.document_pip,
    }
}

/// The part (0–1) of a frame of size `tex` that shows a video of `aspect` letterboxed in it.
fn letterbox(tex: Vec2, aspect: f32) -> Rect {
    let frame_aspect = tex.x / tex.y.max(1.0);
    let size = if aspect > frame_aspect {
        Vec2::new(1.0, frame_aspect / aspect)
    } else {
        Vec2::new(aspect / frame_aspect, 1.0)
    };
    Rect { origin: (Vec2::ONE - size) / 2.0, size }
}

/// What runs in every document: the media bridge, the password autofill, Reader view and
/// translation scripts, and (when installing from the Web Store is on) the script that takes
/// over "Add to Chrome" on the store's own pages.
fn page_script(config: &Config, installed_extensions: &[String]) -> String {
    let bridge = axion_media::bridge_script(&bridge_secret(), &media_replace(config));
    let bridge = format!(
        "{bridge}\n{}",
        crate::passkeys::page_script(crate::passkeys::bridge_key(), &config.passkeys)
    );
    // The page's say on sideways swipes: only worth watching while swipes may navigate.
    let swipe = if config.input.swipe_navigation {
        crate::gestures::page_script(config.input.swipe_verdict_timeout_ms / 2)
    } else {
        String::new()
    };
    let autofill_script = crate::autofill::page_script(config);
    let store = if config.extensions.enabled && config.extensions.web_store {
        axion_extensions::page_script(installed_extensions, tr("Add to Axion"), tr("Remove from Axion"))
    } else {
        String::new()
    };
    // The page's say on Ctrl+wheel (and pinch): it zooms itself when it uses the event.
    let ctrl =
        if config.input.ctrl_wheel_page_first && (config.input.ctrl_scroll_zoom || config.input.pinch_zoom) {
            crate::gestures::ctrl_page_script()
        } else {
            ""
        };
    format!(
        "{bridge}\n{}\n{}\n{}\n{}\n{}\n{store}\n{}\n{swipe}\n{ctrl}",
        axion_vault::autofill::page_script(config.passwords.submit_settle_ms),
        autofill_script,
        crate::web_select::page_script(&bridge_secret(), config.ui.select_max_options),
        axion_reader::page_script(&config.reader),
        axion_translate::page::page_script(&config.translation),
        crate::interstitial::gpc_script(config.security.send_gpc)
    )
}

/// A per-run secret that keeps the media bridge's frame messages apart from the page's.
fn bridge_secret() -> String {
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{nanos:x}{:x}", std::process::id())
}

/// Milliseconds since `started` (frame timings).
/// The meta key of the fold of "N Tabs" (the tabs outside every group) in the sidebar.
/// The meta flags the session read brings (in this order: ungrouped fold, private fold).
const SESSION_META_KEYS: [&str; 2] = [UNGROUPED_FOLDED_META, PRIVATE_FOLDED_META];
const UNGROUPED_FOLDED_META: &str = "sidebar.ungrouped_folded";
/// The meta key of the fold of the sidebar's "Private" section.
const PRIVATE_FOLDED_META: &str = "sidebar.private_folded";

fn ms_since(started: Instant) -> f32 {
    started.elapsed().as_secs_f32() * 1000.0
}

pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The refresh rate (millihertz) of the window's monitor, if known (on Wayland only once the
/// window has been shown, see `frame_rate`).
fn monitor_refresh(window: &Window) -> Option<u32> {
    window.current_monitor().and_then(|m| m.refresh_rate_millihertz())
}

/// Frames per second pages render at (see `frame_rate::page_frame_rate`).
fn page_frame_rate(config: &Config, window: &Window) -> u32 {
    frame_rate::page_frame_rate(
        config.tabs.max_frame_rate,
        config.tabs.max_frame_rate_cap,
        monitor_refresh(window),
    )
}

fn is_dark(config: &Config, window: &Window, desktop_dark: Option<bool>) -> bool {
    match config.appearance.theme {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::Auto => desktop_dark.unwrap_or(window.theme() == Some(winit::window::Theme::Dark)),
    }
}

/// What the Now Playing card and the desktop show, gathered from the playing tab.
struct NowPlayingInfo {
    private: bool,
    player: axion_media::Player,
    title: String,
    artist: String,
    album: String,
    /// The media session's artwork, the page's preview image.
    artwork: String,
    image: String,
    url: String,
    host: String,
    can_prev: bool,
    can_next: bool,
    /// Music, not a video (`PageMedia::is_music`): the card is for music unless
    /// `media.now_playing_video` is on.
    music: bool,
}

/// The Unix time in seconds.
fn unix_now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Whether the Now Playing card shows for what plays: music always, a video only with
/// `media.now_playing_video`, and a private tab's media only while private tabs are shown.
fn card_shows(config: &Config, info: &NowPlayingInfo, private_shown: bool) -> bool {
    (info.music || config.media.now_playing_video) && (!info.private || private_shown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axion_ui::ActionId;

    fn playing(music: bool, private: bool) -> NowPlayingInfo {
        NowPlayingInfo {
            private,
            player: axion_media::Player::default(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            artwork: String::new(),
            image: String::new(),
            url: String::new(),
            host: String::new(),
            can_prev: false,
            can_next: false,
            music,
        }
    }

    #[test]
    fn the_now_playing_card_is_for_music_unless_videos_are_asked_for() {
        let mut config = Config::default();
        assert!(!config.media.now_playing_video, "music only by default");
        assert!(card_shows(&config, &playing(true, false), false));
        assert!(!card_shows(&config, &playing(false, false), false), "no card for a video");
        config.media.now_playing_video = true;
        assert!(card_shows(&config, &playing(false, false), false));
        // Private tabs stay out of sight in a normal window, whatever plays.
        assert!(!card_shows(&config, &playing(true, true), false));
        assert!(card_shows(&config, &playing(true, true), true));
    }

    /// Every click goes to the first handler that claims its action id, so two parts of the
    /// UI sharing ids means a click on one does the other's thing. (The overview's buttons
    /// once shared the chrome's ids: the speaker opened a tab, the bars' pill switched to
    /// private tabs; and Passwords swallowed the sidebar's rows of the other tab group.)
    #[test]
    fn action_ids_are_never_shared() {
        for id in (0..60_000).chain(90_000..110_000) {
            let id = ActionId(id);
            let claims = [ChromeAction::from_id(id).is_some()];
            assert!(
                claims.iter().filter(|&&c| c).count() <= 1,
                "action {} is claimed twice: {claims:?}",
                id.0
            );
        }
    }

    #[test]
    fn a_locked_private_window_keeps_its_pages_out_of_reach() {
        for action in
            [Action::NewTab, Action::FocusAddressBar, Action::CloseTab, Action::NextTab, Action::Reload]
        {
            assert!(!allowed_while_locked(action), "{action:?}");
        }
        // The way back to the normal tabs stays open.
        assert!(allowed_while_locked(Action::TabOverview) && allowed_while_locked(Action::ToggleSidebar));
        for action in [ChromeAction::SelectTab(0), ChromeAction::CloseTab(0), ChromeAction::MuteTabAt(0)] {
            assert!(!chrome_allowed_while_locked(action), "{action:?}");
        }
        for action in [
            ChromeAction::SelectOtherTab(0),
            ChromeAction::ToggleTabsSection,
            ChromeAction::Private,
            ChromeAction::Account,
        ] {
            assert!(chrome_allowed_while_locked(action), "{action:?}");
        }
    }
}

//! Settings: a window of its own, like macOS System Settings (docs/macos plan §6, design spec
//! §5; user decision 2). A sidebar with a search field, the account row and the panes, the
//! chosen pane on the right: its header and grouped boxes of rows.
//!
//! - **What is shown** is data: every pane, section and setting is written down in
//!   [`schema`] (how to add one: that module's docs). This file is only the window around it.
//! - **One process:** the window is a second winit window of the browser's process, like the
//!   PiP window. It edits the browser's own `Config`, so a change applies at once through the
//!   browser's usual path ([`Outcome::Changed`]: apply, then save `config.toml` a moment later,
//!   only the values that differ from the defaults), and buttons hand the browser an
//!   [`Outcome`] (accounts, passwords, updates need its state). No second Chromium, no IPC.
//! - **Drawn by the kit** alone: its own `Ui`, text engine and [`KitCompositor`], presenting to
//!   its own surface; it builds only when something changed and costs nothing while idle.
//! - What the browser knows and the panes show (the account, the default browser, update
//!   state…) arrives through [`SettingsData`]'s setters (the window derefs to it).

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::{
    Action as KeyAction, Chord, Color, Config, Key, Keymap, Modifiers, Scheme, WindowDecorations,
};
use axion_engine::PermissionKind;
use axion_i18n::{tr, tr_fmt};
use axion_kit::controls::picker::Swatch;
use axion_kit::controls::window_buttons::WindowButtonColors;
use axion_kit::{
    ColorRole, CursorShape, FrameInfo, Icon, InputEvent, KitTheme, PointerButton, SharedText, TextEngine, Ui,
};
use glam::Vec2;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, ResizeDirection, Window, WindowId};
use zeroize::Zeroizing;

use crate::default_browser::State as DefaultState;
use crate::home::Image;
use crate::update::{AboutInfo, RunInfo};

mod about;
mod accessibility;
mod accounts;
mod advanced;
mod appearance;
mod fonts;
mod general;
mod import;
mod languages;
mod network;
mod passwords;
mod performance;
mod prefs;
mod privacy;
pub mod schema;
mod search;
mod search_engines;
mod shared;
mod site_settings;
mod start_page;
mod startup;
mod tabs;

pub use accessibility::startup_switches;
pub use accounts::AccountEntry;
pub use fonts::font_prefs;
pub use import::{ImportRequest, ImportSource, ImportStatus, ImportView};
pub use languages::spell_dictionaries;
pub use network::{ConnectionDraft, ConnectionRow, NetRequest};
pub use performance::{capped_rate, dns_prefs, energy_saver_active, on_battery, read_supplies};
pub use prefs::PrefsRequest;
pub use schema::PaneId;
pub use search_engines::keyword_url;
pub use shared::{avatar, segmented};
pub(crate) use shared::{shortcut_actions, shortcut_group, shortcut_name};
pub use site_settings::{
    CONTENT_PREFIX, SHIELDS_KEY, SiteKind, SiteRow, SiteSources, ZOOM_KEY, build_rows, choice_value, origins,
    popup_decision,
};
pub use startup::{StartupPlan, startup_plan};

pub const SEARCH_ENGINES: [(&str, &str); 5] = [
    ("DuckDuckGo", "https://duckduckgo.com/?q={}"),
    ("Google", "https://www.google.com/search?q={}"),
    ("Brave", "https://search.brave.com/search?q={}"),
    ("Startpage", "https://www.startpage.com/sp/search?query={}"),
    ("Ecosia", "https://www.ecosia.org/search?q={}"),
];

/// The start page's backgrounds Settings can list.
pub const BACKGROUND_SLOTS: usize = 30;
/// The large preview of the selected background (the start page's gear panel shows it too).
#[allow(dead_code)] // The Settings panes E6b–d bring it back into use.
pub const BACKGROUND_PREVIEW: Vec2 = Vec2::new(336.0, 210.0);

/// A background as the picker shows it.
#[derive(Clone)]
pub struct BackgroundCard {
    /// Its file name in the backgrounds directory.
    pub name: String,
    /// Its thumbnail (none while it is made, or for formats without one).
    pub image: Option<Image>,
    pub loading: bool,
}

// ---------------------------------------------------------------------------------------------
// Places other screens open Settings at

/// A place in Settings other screens open it at (a popover's "Shields settings…", the
/// account menu). Several land on one pane since the debloat (plan §6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Account,
    General,
    Appearance,
    Tabs,
    Media,
    Reading,
    Keyboard,
    Shields,
    Network,
    Privacy,
    Data,
    Passwords,
    Hardware,
    About,
}

impl Category {
    /// The pane it lies in.
    pub fn pane(self) -> PaneId {
        match self {
            Category::Account => PaneId::Account,
            Category::General => PaneId::General,
            Category::Appearance => PaneId::Appearance,
            Category::Tabs => PaneId::Tabs,
            Category::Shields | Category::Privacy | Category::Data => PaneId::Privacy,
            Category::Passwords => PaneId::Passwords,
            Category::Media
            | Category::Reading
            | Category::Keyboard
            | Category::Network
            | Category::Hardware => PaneId::Advanced,
            Category::About => PaneId::About,
        }
    }

    /// The sub-page of the pane it lies on (see [`schema::Page`]).
    pub fn page(self) -> Option<&'static str> {
        match self {
            Category::Network => Some(advanced::NETWORK),
            Category::Hardware => Some(advanced::HARDWARE),
            _ => None,
        }
    }
}

/// A handle on one setting, for the context menu's "Reset to Default".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingRef(&'static str);

#[cfg(test)]
impl SettingRef {
    pub(crate) fn for_test() -> Self {
        SettingRef("downloads.ask_where_to_save")
    }
}

// ---------------------------------------------------------------------------------------------
// What Settings asks of the browser

/// What the browser should do after a click or edit in Settings.
#[allow(dead_code)] // The Settings panes E6b–d bring it back into use.
pub enum Outcome {
    /// Close Settings and run the first-run introduction.
    ShowWelcomeTour,
    /// Make Axion the system's default browser.
    MakeDefaultBrowser,
    /// The configuration changed; save and apply it.
    Changed,
    /// Show `config.toml` in the desktop's editor (written first, so it exists).
    OpenConfigFile,
    ClearHistory,
    /// Delete the downloaded translation models.
    RemoveTranslationModels,
    /// Set the account password (`current: None`: it has none yet) or change it.
    SetAccountPassword {
        current: Option<Zeroizing<String>>,
        new: Zeroizing<String>,
    },
    RenameAccount(String),
    AccountColor(Color),
    /// Pick a profile photo for the current account (the chooser opens).
    ChooseAccountPhoto,
    RemoveAccountPhoto,
    /// Delete the current account (confirmed) and switch to another one.
    DeleteAccount,
    /// Open Axion in the account with this id.
    SwitchAccount(String),
    /// Make an account with this name and open it.
    AddAccount(String),
    UpdateFilterLists,
    /// The browsing data part opened: measure the cache and list the sites with data.
    DataPage,
    ChooseDownloadFolder,
    ChoosePlaylistFolder,
    /// Clear what `config.data` selects.
    ClearBrowsingData,
    /// Remove one site's cookies and data, or every site's (`None`).
    RemoveSiteData(Option<String>),
    /// Forget one site's remembered permission decision, or every one (`None`).
    ForgetPermissions(Option<(String, PermissionKind)>),
    OpenPasswords,
    /// Import a CSV file from another browser or manager.
    ImportPasswords(PathBuf),
    /// Restore an Axion export made with `password` (on this or another device).
    RestorePasswords {
        path: PathBuf,
        password: Zeroizing<String>,
    },
    /// Write a portable export; `password` must be the account password.
    ExportPasswords {
        path: PathBuf,
        password: Zeroizing<String>,
    },
    /// Pick a new start page background with the desktop's file chooser.
    ChooseBackground,
    /// Copy this image in as a start page background (and select it).
    AddBackground(PathBuf),
    /// Delete the start page background with this file name.
    RemoveBackground(String),
    /// About: check now (opened from the page, so the result shows in it).
    CheckForUpdates,
    /// About: confirm and install the available update (or open its page, for packages).
    InstallUpdate,
    SkipUpdate,
    RemindLater,
    OpenReleasePage,
    RelaunchNow,
    CancelUpdate,
    DismissUpdate,
    RetryUpdate,
    /// Hardware: copy the GPU diagnostics to the clipboard.
    CopyDiagnostics,
    /// Relaunch Axion to apply settings read at start (language, hardware).
    RestartAxion,
    /// Import from another browser or a file.
    Import(ImportRequest),
    /// A request of the network settings.
    Network(NetRequest),
    /// A request of a preference part (a site's own settings, a dictionary word, reset).
    Prefs(PrefsRequest),
    /// Hardware: ask before "Shared GPU memory" is used on AMD graphics.
    ConfirmGpuFrames,
    /// The repository changed (`config.updates.repository`); save it and look for updates.
    SourceChanged,
}

/// What General says about the default browser.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DefaultBrowserView {
    pub state: Option<DefaultState>,
    /// A change is under way.
    pub busy: bool,
    /// Why the last change did not work.
    pub error: Option<String>,
}

impl DefaultBrowserView {
    /// The line beside the row's button.
    pub fn status(&self) -> String {
        if self.busy {
            return tr("Setting Axion as the default browser…").to_owned();
        }
        if let Some(error) = &self.error {
            return tr_fmt!("Axion could not be made the default browser: {reason}", reason = error);
        }
        match &self.state {
            None => tr("Checking which browser is the default…").to_owned(),
            Some(DefaultState::Axion) => tr("Axion is your default browser.").to_owned(),
            Some(DefaultState::Other(id)) if id.is_empty() => {
                tr("No default browser is set. Links open in whatever the system picks.").to_owned()
            }
            Some(DefaultState::Other(id)) => tr_fmt!(
                "Your default browser is {name}. Links from other apps open there.",
                name = crate::default_browser::display_name(id)
            ),
            Some(DefaultState::Unavailable) => {
                tr("This system cannot say which browser is the default (xdg-settings is missing).")
                    .to_owned()
            }
        }
    }
}

/// The current account as Settings shows it.
#[derive(Clone, Debug)]
pub struct AccountInfo {
    pub name: String,
    pub initials: String,
    pub color: Color,
    pub has_password: bool,
    /// The profile picture, if the account has one (else the initials show).
    pub picture: Option<Image>,
    /// How many accounts there are (the only one can't be deleted).
    pub count: usize,
}

impl Default for AccountInfo {
    fn default() -> Self {
        Self {
            name: String::new(),
            initials: String::new(),
            color: axion_config::ACCENT_SWATCHES[0],
            has_password: false,
            picture: None,
            count: 1,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// What the browser tells Settings

/// What the browser knows that the panes show. The setters bump `version`, which makes the
/// open window build again.
#[derive(Default)]
pub struct SettingsData {
    version: u64,
    pub account: AccountInfo,
    /// Every account on this computer (Account › Accounts).
    pub accounts: Vec<AccountEntry>,
    /// The last result of setting the account password (an error, or that it worked).
    pub account_status: Option<String>,
    /// Why the last profile photo was refused.
    pub photo_status: Option<String>,
    /// The last import/export result of Passwords.
    pub passwords_status: Option<String>,
    pub default_browser: DefaultBrowserView,
    /// The browser's memory use (Tabs › Memory Saver).
    pub memory_used: Option<u64>,
    /// The cache's size and the sites with cookies (`None` while unknown).
    pub cache_size: Option<u64>,
    pub site_data: Option<Vec<(String, usize)>>,
    /// The remembered permission decisions (origin, kind, allowed).
    pub site_permissions: Vec<(String, PermissionKind, bool)>,
    /// Sites with settings of their own.
    pub site_rows: Vec<SiteRow>,
    /// This Chromium has no Secure DNS preference to set.
    pub dns_unavailable: bool,
    pub import: ImportView,
    /// The network connections' states and whether the vault is open (their secrets).
    pub connections: Vec<ConnectionRow>,
    pub vault_unlocked: bool,
    /// A WireGuard config read for the network form (or why it could not be).
    pub wireguard_import: Option<Result<(axion_net::WgConfig, Vec<String>), String>>,
    /// How many connection sheets were saved: the open sheet closes when it changes.
    pub network_saves: u64,
    /// The start page's backgrounds, the selected one's preview, the last adding problem.
    pub backgrounds: Vec<BackgroundCard>,
    pub background_preview: Option<(String, Image)>,
    pub background_status: Option<String>,
    background_error: Option<String>,
    /// About: what it shows, and the running update's progress.
    pub about: Option<AboutInfo>,
    pub update_run: Option<(RunInfo, u32)>,
    /// What the GPU session uses (Advanced › Hardware).
    pub hardware: Option<crate::hardware::Status>,
    /// The language this run started in, and the one "Later" was chosen for.
    start_language: Option<axion_i18n::Language>,
    language_later: Option<axion_i18n::Language>,
}

impl SettingsData {
    fn touch(&mut self) {
        self.version += 1;
    }

    pub fn set_account(&mut self, account: AccountInfo) {
        self.account = account;
        self.touch();
    }

    pub fn set_accounts(&mut self, accounts: Vec<AccountEntry>) {
        if self.accounts != accounts {
            self.accounts = accounts;
            self.touch();
        }
    }

    pub fn set_account_status(&mut self, status: Option<String>) {
        self.account_status = status;
        self.touch();
    }

    pub fn set_photo_status(&mut self, status: Option<String>) {
        self.photo_status = status;
        self.touch();
    }

    pub fn set_passwords_status(&mut self, status: String) {
        self.passwords_status = Some(status);
        self.touch();
    }

    pub fn set_default_browser(&mut self, view: DefaultBrowserView) {
        self.default_browser = view;
        self.touch();
    }

    pub fn set_memory_used(&mut self, used: Option<u64>) {
        self.memory_used = used;
        self.touch();
    }

    pub fn set_cache_size(&mut self, size: Option<u64>) {
        self.cache_size = size;
        self.touch();
    }

    pub fn set_site_data(&mut self, sites: Option<Vec<(String, usize)>>) {
        self.site_data = sites;
        self.touch();
    }

    pub fn set_site_permissions(&mut self, decisions: Vec<(String, PermissionKind, bool)>) {
        self.site_permissions = decisions;
        self.touch();
    }

    /// The browser's list of sites with custom settings.
    pub fn set_site_rows(&mut self, rows: Vec<SiteRow>) {
        self.site_rows = rows;
        self.touch();
    }

    /// Whether this Chromium takes the Secure DNS preferences.
    pub fn set_secure_dns_available(&mut self, available: bool) {
        self.dns_unavailable = !available;
        self.touch();
    }

    /// The browsers found to import from (or `None` while looking). The most recently used one
    /// is selected; a list that did not change keeps the choices made in it.
    pub fn set_import_sources(&mut self, sources: Option<Vec<ImportSource>>) {
        let same = match (&self.import.sources, &sources) {
            (Some(old), Some(new)) => old.iter().map(|s| &s.label).eq(new.iter().map(|s| &s.label)),
            _ => false,
        };
        if !same {
            self.import.selected =
                sources.as_ref().map(|s| (0..s.len()).map(|i| i == 0).collect()).unwrap_or_default();
        }
        self.import.sources = sources;
        self.touch();
    }

    /// The import's icons choice starts as the configuration says.
    pub fn set_import_icons_default(&mut self, icons: bool) {
        if !self.import.busy {
            self.import.icons = icons;
        }
        self.touch();
    }

    pub fn set_import_busy(&mut self, busy: bool) {
        self.import.busy = busy;
        self.touch();
    }

    pub fn set_import_available(&mut self, available: bool) {
        self.import.available = available;
        self.touch();
    }

    pub fn set_import_status(&mut self, status: Option<ImportStatus>) {
        self.import.status = status;
        self.touch();
    }

    /// The connections' states (the browser pushes them whenever one changes).
    pub fn set_network_state(&mut self, statuses: Vec<ConnectionRow>, vault_unlocked: bool) {
        if self.connections != statuses || self.vault_unlocked != vault_unlocked {
            self.connections = statuses;
            self.vault_unlocked = vault_unlocked;
            self.touch();
        }
    }

    /// The network form was saved: it closes.
    pub fn close_network_form(&mut self) {
        self.wireguard_import = None;
        self.network_saves += 1;
        self.touch();
    }

    /// A WireGuard config was read (or failed to): the network form shows it.
    pub fn set_wireguard_import(&mut self, result: Result<(axion_net::WgConfig, Vec<String>), String>) {
        self.wireguard_import = Some(result);
        self.touch();
    }

    pub fn set_backgrounds(&mut self, cards: Vec<BackgroundCard>) {
        self.backgrounds = cards;
        self.touch();
    }

    pub fn set_background_preview(&mut self, preview: Option<(String, Image)>) {
        self.background_preview = preview;
        self.touch();
    }

    pub fn set_background_status(&mut self, status: Option<String>) {
        self.background_status = status;
        self.touch();
    }

    /// The start page's last "could not add" message: shown once when it changes.
    pub fn sync_background_status(&mut self, error: Option<String>) {
        if error != self.background_error {
            self.background_status.clone_from(&error);
            self.background_error = error;
            self.touch();
        }
    }

    pub fn set_about(&mut self, about: AboutInfo) {
        self.about = Some(about);
        self.touch();
    }

    /// The running update's progress (`tick` moves the indeterminate bar).
    pub fn update_run(&mut self, run: &RunInfo, tick: u32) {
        self.update_run = Some((run.clone(), tick));
        self.touch();
    }

    pub fn set_hardware(&mut self, status: crate::hardware::Status) {
        self.hardware = Some(status);
        self.touch();
    }

    /// The language the setting stands for when it differs from the running one.
    pub fn pending_language(&self, config: &Config) -> Option<axion_i18n::Language> {
        let start = self.start_language.unwrap_or_else(axion_i18n::language);
        crate::locale::pending(start, config.general.language)
    }

    /// "Later": the restart row stays hidden until the language setting changes again.
    pub fn postpone_language(&mut self, config: &Config) {
        self.language_later = self.pending_language(config);
        self.touch();
    }

    /// Whether a language change waits for a restart and the user has not postponed it.
    pub fn language_restart_due(&self, config: &Config) -> bool {
        self.pending_language(config).is_some_and(|l| self.language_later != Some(l))
    }
}

// ---------------------------------------------------------------------------------------------
// The window

/// What the window's widgets send.
pub enum Msg {
    Select(PaneId),
    /// Open a sub-page of a pane.
    Page(PaneId, &'static str),
    /// Hand this to the browser.
    Run(Outcome),
    /// The language restart row's "Later".
    LanguageLater,
    /// Return in the field of this draft (see [`schema::Ctx::submitted`]).
    Submit(&'static str),
    /// A connection sheet opened: a WireGuard config read for an earlier one is forgotten.
    ClearWireGuardImport,
    Back,
    Forward,
    CloseWindow,
    MinimizeWindow,
    ZoomWindow,
}

/// Which pane (and sub-page) shows, what is being searched, and the window's history of them.
struct Shell {
    pane: PaneId,
    page: Option<&'static str>,
    query: String,
    history: Vec<(PaneId, Option<&'static str>)>,
    /// Position in `history` (Back/Forward move it).
    at: usize,
    drafts: HashMap<&'static str, String>,
    submitted: Option<&'static str>,
    /// The pane the browser was last told about (see [`pane_opened`]); `None` while closed.
    announced: Option<PaneId>,
}

impl Shell {
    fn new() -> Self {
        Self {
            pane: PaneId::General,
            page: None,
            query: String::new(),
            history: vec![(PaneId::General, None)],
            at: 0,
            drafts: HashMap::new(),
            submitted: None,
            announced: None,
        }
    }

    /// Shows `pane` (and ends a search), remembered for Back.
    fn select(&mut self, pane: PaneId) {
        self.open(pane, None);
    }

    /// Shows `pane`'s sub-page `page` (`None`: the pane itself), remembered for Back.
    fn open(&mut self, pane: PaneId, page: Option<&'static str>) {
        self.query.clear();
        if (pane, page) == (self.pane, self.page) {
            return;
        }
        self.pane = pane;
        self.page = page;
        self.history.truncate(self.at + 1);
        self.history.push((pane, page));
        self.at = self.history.len() - 1;
    }

    /// Whether Back (-1) or Forward (1) leads somewhere.
    fn can_go(&self, step: isize) -> bool {
        self.at.checked_add_signed(step).is_some_and(|a| a < self.history.len())
    }

    fn go(&mut self, step: isize) {
        let Some(at) = self.at.checked_add_signed(step).filter(|&a| a < self.history.len()) else { return };
        self.at = at;
        (self.pane, self.page) = self.history[at];
        self.query.clear();
    }
}

/// The open window: its surface and the kit that draws it.
struct View {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    ui: Ui<Msg>,
    text: SharedText,
    compositor: KitCompositor,
    /// The images handed to the compositor (start page backgrounds), by id.
    images: HashMap<u64, wgpu::TextureView>,
    epoch: Instant,
    modifiers: Modifiers,
    /// The pointer (pt), while it is over the window.
    pointer: Option<Vec2>,
    /// The data version the last build showed.
    built: u64,
    /// The data version whose pictures the compositor has.
    pictures: u64,
    /// Build even if the kit does not ask (the config changed elsewhere, the theme).
    forced: bool,
    /// Present the frame again (the surface lost its content: a resize, an expose).
    stale: bool,
    last_frame: Option<Instant>,
    ime_allowed: bool,
    /// Our own frame: window buttons in the sidebar, the toolbar moves the window.
    custom_frame: bool,
}

/// Settings (see the module docs).
pub struct SettingsWindow {
    data: SettingsData,
    shell: Shell,
    /// Settings should be open (the window is made by [`SettingsWindow::create`]).
    wanted: bool,
    view: Option<View>,
}

impl Deref for SettingsWindow {
    type Target = SettingsData;

    fn deref(&self) -> &SettingsData {
        &self.data
    }
}

impl DerefMut for SettingsWindow {
    fn deref_mut(&mut self) -> &mut SettingsData {
        &mut self.data
    }
}

impl Default for SettingsWindow {
    fn default() -> Self {
        Self::new()
    }
}

/// Where the search field is (it takes the keyboard when the window opens).
const SEARCH_FIELD: &str = "settings/leading/pane/sidebar/find/search";

impl SettingsWindow {
    pub fn new() -> Self {
        let data = SettingsData { start_language: Some(axion_i18n::language()), ..SettingsData::default() };
        Self { data, shell: Shell::new(), wanted: false, view: None }
    }

    pub fn is_open(&self) -> bool {
        self.wanted
    }

    /// Opens Settings (or brings its window to the front).
    pub fn open(&mut self) {
        self.wanted = true;
        if let Some(view) = &self.view {
            view.window.focus_window();
        }
    }

    pub fn close(&mut self) {
        self.wanted = false;
        self.view = None;
        self.shell.announced = None;
    }

    /// The pane that shows (or shows when it opens).
    pub fn pane(&self) -> PaneId {
        self.shell.pane
    }

    /// Opens at this place next (or now, when it is open).
    pub fn set_category(&mut self, category: Category) {
        self.select_page(category.pane(), category.page());
    }

    pub fn select(&mut self, pane: PaneId) {
        self.select_page(pane, None);
    }

    /// Opens at a sub-page of `pane` (`None`: the pane itself).
    pub fn select_page(&mut self, pane: PaneId, page: Option<&'static str>) {
        self.shell.open(pane, page);
        self.invalidate();
    }

    /// Opens on the details of one site (the page info popover's "Site settings").
    pub fn open_site_details(&mut self, host: &str) {
        self.shell.drafts.insert(site_settings::DETAIL, host.to_owned());
        self.select(PaneId::Websites);
    }

    /// Capture aid: shows the pane of the sheet `name` with the sheet open (`clear-data`,
    /// `website-data`, `add-engine`, `reset-websites`). False for an unknown name.
    pub fn open_sheet(&mut self, name: &str) -> bool {
        let (pane, draft) = match name {
            "clear-data" => (PaneId::Privacy, privacy::CLEAR_SHEET),
            "website-data" => (PaneId::Privacy, privacy::DATA_SHEET),
            "add-engine" => (PaneId::Search, search::ADD_SHEET),
            "reset-websites" => (PaneId::Websites, site_settings::RESET_SHEET),
            _ => return false,
        };
        self.shell.drafts.insert(draft, String::new());
        self.select(pane);
        true
    }

    /// Types `text` into the search field (capture aid).
    pub fn search_for(&mut self, text: &str) {
        self.shell.query = text.to_owned();
        self.invalidate();
    }

    /// Something the window shows changed elsewhere (the config, a reload): it builds again.
    pub fn invalidate(&mut self) {
        self.data.touch();
    }

    /// The main window has no settings rows any more: right clicks in it never land on one.
    pub fn setting_at(&self, _ui: &axion_ui::Ui, _p: Vec2) -> Option<SettingRef> {
        None
    }

    pub fn is_default(&self, setting: SettingRef, config: &Config) -> bool {
        schema::find(setting.0).is_none_or(|s| s.is_default(config))
    }

    pub fn reset(&mut self, setting: SettingRef, config: &mut Config) -> Option<Outcome> {
        let s = schema::find(setting.0)?;
        s.reset(config);
        self.invalidate();
        Some(Outcome::Changed)
    }

    // ---- the window ----

    /// The window has to be made (it needs the event loop: [`SettingsWindow::create`]).
    pub fn needs_window(&self) -> bool {
        self.wanted && self.view.is_none()
    }

    pub fn id(&self) -> Option<WindowId> {
        self.view.as_ref().map(|v| v.window.id())
    }

    /// Makes the window, centred over `parent`; `quiet` (test runs): it neither takes the
    /// focus nor shows up on the desktop (it still draws, for captures).
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        &mut self,
        event_loop: &ActiveEventLoop,
        gpu: (&wgpu::Instance, &wgpu::Adapter, &wgpu::Device, &wgpu::Queue),
        config: &Config,
        dark: bool,
        parent: &Window,
        quiet: bool,
    ) -> Result<()> {
        let (instance, adapter, device, queue) = gpu;
        let tokens = &config.controls.settings;
        let custom_frame = config.window.decorations != WindowDecorations::System;
        let size = LogicalSize::new(tokens.width, tokens.height);
        let attributes = Window::default_attributes()
            .with_title(tr("Axion Settings"))
            .with_window_icon(crate::app_icon::window_icon(crate::app_icon::Variant::Light))
            .with_decorations(!custom_frame)
            .with_resizable(true)
            .with_min_inner_size(LogicalSize::new(tokens.min_width, tokens.min_height))
            .with_inner_size(size)
            .with_active(!quiet);
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland as _;
            attributes.with_name("axion", "axion-settings")
        };
        let window = Arc::new(event_loop.create_window(attributes).context("opening the Settings window")?);
        // Centred over the browser window (X11; Wayland places windows itself).
        if let Ok(at) = parent.outer_position() {
            let outer = parent.outer_size();
            let own = window.outer_size();
            let x = at.x + (outer.width as i32 - own.width as i32) / 2;
            let y = at.y + (outer.height as i32 - own.height as i32) / 2;
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
        if quiet {
            window.set_minimized(true);
        }
        let surface = instance.create_surface(window.clone()).context("Settings window surface")?;
        let caps = surface.get_capabilities(adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .context("the GPU cannot draw into the Settings window")?;
        let alpha_mode = if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto)
        };
        // Never wait for vsync here: the browser window does, and both draw on one thread.
        let present_mode = [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
            .into_iter()
            .find(|m| caps.present_modes.contains(m))
            .unwrap_or(wgpu::PresentMode::Fifo);
        let inner = window.inner_size();
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: inner.width.max(1),
            height: inner.height.max(1),
            present_mode,
            desired_maximum_frame_latency: 1,
            alpha_mode,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(device, &surface_config);
        let theme = KitTheme::from_config(config, scheme(dark));
        let text = SharedText::new(TextEngine::new());
        text.borrow_mut().set_theme(&theme);
        let mut ui = Ui::new(theme);
        ui.set_text_measure(Box::new(text.clone()));
        ui.set_strict(cfg!(debug_assertions));
        // Typing right away searches.
        ui.set_focus(Some(Ui::<Msg>::key_for(SEARCH_FIELD)));
        self.view = Some(View {
            window,
            surface,
            surface_config,
            device: device.clone(),
            queue: queue.clone(),
            ui,
            text,
            compositor: KitCompositor::new(device, queue),
            images: HashMap::new(),
            epoch: Instant::now(),
            modifiers: Modifiers::default(),
            pointer: None,
            built: u64::MAX,
            pictures: u64::MAX,
            forced: true,
            stale: true,
            last_frame: None,
            ime_allowed: false,
            custom_frame,
        });
        Ok(())
    }

    /// Light or dark changed, or the config's theme tokens.
    pub fn set_theme(&mut self, config: &Config, dark: bool) {
        let Some(view) = &mut self.view else { return };
        let theme = KitTheme::from_config(config, scheme(dark));
        view.text.borrow_mut().set_theme(&theme);
        view.ui.set_theme(theme);
        view.forced = true;
    }

    /// A winit event of the window; what the browser must do comes back.
    pub fn window_event(&mut self, event: WindowEvent, config: &Config) {
        let Some(view) = &mut self.view else { return };
        let scale = view.window.scale_factor() as f32;
        match event {
            WindowEvent::CloseRequested => self.close(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    view.surface_config.width = size.width;
                    view.surface_config.height = size.height;
                    view.surface.configure(&view.device, &view.surface_config);
                    view.stale = true;
                }
            }
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::RedrawRequested => view.stale = true,
            WindowEvent::ModifiersChanged(m) => {
                view.modifiers = crate::input::modifiers(m.state());
                view.ui.push_input(InputEvent::Modifiers(view.modifiers));
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = Vec2::new(position.x as f32, position.y as f32) / scale;
                view.pointer = Some(p);
                view.ui.push_input(InputEvent::PointerMoved([p.x, p.y]));
                if view.custom_frame
                    && let Some(direction) = edge(view, p, config)
                {
                    view.window.set_cursor(CursorIcon::from(direction));
                }
            }
            WindowEvent::CursorLeft { .. } => {
                view.pointer = None;
                view.ui.push_input(InputEvent::PointerLeft);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = crate::kit_host::pointer_button(button) else { return };
                let pressed = state == ElementState::Pressed;
                if pressed
                    && button == PointerButton::Primary
                    && view.custom_frame
                    && let Some(p) = view.pointer
                {
                    // Our own frame: the edges resize, free toolbar space moves the window.
                    if let Some(direction) = edge(view, p, config) {
                        let _ = view.window.drag_resize_window(direction);
                        return;
                    }
                    let toolbar = view.ui.theme().theme.controls.settings.toolbar_height;
                    if p.y < toolbar && view.ui.hit_test([p.x, p.y]).is_none() {
                        let _ = view.window.drag_window();
                        return;
                    }
                }
                view.ui.push_input(InputEvent::PointerButton { button, pressed });
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => Vec2::new(x, y) * crate::browser::LINE_SCROLL,
                    MouseScrollDelta::PixelDelta(p) => Vec2::new(p.x as f32, p.y as f32) / scale,
                };
                // The kit's content moves up for a positive y; a wheel turned down sends negative.
                view.ui.push_input(InputEvent::Scroll([-delta.x, -delta.y]));
                if phase == winit::event::TouchPhase::Ended {
                    view.ui.push_input(InputEvent::ScrollEnd);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(chord) = crate::input::chord(&event, view.modifiers) {
                    let pressed = event.state.is_pressed();
                    view.ui.push_input(InputEvent::Key { chord, pressed });
                    let typing = !view.modifiers.ctrl && !view.modifiers.logo;
                    if pressed
                        && typing
                        && let Some(text) = event.text.as_deref().filter(|t| !t.chars().all(char::is_control))
                    {
                        view.ui.push_input(InputEvent::Text(text.to_owned()));
                    }
                }
            }
            WindowEvent::Ime(ime) => {
                use winit::event::Ime;
                match ime {
                    Ime::Preedit(text, cursor) => view.ui.push_input(InputEvent::Preedit { text, cursor }),
                    Ime::Commit(text) => {
                        view.ui.push_input(InputEvent::Preedit { text: String::new(), cursor: None });
                        view.ui.push_input(InputEvent::Text(text));
                    }
                    Ime::Disabled => {
                        view.ui.push_input(InputEvent::Preedit { text: String::new(), cursor: None })
                    }
                    Ime::Enabled => {}
                }
            }
            WindowEvent::Focused(active) => view.ui.push_input(InputEvent::WindowFocused(active)),
            _ => {}
        }
    }

    /// When the window wants to build next (a running animation, a kit timer).
    pub fn wake_at(&self) -> Option<Instant> {
        let view = self.view.as_ref()?;
        let time = view.epoch.elapsed().as_secs_f32();
        if view.ui.wants_frame(time) || view.forced || view.built != self.data.version {
            return Some(view.last_frame.map_or_else(Instant::now, |t| t + frame_interval(&view.window)));
        }
        let at = view.ui.next_wake()?;
        Some(view.epoch + Duration::from_secs_f32(at.max(0.0)))
    }

    /// Builds and draws the window when something changed (at most once per display refresh);
    /// what the browser must do comes back.
    pub fn tick(&mut self, config: &mut Config, keymap: &Keymap) -> Vec<Outcome> {
        let Self { data, shell, view, .. } = self;
        let Some(v) = view else { return Vec::new() };
        let now = Instant::now();
        let time = v.epoch.elapsed().as_secs_f32();
        let size = v.window.inner_size();
        let scale = v.window.scale_factor() as f32;
        let viewport = [size.width as f32 / scale, size.height as f32 / scale];
        let resized = v.ui.frame_info().viewport != viewport || v.ui.frame_info().scale != scale;
        let wanted = resized || v.forced || v.built != data.version || v.ui.wants_frame(time);
        if wanted && v.last_frame.is_some_and(|t| now < t + frame_interval(&v.window)) && !resized {
            // Too soon after the last frame: `wake_at` says when.
            return Vec::new();
        }
        let mut outcomes = Vec::new();
        if wanted {
            if v.built != data.version {
                start_page::register_images(&mut v.compositor, &mut v.images, data);
            }
            v.forced = false;
            v.built = data.version;
            v.last_frame = Some(now);
            let decorations = v.custom_frame;
            let colors = WindowButtonColors::from_config(&config.window);
            let submitted = shell.submitted.take();
            let info = FrameInfo { viewport, scale, time };
            v.ui.frame(info, |ui| screen(ui, shell, config, data, submitted, decorations, colors));
            let messages: Vec<Msg> = v.ui.drain_messages().collect();
            let keys: Vec<Chord> = v.ui.drain_unhandled_keys().collect();
            if v.ui.take_changed() {
                outcomes.push(Outcome::Changed);
            }
            let mut close = false;
            for msg in messages {
                match msg {
                    Msg::Select(pane) => shell.select(pane),
                    Msg::Page(pane, page) => shell.open(pane, Some(page)),
                    Msg::Run(outcome) => outcomes.push(outcome),
                    Msg::LanguageLater => data.postpone_language(config),
                    Msg::Submit(draft) => shell.submitted = Some(draft),
                    Msg::ClearWireGuardImport => data.wireguard_import = None,
                    Msg::Back => shell.go(-1),
                    Msg::Forward => shell.go(1),
                    Msg::CloseWindow => close = true,
                    Msg::MinimizeWindow => v.window.set_minimized(true),
                    Msg::ZoomWindow => v.window.set_maximized(!v.window.is_maximized()),
                }
                v.forced = true;
            }
            for chord in keys {
                match keymap.action_for(&chord) {
                    Some(KeyAction::CloseTab | KeyAction::CloseWindow | KeyAction::OpenSettings) => {
                        close = true
                    }
                    Some(KeyAction::Find | KeyAction::FocusAddressBar) => {
                        v.ui.set_focus(Some(Ui::<Msg>::key_for(SEARCH_FIELD)));
                        v.forced = true;
                    }
                    Some(KeyAction::Back) => {
                        shell.go(-1);
                        v.forced = true;
                    }
                    Some(KeyAction::Forward) => {
                        shell.go(1);
                        v.forced = true;
                    }
                    _ if chord.key == Key::Named("Escape".into()) && !shell.query.is_empty() => {
                        shell.query.clear();
                        v.forced = true;
                    }
                    _ => {}
                }
            }
            if shell.announced != Some(shell.pane) {
                shell.announced = Some(shell.pane);
                outcomes.extend(pane_opened(shell.pane));
            }
            sync_cursor_and_ime(v);
            if close {
                self.close();
                return outcomes;
            }
        }
        // Idle: no GPU work at all.
        if !wanted && !v.stale {
            return outcomes;
        }
        if v.pictures != data.version {
            v.pictures = data.version;
            register_pictures(&mut v.compositor, data);
        }
        let list = v.ui.draw_list();
        let params = glass_params(v.ui.theme(), list.scale);
        let frame = KitFrame { list, pages: &[], pages_changed: false, glass: Some(&params) };
        let drew = v.compositor.render(frame, &mut v.text.borrow_mut()).is_some();
        if drew || v.stale {
            present(v);
        }
        outcomes
    }

    /// The window's last frame as sRGB RGBA8 (captures).
    pub fn read_back(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.view.as_ref()?.compositor.read_back()
    }
}

/// What the browser sends when a pane opens: the lists it reads only on demand (sites with
/// settings of their own, website data and the cache's size).
fn pane_opened(pane: PaneId) -> Vec<Outcome> {
    match pane {
        PaneId::Privacy => vec![Outcome::DataPage, Outcome::Prefs(PrefsRequest::Refresh)],
        PaneId::Websites => vec![Outcome::Prefs(PrefsRequest::Refresh)],
        _ => Vec::new(),
    }
}

fn scheme(dark: bool) -> Scheme {
    if dark { Scheme::Dark } else { Scheme::Light }
}

/// One display refresh of the window's monitor.
fn frame_interval(window: &Window) -> Duration {
    let millihertz = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).unwrap_or(60_000);
    Duration::from_secs_f64(1000.0 / f64::from(millihertz.max(1)))
}

/// The resize edge under `p` (pt) of a window with our own frame.
fn edge(view: &View, p: Vec2, config: &Config) -> Option<ResizeDirection> {
    if view.window.is_maximized() {
        return None;
    }
    let size = view.window.inner_size();
    let scale = view.window.scale_factor() as f32;
    let (w, h) = (size.width as f32 / scale, size.height as f32 / scale);
    let b = config.window.resize_border_px;
    let (left, right, top, bottom) = (p.x < b, p.x > w - b, p.y < b, p.y > h - b);
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return None,
    })
}

fn sync_cursor_and_ime(view: &mut View) {
    let cursor = match view.ui.cursor() {
        CursorShape::Default => CursorIcon::Default,
        CursorShape::Pointer => CursorIcon::Pointer,
        CursorShape::Text => CursorIcon::Text,
        CursorShape::Grab => CursorIcon::Grab,
        CursorShape::Grabbing => CursorIcon::Grabbing,
        CursorShape::ResizeColumn => CursorIcon::ColResize,
        CursorShape::ResizeRow => CursorIcon::RowResize,
    };
    view.window.set_cursor(cursor);
    let area = view.ui.ime_area();
    if area.is_some() != view.ime_allowed {
        view.ime_allowed = area.is_some();
        view.window.set_ime_allowed(view.ime_allowed);
    }
    if let Some(area) = area {
        view.window.set_ime_cursor_area(
            winit::dpi::LogicalPosition::new(area.x, area.y),
            LogicalSize::new(area.w, area.h),
        );
    }
}

fn present(view: &mut View) {
    let frame = match view.surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
        wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
            view.surface.configure(&view.device, &view.surface_config);
            view.stale = true;
            return;
        }
        _ => return,
    };
    // The compositor's frame has the window's size only when the list was laid out for it.
    let target = view.compositor.target().map(|t| (t.width(), t.height()));
    if target != Some((view.surface_config.width, view.surface_config.height)) {
        view.stale = true;
        return;
    }
    let output = frame.texture.create_view(&Default::default());
    view.compositor.present(&output, view.surface_config.format);
    view.queue.present(frame);
    view.stale = false;
}

// ---------------------------------------------------------------------------------------------
// The screen

/// The sidebar's groups of panes (the account row is above them).
const GROUPS: [&[PaneId]; 3] = [
    &[PaneId::General, PaneId::Appearance, PaneId::Tabs, PaneId::StartPage, PaneId::Search],
    &[PaneId::Privacy, PaneId::Passwords, PaneId::Websites],
    &[PaneId::Advanced, PaneId::About],
];

/// The ids panes draw pictures with (`PaintOp::Image`).
pub const ACCOUNT_PHOTO_IMAGE: u64 = 1;
pub const ABOUT_ICON_IMAGE: u64 = 2;

/// Hands the compositor the pictures the panes show (the account photo, the app icon).
fn register_pictures(compositor: &mut KitCompositor, data: &SettingsData) {
    let pictures = [
        (ACCOUNT_PHOTO_IMAGE, data.account.picture.as_ref()),
        (ABOUT_ICON_IMAGE, data.about.as_ref().and_then(|a| a.icon.as_ref())),
    ];
    for (id, picture) in pictures {
        match picture {
            Some((view, _)) => {
                let srgb = view.texture().format().is_srgb();
                compositor.set_image(id, view.clone(), srgb);
            }
            None => compositor.remove_image(id),
        }
    }
}

fn screen(
    ui: &mut Ui<Msg>,
    shell: &mut Shell,
    config: &mut Config,
    data: &SettingsData,
    submitted: Option<&'static str>,
    custom_frame: bool,
    colors: WindowButtonColors,
) {
    let tokens = ui.theme().theme.controls.settings.clone();
    let searching = !shell.query.trim().is_empty();
    ui.split_view("settings", |ui| {
        ui.sidebar("sidebar", |ui| {
            ui.row("top", |ui| {
                if custom_frame {
                    ui.window_buttons("lights")
                        .colors(colors)
                        .on_close(Msg::CloseWindow)
                        .on_minimize(Msg::MinimizeWindow)
                        .on_zoom(Msg::ZoomWindow);
                }
            })
            .height(tokens.toolbar_height)
            .padding_x(tokens.search_inset * 2.0);
            ui.row("find", |ui| {
                ui.search_field("search", &mut shell.query).placeholder(tr("Search")).grow(1.0);
            })
            .padding_x(tokens.search_inset)
            .padding_y(tokens.search_gap);
            ui.scroll_view("items", |ui| {
                let account = &data.account;
                let name = if account.name.is_empty() { tr("Account") } else { account.name.as_str() };
                ui.sidebar_section("account", |ui| {
                    let item = ui
                        .sidebar_item("account", name)
                        .icon_tile(Icon::Person, Swatch::Color(account.color))
                        .selected(!searching && shell.pane == PaneId::Account);
                    if item.clicked() {
                        shell.select(PaneId::Account);
                    }
                });
                for (i, group) in GROUPS.iter().enumerate() {
                    ui.sidebar_section(("group", i as u64), |ui| {
                        for &id in *group {
                            let pane = schema::get(id);
                            let item = ui
                                .sidebar_item(id.key(), tr(pane.title))
                                .icon_tile(pane.icon, Swatch::Hue(pane.hue))
                                .selected(!searching && shell.pane == id);
                            if item.clicked() {
                                shell.select(id);
                            }
                        }
                    });
                }
            })
            .grow(1.0);
        })
        .width(tokens.sidebar_width)
        .fill_height();
    })
    .trailing(|ui| {
        let pane = schema::get(shell.pane);
        let (back, forward) = (shell.can_go(-1), shell.can_go(1));
        ui.row("toolbar", |ui| {
            ui.glass_group("nav", |ui| {
                ui.toolbar_button("back", Icon::ChevronLeft).enabled(back).on_click(Msg::Back);
                ui.toolbar_button("forward", Icon::ChevronRight).enabled(forward).on_click(Msg::Forward);
            })
            .dividers();
            let page = shell.page.and_then(|key| pane.page(key));
            let title = match page {
                _ if searching => tr("Search Results"),
                Some(page) => tr(page.title),
                None => tr(pane.title),
            };
            ui.label(title).emphasized();
        })
        .height(tokens.toolbar_height)
        .padding_x(tokens.header_gap)
        .gap(tokens.header_gap)
        .fill(ColorRole::ContentBackground);
        let mut drafts = std::mem::take(&mut shell.drafts);
        let mut ctx = schema::Ctx { config, data, drafts: &mut drafts, submitted };
        if searching {
            ui.scroll_view("results", |ui| schema::draw_results(ui, shell.query.trim(), &mut ctx))
                .hard_edge()
                .grow(1.0)
                .fill(ColorRole::ContentBackground);
        } else {
            let key = format!("pane-{}-{}", shell.pane.key(), shell.page.unwrap_or(""));
            ui.scroll_view(key, |ui| schema::draw_pane(ui, pane, shell.page, &mut ctx))
                .hard_edge()
                .grow(1.0)
                .fill(ColorRole::ContentBackground);
        }
        shell.drafts = drafts;
    })
    .grow(1.0);
}

#[cfg(test)]
mod tests {
    use axion_kit::EstimateMeasure;

    use super::*;

    fn build(shell: &mut Shell, config: &mut Config, data: &SettingsData) -> Ui<Msg> {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(config, Scheme::Light));
        ui.set_text_measure(Box::new(EstimateMeasure::default()));
        let info = FrameInfo { viewport: [860.0, 640.0], scale: 1.0, time: 0.0 };
        let colors = WindowButtonColors::default();
        ui.frame(info, |ui| screen(ui, shell, config, data, None, true, colors));
        ui
    }

    /// Clicks the widget whose path ends with `suffix` (building a frame for the press and
    /// one for the release).
    fn click(ui: &mut Ui<Msg>, suffix: &str, shell: &mut Shell, config: &mut Config, data: &SettingsData) {
        let path = ui.key_paths().into_iter().find(|p| p.ends_with(suffix));
        let path = path.unwrap_or_else(|| panic!("no {suffix} in {:?}", ui.key_paths()));
        let rect = ui.rect_of(Ui::<Msg>::key_for(&path)).expect("laid out");
        let colors = WindowButtonColors::default();
        let mut time = 0.1;
        for pressed in [true, false] {
            ui.push_input(InputEvent::PointerMoved(rect.center()));
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
            let info = FrameInfo { viewport: [860.0, 640.0], scale: 1.0, time };
            ui.frame(info, |ui| screen(ui, shell, config, data, None, true, colors));
            time += 0.1;
        }
    }

    #[test]
    fn a_sidebar_click_shows_the_pane_and_a_switch_writes_the_config() {
        let mut config = Config::default();
        let data = SettingsData::default();
        let mut shell = Shell::new();
        let mut ui = build(&mut shell, &mut config, &data);
        click(&mut ui, "/items/viewport/content/group-0/tabs", &mut shell, &mut config, &data);
        assert_eq!(shell.pane, PaneId::Tabs);
        shell.select(PaneId::General);
        let colors = WindowButtonColors::default();
        let info = FrameInfo { viewport: [860.0, 640.0], scale: 1.0, time: 1.0 };
        ui.frame(info, |ui| screen(ui, &mut shell, &mut config, &data, None, true, colors));
        let before = config.downloads.ask_where_to_save;
        let _ = ui.take_changed();
        click(&mut ui, "downloads.ask_where_to_save/controls/switch", &mut shell, &mut config, &data);
        assert_eq!(config.downloads.ask_where_to_save, !before);
        assert!(ui.take_changed(), "a change makes the browser apply and save");
    }

    #[test]
    fn every_pane_builds_and_is_reachable_from_the_sidebar() {
        let mut config = Config::default();
        let data = SettingsData::default();
        for id in PaneId::ALL {
            let mut shell = Shell::new();
            shell.select(id);
            let ui = build(&mut shell, &mut config, &data);
            assert!(ui.violations().is_empty(), "{id:?}: {:?}", ui.violations());
            let paths = ui.key_paths();
            let item = paths.iter().any(|p| p.ends_with(&format!("/{}", id.key())) && p.contains("/items/"));
            assert!(item, "{id:?} has no sidebar item");
            assert!(paths.iter().any(|p| p.contains(&format!("pane/{}", id.key())) || p.contains("/header")));
        }
    }

    #[test]
    fn every_sub_page_builds_and_opens_from_its_pane() {
        let mut config = Config::default();
        let data = SettingsData::default();
        for pane in schema::all() {
            for page in &pane.pages {
                let mut shell = Shell::new();
                shell.select(pane.id);
                let mut ui = build(&mut shell, &mut config, &data);
                click(&mut ui, &format!("/pages/box/{}", page.key), &mut shell, &mut config, &data);
                for msg in ui.drain_messages() {
                    if let Msg::Page(pane, page) = msg {
                        shell.open(pane, Some(page));
                    }
                }
                assert_eq!((shell.pane, shell.page), (pane.id, Some(page.key)));
                let ui = build(&mut shell, &mut config, &data);
                assert!(ui.violations().is_empty(), "{}: {:?}", page.key, ui.violations());
                shell.go(-1);
                assert_eq!(shell.page, None, "Back returns to the pane");
            }
        }
    }

    #[test]
    fn network_and_hardware_open_their_sub_pages() {
        let mut settings = SettingsWindow::new();
        settings.set_category(Category::Network);
        assert_eq!((settings.shell.pane, settings.shell.page), (PaneId::Advanced, Some(advanced::NETWORK)));
        settings.set_category(Category::Hardware);
        assert_eq!(settings.shell.page, Some(advanced::HARDWARE));
    }

    #[test]
    fn the_search_field_is_where_focus_goes() {
        let mut config = Config::default();
        let ui = build(&mut Shell::new(), &mut config, &SettingsData::default());
        assert!(ui.key_paths().iter().any(|p| p == SEARCH_FIELD), "{:?}", ui.key_paths());
    }

    #[test]
    fn searching_shows_config_only_keys() {
        let mut config = Config::default();
        let mut shell = Shell::new();
        shell.query = "middle click".into();
        let ui = build(&mut shell, &mut config, &SettingsData::default());
        assert!(ui.key_paths().iter().any(|p| p.ends_with("tabs.middle_click_closes_tab")));
    }

    #[test]
    fn history_goes_back_and_forward() {
        let mut shell = Shell::new();
        shell.select(PaneId::Tabs);
        shell.select(PaneId::About);
        shell.go(-1);
        assert_eq!(shell.pane, PaneId::Tabs);
        shell.go(1);
        assert_eq!(shell.pane, PaneId::About);
        shell.go(1);
        assert_eq!(shell.pane, PaneId::About);
    }

    #[test]
    fn places_land_on_panes() {
        assert_eq!(Category::Shields.pane(), PaneId::Privacy);
        assert_eq!(Category::Network.pane(), PaneId::Advanced);
    }
}

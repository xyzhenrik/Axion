//! Settings: one large panel centred in the browser window, like a macOS app's big modal panel
//! holding System Settings (docs/macos plan §6, design spec §5; user decision 2). A sidebar
//! with a search field, the account row and the panes, the chosen pane on the right: its
//! header and grouped boxes of rows. The window behind dims; the round glass button in the
//! panel's top left corner or Esc closes it.
//!
//! - **What is shown** is data: every pane, section and setting is written down in
//!   [`schema`] (how to add one: that module's docs). This file is only the panel around it.
//! - **In the browser window's kit:** `browser/screens/settings.rs` builds the panel there (a
//!   modal screen: the kit has the keyboard while it is open). It edits the browser's own
//!   `Config`, so a change applies at once through the browser's usual path
//!   ([`Outcome::Changed`]: apply, then save `config.toml` a moment later, only the values that
//!   differ from the defaults), and buttons hand the browser an [`Outcome`] (accounts,
//!   passwords, updates need its state). It builds only when something changed and costs
//!   nothing while idle; the page under it keeps playing.
//! - What the browser knows and the panes show (the account, the default browser, update
//!   state…) arrives through [`SettingsData`]'s setters (the panel derefs to it).

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;

use axion_config::{Action as KeyAction, Color, Config};
use axion_engine::PermissionKind;
use axion_i18n::{tr, tr_fmt};
use axion_kit::controls::picker::Swatch;
use axion_kit::{Align, ColorRole, ControlSize, Icon, Ink, Justify, Level, PaintOp, TextRole, Ui};
use axion_ui::taffy::{LengthPercentageAuto, Position};
use glam::Vec2;
use zeroize::Zeroizing;

use crate::default_browser::State as DefaultState;
use crate::home::Image;
use crate::update::{AboutInfo, RunInfo};

mod about;
mod accessibility;
mod accounts;
mod advanced;
mod appearance;
pub(crate) use appearance::{ACCENT, Accent};
mod exchange;
mod fonts;
mod general;
mod import;
mod keyboard;
mod languages;
mod media;
mod network;
mod passwords;
mod performance;
mod prefs;
pub(crate) mod privacy;
pub mod schema;
mod search;
mod search_engines;
mod shared;
pub(crate) mod site_settings;
mod start_page;
mod startup;
pub mod status;
mod sync;
mod tabs;

pub use accessibility::startup_switches;
pub use accounts::AccountEntry;
pub use exchange::{ExchangeRequest, ExchangeView};
pub use fonts::font_prefs;
pub use import::{ImportRequest, ImportSource, ImportStatus, ImportView};
pub use languages::{DICTIONARIES, accept_languages, spell_dictionaries, valid_word};
pub use network::{ConnectionDraft, ConnectionRow, NetRequest};
pub use performance::{capped_rate, dns_prefs, energy_saver_active, on_battery, read_supplies};
pub use prefs::PrefsRequest;
pub use schema::PaneId;
pub use search_engines::keyword_url;
pub(crate) use shared::{shortcut_actions, shortcut_group, shortcut_name};
pub use site_settings::{
    CONTENT_PREFIX, READER_AUTO_KEY, SHIELDS_KEY, SiteKind, SiteRow, SiteSources, TRANSLATE_AUTO_KEY,
    ZOOM_KEY, build_rows, choice_value, origins, popup_decision,
};
pub use startup::{StartupPlan, startup_plan};
pub use sync::{SyncRequest, SyncView};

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
    /// One of Axion's built-in landscapes (cannot be deleted).
    pub builtin: bool,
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
            Category::Media => PaneId::Media,
            Category::Reading | Category::Keyboard | Category::Network | Category::Hardware => {
                PaneId::Advanced
            }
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
    /// Open `axion://drm/`: the Widevine and codec diagnostics.
    OpenDrmPage,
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
    /// Download the Safe Browsing lists again.
    UpdateSafeLists,
    /// Settings opened the filter lists: tell it where the update is.
    RefreshFilterLists,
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
    /// Weather: the city field's text changed, a suggestion was clicked (its index), Return.
    CityText(String),
    CityPick(usize),
    CitySubmit,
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
    /// About: go back to the version the last update replaced.
    RollbackUpdate,
    CancelUpdate,
    DismissUpdate,
    RetryUpdate,
    /// Hardware and About: copy the diagnostics (GPU summary, log header, last log lines) to the
    /// clipboard.
    CopyDiagnostics,
    /// About: open the folder of the log files.
    ShowLogs,
    /// Relaunch Axion to apply settings read at start (language, hardware).
    RestartAxion,
    /// Import from another browser or a file.
    Import(ImportRequest),
    /// Export or import bookmarks and history as files.
    Exchange(ExchangeRequest),
    /// A request of the Sync section of Account.
    Sync(SyncRequest),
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
    /// The choice was handed to the system's own settings (Windows: Default apps), where the
    /// user finishes it.
    pub handed_to_system: bool,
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
    /// The filter lists' update state and times (Privacy > Filter Lists).
    pub filter_lists: status::FilterListsView,
    /// The Safe Browsing lists' update state and what is loaded (Privacy > Safe Browsing).
    pub safe_lists: status::SafeListsView,
    /// When a button's action last ran (unix seconds), by the row's name: its inline result.
    pub action_done: HashMap<&'static str, u64>,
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
    /// The spelling dictionaries and whether each is installed (Advanced › Languages).
    pub dictionaries: Vec<crate::spellcheck::DictRow>,
    /// This Chromium has no Secure DNS preference to set.
    pub dns_unavailable: bool,
    pub import: ImportView,
    /// Export/import of bookmarks and history (General).
    pub exchange: ExchangeView,
    /// Sync (Account): the status line and whether the passphrase is known.
    pub sync: SyncView,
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
    /// The Weather city field: its text and the suggestions under it.
    pub city: crate::home::city::CityView,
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

    /// The city field changed (typing, an answer, a choice).
    pub fn set_city(&mut self, view: crate::home::city::CityView) {
        if self.city != view {
            self.city = view;
            self.touch();
        }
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

    pub fn set_safe_lists(&mut self, view: status::SafeListsView) {
        if self.safe_lists != view {
            self.safe_lists = view;
            self.touch();
        }
    }

    pub fn set_filter_lists(&mut self, view: status::FilterListsView) {
        if self.filter_lists != view {
            self.filter_lists = view;
            self.touch();
        }
    }

    /// A button's action just ran: its row says so.
    pub fn set_action_done(&mut self, row: &'static str, at: u64) {
        self.action_done.insert(row, at);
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

    /// The listed sites (the rows of the Website Data sheet).
    pub fn site_data_hosts(&self) -> Vec<String> {
        self.site_data.iter().flatten().map(|(host, _)| host.clone()).collect()
    }

    /// Takes removed sites off the list at once (all of them when `all`).
    pub fn forget_site_data(&mut self, hosts: &[String], all: bool) {
        if let Some(sites) = &mut self.site_data {
            sites.retain(|(host, _)| !all && !hosts.contains(host));
            self.touch();
        }
    }

    pub fn set_site_permissions(&mut self, decisions: Vec<(String, PermissionKind, bool)>) {
        self.site_permissions = decisions;
        self.touch();
    }

    /// The browser's list of sites with custom settings.
    pub fn set_dictionaries(&mut self, rows: Vec<crate::spellcheck::DictRow>) {
        self.dictionaries = rows;
        self.touch();
    }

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

    pub fn set_exchange(&mut self, busy: bool, status: Option<ImportStatus>) {
        let view = ExchangeView { busy, status };
        if self.exchange != view {
            self.exchange = view;
            self.touch();
        }
    }

    pub fn set_sync_view(&mut self, view: SyncView) {
        if self.sync != view {
            self.sync = view;
            self.touch();
        }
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
// The panel

/// What the panel's widgets send.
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
    /// The close button, or Esc.
    Close,
}

/// Which pane (and sub-page) shows, what is being searched, and the panel's history of them.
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

/// Where the panes' pictures go (the browser window's kit host).
pub trait ImageSink {
    fn set_image(&mut self, id: u64, view: wgpu::TextureView, srgb_view: bool);
    fn remove_image(&mut self, id: u64);
}

impl<M> ImageSink for crate::kit_host::KitHost<M> {
    fn set_image(&mut self, id: u64, view: wgpu::TextureView, srgb_view: bool) {
        crate::kit_host::KitHost::set_image(self, id, view, srgb_view);
    }

    fn remove_image(&mut self, id: u64) {
        crate::kit_host::KitHost::remove_image(self, id);
    }
}

/// What a key no widget used does in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyUse {
    /// Settings did something with it.
    Used,
    /// The search field should take the keyboard.
    FocusSearch,
    /// Not Settings' key (the browser may still quit on it).
    Unused,
}

/// Settings (see the module docs).
pub struct SettingsPanel {
    data: SettingsData,
    shell: Shell,
    open: bool,
    /// A binding in the panel wrote the config in its last build.
    wrote: bool,
    /// The start page backgrounds registered with the kit, by id.
    images: HashMap<u64, wgpu::TextureView>,
    /// The data version whose pictures the kit has.
    pictures: u64,
    /// Messages of the last build, for the browser to hand to [`SettingsPanel::message`].
    posted: Vec<Msg>,
    /// Capture aid: scroll the pane by this much (pt) once it is laid out.
    scroll_later: Option<f32>,
}

impl Deref for SettingsPanel {
    type Target = SettingsData;

    fn deref(&self) -> &SettingsData {
        &self.data
    }
}

impl DerefMut for SettingsPanel {
    fn deref_mut(&mut self) -> &mut SettingsData {
        &mut self.data
    }
}

impl Default for SettingsPanel {
    fn default() -> Self {
        Self::new()
    }
}

/// The panel's key in the browser window's kit.
pub const PANEL: &str = "settings-panel";
/// Where the search field is (it takes the keyboard when the panel opens).
pub const SEARCH_FIELD: &str = "settings-panel/settings/leading/pane/sidebar/find/search";

impl SettingsPanel {
    pub fn new() -> Self {
        let data = SettingsData { start_language: Some(axion_i18n::language()), ..SettingsData::default() };
        Self {
            data,
            shell: Shell::new(),
            open: false,
            wrote: false,
            images: HashMap::new(),
            pictures: u64::MAX,
            posted: Vec::new(),
            scroll_later: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens Settings.
    pub fn open(&mut self) {
        self.open = true;
        self.data.touch();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.shell.drafts.remove(keyboard::CAPTURE);
        self.shell.announced = None;
        self.data.touch();
    }

    /// Changes whenever the panel should build again.
    pub fn version(&self) -> u64 {
        self.data.version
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
    /// `website-data`, `add-engine`, `reset-websites`, `keyboard-capture`, `keyboard-swap`). False
    /// for an unknown name.
    pub fn open_sheet(&mut self, name: &str) -> bool {
        let (pane, draft) = match name {
            "clear-data" => (PaneId::Privacy, privacy::CLEAR_SHEET),
            "website-data" => (PaneId::Privacy, privacy::DATA_SHEET),
            "add-engine" => (PaneId::Search, search::ADD_SHEET),
            "reset-websites" => (PaneId::Websites, site_settings::RESET_SHEET),
            // Keyboard: a row waiting for keys, and the question when a chord is taken.
            "keyboard-capture" => {
                self.shell.drafts.insert(keyboard::CAPTURE, "reopen_closed_tab".into());
                self.select(PaneId::Keyboard);
                return true;
            }
            "keyboard-swap" => {
                self.shell.drafts.insert(keyboard::SWAP_SHEET, "new_tab|Ctrl+W".into());
                self.select(PaneId::Keyboard);
                return true;
            }
            // Network & VPN: the "New Proxy" form (has a segmented control).
            "network-proxy" => {
                self.shell.open(PaneId::Advanced, Some(advanced::NETWORK));
                self.shell.drafts.insert("net.form", "proxy".into());
                self.shell.drafts.insert("net.saves", "0".into());
                return true;
            }
            _ => return false,
        };
        self.shell.drafts.insert(draft, String::new());
        self.select(pane);
        true
    }

    /// Capture aid: scroll the pane by `by` pt once it is laid out (the browser asks with
    /// [`SettingsPanel::take_scroll_later`] after a kit frame).
    pub fn scroll_later(&mut self, by: f32) {
        self.scroll_later = Some(by);
    }

    pub fn take_scroll_later(&mut self) -> Option<f32> {
        self.scroll_later.take()
    }

    /// Types `text` into the search field (capture aid).
    /// Capture aid: the text of Websites' search field.
    pub fn set_site_search(&mut self, text: &str) {
        self.shell.drafts.insert(site_settings::SEARCH_DRAFT, text.to_owned());
        self.invalidate();
    }

    pub fn search_for(&mut self, text: &str) {
        self.shell.query = text.to_owned();
        self.invalidate();
    }

    /// The Weather city field (see `SettingsData::set_city`).
    pub fn set_city(&mut self, view: crate::home::city::CityView) {
        self.data.set_city(view);
    }

    /// Something the panel shows changed elsewhere (the config, a reload): it builds again.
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

    // ---- in the browser window's kit (`browser/screens/settings.rs`) ----

    /// Builds the panel over a window of `window` (pt) while it is open.
    pub fn view(&mut self, ui: &mut Ui<Msg>, config: &mut Config, window: Vec2) {
        if !self.open {
            return;
        }
        let tokens = scaled_tokens(ui.theme());
        let frame = panel_frame(&tokens, window);
        let Self { data, shell, .. } = self;
        let submitted = shell.submitted.take();
        // What the panel's bindings write, apart from what other screens' did.
        let before = ui.take_changed();
        let mut open = true;
        ui.modal_panel(PANEL, &mut open, frame, tokens.radius, |ui| {
            ui.a11y_label_parent(tr("Settings"));
            screen(ui, shell, config, data, submitted, frame.w)
        });
        self.wrote |= ui.take_changed();
        if before {
            ui.mark_changed();
        }
        if !open {
            ui.send(Msg::Close);
        }
    }

    /// Keeps the messages of a build (see [`Ui::with_own_messages`]) for the browser.
    pub fn post(&mut self, messages: Vec<Msg>) {
        self.posted.extend(messages);
    }

    /// The messages kept by [`SettingsPanel::post`].
    pub fn take_posted(&mut self) -> Vec<Msg> {
        std::mem::take(&mut self.posted)
    }

    /// A message of the panel's widgets; what the browser must do comes back.
    pub fn message(&mut self, msg: Msg, config: &Config) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        match msg {
            Msg::Select(pane) => self.shell.select(pane),
            Msg::Page(pane, page) => self.shell.open(pane, Some(page)),
            Msg::Run(outcome) => outcomes.push(outcome),
            Msg::LanguageLater => self.data.postpone_language(config),
            Msg::Submit(draft) => self.shell.submitted = Some(draft),
            Msg::ClearWireGuardImport => self.data.wireguard_import = None,
            Msg::Back => self.shell.go(-1),
            Msg::Forward => self.shell.go(1),
            Msg::Close => self.close(),
        }
        self.data.touch();
        outcomes
    }

    /// After a kit frame: a config written by the panel, the lists a newly shown pane reads.
    pub fn take_outcomes(&mut self) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        if std::mem::take(&mut self.wrote) {
            outcomes.push(Outcome::Changed);
        }
        if self.open && self.shell.announced != Some(self.shell.pane) {
            self.shell.announced = Some(self.shell.pane);
            outcomes.extend(pane_opened(self.shell.pane));
        }
        outcomes
    }

    /// A key no widget of the kit used, while the panel is open (its keymap action, if any).
    pub fn key(&mut self, action: Option<KeyAction>) -> KeyUse {
        let used = match action {
            Some(KeyAction::CloseTab | KeyAction::CloseWindow | KeyAction::OpenSettings) => {
                self.close();
                KeyUse::Used
            }
            Some(KeyAction::Find | KeyAction::FocusAddressBar) => KeyUse::FocusSearch,
            Some(KeyAction::Back) => {
                self.shell.go(-1);
                KeyUse::Used
            }
            Some(KeyAction::Forward) => {
                self.shell.go(1);
                KeyUse::Used
            }
            _ => KeyUse::Unused,
        };
        self.data.touch();
        used
    }

    /// Whether a Keyboard row waits for keys: the browser hands them to
    /// [`SettingsPanel::capture_key`] before any widget or shortcut sees them.
    pub fn capturing(&self) -> bool {
        self.open && self.shell.drafts.contains_key(keyboard::CAPTURE)
    }

    /// A key event for the waiting Keyboard row. Returns whether the config changed (the
    /// browser applies and saves it like any other change).
    pub fn capture_key(&mut self, input: &axion_config::CaptureInput, config: &mut Config) -> bool {
        let changed = keyboard::capture_key(config, &mut self.shell.drafts, input);
        self.data.touch();
        changed
    }

    /// Hands the kit the pictures the panes show (backgrounds, the account photo, the app
    /// icon) when they changed.
    pub fn register_images(&mut self, kit: &mut impl ImageSink) {
        if self.pictures == self.data.version {
            return;
        }
        self.pictures = self.data.version;
        start_page::register_images(kit, &mut self.images, &self.data);
        register_pictures(kit, &self.data);
    }
}

/// Settings' sizes grown with the text (`appearance.text_scale`): the panel, the sidebar and
/// the header, so larger text keeps its room instead of wrapping inside words.
pub fn scaled_tokens(theme: &axion_kit::KitTheme) -> axion_config::SettingsWindow {
    let mut t = theme.theme.controls.settings.clone();
    let k = theme.text_scale.max(1.0);
    if k != 1.0 {
        for v in [
            &mut t.width,
            &mut t.height,
            &mut t.min_width,
            &mut t.min_height,
            &mut t.sidebar_width,
            &mut t.toolbar_height,
            &mut t.header_search_width,
        ] {
            *v = (*v * k).round();
        }
        t.x_inset = (0.5 * t.toolbar_height - 0.5 * t.x_size).round();
    }
    t
}

/// The sidebar's width in a panel `panel_width` wide: the token, but at most its share of the
/// panel (a small window leaves the panes their room).
pub fn sidebar_width_for(tokens: &axion_config::SettingsWindow, panel_width: f32) -> f32 {
    tokens.sidebar_width.min((tokens.sidebar_share * panel_width).round()).max(1.0)
}

/// The panel's frame (pt) in a window of `window`: its share of the window within its
/// smallest and largest size, never closer than `margin` to the window's edges; centred.
pub fn panel_frame(tokens: &axion_config::SettingsWindow, window: Vec2) -> axion_kit::Rect {
    let max = Vec2::new(tokens.width, tokens.height);
    let min = Vec2::new(tokens.min_width, tokens.min_height);
    panel_frame_within(tokens, max, min, window)
}

/// A large panel's frame (pt) between `min` and `max` with Settings' share of the window and
/// margin (Passwords has its own sizes).
pub fn panel_frame_within(
    tokens: &axion_config::SettingsWindow,
    max: Vec2,
    min: Vec2,
    window: Vec2,
) -> axion_kit::Rect {
    let room = (window - Vec2::splat(2.0 * tokens.margin)).max(Vec2::ZERO);
    let share = Vec2::new(tokens.width_share, tokens.height_share);
    let size = (window * share).max(min).min(max.max(min)).min(room).floor();
    axion_kit::Rect::new(
        ((window.x - size.x) / 2.0).round(),
        ((window.y - size.y) / 2.0).round(),
        size.x,
        size.y,
    )
}

/// What the browser sends when a pane opens: the lists it reads only on demand (sites with
/// settings of their own, website data and the cache's size).
fn pane_opened(pane: PaneId) -> Vec<Outcome> {
    match pane {
        PaneId::Privacy => {
            vec![Outcome::DataPage, Outcome::Prefs(PrefsRequest::Refresh), Outcome::RefreshFilterLists]
        }
        PaneId::Websites => vec![Outcome::Prefs(PrefsRequest::Refresh)],
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// The screen

/// The sidebar's groups of panes (the account row is above them).
const GROUPS: [&[PaneId]; 3] = [
    &[PaneId::General, PaneId::Appearance, PaneId::Tabs, PaneId::StartPage, PaneId::Search, PaneId::Keyboard],
    &[PaneId::Privacy, PaneId::Passwords, PaneId::Websites, PaneId::Media],
    &[PaneId::Advanced, PaneId::About],
];

/// The ids panes draw pictures with (`PaintOp::Image`), apart from the other screens' ids.
pub const ACCOUNT_PHOTO_IMAGE: u64 = 0x5E77_0000_0000_0001;
pub const ABOUT_ICON_IMAGE: u64 = 0x5E77_0000_0000_0002;

/// Hands the kit the pictures the panes show (the account photo, the app icon).
fn register_pictures(compositor: &mut impl ImageSink, data: &SettingsData) {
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
    panel_width: f32,
) {
    let tokens = scaled_tokens(ui.theme());
    let sidebar_width = sidebar_width_for(&tokens, panel_width);
    let searching = !shell.query.trim().is_empty();
    ui.split_view("settings", |ui| {
        ui.sidebar("sidebar", |ui| {
            // Where a window's buttons would be: the round glass close button, on the header's
            // centre line and as far from the panel's left edge as from its top
            // (`controls.settings.x_size`, `x_inset`).
            // The sidebar's top padding: moved up by it onto that line (the rows stay put).
            let lift = ui.theme().theme.controls.sidebar.padding_top;
            ui.row("top", |ui| {
                let mut close = ui
                    .toolbar_button("close", Icon::X)
                    .diameter(tokens.x_size)
                    .glass(Level::FLOATING)
                    .tooltip(tr("Close"))
                    .on_click(Msg::Close);
                let node = close.node();
                close.ui().style_mut(node).margin.bottom =
                    axion_ui::taffy::LengthPercentageAuto::length(2.0 * lift);
            })
            .height(tokens.toolbar_height)
            .padding_x(tokens.x_inset);
            ui.row("find", |ui| {
                ui.search_field("search", &mut shell.query)
                    .placeholder(tr("Search"))
                    .control_size(ControlSize::Large)
                    .grow(1.0);
            })
            .padding_x(tokens.search_inset)
            .padding_y(tokens.search_gap);
            // The selected row, scrolled into view when the pane opens and when it changes.
            let mut selected_row: Option<axion_kit::KeyId> = None;
            let list = ui
                .scroll_view("items", |ui| {
                    let content = ui.parent_key();
                    if !searching {
                        selected_row = Some(if shell.pane == PaneId::Account {
                            content.child(&"account").child(&"account")
                        } else {
                            let group = GROUPS.iter().position(|g| g.contains(&shell.pane)).unwrap_or(0);
                            content.child(&("group", group as u64)).child(&shell.pane.key())
                        });
                    }
                    // Room above the first row, so its highlight is never cut by the list's edge.
                    drop(ui.element("top").height(tokens.search_gap).shrink(0.0));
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
                .bottom_fade(ColorRole::SidebarBackground);
            let list = match selected_row {
                Some(key) => list.reveal(key),
                None => list,
            };
            list.grow(1.0);
        })
        .width(sidebar_width)
        .fill_height();
    })
    .trailing(|ui| {
        let pane = schema::get(shell.pane);
        let background = ui.grouped_background();
        let page = shell.page.and_then(|key| pane.page(key));
        let title = match page {
            _ if searching => tr("Search Results"),
            Some(page) => tr(page.title),
            None => tr(pane.title),
        };
        let nav = (shell.can_go(-1), shell.can_go(1));
        // The header on top (opaque, in the pane's colour), the scroll view below it: scrolled
        // content is clipped at the header's lower edge and never shows under it.
        let stack = ui
            .column("stack", |ui| {
                let mut drafts = std::mem::take(&mut shell.drafts);
                let mut ctx = schema::Ctx { config, data, drafts: &mut drafts, submitted };
                let view_key = if searching {
                    "results".to_owned()
                } else {
                    format!("pane-{}-{}", shell.pane.key(), shell.page.unwrap_or(""))
                };
                // How far the content has scrolled (the header's hairline shows from 0 up).
                let view_id = ui.parent_key().child(&view_key.as_str());
                let scrolled = axion_kit::controls::scroll::scroll_offset_of(ui, view_id);
                header(ui, &tokens, background, title, nav, scrolled > 0.0);
                let view = if searching {
                    ui.scroll_view("results", |ui| {
                        schema::draw_results(ui, shell.query.trim(), &mut ctx);
                    })
                } else {
                    ui.scroll_view(view_key, |ui| {
                        schema::draw_pane(ui, pane, shell.page, &mut ctx);
                    })
                };
                view.grow(1.0).fill(background).clip();
                shell.drafts = drafts;
            })
            .grow(1.0)
            .node();
        let style = ui.style_mut(stack);
        style.min_size.height = LengthPercentageAuto::length(0.0);
    })
    .grow(1.0);
}

/// The pane's header above its scrolled content: an opaque flat strip in the pane's colour (no
/// blur, no transparency; the panel's clip rounds its top corner), the back/forward pill at its
/// left (one glass capsule like the toolbar's, as tall as the close button) and the title
/// centred. Its lower edge has a hairline while the content is `scrolled` (fading in).
fn header(
    ui: &mut Ui<Msg>,
    tokens: &axion_config::SettingsWindow,
    background: ColorRole,
    title: &str,
    (back, forward): (bool, bool),
    scrolled: bool,
) {
    let height = tokens.toolbar_height;
    let line = ui.animated_with(
        "line",
        if scrolled { 1.0 } else { 0.0 },
        axion_kit::Motion::linear(tokens.header_line_fade),
    );
    ui.column("header", |ui| {
        let bar = ui
            .row("bar", |ui| {
                ui.row("title", |ui| {
                    ui.label(title).text_role(TextRole::PaneTitle).emphasized();
                })
                .grow(1.0)
                .justify(Justify::Center);
                // As far from the pane's left edge as the close button is from the panel's.
                let size = tokens.nav_size;
                let nav = ui
                    .row("nav", |ui| {
                        ui.glass_group("pill", |ui| {
                            ui.toolbar_button("back", Icon::ChevronLeft)
                                .diameter(size)
                                .enabled(back)
                                .tooltip(tr("Back"))
                                .on_click(Msg::Back);
                            ui.toolbar_button("forward", Icon::ChevronRight)
                                .diameter(size)
                                .enabled(forward)
                                .tooltip(tr("Forward"))
                                .on_click(Msg::Forward);
                        })
                        .diameter(size)
                        .dividers()
                        .glass(Level::FLOATING_TOP);
                    })
                    .height(height)
                    .padding_x(0.5 * (height - size))
                    .align(Align::Center)
                    .node();
                let style = ui.style_mut(nav);
                style.position = Position::Absolute;
                style.inset.left = LengthPercentageAuto::length(0.0);
                style.inset.top = LengthPercentageAuto::length(0.0);
            })
            .height(height)
            .align(Align::Center)
            .node();
        ui.paint(bar, PaintOp::Fill { color: background.into(), inset: 0.0 });
        let rule = ui.element("rule").height(tokens.header_line_width).shrink(0.0).node();
        if line > 0.0 {
            ui.paint(
                rule,
                PaintOp::Fill { color: Ink::from(ColorRole::Separator).opacity(line), inset: 0.0 },
            );
        }
    })
    .shrink(0.0)
    .layer(Level::FLOATING);
}

#[cfg(test)]
mod tests {
    use axion_config::Scheme;
    use axion_kit::{EstimateMeasure, FrameInfo, InputEvent, KitTheme, PointerButton};

    use super::*;

    const WINDOW: [f32; 2] = [1280.0, 800.0];

    /// One frame of the screen in its panel, as the browser window's kit builds it.
    fn frame(ui: &mut Ui<Msg>, shell: &mut Shell, config: &mut Config, data: &SettingsData, time: f32) {
        frame_in(ui, shell, config, data, time, WINDOW);
    }

    /// [`frame`] in a window of `window` pt.
    fn frame_in(
        ui: &mut Ui<Msg>,
        shell: &mut Shell,
        config: &mut Config,
        data: &SettingsData,
        time: f32,
        window: [f32; 2],
    ) {
        let info = FrameInfo { viewport: window, scale: 1.0, time };
        let tokens = config.controls.settings.clone();
        let rect = panel_frame(&tokens, Vec2::from(window));
        ui.frame(info, |ui| {
            ui.modal_panel(PANEL, &mut true, rect, tokens.radius, |ui| {
                screen(ui, shell, config, data, None, rect.w)
            });
        });
    }

    fn build(shell: &mut Shell, config: &mut Config, data: &SettingsData) -> Ui<Msg> {
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(config, Scheme::Light));
        ui.set_text_measure(Box::new(EstimateMeasure::default()));
        frame(&mut ui, shell, config, data, 0.0);
        ui
    }

    /// Clicks the widget whose path ends with `suffix` (building a frame for the press and
    /// one for the release).
    fn click(ui: &mut Ui<Msg>, suffix: &str, shell: &mut Shell, config: &mut Config, data: &SettingsData) {
        let path = ui.key_paths().into_iter().find(|p| p.ends_with(suffix));
        let path = path.unwrap_or_else(|| panic!("no {suffix} in {:?}", ui.key_paths()));
        let mut rect = shown_rect(ui, &path);
        let mut time = 0.1;
        // Below the pane's fold: scroll it up to the middle of the panel first.
        let panel = ui.rect_of(Ui::<Msg>::key_for(PANEL)).expect("panel");
        if rect.y + rect.h > panel.y + panel.h {
            let by = rect.y - (panel.y + 0.5 * panel.h);
            scroll(ui, [rect.center()[0], panel.y + 0.5 * panel.h], by, shell, config, data, &mut time);
            rect = shown_rect(ui, &path);
        }
        for pressed in [true, false] {
            ui.push_input(InputEvent::PointerMoved(rect.center()));
            ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
            frame(ui, shell, config, data, time);
            time += 0.1;
        }
    }

    /// Scrolls the view under `at` by `by` pt, as a touchpad would, and lets it settle.
    #[allow(clippy::too_many_arguments)]
    fn scroll(
        ui: &mut Ui<Msg>,
        at: [f32; 2],
        by: f32,
        shell: &mut Shell,
        config: &mut Config,
        data: &SettingsData,
        time: &mut f32,
    ) {
        ui.push_input(InputEvent::PointerMoved(at));
        frame(ui, shell, config, data, *time);
        ui.push_input(InputEvent::Scroll([0.0, by]));
        frame(ui, shell, config, data, *time + 0.01);
        ui.push_input(InputEvent::ScrollEnd);
        for step in 1..=4 {
            frame(ui, shell, config, data, *time + step as f32);
        }
        *time += 5.0;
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
        frame(&mut ui, &mut shell, &mut config, &data, 1.0);
        let before = config.downloads.ask_where_to_save;
        let _ = ui.take_changed();
        click(&mut ui, "downloads.ask_where_to_save/controls/switch", &mut shell, &mut config, &data);
        assert_eq!(config.downloads.ask_where_to_save, !before);
        assert!(ui.take_changed(), "a change makes the browser apply and save");
    }

    #[test]
    fn the_sidebar_account_item_opens_the_account_pane() {
        let mut config = Config::default();
        let data = SettingsData::default();
        let mut shell = Shell::new();
        let mut ui = build(&mut shell, &mut config, &data);
        assert_ne!(shell.pane, PaneId::Account);
        click(&mut ui, "/items/viewport/content/account/account", &mut shell, &mut config, &data);
        assert_eq!(shell.pane, PaneId::Account);
        // From another pane too.
        shell.select(PaneId::Tabs);
        frame(&mut ui, &mut shell, &mut config, &data, 1.0);
        click(&mut ui, "/items/viewport/content/account/account", &mut shell, &mut config, &data);
        assert_eq!(shell.pane, PaneId::Account);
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

    /// Where the node whose key path ends with `suffix` shows (scrolled with its pane).
    fn rect(ui: &Ui<Msg>, suffix: &str) -> axion_kit::Rect {
        let path = ui.key_paths().into_iter().find(|p| p.ends_with(suffix));
        let path = path.unwrap_or_else(|| panic!("no {suffix}"));
        shown_rect(ui, &path)
    }

    /// The rect of the node at `path` as it shows: moved by the scroll offset of the pane's
    /// scroll view it is in (layout rects are unscrolled).
    fn shown_rect(ui: &Ui<Msg>, path: &str) -> axion_kit::Rect {
        let mut rect = ui.rect_of(Ui::<Msg>::key_for(path)).expect("laid out");
        let view = path.find("/viewport/").map(|end| &path[..end]);
        if let Some(view) = view {
            rect.y -= axion_kit::controls::scroll::scroll_offset_of(ui, Ui::<Msg>::key_for(view));
        }
        rect
    }

    #[test]
    fn rows_are_ios_tall_and_the_title_is_centred_with_no_pane_header() {
        let mut config = Config::default();
        let form = config.controls.form.clone();
        let data = SettingsData::default();
        let mut shell = Shell::new();
        shell.select(PaneId::Tabs);
        let ui = build(&mut shell, &mut config, &data);
        let paths = ui.key_paths();
        // Rows: at least the row height, and as tall as it when they hold one line.
        let row = rect(&ui, "/box/tabs.open_links_in_background");
        assert_eq!(row.h, form.row_height);
        for path in paths.iter().filter(|p| p.contains("/pane-tabs-/") && p.matches("/box/").count() == 1) {
            let tail = path.rsplit("/box/").next().unwrap_or_default();
            if !tail.contains('/') {
                let r = ui.rect_of(Ui::<Msg>::key_for(path)).expect("laid out");
                assert!(r.h >= form.row_height, "{path}: {r:?}");
            }
        }
        // The cards are inset by the margin and as wide as the content less it.
        let content = rect(&ui, "/pane-tabs-");
        let card = rect(&ui, "/form/layout/box");
        assert_eq!(card.x - content.x, form.inset_margin);
        assert_eq!(card.w, content.w - 2.0 * form.inset_margin);
        // Picture cards fill their row, centred, with round marks and no title of their own.
        assert!(paths.iter().any(|p| p.ends_with("layout.tab_bar/controls/pictures/option-0/radio")));
        let picker = rect(&ui, "layout.tab_bar/controls/pictures");
        assert!((picker.x + 0.5 * picker.w - (card.x + 0.5 * card.w)).abs() < 1.0, "{picker:?} in {card:?}");
        // No icon, summary or pane header in the content; the title is centred in the header.
        assert!(!paths.iter().any(|p| p.contains("/form/") && p.ends_with("/icon")));
        let title = rect(&ui, "/header/bar/title");
        assert!((title.x + 0.5 * title.w - (content.x + 0.5 * content.w)).abs() < 1.0);
    }

    #[test]
    fn the_header_stays_while_the_content_scrolls_under_it() {
        let mut config = Config::default();
        let tokens = config.controls.settings.clone();
        let data = SettingsData::default();
        let mut shell = Shell::new();
        shell.select(PaneId::General);
        let mut ui = build(&mut shell, &mut config, &data);
        let header = rect(&ui, "/stack/header/bar");
        let back = rect(&ui, "/header/bar/nav/pill/back");
        let first = rect(&ui, "/form/startup/box");
        // The first card starts below the header.
        assert!(first.y >= header.y + header.h, "{first:?} under {header:?}");
        assert_eq!(header.h, tokens.toolbar_height);
        let content = rect(&ui, "/pane-general-");
        let mut time = 0.5;
        scroll(&mut ui, content.center(), 200.0, &mut shell, &mut config, &data, &mut time);
        let moved = rect(&ui, "/form/startup/box");
        assert!(moved.y < first.y - 100.0, "the content scrolled: {first:?} -> {moved:?}");
        assert_eq!(rect(&ui, "/stack/header/bar"), header, "the header stays");
        // Scrolled: the content view starts at the header's lower edge (nothing of it lies under
        // the header, the view clips there) and the hairline is there, inside the panel.
        let panel = ui.rect_of(Ui::<Msg>::key_for(PANEL)).expect("panel");
        let strip = rect(&ui, "/stack/header");
        let view = rect(&ui, "/pane-general-");
        assert!(view.y >= strip.y + strip.h - 0.01, "{view:?} under {strip:?}");
        assert!(strip.x >= panel.x && strip.x + strip.w <= panel.x + panel.w + 0.5, "{strip:?} in {panel:?}");
        let rule = rect(&ui, "/stack/header/rule");
        assert_eq!(rule.h, tokens.header_line_width);
        assert!(
            (rule.y + rule.h - (strip.y + strip.h)).abs() < 0.01,
            "the hairline is the header's lower edge"
        );
        assert_eq!(rect(&ui, "/header/bar/nav/pill/back"), back, "and so does Back");
        // The header comes before the scroll view and is opaque: the content never lies under it.
        let paths = ui.key_paths();
        let at = |suffix: &str| paths.iter().position(|p| p.ends_with(suffix)).expect(suffix);
        assert!(at("/stack/header/bar") < at("/pane-general-"));
        // Back still takes a click there (the pane opened from General goes back).
        shell.select(PaneId::Tabs);
        frame(&mut ui, &mut shell, &mut config, &data, 2.0);
        click(&mut ui, "/header/bar/nav/pill/back", &mut shell, &mut config, &data);
        assert!(ui.drain_messages().any(|m| matches!(m, Msg::Back)));
    }

    /// A sheet opened in a pane covers the whole panel, header controls included: they are
    /// drawn under its dim and take no hover or click while it is open.
    #[test]
    fn a_sheet_covers_the_header_and_makes_the_panel_inert() {
        use axion_kit::{Level, Prim};
        let mut config = Config::default();
        let data = SettingsData::default();
        let mut shell = Shell::new();
        shell.select(PaneId::Search);
        let mut ui = build(&mut shell, &mut config, &data);
        frame(&mut ui, &mut shell, &mut config, &data, 0.5);
        click(&mut ui, "/box/add", &mut shell, &mut config, &data);
        for i in 0..40 {
            frame(&mut ui, &mut shell, &mut config, &data, 1.0 + 0.1 * i as f32);
        }
        let paths = ui.key_paths();
        assert!(paths.iter().any(|p| p.ends_with("/search/add#dim")), "the sheet is open");
        let panel = ui.rect_of(Ui::<Msg>::key_for(PANEL)).expect("panel");

        // Draw order: the header's controls are on a lower level than the sheet's dim, which
        // covers the whole panel.
        let back = rect(&ui, "/header/bar/nav/pill/back");
        let list = ui.draw_list();
        let sheet_level = Level::Glass(4);
        let dim = list.layer(sheet_level).prims.iter().find_map(|p| match p {
            Prim::Rect { rect, color, .. }
                if color[3] > 0.0 && color[0] == 0.0 && rect.w >= panel.w * list.scale - 1.0 =>
            {
                Some(*rect)
            }
            _ => None,
        });
        assert!(dim.is_some(), "a dim over the whole panel on the sheet's level");
        let header_glass = |l: Level| {
            list.layer(l).glass.shapes.iter().any(|g| {
                let s = list.scale;
                (g.rect.x / s - back.x).abs() < 40.0 && (g.rect.y / s - back.y).abs() < 20.0
            })
        };
        assert!(header_glass(Level::FLOATING_TOP), "the capsule lies below the sheet");

        // Inert: the pointer over the capsule hovers nothing of the panel.
        ui.push_input(InputEvent::PointerMoved(back.center()));
        frame(&mut ui, &mut shell, &mut config, &data, 6.0);
        frame(&mut ui, &mut shell, &mut config, &data, 6.5);
        let key = Ui::<Msg>::key_for(
            &ui.key_paths().into_iter().find(|p| p.ends_with("/header/bar/nav/pill/back")).expect("back"),
        );
        assert!(!ui.state(key).is_some_and(|s| s.is_hovered()), "no hover through the sheet");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        frame(&mut ui, &mut shell, &mut config, &data, 7.0);
        assert!(!ui.drain_messages().any(|m| matches!(m, Msg::Back | Msg::Close)), "no click through");
    }

    #[test]
    fn network_and_hardware_open_their_sub_pages() {
        let mut settings = SettingsPanel::new();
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

    #[test]
    fn the_close_button_closes_the_panel() {
        let mut config = Config::default();
        let data = SettingsData::default();
        let mut shell = Shell::new();
        let mut ui = build(&mut shell, &mut config, &data);
        // In the panel's top left corner, where a window's buttons would be.
        let close = ui.key_paths().into_iter().find(|p| p.ends_with("/top/close")).expect("close button");
        let close = ui.rect_of(Ui::<Msg>::key_for(&close)).expect("laid out");
        let panel = ui.rect_of(Ui::<Msg>::key_for(PANEL)).expect("panel");
        assert!(close.x - panel.x < 20.0 && close.y - panel.y < 20.0, "{close:?} in {panel:?}");
        click(&mut ui, "/top/close", &mut shell, &mut config, &data);
        let messages: Vec<Msg> = ui.drain_messages().collect();
        assert!(messages.iter().any(|m| matches!(m, Msg::Close)));
        let mut settings = SettingsPanel::new();
        settings.open();
        for m in messages {
            settings.message(m, &config);
        }
        assert!(!settings.is_open());
    }

    #[test]
    fn the_panel_takes_its_share_of_the_window_within_its_sizes() {
        let tokens = Config::default().controls.settings;
        let big = panel_frame(&tokens, Vec2::new(2560.0, 1440.0));
        assert_eq!((big.w, big.h), (tokens.width, tokens.height));
        assert_eq!((big.x + big.w / 2.0, big.y + big.h / 2.0), (1280.0, 720.0));
        let mid = panel_frame(&tokens, Vec2::new(1200.0, 760.0));
        assert_eq!(mid.w, (1200.0 * tokens.width_share).floor());
        // A small window: the panel keeps its smallest size while it fits, then shrinks.
        let small = panel_frame(&tokens, Vec2::new(600.0, 400.0));
        assert_eq!(small.w, 600.0 - 2.0 * tokens.margin);
        assert!(small.x >= tokens.margin && small.y >= tokens.margin);
    }

    /// Text sizes 80-150 %, also changed while the panel is open: the sidebar's rows, the
    /// header's title and the section captions stay on one line (nothing breaks inside a word).
    #[test]
    fn every_text_size_keeps_rows_titles_and_captions_on_one_line() {
        let data = SettingsData::default();
        let single = |ui: &Ui<Msg>, role: TextRole, path: &str| {
            let r = ui.rect_of(Ui::<Msg>::key_for(path)).expect("laid out");
            let leading = ui.theme().text_style(role).leading;
            assert!(r.h <= leading + 0.5, "{path} wraps at {}: {r:?}", ui.theme().text_scale);
        };
        let check = |ui: &Ui<Msg>| {
            let paths = ui.key_paths();
            let labels = paths.iter().filter(|p| p.contains("/items/") && p.contains("/cell/label"));
            let mut n = 0;
            for p in labels {
                single(ui, TextRole::SettingsSidebar, p);
                n += 1;
            }
            assert!(n >= 10, "sidebar labels: {n}");
            let title = paths.iter().find(|p| p.contains("/header/bar/title/")).expect("title");
            single(ui, TextRole::PaneTitle, title);
            for p in paths.iter().filter(|p| p.contains("/form/") && p.ends_with("/header/label")) {
                single(ui, TextRole::FormCaption, p);
            }
        };
        let mut live: Option<Ui<Msg>> = None;
        for scale in [0.8, 1.0, 1.05, 1.1, 1.25, 1.5] {
            let mut config = Config::default();
            config.appearance.text_scale = scale;
            let mut shell = Shell::new();
            shell.select(PaneId::Appearance);
            let mut ui = build(&mut shell, &mut config, &data);
            frame(&mut ui, &mut shell, &mut config, &data, 0.5);
            check(&ui);
            // The same panel, its text size changed while it is open.
            let ui = live.get_or_insert_with(|| {
                let mut ui = build(&mut shell, &mut config, &data);
                frame(&mut ui, &mut shell, &mut config, &data, 0.5);
                ui
            });
            ui.set_theme(KitTheme::from_config(&config, Scheme::Light));
            frame(ui, &mut shell, &mut config, &data, 1.0);
            frame(ui, &mut shell, &mut config, &data, 1.5);
            check(ui);
        }
    }

    /// Every footnote of every pane wraps inside its card at text sizes 80-150 % and in a
    /// narrow and a wide window: no line runs past the card's edge.
    #[test]
    fn every_footnote_wraps_inside_its_card() {
        let data = SettingsData::default();
        let mut panes = vec![PaneId::Account];
        panes.extend(GROUPS.iter().flat_map(|g| g.iter().copied()));
        let mut checked = 0;
        for window in [[640.0, 480.0], [1000.0, 700.0]] {
            for scale in [0.8, 1.0, 1.5] {
                for &pane in &panes {
                    let mut config = Config::default();
                    config.appearance.text_scale = scale;
                    let mut shell = Shell::new();
                    shell.select(pane);
                    let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
                    ui.set_text_measure(Box::new(EstimateMeasure::default()));
                    for t in [0.0, 0.5, 1.0] {
                        frame_in(&mut ui, &mut shell, &mut config, &data, t, window);
                    }
                    for path in ui.key_paths().iter().filter(|p| p.contains("/note/label#")) {
                        let label = ui.rect_of(Ui::<Msg>::key_for(path)).expect("laid out");
                        let note_path = path.rsplit_once("/label#").map_or(path.as_str(), |(note, _)| note);
                        let note = ui.rect_of(Ui::<Msg>::key_for(note_path)).expect("laid out");
                        assert!(
                            label.x + label.w <= note.x + note.w + 0.5 && label.x >= note.x - 0.5,
                            "{pane:?} at {scale} in {window:?}: {path} {label:?} leaves its note {note:?}"
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 30, "footnotes checked: {checked}");
    }

    /// A small window: the sidebar list scrolls the selected pane into view (when the pane
    /// opens), and the search field above the list stays pinned where it is.
    #[test]
    fn the_sidebar_scrolls_the_selected_pane_into_view_in_a_small_window() {
        let data = SettingsData::default();
        let window = [640.0, 480.0];
        let mut search_at = None;
        for pane in [PaneId::General, PaneId::Privacy, PaneId::Media, PaneId::Advanced, PaneId::About] {
            let mut config = Config::default();
            let mut shell = Shell::new();
            shell.select(pane);
            let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
            ui.set_text_measure(Box::new(EstimateMeasure::default()));
            for t in [0.0, 0.1, 0.2, 0.3] {
                frame_in(&mut ui, &mut shell, &mut config, &data, t, window);
            }
            let paths = ui.key_paths();
            let viewport = paths.iter().find(|p| p.ends_with("/items/viewport")).expect("list");
            let viewport = ui.rect_of(Ui::<Msg>::key_for(viewport)).expect("laid out");
            let item = paths
                .iter()
                .filter(|p| p.contains("/items/") && p.ends_with(&format!("/{}", pane.key())))
                .min_by_key(|p| p.len())
                .expect("item");
            let row = ui.visual_rect_of(Ui::<Msg>::key_for(item)).expect("drawn");
            assert!(
                row.y >= viewport.y - 0.5 && row.y + row.h <= viewport.y + viewport.h + 0.5,
                "{pane:?}: row {row:?} outside the list {viewport:?}"
            );
            let search = rect(&ui, "/find/search");
            assert!(search_at.is_none_or(|at| at == search), "the search field moved");
            search_at = Some(search);
        }
    }

    #[test]
    fn hovering_the_account_avatar_shows_the_pencil_and_a_click_picks_a_photo() {
        let mut config = Config::default();
        let data = SettingsData::default();
        let mut shell = Shell::new();
        shell.select(PaneId::Account);
        let mut ui = build(&mut shell, &mut config, &data);
        frame(&mut ui, &mut shell, &mut config, &data, 0.5);
        let has_pencil = |ui: &Ui<Msg>| ui.key_paths().iter().any(|p| p.ends_with("/avatar-button/edit"));
        assert!(!has_pencil(&ui));
        assert!(!ui.key_paths().iter().any(|p| p.contains("account-photo")), "no Photo row");
        let avatar = rect(&ui, "/avatar-button");
        ui.push_input(InputEvent::PointerMoved(avatar.center()));
        frame(&mut ui, &mut shell, &mut config, &data, 0.6);
        frame(&mut ui, &mut shell, &mut config, &data, 0.7);
        assert!(has_pencil(&ui));
        click(&mut ui, "/avatar-button", &mut shell, &mut config, &data);
        assert!(ui.drain_messages().any(|m| matches!(m, Msg::Run(Outcome::ChooseAccountPhoto))));
    }

    /// The Privacy pane built for `data`, scrolled so the filter list update row is in view.
    fn privacy_with(data: &SettingsData) -> (Shell, Config, Ui<Msg>) {
        let mut config = Config::default();
        let mut shell = Shell::new();
        shell.select(PaneId::Privacy);
        let mut ui = build(&mut shell, &mut config, data);
        frame(&mut ui, &mut shell, &mut config, data, 0.5);
        let _ = ui.drain_messages().count();
        (shell, config, ui)
    }

    #[test]
    fn a_click_on_update_now_in_the_scrolled_privacy_pane_starts_one_update() {
        let data = SettingsData::default();
        let (mut shell, mut config, mut ui) = privacy_with(&data);
        click(&mut ui, "update-lists/controls/update", &mut shell, &mut config, &data);
        let runs = ui.drain_messages().filter(|m| matches!(m, Msg::Run(Outcome::UpdateFilterLists))).count();
        assert_eq!(runs, 1, "one click, one update job");
    }

    #[test]
    fn while_the_update_runs_the_link_is_a_spinner_and_cannot_start_another() {
        let mut data = SettingsData::default();
        data.filter_lists.status = axion_shields::UpdateStatus::Running;
        let (_shell, _config, ui) = privacy_with(&data);
        let paths = ui.key_paths();
        assert!(paths.iter().any(|p| p.ends_with("update-lists/controls/spinner")));
        assert!(!paths.iter().any(|p| p.ends_with("update-lists/controls/update")), "no link while running");
    }

    #[test]
    fn after_an_error_the_link_comes_back_as_try_again() {
        let mut data = SettingsData::default();
        data.filter_lists.status =
            axion_shields::UpdateStatus::Failed { failed: vec!["https://easylist.to/x.txt".into()] };
        let (mut shell, mut config, mut ui) = privacy_with(&data);
        click(&mut ui, "update-lists/controls/update", &mut shell, &mut config, &data);
        let runs = ui.drain_messages().filter(|m| matches!(m, Msg::Run(Outcome::UpdateFilterLists))).count();
        assert_eq!(runs, 1);
    }

    #[test]
    fn the_graphics_card_cards_switch_the_card() {
        let mut config = Config::default();
        let data = SettingsData::default();
        let mut shell = Shell::new();
        shell.open(PaneId::Advanced, Some(advanced::HARDWARE));
        let mut ui = build(&mut shell, &mut config, &data);
        frame(&mut ui, &mut shell, &mut config, &data, 0.5);
        let _ = ui.take_changed();
        click(&mut ui, "hardware.gpu/controls/pictures/option-1/frame/card", &mut shell, &mut config, &data);
        assert_eq!(config.hardware.gpu, axion_config::GpuChoice::Low);
        assert!(ui.take_changed(), "the browser applies and saves it");
        click(&mut ui, "hardware.gpu/controls/pictures/option-2/frame/card", &mut shell, &mut config, &data);
        assert_eq!(config.hardware.gpu, axion_config::GpuChoice::High);
    }

    #[test]
    fn the_restart_row_shows_only_while_the_setting_differs_from_the_running_value() {
        use axion_config::GpuChoice;
        let mut config = Config::default();
        let data = SettingsData {
            hardware: Some(crate::hardware::Status::sample(&config)),
            ..SettingsData::default()
        };
        let mut shell = Shell::new();
        shell.open(PaneId::Advanced, Some(advanced::HARDWARE));
        let mut ui = build(&mut shell, &mut config, &data);
        frame(&mut ui, &mut shell, &mut config, &data, 0.5);
        let restart = |ui: &Ui<Msg>| ui.key_paths().iter().any(|p| p.contains("/restart"));
        let card = |n: u32| format!("hardware.gpu/controls/pictures/option-{n}");
        assert!(!restart(&ui), "nothing changed since the start");
        // Auto -> Integrated -> Auto: back at the value the process started with.
        click(&mut ui, &card(1), &mut shell, &mut config, &data);
        assert_eq!(config.hardware.gpu, GpuChoice::Low);
        frame(&mut ui, &mut shell, &mut config, &data, 5.0);
        assert!(restart(&ui), "Integrated differs from the running Automatic");
        click(&mut ui, &card(0), &mut shell, &mut config, &data);
        assert_eq!(config.hardware.gpu, GpuChoice::Auto);
        frame(&mut ui, &mut shell, &mut config, &data, 6.0);
        assert!(!restart(&ui), "switching back hides the row again");
        // Repeated toggles.
        for (i, n) in [2u32, 1, 0, 2, 0].into_iter().enumerate() {
            click(&mut ui, &card(n), &mut shell, &mut config, &data);
            frame(&mut ui, &mut shell, &mut config, &data, 7.0 + i as f32);
            assert_eq!(restart(&ui), n != 0, "card {n}");
        }
        // Another setting counts on its own: the switch off needs a restart, the card back does not
        // clear it.
        click(&mut ui, &card(1), &mut shell, &mut config, &data);
        config.hardware.enabled = false;
        frame(&mut ui, &mut shell, &mut config, &data, 20.0);
        click(&mut ui, &card(0), &mut shell, &mut config, &data);
        frame(&mut ui, &mut shell, &mut config, &data, 21.0);
        assert!(restart(&ui), "the acceleration switch still differs");
        config.hardware.enabled = true;
        frame(&mut ui, &mut shell, &mut config, &data, 22.0);
        assert!(!restart(&ui));
    }

    #[test]
    fn the_keyboard_search_filters_by_name_and_keys() {
        let mut config = Config::default();
        let data = SettingsData::default();
        let mut shell = Shell::new();
        shell.select(PaneId::Keyboard);
        let rows = |shell: &mut Shell, config: &mut Config| {
            let ui = build(shell, config, &data);
            ui.key_paths().into_iter().filter(|p| p.contains("/box/key-") && p.ends_with("/chord")).count()
        };
        let all = rows(&mut shell, &mut config);
        assert!(all > 40, "{all}");
        assert!(ui_has_search(&mut shell, &mut config, &data), "the search field is in the caption");
        shell.drafts.insert(keyboard::SEARCH, "reopen".into());
        assert_eq!(rows(&mut shell, &mut config), 1);
        shell.drafts.insert(keyboard::SEARCH, "ctrl+shift+t".into());
        assert!(rows(&mut shell, &mut config) >= 1);
        shell.drafts.insert(keyboard::SEARCH, "qqqzzz".into());
        assert_eq!(rows(&mut shell, &mut config), 0);
    }

    fn ui_has_search(shell: &mut Shell, config: &mut Config, data: &SettingsData) -> bool {
        let ui = build(shell, config, data);
        ui.key_paths().iter().any(|p| p.ends_with("/keys/header/search"))
    }

    #[test]
    fn a_long_site_list_scrolls_and_add_stays_put() {
        let mut config = Config::default();
        let mut data = SettingsData::default();
        let most = config.controls.settings.site_list_rows as usize;
        let rows: Vec<SiteRow> = (0..most + 5)
            .map(|i| SiteRow {
                host: format!("site{i:02}.com"),
                zoom: Some("110%".into()),
                ..Default::default()
            })
            .collect();
        data.set_site_rows(rows);
        let mut shell = Shell::new();
        shell.select(PaneId::Websites);
        let ui = build(&mut shell, &mut config, &data);
        let list = rect(&ui, "/box/sites").h;
        let paths = ui.key_paths();
        assert!(paths.iter().any(|p| p.ends_with("/sites/header/search")), "search in the caption");
        let row = paths
            .iter()
            .find(|p| {
                p.contains("/rows/site-") && p.rsplit('/').next().is_some_and(|l| l.starts_with("site-"))
            })
            .expect("a site row");
        let first = shown_rect(&ui, row);
        assert!(list <= most as f32 * first.h + 1.0 && list >= (most as f32 - 0.5) * first.h, "{list}");
        // Add is a row of the box, under the scrolling list.
        let add = rect(&ui, "/box/add-site");
        assert!(add.y >= rect(&ui, "/box/sites").y + list - 1.0);
    }

    #[test]
    fn keys_close_and_navigate() {
        let mut settings = SettingsPanel::new();
        settings.open();
        settings.select(PaneId::Tabs);
        assert_eq!(settings.key(Some(KeyAction::Back)), KeyUse::Used);
        assert_eq!(settings.pane(), PaneId::General);
        assert_eq!(settings.key(Some(KeyAction::Find)), KeyUse::FocusSearch);
        assert_eq!(settings.key(Some(KeyAction::NewTab)), KeyUse::Unused);
        assert_eq!(settings.key(Some(KeyAction::OpenSettings)), KeyUse::Used);
        assert!(!settings.is_open());
    }
}

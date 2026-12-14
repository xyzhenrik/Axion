//! Passwords, like Apple's Passwords app: one large modal panel centred in the browser window
//! (built in its kit by `browser/screens/passwords.rs`, sized like Settings) with three columns.
//! The window behind dims; the round glass X in the panel's top left corner or Esc closes it
//! (Esc first ends an edit; a click outside the panel drops the edit and closes).
//!
//! - **Sidebar:** a rounded column with the close button, the sidebar toggle and a grid of
//!   category tiles with counts: All, Cards, Notes, Addresses (the vault's kinds) and Security
//!   (logins whose password is weak, reused or commonly used, worked out locally by
//!   [`axion_vault::audit`]).
//! - **List:** the category's title and count, sort and add menus, and the items: site icon (or
//!   a letter tile), the site in bold and the user name; the selection is the accent.
//! - **Details:** a toolbar (lock, Edit, the search field that filters the list) over the
//!   selected item: its icon and title, a card of its fields with reveal and copy, and for
//!   logins a card saying whether its password has issues. Edit turns the fields into text
//!   fields (Save, Cancel, Delete with a confirmation; deleting is immediate: the vault keeps
//!   no deleted items).
//!
//! The vault stays the browser's ([`Passwords`]); the panel reads it while it builds and edits
//! it through the messages its widgets send. Opening asks for the account password every time
//! (also while the session is unlocked; then it is only checked), and a card's number and
//! security code ask again each time ([`crate::passwords::asks_every_time`]). Closing forgets
//! what was revealed and any edit in progress. Nothing secret is logged; copies go through the
//! browser, which clears the clipboard after `passwords.clear_clipboard_seconds`.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use axion_config::{Action as KeyAction, Config};
use axion_i18n::{tr, tr_fmt, tr_n};
use axion_kit::controls::picker::Hue;
use axion_kit::{Align, ColorRole, Corner, Icon, Ink, Justify, Level, PaintOp, TextAlign, TextRole, Ui};
use axion_vault::audit::{self, Issues, Policy};
use axion_vault::{Item, ItemData, Kind, Vault, VaultError, site};
use zeroize::{Zeroize, Zeroizing};

use crate::favicons::Favicons;
use crate::passwords::{HIDDEN, MIN_MASTER_LENGTH, Passwords, asks_every_time, field, field_mut, fields};
use crate::settings::{ImageSink, KeyUse};

/// The panel's key in the browser window's kit.
pub const PANEL: &str = "passwords-panel";
/// Where the search field is (Find puts the keyboard there).
pub const SEARCH_FIELD: &str = "passwords-panel/passwords/detail/toolbar/search";
/// Where the lock screen's password field is (it takes the keyboard when it shows).
pub const UNLOCK_FIELD: &str = "passwords-panel/passwords/locked/card/password";
/// The generator's length slider: its range and step.
const GENERATOR_RANGE: std::ops::RangeInclusive<f32> = 8.0..=64.0;
const GENERATOR_STEP: f32 = 1.0;
/// How often an open file chooser is looked at for its answer.
const CHOOSER_POLL: Duration = Duration::from_millis(250);

/// What the browser has to do after the panel's frame.
pub enum Outcome {
    /// Put this on the clipboard (cleared again after `passwords.clear_clipboard_seconds`).
    Copy(Zeroizing<String>),
    /// Lock the account now (private tabs too).
    LockAccount,
    /// A password setting changed (the generator's): save the config.
    ConfigChanged,
    /// The vault was unlocked or set up here: the private tabs follow, the account changed.
    Unlocked,
    /// Fetch the icons of these sites (saved logins without a cached icon).
    FetchIcons(Vec<String>),
    /// Import another browser's (or manager's) CSV export.
    ImportCsv(PathBuf),
    /// Restore an Axion export made with `password`.
    Restore { path: PathBuf, password: Zeroizing<String> },
    /// Write a portable export to `path`; `password` (the account's) encrypts it.
    Export { path: PathBuf, password: Zeroizing<String> },
}

/// What the desktop's file chooser was opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chooser {
    Import,
    /// A folder for an export (the account password was checked already).
    Export,
}

/// The alert asking for a password before an import or export.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FileAsk {
    /// The account password, before an export.
    Export,
    /// The password an Axion export was made with.
    Restore(PathBuf),
}

/// The sidebar's categories.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Category {
    #[default]
    All,
    Cards,
    Notes,
    Addresses,
    Security,
    /// The vault's passkeys (`crate::passkeys_panel`), not items.
    Passkeys,
}

impl Category {
    fn title(self) -> &'static str {
        match self {
            Category::All => tr("All"),
            Category::Cards => tr("Cards"),
            Category::Notes => tr("Notes"),
            Category::Addresses => tr("Addresses"),
            Category::Security => tr("Security"),
            Category::Passkeys => tr("Passkeys"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Category::All => "all",
            Category::Cards => "cards",
            Category::Notes => "notes",
            Category::Addresses => "addresses",
            Category::Security => "security",
            Category::Passkeys => "passkeys",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Category::All => Icon::Key,
            Category::Cards => Icon::Card,
            Category::Notes => Icon::Note,
            Category::Addresses => Icon::Home,
            Category::Security => Icon::Warning,
            Category::Passkeys => Icon::Person,
        }
    }

    fn hue(self) -> Hue {
        match self {
            Category::All => Hue::Blue,
            Category::Cards => Hue::Green,
            Category::Notes => Hue::Yellow,
            Category::Addresses => Hue::Purple,
            Category::Security => Hue::Red,
            Category::Passkeys => Hue::Indigo,
        }
    }

    fn holds(self, item: &Item, issues: &HashMap<String, Issues>) -> bool {
        match self {
            Category::All => true,
            Category::Cards => item.data.kind() == Kind::Card,
            Category::Notes => item.data.kind() == Kind::Note,
            Category::Addresses => item.data.kind() == Kind::Address,
            Category::Security => issues.contains_key(&item.id),
            Category::Passkeys => false,
        }
    }
}

/// The tiles, two to a row (`None`: an empty cell).
const TILES: [[Option<Category>; 2]; 3] = [
    [Some(Category::All), Some(Category::Cards)],
    [Some(Category::Notes), Some(Category::Addresses)],
    [Some(Category::Security), Some(Category::Passkeys)],
];

/// How the list is ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Title,
    /// Most recently edited first.
    Edited,
}

/// What the panel's widgets send.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Category(Category),
    Select(String),
    Sort(Sort),
    /// "+": a new item of this kind (the details turn into its editor).
    New(Kind),
    Edit,
    CancelEdit,
    Save,
    /// The Delete button: asks first.
    AskDelete,
    Delete,
    /// Show or hide field `i` of the selected item (or of the one being edited).
    Reveal(usize),
    Copy(usize),
    Generate,
    /// The lock screen's button (or Return in its field).
    Unlock,
    /// The password alert before card details (Return or its button).
    Reauth,
    Lock,
    /// The "…" menu: import a CSV or an Axion export, or export a portable copy.
    Import,
    Export,
    /// The import/export password alert's button (or Return in its field).
    FileAnswer,
    ToggleSidebar,
    /// The close button, or Esc.
    Close,
}

/// Why the password is asked for again while the panel is open: card details.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reauth {
    Reveal(usize),
    Copy(usize),
}

/// An item being edited (`id: None`: a new one). Wiped when it goes.
struct Draft {
    id: Option<String>,
    data: ItemData,
    revealed: HashSet<usize>,
    error: Option<String>,
}

impl Drop for Draft {
    fn drop(&mut self) {
        self.data.zeroize();
    }
}

/// What the panel shows besides the vault.
#[derive(Default)]
struct State {
    category: Category,
    query: String,
    sort: Sort,
    selected: Option<String>,
    draft: Option<Draft>,
    /// Fields of the selected item shown in clear text.
    revealed: HashSet<usize>,
    /// The field whose copy button shows a check mark.
    copied: Option<usize>,
    /// The password was checked since the panel opened (the vault may be unlocked anyway).
    verified: bool,
    /// The lock screen's fields and its last error.
    password: Zeroizing<String>,
    confirm: Zeroizing<String>,
    error: Option<String>,
    /// The password alert before card details, its field and its last error.
    reauth: Option<Reauth>,
    reauth_open: bool,
    reauth_password: Zeroizing<String>,
    reauth_error: Option<String>,
    confirm_delete: bool,
    sidebar_hidden: bool,
    /// The panel is too narrow for three columns (see `compact_below_width`): the sidebar is
    /// not beside the list.
    narrow: bool,
    /// Narrow: the sidebar is open over the list.
    sidebar_over: bool,
    /// The import/export password alert, its field and its last error.
    file_ask: Option<FileAsk>,
    file_open: bool,
    file_password: Zeroizing<String>,
    file_error: Option<String>,
    /// The file chooser to open after this frame.
    choose: Option<Chooser>,
    /// The account password checked for an export, kept until the folder is chosen.
    export_password: Option<Zeroizing<String>>,
}

impl State {
    /// Forgets everything shown (closing, locking): revealed fields, edits, typed passwords.
    fn forget(&mut self) {
        self.draft = None;
        self.revealed.clear();
        self.copied = None;
        self.verified = false;
        self.password.zeroize();
        self.confirm.zeroize();
        self.error = None;
        self.reauth = None;
        self.reauth_open = false;
        self.reauth_password.zeroize();
        self.reauth_error = None;
        self.confirm_delete = false;
        self.file_ask = None;
        self.file_open = false;
        self.file_password.zeroize();
        self.file_error = None;
        self.choose = None;
        self.export_password = None;
    }

    fn select(&mut self, id: Option<String>) {
        if id != self.selected {
            self.revealed.clear();
            self.copied = None;
        }
        self.selected = id;
        self.draft = None;
    }
}

/// Passwords (see the module docs).
#[derive(Default)]
pub struct PasswordsPanel {
    state: State,
    open: bool,
    /// Bumped by everything that changes what the panel shows besides the vault.
    version: u64,
    /// A binding in the panel wrote the config (the generator's settings) in its last build.
    wrote: bool,
    /// Messages of the last build, for the browser to hand to [`PasswordsPanel::message`].
    posted: Vec<Msg>,
    /// Site icons registered with the kit, by host, as of a favicon generation.
    images: HashMap<String, u64>,
    images_generation: u64,
    /// Hosts whose icon was asked for since the panel opened.
    requested: HashSet<String>,
    /// A file chooser that is open: what for, and where its answer arrives.
    chooser: Option<(Chooser, Receiver<PathBuf>)>,
}

/// Whether the file at `path` is an Axion export (it is restored with its password; anything
/// else is read as another browser's CSV).
fn is_axion_export(path: &std::path::Path) -> bool {
    use std::io::Read as _;
    let mut head = [0u8; 256];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    String::from_utf8_lossy(&head[..n]).contains(axion_vault::export::FORMAT)
}

/// The kit image id of a site's icon.
fn image_id(host: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("passwords-site-icon", host).hash(&mut h);
    h.finish()
}

/// A fingerprint of what the panel shows from the vault.
fn fingerprint(passwords: &Passwords) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    match passwords.vault() {
        None => 0u8.hash(&mut h),
        Some(vault) => {
            (vault.is_set_up(), vault.is_unlocked()).hash(&mut h);
            for item in vault.items() {
                (&item.id, item.modified).hash(&mut h);
            }
        }
    }
    passwords.account_name().hash(&mut h);
    h.finish()
}

impl PasswordsPanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the panel. It asks for the password first.
    pub fn open(&mut self) {
        if !self.open {
            self.state.forget();
            self.requested.clear();
        }
        self.open = true;
        self.touch();
    }

    /// Brings a section up (AutoFill's "Manage Addresses…" and "Manage Cards…").
    pub fn show_category(&mut self, category: Category) {
        self.state.category = category;
        self.touch();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.state.forget();
        self.images.clear();
        self.touch();
    }

    /// The vault was locked elsewhere (the account menu): nothing stays in sight.
    pub fn locked(&mut self) {
        self.state.forget();
        self.touch();
    }

    fn touch(&mut self) {
        self.version += 1;
    }

    /// Changes whenever the panel should build again (its own state or the vault's).
    pub fn version(&self, passwords: &Passwords) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.version, fingerprint(passwords)).hash(&mut h);
        h.finish()
    }

    /// When the browser should look again for an open file chooser's answer.
    pub fn wake_at(&self) -> Option<Instant> {
        self.chooser.as_ref().map(|_| Instant::now() + CHOOSER_POLL)
    }

    /// Opens the desktop's file chooser (off the UI thread) for `what`.
    fn open_chooser(&mut self, what: Chooser) {
        use crate::downloads::{Choose, choose_portal, spawn};
        let (tx, rx) = std::sync::mpsc::channel();
        let (title, choose) = match what {
            Chooser::Import => (tr("Import Passwords"), Choose::PasswordFile),
            Chooser::Export => (tr("Export Passwords"), Choose::Folder),
        };
        spawn("choose-passwords-file", move || match choose_portal(title, choose) {
            Ok(Some(path)) => {
                let _ = tx.send(path);
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("file chooser unavailable: {e}"),
        });
        self.chooser = Some((what, rx));
    }

    /// The file chooser's answer, if it came.
    fn poll_chooser(&mut self, outcomes: &mut Vec<Outcome>) {
        let Some((what, rx)) = &self.chooser else { return };
        let what = *what;
        let path = match rx.try_recv() {
            Ok(path) => path,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.chooser = None;
                self.state.export_password = None;
                return;
            }
        };
        self.chooser = None;
        let s = &mut self.state;
        match what {
            Chooser::Import if is_axion_export(&path) => {
                s.file_ask = Some(FileAsk::Restore(path));
                s.file_open = true;
                s.file_error = None;
            }
            Chooser::Import => outcomes.push(Outcome::ImportCsv(path)),
            Chooser::Export => {
                if let Some(password) = s.export_password.take() {
                    let date = jiff::Zoned::now().strftime("%Y-%m-%d").to_string();
                    let name = tr_fmt!("Axion Passwords {date}.json", date = date);
                    outcomes.push(Outcome::Export { path: path.join(name), password });
                }
            }
        }
        self.touch();
    }

    /// Before a kit frame: the site icons it shows, a file chooser's answer.
    pub fn before_frame(
        &mut self,
        kit: &mut impl ImageSink,
        passwords: &Passwords,
        favicons: &Favicons,
        config: &Config,
    ) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        if self.open {
            self.sync_icons(kit, passwords, favicons, config, &mut outcomes);
            self.poll_chooser(&mut outcomes);
        }
        outcomes
    }

    /// Builds the panel over a window of `window` (pt) while it is open.
    pub fn view(&mut self, ui: &mut Ui<Msg>, passwords: &Passwords, config: &mut Config, window: glam::Vec2) {
        if !self.open {
            return;
        }
        let settings = ui.theme().theme.controls.settings.clone();
        let t = &config.controls.passwords;
        let max = glam::Vec2::new(t.width, t.height);
        let min = glam::Vec2::new(t.min_width, t.min_height);
        let frame = crate::settings::panel_frame_within(&settings, max, min, window);
        let policy = Policy {
            weak_length: config.passwords.weak_length as usize,
            strong_length: config.passwords.strong_length as usize,
        };
        let model = Model::new(passwords, policy, &self.images);
        let state = &mut self.state;
        state.narrow = frame.w < t.compact_below_width;
        if !state.narrow {
            state.sidebar_over = false;
        }
        // What the panel's bindings write, apart from what other screens' did.
        let before = ui.take_changed();
        let mut open = true;
        let outside = ui.modal_panel_with(PANEL, &mut open, frame, settings.radius, true, |ui| {
            screen(ui, state, &model, config)
        });
        self.wrote |= ui.take_changed();
        if before {
            ui.mark_changed();
        }
        if !open {
            // Esc: it ends an edit first. A press outside drops the edit and closes.
            if state.draft.is_some() {
                ui.send(Msg::CancelEdit);
            }
            if outside || state.draft.is_none() {
                ui.send(Msg::Close);
            }
        }
    }

    /// Keeps the messages of a build (see [`Ui::with_own_messages`]) for the browser.
    pub fn post(&mut self, messages: Vec<Msg>) {
        self.posted.extend(messages);
    }

    /// The messages kept by [`PasswordsPanel::post`].
    pub fn take_posted(&mut self) -> Vec<Msg> {
        std::mem::take(&mut self.posted)
    }

    /// A message of the panel's widgets; what the browser must do comes back.
    pub fn message(&mut self, msg: Msg, passwords: &mut Passwords, config: &mut Config) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        match msg {
            Msg::Close => self.close(),
            msg => handle(&mut self.state, msg, passwords, config, &mut outcomes),
        }
        self.touch();
        if let Some(what) = self.state.choose.take() {
            self.open_chooser(what);
        }
        outcomes
    }

    /// After a kit frame: a config written by the panel.
    pub fn take_outcomes(&mut self) -> Vec<Outcome> {
        if std::mem::take(&mut self.wrote) { vec![Outcome::ConfigChanged] } else { Vec::new() }
    }

    /// A key no widget of the kit used, while the panel is open (its keymap action, if any).
    pub fn key(&mut self, action: Option<KeyAction>) -> KeyUse {
        let used = match action {
            Some(KeyAction::CloseTab | KeyAction::CloseWindow | KeyAction::OpenPasswords) => {
                self.close();
                KeyUse::Used
            }
            Some(KeyAction::Find | KeyAction::FocusAddressBar) => KeyUse::FocusSearch,
            _ => KeyUse::Unused,
        };
        self.touch();
        used
    }

    /// Registers the icons of the saved sites with the kit; asks for the ones not cached (up to
    /// `passwords.icon_fetch_limit` per opening).
    fn sync_icons(
        &mut self,
        kit: &mut impl ImageSink,
        passwords: &Passwords,
        favicons: &Favicons,
        config: &Config,
        outcomes: &mut Vec<Outcome>,
    ) {
        let Some(vault) = passwords.vault().filter(|v| v.is_unlocked()) else { return };
        if favicons.generation() != self.images_generation {
            self.images_generation = favicons.generation();
            self.images.clear();
        }
        let config = &config.passwords;
        let before = self.images.len();
        let mut missing = Vec::new();
        for item in vault.items() {
            let ItemData::Login(l) = &item.data else { continue };
            let host_name = site::display_host(&l.site);
            if host_name.is_empty() || self.images.contains_key(&host_name) {
                continue;
            }
            if let Some((texture, _)) = favicons.get(&l.site) {
                let id = image_id(&host_name);
                let srgb = texture.texture().format().is_srgb();
                kit.set_image(id, texture, srgb);
                self.images.insert(host_name, id);
            } else if config.fetch_missing_icons
                && missing.len() < config.icon_fetch_limit as usize
                && self.requested.insert(host_name.clone())
            {
                missing.push(host_name);
            }
        }
        if !missing.is_empty() {
            outcomes.push(Outcome::FetchIcons(missing));
        }
        if self.images.len() != before {
            self.touch();
        }
    }

    /// Capture aids: "first" / "row:N" select an item, "card" the first card, "edit" and
    /// "new" open the editor, "reveal" shows the password, "security" / "cards" pick a
    /// category, "search:TEXT" types into the search field, "unlock" answers the lock screen
    /// with the test password, "sidebar" toggles the sidebar.
    pub fn capture_step(
        &mut self,
        step: &str,
        passwords: &mut Passwords,
        config: &mut Config,
    ) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        let state = &mut self.state;
        let policy = Policy {
            weak_length: config.passwords.weak_length as usize,
            strong_length: config.passwords.strong_length as usize,
        };
        let no_images = HashMap::new();
        let pick = |state: &State, passwords: &Passwords, n: usize| {
            let model = Model::new(passwords, policy, &no_images);
            model.list(state).get(n).map(|i| i.id.clone())
        };
        let msg = match step {
            "unlock" => {
                *state.password = crate::passwords::TEST_PASSWORD.to_owned();
                Some(Msg::Unlock)
            }
            "first" => pick(state, passwords, 0).map(Msg::Select),
            row if row.starts_with("row:") => {
                let n = row["row:".len()..].parse().unwrap_or(0);
                pick(state, passwords, n).map(Msg::Select)
            }
            "card" => {
                let card = passwords.vault().and_then(|v| {
                    v.items().iter().find(|i| i.data.kind() == Kind::Card).map(|i| i.id.clone())
                });
                card.map(Msg::Select)
            }
            "edit" => Some(Msg::Edit),
            "new" => Some(Msg::New(Kind::Login)),
            "reveal" => Some(Msg::Reveal(2)),
            "delete" => Some(Msg::AskDelete),
            "security" => Some(Msg::Category(Category::Security)),
            "cards" => Some(Msg::Category(Category::Cards)),
            "passkeys" => Some(Msg::Category(Category::Passkeys)),
            "passkey" => {
                passwords.vault().and_then(|v| v.passkeys().first()).map(|p| Msg::Select(p.id.clone()))
            }
            "sidebar" => Some(Msg::ToggleSidebar),
            "lock" => Some(Msg::Lock),
            search if search.starts_with("search:") => {
                state.query = search["search:".len()..].to_owned();
                None
            }
            _ => None,
        };
        if let Some(msg) = msg {
            handle(state, msg, passwords, config, &mut outcomes);
        }
        self.touch();
        outcomes
    }
}

/// Applies a message of the panel's widgets.
fn handle(
    s: &mut State,
    msg: Msg,
    passwords: &mut Passwords,
    config: &mut Config,
    outcomes: &mut Vec<Outcome>,
) {
    if let Some(vault) = passwords.vault_mut() {
        vault.touch();
    }
    match msg {
        Msg::Category(category) => {
            s.category = category;
            s.draft = None;
            s.sidebar_over = false;
        }
        Msg::Select(id) => s.select(Some(id)),
        Msg::Sort(sort) => s.sort = sort,
        Msg::New(kind) => {
            s.select(None);
            s.draft =
                Some(Draft { id: None, data: ItemData::empty(kind), revealed: HashSet::new(), error: None });
        }
        Msg::Edit => {
            let item = s.selected.as_ref().and_then(|id| passwords.vault()?.get(id));
            if let Some(item) = item {
                s.draft = Some(Draft {
                    id: Some(item.id.clone()),
                    data: item.data.clone(),
                    revealed: HashSet::new(),
                    error: None,
                });
            }
        }
        Msg::CancelEdit => s.draft = None,
        Msg::Save => save(s, passwords),
        Msg::AskDelete => s.confirm_delete = true,
        Msg::Delete => {
            let id = s.draft.as_ref().and_then(|d| d.id.clone()).or_else(|| s.selected.clone());
            if let (Some(id), Some(vault)) = (id.clone(), passwords.vault_mut())
                && vault.passkey(&id).is_some()
            {
                match vault.delete_passkey(&id) {
                    Ok(()) => tracing::info!("passkey deleted from passwords"),
                    Err(e) => tracing::error!("deleting a passkey failed: {e}"),
                }
            } else if let (Some(id), Some(vault)) = (id, passwords.vault_mut()) {
                match vault.delete(&id) {
                    Ok(()) => tracing::info!("item deleted from passwords"),
                    Err(e) => tracing::error!("deleting from passwords failed: {e}"),
                }
            }
            s.select(None);
        }
        Msg::Reveal(i) => {
            if let Some(draft) = &mut s.draft {
                if !draft.revealed.remove(&i) {
                    draft.revealed.insert(i);
                }
            } else if s.revealed.contains(&i) {
                s.revealed.remove(&i);
            } else if asks_again(s, passwords, i) {
                ask(s, Reauth::Reveal(i));
            } else {
                s.revealed.insert(i);
            }
        }
        Msg::Copy(i) => {
            if asks_again(s, passwords, i) {
                ask(s, Reauth::Copy(i));
            } else {
                copy(s, passwords, i, outcomes);
            }
        }
        Msg::Generate => {
            let password = Zeroizing::new(axion_vault::generator::generate(
                config.passwords.generator_length as usize,
                config.passwords.generator_symbols,
            ));
            if let Some(draft) = &mut s.draft
                && let ItemData::Login(l) = &mut draft.data
            {
                l.password.zeroize();
                l.password.push_str(&password);
                // Shown, so the user sees what was made.
                draft.revealed.insert(2);
            }
        }
        Msg::Unlock => unlock(s, passwords, config, outcomes),
        Msg::Reauth => {
            let Some(reason) = s.reauth else { return };
            let password = std::mem::take(&mut s.reauth_password);
            match passwords.verify(&password) {
                Ok(()) => {
                    s.reauth = None;
                    s.reauth_open = false;
                    s.reauth_error = None;
                    match reason {
                        Reauth::Reveal(i) => {
                            s.revealed.insert(i);
                        }
                        Reauth::Copy(i) => copy(s, passwords, i, outcomes),
                    }
                }
                Err(e) => {
                    s.reauth_error = Some(crate::passwords::describe(&e));
                    s.reauth_open = true;
                }
            }
        }
        Msg::Lock => {
            s.forget();
            outcomes.push(Outcome::LockAccount);
        }
        Msg::ToggleSidebar if s.narrow => s.sidebar_over = !s.sidebar_over,
        Msg::ToggleSidebar => s.sidebar_hidden = !s.sidebar_hidden,
        Msg::Import => s.choose = Some(Chooser::Import),
        Msg::Export => {
            s.file_ask = Some(FileAsk::Export);
            s.file_open = true;
            s.file_error = None;
            s.file_password.zeroize();
        }
        Msg::FileAnswer => {
            let password = std::mem::take(&mut s.file_password);
            match s.file_ask.take() {
                Some(FileAsk::Export) => match passwords.verify(&password) {
                    Ok(()) => {
                        s.export_password = Some(password);
                        s.choose = Some(Chooser::Export);
                        s.file_open = false;
                    }
                    Err(e) => {
                        s.file_ask = Some(FileAsk::Export);
                        s.file_error = Some(crate::passwords::describe(&e));
                        s.file_open = true;
                    }
                },
                Some(FileAsk::Restore(path)) => {
                    s.file_open = false;
                    outcomes.push(Outcome::Restore { path, password });
                }
                None => {}
            }
        }
        Msg::Close => {}
    }
}

/// Whether field `i` of the selected item asks for the password every time.
fn asks_again(s: &State, passwords: &Passwords, i: usize) -> bool {
    let kind = s.selected.as_ref().and_then(|id| passwords.vault()?.get(id)).map(|item| item.data.kind());
    kind.is_some_and(|kind| fields(kind).get(i).is_some_and(|&(_, secret)| asks_every_time(kind, secret)))
}

fn ask(s: &mut State, reason: Reauth) {
    s.reauth = Some(reason);
    s.reauth_open = true;
    s.reauth_error = None;
    s.reauth_password.zeroize();
}

/// Copies field `i` of the selected item.
fn copy(s: &mut State, passwords: &Passwords, i: usize, outcomes: &mut Vec<Outcome>) {
    let value = s
        .selected
        .as_ref()
        .and_then(|id| passwords.vault()?.get(id))
        .map(|item| Zeroizing::new(field(&item.data, i).to_owned()));
    if let Some(value) = value {
        outcomes.push(Outcome::Copy(value));
        s.copied = Some(i);
    }
}

/// The lock screen's password: checked (or, for a new vault, set up), unlocking the vault.
fn unlock(s: &mut State, passwords: &mut Passwords, config: &Config, outcomes: &mut Vec<Outcome>) {
    let Some(vault) = passwords.vault() else { return };
    let password = std::mem::take(&mut s.password);
    let result = if !vault.is_set_up() {
        let confirm = std::mem::take(&mut s.confirm);
        if password.chars().count() < MIN_MASTER_LENGTH {
            s.error = Some(tr_fmt!("Use at least {count} characters.", count = MIN_MASTER_LENGTH));
            return;
        }
        if *password != *confirm {
            s.error = Some(tr("The passwords don't match.").to_owned());
            return;
        }
        passwords.set_up_password(config, &password).map(|()| true)
    } else if vault.is_unlocked() {
        passwords.verify(&password).map(|()| false)
    } else {
        passwords.unlock_with(config, &password).map(|()| true)
    };
    match result {
        Ok(unlocked) => {
            s.verified = true;
            s.error = None;
            if unlocked {
                outcomes.push(Outcome::Unlocked);
            }
        }
        Err(VaultError::WrongPassword) => s.error = Some(tr("Wrong password").to_owned()),
        Err(e) => {
            tracing::error!("unlocking passwords failed: {e}");
            s.error = Some(crate::passwords::describe(&e));
        }
    }
}

/// Saves the item being edited (after checking it has what it needs).
fn save(s: &mut State, passwords: &mut Passwords) {
    let Some(draft) = &mut s.draft else { return };
    for i in 0..fields(draft.data.kind()).len() {
        if let Some(value) = field_mut(&mut draft.data, i) {
            let trimmed = value.trim().to_owned();
            value.zeroize();
            value.push_str(&trimmed);
        }
    }
    let kind = draft.data.kind();
    let missing = match &draft.data {
        ItemData::Login(l) if l.site.is_empty() || l.password.is_empty() => {
            Some(tr("Add a website and a password."))
        }
        ItemData::Card(c) if c.number.is_empty() => Some(tr("Add the card number.")),
        ItemData::Address(_) | ItemData::Note(_)
            if (0..fields(kind).len()).all(|i| field(&draft.data, i).is_empty()) =>
        {
            Some(tr("Fill in at least one field."))
        }
        _ => None,
    };
    if let Some(message) = missing {
        draft.error = Some(message.to_owned());
        return;
    }
    let Some(vault) = passwords.vault_mut() else { return };
    let result = match &draft.id {
        Some(id) => vault.update(id, draft.data.clone()).map(|()| id.clone()),
        None => vault.add(draft.data.clone()),
    };
    match result {
        Ok(id) => {
            s.draft = None;
            s.revealed.clear();
            s.selected = Some(id);
        }
        Err(e) => {
            tracing::error!("saving to passwords failed: {e}");
            draft.error = Some(crate::passwords::describe(&e));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// What the screen reads

/// The vault as the screen sees it while it builds.
struct Model<'a> {
    vault: Option<&'a Vault>,
    account: &'a str,
    issues: HashMap<String, Issues>,
    images: &'a HashMap<String, u64>,
}

impl<'a> Model<'a> {
    fn new(passwords: &'a Passwords, policy: Policy, images: &'a HashMap<String, u64>) -> Self {
        let vault = passwords.vault();
        let issues =
            vault.filter(|v| v.is_unlocked()).map(|v| audit::audit(v.items(), policy)).unwrap_or_default();
        Self { vault, account: passwords.account_name(), issues, images }
    }

    fn items(&self) -> &'a [Item] {
        self.vault.filter(|v| v.is_unlocked()).map_or(&[], Vault::items)
    }

    fn count(&self, category: Category) -> usize {
        if category == Category::Passkeys {
            return crate::passkeys_panel::count(self.vault);
        }
        self.items().iter().filter(|i| category.holds(i, &self.issues)).count()
    }

    /// The category's items matching the search, in the chosen order.
    fn list(&self, s: &State) -> Vec<&'a Item> {
        let mut list: Vec<&Item> = self
            .items()
            .iter()
            .filter(|i| s.category.holds(i, &self.issues) && i.data.matches(&s.query))
            .collect();
        match s.sort {
            Sort::Title => list.sort_by_cached_key(|i| i.data.title().to_lowercase()),
            Sort::Edited => list.sort_by_key(|i| std::cmp::Reverse(i.modified)),
        }
        list
    }

    fn get(&self, id: &str) -> Option<&'a Item> {
        self.items().iter().find(|i| i.id == id)
    }

    /// The site's icon image, if one is registered.
    fn image(&self, data: &ItemData) -> Option<u64> {
        match data {
            ItemData::Login(l) => self.images.get(&site::display_host(&l.site)).copied(),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The screen

fn screen(ui: &mut Ui<Msg>, s: &mut State, model: &Model<'_>, config: &mut Config) {
    let unlocked = model.vault.is_some_and(Vault::is_unlocked);
    let open = unlocked && s.verified;
    ui.row("passwords", |ui| {
        if open {
            if !s.sidebar_hidden && !s.narrow {
                sidebar(ui, s, model);
            }
            list(ui, s, model);
            ui.element("divider")
                .width(config.controls.split.divider_width)
                .fill_height()
                .fill(ColorRole::Separator);
            detail(ui, s, model, config);
            if s.narrow && s.sidebar_over {
                // Over the list, from the panel's left edge: opaque, with an edge line.
                let width = config.controls.split.divider_width;
                let over = ui
                    .row("sidebar-over", |ui| {
                        sidebar(ui, s, model);
                        ui.element("edge").width(width).fill_height().fill(ColorRole::Separator);
                    })
                    .fill(ColorRole::ContentBackground)
                    .fill_height()
                    .node();
                let style = ui.style_mut(over);
                style.position = axion_ui::taffy::Position::Absolute;
                style.inset.left = axion_ui::taffy::LengthPercentageAuto::length(0.0);
                style.inset.top = axion_ui::taffy::LengthPercentageAuto::length(0.0);
            }
        } else {
            locked(ui, s, model);
        }
    })
    .align(Align::Stretch)
    .fill_width()
    .fill_height()
    .fill(ColorRole::ContentBackground);
    if open {
        alerts(ui, s, model);
    }
}

/// The round glass close button, where a window's buttons would be (one level above the
/// panel's card, so the glass sees the card under it): Settings' size and place
/// (`controls.settings.x_size`, `x_inset`), its centre on the header's centre line and as far
/// from the panel's left edge as from its top. `left` is how far from the panel's left edge
/// its row puts it, `down` how far below the header's centre line; it moves by the difference
/// (by its margins; the row and its other items stay put).
fn close_button(ui: &mut Ui<Msg>, left: f32, down: f32) {
    let t = ui.theme().theme.controls.settings.clone();
    let mut close = ui
        .toolbar_button("close", Icon::X)
        .diameter(t.x_size)
        .glass(Level::FLOATING)
        .tooltip(tr("Close"))
        .on_click(Msg::Close);
    let node = close.node();
    let style = close.ui().style_mut(node);
    style.margin.left = axion_ui::taffy::LengthPercentageAuto::length(t.x_inset - left);
    style.margin.bottom = axion_ui::taffy::LengthPercentageAuto::length(2.0 * down);
}

fn sidebar(ui: &mut Ui<Msg>, s: &mut State, model: &Model<'_>) {
    let t = ui.theme().theme.controls.passwords.clone();
    ui.column("sidebar", |ui| {
        ui.column("card", |ui| {
            ui.row("top", |ui| {
                // The card is inset by `sidebar_inset`: this row's centre lies half of it below
                // the header's centre line.
                close_button(ui, t.sidebar_inset + t.tile_padding, 0.5 * t.sidebar_inset);
                ui.spacer();
                ui.button("toggle")
                    .icon(Icon::Sidebar)
                    .borderless()
                    .tooltip(tr("Hide Sidebar"))
                    .on_click(Msg::ToggleSidebar);
            })
            .height(t.toolbar_height - t.sidebar_inset)
            .padding_x(t.tile_padding);
            ui.column("tiles", |ui| {
                for (r, row) in TILES.iter().enumerate() {
                    ui.tile_row(("row", r as u64), |ui| {
                        for cell in row {
                            match cell {
                                Some(category) => {
                                    let category = *category;
                                    ui.category_tile(
                                        category.key(),
                                        category.title(),
                                        category.icon(),
                                        category.hue(),
                                    )
                                    .count(model.count(category))
                                    .selected(s.category == category)
                                    .on_click(Msg::Category(category));
                                }
                                None => {
                                    ui.tile_space();
                                }
                            }
                        }
                    });
                }
            })
            .gap(t.tile_gap)
            .padding_x(t.tile_padding);
        })
        .grow(1.0)
        .corner(Corner::Radius(t.sidebar_radius))
        .fill(ColorRole::SidebarBackground);
    })
    .width(t.sidebar_width)
    .shrink(0.0)
    .padding(t.sidebar_inset)
    .fill_height();
}

fn list(ui: &mut Ui<Msg>, s: &mut State, model: &Model<'_>) {
    let t = ui.theme().theme.controls.passwords.clone();
    let items = model.list(s);
    let passkeys =
        (s.category == Category::Passkeys).then(|| crate::passkeys_panel::list(model.vault, &s.query));
    let shown = passkeys.as_ref().map_or(items.len(), Vec::len);
    ui.column("list", |ui| {
        ui.row("header", |ui| {
            if s.sidebar_hidden || s.narrow {
                close_button(ui, t.header_padding, 0.0);
                ui.button("toggle")
                    .icon(Icon::Sidebar)
                    .borderless()
                    .tooltip(tr("Show Sidebar"))
                    .on_click(Msg::ToggleSidebar);
            }
            ui.column("titles", |ui| {
                ui.label(s.category.title()).text_role(TextRole::Title3).emphasized();
                ui.label(&tr_n("{n} Item", "{n} Items", shown)).text_role(TextRole::Subheadline).secondary();
            })
            .grow(1.0);
            let sort = ui.button("sort").icon(Icon::Sort).borderless().tooltip(tr("Sort By")).response();
            ui.menu_for("sort-menu", &sort, |m| {
                m.item(tr("Title")).checked(s.sort == Sort::Title).on_click(Msg::Sort(Sort::Title));
                m.item(tr("Date Edited")).checked(s.sort == Sort::Edited).on_click(Msg::Sort(Sort::Edited));
            });
            let add = ui.button("add").icon(Icon::Plus).borderless().tooltip(tr("New")).response();
            let more = ui.button("more").icon(Icon::More).borderless().tooltip(tr("More")).response();
            ui.menu_for("more-menu", &more, |m| {
                m.item(tr("Import Passwords…")).on_click(Msg::Import);
                m.item(tr("Export Passwords…")).on_click(Msg::Export);
            });
            ui.menu_for("add-menu", &add, |m| {
                m.item(tr("New Password")).menu_icon(Icon::Key).on_click(Msg::New(Kind::Login));
                m.item(tr("New Card")).menu_icon(Icon::Card).on_click(Msg::New(Kind::Card));
                m.item(tr("New Address")).menu_icon(Icon::Home).on_click(Msg::New(Kind::Address));
                m.item(tr("New Note")).menu_icon(Icon::Note).on_click(Msg::New(Kind::Note));
            });
        })
        .height(t.toolbar_height)
        .padding_x(t.header_padding)
        .gap(t.row_gap);
        ui.scroll_view("items", |ui| {
            if let Some(passkeys) = passkeys.as_ref().filter(|p| !p.is_empty()) {
                crate::passkeys_panel::rows(ui, passkeys, s.selected.as_deref(), &t);
                return;
            }
            if items.is_empty() {
                let text = if !s.query.trim().is_empty() {
                    tr("No Results")
                } else if s.category == Category::Security {
                    tr("No Issues Found")
                } else if s.category == Category::Passkeys {
                    tr("Passkeys you create on websites appear here.")
                } else {
                    tr("Nothing saved yet.")
                };
                ui.column("empty", |ui| {
                    ui.label(text).secondary().align_text(TextAlign::Center);
                })
                .padding(t.header_padding)
                .align(Align::Center);
                return;
            }
            let selected = s.selected.as_deref();
            for (i, item) in items.iter().enumerate() {
                let on = selected == Some(item.id.as_str());
                // A hairline between rows, but not beside the selection.
                let after_selected = i > 0 && selected == Some(items[i - 1].id.as_str());
                if i > 0 {
                    let width = ui.theme().theme.controls.form.separator_width;
                    let shown = !on && !after_selected;
                    // Under the text only, like the Passwords app.
                    ui.row(("sep", i as u64), |ui| {
                        ui.element("inset").width(t.row_padding + t.row_icon + t.row_gap);
                        if shown {
                            ui.element("line").height(width).grow(1.0).fill(ColorRole::Separator);
                        }
                    })
                    .height(width);
                }
                row(ui, item, model, on, &t);
            }
        })
        .content_padding(t.list_padding)
        .grow(1.0);
    })
    .width(t.list_width)
    .shrink(0.0)
    .fill_height();
}

/// One item of the list.
fn row(ui: &mut Ui<Msg>, item: &Item, model: &Model<'_>, selected: bool, t: &axion_config::PasswordsWindow) {
    let (text, secondary) = if selected {
        (ColorRole::OnAccent, ColorRole::OnAccent)
    } else {
        (ColorRole::Label, ColorRole::SecondaryLabel)
    };
    let mut b = ui
        .row(format!("item-{}", item.id), |ui| {
            site_icon(ui, &item.data, model, t.row_icon);
            ui.column("texts", |ui| {
                ui.label(&item.data.title()).emphasized().color(text);
                let subtitle = item.data.subtitle();
                if !subtitle.is_empty() {
                    ui.label(&subtitle).text_role(TextRole::Subheadline).color(secondary);
                }
            })
            .grow(1.0);
        })
        .height(t.row_height)
        .padding_x(t.row_padding)
        .gap(t.row_gap)
        .corner(Corner::Radius(t.row_radius))
        .on_click(Msg::Select(item.id.clone()));
    if selected {
        b = b.fill(ColorRole::Accent);
    }
    let node = b.node();
    drop(b);
    if !selected {
        axion_kit::controls::common::shine(ui, node, axion_kit::Shine::Own);
    }
}

/// A site's icon, or a tile with its first letter (or the kind's glyph).
fn site_icon(ui: &mut Ui<Msg>, data: &ItemData, model: &Model<'_>, side: f32) {
    let radius = side * ui.theme().theme.controls.passwords.icon_radius_share;
    let colors = ui.theme().theme.colors;
    let node = ui
        .element("icon")
        .width(side)
        .height(side)
        .corner(Corner::Radius(radius))
        .align(Align::Center)
        .justify(Justify::Center)
        .node();
    if let Some(id) = model.image(data) {
        ui.paint(node, PaintOp::Image { id, opacity: 1.0 });
        return;
    }
    let title = data.title();
    let hue = tile_hue(&title, data.kind());
    ui.paint(node, PaintOp::Fill { color: Ink::Rgba(axion_kit::rgba(hue.color(&colors))), inset: 0.0 });
    let white = Ink::Rgba(axion_kit::rgba(colors.on_accent));
    let glyph = match data.kind() {
        Kind::Login => None,
        Kind::Card => Some(Icon::Card),
        Kind::Address => Some(Icon::Home),
        Kind::Note => Some(Icon::Note),
    };
    match glyph {
        Some(icon) => {
            let size = side * ui.theme().theme.controls.sidebar.icon_glyph_share;
            ui.paint(node, PaintOp::Icon { icon, weight: axion_kit::Weight::Fill, size, color: white });
        }
        None => {
            let letter: String = title.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            let role = if side >= ui.theme().theme.controls.passwords.detail_icon {
                TextRole::LargeTitle
            } else {
                TextRole::Headline
            };
            ui.with_parent(node, |ui| {
                ui.label(&letter)
                    .text_role(role)
                    .emphasized()
                    .color(ColorRole::OnAccent)
                    .align_text(TextAlign::Center);
            });
        }
    }
}

/// A steady colour for a letter tile (the same site always gets the same one).
fn tile_hue(title: &str, kind: Kind) -> Hue {
    match kind {
        Kind::Card => return Hue::Green,
        Kind::Note => return Hue::Yellow,
        Kind::Address => return Hue::Purple,
        Kind::Login => {}
    }
    const HUES: [Hue; 8] =
        [Hue::Blue, Hue::Indigo, Hue::Teal, Hue::Orange, Hue::Pink, Hue::Green, Hue::Purple, Hue::Graphite];
    let sum: usize = title.bytes().map(usize::from).sum();
    HUES[sum % HUES.len()]
}

fn detail(ui: &mut Ui<Msg>, s: &mut State, model: &Model<'_>, config: &mut Config) {
    let t = ui.theme().theme.controls.passwords.clone();
    let item = s.selected.as_deref().and_then(|id| model.get(id));
    ui.column("detail", |ui| {
        ui.row("toolbar", |ui| {
            ui.spacer();
            ui.button("lock").icon(Icon::Lock).borderless().tooltip(tr("Lock Passwords")).on_click(Msg::Lock);
            if s.draft.is_some() {
                ui.button("cancel").label(tr("Cancel")).on_click(Msg::CancelEdit);
                ui.button("save").label(tr("Save")).default_button().on_click(Msg::Save);
            } else {
                ui.button("edit").label(tr("Edit")).enabled(item.is_some()).on_click(Msg::Edit);
            }
            // A plain field: toolbar glass would lie on the panel's card at its own level.
            ui.search_field("search", &mut s.query).placeholder(tr("Search")).width(t.list_width * 0.6);
        })
        .height(t.toolbar_height)
        .padding_x(t.header_padding)
        .gap(t.row_gap);
        ui.scroll_view("content", |ui| {
            ui.column("centre", |ui| {
                let passkey =
                    s.selected.as_deref().and_then(|id| crate::passkeys_panel::get(model.vault, id));
                if let Some(passkey) = passkey.filter(|_| s.category == Category::Passkeys) {
                    crate::passkeys_panel::detail(ui, passkey, &t);
                } else if s.draft.is_some() {
                    editor(ui, s, model, config, &t);
                } else if let Some(item) = item {
                    view_item(ui, s, model, item, &t);
                } else {
                    empty_detail(ui, model, &t);
                }
            })
            .max_width(t.detail_max_width)
            .fill_width()
            .padding(t.detail_padding)
            .gap(t.detail_gap);
        })
        .hard_edge()
        .grow(1.0);
    })
    .grow(1.0)
    .min_width(0.0)
    .fill_height();
}

fn empty_detail(ui: &mut Ui<Msg>, model: &Model<'_>, t: &axion_config::PasswordsWindow) {
    let none = model.items().is_empty();
    ui.column("empty", |ui| {
        glyph(ui, Icon::Key, t.detail_icon, ColorRole::TertiaryLabel);
        if none {
            ui.label(tr("No Passwords Saved")).text_role(TextRole::Title2).emphasized();
            ui.label(tr("Passwords you save when you sign in to websites appear here."))
                .secondary()
                .align_text(TextAlign::Center);
            ui.button("new").label(tr("New Password")).on_click(Msg::New(Kind::Login));
        } else {
            ui.label(tr("Select an item.")).secondary();
        }
    })
    .align(Align::Center)
    .gap(t.row_gap)
    .padding_y(t.detail_icon);
}

/// A large glyph, `side` pt square.
fn glyph(ui: &mut Ui<Msg>, icon: Icon, side: f32, color: ColorRole) {
    let node = ui.element("glyph").width(side).height(side).node();
    ui.paint(
        node,
        PaintOp::Icon { icon, weight: axion_kit::Weight::Regular, size: side, color: color.into() },
    );
}

/// The big icon and the title over the cards.
fn heading(
    ui: &mut Ui<Msg>,
    data: &ItemData,
    model: &Model<'_>,
    title: &str,
    t: &axion_config::PasswordsWindow,
) {
    ui.row("heading", |ui| {
        site_icon(ui, data, model, t.detail_icon);
        ui.label(title).text_role(TextRole::Title1).emphasized().shrink(1.0);
    })
    .gap(t.detail_gap);
}

fn view_item(
    ui: &mut Ui<Msg>,
    s: &mut State,
    model: &Model<'_>,
    item: &Item,
    t: &axion_config::PasswordsWindow,
) {
    let kind = item.data.kind();
    heading(ui, &item.data, model, &item.data.title(), t);
    ui.form_section("fields", |ui| {
        for (i, &(label, secret)) in fields(kind).iter().enumerate() {
            let value = field(&item.data, i);
            // A login's website shows as the title already; its other empty fields are left out.
            if value.trim().is_empty() {
                continue;
            }
            let shown = !secret || s.revealed.contains(&i);
            let label = field_label(kind, i, label);
            ui.form_row(("field", i as u64), label, |ui| {
                let text = if shown { value } else { HIDDEN };
                ui.label(text).secondary().align_text(TextAlign::End).shrink(1.0);
                if secret {
                    let (icon, tip) =
                        if shown { (Icon::EyeOff, tr("Hide")) } else { (Icon::Eye, tr("Show")) };
                    ui.button("reveal").icon(icon).borderless().tooltip(tip).on_click(Msg::Reveal(i));
                }
                let icon = if s.copied == Some(i) { Icon::Check } else { Icon::Copy };
                ui.button("copy").icon(icon).borderless().tooltip(tr("Copy")).on_click(Msg::Copy(i));
            });
        }
        let edited = jiff::Timestamp::from_second(item.modified)
            .map(|t| t.strftime("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default();
        ui.form_row("modified", tr("Modified"), |ui| {
            ui.label(&edited).secondary();
        });
    });
    if kind == Kind::Login {
        issues_card(ui, model.issues.get(&item.id).copied().unwrap_or_default(), t);
    }
}

/// The label of field `i` as the details show it (Apple's names for a login's).
fn field_label(kind: Kind, i: usize, label: &'static str) -> &'static str {
    match (kind, i) {
        (Kind::Login, 0) => tr("Website"),
        (Kind::Login, 1) => tr("User Name"),
        _ => tr(label),
    }
}

/// Whether the password has issues, and what they mean.
fn issues_card(ui: &mut Ui<Msg>, issues: Issues, t: &axion_config::PasswordsWindow) {
    let mut lines: Vec<(&str, &str)> = Vec::new();
    if issues.common {
        lines.push((
            tr("Commonly Used Password"),
            tr("This password is on lists of the passwords people use most. It is easy to guess."),
        ));
    }
    if issues.reused {
        lines.push((
            tr("Reused Password"),
            tr("Other websites use this password too. If one of them leaks it, this account is at risk."),
        ));
    }
    if issues.weak {
        lines.push((tr("Weak Password"), tr("This password is short or simple, so it is easy to guess.")));
    }
    ui.form_section("security", |ui| {
        if lines.is_empty() {
            ui.form_row("ok", tr("No Issues Found"), |ui| {
                ui.icon(Icon::ShieldCheck).color(ColorRole::Accent);
            })
            .subtitle(tr("This password is strong and not used anywhere else."));
        }
        for (i, (title, text)) in lines.iter().enumerate() {
            ui.form_row(("issue", i as u64), title, |ui| {
                ui.icon(Icon::Warning).color(ColorRole::Destructive);
            })
            .subtitle(text);
        }
    })
    .note(tr("Checked on this device; passwords are never sent anywhere."));
    let _ = t;
}

fn editor(
    ui: &mut Ui<Msg>,
    s: &mut State,
    model: &Model<'_>,
    config: &mut Config,
    t: &axion_config::PasswordsWindow,
) {
    let Some(draft) = &mut s.draft else { return };
    let kind = draft.data.kind();
    let title = match (&draft.id, kind) {
        (Some(_), _) => draft.data.title(),
        (None, Kind::Login) => tr("New Password").to_owned(),
        (None, Kind::Card) => tr("New Card").to_owned(),
        (None, Kind::Address) => tr("New Address").to_owned(),
        (None, Kind::Note) => tr("New Note").to_owned(),
    };
    heading(ui, &draft.data, model, &title, t);
    let revealed = draft.revealed.clone();
    ui.form_section("fields", |ui| {
        for (i, &(label, secret)) in fields(kind).iter().enumerate() {
            let label = field_label(kind, i, label);
            let Some(value) = field_mut(&mut draft.data, i) else { continue };
            ui.form_row(("field", i as u64), label, |ui| {
                if secret && !revealed.contains(&i) {
                    ui.secure_field("value", value)
                        .placeholder(label)
                        .on_submit(Msg::Save)
                        .width(t.field_width);
                } else {
                    ui.text_field("value", value)
                        .placeholder(label)
                        .on_submit(Msg::Save)
                        .width(t.field_width);
                }
                if secret {
                    let (icon, tip) = if revealed.contains(&i) {
                        (Icon::EyeOff, tr("Hide"))
                    } else {
                        (Icon::Eye, tr("Show"))
                    };
                    ui.button("reveal").icon(icon).borderless().tooltip(tip).on_click(Msg::Reveal(i));
                } else {
                    // The room of the eye button, so the fields line up.
                    let side = ui.theme().size(axion_kit::ControlSize::Medium).height;
                    ui.element("slot").width(side);
                }
            });
        }
    });
    if kind == Kind::Login {
        let p = &mut config.passwords;
        let mut length = p.generator_length as f32;
        ui.form_section("generator", |ui| {
            ui.form_row("length", tr("Length"), |ui| {
                ui.label(&p.generator_length.to_string()).secondary();
                ui.slider("slider", &mut length, GENERATOR_RANGE)
                    .step(GENERATOR_STEP)
                    .width(t.field_width / 2.0);
            });
            ui.form_switch("symbols", tr("Symbols"), &mut p.generator_symbols);
            ui.form_row("generate", "", |ui| {
                ui.button("generate").label(tr("Generate Password")).on_click(Msg::Generate);
            });
        })
        .header(tr("Password Generator"));
        p.generator_length = length.round() as u32;
    }
    if let Some(error) = &draft.error {
        ui.label(error).color(ColorRole::Destructive);
    }
    if draft.id.is_some() {
        ui.row("delete-row", |ui| {
            ui.button("delete").label(tr("Delete…")).destructive().on_click(Msg::AskDelete);
        });
    }
}

/// The delete confirmation and the password alert before card details.
fn alerts(ui: &mut Ui<Msg>, s: &mut State, model: &Model<'_>) {
    let ask = s.file_ask.clone();
    let (password, error) = (&mut s.file_password, s.file_error.clone());
    ui.alert("file", &mut s.file_open, |a| {
        a.icon(Icon::Key);
        match &ask {
            Some(FileAsk::Restore(_)) => {
                a.title(tr("Restore Axion Export"));
                a.message(tr("Enter the password the export was made with."));
            }
            _ => {
                a.title(tr("Export Passwords"));
                a.message(&tr_fmt!(
                    "The export is encrypted with the password of “{name}”. Enter it to continue.",
                    name = model.account
                ));
            }
        }
        a.accessory(|ui| {
            ui.secure_field("password", password)
                .placeholder(tr("Password"))
                .on_submit(Msg::FileAnswer)
                .fill_width();
            if let Some(error) = &error {
                ui.label(error).text_role(TextRole::Subheadline).color(ColorRole::Destructive);
            }
        });
        a.button(tr("Continue")).on_click(Msg::FileAnswer);
        a.button(tr("Cancel")).cancel();
    });
    let name = s
        .draft
        .as_ref()
        .and_then(|d| d.id.clone())
        .or_else(|| s.selected.clone())
        .and_then(|id| {
            let passkey = crate::passkeys_panel::get(model.vault, &id).map(|p| p.data.rp_id.clone());
            passkey.or_else(|| model.get(&id).map(|i| i.data.title()))
        })
        .unwrap_or_default();
    ui.alert("delete", &mut s.confirm_delete, |a| {
        a.icon(Icon::Trash);
        a.title(&tr_fmt!("Delete “{name}”?", name = name));
        a.message(tr("It is deleted right away and can't be restored."));
        a.button(tr("Delete")).destructive().on_click(Msg::Delete);
        a.button(tr("Cancel")).cancel();
    });
    let reason = s.reauth;
    let account = model.account;
    let (password, error) = (&mut s.reauth_password, s.reauth_error.clone());
    ui.alert("reauth", &mut s.reauth_open, |a| {
        a.icon(Icon::Lock);
        a.title(match reason {
            Some(Reauth::Copy(_)) => tr("Copy Card Details"),
            _ => tr("Show Card Details"),
        });
        a.message(&tr_fmt!("Enter the password of “{name}” to continue.", name = account));
        a.accessory(|ui| {
            ui.secure_field("password", password)
                .placeholder(tr("Account password"))
                .on_submit(Msg::Reauth)
                .fill_width();
            if let Some(error) = &error {
                ui.label(error).text_role(TextRole::Subheadline).color(ColorRole::Destructive);
            }
        });
        a.button(tr("Continue")).on_click(Msg::Reauth);
        a.button(tr("Cancel")).cancel();
    });
}

/// The lock screen: unlock (or set up) before anything shows.
fn locked(ui: &mut Ui<Msg>, s: &mut State, model: &Model<'_>) {
    let t = ui.theme().theme.controls.passwords.clone();
    let set_up = model.vault.is_some_and(Vault::is_set_up);
    ui.column("locked", |ui| {
        ui.row("top", |ui| close_button(ui, t.header_padding, 0.0))
            .height(t.toolbar_height)
            .padding_x(t.header_padding);
        ui.column("card", |ui| {
            glyph(ui, Icon::Lock, t.unlock_icon, ColorRole::SecondaryLabel);
            let Some(_) = model.vault else {
                ui.label(tr("Passwords Unavailable")).text_role(TextRole::Title2).emphasized();
                ui.label(tr("The password vault couldn't be opened."))
                    .secondary()
                    .align_text(TextAlign::Center);
                return;
            };
            if set_up {
                ui.label(tr("Passwords Is Locked")).text_role(TextRole::Title2).emphasized();
                ui.label(&tr_fmt!("Enter the password of “{name}” to continue.", name = model.account))
                    .secondary()
                    .align_text(TextAlign::Center);
                ui.secure_field("password", &mut s.password)
                    .placeholder(tr("Account password"))
                    .on_submit(Msg::Unlock)
                    .width(t.unlock_width);
            } else {
                ui.label(tr("Set Up Passwords")).text_role(TextRole::Title2).emphasized();
                ui.label(&tr_fmt!("Choose a password for “{name}”.", name = model.account))
                    .secondary()
                    .align_text(TextAlign::Center);
                ui.label(tr("It encrypts Passwords and locks private tabs."))
                    .secondary()
                    .align_text(TextAlign::Center);
                ui.secure_field("password", &mut s.password)
                    .placeholder(tr("Account password"))
                    .width(t.unlock_width);
                ui.secure_field("confirm", &mut s.confirm)
                    .placeholder(tr("Repeat password"))
                    .on_submit(Msg::Unlock)
                    .width(t.unlock_width);
            }
            if let Some(error) = &s.error {
                ui.label(error).text_role(TextRole::Subheadline).color(ColorRole::Destructive);
            }
            let button = if set_up { tr("Unlock") } else { tr("Create") };
            ui.button("unlock").label(button).default_button().on_click(Msg::Unlock);
        })
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(t.row_gap)
        .grow(1.0)
        .padding(t.detail_padding);
    })
    .grow(1.0);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axion_config::Scheme;
    use axion_kit::{EstimateMeasure, FrameInfo, InputEvent, KitTheme, PointerButton};
    use axion_vault::{Login, MemoryDeviceKey};

    use super::*;

    fn login(site: &str, user: &str, password: &str) -> ItemData {
        ItemData::Login(Login {
            site: site.into(),
            username: user.into(),
            password: password.into(),
            notes: String::new(),
        })
    }

    struct Rig {
        ui: Ui<Msg>,
        state: State,
        passwords: Passwords,
        config: Config,
        time: f32,
        window: [f32; 2],
    }

    impl Rig {
        fn new(items: &[ItemData]) -> Self {
            let dir = tempfile::tempdir().expect("temp dir");
            let device: Arc<dyn axion_vault::DeviceKey> = Arc::new(MemoryDeviceKey::random());
            let mut passwords = Passwords::new(&dir.path().join("vault.sqlite"), device, "Test");
            let config = Config::default();
            passwords.set_up_password(&config, crate::passwords::TEST_PASSWORD).expect("set up");
            for item in items {
                passwords.vault_mut().expect("vault").add(item.clone()).expect("add");
            }
            std::mem::forget(dir);
            let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
            ui.set_text_measure(Box::new(EstimateMeasure::default()));
            Self { ui, state: State::default(), passwords, config, time: 0.0, window: [1280.0, 800.0] }
        }

        fn build(&mut self) {
            self.time += 0.1;
            let info = FrameInfo { viewport: self.window, scale: 1.0, time: self.time };
            let images = HashMap::new();
            let model = Model::new(&self.passwords, Policy::default(), &images);
            let (state, config) = (&mut self.state, &mut self.config);
            let tokens = config.controls.settings.clone();
            let frame = crate::settings::panel_frame(&tokens, glam::Vec2::from(self.window));
            state.narrow = frame.w < config.controls.passwords.compact_below_width;
            self.ui.frame(info, |ui| {
                ui.modal_panel(PANEL, &mut true, frame, tokens.radius, |ui| {
                    ui.a11y_label_parent(tr("Passwords"));
                    screen(ui, state, &model, config)
                })
            });
            let messages: Vec<Msg> = self.ui.drain_messages().collect();
            let mut outcomes = Vec::new();
            for msg in messages {
                handle(&mut self.state, msg, &mut self.passwords, &mut self.config, &mut outcomes);
            }
        }

        fn click(&mut self, suffix: &str) {
            self.build();
            let path = self.ui.key_paths().into_iter().find(|p| p.ends_with(suffix));
            let path = path.unwrap_or_else(|| panic!("no {suffix} in {:?}", self.ui.key_paths()));
            let rect = self.ui.rect_of(Ui::<Msg>::key_for(&path)).expect("laid out");
            for pressed in [true, false] {
                self.ui.push_input(InputEvent::PointerMoved(rect.center()));
                self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
                self.build();
            }
        }

        fn paths(&self) -> Vec<String> {
            self.ui.key_paths()
        }
    }

    #[test]
    fn opening_asks_for_the_password_then_shows_three_columns() {
        let mut rig = Rig::new(&[login("https://example.com", "me", "Test-Only-Pass-0001")]);
        rig.build();
        assert!(rig.paths().iter().any(|p| p == UNLOCK_FIELD), "{:?}", rig.paths());
        *rig.state.password = "wrong-pass".into();
        rig.click("/card/unlock");
        assert!(rig.state.error.is_some(), "a wrong password is refused");
        *rig.state.password = crate::passwords::TEST_PASSWORD.into();
        rig.click("/card/unlock");
        rig.build();
        let paths = rig.paths();
        assert!(paths.iter().any(|p| p.ends_with("/tiles/row-0/all")), "{paths:?}");
        assert!(paths.iter().any(|p| p.contains("/items/") && p.contains("item-")));
        assert!(rig.ui.violations().is_empty(), "{:?}", rig.ui.violations());
    }

    /// In the smallest window the three columns do not fit: the sidebar is not beside the list,
    /// the list and the details stay inside the panel, and the toggle opens the sidebar over
    /// the list (choosing a category closes it again).
    #[test]
    fn a_narrow_panel_has_two_columns_and_the_sidebar_over_the_list() {
        let mut rig = Rig::new(&[login("https://example.com", "me", "Test-Only-Pass-0001")]);
        rig.window = [640.0, 480.0];
        rig.state.verified = true;
        rig.build();
        rig.build();
        let panel = rig.ui.rect_of(Ui::<Msg>::key_for(PANEL)).expect("panel");
        let paths = rig.paths();
        assert!(!paths.iter().any(|p| p.contains("/sidebar/")), "no sidebar beside the list");
        for suffix in ["/list", "/detail"] {
            let path = paths.iter().find(|p| p.ends_with(suffix)).unwrap_or_else(|| panic!("no {suffix}"));
            let r = rig.ui.rect_of(Ui::<Msg>::key_for(path)).expect("laid out");
            assert!(
                r.x >= panel.x - 0.5 && r.x + r.w <= panel.x + panel.w + 0.5,
                "{suffix} {r:?} leaves the panel {panel:?}"
            );
        }
        rig.click("/list/header/toggle");
        assert!(rig.state.sidebar_over);
        rig.build();
        assert!(rig.paths().iter().any(|p| p.contains("/sidebar-over/")));
        rig.click("/tiles/row-0/all");
        assert!(!rig.state.sidebar_over, "choosing a category closes the sidebar");
    }

    #[test]
    fn select_edit_save_and_delete() {
        let mut rig = Rig::new(&[login("https://example.com", "me", "Test-Only-Pass-0001")]);
        rig.state.verified = true;
        let id = rig.passwords.vault().expect("vault").items()[0].id.clone();
        rig.click(&format!("item-{id}"));
        assert_eq!(rig.state.selected.as_deref(), Some(id.as_str()));
        rig.click("/toolbar/edit");
        assert!(rig.state.draft.is_some());
        if let Some(Draft { data: ItemData::Login(l), .. }) = &mut rig.state.draft {
            l.username = "you".into();
        }
        rig.click("/toolbar/save");
        assert!(rig.state.draft.is_none());
        match &rig.passwords.vault().expect("vault").items()[0].data {
            ItemData::Login(l) => assert_eq!(l.username, "you"),
            other => panic!("{other:?}"),
        }
        rig.click("/toolbar/edit");
        rig.click("/delete-row/delete");
        assert!(rig.state.confirm_delete);
        let mut outcomes = Vec::new();
        handle(&mut rig.state, Msg::Delete, &mut rig.passwords, &mut rig.config, &mut outcomes);
        assert!(rig.passwords.vault().expect("vault").items().is_empty());
    }

    #[test]
    fn categories_search_and_security() {
        let mut rig = Rig::new(&[
            login("https://a.example.com", "me", "123456"),
            login("https://b.example.org", "me", "Test-Only-Pass-0001"),
            ItemData::Card(axion_vault::Card {
                label: "Test Card".into(),
                number: "4111".into(),
                ..Default::default()
            }),
        ]);
        rig.state.verified = true;
        let images = HashMap::new();
        let model = Model::new(&rig.passwords, Policy::default(), &images);
        assert_eq!(model.count(Category::All), 3);
        assert_eq!(model.count(Category::Cards), 1);
        assert_eq!(model.count(Category::Security), 1, "the common password");
        rig.state.query = "b.example".into();
        assert_eq!(model.list(&rig.state).len(), 1);
        drop(model);
        rig.state.query.clear();
        rig.click("/tiles/row-0/cards");
        assert_eq!(rig.state.category, Category::Cards);
    }

    #[test]
    fn export_checks_the_account_password_before_the_folder_is_chosen() {
        let mut rig = Rig::new(&[login("https://example.com", "me", "Test-Only-Pass-0001")]);
        rig.state.verified = true;
        let mut outcomes = Vec::new();
        handle(&mut rig.state, Msg::Export, &mut rig.passwords, &mut rig.config, &mut outcomes);
        assert!(rig.state.file_open);
        *rig.state.file_password = "wrong-pass".into();
        handle(&mut rig.state, Msg::FileAnswer, &mut rig.passwords, &mut rig.config, &mut outcomes);
        assert!(rig.state.file_error.is_some() && rig.state.choose.is_none());
        *rig.state.file_password = crate::passwords::TEST_PASSWORD.into();
        handle(&mut rig.state, Msg::FileAnswer, &mut rig.passwords, &mut rig.config, &mut outcomes);
        assert_eq!(rig.state.choose, Some(Chooser::Export));
        assert!(rig.state.export_password.is_some() && outcomes.is_empty());
        // An Axion export is told apart from a CSV by its header.
        let dir = tempfile::tempdir().expect("temp dir");
        let (export, csv) = (dir.path().join("a.json"), dir.path().join("b.csv"));
        rig.passwords
            .vault()
            .expect("vault")
            .export_encrypted(&export, crate::passwords::TEST_PASSWORD)
            .expect("export");
        std::fs::write(&csv, "name,url,username,password\n").expect("csv");
        assert!(is_axion_export(&export) && !is_axion_export(&csv));
    }

    #[test]
    fn card_details_ask_again_and_copies_go_to_the_browser() {
        let mut rig = Rig::new(&[ItemData::Card(axion_vault::Card {
            label: "Test Card".into(),
            number: "4111111111111111".into(),
            ..Default::default()
        })]);
        rig.state.verified = true;
        let id = rig.passwords.vault().expect("vault").items()[0].id.clone();
        rig.state.select(Some(id));
        let mut outcomes = Vec::new();
        handle(&mut rig.state, Msg::Copy(2), &mut rig.passwords, &mut rig.config, &mut outcomes);
        assert!(outcomes.is_empty() && rig.state.reauth_open, "asks first");
        *rig.state.reauth_password = crate::passwords::TEST_PASSWORD.into();
        handle(&mut rig.state, Msg::Reauth, &mut rig.passwords, &mut rig.config, &mut outcomes);
        assert!(matches!(outcomes.as_slice(), [Outcome::Copy(text)] if text.as_str() == "4111111111111111"));
    }
}

//! The Settings schema: every pane, section and setting written down as data. The window
//! (`settings.rs`) draws panes from it, and its search reads it too.
//!
//! # Adding a setting (one line)
//!
//! Find the pane's file (`settings/general.rs`, `settings/tabs.rs`, …) and add a line to the
//! section it belongs in:
//!
//! ```ignore
//! section("downloads", tr_mark("Downloads"), vec![
//!     switch(tr_mark("Ask where to save each file"), bind!(downloads.ask_where_to_save)),
//!     //     ^ the row's text                         ^ the config key it edits
//! ]),
//! ```
//!
//! - `bind!(a.b.c)` is the key in `config.toml` (`[a.b] c = …`). The control reads it and
//!   writes it; Axion applies the change at once and saves `config.toml` a moment later
//!   (only values that differ from the defaults are written).
//! - Every text goes in `tr_mark("…")` (English). That is how the translation catalog finds
//!   it: `cargo run -p axion-i18n --example extract`, then fill in German in
//!   `crates/axion-i18n/locales/de.toml`.
//! - Optional extras, chained after the control: `.help(tr_mark("…"))` (words search finds it
//!   by; rows show one line, like iOS: what needs explaining goes in the section's `.note(..)`),
//!   `.words("…")` (more words search should find it by, any language),
//!   `.when(|config, _data| …)` (only shown while that is true).
//!
//! How it looks (iOS Settings): sections are rounded cards of tall rows with an optional grey
//! caption above and footnote below. Picture cards fill their row with no title (a section
//! without a caption takes their text as one), buttons are rows of accent text, pop-ups show
//! their value in grey with a chevron. Keep words few: no help lines, short notes.
//!
//! The controls:
//!
//! | Control | Writes | Example |
//! |---|---|---|
//! | `switch(text, bind)` | `bool` | `switch(tr_mark("Show clock"), bind!(home.show_clock))` |
//! | `slider(text, bind, min..=max, step)` | `f32` | `slider(tr_mark("Dim"), bind!(home.background_dim), 0.0..=1.0, 0.05)` |
//! | `popup(text, bind, options)` | any enum | `popup(tr_mark("Remove items"), bind!(downloads.remove_list_items), vec![(RemoveDownloads::Manually, tr_mark("Manually")), …])` |
//! | `pictures(text, bind, options)` | any enum | `pictures(tr_mark("Appearance"), bind!(appearance.theme), vec![(ThemeMode::Light, tr_mark("Light"), Picture::WindowLight), …])` |
//! | `dots(text, bind, options)` | any value | `dots(tr_mark("Colour"), bind, vec![(value, tr_mark("Blue"), Swatch::Hue(Hue::Blue)), …])` |
//! | `text(text, bind)` | `String` | `text(tr_mark("Homepage"), bind!(general.homepage)).placeholder(tr_mark("Start Page"))` |
//! | `button(key, text, title, action)` | - | `button("tour", tr_mark("Welcome tour"), tr_mark("Show Welcome Tour"), \|\| Outcome::ShowWelcomeTour)` |
//! | `custom(key, text, draw)` | anything | a row drawn by a function of your own (`draw(ui, ctx)`) |
//!
//! A value that is not one config field (two fields, a conversion) gets its own `Bind`:
//! `Bind { key: "tabs.restore_session", get: |c| …, set: |c, v| … }` (see `general.rs`).
//! Pictures without an illustration of their own use `Picture::Glyph(Icon::…)`.
//!
//! # Adding a pane
//!
//! 1. Add a `PaneId` variant (and to `PaneId::ALL`, `key`, the sidebar's groups in
//!    `settings.rs`).
//! 2. Make `settings/<name>.rs` with `pub fn pane() -> Pane { Pane::new(PaneId::X, title, icon,
//!    hue, vec![sections…]) }` (icon and hue are its sidebar tile), add `mod <name>;` in
//!    `settings.rs` and list it in [`build`].
//!
//! # Sub-pages
//!
//! A pane with many parts (Advanced) splits them into sub-pages, like iOS' "General › About":
//! list them with `.pages(vec![page("network", tr_mark("Network & VPN"))])` and put a section
//! on one with
//! `section(…).page("network")`. The pane shows its own sections (those without a page) and
//! then a row per sub-page; a click opens the sub-page (Back returns). Search finds the
//! settings of sub-pages as any other.
//!
//! # Keys only in `config.toml`
//!
//! Settings that have no row (power-user details, see docs/macos plan §6.3) are listed in
//! [`CONFIG_ONLY`] with a text and a help line. Search finds them (and every other key of
//! `config.toml` by its name) and offers "Open in Config File"; Advanced lists them.
//!
//! `cargo test -p axion-app settings` checks every pane: unique keys, keys that exist in
//! `config.toml`, options that read back.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::{Arc, OnceLock};

use axion_config::Config;
use axion_i18n::{tr, tr_mark};
use axion_kit::controls::picker::{Hue, Picture, PictureSize, Swatch};
use axion_kit::{Corner, Icon, Ink, PaintOp, TextRole, Ui, Weight, rgba};

use super::{Msg, Outcome, SettingsData};

// ---------------------------------------------------------------------------------------------
// Panes

/// The panes of the sidebar (docs/macos plan §6.2), the account row on top first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaneId {
    Account,
    General,
    Appearance,
    Tabs,
    StartPage,
    Privacy,
    Passwords,
    Websites,
    Media,
    Search,
    Keyboard,
    Advanced,
    About,
}

impl PaneId {
    pub const ALL: [PaneId; 13] = [
        PaneId::Account,
        PaneId::General,
        PaneId::Appearance,
        PaneId::Tabs,
        PaneId::StartPage,
        PaneId::Privacy,
        PaneId::Passwords,
        PaneId::Websites,
        PaneId::Media,
        PaneId::Search,
        PaneId::Keyboard,
        PaneId::Advanced,
        PaneId::About,
    ];

    /// Its name in keys, capture aids (`--open=settings:tabs`) and tests.
    pub fn key(self) -> &'static str {
        match self {
            PaneId::Account => "account",
            PaneId::General => "general",
            PaneId::Appearance => "appearance",
            PaneId::Tabs => "tabs",
            PaneId::StartPage => "start-page",
            PaneId::Privacy => "privacy",
            PaneId::Passwords => "passwords",
            PaneId::Websites => "websites",
            PaneId::Media => "media",
            PaneId::Search => "search",
            PaneId::Keyboard => "keyboard",
            PaneId::Advanced => "advanced",
            PaneId::About => "about",
        }
    }

    pub fn from_key(key: &str) -> Option<PaneId> {
        PaneId::ALL.into_iter().find(|p| p.key() == key)
    }

    /// Like [`PaneId::from_key`], but a key that names no pane (a removed one such as the old
    /// `toolbar`) opens General.
    pub fn from_key_or_general(key: &str) -> PaneId {
        PaneId::from_key(key).unwrap_or(PaneId::General)
    }
}

/// A pane: its sidebar entry (title, icon tile), the header's title and its sections.
pub struct Pane {
    pub id: PaneId,
    pub title: &'static str,
    pub icon: Icon,
    pub hue: Hue,
    pub sections: Vec<Section>,
    /// Its sub-pages (see the module docs), listed under its own sections.
    pub pages: Vec<Page>,
}

impl Pane {
    /// A pane (see the module docs). All texts are `tr_mark`ed English.
    pub fn new(id: PaneId, title: &'static str, icon: Icon, hue: Hue, sections: Vec<Section>) -> Pane {
        Pane { id, title, icon, hue, sections, pages: Vec::new() }
    }

    /// Its sub-pages, in the order the pane lists them.
    pub fn pages(mut self, pages: Vec<Page>) -> Self {
        self.pages = pages;
        self
    }

    /// The sub-page `key`.
    pub fn page(&self, key: &str) -> Option<&Page> {
        self.pages.iter().find(|p| p.key == key)
    }

    /// The sub-page a setting is on (`None`: the pane itself).
    pub fn page_of(&self, setting: &Setting) -> Option<&Page> {
        let section = self.sections.iter().find(|s| s.settings.iter().any(|s| std::ptr::eq(s, setting)))?;
        self.page(section.page?)
    }
}

/// A sub-page of a pane: its row in the pane (title and chevron) and the header's title.
pub struct Page {
    pub key: &'static str,
    pub title: &'static str,
}

/// A sub-page (see the module docs).
pub fn page(key: &'static str, title: &'static str) -> Page {
    Page { key, title }
}

/// One grouped box of rows, with an optional header above and note below it.
pub struct Section {
    pub key: &'static str,
    pub title: Option<&'static str>,
    pub note: Option<&'static str>,
    pub settings: Vec<Setting>,
    /// The sub-page it is on (`None`: the pane itself).
    pub page: Option<&'static str>,
    /// Controls drawn in the caption's place (a search field over a list).
    pub header: Option<Draw>,
}

/// A section; `title` "" for none.
pub fn section(key: &'static str, title: &'static str, settings: Vec<Setting>) -> Section {
    Section {
        key,
        title: (!title.is_empty()).then_some(title),
        note: None,
        settings,
        page: None,
        header: None,
    }
}

impl Section {
    /// A grey note under the box.
    pub fn note(mut self, note: &'static str) -> Self {
        self.note = Some(note);
        self
    }

    /// Puts it on the pane's sub-page `key`.
    pub fn page(mut self, key: &'static str) -> Self {
        self.page = Some(key);
        self
    }

    /// Draws `draw` in the caption's place, after the caption (the search field of a list).
    pub fn header_controls(mut self, draw: Draw) -> Self {
        self.header = Some(draw);
        self
    }
}

// ---------------------------------------------------------------------------------------------
// Settings

/// Reads and writes one value of the config; `key` names it (`tabs.restore_session`).
pub struct Bind<T> {
    pub key: &'static str,
    pub get: fn(&Config) -> T,
    pub set: fn(&mut Config, T),
}

impl<T> Clone for Bind<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Bind<T> {}

/// A copy of a config value (what `bind!` reads with).
pub fn cloned<T: Clone>(value: &T) -> T {
    value.clone()
}

/// `bind!(tabs.restore_session)`: a [`Bind`] for that field of the config.
macro_rules! bind {
    ($first:ident $(. $rest:ident)*) => {
        $crate::settings::schema::Bind {
            key: concat!(stringify!($first) $(, ".", stringify!($rest))*),
            get: |c| $crate::settings::schema::cloned(&c.$first$(.$rest)*),
            set: |c, v| c.$first$(.$rest)* = v,
        }
    };
}
pub(crate) use bind;

/// One option of a choice.
#[derive(Clone, Copy, Debug)]
pub struct Opt {
    pub label: &'static str,
    pub picture: Option<Picture>,
    pub swatch: Option<Swatch>,
}

type Getter = Box<dyn Fn(&Config) -> Option<usize> + Send + Sync>;
type Setter = Box<dyn Fn(&mut Config, usize) + Send + Sync>;

/// A choice among options, whatever their type (it is read and written by index).
pub struct Choice {
    get: Getter,
    set: Setter,
    pub options: Vec<Opt>,
    /// The labels are names of their own (languages): not translated.
    pub verbatim: bool,
}

impl Choice {
    fn new<T: PartialEq + Clone + Send + Sync + 'static>(bind: Bind<T>, options: Vec<(T, Opt)>) -> Self {
        let values: Arc<Vec<T>> = Arc::new(options.iter().map(|(v, _)| v.clone()).collect());
        let read = Arc::clone(&values);
        Self {
            get: Box::new(move |c| {
                let now = (bind.get)(c);
                read.iter().position(|v| *v == now)
            }),
            set: Box::new(move |c, i| {
                if let Some(v) = values.get(i) {
                    (bind.set)(c, v.clone());
                }
            }),
            options: options.into_iter().map(|(_, o)| o).collect(),
            verbatim: false,
        }
    }

    /// The index of the config's value (`None`: none of the options).
    pub fn get(&self, config: &Config) -> Option<usize> {
        (self.get)(config)
    }

    pub fn set(&self, config: &mut Config, index: usize) {
        (self.set)(config, index);
    }

    fn label(&self, i: usize) -> &'static str {
        let label = self.options.get(i).map_or("", |o| o.label);
        if self.verbatim { label } else { tr(label) }
    }
}

/// What a custom row is drawn with.
pub struct Ctx<'a> {
    pub config: &'a mut Config,
    pub data: &'a SettingsData,
    /// Text typed into fields that are not config values yet (a page to add), by name.
    pub drafts: &'a mut HashMap<&'static str, String>,
    /// The field (draft name) Return was pressed in since the last build.
    pub submitted: Option<&'static str>,
}

/// Draws a custom row's controls (or, for a custom setting without a text, whole rows).
pub type Draw = fn(&mut Ui<Msg>, &mut Ctx<'_>);

/// How a setting is edited.
#[allow(dead_code)] // Schema API that the panes of E6b–d use.
pub enum Control {
    Switch(Bind<bool>),
    Slider {
        bind: Bind<f32>,
        range: RangeInclusive<f32>,
        step: f32,
        ticks: u32,
        /// The value as the label beside the slider shows it.
        value: fn(f32) -> String,
    },
    Popup(Choice),
    Pictures(Choice, PictureSize),
    Dots(Choice),
    Text {
        bind: Bind<String>,
        placeholder: &'static str,
    },
    Button {
        title: &'static str,
        action: fn() -> Outcome,
    },
    Custom(Draw),
}

/// Whether a setting shows (the config and what the browser told Settings).
pub type When = fn(&Config, &SettingsData) -> bool;

/// Whether a setting shows, by everything a row is drawn with (a search typed into a draft).
pub type Visible = fn(&Ctx<'_>) -> bool;

/// One row (see the module docs).
pub struct Setting {
    /// Its config key (or, for buttons and custom rows, a name unique in its pane).
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    /// More words search finds it by (any language, not translated).
    pub words: &'static str,
    pub control: Control,
    pub when: Option<When>,
    pub visible: Option<Visible>,
    /// Custom rows: `draw` draws whole rows; the label only names it for search.
    pub rows: bool,
}

fn setting(key: &'static str, label: &'static str, control: Control) -> Setting {
    Setting { key, label, help: "", words: "", control, when: None, visible: None, rows: false }
}

/// A switch.
pub fn switch(label: &'static str, bind: Bind<bool>) -> Setting {
    setting(bind.key, label, Control::Switch(bind))
}

/// A slider from `range`'s start to its end in steps of `step`.
#[allow(dead_code)] // Schema API that the panes of E6b–d use.
pub fn slider(label: &'static str, bind: Bind<f32>, range: RangeInclusive<f32>, step: f32) -> Setting {
    setting(bind.key, label, Control::Slider { bind, range, step, ticks: 0, value: plain_number })
}

/// A pop-up menu of `options` (value, text).
pub fn popup<T: PartialEq + Clone + Send + Sync + 'static>(
    label: &'static str,
    bind: Bind<T>,
    options: Vec<(T, &'static str)>,
) -> Setting {
    let options = options.into_iter().map(|(v, label)| (v, Opt { label, picture: None, swatch: None }));
    setting(bind.key, label, Control::Popup(Choice::new(bind, options.collect())))
}

/// Picture cards (value, text under the card, picture).
pub fn pictures<T: PartialEq + Clone + Send + Sync + 'static>(
    label: &'static str,
    bind: Bind<T>,
    options: Vec<(T, &'static str, Picture)>,
) -> Setting {
    let options = options.into_iter().map(|(v, label, p)| (v, Opt { label, picture: Some(p), swatch: None }));
    setting(bind.key, label, Control::Pictures(Choice::new(bind, options.collect()), PictureSize::Regular))
}

/// Colour dots (value, name, colour).
#[allow(dead_code)] // Schema API that the panes of E6b–d use.
pub fn dots<T: PartialEq + Clone + Send + Sync + 'static>(
    label: &'static str,
    bind: Bind<T>,
    options: Vec<(T, &'static str, Swatch)>,
) -> Setting {
    let options = options.into_iter().map(|(v, label, s)| (v, Opt { label, picture: None, swatch: Some(s) }));
    setting(bind.key, label, Control::Dots(Choice::new(bind, options.collect())))
}

/// A text field.
pub fn text(label: &'static str, bind: Bind<String>) -> Setting {
    setting(bind.key, label, Control::Text { bind, placeholder: "" })
}

/// A push button `title` in a row labelled `label`; `action` says what the browser does.
pub fn button(
    key: &'static str,
    label: &'static str,
    title: &'static str,
    action: fn() -> Outcome,
) -> Setting {
    setting(key, label, Control::Button { title, action })
}

/// A row drawn by `draw` (in the row's control area; with `label` "" it draws whole rows).
pub fn custom(key: &'static str, label: &'static str, draw: Draw) -> Setting {
    setting(key, label, Control::Custom(draw))
}

#[allow(dead_code)] // Schema API that the panes of E6b–d use.
fn plain_number(v: f32) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    format!("{rounded}")
}

#[allow(dead_code)] // Schema API that the panes of E6b–d use.
impl Setting {
    /// A grey line under the text.
    pub fn help(mut self, help: &'static str) -> Self {
        self.help = help;
        self
    }

    /// More words search should find it by.
    pub fn words(mut self, words: &'static str) -> Self {
        self.words = words;
        self
    }

    /// Custom: `draw` draws whole rows of its own (a nav row, an action row); the label stays
    /// for search.
    pub fn rows(mut self) -> Self {
        self.rows = true;
        self
    }

    /// Only shown while `when` says so.
    pub fn when(mut self, when: When) -> Self {
        self.when = Some(when);
        self
    }

    /// Only shown while `visible` says so (it sees the drafts too).
    pub fn visible(mut self, visible: Visible) -> Self {
        self.visible = Some(visible);
        self
    }

    /// Text fields: the grey text while it is empty.
    pub fn placeholder(mut self, text: &'static str) -> Self {
        if let Control::Text { placeholder, .. } = &mut self.control {
            *placeholder = text;
        }
        self
    }

    /// Sliders: how the value beside it reads; and `ticks` marks under it.
    pub fn value(mut self, format: fn(f32) -> String) -> Self {
        if let Control::Slider { value, .. } = &mut self.control {
            *value = format;
        }
        self
    }

    pub fn ticks(mut self, count: u32) -> Self {
        if let Control::Slider { ticks, .. } = &mut self.control {
            *ticks = count;
        }
        self
    }

    /// Pictures: the large cards (tab layout size).
    pub fn large(mut self) -> Self {
        if let Control::Pictures(_, size) = &mut self.control {
            *size = PictureSize::Large;
        }
        self
    }

    /// Choices: the option texts are names of their own (not translated).
    pub fn verbatim(mut self) -> Self {
        if let Control::Popup(c) | Control::Pictures(c, _) | Control::Dots(c) = &mut self.control {
            c.verbatim = true;
        }
        self
    }

    /// Whether the config holds this setting's default (rows without a value always do).
    pub fn is_default(&self, config: &Config) -> bool {
        let default = Config::default();
        match &self.control {
            Control::Switch(b) => (b.get)(config) == (b.get)(&default),
            Control::Slider { bind, .. } => (bind.get)(config) == (bind.get)(&default),
            Control::Text { bind, .. } => (bind.get)(config) == (bind.get)(&default),
            Control::Popup(c) | Control::Pictures(c, _) | Control::Dots(c) => {
                c.get(config) == c.get(&default)
            }
            Control::Button { .. } | Control::Custom(_) => true,
        }
    }

    /// Puts the default back.
    pub fn reset(&self, config: &mut Config) {
        let default = Config::default();
        match &self.control {
            Control::Switch(b) => (b.set)(config, (b.get)(&default)),
            Control::Slider { bind, .. } => (bind.set)(config, (bind.get)(&default)),
            Control::Text { bind, .. } => (bind.set)(config, (bind.get)(&default)),
            Control::Popup(c) | Control::Pictures(c, _) | Control::Dots(c) => {
                if let Some(i) = c.get(&default) {
                    c.set(config, i);
                }
            }
            Control::Button { .. } | Control::Custom(_) => {}
        }
    }

    fn shown(&self, ctx: &Ctx<'_>) -> bool {
        self.when.is_none_or(|when| when(ctx.config, ctx.data)) && self.visible.is_none_or(|v| v(ctx))
    }
}

// ---------------------------------------------------------------------------------------------
// Keys only in config.toml

/// A key that has no row, with what it does (docs/macos plan §6.3).
#[derive(Debug)]
pub struct ConfigKey {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
}

const fn key(key: &'static str, label: &'static str, help: &'static str) -> ConfigKey {
    ConfigKey { key, label, help }
}

/// Settings kept out of the panes on purpose: edited in `config.toml` only.
pub const CONFIG_ONLY: &[ConfigKey] = &[
    key(
        "layout.page_corner_radius",
        tr_mark("Page corner radius"),
        tr_mark("Rounding of the page's corners, in points."),
    ),
    key("appearance.icon_weight_light", tr_mark("Icon weight in light mode"), ""),
    key("appearance.icon_weight_dark", tr_mark("Icon weight in dark mode"), ""),
    key(
        "appearance.tint_mode",
        tr_mark("Page colour mode"),
        tr_mark("How the page's colour tints the window."),
    ),
    key("tabs.keep_width_while_closing", tr_mark("Keep tab widths while closing"), ""),
    key("tabs.middle_click_closes_tab", tr_mark("Middle click closes tabs"), ""),
    key("tabs.new_tab_joins_group", tr_mark("New tabs join the group"), ""),
    key("tabs.group_chips_in_bar", tr_mark("Group names in the tab bar"), ""),
    key("layout.hide_single_tab_bar", tr_mark("Hide the tab bar with a single tab"), ""),
    key("tabs.show_audio_indicator", tr_mark("Speaker on audible tabs"), ""),
    key("tabs.remember_site_mute", tr_mark("Remember muted sites"), ""),
    key("home.live_wallpapers", tr_mark("Live wallpapers"), ""),
    key("home.neutral_ground", tr_mark("Chrome colour as background"), ""),
    key("media.fullscreen_title", tr_mark("Title in fullscreen"), ""),
    key("media.detect_previews", tr_mark("Ignore video previews"), ""),
    key("media.hide_controls_after_seconds", tr_mark("Hide the player's controls after"), ""),
    key("playlist.load_timeout_seconds", tr_mark("Give up on a video that does not load after"), ""),
    key("media.download_failure_group_seconds", tr_mark("Group download failure notifications within"), ""),
    key("hardware.gpu_rasterization", tr_mark("GPU rasterization"), ""),
    key(
        "hardware.page_frames",
        tr_mark("Page frames"),
        tr_mark("How pages reach the window: auto, gpu or software. gpu can crash AMD graphics drivers."),
    ),
    key(
        "updates.repository",
        tr_mark("Update repository"),
        tr_mark("Where Axion looks for new versions, as owner/name. Empty: the default."),
    ),
    key("translation.translate_changes", tr_mark("Translate text that appears later"), ""),
    key("reader.button", tr_mark("Reader in the page menu"), ""),
    key("reader.remember_per_site", tr_mark("Remember the Reader look per site"), ""),
    key("playlist.quick_action", tr_mark("Playlist button in the address field"), ""),
    key("playlist.delete_files_on_remove", tr_mark("Delete files of removed playlist items"), ""),
    key("passwords.clear_clipboard_seconds", tr_mark("Clear the clipboard after copying a password"), ""),
    key(
        "general.desktop_integration",
        tr_mark("Add Axion to the application menu"),
        tr_mark("Gives Axion its icon in the taskbar and the application menu."),
    ),
    key("general.single_instance", tr_mark("Open links in the running window"), ""),
    key("shields.hide_ad_elements", tr_mark("Hide ad placeholders"), ""),
    key(
        "shields.block_redirects",
        tr_mark("Block redirects to blocked sites"),
        tr_mark("Redirects a page makes without a click."),
    ),
    key(
        "shields.sign_in_hosts",
        tr_mark("Sign-in services that keep their cookies"),
        tr_mark("Third-party cookies stay allowed for them."),
    ),
    key("shields.update_interval_hours", tr_mark("Refresh filter lists every (hours)"), ""),
    key("privacy.prompt_unlock_on_open", tr_mark("Ask for the password when private tabs open"), ""),
    key("extensions.auto_update", tr_mark("Update extensions in the background"), ""),
];

/// Every key of `config.toml` (`section.name`, nested tables too), from the defaults.
pub fn toml_keys() -> &'static [String] {
    static KEYS: OnceLock<Vec<String>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let mut keys = Vec::new();
        if let Ok(table) = toml::Table::try_from(Config::default()) {
            leaf_keys(&table, "", &mut keys);
        }
        keys
    })
}

fn leaf_keys(table: &toml::Table, prefix: &str, out: &mut Vec<String>) {
    for (name, value) in table {
        let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}.{name}") };
        match value {
            toml::Value::Table(t) => leaf_keys(t, &path, out),
            _ => out.push(path),
        }
    }
}

/// The value at `key` in `config` as `config.toml` writes it (empty when there is none).
pub fn value_text(table: &toml::Table, key: &str) -> String {
    let mut parts = key.split('.');
    let Some(first) = parts.next() else { return String::new() };
    let mut value = table.get(first);
    for part in parts {
        value = value.and_then(|v| v.as_table()).and_then(|t| t.get(part));
    }
    match value {
        Some(toml::Value::String(s)) => format!("\"{s}\""),
        Some(v) => v.to_string(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// The registry

/// Every pane, in sidebar order (built once).
pub fn all() -> &'static [Pane] {
    static PANES: OnceLock<Vec<Pane>> = OnceLock::new();
    PANES.get_or_init(build)
}

/// The pane `id`.
pub fn get(id: PaneId) -> &'static Pane {
    let panes = all();
    // Invariant: `build` makes one pane per id, in `PaneId::ALL` order (a test checks it).
    &panes[PaneId::ALL.iter().position(|&p| p == id).unwrap_or(0)]
}

/// Builds every pane: one line per pane file.
fn build() -> Vec<Pane> {
    vec![
        super::accounts::pane(),
        super::general::pane(),
        super::appearance::pane(),
        super::tabs::pane(),
        super::start_page::pane(),
        super::privacy::pane(),
        super::passwords::pane(),
        super::site_settings::pane(),
        super::media::pane(),
        super::search::pane(),
        super::keyboard::pane(),
        super::advanced::pane(),
        super::about::pane(),
    ]
}

/// The setting with this key (for "Reset to Default").
pub fn find(key: &str) -> Option<&'static Setting> {
    all().iter().flat_map(|p| &p.sections).flat_map(|s| &s.settings).find(|s| s.key == key)
}

// ---------------------------------------------------------------------------------------------
// Search

/// What a search found.
#[derive(Default)]
pub struct Results {
    /// Settings with a row, grouped by pane (in sidebar order).
    pub settings: Vec<(&'static Pane, Vec<&'static Setting>)>,
    /// Keys only in `config.toml`: labelled ones first, then raw key names.
    pub config_keys: Vec<(&'static str, Option<&'static ConfigKey>)>,
}

impl Results {
    pub fn is_empty(&self) -> bool {
        self.settings.is_empty() && self.config_keys.is_empty()
    }
}

fn normalize(text: &str) -> String {
    text.to_lowercase()
}

/// Whether every word of the query is found in one of `texts`.
fn matches(words: &[String], texts: &[&str]) -> bool {
    !words.is_empty() && words.iter().all(|w| texts.iter().any(|t| normalize(t).contains(w.as_str())))
}

/// Searches labels, help lines, extra words and keys (in English and the interface language),
/// and every key of `config.toml`.
pub fn search(query: &str, max: usize) -> Results {
    let words: Vec<String> = normalize(query).split_whitespace().map(str::to_owned).collect();
    let mut results = Results::default();
    if words.is_empty() {
        return results;
    }
    let mut count = 0;
    for pane in all() {
        let mut found = Vec::new();
        for s in pane.sections.iter().flat_map(|s| &s.settings) {
            let texts =
                [s.label, tr(s.label), s.help, tr(s.help), s.words, s.key, pane.title, tr(pane.title)];
            if count < max && matches(&words, &texts) {
                found.push(s);
                count += 1;
            }
        }
        if !found.is_empty() {
            results.settings.push((pane, found));
        }
    }
    for k in CONFIG_ONLY {
        if count < max && matches(&words, &[k.label, tr(k.label), k.help, tr(k.help), k.key]) {
            results.config_keys.push((k.key, Some(k)));
            count += 1;
        }
    }
    // Raw key names: only for words that look like a key (no point listing hundreds of them
    // for "a").
    if words.iter().all(|w| w.len() >= 3) {
        let shown = |key: &str| {
            results.config_keys.iter().any(|(k, _)| *k == key)
                || all().iter().flat_map(|p| &p.sections).flat_map(|s| &s.settings).any(|s| s.key == key)
        };
        let raw: Vec<&'static str> = toml_keys()
            .iter()
            .map(String::as_str)
            .filter(|key| matches(&words, &[key]) && !shown(key))
            .take(max.saturating_sub(count))
            .collect();
        results.config_keys.extend(raw.into_iter().map(|k| (k, None)));
    }
    results
}

// ---------------------------------------------------------------------------------------------
// Drawing

/// A coloured squircle with a white glyph (the sidebar's and the headers' icons).
pub fn icon_tile(ui: &mut Ui<Msg>, key: &'static str, icon: Icon, hue: Hue, side: f32, radius: f32) {
    let colors = ui.theme().theme.colors;
    let share = ui.theme().theme.controls.sidebar.icon_glyph_share;
    let tile = ui.element(key).width(side).height(side).shrink(0.0).corner(Corner::Radius(radius)).node();
    ui.paint(tile, PaintOp::Fill { color: Ink::Rgba(rgba(hue.color(&colors))), inset: 0.0 });
    let white = Ink::Rgba(rgba(colors.on_accent));
    ui.paint(tile, PaintOp::Icon { icon, weight: Weight::Fill, size: side * share, color: white });
}

/// A whole pane: its sections, then its sub-pages; or, with `page`, that sub-page. The title is
/// the panel's header (`settings.rs`), so the pane starts with its first box.
pub fn draw_pane(ui: &mut Ui<Msg>, pane: &Pane, page: Option<&str>, ctx: &mut Ctx<'_>) {
    let page = page.and_then(|key| pane.page(key));
    let key = page.map(|p| p.key);
    ui.inset_form("form", |ui| {
        for section in pane.sections.iter().filter(|s| s.page == key) {
            draw_section(ui, section, ctx, &section.settings.iter().collect::<Vec<_>>());
        }
        if page.is_none() && !pane.pages.is_empty() {
            ui.form_section("pages", |ui| {
                for p in &pane.pages {
                    page_row(ui, pane.id, p);
                }
            });
        }
        if pane.sections.is_empty() && pane.pages.is_empty() {
            draw_stub(ui);
        }
    });
}

/// The text of what sits at a row's right end (values, pop-ups, links): a little under the
/// row title's size, so the title leads.
pub const VALUE_ROLE: TextRole = TextRole::FormValue;

/// A grey value at the end of a row.
pub fn value_label(ui: &mut Ui<Msg>, text: &str) {
    ui.label(text).text_role(VALUE_ROLE).secondary().shrink(1.0);
}

/// An action at the end of a row ("Remove", "Add") as accent text; true when clicked.
pub fn row_link(ui: &mut Ui<Msg>, key: &'static str, text: &str) -> bool {
    ui.link(key, text).text_role(VALUE_ROLE).clicked()
}

/// A row that opens a sub-page: its title and a chevron.
fn page_row(ui: &mut Ui<Msg>, pane: PaneId, page: &Page) {
    ui.form_nav_row(page.key, tr(page.title), None).on_click(Msg::Page(pane, page.key));
}

/// A pane that is still being rebuilt (E6b–d fill it in).
fn draw_stub(ui: &mut Ui<Msg>) {
    ui.form_section("stub", |ui| {
        ui.form_row(
            "config",
            tr("These settings are being rebuilt. Until then, they are in config.toml."),
            |ui| {
                ui.button("open")
                    .label(tr("Open in Config File"))
                    .on_click(Msg::Run(Outcome::OpenConfigFile));
            },
        );
    });
}

/// A section with the given settings of it (those whose `when` says no stay away).
pub fn draw_section(ui: &mut Ui<Msg>, section: &Section, ctx: &mut Ctx<'_>, settings: &[&Setting]) {
    let shown: Vec<&Setting> = settings.iter().copied().filter(|s| s.shown(ctx)).collect();
    if shown.is_empty() {
        return;
    }
    let mut b = ui.form_section(section.key, |ui| {
        for s in shown {
            draw_setting(ui, s, ctx);
        }
    });
    // Picture cards have no row title (iOS): their text is the caption of a section without one.
    let caption = section.title.or_else(|| {
        let first = settings.iter().find(|s| s.shown(&*ctx))?;
        matches!(first.control, Control::Pictures(..)).then_some(first.label)
    });
    if let Some(title) = caption.filter(|t| !t.is_empty()) {
        b = b.header(tr(title));
    }
    if let Some(draw) = section.header {
        b = b.header_with(|ui| draw(ui, ctx));
    }
    if let Some(note) = section.note {
        b = b.note(tr(note));
    }
    drop(b);
}

/// One setting's row, its control bound to the config.
pub fn draw_setting(ui: &mut Ui<Msg>, s: &Setting, ctx: &mut Ctx<'_>) {
    let label = if s.label.is_empty() { "" } else { tr(s.label) };
    // Rows have one line (iOS); a help text only feeds search.
    let value_role = VALUE_ROLE;
    let field_width = ui.theme().theme.controls.settings.field_width;
    let row = match &s.control {
        Control::Switch(bind) => {
            let mut on = (bind.get)(ctx.config);
            let before = on;
            let mut row = ui.form_switch(s.key, label, &mut on);
            if on != before {
                (bind.set)(ctx.config, on);
                row.ui().mark_changed();
            }
            row
        }
        Control::Slider { bind, range, step, ticks, value } => {
            let mut v = (bind.get)(ctx.config);
            let before = v;
            let mut row = ui.form_row(s.key, label, |ui| {
                ui.label(&value(v)).text_role(value_role).secondary();
                let mut slider = ui.slider("slider", &mut v, range.clone()).step(*step).width(field_width);
                if *ticks > 0 {
                    slider = slider.ticks(*ticks);
                }
                drop(slider);
            });
            if v != before {
                (bind.set)(ctx.config, v);
                row.ui().mark_changed();
            }
            row
        }
        Control::Popup(choice) => {
            let labels: Vec<&str> = (0..choice.options.len()).map(|i| choice.label(i)).collect();
            // A value that is none of the options shows the first one until one is picked.
            let shown = choice.get(ctx.config).unwrap_or(0);
            let mut i = shown;
            let mut row = ui.form_row(s.key, label, |ui| {
                ui.popup("popup", &mut i, &labels).plain(value_role);
            });
            if i != shown {
                choice.set(ctx.config, i);
                row.ui().mark_changed();
            }
            row
        }
        Control::Pictures(choice, size) => {
            let before = choice.get(ctx.config);
            let mut i = before.unwrap_or(usize::MAX);
            // No title: the cards fill the row (the section's caption names them).
            let mut row = ui.form_row(s.key, "", |ui| {
                let mut picker = ui.picture_picker("pictures", &mut i).picture_size(*size).radio();
                for (n, o) in choice.options.iter().enumerate() {
                    let picture = o.picture.unwrap_or(Picture::Glyph(Icon::Settings));
                    picker = picker.option(n, choice.label(n), picture);
                }
                drop(picker);
            });
            if Some(i) != before && i != usize::MAX {
                choice.set(ctx.config, i);
                row.ui().mark_changed();
            }
            row.centered()
        }
        Control::Dots(choice) => {
            let before = choice.get(ctx.config);
            let mut i = before.unwrap_or(usize::MAX);
            // The chosen dot's name is the row's grey value text, left of the dots: the row keeps
            // its height and the dots stay right-aligned.
            let name = before.map(|b| choice.label(b)).unwrap_or_default();
            let mut row = ui.form_row(s.key, label, |ui| {
                if !name.is_empty() {
                    ui.label(name).text_role(VALUE_ROLE).secondary().shrink(1.0);
                }
                let mut dots = ui.accent_dots("dots", &mut i).captions(false);
                for (n, o) in choice.options.iter().enumerate() {
                    let swatch = o.swatch.unwrap_or(Swatch::Hue(Hue::Graphite));
                    dots = dots.dot(n, swatch, choice.label(n));
                }
                drop(dots);
            });
            if Some(i) != before && i != usize::MAX {
                choice.set(ctx.config, i);
                row.ui().mark_changed();
            }
            row.shrinking_controls()
        }
        Control::Text { bind, placeholder } => {
            let mut text = (bind.get)(ctx.config);
            let before = text.clone();
            let mut row = ui.form_row(s.key, label, |ui| {
                // A narrow pane (a small window, big text) narrows the field instead of
                // pushing it out of the card.
                let mut field = ui
                    .text_field("field", &mut text)
                    .width(field_width)
                    .shrink(1.0)
                    .min_width(60.0)
                    .inline(VALUE_ROLE);
                if !placeholder.is_empty() {
                    field = field.placeholder(tr(placeholder));
                }
                drop(field);
            });
            if text != before {
                (bind.set)(ctx.config, text);
                row.ui().mark_changed();
            }
            row.shrinking_controls()
        }
        // An action is a row of accent text (iOS), named by its button title.
        Control::Button { title, action } => {
            ui.form_action_row(s.key, tr(title)).on_click(Msg::Run(action()))
        }
        Control::Custom(draw) => {
            if label.is_empty() || s.rows {
                // Whole rows of its own, right in the box (so separators run between them); their
                // keys must not clash with the section's other rows.
                draw(ui, ctx);
                return;
            }
            ui.form_row(s.key, label, |ui| draw(ui, ctx))
        }
    };
    drop(row);
}

/// Search results: the settings found (live rows) per pane, then the config-only keys.
pub fn draw_results(ui: &mut Ui<Msg>, query: &str, ctx: &mut Ctx<'_>) {
    let max = ui.theme().theme.controls.settings.max_results as usize;
    let results = search(query, max);
    ui.inset_form("results", |ui| {
        if results.is_empty() {
            ui.form_section("none", |ui| {
                ui.form_row("none", tr("No Results"), |_| {});
            });
            return;
        }
        for (pane, settings) in &results.settings {
            // Each pane's (or sub-page's) hits in one box under its name, which opens it.
            let mut groups: Vec<(Option<&Page>, Vec<&Setting>)> = Vec::new();
            for &s in settings {
                let page = pane.page_of(s);
                match groups.iter_mut().find(|(p, _)| p.map(|p| p.key) == page.map(|p| p.key)) {
                    Some((_, list)) => list.push(s),
                    None => groups.push((page, vec![s])),
                }
            }
            for (page, settings) in groups {
                let key = match page {
                    Some(p) => format!("{}-{}", pane.id.key(), p.key),
                    None => pane.id.key().to_owned(),
                };
                let (title, open) = match page {
                    Some(p) => (format!("{} › {}", tr(pane.title), tr(p.title)), Msg::Page(pane.id, p.key)),
                    None => (tr(pane.title).to_owned(), Msg::Select(pane.id)),
                };
                let mut b = ui.form_section(key, |ui| {
                    for s in settings {
                        draw_setting(ui, s, ctx);
                    }
                    let show = axion_i18n::tr_fmt!("Show in {pane}", pane = title.as_str());
                    ui.form_action_row("open", &show).on_click(open);
                });
                b = b.header(&title);
                drop(b);
            }
        }
        if !results.config_keys.is_empty() {
            ui.form_section("config-file", |ui| draw_config_keys(ui, &results.config_keys, ctx))
                .header(tr(CONFIG_FILE))
                .note(tr(CONFIG_FILE_NOTE));
        }
    });
}

/// The header and note of the config-only keys.
pub const CONFIG_FILE: &str = tr_mark("Config File");
pub const CONFIG_FILE_NOTE: &str = tr_mark("Only in config.toml. Axion applies a saved change at once.");

/// Rows of config-only keys with their values and "Open in Config File".
pub fn draw_config_keys(
    ui: &mut Ui<Msg>,
    keys: &[(&'static str, Option<&'static ConfigKey>)],
    ctx: &mut Ctx<'_>,
) {
    let table = toml::Table::try_from(&*ctx.config).unwrap_or_default();
    let value_width = ui.theme().theme.controls.settings.value_width;
    for (key, entry) in keys {
        let title = entry.map_or(*key, |e| tr(e.label));
        let mut row = ui.form_row(*key, title, |ui| {
            ui.label(&value_text(&table, key)).secondary().max_width(value_width);
        });
        match entry {
            Some(e) if !e.help.is_empty() => row = row.subtitle(&format!("{} · {key}", tr(e.help))),
            Some(_) => row = row.subtitle(key),
            None => {}
        }
        drop(row);
    }
    ui.form_row("open", "", |ui| {
        ui.spacer();
        ui.button("open").label(tr("Open in Config File")).on_click(Msg::Run(Outcome::OpenConfigFile));
    });
}

/// Advanced › Config File: every key without a row, with its value (a custom setting's rows).
pub fn config_file_rows(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let keys: Vec<(&'static str, Option<&'static ConfigKey>)> =
        CONFIG_ONLY.iter().map(|k| (k.key, Some(k))).collect();
    draw_config_keys(ui, &keys, ctx);
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn one_pane_per_id_in_order() {
        let ids: Vec<PaneId> = all().iter().map(|p| p.id).collect();
        assert_eq!(ids, PaneId::ALL.to_vec());
        for id in PaneId::ALL {
            assert_eq!(PaneId::from_key(id.key()), Some(id));
            assert_eq!(get(id).id, id);
        }
    }

    #[test]
    fn a_removed_pane_key_falls_back_to_general() {
        assert_eq!(PaneId::from_key("toolbar"), None);
        assert_eq!(PaneId::from_key_or_general("toolbar"), PaneId::General);
        assert_eq!(PaneId::from_key_or_general("tabs"), PaneId::Tabs);
    }

    #[test]
    fn keys_are_unique_in_each_pane_and_exist_in_the_config() {
        let toml: HashSet<&str> = toml_keys().iter().map(String::as_str).collect();
        for pane in all() {
            let mut seen = HashSet::new();
            for section in &pane.sections {
                assert!(seen.insert(section.key), "{:?}: section {} twice", pane.id, section.key);
                for s in &section.settings {
                    assert!(seen.insert(s.key), "{:?}: key {} twice", pane.id, s.key);
                    let bound = !matches!(s.control, Control::Button { .. } | Control::Custom(_));
                    if bound {
                        assert!(toml.contains(s.key), "{:?}: {} is no config key", pane.id, s.key);
                    }
                }
            }
        }
        for k in CONFIG_ONLY {
            assert!(toml.contains(k.key), "config-only {} is no config key", k.key);
        }
    }

    #[test]
    fn choices_read_back_what_they_write() {
        for s in all().iter().flat_map(|p| &p.sections).flat_map(|s| &s.settings) {
            if let Control::Popup(c) | Control::Pictures(c, _) | Control::Dots(c) = &s.control {
                assert!(c.get(&Config::default()).is_some(), "{}: the default is none of the options", s.key);
                for i in 0..c.options.len() {
                    let mut config = Config::default();
                    c.set(&mut config, i);
                    assert_eq!(c.get(&config), Some(i), "{} option {i}", s.key);
                }
            }
            if let Control::Switch(b) = &s.control {
                let mut config = Config::default();
                let on = !(b.get)(&config);
                (b.set)(&mut config, on);
                assert_eq!((b.get)(&config), on, "{}", s.key);
                assert!(!s.is_default(&config));
                s.reset(&mut config);
                assert!(s.is_default(&config));
            }
        }
    }

    #[test]
    fn search_finds_labels_and_config_only_keys() {
        let r = search("ask where", 40);
        assert!(r.settings.iter().any(
            |(p, s)| p.id == PaneId::General && s.iter().any(|s| s.key == "downloads.ask_where_to_save")
        ));
        // A labelled config-only key, by its text and by its key.
        let r = search("middle click", 40);
        assert!(r.config_keys.iter().any(|(k, e)| *k == "tabs.middle_click_closes_tab" && e.is_some()));
        // Any key of config.toml by its name.
        let r = search("frame_settle", 40);
        assert!(r.config_keys.iter().any(|(k, _)| k.ends_with("gpu_frame_settle_ms")), "{:?}", r.config_keys);
        assert!(search("", 40).is_empty());
        assert!(search("qqqqzzzz", 40).is_empty());
    }

    #[test]
    fn value_text_reads_nested_keys() {
        let table = toml::Table::try_from(Config::default()).unwrap();
        assert_eq!(value_text(&table, "tabs.middle_click_closes_tab"), "true");
        assert_eq!(value_text(&table, "no.such.key"), "");
    }
}

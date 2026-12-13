//! The welcome tour (first run, and Settings › About › Welcome tour): a large modal panel
//! centred in the browser window, like the Setup Assistant of macOS or Safari's "What's new"
//! pages. One step at a time with a big icon (or picture) on top, a large title, two lines of
//! text, the step's choices, a glass page indicator and the buttons: Continue (accent), Back
//! (text), and the round glass X in the top left corner, which skips the rest (as Esc does).
//!
//! The steps: Welcome, Look (appearance, accent, glass), Layout (tab bar), Privacy (Shields,
//! search engine), Import (other browsers) and Done (three tips).
//!
//! Every choice is applied to the real interface behind the panel while it is open: the
//! widgets write the account's config through the usual settings path (the browser saves it a
//! moment later), so the effect shows at once and Back keeps what was chosen. Nothing is kept
//! apart from the config, so closing the tour half way keeps what was picked.
//!
//! Three pieces:
//! - [`Flow`]: the step state machine (next / back / skip / done), plain data;
//! - [`decide`]: whether a start shows the tour at all (first run only);
//! - [`Tour`]: the panel (built in the browser window's kit by `browser/screens/onboarding.rs`
//!   with its own messages, as Settings and Passwords are).

use axion_config::{Chord, Config, Key, SearchEngine, ShieldLevel};
use axion_i18n::{tr, tr_fmt};
use axion_kit::controls::picker::{Hue, Picture, PictureSize, Swatch};
use axion_kit::{
    Align, ColorRole, ControlSize, Corner, Icon, Ink, Justify, Level, PaintOp, TextAlign, TextRole, Ui,
    Weight,
};

use crate::settings::{ACCENT, Accent, SEARCH_ENGINES};

/// The panel's key in the browser window's kit.
pub const PANEL: &str = "onboarding-panel";

// ---- the flow ----

/// The steps, in the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The app icon and what Axion is.
    Welcome,
    /// Light, dark or automatic; the accent colour; the glass amount.
    Look,
    /// Separate or compact tab bar.
    Layout,
    /// Shields and the search engine.
    Privacy,
    /// Bookmarks and history of other browsers.
    Import,
    /// Three tips, and the button that ends the tour.
    Done,
}

impl Step {
    pub const ALL: [Step; 6] =
        [Step::Welcome, Step::Look, Step::Layout, Step::Privacy, Step::Import, Step::Done];
}

/// How the tour ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// "Start browsing" on the last step.
    Finished,
    /// The X or Esc.
    Skipped,
}

/// Where the tour is: a step, or over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flow {
    index: usize,
    ending: Option<Ending>,
}

impl Flow {
    /// Starts at step `index` (counting from 0; clamped to the last step).
    pub fn at(index: usize) -> Self {
        Self { index: index.min(Step::ALL.len() - 1), ending: None }
    }

    pub fn step(&self) -> Step {
        Step::ALL[self.index]
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn is_first(&self) -> bool {
        self.index == 0
    }

    pub fn is_last(&self) -> bool {
        self.index + 1 == Step::ALL.len()
    }

    pub fn ending(&self) -> Option<Ending> {
        self.ending
    }

    /// Continue: the next step, or the end after the last one. Returns whether anything changed.
    pub fn next(&mut self) -> bool {
        if self.ending.is_some() {
            return false;
        }
        if self.is_last() {
            self.ending = Some(Ending::Finished);
        } else {
            self.index += 1;
        }
        true
    }

    /// Back: the previous step (nothing on the first). Returns whether the step changed.
    pub fn back(&mut self) -> bool {
        if self.ending.is_some() || self.is_first() {
            return false;
        }
        self.index -= 1;
        true
    }

    /// Skip: the end, from any step.
    pub fn skip(&mut self) -> bool {
        if self.ending.is_some() {
            return false;
        }
        self.ending = Some(Ending::Skipped);
        true
    }

    /// Jumps to a step (capture aid).
    pub fn goto(&mut self, index: usize) {
        if self.ending.is_none() {
            self.index = index.min(Step::ALL.len() - 1);
        }
    }
}

// ---- first run ----

/// What the start of the browser knows about whether this is a first run.
#[derive(Clone, Copy, Debug, Default)]
pub struct FirstRun {
    /// `--onboarding` / `--open=welcome`, or Settings › About › Welcome tour: show it whatever
    /// else is true.
    pub forced: bool,
    /// `general.onboarding_done` in the account's config.
    pub done: bool,
    /// An earlier start began the tour and was closed before it ended.
    pub started: bool,
    /// `accounts.toml` existed before this start.
    pub accounts_file: bool,
    /// The account's `config.toml` existed before this start.
    pub config_file: bool,
    /// The profile has history, bookmarks or saved tabs.
    pub browsing_data: bool,
    /// A `--capture` run (screenshots of other features must not show the tour).
    pub capture: bool,
}

/// What to do with the tour at the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    Show,
    /// Not now, and not recorded.
    Skip,
    /// An existing user: remember that the tour is done (it was added after they began).
    MarkDone,
}

/// Decides whether this start shows the tour. It shows once, on a fresh install; any sign of
/// earlier use (an accounts list, a settings file, history, bookmarks, saved tabs) means the
/// user is not new.
pub fn decide(first_run: &FirstRun) -> Launch {
    if first_run.forced {
        return Launch::Show;
    }
    if first_run.done {
        return Launch::Skip;
    }
    // Closed in the middle of the tour: it comes back.
    if first_run.started {
        return if first_run.capture { Launch::Skip } else { Launch::Show };
    }
    if first_run.accounts_file || first_run.config_file || first_run.browsing_data {
        return Launch::MarkDone;
    }
    if first_run.capture { Launch::Skip } else { Launch::Show }
}

/// Remembers that the tour is over (finished or skipped): it does not come again on its own.
pub fn mark_done(config: &mut Config) {
    config.general.onboarding_done = true;
}

// ---- choices that need more than a binding ----

/// Whether Shields block anything by default (any level but Off).
pub fn shields_on(config: &Config) -> bool {
    config.shields.default_level != ShieldLevel::Off
}

/// Turns Shields on (Standard; a higher level stays) or off for sites without a setting.
pub fn set_shields(config: &mut Config, on: bool) {
    config.shields.default_level = match (on, config.shields.default_level) {
        (false, _) => ShieldLevel::Off,
        (true, ShieldLevel::Off) => ShieldLevel::Standard,
        (true, level) => level,
    };
}

/// The search engines the popup offers: Axion's own, then the user's (name, search address),
/// then (when `general.search_url` is none of them) the address as its site's name.
fn engines(config: &Config) -> (Vec<(String, String)>, usize) {
    let own = config.preferences.search_engines.custom.iter().filter_map(|e: &SearchEngine| {
        let url = e.url.trim().replace("%s", "{}");
        (url.starts_with("http") && url.matches("{}").count() == 1).then(|| (e.name.clone(), url))
    });
    let mut list: Vec<(String, String)> =
        SEARCH_ENGINES.iter().map(|(name, url)| ((*name).to_owned(), (*url).to_owned())).chain(own).collect();
    let current = match list.iter().position(|(_, url)| *url == config.general.search_url) {
        Some(i) => i,
        None => {
            let host = crate::url::display_host(&config.general.search_url);
            list.push((
                if host.is_empty() { tr("Other").to_owned() } else { host },
                config.general.search_url.clone(),
            ));
            list.len() - 1
        }
    };
    (list, current)
}

// ---- what the browser hands in and takes out ----

/// A browser found on this computer, as the import step lists it.
#[derive(Clone, Debug)]
pub struct ImportChoice {
    /// "Google Chrome · Person 1".
    pub label: String,
    /// What it holds ("Bookmarks and history").
    pub detail: String,
    pub selected: bool,
}

/// Where the import step is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ImportState {
    #[default]
    Idle,
    /// An import runs.
    Busy,
    /// The last import's result line.
    Done { text: String, error: bool },
}

/// The shortcuts the last step names (as the keymap has them now).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shortcuts {
    pub address: String,
    pub sidebar: String,
}

/// What the panel's buttons send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msg {
    Continue,
    Back,
    /// The X, or Esc.
    Skip,
    /// "Import from another browser…": the checked browsers.
    Import,
    /// "Import from a file…".
    ImportFile,
}

/// What the browser has to do after the panel's frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A choice was written into the config: apply it and save it a moment later.
    ConfigChanged,
    /// The tour is over.
    End(Ending),
    /// Import these browsers (indexes into the ones offered).
    Import(Vec<usize>),
    /// Choose a bookmarks file to import.
    ImportFile,
}

/// The welcome tour (see the module docs).
#[derive(Default)]
pub struct Tour {
    open: bool,
    flow: Option<Flow>,
    /// Bumped by everything that changes what the panel shows besides the config.
    version: u64,
    /// A widget of the panel wrote the config in its last build.
    wrote: bool,
    /// Messages of the last build, for the browser to hand to [`Tour::message`].
    posted: Vec<Msg>,
    sources: Vec<ImportChoice>,
    import: ImportState,
    /// The kit image id of the app icon, once registered.
    icon: Option<u64>,
    shortcuts: Shortcuts,
}

impl Tour {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The step shown now (`None` while closed).
    #[cfg(test)]
    pub fn step(&self) -> Option<Step> {
        self.open.then(|| self.flow()).map(|f| f.step())
    }

    fn flow(&self) -> Flow {
        self.flow.unwrap_or_else(|| Flow::at(0))
    }

    /// Shows the tour from `step` (counting from 0).
    pub fn open(&mut self, step: usize) {
        self.flow = Some(Flow::at(step));
        self.import = ImportState::Idle;
        self.open = true;
        self.touch();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.flow = None;
        self.touch();
    }

    /// Jumps to a step (capture aid).
    pub fn goto(&mut self, step: usize) {
        let mut flow = self.flow();
        flow.goto(step);
        self.flow = Some(flow);
        self.touch();
    }

    fn touch(&mut self) {
        self.version += 1;
    }

    /// Changes whenever the panel should build again (its own state; the config is watched by
    /// the kit's own bindings).
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The browsers the import step offers (none: it says so).
    pub fn set_sources(&mut self, sources: Vec<ImportChoice>) {
        self.sources = sources;
        self.touch();
    }

    /// The app icon's kit image, shown on the first step.
    pub fn set_icon(&mut self, id: Option<u64>) {
        self.icon = id;
        self.touch();
    }

    pub fn set_shortcuts(&mut self, shortcuts: Shortcuts) {
        self.shortcuts = shortcuts;
        self.touch();
    }

    /// An import started, or ended with this line.
    pub fn set_import(&mut self, state: ImportState) {
        self.import = state;
        self.touch();
    }

    pub fn importing(&self) -> bool {
        self.import == ImportState::Busy
    }

    /// Keeps the messages of a build (see [`Ui::with_own_messages`]) for the browser.
    pub fn post(&mut self, messages: Vec<Msg>) {
        self.posted.extend(messages);
    }

    /// The messages kept by [`Tour::post`].
    pub fn take_posted(&mut self) -> Vec<Msg> {
        std::mem::take(&mut self.posted)
    }

    /// After a kit frame: a config written by the panel.
    pub fn take_outcomes(&mut self) -> Vec<Outcome> {
        if std::mem::take(&mut self.wrote) { vec![Outcome::ConfigChanged] } else { Vec::new() }
    }

    /// A message of the panel's buttons; what the browser must do comes back.
    pub fn message(&mut self, msg: Msg) -> Vec<Outcome> {
        if !self.open {
            return Vec::new();
        }
        let mut flow = self.flow();
        let mut outcomes = Vec::new();
        match msg {
            Msg::Continue => {
                flow.next();
            }
            Msg::Back => {
                flow.back();
            }
            Msg::Skip => {
                flow.skip();
            }
            Msg::Import => {
                let picks: Vec<usize> =
                    self.sources.iter().enumerate().filter(|(_, s)| s.selected).map(|(i, _)| i).collect();
                if !picks.is_empty() && !self.importing() {
                    self.import = ImportState::Busy;
                    outcomes.push(Outcome::Import(picks));
                }
            }
            Msg::ImportFile => outcomes.push(Outcome::ImportFile),
        }
        self.flow = Some(flow);
        if let Some(ending) = flow.ending() {
            outcomes.push(Outcome::End(ending));
        }
        self.touch();
        outcomes
    }

    /// A key no widget of the kit used while the tour is open: Enter and Right continue, Left
    /// goes back (Esc is the panel's own: it skips). Returns whether the key was taken.
    pub fn key(&mut self, chord: &Chord) -> Option<Vec<Outcome>> {
        if !self.open || chord.modifiers != Default::default() {
            return None;
        }
        let Key::Named(name) = &chord.key else { return None };
        let msg = match name.as_str() {
            "Enter" | "Right" => Msg::Continue,
            "Left" => Msg::Back,
            _ => return None,
        };
        Some(self.message(msg))
    }

    /// Builds the panel over a window of `window` (pt) while it is open.
    pub fn view(&mut self, ui: &mut Ui<Msg>, config: &mut Config, window: glam::Vec2) {
        if !self.open {
            return;
        }
        let settings = ui.theme().theme.controls.settings.clone();
        let t = ui.theme().theme.controls.onboarding.clone();
        let max = glam::Vec2::new(t.width, t.height);
        let min = glam::Vec2::new(t.min_width, t.min_height);
        let frame = crate::settings::panel_frame_within(&settings, max, min, window);
        let flow = self.flow();
        let metrics = Metrics::new(&t, &settings, frame, ui.theme().size(ControlSize::ExtraLarge).height);
        let model = Model {
            flow,
            m: &metrics,
            icon: self.icon,
            shortcuts: &self.shortcuts,
            import: &self.import,
            sources: &mut self.sources,
        };
        // What the panel's widgets write, apart from what other screens' did.
        let before = ui.take_changed();
        let mut open = true;
        ui.modal_panel_with(PANEL, &mut open, frame, settings.radius, false, |ui| screen(ui, model, config));
        self.wrote |= ui.take_changed();
        if before {
            ui.mark_changed();
        }
        if !open {
            // Esc.
            ui.send(Msg::Skip);
        }
    }
}

// ---- the screen ----

/// What the screen reads and edits besides the config.
struct Model<'a> {
    flow: Flow,
    m: &'a Metrics,
    icon: Option<u64>,
    shortcuts: &'a Shortcuts,
    import: &'a ImportState,
    sources: &'a mut Vec<ImportChoice>,
}

/// The panel's sizes for its frame: the tokens, or their compact variants in a low panel, with
/// the content kept inside the panel's width.
struct Metrics {
    t: axion_config::OnboardingWindow,
    /// The room the step's content has (pt): the card minus the close row and the footer; the
    /// content is centred in it and scrolls when it is taller.
    content_room: f32,
}

impl Metrics {
    fn new(
        tokens: &axion_config::OnboardingWindow,
        settings: &axion_config::SettingsWindow,
        frame: axion_kit::Rect,
        button: f32,
    ) -> Self {
        let mut t = tokens.clone();
        if frame.h < tokens.compact_below_height {
            t.tile = t.compact_tile;
            t.welcome_tile = t.compact_welcome_tile;
            t.tile_gap = t.compact_tile_gap;
            t.title_gap = t.compact_title_gap;
            t.text_gap = t.compact_text_gap;
            t.part_gap = t.compact_part_gap;
            t.footer_padding = t.compact_footer_padding;
            t.footer_bottom = t.compact_footer_bottom;
        }
        // Never wider than the panel less the room at its sides.
        let side = (frame.w - 2.0 * t.footer_padding).max(1.0);
        t.content_width = t.content_width.min(side);
        t.text_width = t.text_width.min(side);
        let footer = button + 2.0 * t.footer_bottom;
        let content_room = (frame.h - settings.toolbar_height - footer).max(0.0);
        Self { t, content_room }
    }
}

fn screen(ui: &mut Ui<Msg>, model: Model<'_>, config: &mut Config) {
    let settings = ui.theme().theme.controls.settings.clone();
    let flow = model.flow;
    let m = model.m;
    ui.column("tour", |ui| {
        // Where a window's buttons would be: the round glass close button, as in Settings.
        ui.row("top", |ui| {
            ui.toolbar_button("close", Icon::X)
                .diameter(settings.x_size)
                .glass(Level::FLOATING)
                .tooltip(tr("Skip"))
                .on_click(Msg::Skip);
        })
        .height(settings.toolbar_height)
        .padding_x(settings.x_inset)
        .shrink(0.0)
        .fill_width();
        // The step scrolls when it is taller than the room between the close row and the
        // footer; the footer (Back, the page dots, Continue) stays pinned below it.
        let room = m.content_room;
        ui.scroll_view(("step", flow.index() as u64), |ui| {
            ui.column("centred", |ui| step(ui, model, config))
                .fill_width()
                .min_height(room)
                .align(Align::Center)
                .justify(Justify::Center);
        })
        .grow(1.0)
        .fill_width();
        footer(ui, flow, &m.t);
    })
    .fill_width()
    .grow(1.0);
}

/// The Back button, the page indicator and Continue.
fn footer(ui: &mut Ui<Msg>, flow: Flow, t: &axion_config::OnboardingWindow) {
    ui.row("footer", |ui| {
        ui.row("back-slot", |ui| {
            if !flow.is_first() {
                ui.button("back")
                    .label(tr("Back"))
                    .size(ControlSize::ExtraLarge)
                    .borderless()
                    .on_click(Msg::Back);
            }
        })
        .width(0.0)
        .grow(1.0)
        .min_width(t.button_slot);
        page_dots(ui, flow.index(), Step::ALL.len(), t);
        ui.row("next-slot", |ui| {
            ui.spacer();
            let label = if flow.is_last() { tr("Start browsing") } else { tr("Continue") };
            ui.button("continue")
                .label(label)
                .size(ControlSize::ExtraLarge)
                .default_button()
                .on_click(Msg::Continue);
        })
        // The two slots share what the dots leave, equally: the dots stay centred; a button
        // wider than its slot (big text) reaches over the slot's edge.
        .width(0.0)
        .grow(1.0)
        .min_width(t.button_slot);
    })
    .fill_width()
    .shrink(0.0)
    .align(Align::Center)
    .padding_x(t.footer_padding)
    .padding_y(t.footer_bottom);
}

/// The page indicator: a glass capsule of dots, the current one in the label colour.
fn page_dots(ui: &mut Ui<Msg>, current: usize, count: usize, t: &axion_config::OnboardingWindow) {
    ui.row("dots", |ui| {
        for i in 0..count {
            let color = if i == current { ColorRole::Label } else { ColorRole::TertiaryLabel };
            ui.element(("dot", i as u64)).width(t.dot_size).height(t.dot_size).circle().fill(color);
        }
    })
    .gap(t.dot_gap)
    .padding_x(t.dots_padding_x)
    .padding_y(t.dots_padding_y)
    .glass(Level::FLOATING)
    .capsule();
}

/// The big icon of a step: a coloured rounded tile with a white glyph.
fn tile(
    ui: &mut Ui<Msg>,
    key: &'static str,
    icon: Icon,
    hue: Hue,
    side: f32,
    t: &axion_config::OnboardingWindow,
) {
    let colors = ui.theme().theme.colors;
    let node = ui
        .element(key)
        .width(side)
        .height(side)
        .corner(Corner::Radius(side * t.tile_radius_share))
        .align(Align::Center)
        .justify(Justify::Center)
        .node();
    ui.paint(node, PaintOp::Fill { color: Ink::Rgba(axion_kit::rgba(hue.color(&colors))), inset: 0.0 });
    let white = Ink::Rgba(axion_kit::rgba(colors.on_accent));
    ui.paint(
        node,
        PaintOp::Icon { icon, weight: Weight::Fill, size: side * t.tile_glyph_share, color: white },
    );
}

/// The top of a step: the tile (or the app icon), the title and the two lines of text.
fn heading(
    ui: &mut Ui<Msg>,
    t: &axion_config::OnboardingWindow,
    tile_icon: (Icon, Hue),
    picture: Option<u64>,
    title: &str,
    text: &str,
) {
    match picture {
        Some(id) => {
            let side = t.welcome_tile;
            let node = ui
                .element("icon")
                .width(side)
                .height(side)
                .corner(Corner::Radius(side * t.tile_radius_share))
                .node();
            ui.paint(node, PaintOp::Image { id, opacity: 1.0 });
        }
        None => tile(ui, "tile", tile_icon.0, tile_icon.1, t.tile, t),
    }
    ui.element("tile-gap").height(t.tile_gap);
    ui.label(title).text_role(TextRole::LargeTitle).emphasized().align_text(TextAlign::Center);
    ui.element("title-gap").height(t.title_gap);
    ui.label(text)
        .text_role(TextRole::Title3)
        .secondary()
        .align_text(TextAlign::Center)
        .max_width(t.text_width);
    ui.element("text-gap").height(t.text_gap);
}

fn step(ui: &mut Ui<Msg>, model: Model<'_>, config: &mut Config) {
    let t = &model.m.t;
    match model.flow.step() {
        Step::Welcome => {
            let welcome = (Icon::Hand, Hue::Orange);
            heading(
                ui,
                t,
                welcome,
                model.icon,
                tr("Welcome to Axion"),
                tr(
                    "A fast browser that puts your privacy first. Nearly everything in it is yours to customize.",
                ),
            );
        }
        Step::Look => {
            heading(
                ui,
                t,
                (Icon::CircleHalf, Hue::Indigo),
                None,
                tr("Pick your look"),
                tr("Choose how Axion looks. You can change all of this later in Settings."),
            );
            look(ui, config, t);
        }
        Step::Layout => {
            heading(
                ui,
                t,
                (Icon::Toolbar, Hue::Blue),
                None,
                tr("Choose your toolbar layout"),
                tr("Tabs can sit in a bar of their own or share the toolbar."),
            );
            let mut style = config.layout.tab_bar;
            ui.picture_picker("tab-bar", &mut style)
                .picture_size(PictureSize::Large)
                .option(axion_config::TabBarStyle::Separate, tr("Separate"), Picture::TabsSeparate)
                .option(axion_config::TabBarStyle::Compact, tr("Compact"), Picture::TabsCompact);
            config.layout.tab_bar = style;
            ui.element("note-gap").height(t.part_gap);
            ui.label(tr("Customize the toolbar later: right-click it and choose Customize Toolbar."))
                .text_role(TextRole::Subheadline)
                .secondary()
                .align_text(TextAlign::Center);
        }
        Step::Privacy => {
            heading(
                ui,
                t,
                (Icon::ShieldCheck, Hue::Green),
                None,
                tr("Your privacy"),
                tr("Axion blocks ads and trackers for you. Choose where your searches go, too."),
            );
            privacy(ui, config, t);
        }
        Step::Import => {
            heading(
                ui,
                t,
                (Icon::DownloadCircle, Hue::Teal),
                None,
                tr("Bring your data along"),
                tr("Import bookmarks and history from another browser. You can also do this later."),
            );
            import(ui, model.sources, model.import, t);
        }
        Step::Done => {
            heading(
                ui,
                t,
                (Icon::Check, Hue::Green),
                None,
                tr("You are all set"),
                tr("Axion is ready. Here are a few things worth knowing."),
            );
            tips(ui, model.shortcuts, t);
        }
    }
}

/// Light, dark or automatic as picture cards, the accent dots and the glass slider.
fn look(ui: &mut Ui<Msg>, config: &mut Config, t: &axion_config::OnboardingWindow) {
    let mut theme = config.appearance.theme;
    ui.picture_picker("theme", &mut theme)
        .option(axion_config::ThemeMode::Light, tr("Light"), Picture::WindowLight)
        .option(axion_config::ThemeMode::Dark, tr("Dark"), Picture::WindowDark)
        .option(axion_config::ThemeMode::Auto, tr("Auto"), Picture::WindowAuto);
    config.appearance.theme = theme;
    ui.element("dots-gap").height(t.part_gap);
    let mut accent = (ACCENT.get)(config);
    let mut dots = ui.accent_dots("accent", &mut accent);
    for a in Accent::ALL {
        dots = dots.dot(Some(a), Swatch::Hue(a.hue()), tr(a.name()));
    }
    drop(dots);
    if accent != (ACCENT.get)(config) {
        (ACCENT.set)(config, accent);
    }
    ui.element("glass-gap").height(t.part_gap);
    let locked = config.preferences.accessibility.reduce_transparency
        || config.preferences.accessibility.increase_contrast;
    let mut amount = if locked { 1.0 } else { config.glass.amount };
    let before = amount;
    ui.label(tr("Liquid Glass")).text_role(TextRole::Subheadline).secondary();
    ui.element("caption-gap").height(t.title_gap);
    ui.row("glass", |ui| {
        ui.icon(Icon::GlassClear).color(ColorRole::SecondaryLabel);
        drop(ui.slider("slider", &mut amount, 0.0..=1.0).ticks(GLASS_NOTCHES).enabled(!locked).grow(1.0));
        ui.icon(Icon::GlassTinted).color(ColorRole::SecondaryLabel);
    })
    .gap(t.dot_gap)
    .width(t.slider_width);
    if !locked && amount != before {
        config.glass.amount = amount;
        ui.mark_changed();
    }
}

/// The glass slider's notches: clear, the default (middle) and tinted (as in Settings).
const GLASS_NOTCHES: u32 = 3;

/// Shields and the search engine, as the rows of a form.
fn privacy(ui: &mut Ui<Msg>, config: &mut Config, t: &axion_config::OnboardingWindow) {
    let mut on = shields_on(config);
    let (list, current) = engines(config);
    let names: Vec<&str> = list.iter().map(|(n, _)| n.as_str()).collect();
    let mut index = current;
    ui.column("privacy", |ui| {
        ui.inset_form("form", |ui| {
            ui.form_section("shields", |ui| {
                ui.form_switch("shields", tr("Shields"), &mut on)
                    .subtitle(tr("Blocks ads, trackers and pop-ups."));
            });
            ui.form_section("search", |ui| {
                ui.form_row("engine", tr("Search engine"), |ui| {
                    ui.popup("popup", &mut index, &names).plain(crate::settings::schema::VALUE_ROLE);
                });
            });
        });
    })
    .width(t.content_width);
    if on != shields_on(config) {
        set_shields(config, on);
        ui.mark_changed();
    }
    if index != current
        && let Some((_, url)) = list.get(index)
    {
        config.general.search_url.clone_from(url);
        ui.mark_changed();
    }
}

/// The browsers found, with the button that imports the checked ones.
fn import(
    ui: &mut Ui<Msg>,
    sources: &mut [ImportChoice],
    state: &ImportState,
    t: &axion_config::OnboardingWindow,
) {
    let busy = *state == ImportState::Busy;
    ui.column("import", |ui| {
        if !sources.is_empty() {
            ui.inset_form("form", |ui| {
                ui.form_section("sources", |ui| {
                    for (i, source) in sources.iter_mut().take(t.import_rows as usize).enumerate() {
                        ui.form_switch(("source", i as u64), &source.label, &mut source.selected)
                            .subtitle(&source.detail);
                    }
                });
            });
        } else {
            ui.label(tr("No other browsers were found on this computer."))
                .text_role(TextRole::Subheadline)
                .secondary()
                .align_text(TextAlign::Center);
        }
        ui.element("buttons-gap").height(t.part_gap);
        ui.row("buttons", |ui| {
            let any = sources.iter().any(|s| s.selected);
            ui.button("run")
                .label(tr("Import from another browser…"))
                .size(ControlSize::ExtraLarge)
                .enabled(any && !busy)
                .on_click(Msg::Import);
            ui.button("file")
                .label(tr("Import from a file…"))
                .size(ControlSize::ExtraLarge)
                .borderless()
                .enabled(!busy)
                .on_click(Msg::ImportFile);
        })
        .gap(t.dot_gap);
        match state {
            ImportState::Idle => {}
            ImportState::Busy => {
                ui.label(tr("Importing…"))
                    .text_role(TextRole::Subheadline)
                    .secondary()
                    .align_text(TextAlign::Center);
            }
            ImportState::Done { text, error } => {
                let color = if *error { ColorRole::Destructive } else { ColorRole::SecondaryLabel };
                ui.label(text).text_role(TextRole::Subheadline).color(color).align_text(TextAlign::Center);
            }
        }
    })
    .width(t.content_width)
    .align(Align::Stretch)
    .gap(t.title_gap);
}

/// Three tips, each with its own icon.
fn tips(ui: &mut Ui<Msg>, shortcuts: &Shortcuts, t: &axion_config::OnboardingWindow) {
    let rows: [(&'static str, Icon, Hue, String, String); 3] = [
        (
            "address",
            Icon::Search,
            Hue::Blue,
            tr("Search or enter an address").to_owned(),
            tr_fmt!("Press {shortcut} to jump to the address field.", shortcut = shortcuts.address),
        ),
        (
            "sidebar",
            Icon::Sidebar,
            Hue::Purple,
            tr("Your sidebar").to_owned(),
            tr_fmt!(
                "Tabs, bookmarks and history live here. Press {shortcut} to show or hide it.",
                shortcut = shortcuts.sidebar
            ),
        ),
        (
            "keyboard",
            Icon::Keyboard,
            Hue::Orange,
            tr("Keyboard shortcuts").to_owned(),
            tr("See and change every shortcut in Settings › Keyboard.").to_owned(),
        ),
    ];
    ui.column("tips", |ui| {
        for (key, icon, hue, title, text) in rows {
            ui.row(key, |ui| {
                tile(ui, "tile", icon, hue, t.tip_tile, t);
                ui.column("text", |ui| {
                    ui.label(&title).text_role(TextRole::Headline);
                    ui.label(&text).text_role(TextRole::Subheadline).secondary();
                })
                .shrink(1.0);
            })
            .gap(t.tip_gap)
            .align(Align::Center);
        }
    })
    .gap(t.part_gap)
    .width(t.content_width)
    .align(Align::Start);
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Modifiers, Scheme, TabBarStyle, ThemeMode};
    use axion_kit::{EstimateMeasure, FrameInfo, InputEvent, KitTheme, PointerButton};

    use super::*;

    fn fresh() -> FirstRun {
        FirstRun::default()
    }

    #[test]
    fn a_fresh_install_shows_the_tour() {
        assert_eq!(decide(&fresh()), Launch::Show);
    }

    #[test]
    fn done_or_known_users_do_not_see_it() {
        assert_eq!(decide(&FirstRun { done: true, ..fresh() }), Launch::Skip);
        for known in [
            FirstRun { accounts_file: true, ..fresh() },
            FirstRun { config_file: true, ..fresh() },
            FirstRun { browsing_data: true, ..fresh() },
        ] {
            assert_eq!(decide(&known), Launch::MarkDone);
        }
    }

    #[test]
    fn an_unfinished_tour_comes_back() {
        let again = FirstRun { started: true, accounts_file: true, config_file: true, ..fresh() };
        assert_eq!(decide(&again), Launch::Show);
    }

    #[test]
    fn forcing_wins_and_captures_stay_quiet() {
        assert_eq!(
            decide(&FirstRun { forced: true, done: true, accounts_file: true, ..fresh() }),
            Launch::Show
        );
        assert_eq!(decide(&FirstRun { capture: true, ..fresh() }), Launch::Skip);
        assert_eq!(decide(&FirstRun { forced: true, capture: true, ..fresh() }), Launch::Show);
    }

    #[test]
    fn next_walks_through_the_steps_and_ends_finished() {
        let mut flow = Flow::at(0);
        assert_eq!(flow.step(), Step::Welcome);
        for expected in [Step::Look, Step::Layout, Step::Privacy, Step::Import, Step::Done] {
            assert!(flow.next());
            assert_eq!(flow.step(), expected);
            assert_eq!(flow.ending(), None);
        }
        assert!(flow.is_last());
        assert!(flow.next());
        assert_eq!(flow.ending(), Some(Ending::Finished));
        // Over: nothing moves any more.
        assert!(!flow.next());
        assert!(!flow.back());
        assert!(!flow.skip());
        assert_eq!(flow.ending(), Some(Ending::Finished));
    }

    #[test]
    fn back_goes_to_the_previous_step_and_stops_at_the_first() {
        let mut flow = Flow::at(0);
        assert!(!flow.back());
        flow.next();
        flow.next();
        assert_eq!(flow.index(), 2);
        assert!(flow.back());
        assert_eq!(flow.step(), Step::Look);
        assert!(flow.back());
        assert!(flow.is_first());
        assert!(!flow.back());
    }

    #[test]
    fn skip_ends_from_any_step() {
        for start in 0..Step::ALL.len() {
            let mut flow = Flow::at(start);
            assert!(flow.skip());
            assert_eq!(flow.ending(), Some(Ending::Skipped));
            assert!(!flow.next());
        }
    }

    #[test]
    fn a_start_beyond_the_last_step_is_clamped() {
        assert_eq!(Flow::at(99).step(), Step::Done);
        let mut flow = Flow::at(1);
        flow.goto(42);
        assert_eq!(flow.step(), Step::Done);
    }

    #[test]
    fn the_tour_ends_with_its_outcome_and_the_flag_is_saved_for_both_endings() {
        for (messages, ending) in [
            (vec![Msg::Continue; Step::ALL.len()], Ending::Finished),
            (vec![Msg::Continue, Msg::Skip], Ending::Skipped),
        ] {
            let mut tour = Tour::new();
            tour.open(0);
            let mut last = Vec::new();
            for msg in messages {
                last = tour.message(msg);
            }
            assert_eq!(last, vec![Outcome::End(ending)]);
            let mut config = Config::default();
            assert!(!config.general.onboarding_done);
            mark_done(&mut config);
            assert!(config.general.onboarding_done);
        }
    }

    fn chord(name: &str) -> Chord {
        Chord { modifiers: Modifiers::default(), key: Key::Named(name.into()) }
    }

    #[test]
    fn enter_and_right_continue_left_goes_back() {
        let mut tour = Tour::new();
        tour.open(0);
        assert!(tour.key(&chord("Enter")).is_some());
        assert_eq!(tour.step(), Some(Step::Look));
        assert!(tour.key(&chord("Right")).is_some());
        assert_eq!(tour.step(), Some(Step::Layout));
        assert!(tour.key(&chord("Left")).is_some());
        assert_eq!(tour.step(), Some(Step::Look));
        assert!(tour.key(&chord("Up")).is_none());
        let with_ctrl = Chord { modifiers: Modifiers { ctrl: true, ..Default::default() }, ..chord("Right") };
        assert!(tour.key(&with_ctrl).is_none());
        tour.close();
        assert!(tour.key(&chord("Enter")).is_none());
    }

    #[test]
    fn shields_switch_between_off_and_standard_and_keep_a_higher_level() {
        let mut config = Config::default();
        assert!(shields_on(&config));
        set_shields(&mut config, false);
        assert_eq!(config.shields.default_level, ShieldLevel::Off);
        set_shields(&mut config, true);
        assert_eq!(config.shields.default_level, ShieldLevel::Standard);
        config.shields.default_level = ShieldLevel::Aggressive;
        set_shields(&mut config, true);
        assert_eq!(config.shields.default_level, ShieldLevel::Aggressive);
    }

    #[test]
    fn the_search_engine_popup_lists_the_known_engines_and_an_unknown_address() {
        let mut config = Config::default();
        let (list, current) = engines(&config);
        assert_eq!(list.len(), SEARCH_ENGINES.len());
        assert_eq!(list[current].1, config.general.search_url);
        config.general.search_url = "https://search.example.org/?q={}".into();
        let (list, current) = engines(&config);
        assert_eq!(list.len(), SEARCH_ENGINES.len() + 1);
        assert_eq!(list[current].1, "https://search.example.org/?q={}");
    }

    // ---- the widgets ----

    struct Rig {
        ui: Ui<Msg>,
        tour: Tour,
        config: Config,
        time: f32,
        window: [f32; 2],
    }

    impl Rig {
        fn new(step: usize) -> Self {
            Self::sized(step, [1280.0, 800.0], 1.0)
        }

        /// The tour at `step` in a window of `window` pt with text size `scale`.
        fn sized(step: usize, window: [f32; 2], scale: f32) -> Self {
            let mut config = Config::default();
            config.appearance.text_scale = scale;
            let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
            ui.set_text_measure(Box::new(EstimateMeasure::default()));
            let mut tour = Tour::new();
            tour.open(step);
            Self { ui, tour, config, time: 0.0, window }
        }

        fn build(&mut self) -> Vec<Msg> {
            self.time += 0.1;
            let info = FrameInfo { viewport: self.window, scale: 1.0, time: self.time };
            let (tour, config) = (&mut self.tour, &mut self.config);
            let window = glam::Vec2::from(self.window);
            self.ui.frame(info, |ui| tour.view(ui, config, window));
            self.tour.wrote |= false;
            self.ui.drain_messages().collect()
        }

        /// Builds, then lets the tour handle what its widgets sent.
        fn settle(&mut self) -> Vec<Outcome> {
            let mut outcomes = Vec::new();
            for msg in self.build() {
                outcomes.extend(self.tour.message(msg));
            }
            outcomes
        }

        fn path(&mut self, suffix: &str) -> String {
            self.build();
            let paths = self.ui.key_paths();
            paths
                .iter()
                .find(|p| p.ends_with(suffix))
                .cloned()
                .unwrap_or_else(|| panic!("no {suffix} in {paths:?}"))
        }

        fn click(&mut self, suffix: &str) -> Vec<Outcome> {
            let path = self.path(suffix);
            let rect = self.ui.rect_of(Ui::<Msg>::key_for(&path)).expect("laid out");
            let mut outcomes = Vec::new();
            for pressed in [true, false] {
                self.ui.push_input(InputEvent::PointerMoved(rect.center()));
                self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
                outcomes.extend(self.settle());
            }
            outcomes.extend(self.settle());
            outcomes
        }
    }

    #[test]
    fn every_step_builds_without_layout_violations() {
        for step in 0..Step::ALL.len() {
            let mut rig = Rig::new(step);
            rig.tour.set_sources(vec![ImportChoice {
                label: "Firefox".into(),
                detail: "Bookmarks and history".into(),
                selected: true,
            }]);
            rig.build();
            rig.build();
            assert!(rig.ui.violations().is_empty(), "step {step}: {:?}", rig.ui.violations());
        }
    }

    /// At the smallest window (640 x 480) and at 100 and 150 % text, every step keeps its card
    /// inside the window and its footer (Back, Continue) inside the card, where a click reaches
    /// it; what does not fit scrolls above the footer.
    #[test]
    fn the_footer_stays_inside_a_small_window_at_every_step_and_text_size() {
        let window = [640.0, 480.0];
        let inside = |r: axion_kit::Rect| {
            r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= window[0] + 0.01 && r.y + r.h <= window[1] + 0.01
        };
        for scale in [1.0, 1.5] {
            for step in 0..Step::ALL.len() {
                let mut rig = Rig::sized(step, window, scale);
                rig.tour.set_sources(vec![ImportChoice {
                    label: "Firefox".into(),
                    detail: "Bookmarks and history".into(),
                    selected: true,
                }]);
                rig.build();
                rig.build();
                let case = format!("step {step} at {scale}");
                let panel = rig.ui.rect_of(Ui::<Msg>::key_for(PANEL)).expect("panel");
                assert!(inside(panel), "{case}: card {panel:?}");
                let mut buttons = vec!["/continue"];
                if step > 0 {
                    buttons.push("/back");
                }
                let scroll_path = rig.path("/viewport");
                let scroll = rig.ui.rect_of(Ui::<Msg>::key_for(&scroll_path)).expect("scroll view");
                for suffix in buttons {
                    let path = rig.path(suffix);
                    let r = rig.ui.rect_of(Ui::<Msg>::key_for(&path)).expect("laid out");
                    assert!(inside(r) && r.w > 0.0 && r.h > 0.0, "{case}: {suffix} {r:?} outside the window");
                    assert!(
                        r.y >= scroll.y + scroll.h - 0.5,
                        "{case}: {suffix} {r:?} overlaps the scrolled content {scroll:?}"
                    );
                    assert!(
                        r.y + r.h <= panel.y + panel.h + 0.01
                            && r.x >= panel.x
                            && r.x + r.w <= panel.x + panel.w,
                        "{case}: {suffix} {r:?} leaves the card {panel:?}"
                    );
                }
                // A click on Continue is hit and moves on (the last step ends the tour).
                let before = rig.tour.step();
                let outcomes = rig.click("/continue");
                assert!(rig.tour.step() != before || !outcomes.is_empty(), "{case}: Continue did not react");
            }
        }
    }

    #[test]
    fn the_continue_and_back_buttons_move_through_the_steps() {
        let mut rig = Rig::new(0);
        assert!(!rig.ui.key_paths().iter().any(|p| p.ends_with("/back")));
        rig.click("/continue");
        assert_eq!(rig.tour.step(), Some(Step::Look));
        rig.click("/back");
        assert_eq!(rig.tour.step(), Some(Step::Welcome));
    }

    #[test]
    fn the_x_skips_and_so_does_esc() {
        let mut rig = Rig::new(2);
        let outcomes = rig.click("/close");
        assert!(outcomes.contains(&Outcome::End(Ending::Skipped)), "{outcomes:?}");

        let mut rig = Rig::new(2);
        rig.build();
        rig.build();
        let esc = chord("Escape");
        rig.ui.push_input(InputEvent::Key { chord: esc.clone(), pressed: true });
        rig.ui.push_input(InputEvent::Key { chord: esc, pressed: false });
        let outcomes = rig.settle();
        assert!(outcomes.contains(&Outcome::End(Ending::Skipped)), "{outcomes:?}");
    }

    #[test]
    fn the_last_step_finishes() {
        let mut rig = Rig::new(Step::ALL.len() - 1);
        let outcomes = rig.click("/continue");
        assert!(outcomes.contains(&Outcome::End(Ending::Finished)), "{outcomes:?}");
    }

    #[test]
    fn a_click_on_the_dimmed_window_does_not_end_the_tour() {
        let mut rig = Rig::new(1);
        rig.build();
        rig.build();
        for pressed in [true, false] {
            rig.ui.push_input(InputEvent::PointerMoved([4.0, 4.0]));
            rig.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
            assert!(rig.settle().is_empty());
        }
        assert_eq!(rig.tour.step(), Some(Step::Look));
    }

    #[test]
    fn the_look_choices_are_applied_to_the_config_at_once() {
        let mut rig = Rig::new(1);
        rig.click("/theme/option-1/frame/card");
        assert_eq!(rig.config.appearance.theme, ThemeMode::Dark);
        let outcomes = rig.settle();
        let _ = outcomes;
        rig.click("/theme/option-0/frame/card");
        assert_eq!(rig.config.appearance.theme, ThemeMode::Light);

        let before = rig.config.appearance.accent;
        let paths = rig.ui.key_paths();
        let dot = paths.iter().find(|p| p.contains("/accent/") && p.ends_with("/dot-2")).cloned();
        assert!(dot.is_some(), "{paths:?}");
        rig.click(&dot.unwrap_or_default());
        assert_ne!(rig.config.appearance.accent, before);
    }

    #[test]
    fn the_glass_slider_writes_the_amount() {
        let mut rig = Rig::new(1);
        assert!((rig.config.glass.amount - 0.5).abs() < f32::EPSILON, "the default is the middle");
        let path = rig.path("/glass/slider");
        let rect = rig.ui.rect_of(Ui::<Msg>::key_for(&path)).expect("laid out");
        let middle = [rect.x + 0.5 * rect.w, rect.y + 0.5 * rect.h];
        let end = [rect.x + rect.w - 1.0, rect.y + 0.5 * rect.h];
        // Press the knob in the middle, drag it to the end, let go.
        rig.ui.push_input(InputEvent::PointerMoved(middle));
        rig.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        rig.settle();
        rig.ui.push_input(InputEvent::PointerMoved(end));
        rig.settle();
        rig.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        rig.settle();
        rig.settle();
        assert!(rig.config.glass.amount > 0.9, "{}", rig.config.glass.amount);
    }

    #[test]
    fn the_layout_cards_choose_the_tab_bar() {
        let mut rig = Rig::new(2);
        rig.click("/tab-bar/option-1/frame/card");
        assert_eq!(rig.config.layout.tab_bar, TabBarStyle::Compact);
        rig.click("/tab-bar/option-0/frame/card");
        assert_eq!(rig.config.layout.tab_bar, TabBarStyle::Separate);
    }

    #[test]
    fn the_shields_switch_writes_the_level() {
        let mut rig = Rig::new(3);
        rig.click("/shields/controls/switch");
        assert_eq!(rig.config.shields.default_level, ShieldLevel::Off);
        rig.click("/shields/controls/switch");
        assert_eq!(rig.config.shields.default_level, ShieldLevel::Standard);
    }

    #[test]
    fn the_import_button_imports_the_checked_browsers_once() {
        let mut rig = Rig::new(4);
        rig.tour.set_sources(vec![
            ImportChoice { label: "Chrome".into(), detail: String::new(), selected: true },
            ImportChoice { label: "Firefox".into(), detail: String::new(), selected: false },
        ]);
        let outcomes = rig.click("/buttons/run");
        assert_eq!(outcomes, vec![Outcome::Import(vec![0])]);
        assert!(rig.tour.importing());
        // Busy: pressing it again does nothing.
        rig.tour.set_import(ImportState::Busy);
        assert!(rig.tour.message(Msg::Import).is_empty());
        // Nothing checked: nothing to import.
        let mut tour = Tour::new();
        tour.open(4);
        tour.set_sources(vec![ImportChoice {
            label: "Chrome".into(),
            detail: String::new(),
            selected: false,
        }]);
        assert!(tour.message(Msg::Import).is_empty());
        assert_eq!(tour.message(Msg::ImportFile), vec![Outcome::ImportFile]);
    }

    #[test]
    fn widgets_do_not_write_the_config_while_nothing_is_chosen() {
        let mut rig = Rig::new(1);
        rig.build();
        rig.build();
        assert!(rig.tour.take_outcomes().is_empty());
    }
}

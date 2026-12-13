//! Reader view and page translation in the browser: what the address field's two buttons show,
//! their popovers, the per-tab state, and the glue to the page scripts, the translation
//! backends and the hidden engine page. The models and protocols live in `axion-reader` and
//! `axion-translate`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use axion_config::{ReaderTheme, TranslationBackend};
use axion_reader::Look;
use axion_translate::endpoint::EndpointTranslator;
use axion_translate::local::{self, LocalTranslator};
use axion_translate::models::{ModelManager, ModelStore, Phase};
use axion_translate::{Job, Outcome, Translator, helper, lang, page};

use super::screens::popovers::{
    Kind as PopoverKind, ReaderAction, TranslateAction, TranslateContent as Content, TranslatePick as Pick,
};
use super::*;

/// The site setting that remembers Reader view's look.
const READER_KEY: &str = "reader";
use crate::settings::{READER_AUTO_KEY, TRANSLATE_AUTO_KEY};

/// Where translating a tab's page stands.
#[derive(Clone, Debug, PartialEq)]
enum Translating {
    Idle,
    /// Waiting for the models (consent, download).
    Models {
        from: String,
        to: String,
    },
    Running {
        from: String,
        to: String,
        percent: u32,
        done: u32,
        total: u32,
    },
    Translated {
        from: String,
        to: String,
    },
    Failed(String),
}

impl Translating {
    /// Whether text is being (or has been) translated on the page.
    fn is_live(&self) -> bool {
        matches!(self, Translating::Running { .. } | Translating::Translated { .. })
    }

    /// "Show original": back to the page's own text, from anywhere.
    fn show_original(&mut self) {
        *self = Translating::Idle;
    }

    /// The page reported progress: `done` of `total` pieces requested so far. Done with
    /// everything requested so far counts as translated (more follows while it is scrolled).
    fn progress(&mut self, done: u32, total: u32) {
        if let Translating::Running { from, to, percent, done: d, total: t } = self {
            *percent = (done * 100).checked_div(total).map_or(100, |p| p.min(100));
            (*d, *t) = (done.min(total), total);
            if done >= total {
                *self = Translating::Translated { from: from.clone(), to: to.clone() };
            }
        }
    }

    /// The page script says translation started or was restored.
    fn page_state(&mut self, active: bool) {
        if !active {
            *self = Translating::Idle;
        }
    }

    /// A request to translate `from` to `to`: the models are needed first (`needs_models`),
    /// or the page starts at once. Anything unsupported fails with `reason`.
    fn request(&mut self, from: &str, to: &str, needs_models: bool, unsupported: Option<String>) {
        let (from, to) = (from.to_owned(), to.to_owned());
        *self = match (unsupported, needs_models) {
            (Some(reason), _) => Translating::Failed(reason),
            (None, true) => Translating::Models { from, to },
            (None, false) => Translating::Running { from, to, percent: 0, done: 0, total: 0 },
        };
    }

    /// The models arrived: a tab that waited for them starts.
    fn models_ready(&mut self) {
        if let Translating::Models { from, to } = self {
            *self =
                Translating::Running { from: from.clone(), to: to.clone(), percent: 0, done: 0, total: 0 };
        }
    }
}

struct PageTools {
    readable: bool,
    reader_active: bool,
    /// Reader view was tried by itself for this document (the site setting), once.
    reader_auto_tried: bool,
    /// The language pair the user picked in the Translate popover (else the page's language
    /// and the target language).
    pair: Option<(String, String)>,
    /// The site's "always translate" was applied to this document, once.
    translate_auto_tried: bool,
    look: Option<Look>,
    /// The page's language as it said or as guessed (normalised).
    lang: Option<String>,
    translating: Translating,
}

impl Default for PageTools {
    fn default() -> Self {
        Self {
            readable: false,
            reader_active: false,
            reader_auto_tried: false,
            pair: None,
            translate_auto_tried: false,
            look: None,
            lang: None,
            translating: Translating::Idle,
        }
    }
}

pub(super) struct ReadingUi {
    pages: HashMap<ViewId, PageTools>,
    local: LocalTranslator,
    endpoint: Option<EndpointTranslator>,
    endpoint_for: (String, String),
    models: ModelManager,
    /// The hidden page that runs the local engine, and when it last had work.
    helper: Option<ViewId>,
    helper_busy: Instant,
    /// Batches in flight: job tag → (view, batch id).
    jobs: HashMap<u64, (ViewId, u32)>,
    next_tag: u64,
    shown_translate: Option<Option<bool>>,
    /// Reader view was up last frame (its Aa popover closes when it goes).
    reader_was_active: bool,
    last_dark: bool,
    /// Capture aid (`--open=translate-auto`): agrees to the download by itself.
    auto_consent: bool,
    /// The language pair the engine page was last told to warm up for.
    prewarmed: Option<(String, String)>,
    /// Capture aid (`--open=reader-translate`): the Translate popover opens once Reader view is
    /// up and its language is known.
    open_translate_in_reader: bool,
}

impl ReadingUi {
    /// `view` moves to another window (`to`): its reader and translation tools go with it.
    pub(super) fn move_view(&mut self, view: ViewId, to: &mut Self) {
        if let Some(tools) = self.pages.remove(&view) {
            to.pages.insert(view, tools);
        }
    }

    /// A window's reader and translation state over the process's model store (see
    /// `Process::translation_models`; its engine page is served by the process).
    pub fn build(store: ModelStore, config: &Config) -> Self {
        Self {
            pages: HashMap::new(),
            local: LocalTranslator::new(),
            endpoint: EndpointTranslator::new(&config.translation),
            endpoint_for: (
                config.translation.endpoint_url.clone(),
                config.translation.endpoint_api_key.clone(),
            ),
            models: ModelManager::new(store, config.translation.clone()),
            helper: None,
            helper_busy: Instant::now(),
            jobs: HashMap::new(),
            next_tag: 1,
            shown_translate: None,
            reader_was_active: false,
            last_dark: false,
            auto_consent: false,
            prewarmed: None,
            open_translate_in_reader: false,
        }
    }
}

/// `line_height` one step further, kept within the Aa menu's range and on the step grid.
fn step_spacing(line_height: f32, delta: f32, r: &axion_config::Reader) -> f32 {
    let v = (line_height + delta).clamp(r.min_line_height, r.max_line_height);
    (v * 100.0).round() / 100.0
}

/// A site's "always translate" setting (`de>en`) as language codes.
fn parse_pair(value: &str) -> Option<(String, String)> {
    let (from, to) = value.split_once('>')?;
    (!from.is_empty() && !to.is_empty() && from != to).then(|| (from.to_owned(), to.to_owned()))
}

/// The host a site setting is kept under.
fn site_of(url: &str) -> Option<String> {
    if url.starts_with("file://") {
        return Some("file".to_owned());
    }
    let host = crate::url::display_host(url);
    (url.starts_with("http://") || url.starts_with("https://")).then_some(host).filter(|h| !h.is_empty())
}

/// Whether `host` is one of `sites` or a subdomain of one.
fn site_listed(sites: &[String], host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    sites.iter().any(|s| {
        let s = s.trim().to_ascii_lowercase();
        !s.is_empty() && (host == s || host.ends_with(&format!(".{s}")))
    })
}

impl Browser {
    // ---- messages from pages ----

    /// A console message that belongs to Reader view or translation. Returns whether it did.
    pub(super) fn reading_message(&mut self, view: ViewId, message: &str) -> bool {
        if message.starts_with(axion_reader::MARKER) {
            match axion_reader::parse(message) {
                Some(axion_reader::Message::Probe { readable, active }) => {
                    let tools = self.reading.pages.entry(view).or_default();
                    tools.readable = readable;
                    tools.reader_active = active;
                    let try_auto = readable && !active && !tools.reader_auto_tried;
                    if try_auto {
                        tools.reader_auto_tried = true;
                        self.reader_auto_enter(view);
                    }
                }
                Some(axion_reader::Message::State { active }) => {
                    self.reading.pages.entry(view).or_default().reader_active = active;
                    if !active {
                        self.close_popover(PopoverKind::Reader);
                    }
                    // The page's text is another document now: the language is looked at again
                    // (translation works in Reader view as on the page).
                    self.engine.run_script(view, page::report_script(), false);
                }
                None => {}
            }
            return true;
        }
        if message.starts_with(page::MARKER) {
            if let Some(message) = page::parse(message) {
                self.translate_page_message(view, message);
            }
            return true;
        }
        if message.starts_with(local::MARKER) {
            if self.reading.helper == Some(view)
                && let Some(message) = local::parse(message)
            {
                self.reading.local.on_message(message);
            }
            return true;
        }
        false
    }

    fn translate_page_message(&mut self, view: ViewId, message: page::Message) {
        match message {
            page::Message::Lang { lang, .. } => {
                let tools = self.reading.pages.entry(view).or_default();
                tools.lang = lang::normalize(&lang);
                self.translate_auto_start(view);
                if self.reading.pages.get(&view).is_some_and(|t| t.reader_active && t.lang.is_some())
                    && std::mem::take(&mut self.reading.open_translate_in_reader)
                {
                    self.close_popups();
                    self.open_translate_popover();
                }
            }
            page::Message::Batch { id, texts } => {
                // A translated page goes on asking while it is scrolled (and when it changes).
                let Some(Translating::Running { from, to, .. } | Translating::Translated { from, to }) =
                    self.reading.pages.get(&view).map(|t| t.translating.clone())
                else {
                    // Only the tab being translated may feed the engine.
                    tracing::debug!(?view, "ignoring text from a tab that isn't being translated");
                    return;
                };
                tracing::debug!(?view, batch = id, pieces = texts.len(), "translation batch");
                let tag = self.reading.next_tag;
                self.reading.next_tag += 1;
                self.reading.jobs.insert(tag, (view, id));
                self.reading.helper_busy = Instant::now();
                let job = Job { tag, from, to, texts };
                self.translator().submit(job);
            }
            page::Message::Progress { done, total } => {
                let Some(tools) = self.reading.pages.get_mut(&view) else { return };
                tools.translating.progress(done, total);
            }
            page::Message::Log { what, ms, n } => {
                tracing::info!(?view, ms, ?n, "translation timing: {what}");
            }
            page::Message::State { active } => {
                if let Some(tools) = self.reading.pages.get_mut(&view) {
                    tools.translating.page_state(active);
                }
            }
        }
    }

    /// The backend the settings choose (the endpoint when it is chosen and configured).
    fn translator(&mut self) -> &mut dyn Translator {
        let t = &self.config.translation;
        let wanted = (t.endpoint_url.clone(), t.endpoint_api_key.clone());
        if self.reading.endpoint_for != wanted {
            self.reading.endpoint = EndpointTranslator::new(t);
            self.reading.endpoint_for = wanted;
        }
        if self.config.translation.backend == TranslationBackend::Endpoint
            && let Some(endpoint) = &mut self.reading.endpoint
        {
            return endpoint;
        }
        &mut self.reading.local
    }

    fn uses_endpoint(&self) -> bool {
        self.config.translation.backend == TranslationBackend::Endpoint && self.reading.endpoint.is_some()
    }

    /// The tab was navigated to a new document: what was known about the old one is gone.
    pub(super) fn reading_navigated(&mut self, view: ViewId) {
        if let Some(tools) = self.reading.pages.get_mut(&view) {
            *tools = PageTools::default();
        }
        self.reading.jobs.retain(|_, (v, _)| *v != view);
        if self.active_view() == Some(view) {
            self.close_popovers();
        }
    }

    pub(super) fn reading_view_closed(&mut self, view: ViewId) {
        if self.reading.helper == Some(view) {
            self.reading.helper = None;
            self.reading.local.helper_lost();
        }
        self.reading.pages.remove(&view);
        self.reading.jobs.retain(|_, (v, _)| *v != view);
    }

    // ---- Reader view ----

    fn reader_site(&self) -> Option<String> {
        self.tabs.active().and_then(|t| site_of(&t.url))
    }

    /// The look for `site`: its own when remembered, else the settings'. And whether it is the
    /// site's own.
    fn reader_look(&self, site: Option<&str>) -> (Look, bool) {
        let global = Look::from_config(&self.config.reader);
        if !self.config.reader.remember_per_site {
            return (global, false);
        }
        let own = site.and_then(|site| {
            let store = self.store.as_ref()?;
            let rows = store.site_settings(READER_KEY).ok()?;
            let (_, value) = rows.into_iter().find(|(host, _)| host == site)?;
            Look::decode(&value)
        });
        (own.unwrap_or(global), self.config.reader.remember_per_site && self.store.is_some())
    }

    fn reader_enabled_here(&self) -> bool {
        self.config.reader.button && !self.is_locked() && !self.playlist_open()
    }

    pub(super) fn toggle_reader(&mut self) {
        let Some(view) = self.active_view() else { return };
        let tools = self.reading.pages.entry(view).or_default();
        if tools.reader_active {
            self.translate_stop_for_reader(view);
            self.engine.run_script(view, axion_reader::exit_script(), false);
            self.close_popover(PopoverKind::Reader);
        } else if tools.readable {
            let site = find_tab(&self.tabs, &self.parked, view).and_then(|t| site_of(&t.url));
            self.reader_enter(view, site.as_deref());
        }
    }

    /// The extras the page shows: the reading time (its words translated) and the progress line.
    fn reader_extras(&self) -> axion_reader::Extras {
        axion_reader::Extras::from_config(&self.config.reader, tr("{n} min read"))
    }

    /// Swaps `view`'s page for its article, in the look of `site`.
    fn reader_enter(&mut self, view: ViewId, site: Option<&str>) {
        self.translate_stop_for_reader(view);
        let (look, _) = self.reader_look(site);
        let script = axion_reader::enter_script(&look, self.dark, &self.reader_extras());
        self.engine.run_script(view, &script, false);
        if let Some(tools) = self.reading.pages.get_mut(&view) {
            tools.look = Some(look);
        }
    }

    /// Translation is put back to the original before the page's document changes, so the
    /// reader (or the page) starts from untranslated text.
    fn translate_stop_for_reader(&mut self, view: ViewId) {
        if self.reading.pages.get(&view).is_some_and(|t| t.translating.is_live()) {
            self.translate_show_original(view);
        }
    }

    /// Whether the site (a host) opens Reader view by itself.
    fn reader_auto_for(&self, site: &str) -> bool {
        let Some(store) = self.store.as_ref() else { return false };
        store
            .site_settings(READER_AUTO_KEY)
            .map(|rows| rows.iter().any(|(host, v)| host == site && v == "1"))
            .unwrap_or(false)
    }

    /// A page was found readable: opens Reader view when its site asks for it.
    fn reader_auto_enter(&mut self, view: ViewId) {
        if !self.reader_enabled_here() {
            return;
        }
        let Some(site) = find_tab(&self.tabs, &self.parked, view).and_then(|t| site_of(&t.url)) else {
            return;
        };
        if self.reader_auto_for(&site) {
            self.reader_enter(view, Some(&site));
        }
    }

    /// The popover's "Show Reader automatically" for the active site (`None`: no site or no
    /// store to remember it in).
    pub(in crate::browser) fn reader_auto_site(&self) -> Option<bool> {
        let site = self.reader_site()?;
        self.store.as_ref()?;
        Some(self.reader_auto_for(&site))
    }

    /// The page menu's Reader row: enters Reader view, or leaves it again.
    pub(super) fn reader_menu_toggle(&mut self) {
        self.close_popups();
        self.toggle_reader();
    }

    /// Whether the page menu offers Reader view for the active tab: `None` when it doesn't
    /// (dimmed row), else `Some(active)`.
    pub(super) fn reader_state(&self) -> Option<bool> {
        let view = self.active_view().filter(|_| !self.is_locked())?;
        let tools = self.reading.pages.get(&view)?;
        (self.reader_enabled_here() && (tools.readable || tools.reader_active)).then_some(tools.reader_active)
    }

    /// Capture aid (`--open=translate-auto`): translates, agreeing to any download.
    pub(super) fn capture_translate_auto(&mut self) {
        self.reading.auto_consent = true;
        self.translate_page_action();
    }

    /// Capture aid (`--open=reader-translate`): Reader view, then its Translate popover.
    pub(super) fn capture_reader_translate(&mut self) {
        self.reading.open_translate_in_reader = true;
        self.toggle_reader();
    }

    /// Capture aid (`--open=reader-popover`): Reader view, with its Aa menu open.
    pub(super) fn capture_reader_popover(&mut self) {
        let Some(view) = self.active_view() else { return };
        if !self.reading.pages.get(&view).is_some_and(|t| t.reader_active) {
            self.toggle_reader();
        }
        self.close_popups();
        self.open_reader_popover();
    }

    pub(super) fn open_reader_popover(&mut self) {
        if self.active_view().is_some() {
            self.open_popover(PopoverKind::Reader);
        }
    }

    /// The look the Reader popover shows for `view`, and whether it is the site's own.
    pub(in crate::browser) fn reader_popover_look(&self, view: ViewId) -> (Look, bool) {
        let site = self.reader_site();
        let (stored, per_site) = self.reader_look(site.as_deref());
        (self.reading.pages.get(&view).and_then(|t| t.look).unwrap_or(stored), per_site)
    }

    pub(super) fn reader_popover_action(&mut self, action: ReaderAction) {
        let Some(view) = self.active_view() else { return };
        if action == ReaderAction::Exit {
            self.toggle_reader();
            return;
        }
        let r = self.config.reader.clone();
        let site = self.reader_site();
        let (stored, per_site) = self.reader_look(site.as_deref());
        let mut look = self.reading.pages.get(&view).and_then(|t| t.look).unwrap_or(stored);
        match action {
            ReaderAction::SmallerText => look.size = (look.size - r.font_step).max(r.min_font_size),
            ReaderAction::LargerText => look.size = (look.size + r.font_step).min(r.max_font_size),
            ReaderAction::LessSpacing => {
                look.line_height = step_spacing(look.line_height, -r.line_height_step, &r);
            }
            ReaderAction::MoreSpacing => {
                look.line_height = step_spacing(look.line_height, r.line_height_step, &r);
            }
            ReaderAction::Width(i) => look.width = r.width_presets[i.min(2)],
            ReaderAction::Font(font) => look.font = font,
            ReaderAction::Theme(theme) => look.theme = theme,
            ReaderAction::AutoSite(on) => {
                if let (Some(store), Some(site)) = (self.store.as_ref(), &site)
                    && let Err(e) = store.set_site_setting(site, READER_AUTO_KEY, on.then_some("1"))
                {
                    tracing::warn!("remembering Reader for the site failed: {e}");
                }
                self.kit.invalidate();
                return;
            }
            ReaderAction::Exit => {}
        }
        if let Some(tools) = self.reading.pages.get_mut(&view) {
            tools.look = Some(look);
        }
        // Remembered for the site, else for every site (the settings).
        match (per_site, self.store.as_ref(), &site) {
            (true, Some(store), Some(site)) => {
                if let Err(e) = store.set_site_setting(site, READER_KEY, Some(&look.encode())) {
                    tracing::warn!("remembering the Reader look failed: {e}");
                }
            }
            _ => {
                let r = &mut self.config.reader;
                (r.font, r.font_size, r.line_height, r.width, r.theme) =
                    (look.font, look.size, look.line_height, look.width, look.theme);
                self.config_dirty_since.get_or_insert(Instant::now());
            }
        }
        let script = axion_reader::apply_script(&look, self.dark, &self.reader_extras());
        self.engine.run_script(view, &script, false);
        self.kit.invalidate();
    }

    // ---- translation ----

    /// The language pages are translated into.
    fn translate_target(&self) -> String {
        lang::normalize(&self.config.translation.target_language)
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| axion_i18n::language().translation_code().to_owned())
    }

    /// Whether `tab` is worth offering a translation: its language differs from the target and
    /// the backend can translate it.
    fn translation_offered(&self, view: ViewId, url: &str) -> Option<(String, String)> {
        let t = &self.config.translation;
        let (from, to) = self.translate_pair(view)?;
        let host = site_of(url)?;
        let can = if self.uses_endpoint() { from != to } else { lang::route(&from, &to).is_some() };
        let known = t.known_languages.iter().filter_map(|l| lang::normalize(l)).any(|l| l == from);
        (t.offer && can && !known && !site_listed(&t.never_sites, &host)).then_some((from, to))
    }

    /// The pair `view` would be translated by: the user's pick, else the page's language into
    /// the target language.
    fn translate_pair(&self, view: ViewId) -> Option<(String, String)> {
        let tools = self.reading.pages.get(&view)?;
        if let Some(pair) = &tools.pair {
            return Some(pair.clone());
        }
        Some((tools.lang.clone()?, self.translate_target()))
    }

    /// The site's "always translate" pair.
    fn translate_auto_for(&self, site: &str) -> Option<(String, String)> {
        let store = self.store.as_ref()?;
        let rows = store.site_settings(TRANSLATE_AUTO_KEY).ok()?;
        rows.into_iter().find(|(host, _)| host == site).and_then(|(_, v)| parse_pair(&v))
    }

    /// The page's language is known: translates by itself when the site is set to (and nothing
    /// has to be downloaded first).
    fn translate_auto_start(&mut self, view: ViewId) {
        let Some(tools) = self.reading.pages.get_mut(&view) else { return };
        if tools.translate_auto_tried || tools.translating != Translating::Idle {
            return;
        }
        let Some(lang) = tools.lang.clone() else { return };
        let Some(site) = find_tab(&self.tabs, &self.parked, view).and_then(|t| site_of(&t.url)) else {
            return;
        };
        let Some((from, to)) = self.translate_auto_for(&site) else { return };
        let ready = self.uses_endpoint() || self.reading.models.store().ready(&from, &to);
        let Some(tools) = self.reading.pages.get_mut(&view) else { return };
        if from != lang || !ready {
            return;
        }
        tools.translate_auto_tried = true;
        tools.pair = Some((from, to));
        self.translate_start(view);
    }

    fn language_name(code: &str) -> String {
        lang::english_name(code).map_or_else(|| code.to_owned(), |n| tr(n).to_owned())
    }

    pub(in crate::browser) fn translate_content(&self, view: ViewId) -> Option<Content> {
        let tools = self.reading.pages.get(&view)?;
        let name = |c: &String| Self::language_name(c);
        Some(match &tools.translating {
            Translating::Idle => {
                let (from, to) = self.translate_pair(view)?;
                Content::Offer {
                    from: name(&from),
                    to: name(&to),
                    pick: self.translate_pick(view, &from, &to),
                }
            }
            Translating::Models { from, to } => match self.reading.models.phase() {
                Phase::Idle | Phase::Planning | Phase::Ready => Content::Planning,
                Phase::NeedsConsent { bytes } => Content::Consent { from: name(from), to: name(to), bytes },
                Phase::Downloading { done, total } => Content::Downloading { done, total },
                Phase::Failed(reason) => Content::Failed { reason },
            },
            Translating::Running { from, percent, done, total, .. } => {
                Content::Translating { from: name(from), percent: *percent, done: *done, total: *total }
            }
            Translating::Translated { from, to } => Content::Translated {
                from: name(from),
                to: name(to),
                pick: self.translate_pick(view, from, to),
            },
            Translating::Failed(reason) => Content::Failed { reason: reason.clone() },
        })
    }

    /// The picker's state for `from` → `to` on the active tab's site.
    fn translate_pick(&self, view: ViewId, from: &str, to: &str) -> Pick {
        let index = |code: &str| lang::LANGUAGES.iter().position(|(c, _)| *c == code).unwrap_or(0);
        let always = find_tab(&self.tabs, &self.parked, view)
            .and_then(|t| site_of(&t.url))
            .filter(|_| self.store.is_some())
            .map(|site| self.translate_auto_for(&site).is_some_and(|(f, t)| f == from && t == to));
        Pick { from: index(from), to: index(to), always }
    }

    pub(in crate::browser) fn translate_button_clicked(&mut self) {
        if self.popover_open(PopoverKind::Translate) {
            self.close_popover(PopoverKind::Translate);
        } else {
            self.close_popups();
            self.open_translate_popover();
        }
    }

    fn open_translate_popover(&mut self) {
        let Some(view) = self.active_view() else { return };
        if self.translate_content(view).is_some() {
            self.open_popover(PopoverKind::Translate);
        }
    }

    /// The keymap's `translate_page`: translates, or shows the original again.
    pub(super) fn translate_page_action(&mut self) {
        let Some(view) = self.active_view() else { return };
        let translated = matches!(
            self.reading.pages.get(&view).map(|t| &t.translating),
            Some(Translating::Running { .. } | Translating::Translated { .. })
        );
        if translated {
            self.translate_show_original(view);
            return;
        }
        let known_language = self.reading.pages.get(&view).is_some_and(|t| t.lang.is_some());
        if !known_language {
            return;
        }
        self.translate_start(view);
        self.close_popups();
        self.open_translate_popover();
    }

    fn translate_start(&mut self, view: ViewId) {
        let Some(url) = find_tab(&self.tabs, &self.parked, view).map(|t| t.url.clone()) else { return };
        let Some((from, to)) = self.translate_pair(view) else { return };
        tracing::info!(%from, %to, ?view, "translation requested");
        let supported = if self.uses_endpoint() { from != to } else { lang::route(&from, &to).is_some() };
        let _ = url;
        let endpoint_ready = self.uses_endpoint();
        let wants_endpoint = self.config.translation.backend == TranslationBackend::Endpoint;
        let Some(tools) = self.reading.pages.get_mut(&view) else { return };
        let unsupported = if !supported {
            Some(tr("This language isn’t available.").to_owned())
        } else if wants_endpoint && !endpoint_ready {
            Some(
                tr("No translation server is set up. Set translation.endpoint_url in the settings file.")
                    .to_owned(),
            )
        } else {
            None
        };
        tools.translating.request(&from, &to, !endpoint_ready, unsupported);
        match &tools.translating {
            Translating::Running { .. } => {
                let script = page::start_script(&self.config.translation, &to);
                self.engine.run_script(view, &script, false);
            }
            Translating::Models { .. } => {
                self.reading.models.set_settings(self.config.translation.clone());
                self.reading.models.request(&from, &to);
            }
            _ => {}
        }
    }

    fn translate_show_original(&mut self, view: ViewId) {
        self.engine.run_script(view, page::stop_script(), false);
        self.reading.jobs.retain(|_, (v, _)| *v != view);
        if let Some(tools) = self.reading.pages.get_mut(&view) {
            tools.translating.show_original();
        }
    }

    /// Picks a language of the pair; a translation under way starts over with the new pair.
    fn translate_pick_language(&mut self, view: ViewId, from: Option<usize>, to: Option<usize>) {
        let Some((cur_from, cur_to)) = self.translate_pair(view) else { return };
        let code = |i: usize| lang::LANGUAGES.get(i).map(|(c, _)| (*c).to_owned());
        let from = from.and_then(code).unwrap_or(cur_from);
        let to = to.and_then(code).unwrap_or(cur_to);
        let live = self.reading.pages.get(&view).is_some_and(|t| t.translating.is_live());
        if live {
            self.translate_show_original(view);
        }
        if let Some(tools) = self.reading.pages.get_mut(&view) {
            tools.pair = Some((from, to));
            if matches!(tools.translating, Translating::Failed(_)) {
                tools.translating.show_original();
            }
        }
        if live {
            self.translate_start(view);
        }
    }

    pub(super) fn translate_popover_action(&mut self, action: TranslateAction) {
        let Some(view) = self.active_view() else { return };
        match action {
            TranslateAction::Translate => self.translate_start(view),
            TranslateAction::PickFrom(i) => self.translate_pick_language(view, Some(i), None),
            TranslateAction::PickTo(i) => self.translate_pick_language(view, None, Some(i)),
            TranslateAction::AlwaysThisSite(on) => {
                let site = self.tabs.active().and_then(|t| site_of(&t.url));
                let pair = self.translate_pair(view);
                if let (Some(store), Some(site), Some((from, to))) = (self.store.as_ref(), site, pair) {
                    let value = format!("{from}>{to}");
                    if let Err(e) =
                        store.set_site_setting(&site, TRANSLATE_AUTO_KEY, on.then_some(value.as_str()))
                    {
                        tracing::warn!("remembering the translation for the site failed: {e}");
                    }
                }
            }
            TranslateAction::Download => self.reading.models.consent(),
            TranslateAction::Cancel => {
                self.reading.models.cancel();
                if let Some(tools) = self.reading.pages.get_mut(&view)
                    && matches!(tools.translating, Translating::Models { .. })
                {
                    tools.translating.show_original();
                }
                self.close_popover(PopoverKind::Translate);
                return;
            }
            TranslateAction::ShowOriginal => self.translate_show_original(view),
            TranslateAction::NeverThisSite => {
                if let Some(host) = self.tabs.active().and_then(|t| site_of(&t.url)) {
                    if !site_listed(&self.config.translation.never_sites, &host) {
                        self.config.translation.never_sites.push(host);
                        self.config_dirty_since.get_or_insert(Instant::now());
                    }
                    self.translate_show_original(view);
                    self.close_popover(PopoverKind::Translate);
                }
                return;
            }
            TranslateAction::OpenSettings => {
                self.close_popover(PopoverKind::Translate);
                self.open_settings_at(Category::Reading);
                return;
            }
        }
        self.kit.invalidate();
    }

    /// Removes the downloaded translation models (Settings).
    pub(super) fn remove_translation_models(&mut self) {
        self.reading.models.cancel();
        if let Err(e) = self.reading.models.store().remove_all() {
            tracing::warn!("removing the translation models failed: {e}");
        }
        for tools in self.reading.pages.values_mut() {
            if matches!(tools.translating, Translating::Models { .. }) {
                tools.translating = Translating::Idle;
            }
        }
    }

    // ---- every frame ----

    /// Keeps the buttons, popovers, backends and the engine page in step (called every frame).
    pub(super) fn update_reading(&mut self) {
        // Pages that are gone.
        if self.reading.pages.len() > 64 {
            let tabs: Vec<ViewId> = self.tabs.all().iter().chain(self.parked.all()).map(|t| t.view).collect();
            self.reading.pages.retain(|v, _| tabs.contains(v));
        }
        let active = self.active_view().filter(|_| !self.is_locked());

        // Reader view follows the chrome's colours while its theme is Auto.
        if self.reading.last_dark != self.dark {
            self.reading.last_dark = self.dark;
            for (view, tools) in &self.reading.pages {
                if let (true, Some(look)) = (tools.reader_active, tools.look)
                    && look.theme == ReaderTheme::Auto
                {
                    let script = axion_reader::apply_script(&look, self.dark, &self.reader_extras());
                    self.engine.run_script(*view, &script, false);
                }
            }
        }

        // Leaving Reader view (or a page without an article) closes its Aa popover.
        let reader_active = self.reader_state() == Some(true);
        if self.reading.reader_was_active && !reader_active {
            self.close_popover(PopoverKind::Reader);
        }
        self.reading.reader_was_active = reader_active;

        // Translation: models, backends, results.
        self.update_translation(active);

        // The Translate button and its popover.
        let translate_state = active.and_then(|view| {
            let tab = find_tab(&self.tabs, &self.parked, view)?;
            let tools = self.reading.pages.get(&view)?;
            let busy = tools.translating != Translating::Idle;
            let offered = self.translation_offered(view, &tab.url).is_some();
            (busy || offered).then_some(matches!(
                tools.translating,
                Translating::Running { .. } | Translating::Translated { .. }
            ))
        });
        if Some(translate_state) != self.reading.shown_translate {
            self.reading.shown_translate = Some(translate_state);
            self.toolbar_ui.translate = translate_state;
            if translate_state.is_none() {
                self.close_popover(PopoverKind::Translate);
            }
        }
    }

    fn update_translation(&mut self, active: Option<ViewId>) {
        // Models that arrived start the waiting tabs.
        if matches!(self.reading.models.phase(), Phase::Ready) {
            let waiting: Vec<(ViewId, String, String)> = self
                .reading
                .pages
                .iter()
                .filter_map(|(v, t)| match &t.translating {
                    Translating::Models { from, to } => Some((*v, from.clone(), to.clone())),
                    _ => None,
                })
                .collect();
            for (view, from, to) in waiting {
                if self.reading.models.store().ready(&from, &to) {
                    if let Some(tools) = self.reading.pages.get_mut(&view) {
                        tools.translating.models_ready();
                    }
                    let _ = from;
                    let script = page::start_script(&self.config.translation, &to);
                    self.engine.run_script(view, &script, false);
                }
            }
        } else if let Phase::Failed(reason) = self.reading.models.phase() {
            for tools in self.reading.pages.values_mut() {
                if matches!(tools.translating, Translating::Models { .. }) {
                    tools.translating = Translating::Failed(reason.clone());
                }
            }
        }
        // Warm the engine up while the offer is showing: start it and load the model, so
        // the first translation doesn't wait for them.
        self.reading.local.set_workers(self.config.translation.engine_workers);
        if self.config.translation.prewarm
            && !self.uses_endpoint()
            && let Some(view) = active
            && let Some(url) = find_tab(&self.tabs, &self.parked, view).map(|t| t.url.clone())
            && let Some((from, to)) = self.translation_offered(view, &url)
            && self.reading.prewarmed.as_ref() != Some(&(from.clone(), to.clone()))
            && self.reading.models.store().ready(&from, &to)
        {
            tracing::info!(%from, %to, "warming the translation engine up");
            self.reading.local.prewarm(&from, &to);
            self.reading.prewarmed = Some((from, to));
        }
        if self.reading.auto_consent && matches!(self.reading.models.phase(), Phase::NeedsConsent { .. }) {
            self.reading.models.consent();
        }

        // The engine page lives while there is work, and a while after.
        if self.reading.local.wants_helper() {
            self.reading.helper_busy = Instant::now();
            if self.reading.helper.is_none() && !self.uses_endpoint() {
                let size = ViewSize { logical: Vec2::new(64.0, 64.0), scale: self.scale() };
                match self.engine.create_view(helper::URL, size, false) {
                    Ok(view) => {
                        self.engine.set_audio_muted(view, true);
                        self.reading.helper = Some(view);
                    }
                    Err(e) => tracing::error!("starting the translation engine failed: {e:#}"),
                }
            }
        }
        if let Some(helper) = self.reading.helper {
            for script in self.reading.local.take_scripts() {
                self.engine.run_script(helper, &script, false);
            }
            let idle = Duration::from_secs(u64::from(self.config.translation.engine_idle_seconds.max(1)));
            if !self.reading.local.wants_helper() && self.reading.helper_busy.elapsed() > idle {
                self.engine.close_view(helper);
                self.reading.helper = None;
                self.reading.prewarmed = None;
                self.reading.local.helper_lost();
            }
        }

        // Answers.
        let outcomes = {
            let mut all = self.reading.local.poll();
            if let Some(endpoint) = &mut self.reading.endpoint {
                all.extend(endpoint.poll());
            }
            all
        };
        for outcome in outcomes {
            let Some((view, batch)) = self.reading.jobs.remove(&outcome.tag()) else { continue };
            match outcome {
                Outcome::Done { texts, .. } => {
                    self.engine.run_script(view, &page::apply_script(batch, &texts), false);
                }
                Outcome::Failed { reason, .. } => {
                    tracing::warn!(%reason, "translation failed");
                    self.engine.run_script(view, &page::fail_script(batch), false);
                    self.engine.run_script(view, page::stop_script(), false);
                    self.reading.jobs.retain(|_, (v, _)| *v != view);
                    if let Some(tools) = self.reading.pages.get_mut(&view) {
                        tools.translating = Translating::Failed(reason);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> Translating {
        let mut t = Translating::Idle;
        t.request("de", "en", false, None);
        t
    }

    #[test]
    fn translating_goes_idle_running_translated_and_back() {
        let mut t = running();
        assert!(matches!(t, Translating::Running { percent: 0, .. }));
        assert!(t.is_live());
        t.progress(2, 4);
        assert!(matches!(t, Translating::Running { percent: 50, done: 2, total: 4, .. }));
        t.progress(4, 4);
        assert_eq!(t, Translating::Translated { from: "de".into(), to: "en".into() });
        // Scrolling asks for more: progress after Translated changes nothing by itself.
        t.progress(5, 9);
        assert!(matches!(t, Translating::Translated { .. }));
        t.show_original();
        assert_eq!(t, Translating::Idle);
        assert!(!t.is_live());
    }

    #[test]
    fn show_original_works_from_every_state() {
        for mut t in [
            running(),
            Translating::Models { from: "de".into(), to: "en".into() },
            Translating::Failed("x".into()),
            Translating::Translated { from: "de".into(), to: "en".into() },
        ] {
            t.show_original();
            assert_eq!(t, Translating::Idle);
        }
    }

    #[test]
    fn models_gate_the_start_and_failures_stick() {
        let mut t = Translating::Idle;
        t.request("fr", "en", true, None);
        assert_eq!(t, Translating::Models { from: "fr".into(), to: "en".into() });
        t.models_ready();
        assert!(matches!(t, Translating::Running { .. }));
        t.request("xx", "en", false, Some("no".into()));
        assert_eq!(t, Translating::Failed("no".into()));
        // Progress and models arriving don't revive a failure.
        t.progress(1, 1);
        t.models_ready();
        assert_eq!(t, Translating::Failed("no".into()));
        // The page restored its text by itself.
        let mut t = running();
        t.page_state(true);
        assert!(t.is_live());
        t.page_state(false);
        assert_eq!(t, Translating::Idle);
    }

    #[test]
    fn site_pairs_parse() {
        assert_eq!(parse_pair("de>en"), Some(("de".into(), "en".into())));
        assert_eq!(parse_pair("de>de"), None);
        assert_eq!(parse_pair("de"), None);
        assert_eq!(parse_pair(">en"), None);
    }

    #[test]
    fn line_spacing_steps_stay_in_range() {
        let r = axion_config::Reader::default();
        assert_eq!(step_spacing(1.6, 0.1, &r), 1.7);
        assert_eq!(step_spacing(1.3, -0.1, &r), 1.3);
        assert_eq!(step_spacing(2.0, 0.1, &r), 2.0);
        assert_eq!(step_spacing(1.35, 0.1, &r), 1.45);
    }
}

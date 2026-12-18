//! Logins in web pages for the Apple apps: the desktop's autofill rules (`axion-vault`'s form
//! parser, submission judge and offer planner, ported from Chromium's password manager) as one
//! state machine the Swift side feeds with the page script's messages and asks what to show.
//!
//! The page script runs in an isolated `WKContentWorld` of the top frame only and reports
//! through a message handler the page cannot see ([`LoginAutofill::page_script`]). Nothing in
//! a message is trusted beyond "the user may be offered something": the site a login may be
//! filled into is decided from the tab's own URL, which the app passes in (never one the page
//! claims), and a password only travels as a fill script, built after the user picked a login.
//! Lists and actions never carry passwords. The machine keeps submitted credentials in wiped
//! memory until the user answers "Save Password?".

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axion_vault::autofill::{self, NewPasswordFields, PageEvent, Submission, Targets};
use axion_vault::formparse::FormKind;
use axion_vault::submission::{self, Candidate, Plan, Signals, Stored, Verdict};
use axion_vault::{ItemData, Login, Vault, site};
use zeroize::Zeroizing;

use crate::lock;
use crate::passwords::{PasswordEntryRecord, PasswordVault, PasswordsError};

/// How many saved logins one offer shows (the desktop's prompt shows the same).
const OFFERED_LOGINS: usize = 3;

/// The `passwords.*` settings the machine follows, read by the app from the core's settings.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct AutofillSettings {
    /// `passwords.autofill`: offer saved logins (and strong passwords) in sign-in forms.
    pub autofill: bool,
    /// `passwords.offer_to_save`: ask to save a login that worked.
    pub offer_to_save: bool,
    /// `passwords.two_step_memory_seconds`
    pub two_step_memory_seconds: f64,
    /// `passwords.decline_memory_seconds`
    pub decline_memory_seconds: f64,
    /// `passwords.fill_recent_seconds`
    pub fill_recent_seconds: f64,
    /// `passwords.login_check_seconds`
    pub login_check_seconds: f64,
    /// `passwords.generator_length`
    pub generator_length: u32,
    /// `passwords.generator_symbols`
    pub generator_symbols: bool,
}

impl Default for AutofillSettings {
    fn default() -> Self {
        let p = axion_config::Config::default().passwords;
        Self {
            autofill: p.autofill,
            offer_to_save: p.offer_to_save,
            two_step_memory_seconds: f64::from(p.two_step_memory_seconds),
            decline_memory_seconds: f64::from(p.decline_memory_seconds),
            fill_recent_seconds: f64::from(p.fill_recent_seconds),
            login_check_seconds: f64::from(p.login_check_seconds),
            generator_length: p.generator_length,
            generator_symbols: p.generator_symbols,
        }
    }
}

/// The settings with the core's defaults (for an app that has not read its settings yet).
#[uniffi::export]
pub fn default_autofill_settings() -> AutofillSettings {
    AutofillSettings::default()
}

fn seconds(value: f64) -> Duration {
    if value.is_finite() && value > 0.0 { Duration::from_secs_f64(value) } else { Duration::ZERO }
}

/// The two kinds of sign-in step an offer is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum AutofillStep {
    /// A user-name-only first step.
    Identifier,
    /// A form with a password.
    Password,
}

/// What the app should show or hide for a tab (`view` is the app's id for the tab).
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum AutofillAction {
    /// Saved logins of this site to pick from (the vault is unlocked).
    OfferLogins { view: String, step: AutofillStep, logins: Vec<PasswordEntryRecord> },
    /// A sign-in form while the vault is locked: a key button that unlocks, then offers.
    OfferUnlock { view: String, step: AutofillStep },
    /// A form with a new password: offer to fill a strong one
    /// ([`LoginAutofill::strong_password_script`]).
    SuggestPassword { view: String },
    /// "Save Password?" / "Update Password?" for a login that worked. The password stays in
    /// the machine until [`LoginAutofill::accept_save`].
    OfferSave { view: String, host: String, username: String, update: bool },
    /// Remove the fill offer (logins, unlock button, suggestion) of this tab.
    HideFill { view: String },
}

/// What accepting "Save Password?" did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SaveOutcome {
    Added,
    Updated,
    /// The vault had exactly this login already.
    Unchanged,
    /// There was nothing waiting to be saved.
    Nothing,
}

/// A page's identity for "did the tab navigate": its address without the fragment.
fn page_key(url: &str) -> String {
    url.split('#').next().unwrap_or(url).to_owned()
}

/// Only web pages take part: no `file:`, `about:` or `data:` documents.
fn web_page(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
}

/// What the page script last told us about a tab's sign-in form, and what was done about it.
/// All reset when the tab navigates.
#[derive(Default)]
struct ViewForm {
    page: String,
    targets: Targets,
    step: Option<AutofillStep>,
    /// Steps an offer was shown for: a re-detected form never shows it again by itself.
    offered: HashSet<AutofillStep>,
    /// Steps the user filled, typed into, or dismissed: not offered again at all.
    dismissed: HashSet<AutofillStep>,
    /// The new-password fields of a sign-up or change form.
    new_password: Option<NewPasswordFields>,
    /// A strong password was suggested (or refused) on this page.
    suggested: bool,
}

/// A submit waiting for the page to show whether the login worked: nothing is offered before
/// [`submission::judge`] says it did, so a wrong password is never offered.
struct Provisional {
    view: String,
    url: String,
    seq: u32,
    kind: FormKind,
    username: String,
    password: Zeroizing<String>,
    old_password: Option<Zeroizing<String>>,
    at: Instant,
    signals: Signals,
}

/// Credentials waiting for "Save".
struct PendingSave {
    url: String,
    username: String,
    password: Zeroizing<String>,
    /// The stored login this changes; `None`: a new login.
    update: Option<String>,
}

/// Fingerprints of declined credentials. The password is only kept as a keyed hash (random
/// key per run), in memory.
struct Declines {
    hasher: std::hash::RandomState,
    list: Vec<(String, String, u64, Instant)>,
}

impl Declines {
    fn print(&self, host: &str, user: &str, password: &str) -> u64 {
        use std::hash::BuildHasher;
        self.hasher.hash_one((host, user, password))
    }

    fn add(&mut self, host: &str, user: &str, password: &str) {
        let print = self.print(host, user, password);
        self.list.retain(|(h, u, p, _)| !(h == host && u == user && *p == print));
        self.list.push((host.to_owned(), user.to_owned(), print, Instant::now()));
    }

    fn contains(&mut self, host: &str, user: &str, password: &str, memory: Duration) -> bool {
        let now = Instant::now();
        self.list.retain(|(.., at)| now.saturating_duration_since(*at) < memory);
        let print = self.print(host, user, password);
        self.list.iter().any(|(h, u, p, _)| h == host && u == user && *p == print)
    }
}

struct State {
    forms: HashMap<String, ViewForm>,
    provisional: Option<Provisional>,
    pending_save: Option<(String, PendingSave)>,
    /// The user name typed on a sign-in's first step (memory only).
    step_user: Option<(String, Instant)>,
    /// The login just filled: (host, user name, when).
    last_fill: Option<(String, String, Instant)>,
    declines: Declines,
}

/// What an event handler needs besides the state.
struct Ctx<'a> {
    vault: Option<&'a PasswordVault>,
    settings: &'a AutofillSettings,
    view: &'a str,
    url: &'a str,
}

fn record(item: &axion_vault::Item, login: &Login) -> PasswordEntryRecord {
    PasswordEntryRecord {
        id: item.id.clone(),
        site: login.site.clone(),
        host: site::display_host(&login.site),
        username: login.username.clone(),
        created: item.created,
        updated: item.modified,
    }
}

impl State {
    fn form_state(&mut self, view: &str, url: &str) -> &mut ViewForm {
        let key = page_key(url);
        let form = self.forms.entry(view.to_owned()).or_default();
        if form.page != key {
            *form = ViewForm { page: key, ..ViewForm::default() };
        }
        form
    }

    fn navigated(&mut self, view: &str, url: &str) {
        let key = page_key(url);
        if self.forms.get(view).is_some_and(|f| f.page != key) {
            self.forms.remove(view);
        }
        if let Some(p) = self.provisional.as_mut().filter(|p| p.view == view && page_key(&p.url) != key) {
            p.signals.navigated = true;
        }
    }

    fn page_event(
        &mut self,
        c: &Ctx,
        event: PageEvent,
        new_password: Option<NewPasswordFields>,
        out: &mut Vec<AutofillAction>,
    ) {
        match event {
            PageEvent::Form { targets, fillable } => {
                let form = self.form_state(c.view, c.url);
                form.targets = targets;
                form.step = Some(AutofillStep::Password);
                form.new_password = new_password;
                self.form_visible(c.view);
                if fillable {
                    self.offer_fill(c, AutofillStep::Password, false, out);
                }
                self.suggest(c, out);
            }
            PageEvent::IdentifierForm { targets } => {
                let form = self.form_state(c.view, c.url);
                form.targets = targets;
                form.step = Some(AutofillStep::Identifier);
                form.new_password = None;
                self.form_visible(c.view);
                self.offer_fill(c, AutofillStep::Identifier, false, out);
            }
            PageEvent::NoForm => {
                let form = self.form_state(c.view, c.url);
                form.step = None;
                form.new_password = None;
                if let Some(p) = self.provisional.as_mut().filter(|p| p.view == c.view)
                    && p.signals.navigated
                    && p.signals.form_visible.is_none()
                {
                    // The page we ended up on has no sign-in form.
                    p.signals.form_visible = Some(false);
                }
                out.push(AutofillAction::HideFill { view: c.view.to_owned() });
            }
            PageEvent::Focus { index } => {
                // An explicit tap in a sign-in field: offered unless the user already filled,
                // typed or dismissed this step.
                let form = self.form_state(c.view, c.url);
                if let Some(step) = form.step
                    && (form.targets.password == Some(index) || form.targets.username == Some(index))
                {
                    self.offer_fill(c, step, true, out);
                }
            }
            PageEvent::Typing { index } => {
                let form = self.form_state(c.view, c.url);
                if let Some(step) = form.step
                    && (form.targets.password == Some(index) || form.targets.username == Some(index))
                {
                    form.dismissed.insert(step);
                    out.push(AutofillAction::HideFill { view: c.view.to_owned() });
                }
                if form.new_password.is_some_and(|n| n.password == index || n.confirmation == Some(index)) {
                    form.suggested = true;
                    out.push(AutofillAction::HideFill { view: c.view.to_owned() });
                }
            }
            PageEvent::Identifier { username } => {
                // First step of a two-step sign-in: the password comes on the next page.
                self.step_user = Some((username, Instant::now()));
                self.form_state(c.view, c.url).dismissed.insert(AutofillStep::Identifier);
            }
            PageEvent::Submit(submission) => self.submitted(c, submission),
            PageEvent::After { seq, form, cleared, invalid } => {
                if let Some(p) = self.provisional.as_mut().filter(|p| p.view == c.view && p.seq == seq) {
                    p.signals.form_visible = Some(form);
                    p.signals.cleared = cleared;
                    p.signals.invalid_hint |= invalid;
                }
            }
            PageEvent::Net { seq, status } => {
                if let Some(p) = self.provisional.as_mut().filter(|p| p.view == c.view && p.seq == seq) {
                    // A rejected request stays the verdict whatever came after.
                    if !p.signals.net_status.is_some_and(|code| code >= 400 || code == 0) {
                        p.signals.net_status = Some(status);
                    }
                    if status == 0 {
                        p.signals.net_status = Some(599);
                    }
                }
            }
        }
    }

    /// A sign-in form is on screen: after a submit and a navigation, the page we landed on
    /// still has one (the login failed).
    fn form_visible(&mut self, view: &str) {
        if let Some(p) = self.provisional.as_mut().filter(|p| p.view == view && p.signals.navigated) {
            p.signals.form_visible = Some(true);
            p.signals.cleared = false;
        }
    }

    /// A strong password for a new-password form, once per page.
    fn suggest(&mut self, c: &Ctx, out: &mut Vec<AutofillAction>) {
        if !c.settings.autofill {
            return;
        }
        let form = self.form_state(c.view, c.url);
        if form.new_password.is_some() && !form.suggested {
            form.suggested = true;
            out.push(AutofillAction::SuggestPassword { view: c.view.to_owned() });
        }
    }

    fn offer_fill(&mut self, c: &Ctx, step: AutofillStep, explicit: bool, out: &mut Vec<AutofillAction>) {
        let form = self.form_state(c.view, c.url);
        if form.dismissed.contains(&step) || (!explicit && form.offered.contains(&step)) {
            return;
        }
        if !c.settings.autofill {
            return;
        }
        // One thing at a time per tab: a "Save Password?" waiting for an answer comes first.
        if self.pending_save.as_ref().is_some_and(|(view, _)| view == c.view) {
            return;
        }
        let shown = if c.vault.and_then(|v| v.read(|_| ())).is_none() {
            // Locked: a key button, not a prompt (the app never asks for Face ID by itself).
            out.push(AutofillAction::OfferUnlock { view: c.view.to_owned(), step });
            true
        } else if let Some(logins) = self.logins_to_offer(c) {
            out.push(AutofillAction::OfferLogins { view: c.view.to_owned(), step, logins });
            true
        } else {
            false
        };
        if shown {
            self.form_state(c.view, c.url).offered.insert(step);
        }
    }

    /// The logins to offer for the tab's site; `None` when there are none (or it is locked).
    fn logins_to_offer(&self, c: &Ctx) -> Option<Vec<PasswordEntryRecord>> {
        // After a two-step sign-in's first step: the login of the user name just typed.
        let memory = seconds(c.settings.two_step_memory_seconds);
        let typed = self
            .step_user
            .as_ref()
            .filter(|(_, at)| at.elapsed() <= memory)
            .map(|(name, _)| name.to_lowercase());
        let logins = c.vault?.read(|vault| {
            let all: Vec<(&axion_vault::Item, &Login)> = vault
                .logins_for(c.url)
                .into_iter()
                .filter_map(|item| match &item.data {
                    ItemData::Login(l) => Some((item, l)),
                    _ => None,
                })
                .collect();
            let chosen: Vec<_> = typed
                .as_ref()
                .map(|name| all.iter().filter(|(_, l)| l.username.to_lowercase() == *name).copied().collect())
                .unwrap_or_default();
            let list = if chosen.is_empty() { all } else { chosen };
            list.into_iter().take(OFFERED_LOGINS).map(|(item, l)| record(item, l)).collect::<Vec<_>>()
        })?;
        (!logins.is_empty()).then_some(logins)
    }

    /// The user submitted a form: remember the credentials until the page shows whether the
    /// login worked ([`Self::settle`]).
    fn submitted(&mut self, c: &Ctx, sub: Submission) {
        // A password-only page after a user-name-only one: the user name is the one typed
        // before (if recent), unless this page asked for one itself.
        let remembered = self.step_user.take();
        let mut username = sub.username;
        if username.is_empty()
            && let Some((name, at)) = remembered
            && at.elapsed() <= seconds(c.settings.two_step_memory_seconds)
        {
            username = name;
        }
        // Still none (a page whose field we did not recognise): the login just filled here.
        if username.is_empty() {
            let host = site::display_host(c.url);
            let window = seconds(c.settings.fill_recent_seconds);
            if let Some((_, user, _)) =
                self.last_fill.as_ref().filter(|(h, _, at)| *h == host && at.elapsed() <= window)
            {
                username.clone_from(user);
            }
        }
        // Submitting also ends the fill offer for this form.
        self.form_state(c.view, c.url).dismissed.insert(AutofillStep::Password);
        if !c.settings.offer_to_save {
            self.provisional = None;
            return;
        }
        self.provisional = Some(Provisional {
            view: c.view.to_owned(),
            url: c.url.to_owned(),
            seq: sub.seq,
            kind: sub.kind,
            username,
            password: sub.password,
            old_password: sub.old_password,
            at: Instant::now(),
            signals: Signals::default(),
        });
    }

    /// A submit whose page showed the login worked is offered; one that failed (or showed
    /// nothing) is forgotten, so a wrong password is never saved or offered as a change.
    fn settle(
        &mut self,
        vault: Option<&PasswordVault>,
        settings: &AutofillSettings,
        out: &mut Vec<AutofillAction>,
    ) {
        let Some(p) = &self.provisional else { return };
        let window = seconds(settings.login_check_seconds);
        match submission::judge(p.kind, &p.signals, p.at.elapsed(), window) {
            Verdict::Pending => {}
            Verdict::Failed => self.provisional = None,
            Verdict::Success => {
                if let Some(p) = self.provisional.take() {
                    self.offer_save(vault, settings, p, out);
                }
            }
        }
    }

    /// The login worked: "Save Password?" or "Update Password?" (or nothing, if it is saved).
    fn offer_save(
        &mut self,
        vault: Option<&PasswordVault>,
        settings: &AutofillSettings,
        p: Provisional,
        out: &mut Vec<AutofillAction>,
    ) {
        if self.pending_save.is_some() {
            return;
        }
        let stored = stored_logins(vault, &p.url).unwrap_or_default();
        let host = site::display_host(&p.url);
        let declined =
            self.declines.contains(&host, &p.username, &p.password, seconds(settings.decline_memory_seconds));
        let candidate = Candidate {
            username: &p.username,
            password: &p.password,
            old_password: p.old_password.as_ref().map(|o| o.as_str()),
            kind: p.kind,
        };
        let update = match submission::plan_offer(&candidate, &stored, declined) {
            Plan::Nothing => return,
            Plan::Save => None,
            Plan::Update(id) => Some(id),
        };
        // An update shows the stored user name when the page did not give one.
        let username = match (&update, p.username.is_empty()) {
            (Some(id), true) => {
                stored.iter().find(|s| s.id == *id).map(|s| s.username.clone()).unwrap_or_default()
            }
            _ => p.username.clone(),
        };
        out.push(AutofillAction::OfferSave {
            view: p.view.clone(),
            host,
            username: username.clone(),
            update: update.is_some(),
        });
        self.pending_save = Some((
            p.view.clone(),
            PendingSave { url: p.url.clone(), username, password: p.password.clone(), update },
        ));
    }
}

/// The logins saved for `url`'s site, with passwords (only for planning an offer). `None`
/// while the vault is locked.
fn stored_logins(vault: Option<&PasswordVault>, url: &str) -> Option<Vec<Stored>> {
    vault?.read(|v| {
        v.logins_for(url)
            .iter()
            .filter_map(|i| match &i.data {
                ItemData::Login(l) => Some(Stored {
                    id: i.id.clone(),
                    username: l.username.clone(),
                    password: l.password.clone(),
                }),
                _ => None,
            })
            .collect()
    })
}

/// The user names saved for the site (they help the parser find the user name field).
fn stored_usernames(vault: Option<&PasswordVault>, url: &str) -> Vec<String> {
    vault
        .and_then(|vault| {
            vault.read(|v| {
                v.logins_for(url)
                    .iter()
                    .filter_map(|i| match &i.data {
                        ItemData::Login(l) if !l.username.is_empty() => Some(l.username.clone()),
                        _ => None,
                    })
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Saves submitted credentials: updates the login the offer was about (or, failing that, the
/// one for that site and user), or adds one.
fn save_login(vault: &mut Vault, pending: &PendingSave) -> Result<SaveOutcome, PasswordsError> {
    let existing = match &pending.update {
        Some(id) => vault.get(id).map(|i| (i.id.clone(), i.data.clone())),
        None => vault.login_for(&pending.url, &pending.username).map(|i| (i.id.clone(), i.data.clone())),
    };
    match existing {
        Some((id, ItemData::Login(mut login))) => {
            if login.password == *pending.password {
                return Ok(SaveOutcome::Unchanged);
            }
            login.password = pending.password.to_string();
            vault.update(&id, ItemData::Login(login))?;
            Ok(SaveOutcome::Updated)
        }
        _ => {
            vault.add(ItemData::Login(Login {
                site: site::origin(&pending.url),
                username: pending.username.clone(),
                password: pending.password.to_string(),
                notes: String::new(),
            }))?;
            Ok(SaveOutcome::Added)
        }
    }
}

/// The machine for all of an app's tabs (one per profile). Tabs are told apart by the `view`
/// string the app passes (any stable id of the tab).
#[derive(uniffi::Object)]
pub struct LoginAutofill {
    state: Mutex<State>,
}

#[uniffi::export]
impl LoginAutofill {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                forms: HashMap::new(),
                provisional: None,
                pending_save: None,
                step_user: None,
                last_fill: None,
                declines: Declines { hasher: std::hash::RandomState::new(), list: Vec::new() },
            }),
        })
    }

    /// The page script for a `WKUserScript` (document start, main frame only, in an isolated
    /// content world; the message handler `axionVault` is registered in that world).
    /// `submit_settle_ms`: `passwords.submit_settle_ms`.
    pub fn page_script(&self, submit_settle_ms: u32) -> String {
        autofill::page_script_webkit(submit_settle_ms)
    }

    /// The message handler's name the script posts to.
    pub fn message_handler_name(&self) -> String {
        "axionVault".to_owned()
    }

    /// Whether a message body is one of the page script's (it may hold a password: never log it).
    pub fn is_page_message(&self, message: String) -> bool {
        autofill::is_message(&message)
    }

    /// The page script reported something in the top frame of tab `view`, whose own address is
    /// `url` (never one the page claims). Returns what to show or hide.
    pub fn handle_message(
        &self,
        vault: Option<Arc<PasswordVault>>,
        view: String,
        url: String,
        message: String,
        settings: AutofillSettings,
    ) -> Vec<AutofillAction> {
        let message = Zeroizing::new(message);
        if !autofill::is_message(&message) || !web_page(&url) {
            return Vec::new();
        }
        let vault = vault.as_deref();
        let stored = stored_usernames(vault, &url);
        let new_password = autofill::new_password_fields(&message, &stored);
        let Some(event) = autofill::parse(&message, &stored) else { return Vec::new() };
        // Only a scan says what is on the page (and so what the new-password fields are).
        let scan =
            matches!(event, PageEvent::Form { .. } | PageEvent::IdentifierForm { .. } | PageEvent::NoForm);
        let ctx = Ctx { vault, settings: &settings, view: &view, url: &url };
        let mut out = Vec::new();
        let mut state = lock(&self.state);
        state.page_event(&ctx, event, if scan { new_password } else { None }, &mut out);
        state.settle(vault, &settings, &mut out);
        out
    }

    /// Tab `view` is at `url` now (a new document committed). A new page starts over; a
    /// fragment-only change is not a new page.
    pub fn navigated(&self, view: String, url: String) {
        lock(&self.state).navigated(&view, &url);
    }

    /// Tab `view` is closed.
    pub fn forget_view(&self, view: String) {
        let mut state = lock(&self.state);
        state.forms.remove(&view);
        if state.provisional.as_ref().is_some_and(|p| p.view == view) {
            state.provisional = None;
        }
        if state.pending_save.as_ref().is_some_and(|(v, _)| *v == view) {
            state.pending_save = None;
        }
    }

    /// Whether a submit is waiting for its verdict (call [`LoginAutofill::tick`] meanwhile).
    pub fn needs_tick(&self) -> bool {
        lock(&self.state).provisional.is_some()
    }

    /// Judges a waiting submit (once `passwords.login_check_seconds` passed, or its signals
    /// are clear). The app calls it a few times a second while [`LoginAutofill::needs_tick`].
    pub fn tick(&self, vault: Option<Arc<PasswordVault>>, settings: AutofillSettings) -> Vec<AutofillAction> {
        let mut out = Vec::new();
        lock(&self.state).settle(vault.as_deref(), &settings, &mut out);
        out
    }

    /// After the user unlocked from the key button: the logins to offer now (empty if the
    /// site has none).
    pub fn offer_logins(
        &self,
        vault: Option<Arc<PasswordVault>>,
        view: String,
        url: String,
        settings: AutofillSettings,
    ) -> Vec<AutofillAction> {
        let state = lock(&self.state);
        let Some(step) = state.forms.get(&view).filter(|f| f.page == page_key(&url)).and_then(|f| f.step)
        else {
            return Vec::new();
        };
        let ctx = Ctx { vault: vault.as_deref(), settings: &settings, view: &view, url: &url };
        match state.logins_to_offer(&ctx) {
            Some(logins) => vec![AutofillAction::OfferLogins { view, step, logins }],
            None => Vec::new(),
        }
    }

    /// The user closed the offer of tab `view` without choosing: this step of the form does
    /// not offer again on this page.
    pub fn dismiss(&self, view: String, url: String) {
        let mut state = lock(&self.state);
        let form = state.form_state(&view, &url);
        if let Some(step) = form.step {
            form.dismissed.insert(step);
        }
        form.suggested = true;
    }

    /// The script that fills the saved login `login_id` into tab `view`, a page at `url`, to
    /// run in the top frame of the isolated world only. `None` if that login is not one of
    /// this site's (a login is never filled into another site), or the vault is locked.
    /// The script holds the password: run it, then drop it.
    pub fn fill_script(
        &self,
        vault: Option<Arc<PasswordVault>>,
        view: String,
        url: String,
        login_id: String,
    ) -> Result<Option<String>, PasswordsError> {
        if !web_page(&url) {
            return Ok(None);
        }
        let Some(vault) = vault else { return Err(PasswordsError::Locked) };
        let login = vault.with(|v| {
            Ok(v.logins_for(&url).into_iter().find(|i| i.id == login_id).and_then(|i| match &i.data {
                ItemData::Login(l) => Some(l.clone()),
                _ => None,
            }))
        })?;
        let Some(login) = login else { return Ok(None) };
        let mut state = lock(&self.state);
        state.last_fill = Some((site::display_host(&url), login.username.clone(), Instant::now()));
        // The user took the offer: this step never offers again by itself (what they type
        // next must not bring it back).
        let form = state.form_state(&view, &url);
        let step = form.step.unwrap_or(AutofillStep::Password);
        form.dismissed.insert(step);
        let mut targets = form.targets;
        if step == AutofillStep::Identifier {
            targets.password = None;
        }
        Ok(autofill::fill_script(&url, &login.username, &login.password, targets).map(|s| s.to_string()))
    }

    /// The script that fills a freshly generated strong password (`passwords.generator_*`)
    /// into the new-password field and its confirmation of tab `view`, if the page has them.
    pub fn strong_password_script(
        &self,
        view: String,
        url: String,
        settings: AutofillSettings,
    ) -> Option<String> {
        if !web_page(&url) {
            return None;
        }
        let fields = {
            let mut state = lock(&self.state);
            state.form_state(&view, &url).new_password?
        };
        let password = Zeroizing::new(axion_vault::generator::generate(
            settings.generator_length as usize,
            settings.generator_symbols,
        ));
        let mut script = Zeroizing::new(String::new());
        for index in std::iter::once(fields.password).chain(fields.confirmation) {
            let part = autofill::fill_script(
                &url,
                "",
                &password,
                Targets { username: None, password: Some(index) },
            )?;
            script.push_str(&part);
            script.push('\n');
        }
        Some(script.to_string())
    }

    /// The user accepted "Save Password?" / "Update Password?". `Err(Locked)` keeps the offer:
    /// unlock, then call again.
    pub fn accept_save(&self, vault: Option<Arc<PasswordVault>>) -> Result<SaveOutcome, PasswordsError> {
        let Some((view, pending)) = lock(&self.state).pending_save.take() else {
            return Ok(SaveOutcome::Nothing);
        };
        let saved = match &vault {
            Some(vault) => vault.with(|v| save_login(v, &pending)),
            None => Err(PasswordsError::Locked),
        };
        match saved {
            Err(PasswordsError::Locked) => {
                lock(&self.state).pending_save = Some((view, pending));
                Err(PasswordsError::Locked)
            }
            other => other,
        }
    }

    /// The user said "Not Now": the same credentials are not offered again for
    /// `passwords.decline_memory_seconds` (in memory only).
    pub fn decline_save(&self) {
        let mut state = lock(&self.state);
        if let Some((_, pending)) = state.pending_save.take() {
            let host = site::display_host(&pending.url);
            state.declines.add(&host, &pending.username, &pending.password);
        }
    }

    /// Whether a save offer is waiting for tab `view`.
    pub fn has_save_offer(&self, view: String) -> bool {
        lock(&self.state).pending_save.as_ref().is_some_and(|(v, _)| *v == view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axion_vault::autofill::PREFIX;

    const URL: &str = "https://login.example.com/signin";

    fn vault() -> Arc<PasswordVault> {
        PasswordVault::in_memory(vec![5; 32], 0.0).unwrap()
    }

    fn add_login(v: &PasswordVault, site: &str, user: &str, pw: &str) -> String {
        v.add(crate::passwords::PasswordInput {
            site: site.into(),
            username: user.into(),
            password: pw.into(),
            notes: String::new(),
        })
        .unwrap()
    }

    fn msg(json: serde_json::Value) -> String {
        format!("{PREFIX}{json}")
    }

    fn scan(fields: &[(usize, &str, &str, &str)]) -> String {
        let list: Vec<_> = fields
            .iter()
            .map(|(i, t, n, a)| serde_json::json!({ "i": i, "t": t, "n": n, "a": a, "f": true, "g": 0 }))
            .collect();
        msg(serde_json::json!({ "e": "scan", "fields": list }))
    }

    fn login_scan() -> String {
        scan(&[(0, "text", "user", ""), (1, "password", "pass", "")])
    }

    fn submit(seq: u32, user: &str, password: &str) -> String {
        msg(serde_json::json!({ "e": "submit", "s": seq, "fields": [
            { "i": 0, "t": "text", "n": "user", "v": user, "f": true, "g": 0 },
            { "i": 1, "t": "password", "n": "pass", "v": password, "f": true, "g": 0 },
        ]}))
    }

    fn after(seq: u32, form: bool) -> String {
        msg(serde_json::json!({ "e": "after", "s": seq, "form": form, "cleared": false, "invalid": false }))
    }

    fn feed(a: &LoginAutofill, v: &Arc<PasswordVault>, message: String) -> Vec<AutofillAction> {
        a.handle_message(Some(v.clone()), "tab1".into(), URL.into(), message, AutofillSettings::default())
    }

    #[test]
    fn a_sign_in_form_offers_this_sites_logins_only() {
        let v = vault();
        let mine = add_login(&v, "https://example.com", "me", "test-only-pw");
        add_login(&v, "https://other.org", "you", "test-only-other");
        let a = LoginAutofill::new();
        let actions = feed(&a, &v, login_scan());
        let [AutofillAction::OfferLogins { logins, step, .. }] = actions.as_slice() else {
            panic!("{actions:?}")
        };
        assert_eq!(*step, AutofillStep::Password);
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].id, mine);
        assert!(!format!("{actions:?}").contains("test-only"), "an offer never carries a password");
        // Detected again (the page re-rendered): not offered a second time by itself.
        assert!(feed(&a, &v, login_scan()).is_empty());
        // The user tapped the field: offered again.
        let focus = feed(&a, &v, msg(serde_json::json!({ "e": "focus", "i": 1 })));
        assert!(matches!(focus.as_slice(), [AutofillAction::OfferLogins { .. }]));
    }

    #[test]
    fn locked_vault_offers_the_key_button_and_unlocking_the_logins() {
        let v = vault();
        add_login(&v, "https://example.com", "me", "test-only-pw");
        v.lock();
        let a = LoginAutofill::new();
        let actions = feed(&a, &v, login_scan());
        assert!(matches!(actions.as_slice(), [AutofillAction::OfferUnlock { .. }]));
        v.unlock(vec![5; 32]).unwrap();
        let offered = a.offer_logins(Some(v.clone()), "tab1".into(), URL.into(), AutofillSettings::default());
        assert!(
            matches!(offered.as_slice(), [AutofillAction::OfferLogins { logins, .. }] if logins.len() == 1)
        );
    }

    #[test]
    fn a_vault_that_was_never_opened_behaves_like_a_locked_one() {
        let a = LoginAutofill::new();
        let go = |m: String| a.handle_message(None, "t".into(), URL.into(), m, AutofillSettings::default());
        assert!(matches!(go(login_scan()).as_slice(), [AutofillAction::OfferUnlock { .. }]));
        go(submit(1, "me", "test-only-pw"));
        assert!(matches!(go(after(1, false)).as_slice(), [AutofillAction::OfferSave { update: false, .. }]));
        assert!(matches!(a.accept_save(None), Err(PasswordsError::Locked)));
        assert!(a.has_save_offer("t".into()));
        let v = vault();
        assert_eq!(a.accept_save(Some(v.clone())).unwrap(), SaveOutcome::Added);
        assert!(matches!(
            a.fill_script(None, "t".into(), URL.into(), "x".into()),
            Err(PasswordsError::Locked)
        ));
    }

    #[test]
    fn the_setting_turns_offers_off() {
        let v = vault();
        add_login(&v, "https://example.com", "me", "pw");
        let a = LoginAutofill::new();
        let off = AutofillSettings { autofill: false, ..AutofillSettings::default() };
        let actions = a.handle_message(Some(v.clone()), "t".into(), URL.into(), login_scan(), off);
        assert!(actions.is_empty());
    }

    #[test]
    fn only_web_pages_and_page_messages_count() {
        let v = vault();
        let a = LoginAutofill::new();
        for url in ["file:///tmp/x.html", "about:blank", "data:text/html,hi"] {
            let r = a.handle_message(
                Some(v.clone()),
                "t".into(),
                url.into(),
                login_scan(),
                AutofillSettings::default(),
            );
            assert!(r.is_empty());
        }
        assert!(feed(&a, &v, "{\"e\":\"scan\"}".into()).is_empty(), "no prefix: not ours");
        assert!(a.is_page_message(login_scan()) && !a.is_page_message("hello".into()));
    }

    #[test]
    fn a_login_is_only_filled_into_its_own_site() {
        let v = vault();
        let mine = add_login(&v, "https://example.com", "me", "test-only-pw");
        let other = add_login(&v, "https://other.org", "you", "test-only-other");
        let a = LoginAutofill::new();
        feed(&a, &v, login_scan());
        let script = a.fill_script(Some(v.clone()), "tab1".into(), URL.into(), mine).unwrap().unwrap();
        assert!(
            script.contains("test-only-pw")
                && script.contains(r#"location.hostname !== "login.example.com""#)
        );
        assert!(script.contains(r#""p":1"#) && script.contains(r#""u":0"#));
        assert!(a.fill_script(Some(v.clone()), "tab1".into(), URL.into(), other).unwrap().is_none());
        assert!(
            a.fill_script(Some(v.clone()), "tab1".into(), "about:blank".into(), "x".into())
                .unwrap()
                .is_none()
        );
        v.lock();
        assert!(matches!(
            a.fill_script(Some(v.clone()), "tab1".into(), URL.into(), "x".into()),
            Err(PasswordsError::Locked)
        ));
        // Filling ends the offer for this step.
        v.unlock(vec![5; 32]).unwrap();
        assert!(feed(&a, &v, msg(serde_json::json!({ "e": "focus", "i": 1 }))).is_empty());
    }

    #[test]
    fn a_login_that_worked_is_offered_for_saving() {
        let v = vault();
        let a = LoginAutofill::new();
        feed(&a, &v, login_scan());
        assert!(feed(&a, &v, submit(1, "me", "test-only-new")).is_empty(), "nothing before the verdict");
        assert!(a.needs_tick());
        // The sign-in form is gone: it worked.
        let actions = feed(&a, &v, after(1, false));
        let [AutofillAction::OfferSave { host, username, update, .. }] = actions.as_slice() else {
            panic!("{actions:?}")
        };
        assert_eq!((host.as_str(), username.as_str(), *update), ("login.example.com", "me", false));
        assert!(!format!("{actions:?}").contains("test-only-new"));
        assert!(a.has_save_offer("tab1".into()));
        assert_eq!(a.accept_save(Some(v.clone())).unwrap(), SaveOutcome::Added);
        assert_eq!(a.accept_save(Some(v.clone())).unwrap(), SaveOutcome::Nothing);
        let entries = v.entries().unwrap();
        assert_eq!((entries[0].host.as_str(), entries[0].username.as_str()), ("login.example.com", "me"));
        assert_eq!(v.reveal(entries[0].id.clone()).unwrap().password, "test-only-new");
    }

    #[test]
    fn a_wrong_password_is_never_offered() {
        let v = vault();
        let a = LoginAutofill::new();
        feed(&a, &v, login_scan());
        feed(&a, &v, submit(1, "me", "test-only-wrong"));
        // The form is still there: the login failed.
        assert!(feed(&a, &v, after(1, true)).is_empty());
        assert!(!a.needs_tick() && !a.has_save_offer("tab1".into()));
    }

    #[test]
    fn a_changed_password_is_offered_as_an_update_and_not_now_is_remembered() {
        let v = vault();
        let id = add_login(&v, "https://login.example.com", "me", "test-only-old");
        let a = LoginAutofill::new();
        feed(&a, &v, login_scan());
        feed(&a, &v, submit(1, "me", "test-only-newer"));
        let actions = feed(&a, &v, after(1, false));
        assert!(matches!(actions.as_slice(), [AutofillAction::OfferSave { update: true, .. }]));
        a.decline_save();
        assert!(!a.has_save_offer("tab1".into()));
        // The same credentials again: declined for a while.
        feed(&a, &v, submit(2, "me", "test-only-newer"));
        assert!(feed(&a, &v, after(2, false)).is_empty());
        // A different password asks again, and accepting updates the stored login.
        feed(&a, &v, submit(3, "me", "test-only-third"));
        feed(&a, &v, after(3, false));
        assert_eq!(a.accept_save(Some(v.clone())).unwrap(), SaveOutcome::Updated);
        assert_eq!(v.reveal(id).unwrap().password, "test-only-third");
        assert_eq!(v.entries().unwrap().len(), 1);
    }

    #[test]
    fn saving_waits_for_the_unlock_and_never_duplicates() {
        let v = vault();
        let a = LoginAutofill::new();
        feed(&a, &v, login_scan());
        feed(&a, &v, submit(1, "me", "test-only-pw"));
        v.lock();
        let actions = feed(&a, &v, after(1, false));
        assert!(matches!(actions.as_slice(), [AutofillAction::OfferSave { update: false, .. }]));
        assert!(matches!(a.accept_save(Some(v.clone())), Err(PasswordsError::Locked)));
        assert!(a.has_save_offer("tab1".into()), "the offer survives the locked vault");
        v.unlock(vec![5; 32]).unwrap();
        assert_eq!(a.accept_save(Some(v.clone())).unwrap(), SaveOutcome::Added);
        assert_eq!(v.entries().unwrap().len(), 1);
    }

    #[test]
    fn offers_to_save_can_be_switched_off() {
        let v = vault();
        let a = LoginAutofill::new();
        let off = AutofillSettings { offer_to_save: false, ..AutofillSettings::default() };
        let go = |m: String| a.handle_message(Some(v.clone()), "t".into(), URL.into(), m, off.clone());
        go(login_scan());
        go(submit(1, "me", "pw-1234567"));
        assert!(go(after(1, false)).is_empty() && !a.needs_tick());
    }

    #[test]
    fn a_new_password_form_suggests_a_strong_password_once() {
        let v = vault();
        let a = LoginAutofill::new();
        let signup = scan(&[
            (0, "text", "email", ""),
            (1, "password", "a", "new-password"),
            (2, "password", "b", "new-password"),
        ]);
        let first = feed(&a, &v, signup.clone());
        assert!(matches!(first.as_slice(), [AutofillAction::SuggestPassword { .. }]), "{first:?}");
        assert!(feed(&a, &v, signup).is_empty(), "once per page");
        let settings =
            AutofillSettings { generator_length: 24, generator_symbols: false, ..Default::default() };
        let script = a.strong_password_script("tab1".into(), URL.into(), settings).unwrap();
        assert_eq!(script.matches("(function").count(), 2, "new password and confirmation");
        assert!(script.contains(r#""p":1"#) && script.contains(r#""p":2"#));
        // A plain sign-in form has no suggestion.
        let b = LoginAutofill::new();
        assert!(
            feed(&b, &v, login_scan()).iter().all(|x| !matches!(x, AutofillAction::SuggestPassword { .. }))
        );
        assert!(b.strong_password_script("tab1".into(), URL.into(), AutofillSettings::default()).is_none());
    }

    #[test]
    fn typing_dismisses_the_offer_and_a_new_page_starts_over() {
        let v = vault();
        add_login(&v, "https://example.com", "me", "pw");
        let a = LoginAutofill::new();
        feed(&a, &v, login_scan());
        let typed = feed(&a, &v, msg(serde_json::json!({ "e": "typing", "i": 0 })));
        assert!(matches!(typed.as_slice(), [AutofillAction::HideFill { .. }]));
        assert!(feed(&a, &v, msg(serde_json::json!({ "e": "focus", "i": 1 }))).is_empty());
        a.navigated("tab1".into(), "https://login.example.com/other".into());
        let again = feed(&a, &v, login_scan());
        assert!(matches!(again.as_slice(), [AutofillAction::OfferLogins { .. }]), "{again:?}");
    }

    #[test]
    fn a_two_step_sign_in_pairs_the_user_name() {
        let v = vault();
        add_login(&v, "https://example.com", "me@example.com", "test-only-pw");
        add_login(&v, "https://example.com", "other@example.com", "test-only-pw2");
        let a = LoginAutofill::new();
        // Step one: only a user name field; the user submits it.
        let first = feed(&a, &v, scan(&[(0, "email", "identifier", "username")]));
        assert!(matches!(
            first.as_slice(),
            [AutofillAction::OfferLogins { step: AutofillStep::Identifier, .. }]
        ));
        let step = msg(serde_json::json!({ "e": "submit", "s": 1, "fields": [
            { "i": 0, "t": "email", "n": "identifier", "v": "me@example.com", "f": true, "g": 0 } ]}));
        feed(&a, &v, step);
        a.navigated("tab1".into(), "https://login.example.com/password".into());
        // Step two shows only the login of the user name just typed.
        let second = a.handle_message(
            Some(v.clone()),
            "tab1".into(),
            "https://login.example.com/password".into(),
            scan(&[(0, "password", "pass", "")]),
            AutofillSettings::default(),
        );
        let [AutofillAction::OfferLogins { logins, .. }] = second.as_slice() else { panic!("{second:?}") };
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].username, "me@example.com");
    }

    #[test]
    fn the_webkit_script_reports_through_the_handler() {
        let a = LoginAutofill::new();
        let script = a.page_script(800);
        assert!(script.contains("messageHandlers.axionVault.postMessage"));
        assert_eq!(a.message_handler_name(), "axionVault");
    }

    #[test]
    fn closing_a_tab_forgets_its_state() {
        let v = vault();
        let a = LoginAutofill::new();
        feed(&a, &v, login_scan());
        feed(&a, &v, submit(1, "me", "pw-12345678"));
        assert!(a.needs_tick());
        a.forget_view("tab1".into());
        assert!(!a.needs_tick());
    }
}

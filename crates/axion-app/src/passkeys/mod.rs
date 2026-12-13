//! Passkeys: Axion's own platform authenticator for WebAuthn, its credentials kept in the
//! password vault (`axion_vault::passkey`).
//!
//! Chromium in CEF has no WebAuthn UI: a request to its own stack waits forever (see
//! `docs/features/passkeys.md`). Axion answers requests itself, through Chromium's virtual
//! authenticator (the DevTools `WebAuthn` domain), one ceremony at a time:
//!
//! 1. The page script (`bridge.js`) reports a `navigator.credentials.create/get` with
//!    `publicKey` before it reaches Chromium, and holds it.
//! 2. The browser checks it ([`request::classify`]: the tab's own origin, a secure context, an
//!    RP ID that belongs to the origin) and asks the user (`browser/screens/passkey_prompt.rs`),
//!    with the account password as user verification.
//! 3. On "yes" it enables the virtual authenticator for the tab (`WebAuthn.enable`,
//!    `addVirtualAuthenticator`, user presence answered automatically now that the user said
//!    yes), loads the one passkey the user picked (or, for a new one, those the site wants to
//!    exclude) and tells the bridge to call the original API with the page's own options:
//!    Chromium signs, checks origin and RP ID and returns the page its credential.
//! 4. When the call ended it reads the authenticator back (`getCredentials`): a new passkey is
//!    stored in the vault, a used one gets its new signature counter. Then `WebAuthn.disable`
//!    removes the authenticator and everything in it.
//!
//! Requests Axion doesn't take (security keys, cross-origin frames, Settings off) go to
//! Chromium unchanged; the bridge ends them after their timeout.

pub mod request;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use axion_config::Config;
use axion_engine::ViewId;
use axion_i18n::tr;
use axion_vault::Passkey;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::passwords::Passwords;
use request::{Handling, Message, Op, Pass, RateLimit, Request};

const BRIDGE: &str = include_str!("bridge.js");

/// The passkey bridge for every frame (empty while passkeys are off). `key` is the per-run
/// name of the top frame's answer object.
pub fn page_script(key: &str, config: &axion_config::Passkeys) -> String {
    if !config.enabled {
        return String::new();
    }
    let pass_ms = u64::from(config.passthrough_timeout_s.max(1)) * 1000;
    BRIDGE.replace("__KEY__", key).replace("__PASS_MS__", &pass_ms.to_string())
}

/// The per-run name of the top frame's answer object (the same for the whole run: the page
/// script is built before the browser's state is).
pub fn bridge_key() -> &'static str {
    static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        format!("__axpk{nanos:x}{:x}", std::process::id())
    })
}

/// What the browser has to do for the passkeys.
pub enum Out {
    /// Run this script in the view's top frame (an answer to the bridge).
    Script { view: ViewId, script: String },
    /// Send a DevTools command to the view's page and hand the id to [`Passkeys::sent`].
    Cdp { view: ViewId, method: &'static str, params: Zeroizing<String> },
}

/// What a ceremony is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The prompt is up.
    Prompt,
    /// The user said yes; another tab's ceremony runs first. One at a time: two authenticators
    /// holding the same passkey would sign with the same counter.
    Queued,
    /// A DevTools command of the setup (enable, add the authenticator, load credentials).
    Setup,
    /// The page's call runs.
    Running,
    /// Reading the authenticator back.
    Reading,
    /// Removing the authenticator.
    Closing,
}

/// The step a DevTools answer belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Enable,
    AddAuthenticator,
    AddCredential,
    GetCredentials,
    Disable,
}

/// What the prompt asks.
#[derive(Clone, Debug, PartialEq)]
enum Ask {
    /// "Create a passkey?"
    Create,
    /// Pick one of these passkeys (vault ids); empty while the vault is locked.
    SignIn(Vec<String>),
    /// The vault has no passkey for the site.
    NoPasskey,
}

/// One WebAuthn request of a tab, from the prompt to the authenticator's removal.
struct Ceremony {
    req: Request,
    private: bool,
    stage: Stage,
    ask: Ask,
    /// When an unanswered prompt or a call that never ends is given up.
    deadline: Instant,
    /// The user verified with the account password in this ceremony.
    verified: bool,
    /// The passkey the user picked (sign-in).
    chosen: Option<String>,
    authenticator: Option<String>,
    /// Credential ids loaded into the authenticator.
    loaded: Vec<Vec<u8>>,
    /// DevTools commands of this ceremony still to answer.
    waiting: HashMap<u32, Step>,
    /// Commands handed to the browser whose id [`Passkeys::sent`] has yet to bring.
    unsent: std::collections::VecDeque<Step>,
    /// When the user said yes, in [`Passkeys::next`] order.
    queued: u64,
    /// The last error the prompt shows.
    error: Option<String>,
    /// The tab's address when it asked.
    url: String,
}

/// The prompt as the kit shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum PromptView {
    Create {
        rp: String,
        user: String,
        /// A private window: "Not Now" is the default, saving is "Save Anyway".
        private: bool,
        password: bool,
        error: Option<String>,
    },
    SignIn {
        rp: String,
        /// The passkeys to pick from (user names); empty: unlock first.
        accounts: Vec<String>,
        password: bool,
        error: Option<String>,
    },
    NoPasskey {
        rp: String,
    },
}

/// A click in the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptAction {
    /// Cancel, Not Now, Esc, the close button.
    Cancel,
    /// Create, Continue, or the passkey at this row.
    Confirm(usize),
}

/// The passkeys of every tab.
pub struct Passkeys {
    key: String,
    ceremonies: HashMap<ViewId, Ceremony>,
    /// Conditional requests waiting for a sign-in field (the request, the tab's address).
    conditional: HashMap<ViewId, (Request, String)>,
    limits: HashMap<ViewId, RateLimit>,
    out: Vec<Out>,
    /// What is typed in the prompt's password field.
    password: Zeroizing<String>,
    /// The password field has yet to take the keyboard.
    focus: bool,
    /// Orders the confirmed ceremonies (first come, first served).
    next: u64,
}

impl Passkeys {
    pub fn new(key: String) -> Self {
        Self {
            key,
            ceremonies: HashMap::new(),
            conditional: HashMap::new(),
            limits: HashMap::new(),
            out: Vec::new(),
            password: Zeroizing::default(),
            focus: false,
            next: 0,
        }
    }

    /// What the browser has to do now.
    pub fn take_out(&mut self) -> Vec<Out> {
        self.pump();
        std::mem::take(&mut self.out)
    }

    /// Starts the next confirmed ceremony once no other one holds an authenticator.
    fn pump(&mut self) {
        let active = self
            .ceremonies
            .values()
            .any(|c| matches!(c.stage, Stage::Setup | Stage::Running | Stage::Reading | Stage::Closing));
        if active {
            return;
        }
        let queued = self.ceremonies.iter().filter(|(_, c)| c.stage == Stage::Queued);
        let Some(view) = queued.min_by_key(|(_, c)| c.queued).map(|(v, _)| *v) else {
            return;
        };
        if let Some(c) = self.ceremonies.get_mut(&view) {
            c.stage = Stage::Setup;
        }
        self.cdp(view, "WebAuthn.enable", json!({ "enableUI": false }));
    }

    fn answer(&mut self, view: ViewId, id: &str, verdict: &str) {
        let script = request::answer_script(&self.key, id, verdict);
        self.out.push(Out::Script { view, script });
    }

    fn cdp(&mut self, view: ViewId, method: &'static str, params: Value) {
        self.out.push(Out::Cdp { view, method, params: Zeroizing::new(params.to_string()) });
        if let Some(c) = self.ceremonies.get_mut(&view) {
            c.unsent.push_back(step_of(method));
        }
    }

    /// The DevTools command just sent for `view` got `id` (0: it could not be sent).
    pub fn sent(&mut self, view: ViewId, id: u32) {
        let Some(c) = self.ceremonies.get_mut(&view) else { return };
        let Some(step) = c.unsent.pop_front() else { return };
        if id == 0 {
            tracing::warn!(?step, "passkeys: a DevTools command could not be sent");
            if step == Step::Disable {
                // The page is gone (and its authenticator with it).
                self.ceremonies.remove(&view);
            } else {
                self.fail(view);
            }
            return;
        }
        c.waiting.insert(id, step);
    }

    /// A page message of the bridge.
    pub fn message(
        &mut self,
        config: &Config,
        passwords: &Passwords,
        view: ViewId,
        tab: (&str, bool),
        text: &str,
    ) {
        let Some(message) = request::parse(text) else {
            tracing::debug!("passkeys: unreadable bridge message");
            return;
        };
        match message {
            Message::Request(req) => self.request(config, passwords, view, tab, *req),
            Message::Cancel { id } => {
                if self.conditional.get(&view).is_some_and(|(r, _)| r.id == id) {
                    self.conditional.remove(&view);
                }
                if self.ceremonies.get(&view).is_some_and(|c| c.req.id == id) {
                    tracing::info!("passkeys: the page aborted its request");
                    self.end(view);
                }
            }
            Message::Focus { id } => {
                let Some((req, url)) = self.conditional.get(&view).cloned() else { return };
                if req.id != id || self.ceremonies.contains_key(&view) || !config.passkeys.offer_in_fields {
                    return;
                }
                // The list opens only if there is something to pick (or the vault is locked).
                let ask = sign_in_ask(passwords, &req);
                if matches!(ask, Ask::NoPasskey) {
                    return;
                }
                let max = config.passkeys.max_prompts_per_minute;
                if !self.limits.entry(view).or_default().allow(Instant::now(), max) {
                    tracing::warn!("passkeys: too many passkey lists from this tab, not shown");
                    return;
                }
                self.begin(config, view, req, url, tab.1, ask);
            }
            Message::Done { id, ok, credential } => {
                let Some(c) = self.ceremonies.get_mut(&view) else { return };
                if c.req.id != id || c.stage != Stage::Running {
                    return;
                }
                if !ok {
                    tracing::info!("passkeys: the WebAuthn call failed");
                    self.close(view);
                    return;
                }
                tracing::debug!(len = credential.len(), "passkeys: the WebAuthn call worked");
                c.stage = Stage::Reading;
                let params = json!({ "authenticatorId": c.authenticator.clone().unwrap_or_default() });
                self.cdp(view, "WebAuthn.getCredentials", params);
            }
        }
    }

    fn request(
        &mut self,
        config: &Config,
        passwords: &Passwords,
        view: ViewId,
        tab: (&str, bool),
        req: Request,
    ) {
        let (url, private) = tab;
        match request::classify(&req, url, config.passkeys.enabled) {
            Handling::Pass(why) => {
                tracing::info!(?why, rp = %req.rp_id, "passkeys: left to Chromium");
                return self.answer(view, &req.id, "pass");
            }
            Handling::Ours => {}
        }
        let conditional = matches!(req.op, Op::Get { conditional: true, .. });
        if conditional {
            // Waits for a sign-in field (or forever, as with a browser without passkeys).
            self.answer(view, &req.id, "wait");
            self.conditional.insert(view, (req, url.to_owned()));
            return;
        }
        if self.ceremonies.contains_key(&view) {
            return self.answer(view, &req.id, "busy");
        }
        let ask = match &req.op {
            Op::Create { .. } => Ask::Create,
            Op::Get { allow, .. } => {
                let ours = |id: &[u8]| {
                    passwords.vault().is_some_and(|v| v.passkey_by_credential(&req.rp_id, id).is_some())
                };
                if request::wants_security_key(allow, ours) {
                    tracing::info!(why = ?Pass::CrossPlatform, "passkeys: left to Chromium");
                    return self.answer(view, &req.id, "pass");
                }
                sign_in_ask(passwords, &req)
            }
        };
        let max = config.passkeys.max_prompts_per_minute;
        if !self.limits.entry(view).or_default().allow(Instant::now(), max) {
            tracing::warn!("passkeys: too many requests from this tab, refused");
            return self.answer(view, &req.id, "deny");
        }
        self.begin(config, view, req, url.to_owned(), private, ask);
    }

    fn begin(&mut self, config: &Config, view: ViewId, req: Request, url: String, private: bool, ask: Ask) {
        tracing::info!(rp = %req.rp_id, op = if matches!(req.op, Op::Create { .. }) { "create" } else { "get" }, "passkeys: asking");
        let deadline =
            Instant::now() + Duration::from_secs(u64::from(config.passkeys.prompt_timeout_s.max(5)));
        self.ceremonies.insert(
            view,
            Ceremony {
                req,
                private,
                stage: Stage::Prompt,
                ask,
                deadline,
                verified: false,
                chosen: None,
                authenticator: None,
                loaded: Vec::new(),
                waiting: HashMap::new(),
                unsent: std::collections::VecDeque::new(),
                queued: 0,
                error: None,
                url,
            },
        );
        self.password = Zeroizing::default();
        self.focus = true;
    }

    /// The prompt of `view`, if it shows one.
    pub fn prompt_view(&self, config: &Config, passwords: &Passwords, view: ViewId) -> Option<PromptView> {
        let c = self.ceremonies.get(&view).filter(|c| c.stage == Stage::Prompt)?;
        let rp = c.req.rp_id.clone();
        let password = needs_password(config, passwords, c);
        Some(match (&c.ask, &c.req.op) {
            (Ask::Create, Op::Create { user, .. }) => PromptView::Create {
                rp,
                user: if user.name.is_empty() { user.display_name.clone() } else { user.name.clone() },
                private: c.private && !config.passkeys.save_in_private,
                password,
                error: c.error.clone(),
            },
            (Ask::SignIn(ids), _) => PromptView::SignIn {
                rp,
                accounts: ids
                    .iter()
                    .filter_map(|id| passwords.vault()?.passkey(id))
                    .map(|p| p.data.subtitle())
                    .collect(),
                password,
                error: c.error.clone(),
            },
            _ => PromptView::NoPasskey { rp },
        })
    }

    pub fn prompt_password(&self) -> &str {
        &self.password
    }

    pub fn set_prompt_password(&mut self, text: &str) {
        if *self.password != text {
            self.password = Zeroizing::new(text.to_owned());
        }
    }

    pub fn prompt_wants_focus(&self) -> bool {
        self.focus
    }

    pub fn prompt_focused(&mut self) {
        self.focus = false;
    }

    /// A click in `view`'s prompt.
    pub fn prompt_action(
        &mut self,
        config: &Config,
        passwords: &mut Passwords,
        view: ViewId,
        action: PromptAction,
    ) {
        let Some(c) = self.ceremonies.get(&view).filter(|c| c.stage == Stage::Prompt) else { return };
        let i = match action {
            PromptAction::Cancel => {
                tracing::info!("passkeys: the user said no");
                let id = c.req.id.clone();
                self.ceremonies.remove(&view);
                self.password = Zeroizing::default();
                return self.answer(view, &id, "deny");
            }
            PromptAction::Confirm(i) => i,
        };
        if matches!(c.ask, Ask::NoPasskey) {
            return;
        }
        // User verification: the account password.
        if needs_password(config, passwords, c) {
            let password = std::mem::take(&mut self.password);
            let result = if password.is_empty() {
                Err(tr("Enter your account password").to_owned())
            } else if passwords.is_unlocked() {
                passwords.verify(&password).map_err(|e| crate::passwords::describe(&e))
            } else {
                passwords.unlock_with(config, &password).map_err(|e| crate::passwords::describe(&e))
            };
            let Some(c) = self.ceremonies.get_mut(&view) else { return };
            match result {
                Ok(()) => {
                    c.verified = true;
                    c.error = None;
                }
                Err(e) => {
                    c.error = Some(e);
                    self.focus = true;
                    return;
                }
            }
        }
        let Some(c) = self.ceremonies.get_mut(&view) else { return };
        if let Ask::SignIn(ids) = &c.ask {
            if ids.is_empty() {
                // Unlocked just now: the passkeys of the site.
                let ask = sign_in_ask(passwords, &c.req);
                let single = matches!(&ask, Ask::SignIn(ids) if ids.len() == 1);
                c.ask = ask;
                if !single {
                    return;
                }
            }
            let Ask::SignIn(ids) = &c.ask else { return };
            let Some(id) = ids.get(i).or(ids.first()).cloned() else { return };
            c.chosen = Some(id);
        }
        self.password = Zeroizing::default();
        self.start(view);
    }

    /// The user said yes: the authenticator is set up as soon as no other tab uses one
    /// ([`Passkeys::pump`]).
    fn start(&mut self, view: ViewId) {
        let Some(c) = self.ceremonies.get_mut(&view) else { return };
        c.stage = Stage::Queued;
        self.next += 1;
        c.queued = self.next;
    }

    /// A DevTools answer (`result` may hold private keys; it is wiped when dropped).
    pub fn devtools_result(
        &mut self,
        passwords: &mut Passwords,
        view: ViewId,
        id: u32,
        ok: bool,
        result: &str,
    ) {
        let Some(c) = self.ceremonies.get_mut(&view) else { return };
        let Some(step) = c.waiting.remove(&id) else { return };
        tracing::debug!(?step, ok, "passkeys: DevTools answer");
        if !ok {
            tracing::warn!(?step, error = %error_text(result), "passkeys: a WebAuthn command failed");
            if step == Step::Disable {
                self.ceremonies.remove(&view);
            } else {
                self.fail(view);
            }
            return;
        }
        match step {
            Step::Enable => {
                let options = json!({
                    "protocol": "ctap2",
                    "ctap2Version": "ctap2_1",
                    "transport": "internal",
                    "hasResidentKey": true,
                    "hasUserVerification": c.verified,
                    "isUserVerified": c.verified,
                    "automaticPresenceSimulation": true,
                });
                self.cdp(view, "WebAuthn.addVirtualAuthenticator", json!({ "options": options }));
            }
            Step::AddAuthenticator => {
                let value: Value = serde_json::from_str(result).unwrap_or_default();
                let Some(auth) = value.get("authenticatorId").and_then(Value::as_str) else {
                    return self.fail(view);
                };
                c.authenticator = Some(auth.to_owned());
                let load = to_load(passwords, c);
                if load.is_empty() {
                    return self.run(view);
                }
                for credential in load {
                    let Some(c) = self.ceremonies.get_mut(&view) else { return };
                    c.loaded.push(credential.credential_id.clone());
                    let params = add_credential_params(auth, &credential);
                    self.out.push(Out::Cdp { view, method: "WebAuthn.addCredential", params });
                    if let Some(c) = self.ceremonies.get_mut(&view) {
                        c.unsent.push_back(Step::AddCredential);
                    }
                }
            }
            Step::AddCredential => {
                if !c.waiting.values().chain(&c.unsent).any(|s| *s == Step::AddCredential) {
                    self.run(view);
                }
            }
            Step::GetCredentials => {
                let value = Wiped(serde_json::from_str(result).unwrap_or_default());
                self.store(passwords, view, &value.0);
                self.close(view);
            }
            Step::Disable => {
                self.ceremonies.remove(&view);
            }
        }
    }

    /// The authenticator is ready: the page's call goes ahead.
    fn run(&mut self, view: ViewId) {
        let Some(c) = self.ceremonies.get_mut(&view) else { return };
        c.stage = Stage::Running;
        // The site's own timeout ends the call; a little more for a call that never reports.
        let timeout = if c.req.timeout_ms > 0 { c.req.timeout_ms.min(600_000) } else { 300_000 };
        c.deadline = Instant::now() + Duration::from_millis(timeout) + Duration::from_secs(5);
        let id = c.req.id.clone();
        self.answer(view, &id, "proceed");
    }

    /// Reads the authenticator after the call: a new passkey is stored, a used one updated.
    fn store(&mut self, passwords: &mut Passwords, view: ViewId, value: &Value) {
        let Some(c) = self.ceremonies.get(&view) else { return };
        let Some(vault) = passwords.vault_mut().filter(|v| v.is_unlocked()) else {
            tracing::warn!("passkeys: the vault locked during the ceremony; nothing stored");
            return;
        };
        let Some(credentials) = value.get("credentials").and_then(Value::as_array) else { return };
        for cred in credentials {
            let Some(id) = cred.get("credentialId").and_then(Value::as_str).and_then(request::b64_decode)
            else {
                continue;
            };
            let rp = cred.get("rpId").and_then(Value::as_str).unwrap_or_default();
            if !rp.eq_ignore_ascii_case(&c.req.rp_id) {
                continue;
            }
            let count =
                cred.get("signCount").and_then(Value::as_u64).unwrap_or(0).min(u64::from(u32::MAX)) as u32;
            match &c.req.op {
                Op::Create { user, .. } if !c.loaded.contains(&id) => {
                    let text = |k: &str, or: &str| {
                        cred.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(or).to_owned()
                    };
                    let key = cred.get("privateKey").and_then(Value::as_str).and_then(request::b64_decode);
                    let Some(private_key) = key.map(Zeroizing::new) else { continue };
                    let passkey = Passkey {
                        credential_id: id,
                        rp_id: c.req.rp_id.clone(),
                        user_handle: cred
                            .get("userHandle")
                            .and_then(Value::as_str)
                            .and_then(request::b64_decode)
                            .unwrap_or_else(|| user.id.clone()),
                        user_name: text("userName", &user.name),
                        user_display_name: text("userDisplayName", &user.display_name),
                        private_key: private_key.to_vec(),
                        sign_count: count,
                        backup_eligible: cred
                            .get("backupEligibility")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        backup_state: cred.get("backupState").and_then(Value::as_bool).unwrap_or(false),
                        last_used: 0,
                    };
                    match vault.add_passkey(passkey) {
                        Ok(_) => tracing::info!(rp = %c.req.rp_id, "passkeys: passkey saved"),
                        Err(e) => tracing::warn!("passkeys: saving the passkey failed: {e}"),
                    }
                }
                Op::Get { .. } => {
                    let Some(entry) = vault.passkey_by_credential(&c.req.rp_id, &id) else { continue };
                    if c.chosen.as_deref() != Some(entry.id.as_str()) {
                        continue;
                    }
                    let entry = entry.id.clone();
                    match vault.passkey_used(&entry, count) {
                        Ok(()) => tracing::info!(rp = %c.req.rp_id, count, "passkeys: signed in"),
                        Err(e) => tracing::warn!("passkeys: updating the passkey failed: {e}"),
                    }
                }
                Op::Create { .. } => {}
            }
        }
    }

    /// Something went wrong before the page's call: it gets NotAllowedError.
    fn fail(&mut self, view: ViewId) {
        let Some(c) = self.ceremonies.get(&view) else { return };
        if matches!(c.stage, Stage::Prompt | Stage::Queued | Stage::Setup) {
            let id = c.req.id.clone();
            self.answer(view, &id, "deny");
        }
        self.close(view);
    }

    /// Removes the authenticator (and whatever it holds).
    fn close(&mut self, view: ViewId) {
        let Some(c) = self.ceremonies.get_mut(&view) else { return };
        if matches!(c.stage, Stage::Prompt | Stage::Queued) {
            self.ceremonies.remove(&view);
            return;
        }
        c.stage = Stage::Closing;
        c.deadline = Instant::now() + Duration::from_secs(10);
        c.waiting.clear();
        c.unsent.clear();
        self.cdp(view, "WebAuthn.disable", json!({}));
    }

    /// The ceremony of `view` ends now (the page aborted, it navigated).
    fn end(&mut self, view: ViewId) {
        let Some(c) = self.ceremonies.get(&view) else { return };
        if matches!(c.stage, Stage::Prompt | Stage::Queued) {
            self.ceremonies.remove(&view);
            self.password = Zeroizing::default();
        } else if c.stage != Stage::Closing {
            self.close(view);
        }
    }

    /// The tab's address changed: requests of the page that was there are over.
    pub fn navigated(&mut self, view: ViewId, url: &str) {
        let page = |u: &str| u.split('#').next().unwrap_or(u).to_owned();
        if self.conditional.get(&view).is_some_and(|(_, u)| page(u) != page(url)) {
            self.conditional.remove(&view);
        }
        if self.ceremonies.get(&view).is_some_and(|c| page(&c.url) != page(url)) {
            self.end(view);
        }
    }

    /// The tab closed (its page and authenticator are gone with it).
    pub fn view_gone(&mut self, view: ViewId) {
        self.ceremonies.remove(&view);
        self.conditional.remove(&view);
        self.limits.remove(&view);
    }

    /// Gives up prompts nobody answers and calls that never end. Returns whether a prompt
    /// closed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let late: Vec<ViewId> =
            self.ceremonies.iter().filter(|(_, c)| now >= c.deadline).map(|(v, _)| *v).collect();
        let mut closed = false;
        for view in late {
            let Some(c) = self.ceremonies.get(&view) else { continue };
            tracing::info!(stage = ?c.stage, "passkeys: timed out");
            match c.stage {
                Stage::Prompt | Stage::Queued => {
                    closed = true;
                    let id = c.req.id.clone();
                    self.ceremonies.remove(&view);
                    self.answer(view, &id, "deny");
                }
                Stage::Closing => {
                    self.ceremonies.remove(&view);
                }
                _ => self.close(view),
            }
        }
        closed
    }

    /// Whether any tab is in a ceremony (the browser keeps ticking).
    pub fn busy(&self) -> bool {
        !self.ceremonies.is_empty()
    }

    /// Test runs (throwaway profiles only): `AXION_WEBAUTHN_ANSWER=allow|deny` answers every
    /// prompt as soon as it shows (allow: with the test account password, the first passkey).
    pub fn auto_answer(&mut self, config: &Config, passwords: &mut Passwords) {
        if std::env::var_os("AXION_PROFILE_DIR").is_none() {
            return;
        }
        let Some(answer) = std::env::var("AXION_WEBAUTHN_ANSWER").ok() else { return };
        let views: Vec<ViewId> =
            self.ceremonies.iter().filter(|(_, c)| c.stage == Stage::Prompt).map(|(v, _)| *v).collect();
        for view in views {
            if answer == "allow" {
                if !passwords.has_password() {
                    let _ = passwords.set_up_password(config, crate::passwords::TEST_PASSWORD);
                }
                for _ in 0..2 {
                    if self.ceremonies.get(&view).is_some_and(|c| c.stage == Stage::Prompt) {
                        self.password = Zeroizing::new(crate::passwords::TEST_PASSWORD.to_owned());
                        tracing::info!("passkeys: test answer: allow");
                        self.prompt_action(config, passwords, view, PromptAction::Confirm(0));
                    }
                }
                if self.ceremonies.get(&view).is_some_and(|c| c.stage == Stage::Prompt) {
                    // Nothing to sign in with.
                    self.prompt_action(config, passwords, view, PromptAction::Cancel);
                }
            } else {
                tracing::info!("passkeys: test answer: deny");
                self.prompt_action(config, passwords, view, PromptAction::Cancel);
            }
        }
    }
}

fn step_of(method: &str) -> Step {
    match method {
        "WebAuthn.enable" => Step::Enable,
        "WebAuthn.addVirtualAuthenticator" => Step::AddAuthenticator,
        "WebAuthn.addCredential" => Step::AddCredential,
        "WebAuthn.getCredentials" => Step::GetCredentials,
        _ => Step::Disable,
    }
}

/// The error message of a DevTools error answer (never the whole answer).
fn error_text(result: &str) -> String {
    serde_json::from_str::<Value>(result)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_default()
}

/// Whether the prompt asks for the account password: always while locked, when Settings says
/// so, and when the site requires user verification.
fn needs_password(config: &Config, passwords: &Passwords, c: &Ceremony) -> bool {
    !passwords.is_unlocked() || config.passkeys.require_unlock || c.req.uv_required()
}

/// What a sign-in prompt offers: the site's passkeys the request allows (empty while locked).
fn sign_in_ask(passwords: &Passwords, req: &Request) -> Ask {
    let Some(vault) = passwords.vault().filter(|v| v.is_unlocked()) else {
        return Ask::SignIn(Vec::new());
    };
    let Op::Get { allow, .. } = &req.op else { return Ask::NoPasskey };
    let ids: Vec<String> = vault
        .passkeys_for(&req.rp_id)
        .into_iter()
        .filter(|p| allow.is_empty() || allow.iter().any(|d| d.id == p.data.credential_id))
        .map(|p| p.id.clone())
        .collect();
    if ids.is_empty() { Ask::NoPasskey } else { Ask::SignIn(ids) }
}

/// The passkeys the authenticator gets: the one picked (sign-in) or the site's passkeys it
/// wants excluded (creation, so Chromium answers InvalidStateError as it should). Never more.
fn to_load(passwords: &Passwords, c: &Ceremony) -> Vec<Passkey> {
    let Some(vault) = passwords.vault().filter(|v| v.is_unlocked()) else { return Vec::new() };
    match &c.req.op {
        Op::Get { .. } => {
            c.chosen.iter().filter_map(|id| vault.passkey(id)).map(|p| p.data.clone()).collect()
        }
        Op::Create { exclude, .. } => exclude
            .iter()
            .filter_map(|d| vault.passkey_by_credential(&c.req.rp_id, &d.id))
            .map(|p| p.data.clone())
            .collect(),
    }
}

fn add_credential_params(authenticator: &str, p: &Passkey) -> Zeroizing<String> {
    let mut credential = json!({
        "credentialId": request::b64(&p.credential_id),
        "isResidentCredential": true,
        "rpId": p.rp_id,
        "privateKey": request::b64(&p.private_key),
        "signCount": p.sign_count,
        "backupEligibility": p.backup_eligible,
        "backupState": p.backup_state,
        "userName": p.user_name,
        "userDisplayName": p.user_display_name,
    });
    if !p.user_handle.is_empty() {
        credential["userHandle"] = Value::String(request::b64(&p.user_handle));
    }
    let params = json!({ "authenticatorId": authenticator, "credential": credential });
    let text = Zeroizing::new(params.to_string());
    let mut params = params;
    zero_value(&mut params);
    text
}

/// A parsed DevTools answer that may hold private keys: its strings are wiped when dropped.
struct Wiped(Value);

impl Drop for Wiped {
    fn drop(&mut self) {
        zero_value(&mut self.0);
    }
}

/// Overwrites the strings of a JSON value (they held a private key).
fn zero_value(value: &mut Value) {
    use zeroize::Zeroize;
    match value {
        Value::String(s) => s.zeroize(),
        Value::Array(a) => a.iter_mut().for_each(zero_value),
        Value::Object(o) => o.values_mut().for_each(zero_value),
        _ => {}
    }
}

#[cfg(test)]
mod tests;

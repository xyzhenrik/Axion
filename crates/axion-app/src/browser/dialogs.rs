//! The browser's side of page dialogs and connection security: what Chromium asks the user
//! (JavaScript dialogs, "Leave site?", HTTP logins, certificate errors, client certificates,
//! file choosers), HTTPS-first, the lock in the address field with its page info popover, and
//! the DNT / GPC headers. The sheet is `crate::dialogs`, the HTTPS rules `crate::interstitial`,
//! the popover `screens::popovers::page_info`.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use axion_engine::{CertErrorKind, DialogAnswer, DialogId, DialogRequest, FileChooserRequest, JsDialogKind};
use axion_i18n::tr_fmt;

use super::screens::popovers::{Kind as PopoverKind, page_info};
use super::*;
use crate::dialogs::{
    ButtonSpec, ChoiceSpec, DialogQueue, FieldSpec, FloodGuard, SheetAction, SheetView, Tone, cut_message,
    origin_host,
};
use crate::filechooser::{self, Answer};
use crate::interstitial::{HttpsState, certificate_texts};

/// Questions the browser asks itself (HTTPS-only's "no HTTPS" page) have ids of their own.
const LOCAL_ID_BASE: u64 = 1 << 62;
/// How often the lock of a loading page is looked at again.
const LOCK_RECHECK: Duration = Duration::from_millis(400);

/// What waits in the sheet's queue.
#[derive(Clone, Debug)]
pub(super) enum Pending {
    Engine {
        request: DialogRequest,
        offer_suppress: bool,
    },
    /// HTTPS-only: the site has no HTTPS; continue over HTTP?
    NoHttps {
        http_url: String,
        host: String,
    },
}

/// The dialogs state of the browser (a field of [`Browser`]).
pub(super) struct DialogsUi {
    /// What the dialog shows now (`None`: no dialog).
    pub view: Option<SheetView>,
    /// What its text fields hold (the kit edits them).
    pub fields: Vec<String>,
    /// Its check row is ticked.
    pub toggled: bool,
    pub https: HttpsState,
    queue: DialogQueue<Pending>,
    shown: Option<(ViewId, DialogId)>,
    flood: HashMap<ViewId, FloodGuard>,
    choosers: Vec<(ViewId, DialogId, Receiver<Answer>)>,
    waker: Option<axion_engine::cef::Waker>,
    /// Failed logins per (view, host, realm): (window start, asks).
    auth_asks: HashMap<(ViewId, String, String), (Instant, u32)>,
    /// The certificate sheet shows the certificate's details.
    details: bool,
    selected: usize,
    next_local: u64,
    /// The lock as last set: (view, url, loading).
    lock_key: Option<(Option<ViewId>, String, bool)>,
    lock_checked: Instant,
    /// The privacy headers last handed to the engine.
    headers: Option<(bool, bool)>,
    /// Hosts whose certificate error the user clicked through, per view.
    proceeded: HashMap<ViewId, Vec<String>>,
}

impl DialogsUi {
    /// `view` moves to another window (`to`): the certificate errors clicked through for it
    /// go with it, and so does every question its page is waiting on: queued dialogs
    /// (alert, confirm, prompt, "Leave site?", logins, certificates) show in `to` once the tab
    /// is shown there, open file choosers are answered there, and a sheet this window shows
    /// for it closes here (`dialogs_sync_sheet`).
    pub(super) fn move_view(&mut self, view: ViewId, to: &mut Self) {
        if let Some(hosts) = self.proceeded.remove(&view) {
            to.proceeded.insert(view, hosts);
        }
        if let Some(guard) = self.flood.remove(&view) {
            to.flood.insert(view, guard);
        }
        for (id, pending) in self.queue.take_view(view) {
            to.queue.push(view, id, pending);
        }
        if self.shown.is_some_and(|(v, _)| v == view) {
            self.shown = None;
        }
        let (moving, staying): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.choosers).into_iter().partition(|(v, ..)| *v == view);
        self.choosers = staying;
        to.choosers.extend(moving);
        let asks: Vec<_> = self.auth_asks.keys().filter(|(v, ..)| *v == view).cloned().collect();
        for key in asks {
            if let Some(entry) = self.auth_asks.remove(&key) {
                to.auth_asks.insert(key, entry);
            }
        }
    }

    pub fn build(https: HttpsState, waker: Option<axion_engine::cef::Waker>) -> Self {
        Self {
            view: None,
            fields: Vec::new(),
            toggled: false,
            https,
            queue: DialogQueue::new(),
            shown: None,
            flood: HashMap::new(),
            choosers: Vec::new(),
            waker,
            auth_asks: HashMap::new(),
            details: false,
            selected: 0,
            next_local: 0,
            lock_key: None,
            lock_checked: Instant::now(),
            headers: None,
            proceeded: HashMap::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.view.is_some()
    }
}

fn auto_answer(kind: JsDialogKind) -> DialogAnswer {
    // Alerts are acknowledged, confirmations and prompts declined, a page may be left.
    let ok = matches!(kind, JsDialogKind::Alert | JsDialogKind::BeforeUnload { .. });
    DialogAnswer::Js { ok, text: String::new() }
}

/// What a request's sheet shows (the buttons' order is what [`answer_for`] expects).
pub(super) fn sheet_view(config: &Config, pending: &Pending, details: bool, selected: usize) -> SheetView {
    let security = &config.security;
    match pending {
        Pending::NoHttps { host, .. } => SheetView {
            icon: Some(Icon::LockOpen),
            warning: true,
            title: tr("This site doesn't support HTTPS").to_owned(),
            lines: vec![
                tr_fmt!(
                    "{host} can only be loaded without encryption. Anything you send to it, passwords included, can be read by others on the network.",
                    host = host
                ),
                tr("HTTPS-only mode is on in Settings.").to_owned(),
            ],
            buttons: vec![
                ButtonSpec::new(tr("Go Back").to_owned(), Tone::Accent),
                ButtonSpec::new(tr("Continue over HTTP").to_owned(), Tone::Destructive),
            ],
            stacked: true,
            ..SheetView::default()
        },
        Pending::Engine { request, offer_suppress } => match request {
            DialogRequest::Js { origin, kind, message, default_text } => {
                let message = cut_message(message, security.dialog_max_chars as usize);
                let host = origin_host(origin);
                let title = match kind {
                    JsDialogKind::BeforeUnload { reload: true } => tr("Reload site?").to_owned(),
                    JsDialogKind::BeforeUnload { reload: false } => tr("Leave site?").to_owned(),
                    _ if host.is_empty() => tr("This page says").to_owned(),
                    _ => tr_fmt!("{host} says", host = host),
                };
                let mut view = SheetView { icon: Some(Icon::Globe), title, ..SheetView::default() };
                match kind {
                    JsDialogKind::BeforeUnload { reload } => {
                        view.lines = vec![if message.is_empty() {
                            tr("Changes you made may not be saved.").to_owned()
                        } else {
                            message
                        }];
                        let leave = if *reload { tr("Reload").to_owned() } else { tr("Leave").to_owned() };
                        view.buttons = vec![
                            ButtonSpec::new(tr("Stay").to_owned(), Tone::Accent),
                            ButtonSpec::new(leave, Tone::Destructive),
                        ];
                    }
                    JsDialogKind::Alert => {
                        view.lines = vec![message];
                        view.buttons = vec![ButtonSpec::new(tr("OK").to_owned(), Tone::Accent)];
                    }
                    JsDialogKind::Confirm => {
                        view.lines = vec![message];
                        view.buttons = vec![
                            ButtonSpec::new(tr("Cancel").to_owned(), Tone::Plain),
                            ButtonSpec::new(tr("OK").to_owned(), Tone::Accent),
                        ];
                    }
                    JsDialogKind::Prompt => {
                        view.lines = vec![message];
                        view.fields = vec![FieldSpec {
                            placeholder: String::new(),
                            secret: false,
                            text: default_text.clone(),
                        }];
                        view.buttons = vec![
                            ButtonSpec::new(tr("Cancel").to_owned(), Tone::Plain),
                            ButtonSpec::new(tr("OK").to_owned(), Tone::Accent),
                        ];
                    }
                }
                if *offer_suppress {
                    view.toggle = Some((tr("Prevent this page from showing more dialogs").to_owned(), false));
                }
                view
            }
            DialogRequest::Auth { host, realm, scheme, origin, proxy, .. } => {
                let shown_host = if host.is_empty() { origin_host(origin) } else { host.clone() };
                let mut lines = Vec::new();
                if !realm.is_empty() {
                    lines.push(tr_fmt!("The site says: “{realm}”", realm = realm));
                }
                // Basic logins over plain HTTP travel in the clear.
                if scheme.eq_ignore_ascii_case("basic") && origin.starts_with("http://") {
                    lines.push(
                        tr("This connection is not encrypted: your login can be read by others.").to_owned(),
                    );
                }
                SheetView {
                    icon: Some(Icon::Key),
                    title: if *proxy {
                        tr_fmt!("The proxy {host} asks you to sign in", host = shown_host)
                    } else {
                        tr_fmt!("Sign in to {host}", host = shown_host)
                    },
                    lines,
                    fields: vec![
                        FieldSpec {
                            placeholder: tr("User Name").to_owned(),
                            secret: false,
                            text: String::new(),
                        },
                        FieldSpec {
                            placeholder: tr("Password").to_owned(),
                            secret: true,
                            text: String::new(),
                        },
                    ],
                    buttons: vec![
                        ButtonSpec::new(tr("Cancel").to_owned(), Tone::Plain),
                        ButtonSpec::new(tr("Sign In").to_owned(), Tone::Accent),
                    ],
                    ..SheetView::default()
                }
            }
            DialogRequest::CertificateError { host, kind, code, cert, .. } => {
                let (title, why) = certificate_texts(*kind, host);
                let mut view = SheetView {
                    icon: Some(Icon::Warning),
                    warning: true,
                    title,
                    lines: vec![why],
                    wide: details,
                    stacked: true,
                    ..SheetView::default()
                };
                let proceed = security.certificate_allow_proceed
                    && !(kind.is_fatal() && security.certificate_block_revoked);
                view.buttons = vec![
                    ButtonSpec::new(tr("Back to Safety").to_owned(), Tone::Accent),
                    ButtonSpec::new(
                        if details { tr("Hide Details").to_owned() } else { tr("Show Details").to_owned() },
                        Tone::Plain,
                    ),
                ];
                if proceed {
                    view.buttons.push(ButtonSpec::new(
                        tr_fmt!("Continue to {host} (unsafe)", host = host),
                        Tone::Destructive,
                    ));
                }
                if details {
                    view.details = page_info::certificate_lines(cert, "");
                    view.details.push((tr("Error").to_owned(), format!("net::ERR_CERT ({code})")));
                }
                view
            }
            DialogRequest::ClientCertificate { host, certs, .. } => SheetView {
                icon: Some(Icon::Key),
                title: tr_fmt!("{host} asks for a certificate", host = host),
                lines: vec![tr("Choose the certificate that identifies you to this site.").to_owned()],
                choices: certs
                    .iter()
                    .map(|c| ChoiceSpec {
                        title: if c.subject.is_empty() {
                            tr("Certificate").to_owned()
                        } else {
                            c.subject.clone()
                        },
                        subtitle: if c.issuer.is_empty() {
                            String::new()
                        } else {
                            tr_fmt!("Issued by {issuer}", issuer = c.issuer)
                        },
                    })
                    .collect(),
                selected: Some(selected.min(certs.len().saturating_sub(1))),
                buttons: vec![
                    ButtonSpec::new(tr("Cancel").to_owned(), Tone::Plain),
                    ButtonSpec::new(tr("Continue").to_owned(), Tone::Accent),
                ],
                ..SheetView::default()
            },
            DialogRequest::FileChooser(_) => SheetView::default(),
        },
    }
}

/// The answer a button of `request`'s sheet stands for (`fields`: what the text fields hold).
pub(super) fn answer_for(
    request: &DialogRequest,
    button: usize,
    fields: &[String],
    selected: usize,
) -> DialogAnswer {
    let text = |i: usize| fields.get(i).cloned().unwrap_or_default();
    match request {
        DialogRequest::Js { kind: JsDialogKind::Alert, .. } => {
            DialogAnswer::Js { ok: true, text: String::new() }
        }
        DialogRequest::Js { kind, .. } => {
            let ok = button == 1;
            // "Stay" is the first button of "Leave site?", "Cancel" of the others.
            let _ = kind;
            DialogAnswer::Js { ok, text: if ok { text(0) } else { String::new() } }
        }
        DialogRequest::Auth { .. } => {
            if button == 1 {
                DialogAnswer::Auth(Some((text(0), text(1))))
            } else {
                DialogAnswer::Auth(None)
            }
        }
        DialogRequest::CertificateError { .. } => DialogAnswer::Proceed(button == 2),
        DialogRequest::ClientCertificate { .. } => {
            DialogAnswer::ClientCertificate((button == 1).then_some(selected))
        }
        DialogRequest::FileChooser(_) => DialogAnswer::Files(None),
    }
}

/// The answer Escape stands for.
pub(super) fn cancel_answer(request: &DialogRequest) -> DialogAnswer {
    match request {
        DialogRequest::Js { kind: JsDialogKind::Alert, .. } => {
            DialogAnswer::Js { ok: true, text: String::new() }
        }
        DialogRequest::Js { .. } => DialogAnswer::Js { ok: false, text: String::new() },
        DialogRequest::Auth { .. } => DialogAnswer::Auth(None),
        DialogRequest::CertificateError { .. } => DialogAnswer::Proceed(false),
        DialogRequest::ClientCertificate { .. } => DialogAnswer::ClientCertificate(None),
        DialogRequest::FileChooser(_) => DialogAnswer::Files(None),
    }
}

/// The button Enter presses.
pub(super) fn primary_button(request: &DialogRequest) -> usize {
    match request {
        DialogRequest::Js { kind: JsDialogKind::Alert, .. } | DialogRequest::CertificateError { .. } => 0,
        // "Stay" is the safe, accented default of "Leave site?"; the others confirm.
        DialogRequest::Js { kind: JsDialogKind::BeforeUnload { .. }, .. } => 0,
        _ => 1,
    }
}

impl Browser {
    // ---- engine events -----------------------------------------------------------------

    pub(super) fn dialog_requested(&mut self, view: ViewId, id: DialogId, request: DialogRequest) {
        tracing::info!(?view, ?id, "dialog requested");
        if find_tab(&self.tabs, &self.parked, view).is_none() {
            // Not a tab (an extension's popup, the Playlist's views): nobody to ask.
            self.engine.answer_dialog(view, id, cancel_answer(&request));
            return;
        }
        let security = self.config.security.clone();
        let mut offer = false;
        match &request {
            DialogRequest::Js { kind, .. } => {
                let before_unload = matches!(kind, JsDialogKind::BeforeUnload { .. });
                let muted = self.dialogs.flood.get(&view).is_some_and(FloodGuard::is_muted);
                let off = if before_unload { !security.beforeunload_prompt } else { !security.js_dialogs };
                if off || muted {
                    self.engine.answer_dialog(view, id, auto_answer(*kind));
                    return;
                }
                if !before_unload {
                    let window = Duration::from_secs(u64::from(security.dialog_flood_window_s));
                    offer = self.dialogs.flood.entry(view).or_default().record(
                        Instant::now(),
                        security.dialog_flood_after,
                        window,
                    );
                }
            }
            DialogRequest::Auth { host, realm, .. } => {
                if !security.http_auth_prompt || self.auth_exhausted(view, host, realm) {
                    self.engine.answer_dialog(view, id, DialogAnswer::Auth(None));
                    return;
                }
            }
            DialogRequest::CertificateError { .. } => {
                if !security.certificate_interstitial {
                    self.engine.answer_dialog(view, id, DialogAnswer::Proceed(false));
                    return;
                }
            }
            DialogRequest::ClientCertificate { .. } => {
                if !security.client_certificates {
                    self.engine.answer_dialog(view, id, DialogAnswer::ClientCertificate(None));
                    return;
                }
                self.dialogs.selected = 0;
            }
            DialogRequest::FileChooser(request) => {
                self.open_file_chooser(view, id, request.clone());
                return;
            }
        }
        self.dialogs.queue.push(view, id, Pending::Engine { request, offer_suppress: offer });
        self.dialogs_sync_sheet();
    }

    /// A login the site keeps refusing is given up on after `http_auth_retries` asks.
    fn auth_exhausted(&mut self, view: ViewId, host: &str, realm: &str) -> bool {
        let now = Instant::now();
        let entry =
            self.dialogs.auth_asks.entry((view, host.to_owned(), realm.to_owned())).or_insert((now, 0));
        if now.duration_since(entry.0) > Duration::from_secs(120) {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 > self.config.security.http_auth_retries + 1
    }

    pub(super) fn dialog_cancelled(&mut self, view: ViewId, id: DialogId) {
        if self.dialogs.queue.take(view, id).is_some() && self.dialogs.shown == Some((view, id)) {
            self.dialogs.shown = None;
        }
        self.dialogs.choosers.retain(|(v, i, _)| !(*v == view && *i == id));
        self.dialogs_sync_sheet();
    }

    /// The tab navigated: the page's dialog count starts over; a typed page's lock is looked at.
    pub(super) fn dialogs_navigated(&mut self, view: ViewId, _url: &str) {
        if let Some(flood) = self.dialogs.flood.get_mut(&view) {
            flood.reset();
        }
        self.dialogs.auth_asks.retain(|(v, ..), _| *v != view);
        self.dialogs.lock_key = None;
    }

    pub(super) fn dialogs_load_state(&mut self, view: ViewId, loading: bool) {
        self.dialogs.lock_key = None;
        if !loading && let Some(url) = find_tab(&self.tabs, &self.parked, view).map(|t| t.url.clone()) {
            self.dialogs.https.loaded(&url);
        }
    }

    /// Whether a dialog of `view` waits for the user (a sign-in, a certificate decision ...).
    pub(super) fn dialogs_pending(&self, view: ViewId) -> bool {
        self.dialogs.queue.first_of(view).is_some()
    }

    pub(super) fn dialogs_closed(&mut self, view: ViewId) {
        self.dialogs.flood.remove(&view);
        self.dialogs.proceeded.remove(&view);
        self.dialogs.queue.take_view(view);
        self.dialogs.choosers.retain(|(v, ..)| *v != view);
        if self.dialogs.shown.is_some_and(|(v, _)| v == view) {
            self.dialogs.shown = None;
        }
        self.dialogs_sync_sheet();
    }

    /// A main-frame load failed: an upgraded address falls back to HTTP (or asks, in HTTPS-only).
    pub(super) fn load_failed(&mut self, view: ViewId, url: &str, code: i32) {
        tracing::info!(?view, %url, code, "page load failed");
        let Some(fallback) = self.dialogs.https.failed(url, code, Instant::now()) else {
            self.load_error_failed(view, url, code);
            return;
        };
        // The HTTP address is a navigation of its own: its timeout starts now.
        self.load_errors.watch.end(view);
        if fallback.only {
            self.dialogs.next_local += 1;
            let id = DialogId(LOCAL_ID_BASE + self.dialogs.next_local);
            self.dialogs.queue.push(
                view,
                id,
                Pending::NoHttps { http_url: fallback.http_url, host: fallback.host },
            );
            self.dialogs_sync_sheet();
        } else {
            tracing::info!(host = %fallback.host, "no HTTPS: loading over HTTP");
            self.engine.navigate(view, &fallback.http_url);
            self.load_errors.watch.start(view, &fallback.http_url, Instant::now());
        }
    }

    fn open_file_chooser(&mut self, view: ViewId, id: DialogId, request: FileChooserRequest) {
        tracing::info!(?view, mode = ?request.mode, "file chooser");
        let receiver = filechooser::spawn(
            request,
            self.config.downloads.save_without_dialog,
            self.dialogs.waker.clone(),
        );
        self.dialogs.choosers.push((view, id, receiver));
    }

    // ---- the sheet ---------------------------------------------------------------------

    /// Shows the first queued dialog of the active tab (or none), when that is not what the
    /// sheet shows already.
    pub(super) fn dialogs_sync_sheet(&mut self) {
        let active = self.active_view().filter(|_| !self.is_locked());
        let want = active.and_then(|v| self.dialogs.queue.first_of(v)).map(|(v, id, _)| (*v, *id));
        if want == self.dialogs.shown && want.is_some() == self.dialogs.is_open() {
            return;
        }
        self.dialogs.shown = want;
        match want {
            Some((view, id)) => {
                let Some((_, _, pending)) = self.dialogs.queue.first_of(view).filter(|(_, i, _)| *i == id)
                else {
                    return;
                };
                let view_model =
                    sheet_view(&self.config, pending, self.dialogs.details, self.dialogs.selected);
                // Anything else on top of the page makes way.
                self.close_popovers_for_sheet();
                self.dialogs.fields = view_model.fields.iter().map(|f| f.text.clone()).collect();
                self.dialogs.toggled = view_model.toggle.as_ref().is_some_and(|t| t.1);
                self.dialogs.view = Some(view_model);
                self.kit.invalidate();
                self.engine.set_focus(view, false);
            }
            None => {
                self.dialogs.details = false;
                self.dialogs.view = None;
            }
        }
    }

    fn close_popovers_for_sheet(&mut self) {
        self.close_popovers();
        self.context_menus.close();
    }

    /// A click in the sheet.
    pub(super) fn dialog_clicked(&mut self, action: SheetAction) {
        match action {
            SheetAction::Choice(i) => {
                self.dialogs.selected = i;
                if let Some(view) = &mut self.dialogs.view {
                    view.selected = Some(i);
                }
            }
            SheetAction::Button(i) => self.dialog_button(i),
        }
    }

    /// Enter in the sheet's fields, or Enter with the sheet open.
    pub(super) fn dialog_primary(&mut self) {
        let Some((view, id)) = self.dialogs.shown else { return };
        let button = match self.dialogs.queue.first_of(view).filter(|(_, i, _)| *i == id).map(|(_, _, p)| p) {
            Some(Pending::Engine { request, .. }) => primary_button(request),
            Some(Pending::NoHttps { .. }) => 0,
            None => return,
        };
        self.dialog_button(button);
    }

    /// Escape in the sheet.
    pub(super) fn dialog_escape(&mut self) {
        let Some((view, id)) = self.dialogs.shown else { return };
        let Some(pending) = self.dialogs.queue.take(view, id) else { return };
        self.dialogs.shown = None;
        match pending {
            Pending::Engine { request, .. } => self.engine.answer_dialog(view, id, cancel_answer(&request)),
            Pending::NoHttps { .. } => {}
        }
        self.dialogs_sync_sheet();
    }

    fn dialog_button(&mut self, i: usize) {
        let Some((view, id)) = self.dialogs.shown else { return };
        let Some((_, _, pending)) = self.dialogs.queue.first_of(view).filter(|(_, d, _)| *d == id) else {
            return;
        };
        // Show / Hide Details only changes the sheet.
        if let Pending::Engine { request: DialogRequest::CertificateError { .. }, .. } = pending
            && i == 1
        {
            self.dialogs.details = !self.dialogs.details;
            self.dialogs.shown = None;
            self.dialogs_sync_sheet();
            return;
        }
        let fields = self.dialogs.fields.clone();
        let toggled = self.dialogs.toggled;
        let selected = self.dialogs.selected;
        let Some(pending) = self.dialogs.queue.take(view, id) else { return };
        self.dialogs.shown = None;
        match pending {
            Pending::NoHttps { http_url, host } => {
                if i == 1 {
                    self.dialogs.https.allow_http(&host, Instant::now());
                    self.engine.navigate(view, &http_url);
                }
            }
            Pending::Engine { request, .. } => {
                if toggled {
                    self.dialogs.flood.entry(view).or_default().mute();
                }
                let answer = answer_for(&request, i, &fields, selected);
                if let (DialogRequest::CertificateError { host, .. }, DialogAnswer::Proceed(true)) =
                    (&request, &answer)
                {
                    self.dialogs.proceeded.entry(view).or_default().push(host.clone());
                }
                self.engine.answer_dialog(view, id, answer);
            }
        }
        self.dialogs_sync_sheet();
    }

    // ---- every frame -------------------------------------------------------------------

    pub(super) fn dialogs_tick(&mut self) {
        self.dialogs_sync_sheet();
        self.poll_file_choosers();
        self.sync_privacy_headers();
        self.upgrade_timeout();
        self.load_errors_tick();
        self.sync_lock();
    }

    /// A file dialog (a download's "save as" too) is waiting for the user.
    pub(super) fn file_chooser_open(&self) -> bool {
        !self.dialogs.choosers.is_empty()
    }

    fn poll_file_choosers(&mut self) {
        let mut done = Vec::new();
        self.dialogs.choosers.retain(|(view, id, receiver)| match receiver.try_recv() {
            Ok(chosen) => {
                done.push((*view, *id, chosen));
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                done.push((*view, *id, Answer { chosen: None, fallback: false }));
                false
            }
        });
        if !done.is_empty() {
            // The answer lets a waiting download go on: the watchdog gives it time to report.
            self.downloads.borrow_mut().touch_seen();
        }
        for (view, id, answer) in done {
            self.engine.answer_dialog(view, id, DialogAnswer::Files(answer.chosen));
            // No file dialog here: the file goes to the suggested path, and the downloads list
            // opens so the user sees where it went.
            if answer.fallback && !self.downloads_ui.popover && !self.downloads_ui.sheet {
                self.toggle_downloads_popover();
            }
        }
    }

    /// GPC: handed to the engine when it changes (DNT is never sent).
    fn sync_privacy_headers(&mut self) {
        let want = (false, self.config.security.send_gpc);
        if self.dialogs.headers != Some(want) {
            self.engine.set_privacy_headers(want.0, want.1);
            self.dialogs.headers = Some(want);
        }
        let mode = self.config.security.https_mode;
        let keep = Duration::from_secs(u64::from(self.config.security.https_fallback_minutes) * 60);
        if self.dialogs.https.mode() != mode {
            self.dialogs.https.configure(mode, keep);
        }
    }

    /// HTTPS-first waits `https_fallback_s` for the secure address before it tries HTTP.
    fn upgrade_timeout(&mut self) {
        let Some(tab) = self.tabs.active().filter(|t| t.loading) else { return };
        let view = tab.view;
        let limit = Duration::from_secs(u64::from(self.config.security.https_fallback_s.max(1)));
        let Some(url) = self.dialogs.https.expired(Instant::now(), limit).into_iter().next() else { return };
        // Only a page that has not got anywhere yet is given up on.
        if tab.progress > 0.2 {
            return;
        }
        tracing::info!(%url, "the secure address did not answer in time");
        self.engine.stop(view);
        self.load_failed(view, &url, -118);
    }

    // ---- the lock and page info --------------------------------------------------------

    /// The lock in the address field follows the active page.
    fn sync_lock(&mut self) {
        let Some((view, url, loading)) = self.tabs.active().map(|t| (t.view, t.url.clone(), t.loading))
        else {
            self.toolbar_ui.page_info = None;
            return;
        };
        let key = (Some(view), url.clone(), loading);
        let stale = loading && self.dialogs.lock_checked.elapsed() > LOCK_RECHECK;
        if self.dialogs.lock_key.as_ref() == Some(&key) && !stale {
            return;
        }
        self.dialogs.lock_key = Some(key);
        self.dialogs.lock_checked = Instant::now();
        let info = self.engine.security_info(view);
        let connection = page_info::connection_of(&url, info.as_ref());
        let mixed = info.as_ref().map(|i| i.mixed).unwrap_or_default();
        // A secure address that has not been secured yet (still connecting, or waiting for a
        // certificate decision) shows no lock rather than a wrong one.
        let unconfirmed = loading && url.starts_with("https://") && info.as_ref().is_none_or(|i| !i.secure);
        let look = page_info::lock_look(connection, mixed, self.config.security.mixed_content_note)
            .filter(|_| !unconfirmed);
        // Start and empty pages have no lock.
        let look = look.filter(|_| url.starts_with("http://") || url.starts_with("https://"));
        // A page that could not be loaded has no connection to speak of.
        let look = look.filter(|_| !self.tabs.active().is_some_and(|t| t.error.is_some()));
        self.toolbar_ui.page_info = look;
    }

    /// Opens or closes page info (from the page menu's place).
    pub(super) fn toggle_page_info(&mut self) {
        if self.popover_open(PopoverKind::PageInfo) {
        } else if self.tabs.active().is_some() {
            self.open_page_info_from(PopoverKind::PageMenu);
        }
    }

    /// Whether the user clicked through a certificate error for `host` in `view`.
    pub(in crate::browser) fn cert_proceeded(&self, view: ViewId, host: &str) -> bool {
        self.dialogs.proceeded.get(&view).is_some_and(|hosts| hosts.iter().any(|h| h == host))
    }

    /// Test aid: `--open=dialog-*` raises the sheets without a page.
    pub(super) fn open_dialog_for_test(&mut self, what: &str) {
        let Some(view) = self.active_view() else { return };
        // `dialog-answer:N` presses button N of the sheet shown (the click a test cannot make).
        if let Some(n) = what.strip_prefix("dialog-answer:").and_then(|n| n.parse().ok()) {
            self.dialog_button(n);
            return;
        }
        // `dialog-file` clicks the page's first file input (as a user's click would).
        if what == "dialog-file" {
            self.engine.run_script(view, "document.querySelector('input[type=file]').click()", true);
            return;
        }
        // `dialog-login:USER:PASSWORD` types a login into the sheet shown and presses Sign In.
        if let Some(login) = what.strip_prefix("dialog-login:")
            && let Some((user, password)) = login.split_once(':')
        {
            for (i, text) in [user, password].into_iter().enumerate() {
                if let Some(field) = self.dialogs.fields.get_mut(i) {
                    *field = text.to_owned();
                }
            }
            self.dialog_button(1);
            return;
        }
        let request = match what {
            "dialog-cert" => DialogRequest::CertificateError {
                url: "https://self-signed.test/".into(),
                host: "self-signed.test".into(),
                kind: CertErrorKind::UntrustedIssuer,
                code: -202,
                cert: axion_engine::CertSummary {
                    subject: "CN=self-signed.test".into(),
                    issuer: "CN=self-signed.test".into(),
                    valid_from: 1_767_225_600,
                    valid_to: 1_798_761_600,
                    sha256: "AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89".into(),
                    ..axion_engine::CertSummary::default()
                },
            },
            "dialog-auth" => DialogRequest::Auth {
                host: "example.com".into(),
                port: 443,
                realm: "Staging".into(),
                scheme: "basic".into(),
                origin: "http://example.com".into(),
                proxy: false,
            },
            "dialog-prompt" => DialogRequest::Js {
                origin: "https://example.com".into(),
                kind: JsDialogKind::Prompt,
                message: "What is your name?".into(),
                default_text: "Ada".into(),
            },
            "dialog-unload" => DialogRequest::Js {
                origin: String::new(),
                kind: JsDialogKind::BeforeUnload { reload: false },
                message: String::new(),
                default_text: String::new(),
            },
            "dialog-client-cert" => DialogRequest::ClientCertificate {
                host: "secure.example.com".into(),
                port: 443,
                certs: vec![
                    axion_engine::CertSummary {
                        subject: "CN=Ada Lovelace".into(),
                        issuer: "CN=Example CA".into(),
                        ..Default::default()
                    },
                    axion_engine::CertSummary {
                        subject: "CN=Work".into(),
                        issuer: "CN=Corp CA".into(),
                        ..Default::default()
                    },
                ],
            },
            _ => DialogRequest::Js {
                origin: "https://example.com".into(),
                kind: JsDialogKind::Confirm,
                message: "Delete this item?".into(),
                default_text: String::new(),
            },
        };
        self.dialogs.next_local += 1;
        let id = DialogId(LOCAL_ID_BASE + self.dialogs.next_local);
        self.dialogs.queue.push(
            view,
            id,
            Pending::Engine { request, offer_suppress: what == "dialog-flood" },
        );
        self.dialogs_sync_sheet();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn js(kind: JsDialogKind) -> DialogRequest {
        DialogRequest::Js {
            origin: "https://a.b".into(),
            kind,
            message: "m".into(),
            default_text: String::new(),
        }
    }

    fn cert() -> DialogRequest {
        DialogRequest::CertificateError {
            url: "https://a.b/".into(),
            host: "a.b".into(),
            kind: CertErrorKind::UntrustedIssuer,
            code: -202,
            cert: Default::default(),
        }
    }

    #[test]
    fn js_buttons_map_to_answers() {
        let ok = |ok, text: &str| DialogAnswer::Js { ok, text: text.into() };
        assert_eq!(answer_for(&js(JsDialogKind::Alert), 0, &[], 0), ok(true, ""));
        assert_eq!(answer_for(&js(JsDialogKind::Confirm), 0, &[], 0), ok(false, ""));
        assert_eq!(answer_for(&js(JsDialogKind::Confirm), 1, &[], 0), ok(true, ""));
        assert_eq!(answer_for(&js(JsDialogKind::Prompt), 1, &["Ada".into()], 0), ok(true, "Ada"));
        assert_eq!(answer_for(&js(JsDialogKind::Prompt), 0, &["Ada".into()], 0), ok(false, ""));
        let unload = js(JsDialogKind::BeforeUnload { reload: false });
        assert_eq!(answer_for(&unload, 0, &[], 0), ok(false, ""));
        assert_eq!(answer_for(&unload, 1, &[], 0), ok(true, ""));
    }

    #[test]
    fn escape_declines_but_acknowledges_alerts() {
        assert_eq!(
            cancel_answer(&js(JsDialogKind::Alert)),
            DialogAnswer::Js { ok: true, text: String::new() }
        );
        assert_eq!(
            cancel_answer(&js(JsDialogKind::Confirm)),
            DialogAnswer::Js { ok: false, text: String::new() }
        );
        assert_eq!(cancel_answer(&cert()), DialogAnswer::Proceed(false));
    }

    #[test]
    fn enter_is_the_safe_button() {
        assert_eq!(primary_button(&js(JsDialogKind::Alert)), 0);
        assert_eq!(primary_button(&js(JsDialogKind::Confirm)), 1);
        assert_eq!(primary_button(&js(JsDialogKind::BeforeUnload { reload: true })), 0);
        assert_eq!(primary_button(&cert()), 0);
    }

    #[test]
    fn certificate_buttons() {
        assert_eq!(answer_for(&cert(), 0, &[], 0), DialogAnswer::Proceed(false));
        assert_eq!(answer_for(&cert(), 2, &[], 0), DialogAnswer::Proceed(true));
    }

    #[test]
    fn auth_and_client_certificate_answers() {
        let auth = DialogRequest::Auth {
            host: "h".into(),
            port: 80,
            realm: String::new(),
            scheme: "basic".into(),
            origin: String::new(),
            proxy: false,
        };
        assert_eq!(
            answer_for(&auth, 1, &["u".into(), "p".into()], 0),
            DialogAnswer::Auth(Some(("u".into(), "p".into())))
        );
        assert_eq!(answer_for(&auth, 0, &["u".into(), "p".into()], 0), DialogAnswer::Auth(None));
        let client = DialogRequest::ClientCertificate { host: "h".into(), port: 443, certs: vec![] };
        assert_eq!(answer_for(&client, 1, &[], 2), DialogAnswer::ClientCertificate(Some(2)));
        assert_eq!(answer_for(&client, 0, &[], 2), DialogAnswer::ClientCertificate(None));
    }

    #[test]
    fn automatic_answers() {
        assert_eq!(auto_answer(JsDialogKind::Alert), DialogAnswer::Js { ok: true, text: String::new() });
        assert_eq!(auto_answer(JsDialogKind::Prompt), DialogAnswer::Js { ok: false, text: String::new() });
        assert_eq!(
            auto_answer(JsDialogKind::BeforeUnload { reload: false }),
            DialogAnswer::Js { ok: true, text: String::new() }
        );
    }

    #[test]
    fn waiting_dialogs_move_with_their_view() {
        let https = || {
            crate::interstitial::HttpsState::new(axion_config::HttpsMode::default(), Duration::from_secs(60))
        };
        let mut source = DialogsUi::build(https(), None);
        let mut target = DialogsUi::build(https(), None);
        let (moved, stays) = (ViewId(1), ViewId(2));
        let pending = |kind| Pending::Engine { request: js(kind), offer_suppress: false };
        source.queue.push(moved, DialogId(7), pending(JsDialogKind::Confirm));
        source.queue.push(stays, DialogId(8), pending(JsDialogKind::Alert));
        source.shown = Some((moved, DialogId(7)));
        source.auth_asks.insert((moved, "a.b".into(), "r".into()), (Instant::now(), 1));
        source.move_view(moved, &mut target);
        assert!(
            target.queue.first_of(moved).is_some_and(|(_, id, _)| *id == DialogId(7)),
            "the confirm moved"
        );
        assert!(source.queue.first_of(moved).is_none());
        assert!(source.queue.first_of(stays).is_some(), "other tabs' dialogs stay");
        assert_eq!(source.shown, None, "the source's sheet closes");
        assert!(target.auth_asks.keys().any(|(v, ..)| *v == moved));
    }
}

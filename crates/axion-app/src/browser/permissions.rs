//! The browser's side of site permissions: pages' requests (answered from the defaults and
//! remembered decisions, or put to the user in the prompt under the address field), the
//! recording indicator and its Stop buttons, and Settings › Privacy › Site Permissions.
//! The rules are in `crate::permissions`, the prompt in `crate::permission_prompt`.

use axion_engine::{PermissionAnswer, PermissionId, PermissionKind};

use super::*;
use crate::permission_prompt::CaptureAction;
use crate::permissions::{Choice, Decision, Group, Request, SitePermissions};

/// The browser's permission state (a field of [`Browser`]).
pub(super) struct PermissionsUi {
    /// The decisions and the tabs' permission state: the process's (every window asks it).
    pub model: Shared<SitePermissions>,
    pub prompt: crate::permission_prompt::PermissionPrompt,
    pub capture: crate::permission_prompt::CapturePopover,
    /// Stops asked for: if the tab still records these kinds by then, it is reloaded.
    stops: Vec<(ViewId, Vec<PermissionKind>, Instant)>,
    /// The `[permissions]` defaults last handed to the engine.
    applied: Option<axion_config::Permissions>,
    /// Screen picks waiting for the user, by the id of the request that shows them.
    picks: std::collections::HashMap<PermissionId, PendingPick>,
    /// Whether the engine's own screen picker was last switched on.
    own_picker: Option<bool>,
    /// Clipboard reads of pages waiting for the user's answer, by the id of the request that
    /// asks (the engine never heard of those ids), with the page's read id.
    clipboard_reads: std::collections::HashMap<PermissionId, (ViewId, String)>,
    /// Ids of those requests count up from `READ_ID_BASE`.
    next_read: u64,
    /// The picker's thumbnails registered with the kit.
    pub images: std::collections::HashSet<u64>,
}

/// A page's `getDisplayMedia()` waiting in the screen picker.
struct PendingPick {
    token: u64,
    /// Chromium's source ids, in the order of the picker's cards.
    ids: Vec<String>,
    data: crate::permission_prompt::PickerData,
}

/// Picks get request ids of their own, far above the engine's counter.
const PICK_ID_BASE: u64 = 1 << 62;
/// Clipboard reads asked by the browser itself too.
const READ_ID_BASE: u64 = 1 << 61;

/// The account's site permissions as the process holds them (`Process::site_permissions`).
pub(super) fn load_site_permissions(store: Option<&axion_store::Store>) -> SitePermissions {
    let remembered = store
        .map(|s| s.site_permissions().inspect_err(|e| tracing::warn!("reading site permissions failed: {e}")))
        .and_then(Result::ok)
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.origin, p.kind, p.allowed));
    SitePermissions::new(remembered)
}

impl PermissionsUi {
    /// `view` moves to another window (`to`): what this window keeps for its waiting requests
    /// (screen picks, clipboard reads) goes along; the requests themselves are the process's
    /// (`model`), so the prompt shows in `to` once the tab is shown there.
    pub(super) fn move_view(&mut self, view: ViewId, to: &mut Self) {
        let waiting: Vec<PermissionId> =
            self.model.borrow().waiting_of(view).into_iter().map(|r| r.id).collect();
        for id in waiting {
            if let Some(pick) = self.picks.remove(&id) {
                to.picks.insert(id, pick);
            }
        }
        let reads: Vec<PermissionId> =
            self.clipboard_reads.iter().filter(|(_, (v, _))| *v == view).map(|(id, _)| *id).collect();
        for id in reads {
            if let Some(read) = self.clipboard_reads.remove(&id) {
                to.clipboard_reads.insert(id, read);
            }
        }
        // (Ids of the browser's own requests stay unique per window: `to`'s next ones count
        // on from the highest it holds.)
        to.next_read = to.next_read.max(self.next_read);
    }

    pub fn build(model: Shared<SitePermissions>) -> Self {
        Self {
            model,
            prompt: crate::permission_prompt::PermissionPrompt::default(),
            capture: crate::permission_prompt::CapturePopover::default(),
            stops: Vec::new(),
            applied: None,
            picks: std::collections::HashMap::new(),
            own_picker: None,
            clipboard_reads: std::collections::HashMap::new(),
            next_read: 0,
            images: std::collections::HashSet::new(),
        }
    }
}

impl Browser {
    /// At start: the engine's own permission store gets the remembered decisions and defaults
    /// (it answers prompts it knows the answer to without asking).
    pub(super) fn start_permissions(&mut self) {
        let remembered = self.permissions.model.borrow_mut().remembered();
        for (origin, kind, allow) in remembered {
            self.engine.set_site_permission(&origin, kind, Some(allow), false);
        }
        self.apply_permission_defaults();
    }

    /// Hands changed `[permissions]` defaults to the engine.
    pub(super) fn apply_permission_defaults(&mut self) {
        let own = match self.config.permissions.screen_picker {
            axion_config::ScreenPicker::Auto => !self.engine.screen_share_has_picker(),
            axion_config::ScreenPicker::Own => true,
            axion_config::ScreenPicker::System => false,
        };
        if self.permissions.own_picker != Some(own) {
            self.engine.set_screen_picker(own);
            self.permissions.own_picker = Some(own);
        }
        if self.permissions.applied.as_ref() == Some(&self.config.permissions) {
            return;
        }
        for kind in PermissionKind::ALL {
            let blocked = Group::of(kind).default_of(&self.config).blocks();
            self.engine.set_permission_default(kind, blocked);
        }
        self.permissions.applied = Some(self.config.permissions.clone());
    }

    pub(super) fn permission_requested(
        &mut self,
        view: ViewId,
        id: PermissionId,
        origin: String,
        kinds: Vec<PermissionKind>,
    ) {
        let Some(private) = find_tab(&self.tabs, &self.parked, view).map(|t| t.private) else {
            // Not a tab (the Playlist's views): they never get to record anything.
            self.engine.answer_permission(view, id, PermissionAnswer::Deny);
            return;
        };
        let decision =
            self.permissions.model.borrow_mut().decide(&self.config, view, &origin, &kinds, private);
        tracing::info!(?view, %origin, ?kinds, ?decision, "permission request");
        match decision {
            Decision::Allow => {
                self.permissions.model.borrow_mut().grant(view, &kinds);
                self.engine.answer_permission(view, id, PermissionAnswer::Allow);
            }
            Decision::Block => self.engine.answer_permission(view, id, PermissionAnswer::Deny),
            Decision::Ask => {
                let request = Request { view, id, origin, kinds, private };
                let replaced = self.permissions.model.borrow_mut().enqueue(request);
                if let Some(old) = replaced {
                    self.engine.answer_permission(old.view, old.id, PermissionAnswer::Dismiss);
                }
                self.sync_permission_prompt();
            }
        }
    }

    /// A page reads the clipboard and Axion reads it for the page. `ask`: Chromium did not get to
    /// ask the user (no focus on the desktop), so the permission is decided here, like any
    /// other: remembered answers and defaults first, else the prompt.
    pub(super) fn clipboard_read_requested(&mut self, view: ViewId, read: String, ask: bool) {
        // Only a page in front reads (the prompt is shown for it too).
        if Some(view) != self.active_view() {
            self.engine.clipboard_reply(view, &read, None);
            return;
        }
        let max = u64::from(self.config.clipboard.max_paste_mb) * 1024 * 1024;
        if !ask {
            self.page_reads.read((view, read), false, max);
            return;
        }
        let Some((private, url)) =
            find_tab(&self.tabs, &self.parked, view).map(|t| (t.private, t.url.clone()))
        else {
            self.engine.clipboard_reply(view, &read, None);
            return;
        };
        let origin = crate::permissions::origin_of(&url);
        let kinds = vec![PermissionKind::Clipboard];
        let decision =
            self.permissions.model.borrow_mut().decide(&self.config, view, &origin, &kinds, private);
        tracing::info!(?view, %origin, ?decision, "clipboard read permission");
        match decision {
            Decision::Allow => {
                self.permissions.model.borrow_mut().grant(view, &kinds);
                self.page_reads.read((view, read), false, max);
            }
            Decision::Block => self.engine.clipboard_reply(view, &read, None),
            Decision::Ask => {
                let id = PermissionId(READ_ID_BASE + self.permissions.next_read);
                self.permissions.next_read += 1;
                self.permissions.clipboard_reads.insert(id, (view, read));
                let request = Request { view, id, origin, kinds, private };
                let replaced = self.permissions.model.borrow_mut().enqueue(request);
                if let Some(old) = replaced {
                    self.drop_request(&old);
                }
                self.sync_permission_prompt();
            }
        }
    }

    /// The page called `getDisplayMedia()` and the engine's own picker is on: lists what can
    /// be shared and puts it to the user as a prompt of its own.
    pub(super) fn screen_pick_requested(&mut self, view: ViewId, token: u64, origin: String, audio: bool) {
        let refuse = |this: &mut Self| this.engine.answer_screen_pick(view, token, None);
        let Some(private) = find_tab(&self.tabs, &self.parked, view).map(|t| t.private) else {
            refuse(self);
            return;
        };
        if Group::ScreenSharing.default_of(&self.config).blocks() {
            tracing::info!(?view, %origin, "screen sharing is blocked by default");
            refuse(self);
            return;
        }
        let settings = &self.config.permissions;
        let width = settings.screen_picker_thumbnail_width.max(32);
        let found = crate::platform::screens::list(
            settings.screen_picker_max_sources as usize,
            width,
            std::process::id(),
        );
        let sources: Vec<crate::permission_prompt::PickerSource> = found
            .iter()
            .take(crate::permission_prompt::MAX_SOURCES)
            .map(|s| crate::permission_prompt::PickerSource {
                name: s.name.clone(),
                screen: s.kind == crate::platform::screens::SourceKind::Screen,
                image: s.thumbnail.as_ref().and_then(|t| {
                    image::RgbaImage::from_raw(t.width, t.height, t.rgba.clone())
                        .map(|picture| self.avatars.upload(&picture))
                }),
            })
            .collect();
        let ids = found.into_iter().take(sources.len()).map(|s| s.id).collect();
        let (tw, th) = (width as f32, (width * 9 / 16) as f32);
        let data = crate::permission_prompt::PickerData { sources, audio_asked: audio, thumbnail: (tw, th) };
        let id = PermissionId(PICK_ID_BASE + token);
        let mut kinds = vec![PermissionKind::ScreenShare];
        if audio {
            kinds.push(PermissionKind::ScreenAudio);
        }
        tracing::info!(?view, %origin, audio, count = data.sources.len(), "screen picker");
        self.permissions.picks.insert(id, PendingPick { token, ids, data });
        let request = Request { view, id, origin, kinds, private };
        let replaced = self.permissions.model.borrow_mut().enqueue(request);
        if let Some(old) = replaced {
            self.drop_request(&old);
        }
        self.sync_permission_prompt();
    }

    /// A request that will not be answered by the user any more: a screen pick is refused, the
    /// engine's own requests are dismissed.
    fn drop_request(&mut self, request: &Request) {
        if let Some((view, read)) = self.permissions.clipboard_reads.remove(&request.id) {
            self.engine.clipboard_reply(view, &read, None);
            return;
        }
        match self.permissions.picks.remove(&request.id) {
            Some(pick) => self.engine.answer_screen_pick(request.view, pick.token, None),
            None => self.engine.answer_permission(request.view, request.id, PermissionAnswer::Dismiss),
        }
    }

    /// Chromium withdrew a request (the page navigated or closed).
    pub(super) fn permission_cancelled(&mut self, view: ViewId, id: PermissionId) {
        self.permissions.model.borrow_mut().take(view, id);
        if let Some((view, read)) = self.permissions.clipboard_reads.remove(&id) {
            self.engine.clipboard_reply(view, &read, None);
        }
        self.sync_permission_prompt();
    }

    /// The tab is on a new address: leaving a site dismisses its waiting requests.
    pub(super) fn permissions_navigated(&mut self, view: ViewId, url: &str) {
        let ended = self.permissions.model.borrow_mut().navigated(view, url);
        for request in ended {
            self.drop_request(&request);
        }
        self.sync_permission_prompt();
    }

    pub(super) fn permissions_closed(&mut self, view: ViewId) {
        let ended = self.permissions.model.borrow_mut().closed(view);
        for request in ended {
            self.permissions.picks.remove(&request.id);
            self.permissions.clipboard_reads.remove(&request.id);
        }
        self.permissions.stops.retain(|(v, ..)| *v != view);
        self.sync_permission_prompt();
    }

    pub(super) fn capture_changed(&mut self, view: ViewId, audio: bool, video: bool) {
        let capture = self.permissions.model.borrow_mut().capture_changed(view, audio, video);
        tracing::info!(?view, ?capture, "capture changed");
        if let Some(tab) = tab_mut(&mut self.tabs, &mut self.parked, view) {
            tab.capture = capture;
            self.tabs_changed = true;
        }
        if self.permissions.capture.view() == Some(view) {
            self.open_capture_popover();
        }
    }

    /// Shows the shown tab's oldest waiting request in the prompt, or closes it.
    pub(super) fn sync_permission_prompt(&mut self) {
        let view = self.active_view().filter(|_| !self.is_locked());
        let request = self.permissions.model.borrow_mut().next_for(view).cloned();
        match request {
            Some(request) if self.permissions.prompt.shown() != Some((request.view, request.id)) => {
                // One prompt under the address field at a time.
                self.passwords.borrow_mut().hide_prompt(Some(request.view), true);
                let picker = self.engine.screen_share_has_picker();
                let sources = self.permissions.picks.get(&request.id).map(|p| p.data.clone());
                self.permissions.prompt.show(&request, picker, sources);
                self.kit.invalidate();
            }
            Some(_) => {}
            None if self.permissions.prompt.is_open() => {
                self.permissions.prompt.hide();
                self.permissions.images.clear();
                self.kit.invalidate();
            }
            None => {}
        }
    }

    /// A click in the prompt.
    pub(super) fn answer_permission_prompt(&mut self, choice: Choice) {
        let Some((view, id)) = self.permissions.prompt.shown() else { return };
        let Some(request) = self.permissions.model.borrow_mut().take(view, id) else {
            self.permissions.prompt.hide();
            return;
        };
        // The screen picker: the answer is the picked source (or a refusal).
        if let Some(pick) = self.permissions.picks.remove(&id) {
            let chosen = match choice {
                Choice::Allow | Choice::AllowWhileVisiting => {
                    self.permissions.prompt.picked().and_then(|(i, audio)| {
                        pick.ids.get(i).map(|id| axion_engine::ScreenPick { id: id.clone(), audio })
                    })
                }
                Choice::Block | Choice::Dismiss => None,
            };
            tracing::info!(?view, origin = %request.origin, shared = chosen.is_some(), "screen pick answered");
            if let Some(shared) = &chosen {
                let mut kinds = vec![PermissionKind::ScreenShare];
                if shared.audio {
                    kinds.push(PermissionKind::ScreenAudio);
                }
                self.permissions.model.borrow_mut().grant(view, &kinds);
            }
            self.engine.answer_screen_pick(view, pick.token, chosen);
            self.permissions.prompt.hide();
            self.sync_permission_prompt();
            return;
        }
        let read = self.permissions.clipboard_reads.remove(&id);
        let answer = match choice {
            Choice::Allow | Choice::AllowWhileVisiting => PermissionAnswer::Allow,
            Choice::Block => PermissionAnswer::Deny,
            Choice::Dismiss => PermissionAnswer::Dismiss,
        };
        tracing::info!(?view, origin = %request.origin, kinds = ?request.kinds, ?choice, "permission answered");
        let now = unix_now();
        let remembered = self.permissions.model.borrow_mut().record(&request, choice);
        for remember in remembered {
            if !remember.private
                && let Some(store) = self.store.as_ref()
                && let Err(e) = store.set_site_permission(
                    &remember.origin,
                    remember.kind.key(),
                    Some(remember.allow),
                    now,
                )
            {
                tracing::warn!("saving a site permission failed: {e}");
            }
            self.engine.set_site_permission(
                &remember.origin,
                remember.kind,
                Some(remember.allow),
                remember.private,
            );
        }
        if let Some((view, read)) = read {
            match answer {
                PermissionAnswer::Allow => {
                    let max = u64::from(self.config.clipboard.max_paste_mb) * 1024 * 1024;
                    self.page_reads.read((view, read), false, max);
                }
                _ => self.engine.clipboard_reply(view, &read, None),
            }
        } else {
            self.engine.answer_permission(view, id, answer);
        }
        self.permissions.prompt.hide();
        self.sync_permission_prompt();
        self.refresh_site_permissions();
    }

    /// Esc closes the capture popover, else dismisses the prompt. Returns whether it did.
    pub(super) fn permissions_escape(&mut self) -> bool {
        if self.permissions.capture.is_open() {
            self.permissions.capture.close();
            return true;
        }
        if self.permissions.prompt.is_open() {
            self.answer_permission_prompt(Choice::Dismiss);
            return true;
        }
        false
    }

    pub(super) fn toggle_capture_popover(&mut self) {
        if self.permissions.capture.is_open() {
            self.permissions.capture.close();
        } else {
            self.open_capture_popover();
        }
    }

    fn open_capture_popover(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        self.permissions.capture.open(tab.view, tab.capture);
    }

    pub(super) fn capture_action(&mut self, action: CaptureAction) {
        let Some(view) = self.permissions.capture.view().or_else(|| self.active_view()) else { return };
        let kinds = match action {
            CaptureAction::Stop(kind) => vec![kind],
            CaptureAction::StopAll => {
                find_tab(&self.tabs, &self.parked, view).map(|t| t.capture.kinds()).unwrap_or_default()
            }
        };
        self.stop_capture(view, kinds);
        self.permissions.capture.close();
    }

    /// Ends the tab's capture of `kinds` (and a visit's grant for them); a page that keeps
    /// recording is reloaded a moment later.
    fn stop_capture(&mut self, view: ViewId, mut kinds: Vec<PermissionKind>) {
        if kinds.contains(&PermissionKind::ScreenShare) {
            kinds.push(PermissionKind::ScreenAudio);
        }
        self.permissions.model.borrow_mut().stopped(view, &kinds);
        self.engine.stop_capture(view, &kinds);
        let wait = Duration::from_millis(u64::from(self.config.permissions.stop_reload_after_ms));
        self.permissions.stops.push((view, kinds, Instant::now() + wait));
    }

    /// Reloads tabs that kept recording after Stop (see `stop_capture`).
    pub(super) fn check_capture_stops(&mut self) {
        let now = Instant::now();
        let due: Vec<(ViewId, Vec<PermissionKind>)> = {
            let stops = &mut self.permissions.stops;
            let (due, waiting) = std::mem::take(stops).into_iter().partition(|(_, _, at)| *at <= now);
            *stops = waiting;
            due.into_iter().map(|(v, k, _)| (v, k)).collect()
        };
        for (view, kinds) in due {
            let capture = self.permissions.model.borrow_mut().capture(view);
            let still = kinds.iter().any(|k| match k {
                PermissionKind::Microphone => capture.microphone,
                PermissionKind::Camera => capture.camera,
                PermissionKind::ScreenShare | PermissionKind::ScreenAudio => capture.screen,
                _ => false,
            });
            if still {
                tracing::info!(?view, ?kinds, "the page kept recording after Stop; reloading it");
                self.engine.reload(view, false);
            }
        }
    }

    pub(super) fn update_permissions(&mut self) {
        // The shown tab, the lock or Settings may have changed since.
        self.sync_permission_prompt();
    }

    /// Settings › Privacy lists the remembered decisions.
    pub(super) fn refresh_site_permissions(&mut self) {
        self.settings.set_site_permissions(self.permissions.model.borrow_mut().remembered());
        self.refresh_settings();
    }

    /// Settings forgot one site's decision (`Some`), or all of them.
    pub(super) fn forget_site_permissions(&mut self, which: Option<(String, PermissionKind)>) {
        let forgotten = match which {
            Some((origin, kind)) => {
                self.permissions.model.borrow_mut().forget(&origin, kind);
                vec![(origin, kind)]
            }
            None => {
                self.permissions.model.borrow_mut().forget_all().into_iter().map(|(o, k, _)| (o, k)).collect()
            }
        };
        for (origin, kind) in &forgotten {
            if let Some(store) = self.store.as_ref()
                && let Err(e) = store.set_site_permission(origin, kind.key(), None, unix_now())
            {
                tracing::warn!("forgetting a site permission failed: {e}");
            }
            self.engine.set_site_permission(origin, *kind, None, false);
        }
        tracing::info!(count = forgotten.len(), "forgot site permissions");
        self.refresh_site_permissions();
    }

    /// Test aid (`--open=permission-allow|permission-visit|permission-block|permission-dismiss`).
    pub(super) fn answer_permission_for_test(&mut self, what: &str) {
        // Capture aids: "permission-ask" raises a microphone and camera prompt for the shown
        // tab, "permission-ask-picker" the screen picker with three sources (no thumbnails).
        if let Some(kind) = what.strip_prefix("permission-ask") {
            let Some(tab) = self.tabs.active() else { return };
            let (view, private) = (tab.view, tab.private);
            self.permissions.next_read += 1;
            let id = PermissionId(PICK_ID_BASE + (1 << 40) + self.permissions.next_read);
            let origin = "https://meet.example.com".to_owned();
            let kinds = if kind == "-picker" {
                let source = |name: &str, screen| crate::permission_prompt::PickerSource {
                    name: name.to_owned(),
                    screen,
                    image: None,
                };
                let data = crate::permission_prompt::PickerData {
                    sources: vec![source("Screen 1", true), source("Screen 2", true), source("Notes", false)],
                    audio_asked: true,
                    thumbnail: (160.0, 90.0),
                };
                let pick = PendingPick { token: 0, ids: vec!["a".into(), "b".into(), "c".into()], data };
                self.permissions.picks.insert(id, pick);
                vec![PermissionKind::ScreenShare, PermissionKind::ScreenAudio]
            } else {
                vec![PermissionKind::Microphone, PermissionKind::Camera]
            };
            let request = Request { view, id, origin, kinds, private };
            let replaced = self.permissions.model.borrow_mut().enqueue(request);
            if let Some(old) = replaced {
                self.drop_request(&old);
            }
            self.sync_permission_prompt();
            return;
        }
        let choice = match what {
            "permission-allow" => Choice::Allow,
            "permission-visit" => Choice::AllowWhileVisiting,
            "permission-block" => Choice::Block,
            _ => Choice::Dismiss,
        };
        self.answer_permission_prompt(choice);
    }
}

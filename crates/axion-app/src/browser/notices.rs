//! What the browser tells the user: things that happened on their own (a download, an update, a
//! connection) and things that can be taken back (a closed tab, cleared data) go to the desktop
//! as notifications (`crate::platform::notify`); where that is not possible, or must not happen
//! (private browsing, captures), the window shows them as a toast with the same button.
//!
//! Data cannot be restored once it is gone, so clearing waits `notifications.undo_seconds` for
//! an "Undo"; quitting clears what is still waiting.

use axion_config::SystemNotifications;
use axion_engine::{DownloadInfo, DownloadState};

use super::*;
use crate::platform::notify::{Event, Intent, Message, URGENCY_LOW};

const UPDATE_ACTION: &str = "update";
const LATER_ACTION: &str = "later";
const OPEN_ACTION: &str = "open";
const FOLDER_ACTION: &str = "folder";
const UNDO_ACTION: &str = "undo";
/// Closed-tab notifications that can still be undone.
const TAB_UNDOS: usize = 8;
/// The body of the update notification is the release notes' first line, cut to this.
const BODY_CHARS: usize = 140;

/// Data waiting to be cleared.
pub(super) enum ClearJob {
    /// "Clear Browsing Data" with the choices and the time of the click.
    Browsing { config: Box<Config>, now: i64 },
    /// Cookies and site data of these sites (none: of all).
    Sites(Vec<String>),
}

enum Undo {
    /// Closed tabs, by address.
    Tabs(Vec<String>),
    Clear {
        job: ClearJob,
        due: Instant,
    },
}

/// What can still be taken back.
#[derive(Default)]
pub(super) struct Undos {
    last_id: u64,
    items: Vec<(u64, Undo)>,
    /// Tabs closed since the last turn of the event loop (address, title): closing several at
    /// once makes one notification.
    closed: Vec<(String, String)>,
}

impl Undos {
    fn add(&mut self, undo: Undo) -> u64 {
        self.last_id += 1;
        // Old closed-tab entries go; a waiting clear never does.
        let tabs = self.items.iter().filter(|(_, u)| matches!(u, Undo::Tabs(_))).count();
        if tabs >= TAB_UNDOS
            && let Some(i) = self.items.iter().position(|(_, u)| matches!(u, Undo::Tabs(_)))
        {
            self.items.remove(i);
        }
        self.items.push((self.last_id, undo));
        self.last_id
    }

    fn take(&mut self, id: u64) -> Option<Undo> {
        let i = self.items.iter().position(|(n, _)| *n == id)?;
        Some(self.items.remove(i).1)
    }

    /// The clears whose time to be called off has passed by `now` (`None`: all of them).
    fn take_clears(&mut self, now: Option<Instant>) -> Vec<(u64, ClearJob)> {
        let mut jobs = Vec::new();
        let mut kept = Vec::new();
        for (id, undo) in self.items.drain(..) {
            match undo {
                Undo::Clear { job, due } if now.is_none_or(|now| due <= now) => jobs.push((id, job)),
                other => kept.push((id, other)),
            }
        }
        self.items = kept;
        jobs
    }

    /// When the next clear is due.
    pub(super) fn next_due(&self) -> Option<Instant> {
        self.items
            .iter()
            .filter_map(|(_, u)| match u {
                Undo::Clear { due, .. } => Some(*due),
                Undo::Tabs(_) => None,
            })
            .min()
    }
}

/// The first non-empty line of `notes`, cut to `max` characters.
fn first_line(notes: &str, max: usize) -> String {
    let line = notes.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.chars().count() <= max {
        return line.to_owned();
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

fn icon_of(category: &str) -> Icon {
    match category {
        "transfer.complete" | "x-axion.update" => Icon::Download,
        "network.connected" => Icon::Network,
        "network.disconnected" => Icon::WifiOff,
        "x-axion.extension" => Icon::Extensions,
        "x-axion.tab" => Icon::Close,
        "x-axion.data" => Icon::Trash,
        _ => Icon::Info,
    }
}

impl Browser {
    /// Tells the desktop, or the window where `notifications.system` says so.
    pub(super) fn announce(&mut self, message: Message) {
        let mode = self.config.notifications.system;
        // A capture run never reaches the user's desktop.
        if mode == SystemNotifications::Never || self.capture.is_some() {
            self.notice_in_window(&message);
        } else {
            self.notifier.send(message, mode);
        }
    }

    /// For what names pages or files: stays in the window while private tabs exist.
    fn announce_discreetly(&mut self, message: Message) {
        if self.private_mode || self.private_window || self.tabs_have_private() {
            self.notice_in_window(&message);
        } else {
            self.announce(message);
        }
    }

    /// The toast that stands in for a notification, with its first button.
    pub(super) fn notice_in_window(&mut self, message: &Message) {
        let icon = icon_of(message.category);
        let text = match message.intent {
            Intent::File(_) => format!("{}: {}", message.summary, message.body),
            _ => message.summary.clone(),
        };
        match message.actions.first() {
            Some((_, label)) => {
                self.show_toast_with_action(icon, &text, label);
                self.toast_kind = match &message.intent {
                    Intent::Update => default_browser::ToastKind::Update,
                    intent => default_browser::ToastKind::Notice(intent.clone()),
                };
            }
            None => self.show_toast(icon, &text),
        }
        self.idle_redraw_at = None;
        self.request_redraw();
    }

    /// Every turn of the event loop: closed tabs are announced, answers handled, due clears run.
    pub(super) fn notices_pump(&mut self) {
        self.announce_closed_tabs();
        for event in self.notifier.events() {
            match event {
                Event::Undelivered(message) => self.notice_in_window(&message),
                Event::Invoked { intent, action, token } => {
                    if action != LATER_ACTION && !matches!(intent, Intent::File(_)) {
                        crate::platform::activation::raise(&self.window, token.as_deref());
                    }
                    if intent == Intent::Update && action != LATER_ACTION {
                        self.open_about(false);
                        self.request_update_install();
                    } else {
                        self.notice_invoked(intent, &action);
                    }
                    self.idle_redraw_at = None;
                    self.request_redraw();
                }
            }
        }
        for (id, job) in self.undos.take_clears(Some(Instant::now())) {
            if self.toast_kind == default_browser::ToastKind::Notice(Intent::Undo(id)) {
                self.toast.dismiss(&mut self.ui);
            }
            self.run_clear(job);
        }
    }

    /// A click on a notification, its button or the button of the toast standing in for it.
    pub(super) fn notice_invoked(&mut self, intent: Intent, action: &str) {
        match intent {
            Intent::Info => {}
            Intent::Update if action == LATER_ACTION => {
                axion_update::remind_later(&mut self.config.updates, &axion_update::SystemClock);
                self.config_dirty_since.get_or_insert(Instant::now());
                self.refresh_about();
            }
            Intent::Update => self.open_about(false),
            Intent::File(path) if action == FOLDER_ACTION => downloads::show_in_folder(&path),
            Intent::File(path) => {
                if path.exists() {
                    downloads::open_path(&path);
                }
            }
            Intent::Undo(id) => match self.undos.take(id) {
                Some(Undo::Tabs(urls)) => self.reopen_closed_tabs(&urls),
                Some(Undo::Clear { .. }) => tracing::info!("clearing data was undone"),
                // Already undone, or the data is gone.
                None => {}
            },
        }
    }

    /// A tab the user is closing, before it goes. Private tabs leave no trace.
    pub(super) fn note_closed_tab(&mut self, index: usize) {
        if self.private_mode {
            return;
        }
        let Some(tab) = self.tabs.all().get(index) else { return };
        if tab.private || tab.url.is_empty() || tab.url == "about:blank" || is_home_url(&tab.url) {
            return;
        }
        self.undos.closed.push((tab.url.clone(), tab.title.clone()));
    }

    fn announce_closed_tabs(&mut self) {
        let closed = std::mem::take(&mut self.undos.closed);
        if closed.is_empty() || !self.config.notifications.closed_tab {
            return;
        }
        let (summary, body) = match closed.as_slice() {
            [(url, title)] => {
                (tr("Tab closed").to_owned(), if title.is_empty() { url.clone() } else { title.clone() })
            }
            several => (tr_fmt!("{count} tabs closed", count = several.len()), String::new()),
        };
        let id = self.undos.add(Undo::Tabs(closed.into_iter().map(|(url, _)| url).collect()));
        let mut message = Message::new(summary, body, "x-axion.tab")
            .action(UNDO_ACTION, tr("Undo"))
            .intent(Intent::Undo(id))
            .slot("axion-closed-tab");
        message.urgency = URGENCY_LOW;
        message.transient = true;
        message.needs_action = true;
        self.announce_discreetly(message);
    }

    fn reopen_closed_tabs(&mut self, urls: &[String]) {
        if self.private_mode && !self.private_window {
            self.toggle_private_mode();
        }
        for url in urls {
            // Reopened some other way meanwhile: not a second time.
            if !self.tabs.recently_closed().any(|(u, _)| u == url) {
                continue;
            }
            self.tabs.forget_closed(url);
            if let Err(e) = self.open_tab(url, true) {
                tracing::error!("reopening a tab failed: {e:#}");
            }
        }
    }

    /// Clears `job` after the time to call it off (at once with `undo_seconds = 0`).
    pub(super) fn clear_with_undo(&mut self, job: ClearJob) {
        let seconds = self.config.notifications.undo_seconds;
        if seconds == 0 {
            self.run_clear(job);
            return;
        }
        let summary = match job {
            ClearJob::Browsing { .. } => tr("Clearing browsing data"),
            ClearJob::Sites(_) => tr("Removing website data"),
        };
        let due = Instant::now() + Duration::from_secs(u64::from(seconds));
        let id = self.undos.add(Undo::Clear { job, due });
        let body = tr_fmt!("You have {seconds} seconds to undo this.", seconds = seconds);
        let mut message = Message::new(summary, body, "x-axion.data")
            .action(UNDO_ACTION, tr("Undo"))
            .intent(Intent::Undo(id))
            .slot(format!("axion-clear-{id}"));
        message.transient = true;
        message.needs_action = true;
        message.timeout_ms = i32::try_from(seconds.saturating_mul(1000)).unwrap_or(i32::MAX);
        self.announce(message);
    }

    fn run_clear(&mut self, job: ClearJob) {
        match job {
            ClearJob::Browsing { config, now } => {
                downloads::clear_browsing_data(&config, self.store.as_ref(), &mut self.engine, now);
                if self.settings.is_open() {
                    self.settings_outcome(Outcome::DataPage);
                }
            }
            ClearJob::Sites(sites) => {
                let all = sites.is_empty();
                self.engine.clear_data(&axion_engine::ClearData { cache: false, all_site_data: all, sites });
                self.engine.request_site_data();
            }
        }
    }

    /// Quitting: what was asked to be cleared is cleared now.
    pub(super) fn flush_clears(&mut self) {
        for (_, job) in self.undos.take_clears(None) {
            self.run_clear(job);
        }
    }

    /// A download that just ended.
    pub(super) fn announce_download(&mut self, info: &DownloadInfo) {
        if !self.config.notifications.downloads
            || !info.state.is_finished()
            || info.state == DownloadState::Cancelled
        {
            return;
        }
        let name = info
            .path
            .file_name()
            .map_or_else(|| info.file_name.clone(), |n| n.to_string_lossy().into_owned());
        let message = if info.state == DownloadState::Complete {
            Message::new(tr("Download complete"), name, "transfer.complete")
                .action(OPEN_ACTION, tr("Open"))
                .action(FOLDER_ACTION, tr("Show in Folder"))
                .intent(Intent::File(info.path.clone()))
        } else {
            Message::new(tr("Download failed"), name, "transfer.error")
        };
        self.announce_discreetly(message.slot(format!("axion-download-{}", info.id)));
    }

    /// A new version was found by an automatic check.
    pub(super) fn announce_update(&mut self, summary: &str, notes: &str) {
        let message = Message::new(summary, first_line(notes, BODY_CHARS), "x-axion.update")
            .action(UPDATE_ACTION, tr("Update"))
            .action(LATER_ACTION, tr("Later"))
            .intent(Intent::Update)
            .slot("axion-update");
        if self.config.updates.desktop_notification {
            self.announce(message);
        } else {
            self.notice_in_window(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clears_run_when_due_or_all_at_quit_and_undo_calls_them_off() {
        let now = Instant::now();
        let clear =
            |secs| Undo::Clear { job: ClearJob::Sites(Vec::new()), due: now + Duration::from_secs(secs) };
        let mut undos = Undos::default();
        let first = undos.add(clear(10));
        let second = undos.add(clear(20));
        let third = undos.add(clear(30));
        assert_eq!(undos.next_due(), Some(now + Duration::from_secs(10)));
        assert!(undos.take(second).is_some(), "undone");
        assert!(undos.take(second).is_none(), "once");
        assert!(undos.take_clears(Some(now)).is_empty());
        let due: Vec<u64> =
            undos.take_clears(Some(now + Duration::from_secs(10))).iter().map(|(id, _)| *id).collect();
        assert_eq!(due, [first]);
        let rest: Vec<u64> = undos.take_clears(None).iter().map(|(id, _)| *id).collect();
        assert_eq!(rest, [third]);
        assert_eq!(undos.next_due(), None);
    }

    #[test]
    fn old_closed_tabs_are_forgotten_but_no_clear_is() {
        let mut undos = Undos::default();
        let clear = undos.add(Undo::Clear { job: ClearJob::Sites(Vec::new()), due: Instant::now() });
        let first = undos.add(Undo::Tabs(vec!["a".into()]));
        for _ in 0..TAB_UNDOS {
            undos.add(Undo::Tabs(vec!["b".into()]));
        }
        assert!(undos.take(first).is_none());
        assert!(undos.take(clear).is_some());
    }

    #[test]
    fn the_body_is_the_first_line_cut_to_length() {
        assert_eq!(first_line("\n\n  What's new in 0.4  \nmore", 140), "What's new in 0.4");
        assert_eq!(first_line("", 140), "");
        let cut = first_line(&"word ".repeat(60), 20);
        assert!(cut.chars().count() <= 20 && cut.ends_with('…'), "{cut}");
        assert_eq!(first_line("ääääää", 4).chars().count(), 4);
    }
}

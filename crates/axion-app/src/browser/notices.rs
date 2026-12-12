//! What the browser tells the user: only what matters on its own (an update, a finished or
//! failed download, an error) goes to the desktop as a notification
//! (`crate::platform::notify`); where that is not possible, or must not happen (private
//! browsing, captures), the window shows it as a toast with the same button. Routine events
//! (a closed tab, cleared data) are not announced at all: Ctrl+Shift+T reopens a closed tab.

use axion_config::SystemNotifications;
use axion_engine::{DownloadInfo, DownloadState};

use super::*;
use crate::platform::notify::{Event, Intent, Message};

const UPDATE_ACTION: &str = "update";
const LATER_ACTION: &str = "later";
const OPEN_ACTION: &str = "open";
const FOLDER_ACTION: &str = "folder";
/// The body of the update notification is the release notes' first line, cut to this.
const BODY_CHARS: usize = 140;

/// Data to clear.
pub(super) enum ClearJob {
    /// "Clear Browsing Data" with the choices and the time of the click.
    Browsing { config: Box<Config>, now: i64 },
    /// Cookies and site data of these sites (none: of all).
    Sites(Vec<String>),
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

    /// Every turn of the event loop: answers to notifications are handled.
    pub(super) fn notices_pump(&mut self) {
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
        }
    }

    /// Clears `job` at once and quietly (no notification: the user just asked for it).
    pub(super) fn clear_data(&mut self, job: ClearJob) {
        self.run_clear(job);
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
    fn the_body_is_the_first_line_cut_to_length() {
        assert_eq!(first_line("\n\n  What's new in 0.4  \nmore", 140), "What's new in 0.4");
        assert_eq!(first_line("", 140), "");
        let cut = first_line(&"word ".repeat(60), 20);
        assert!(cut.chars().count() <= 20 && cut.ends_with('…'), "{cut}");
        assert_eq!(first_line("ääääää", 4).chars().count(), 4);
    }
}

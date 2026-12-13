//! One desktop notification when a media download fails (`org.freedesktop.Notifications`).
//!
//! The app has no notifications of its own (user decision); this is the one narrow exception,
//! switched by `media.download_failure_notification`. Failures that arrive together are one
//! notification, nothing is shown for a download the user cancelled (the caller never reports
//! those), and nothing breaks when there is no notification service: the D-Bus work happens on
//! a thread of its own and its errors only reach the log.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axion_i18n::{tr, tr_fmt};

/// How many file names a grouped notification lists.
const LISTED: usize = 3;
/// The longest reason a notification carries (characters).
const REASON_CHARS: usize = 140;

/// A download that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub file: String,
    /// The reason as the downloads list says it (the first sentence is used).
    pub reason: String,
}

/// What the desktop is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// What the desktop says back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    /// The notification was clicked: show the downloads.
    Open,
}

/// The first sentence of `reason`, cut to a length that fits a notification.
pub fn short_reason(reason: &str) -> String {
    let reason = reason.trim();
    let end = reason.find(". ").map_or(reason.len(), |i| i + 1);
    let first = reason[..end].trim_end_matches('.');
    if first.chars().count() <= REASON_CHARS {
        return first.to_owned();
    }
    let cut: String = first.chars().take(REASON_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// The notification for one or several failures (`None` for none).
pub fn compose(failures: &[Failed]) -> Option<Notice> {
    match failures {
        [] => None,
        [one] => Some(Notice {
            title: tr("Download failed").to_owned(),
            body: if one.reason.trim().is_empty() {
                one.file.clone()
            } else {
                format!("{}: {}", one.file, short_reason(&one.reason))
            },
        }),
        many => {
            let mut files: Vec<&str> = many.iter().take(LISTED).map(|f| f.file.as_str()).collect();
            if many.len() > LISTED {
                files.push("…");
            }
            Some(Notice {
                title: tr("Downloads failed").to_owned(),
                body: tr_fmt!("{n} downloads failed: {files}", n = many.len(), files = files.join(", ")),
            })
        }
    }
}

/// Where notices go (the desktop; a recorder in the tests).
pub trait Sink: Send {
    /// Shows the notice; the id the desktop gave it, when it did.
    fn show(&mut self, notice: &Notice) -> Result<Option<u32>, String>;
}

/// Failures go in, one notification per group comes out on a thread of its own.
pub struct Notifier {
    failures: Sender<Failed>,
    reactions: Receiver<Reaction>,
}

impl Notifier {
    /// Starts the worker: failures arriving within `group` of the first one are shown together.
    /// `reactions` get what the desktop sends back (a click on the notification).
    pub fn start(group: Duration, mut sink: Box<dyn Sink>, reactions: Receiver<Reaction>) -> Self {
        let (tx, rx) = channel::<Failed>();
        let spawned = std::thread::Builder::new().name("download-notice".into()).spawn(move || {
            // Ends with the sender (the browser closing).
            while let Ok(first) = rx.recv() {
                let mut batch = vec![first];
                let deadline = std::time::Instant::now() + group;
                while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
                    match rx.recv_timeout(left) {
                        Ok(more) => batch.push(more),
                        Err(_) => break,
                    }
                }
                if let Some(notice) = compose(&batch)
                    && let Err(why) = sink.show(&notice)
                {
                    tracing::debug!("no download notification: {why}");
                }
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("the download notification thread did not start: {e}");
        }
        Self { failures: tx, reactions }
    }

    /// The desktop's notification service, with clicks reported through the notifier.
    pub fn desktop(group: Duration) -> Self {
        let (tx, rx) = channel();
        Self::start(group, Box::new(Desktop::new(tx)), rx)
    }

    /// Reports a failed download (never blocks).
    pub fn failed(&self, failure: Failed) {
        let _ = self.failures.send(failure);
    }

    /// What the desktop sent back since the last call.
    pub fn reactions(&self) -> Vec<Reaction> {
        self.reactions.try_iter().collect()
    }
}

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// The session bus's notification service.
struct Desktop {
    connection: Option<zbus::blocking::Connection>,
    /// Notifications of ours the desktop may report a click for.
    ours: Arc<Mutex<HashSet<u32>>>,
    reactions: Sender<Reaction>,
    listening: bool,
}

impl Desktop {
    fn new(reactions: Sender<Reaction>) -> Self {
        Self { connection: None, ours: Arc::default(), reactions, listening: false }
    }

    /// Reports clicks on our notifications (`ActionInvoked` with the `default` action).
    fn listen(&mut self, connection: &zbus::blocking::Connection) {
        if self.listening {
            return;
        }
        self.listening = true;
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(SERVICE)
            .and_then(|b| b.member("ActionInvoked"))
            .map(|b| b.build());
        let Ok(rule) = rule else { return };
        let Ok(messages) = zbus::blocking::MessageIterator::for_match_rule(rule, connection, Some(8)) else {
            return;
        };
        let (ours, reactions) = (Arc::clone(&self.ours), self.reactions.clone());
        let _ = std::thread::Builder::new().name("download-notice-actions".into()).spawn(move || {
            for message in messages.flatten() {
                let Ok((id, action)) = message.body().deserialize::<(u32, String)>() else { continue };
                let ours = ours.lock().unwrap_or_else(PoisonError::into_inner).contains(&id);
                if ours && action == "default" && reactions.send(Reaction::Open).is_err() {
                    return;
                }
            }
        });
    }
}

impl Sink for Desktop {
    fn show(&mut self, notice: &Notice) -> Result<Option<u32>, String> {
        let connection = match &self.connection {
            Some(c) => c.clone(),
            None => {
                let c = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
                self.connection = Some(c.clone());
                c
            }
        };
        self.listen(&connection);
        let mut hints: std::collections::HashMap<&str, zbus::zvariant::Value<'_>> =
            std::collections::HashMap::new();
        hints.insert("desktop-entry", "axion".into());
        hints.insert("category", "transfer.error".into());
        let actions = vec!["default", tr("Show All Downloads")];
        let reply = connection
            .call_method(
                Some(SERVICE),
                PATH,
                Some(SERVICE),
                "Notify",
                // app name, replaces id, icon, summary, body, actions, hints, timeout (-1: the
                // service's own).
                &("Axion", 0u32, "axion", notice.title.as_str(), notice.body.as_str(), actions, hints, -1i32),
            )
            .map_err(|e| e.to_string())?;
        let id: u32 = reply.body().deserialize().map_err(|e| e.to_string())?;
        self.ours.lock().unwrap_or_else(PoisonError::into_inner).insert(id);
        Ok(Some(id))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    fn failed(file: &str, reason: &str) -> Failed {
        Failed { file: file.into(), reason: reason.into() }
    }

    struct Recorder(Sender<Notice>);

    impl Sink for Recorder {
        fn show(&mut self, notice: &Notice) -> Result<Option<u32>, String> {
            self.0.send(notice.clone()).map_err(|e| e.to_string())?;
            Ok(None)
        }
    }

    struct Broken;

    impl Sink for Broken {
        fn show(&mut self, _: &Notice) -> Result<Option<u32>, String> {
            Err("no notification service".into())
        }
    }

    #[test]
    fn one_failure_names_the_file_and_the_short_reason() {
        let n = compose(&[failed(
            "Magic.Repo.Man.S01E11.mp4",
            "The site refused the download (HTTP 403) even with the page's own headers. It probably only serves the video on its own page.",
        )])
        .expect("a notice");
        assert_eq!(n.title, "Download failed");
        assert_eq!(
            n.body,
            "Magic.Repo.Man.S01E11.mp4: The site refused the download (HTTP 403) even with the page's own headers"
        );
    }

    #[test]
    fn several_failures_are_one_notice_that_lists_a_few_files() {
        let list: Vec<Failed> = (1..=5).map(|i| failed(&format!("v{i}.mp4"), "gone")).collect();
        let n = compose(&list).expect("a notice");
        assert_eq!(n.title, "Downloads failed");
        assert_eq!(n.body, "5 downloads failed: v1.mp4, v2.mp4, v3.mp4, …");
        assert_eq!(compose(&[]), None);
        assert_eq!(compose(&[failed("a.mp4", "")]).expect("one").body, "a.mp4");
    }

    #[test]
    fn reasons_are_cut_to_a_sentence_and_a_length() {
        assert_eq!(short_reason("First. Second."), "First");
        assert_eq!(short_reason("  No full stop  "), "No full stop");
        let long = "x".repeat(400);
        let cut = short_reason(&long);
        assert_eq!(cut.chars().count(), REASON_CHARS);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn failures_that_arrive_together_are_shown_once() {
        let (shown_tx, shown) = channel();
        let (_tx, reactions) = channel();
        let notifier = Notifier::start(Duration::from_millis(150), Box::new(Recorder(shown_tx)), reactions);
        notifier.failed(failed("a.mp4", "gone"));
        notifier.failed(failed("b.mp4", "gone"));
        let first = shown.recv_timeout(Duration::from_secs(3)).expect("one notification");
        assert_eq!(first.title, "Downloads failed");
        // A failure after the group has its own.
        notifier.failed(failed("c.mp4", "gone"));
        let second = shown.recv_timeout(Duration::from_secs(3)).expect("a second one");
        assert_eq!(second.title, "Download failed");
        assert!(shown.recv_timeout(Duration::from_millis(300)).is_err(), "no third");
    }

    #[test]
    fn a_missing_notification_service_is_not_a_problem() {
        let (_tx, reactions) = channel();
        let notifier = Notifier::start(Duration::from_millis(10), Box::new(Broken), reactions);
        notifier.failed(failed("a.mp4", "gone"));
        notifier.failed(failed("b.mp4", "gone"));
        // The worker survives errors and keeps taking failures.
        std::thread::sleep(Duration::from_millis(100));
        notifier.failed(failed("c.mp4", "gone"));
        assert!(notifier.reactions().is_empty());
    }
}

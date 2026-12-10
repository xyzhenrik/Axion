//! Desktop notifications through the freedesktop `org.freedesktop.Notifications` D-Bus service,
//! or inside a Flatpak through the notification portal ([`portal`]).
//!
//! One thread sends (the bus may be slow or missing) and one long-lived thread listens for what
//! the user does with the notifications; both wake the window's event loop, which sleeps while
//! idle. What cannot be shown comes back as [`Event::Undelivered`], for the window to show
//! itself.

mod portal;

use std::collections::HashMap;
use std::hash::Hash;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axion_config::{SystemNotifications, Updates};
use axion_engine::cef::Waker;
use axion_update::{Clock, Release};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::Value;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// The desktop entry (and icon theme name) the desktop integration installs.
const DESKTOP_ENTRY: &str = "axion";
const APP_NAME: &str = "Axion";
/// The action key a click on the notification's body invokes (freedesktop spec).
pub const DEFAULT_ACTION: &str = "default";
/// Normal urgency (low 0, normal 1, critical 2).
pub const URGENCY_NORMAL: u8 = 1;
pub const URGENCY_LOW: u8 = 0;
/// The server's own default timeout.
pub const TIMEOUT_DEFAULT: i32 = -1;
/// A server that does not answer (the bus may try to start one that never comes) is given up on
/// after this, and the window shows the message itself.
const CALL_TIMEOUT: Duration = Duration::from_secs(3);
/// Side of the picture sent along when the desktop does not know Axion's icon (px).
const ICON_SIDE: u32 = 64;

/// What a notification is about: handed back with the user's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    Info,
    /// A new version: open Info & Updates.
    Update,
    /// A downloaded file.
    File(PathBuf),
    /// Something that can be taken back, by the browser's number for it.
    Undo(u64),
}

/// One notification. Texts are already translated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub summary: String,
    pub body: String,
    /// freedesktop category (`transfer.complete`, ...).
    pub category: &'static str,
    pub urgency: u8,
    /// Not kept in the desktop's notification list.
    pub transient: bool,
    pub timeout_ms: i32,
    /// Buttons as (key, label); [`DEFAULT_ACTION`] (a click on the body) is added by itself.
    pub actions: Vec<(&'static str, String)>,
    /// Pointless without its button ("Undo"): a server without buttons does not get it.
    pub needs_action: bool,
    /// Replaces the notification last sent with the same slot.
    pub slot: Option<String>,
    pub intent: Intent,
}

impl Message {
    pub fn new(summary: impl Into<String>, body: impl Into<String>, category: &'static str) -> Self {
        Self {
            summary: summary.into(),
            body: body.into(),
            category,
            urgency: URGENCY_NORMAL,
            transient: false,
            timeout_ms: TIMEOUT_DEFAULT,
            actions: Vec::new(),
            needs_action: false,
            slot: None,
            intent: Intent::Info,
        }
    }

    pub fn action(mut self, key: &'static str, label: impl Into<String>) -> Self {
        self.actions.push((key, label.into()));
        self
    }

    pub fn intent(mut self, intent: Intent) -> Self {
        self.intent = intent;
        self
    }

    pub fn slot(mut self, slot: impl Into<String>) -> Self {
        self.slot = Some(slot.into());
        self
    }

    /// Key and label pairs, flattened like `Notify` wants them. The body's click does what the
    /// first button does.
    fn flat_actions(&self) -> Vec<&str> {
        let default = self.actions.first().map(|(_, label)| [DEFAULT_ACTION, label.as_str()]);
        default
            .into_iter()
            .flatten()
            .chain(self.actions.iter().flat_map(|(key, label)| [*key, label.as_str()]))
            .collect()
    }
}

/// What came of a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The user clicked it or one of its buttons. `token` is the xdg-activation token that lets
    /// the window come to the front.
    Invoked { intent: Intent, action: String, token: Option<String> },
    /// The desktop did not show it: the window has to.
    Undelivered(Box<Message>),
}

/// Where a message goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Desktop { buttons: bool },
    Window,
}

/// `capabilities` is the server's list, `None` without a server. `always` also sends what then
/// lacks its button.
pub fn delivery(mode: SystemNotifications, capabilities: Option<&[String]>, needs_action: bool) -> Delivery {
    let Some(capabilities) = capabilities else { return Delivery::Window };
    let buttons = capabilities.iter().any(|c| c == "actions");
    match mode {
        SystemNotifications::Never => Delivery::Window,
        SystemNotifications::Auto if needs_action && !buttons => Delivery::Window,
        SystemNotifications::Auto | SystemNotifications::Always => Delivery::Desktop { buttons },
    }
}

/// Whether an automatically found `release` is announced: the checks are on, it is not skipped
/// or snoozed, and it was not announced before.
pub fn should_announce_update(updates: &Updates, release: &Release, clock: &dyn Clock) -> bool {
    updates.enabled
        && updates.notified_version != release.version.to_string()
        && axion_update::may_notify(updates, release, clock)
}

/// A signal of the notification server about one of its notifications.
#[derive(Clone, Debug)]
enum Signal<K> {
    Token(K, String),
    Action(K, String),
    Closed(K),
}

struct Open {
    intent: Intent,
    slot: Option<String>,
    token: Option<String>,
}

/// The notifications that are ours. The bus tells every client about every notification: only
/// ids in here are answered.
struct Table<K> {
    open: HashMap<K, Open>,
}

impl<K> Default for Table<K> {
    fn default() -> Self {
        Self { open: HashMap::new() }
    }
}

impl<K: Eq + Hash + Clone> Table<K> {
    /// The notification a new one of `slot` replaces.
    fn replaces(&self, slot: Option<&str>) -> Option<K> {
        let slot = slot?;
        self.open.iter().find(|(_, o)| o.slot.as_deref() == Some(slot)).map(|(k, _)| k.clone())
    }

    fn register(&mut self, id: K, intent: Intent, slot: Option<String>) {
        if let Some(old) = self.replaces(slot.as_deref()) {
            self.open.remove(&old);
        }
        self.open.insert(id, Open { intent, slot, token: None });
    }

    fn signal(&mut self, signal: Signal<K>) -> Option<Event> {
        match signal {
            Signal::Token(id, token) => {
                self.open.get_mut(&id)?.token = Some(token);
                None
            }
            Signal::Action(id, action) => {
                let open = self.open.get_mut(&id)?;
                Some(Event::Invoked { intent: open.intent.clone(), action, token: open.token.take() })
            }
            Signal::Closed(id) => {
                self.open.remove(&id);
                None
            }
        }
    }
}

fn session_bus() -> zbus::Result<Connection> {
    zbus::blocking::connection::Builder::session()?.method_timeout(CALL_TIMEOUT).build()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock only means a listener panicked; the table is still usable.
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hands events to the window and wakes its loop.
#[derive(Clone)]
struct Outbox {
    events: Sender<Event>,
    waker: Option<Waker>,
}

impl Outbox {
    fn send(&self, event: Event) {
        // Fails only once the browser is gone.
        let _ = self.events.send(event);
        if let Some(waker) = &self.waker {
            waker.wake();
        }
    }
}

/// Sends notifications and collects what the user did with them.
pub struct Notifier {
    events: Receiver<Event>,
    outbox: Outbox,
    /// The sending thread, started with the first message.
    jobs: Option<Sender<(Message, SystemNotifications)>>,
}

impl Notifier {
    pub fn new(waker: Option<Waker>) -> Self {
        let (sender, events) = channel();
        Self { events, outbox: Outbox { events: sender, waker }, jobs: None }
    }

    /// Shows `message` on the sending thread.
    pub fn send(&mut self, message: Message, mode: SystemNotifications) {
        if self.jobs.is_none() {
            let (jobs, queue) = channel();
            let outbox = self.outbox.clone();
            let spawned =
                std::thread::Builder::new().name("notify".into()).spawn(move || send_loop(&queue, &outbox));
            match spawned {
                Ok(_) => self.jobs = Some(jobs),
                Err(e) => tracing::warn!("desktop notification thread not started: {e}"),
            }
        }
        let undelivered = match &self.jobs {
            Some(jobs) => jobs.send((message, mode)).err().map(|e| e.0.0),
            None => Some(message),
        };
        if let Some(message) = undelivered {
            self.jobs = None;
            self.outbox.send(Event::Undelivered(Box::new(message)));
        }
    }

    /// What happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

fn send_loop(queue: &Receiver<(Message, SystemNotifications)>, outbox: &Outbox) {
    let sandboxed = std::path::Path::new("/.flatpak-info").exists();
    let mut session: Option<Session> = None;
    for (message, mode) in queue {
        if session.is_none() {
            session = Session::open(sandboxed, outbox)
                .inspect_err(|e| tracing::debug!("no desktop notifications: {e}"))
                .ok();
        }
        let shown = match &mut session {
            Some(session) => session.show(&message, mode),
            None => Ok(false),
        };
        match shown {
            Ok(true) => {}
            Ok(false) => outbox.send(Event::Undelivered(Box::new(message))),
            Err(e) => {
                tracing::debug!("desktop notification not shown: {e}");
                // The bus or the server went away: the next one connects again.
                session = None;
                outbox.send(Event::Undelivered(Box::new(message)));
            }
        }
    }
}

enum Session {
    Freedesktop(Freedesktop),
    Portal(portal::Portal),
}

impl Session {
    fn open(sandboxed: bool, outbox: &Outbox) -> zbus::Result<Self> {
        Ok(if sandboxed {
            Self::Portal(portal::Portal::open(outbox)?)
        } else {
            Self::Freedesktop(Freedesktop::open(outbox)?)
        })
    }

    /// `Ok(false)`: not shown, by the decision of [`delivery`].
    fn show(&mut self, message: &Message, mode: SystemNotifications) -> zbus::Result<bool> {
        match self {
            Self::Freedesktop(s) => s.show(message, mode),
            Self::Portal(s) => s.show(message, mode),
        }
    }
}

struct Freedesktop {
    connection: Connection,
    table: Arc<Mutex<Table<u32>>>,
}

impl Freedesktop {
    fn open(outbox: &Outbox) -> zbus::Result<Self> {
        let connection = session_bus()?;
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(SERVICE)?
            .path(PATH)?
            .build();
        // Listening starts before the first call, so a quick click is not missed.
        let signals = MessageIterator::for_match_rule(rule, &connection, Some(64))?;
        let table: Arc<Mutex<Table<u32>>> = Arc::default();
        let (shared, outbox) = (Arc::clone(&table), outbox.clone());
        std::thread::Builder::new().name("notify-listen".into()).spawn(move || {
            for message in signals {
                let Ok(message) = message else { break };
                let Some(signal) = parse_signal(&message) else { continue };
                let event = lock(&shared).signal(signal);
                if let Some(event) = event {
                    outbox.send(event);
                }
            }
        })?;
        Ok(Self { connection, table })
    }

    fn capabilities(&self) -> Option<Vec<String>> {
        self.connection
            .call_method(Some(SERVICE), PATH, Some(SERVICE), "GetCapabilities", &())
            .and_then(|reply| reply.body().deserialize())
            .inspect_err(|e| tracing::debug!("no notification server: {e}"))
            .ok()
    }

    fn show(&mut self, message: &Message, mode: SystemNotifications) -> zbus::Result<bool> {
        let capabilities = self.capabilities();
        let Delivery::Desktop { buttons } = delivery(mode, capabilities.as_deref(), message.needs_action)
        else {
            return Ok(false);
        };
        let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
        hints.insert("urgency", Value::U8(message.urgency));
        hints.insert("desktop-entry", Value::from(DESKTOP_ENTRY));
        hints.insert("category", Value::from(message.category));
        if message.transient {
            hints.insert("transient", Value::from(true));
        }
        if let Some(image) = fallback_image() {
            hints.insert("image-data", Value::from(image));
        }
        let actions = if buttons { message.flat_actions() } else { Vec::new() };
        // Held across the call: the listener looks the id up only once it is in the table.
        let mut table = lock(&self.table);
        let replaces = table.replaces(message.slot.as_deref()).unwrap_or(0);
        let id: u32 = self
            .connection
            .call_method(
                Some(SERVICE),
                PATH,
                Some(SERVICE),
                "Notify",
                &(
                    APP_NAME,
                    replaces,
                    DESKTOP_ENTRY,
                    message.summary.as_str(),
                    message.body.as_str(),
                    actions,
                    hints,
                    message.timeout_ms,
                ),
            )?
            .body()
            .deserialize()?;
        table.register(id, message.intent.clone(), message.slot.clone());
        Ok(true)
    }
}

fn parse_signal(message: &zbus::Message) -> Option<Signal<u32>> {
    let header = message.header();
    let body = message.body();
    match header.member()?.as_str() {
        "ActionInvoked" => body.deserialize().ok().map(|(id, key)| Signal::Action(id, key)),
        "ActivationToken" => body.deserialize().ok().map(|(id, token)| Signal::Token(id, token)),
        "NotificationClosed" => body.deserialize::<(u32, u32)>().ok().map(|(id, _)| Signal::Closed(id)),
        _ => None,
    }
}

/// `image-data` (width, height, row stride, alpha, bits, channels, pixels).
type ImageData = (i32, i32, i32, bool, i32, i32, Vec<u8>);

/// The app icon's pixels, only where the desktop cannot find the icon by name (a build that
/// was never installed).
fn fallback_image() -> Option<ImageData> {
    if desktop_entry_installed() {
        return None;
    }
    let icon = crate::app_icon::image(crate::app_icon::Variant::Light)?;
    let small = image::imageops::resize(&icon, ICON_SIDE, ICON_SIDE, image::imageops::FilterType::Triangle);
    let side = i32::try_from(ICON_SIDE).ok()?;
    Some((side, side, side * 4, true, 8, 4, small.into_raw()))
}

fn desktop_entry_installed() -> bool {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    home.into_iter()
        .chain([PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")])
        .any(|dir| dir.join("applications/axion.desktop").exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axion_update::Version;

    struct Fixed(u64);
    impl Clock for Fixed {
        fn now(&self) -> u64 {
            self.0
        }
    }

    fn release(version: &str) -> Release {
        Release {
            version: Version::parse(version).expect("version"),
            tag: format!("v{version}"),
            name: String::new(),
            notes: String::new(),
            page_url: String::new(),
            prerelease: false,
            assets: Vec::new(),
        }
    }

    #[test]
    fn an_update_is_announced_once_unless_skipped_or_snoozed() {
        let clock = Fixed(1000);
        let r = release("0.4.0");
        assert!(should_announce_update(&Updates::default(), &r, &clock));
        let off = Updates { enabled: false, ..Updates::default() };
        assert!(!should_announce_update(&off, &r, &clock));
        let told = Updates { notified_version: "0.4.0".into(), ..Updates::default() };
        assert!(!should_announce_update(&told, &r, &clock));
        assert!(should_announce_update(&told, &release("0.5.0"), &clock));
        let skipped = Updates { skipped_version: "0.4.0".into(), ..Updates::default() };
        assert!(!should_announce_update(&skipped, &r, &clock));
        let snoozed = Updates { remind_until: 5000, ..Updates::default() };
        assert!(!should_announce_update(&snoozed, &r, &clock));
        assert!(should_announce_update(&snoozed, &r, &Fixed(6000)));
    }

    #[test]
    fn the_fallback_follows_the_mode_and_the_servers_capabilities() {
        use SystemNotifications::{Always, Auto, Never};
        let full = vec!["body".to_owned(), "actions".to_owned()];
        let plain = vec!["body".to_owned()];
        for needs in [false, true] {
            assert_eq!(delivery(Auto, None, needs), Delivery::Window, "no server");
            assert_eq!(delivery(Always, None, needs), Delivery::Window);
            assert_eq!(delivery(Never, Some(&full), needs), Delivery::Window);
            assert_eq!(delivery(Auto, Some(&full), needs), Delivery::Desktop { buttons: true });
        }
        assert_eq!(delivery(Auto, Some(&plain), false), Delivery::Desktop { buttons: false });
        assert_eq!(delivery(Auto, Some(&plain), true), Delivery::Window, "Undo needs its button");
        assert_eq!(delivery(Always, Some(&plain), true), Delivery::Desktop { buttons: false });
    }

    #[test]
    fn only_our_ids_are_answered() {
        let mut table: Table<u32> = Table::default();
        table.register(7, Intent::Undo(1), Some("tab".into()));
        assert_eq!(table.signal(Signal::Action(8, "undo".into())), None, "another program's");
        assert_eq!(table.signal(Signal::Token(8, "x".into())), None);
        assert_eq!(table.signal(Signal::Token(7, "token-1".into())), None);
        assert_eq!(
            table.signal(Signal::Action(7, "undo".into())),
            Some(Event::Invoked {
                intent: Intent::Undo(1),
                action: "undo".into(),
                token: Some("token-1".into())
            })
        );
        assert_eq!(table.signal(Signal::Closed(7)), None);
        assert_eq!(table.signal(Signal::Action(7, "undo".into())), None, "closed");
    }

    #[test]
    fn a_slot_replaces_its_earlier_notification() {
        let mut table: Table<u32> = Table::default();
        table.register(1, Intent::Undo(1), Some("tab".into()));
        assert_eq!(table.replaces(Some("tab")), Some(1));
        assert_eq!(table.replaces(Some("network")), None);
        assert_eq!(table.replaces(None), None);
        // The server may hand out a new id: the old one is forgotten either way.
        table.register(2, Intent::Undo(2), Some("tab".into()));
        assert_eq!(table.open.len(), 1);
        assert_eq!(table.replaces(Some("tab")), Some(2));
    }

    #[test]
    fn the_body_click_does_what_the_first_button_does() {
        let message =
            Message::new("a", "b", "transfer.complete").action("open", "Open").action("dir", "Show");
        assert_eq!(message.flat_actions(), ["default", "Open", "open", "Open", "dir", "Show"]);
        assert!(Message::new("a", "b", "c").flat_actions().is_empty());
    }

    /// A stand-in notification server, to run the real thread and signals against:
    /// `AXION_FAKE_NOTIFY=1 dbus-run-session -- cargo test -p axion-app fake_server -- --ignored`.
    /// Never on the desktop's own bus (it would take the real server's name).
    struct Fake;

    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl Fake {
        fn get_capabilities(&self) -> Vec<String> {
            vec!["actions".into(), "body".into()]
        }

        #[allow(clippy::too_many_arguments)]
        async fn notify(
            &self,
            #[zbus(connection)] connection: &zbus::Connection,
            _app_name: String,
            _replaces_id: u32,
            _app_icon: String,
            _summary: String,
            _body: String,
            actions: Vec<String>,
            hints: HashMap<String, zbus::zvariant::OwnedValue>,
            _timeout: i32,
        ) -> u32 {
            assert!(hints.contains_key("desktop-entry") && hints.contains_key("category"));
            assert_eq!(actions, ["default", "Undo", "undo", "Undo"]);
            // The answer arrives before the call returns: the sender must still match it.
            for (member, text) in [("ActivationToken", "token-9"), ("ActionInvoked", "undo")] {
                connection
                    .emit_signal(None::<&str>, PATH, SERVICE, member, &(42u32, text))
                    .await
                    .expect("signal");
            }
            42
        }
    }

    #[test]
    #[ignore = "needs a private session bus (dbus-run-session)"]
    fn fake_server() {
        assert!(std::env::var_os("AXION_FAKE_NOTIFY").is_some(), "run under dbus-run-session");
        let _server = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.name(SERVICE))
            .and_then(|b| b.serve_at(PATH, Fake))
            .and_then(|b| b.build())
            .expect("a bus with the name free");
        let mut notifier = Notifier::new(None);
        let mut message = Message::new("Tab closed", "Example", "x-axion.undo")
            .action("undo", "Undo")
            .intent(Intent::Undo(3));
        message.needs_action = true;
        notifier.send(message.clone(), SystemNotifications::Auto);
        let event = notifier.events.recv_timeout(Duration::from_secs(5)).expect("an answer");
        assert_eq!(
            event,
            Event::Invoked { intent: Intent::Undo(3), action: "undo".into(), token: Some("token-9".into()) }
        );
        // "never" comes back for the window to show.
        notifier.send(message.clone(), SystemNotifications::Never);
        let event = notifier.events.recv_timeout(Duration::from_secs(5)).expect("returned");
        assert_eq!(event, Event::Undelivered(Box::new(message)));
    }
}

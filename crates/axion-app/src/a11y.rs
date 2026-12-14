//! Screen reader support for Axion's own interface (roadmap WP5): one AccessKit adapter per
//! window (AT-SPI on Linux, UI Automation on Windows) over the kit's accessibility tree
//! (`axion_kit::a11y`).
//!
//! # Cost
//!
//! `preferences.accessibility.enabled`:
//! - `auto` (default): the adapter is made with the window, but the tree is built only after an
//!   assistive technology asked for it (AccessKit calls the activation handler then) and only
//!   while it listens; without a screen reader nothing is built.
//! - `on`: the same, and Chromium builds its page accessibility from the start
//!   (`--force-renderer-accessibility`, see `settings::accessibility`).
//! - `off`: no adapter, no accessibility bus connection.
//!
//! # Threads
//!
//! AccessKit calls the handlers on its own thread. They only flip flags and queue action
//! requests in [`Inbox`] and wake the event loop; the window thread builds the tree and runs
//! the actions ([`WindowAccess::sync`]) after its kit frame.
//!
//! # Testing without a screen reader
//!
//! `AXION_A11Y_DUMP=FILE` writes the window's tree as indented text (role, name, value, states)
//! to `FILE` after every kit build that changed it, whether or not an assistive technology
//! listens: the tree a reader would walk, checked by eye or by a script, followed by the order
//! Tab moves the focus ring in (keyboard-only use).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use accesskit::{ActionRequest, TreeUpdate};
use axion_config::{AssistiveTech, Config};
use axion_kit::{Live, Ui, WindowA11y};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

/// What AccessKit's thread hands to the window.
#[derive(Default)]
struct Inbox {
    /// An assistive technology wants the tree (a full one next).
    requested: AtomicBool,
    /// It listens (between activation and deactivation).
    active: AtomicBool,
    actions: Mutex<Vec<ActionRequest>>,
    waker: Mutex<Option<axion_engine::cef::Waker>>,
}

impl Inbox {
    fn wake(&self) {
        if let Some(waker) = self.waker.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            waker.wake();
        }
    }
}

struct Activation(Arc<Inbox>);

impl accesskit::ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        // Built on the window's thread (`WindowAccess::sync`), handed over with
        // `update_if_active`.
        self.0.active.store(true, Ordering::Release);
        self.0.requested.store(true, Ordering::Release);
        self.0.wake();
        None
    }
}

struct Actions(Arc<Inbox>);

impl accesskit::ActionHandler for Actions {
    fn do_action(&mut self, request: ActionRequest) {
        self.0.actions.lock().unwrap_or_else(PoisonError::into_inner).push(request);
        self.0.wake();
    }
}

struct Deactivation(Arc<Inbox>);

impl accesskit::DeactivationHandler for Deactivation {
    fn deactivate_accessibility(&mut self) {
        self.0.active.store(false, Ordering::Release);
    }
}

/// Whether windows get an adapter with this config.
pub fn wanted(config: &Config) -> bool {
    config.preferences.accessibility.enabled != AssistiveTech::Off
}

/// The window's attributes for an adapter: AccessKit must be attached before the window is
/// shown for the first time, so it starts hidden ([`attach`] shows it). Wayland has no hidden
/// windows (the attribute does nothing there, and AccessKit needs none).
pub fn attributes(attributes: WindowAttributes, config: &Config) -> WindowAttributes {
    if wanted(config) { attributes.with_visible(false) } else { attributes }
}

/// Attaches the adapter to a window made with [`attributes`] and shows the window.
pub fn attach(event_loop: &ActiveEventLoop, window: &Window, config: &Config) -> Option<WindowAccess> {
    if !wanted(config) {
        return None;
    }
    let inbox = Arc::new(Inbox::default());
    let adapter = accesskit_winit::Adapter::with_direct_handlers(
        event_loop,
        window,
        Activation(inbox.clone()),
        Actions(inbox.clone()),
        Deactivation(inbox.clone()),
    );
    window.set_visible(true);
    tracing::debug!("accessibility adapter attached");
    Some(WindowAccess {
        adapter,
        inbox,
        built: None,
        announcement: String::new(),
        announced: 0,
        dump: std::env::var_os("AXION_A11Y_DUMP").map(std::path::PathBuf::from),
        dumped: None,
    })
}

/// A window's screen reader support (see the module docs).
pub struct WindowAccess {
    adapter: accesskit_winit::Adapter,
    inbox: Arc<Inbox>,
    /// The kit build the adapter last got the tree of.
    built: Option<u64>,
    /// The newest announcement (a download that finished).
    announcement: String,
    /// The downloads' finish count it was made for.
    announced: u64,
    dump: Option<std::path::PathBuf>,
    /// The kit build last written to `dump`.
    dumped: Option<u64>,
}

impl WindowAccess {
    /// The event loop's waker: AccessKit's requests wake it.
    pub fn set_waker(&self, waker: Option<axion_engine::cef::Waker>) {
        *self.inbox.waker.lock().unwrap_or_else(PoisonError::into_inner) = waker;
    }

    /// Every window event goes through here first (focus and bounds for the adapter).
    pub fn process_event(&mut self, window: &Window, event: &WindowEvent) {
        self.adapter.process_event(window, event);
    }

    /// Whether an assistive technology listens.
    pub fn active(&self) -> bool {
        self.inbox.active.load(Ordering::Acquire)
    }

    /// Something to say (it is spoken when the text changes): the newest finished download.
    pub fn announce(&mut self, text: String) {
        if text != self.announcement {
            self.announcement = text;
            // The next sync sends the tree with it.
            self.built = None;
            self.dumped = None;
        }
    }

    /// The downloads' finish count; `text` (asked only when it changed) is announced once per
    /// finish (see `Downloads::finished_count`).
    pub fn announce_download(&mut self, seq: u64, text: impl FnOnce() -> Option<String>) {
        if seq != self.announced {
            self.announced = seq;
            if let Some(text) = text() {
                self.announce(text);
            }
        }
    }

    /// The action requests that came in since the last call.
    pub fn take_actions(&self) -> Vec<ActionRequest> {
        std::mem::take(&mut *self.inbox.actions.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// After a kit frame: sends the tree of `ui`'s last build (number `build`) when an assistive
    /// technology listens and it changed (or was asked for), and writes the dump.
    /// `name` (the window's name) is only asked for then.
    pub fn sync<M>(&mut self, ui: &Ui<M>, build: u64, name: impl FnOnce() -> String) {
        let requested = self.inbox.requested.swap(false, Ordering::AcqRel);
        let send = self.active() && (requested || self.built != Some(build));
        let write = self.dump.is_some() && self.dumped != Some(build);
        if !send && !write {
            return;
        }
        let name = name();
        let announcement =
            (!self.announcement.is_empty()).then_some((self.announcement.as_str(), Live::Polite));
        let window = WindowA11y { name: &name, announcement };
        if send {
            self.built = Some(build);
            self.adapter.update_if_active(|| ui.accessibility_tree(&window));
        }
        if let Some(path) = &self.dump
            && write
        {
            self.dumped = Some(build);
            let mut text = dump(&ui.accessibility_tree(&window));
            // Keyboard-only use: the order Tab moves the focus ring in.
            text.push_str("\nTab order:\n");
            for key in ui.focus_chain() {
                text.push_str("  ");
                text.push_str(&ui.key_path(key).unwrap_or_else(|| format!("{key:?}")));
                text.push('\n');
            }
            if let Err(e) = std::fs::write(path, text) {
                tracing::warn!("AXION_A11Y_DUMP: writing {} failed: {e}", path.display());
            }
        }
    }
}

/// The tree as indented lines: role, name, value and states, children below their parent.
pub fn dump(tree: &TreeUpdate) -> String {
    fn walk(
        tree: &TreeUpdate,
        id: accesskit::NodeId,
        depth: usize,
        focus: accesskit::NodeId,
        out: &mut String,
    ) {
        let Some((_, n)) = tree.nodes.iter().find(|(i, _)| *i == id) else { return };
        out.push_str(&"  ".repeat(depth));
        out.push_str(&format!("{:?}", n.role()));
        if let Some(label) = n.label() {
            out.push_str(&format!(" {label:?}"));
        }
        if let Some(value) = n.value() {
            out.push_str(&format!(" value={value:?}"));
        }
        if let Some(toggled) = n.toggled() {
            out.push_str(&format!(" toggled={toggled:?}"));
        }
        if n.is_selected() == Some(true) {
            out.push_str(" selected");
        }
        if n.is_expanded() == Some(true) {
            out.push_str(" expanded");
        }
        if n.is_disabled() {
            out.push_str(" disabled");
        }
        if id == focus {
            out.push_str(" focused");
        }
        if let Some(live) = n.live() {
            out.push_str(&format!(" live={live:?}"));
        }
        out.push('\n');
        for &child in n.children() {
            walk(tree, child, depth + 1, focus, out);
        }
    }
    let mut out = String::new();
    if let Some(info) = &tree.tree {
        walk(tree, info.root, 0, tree.focus, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_means_no_adapter_and_a_visible_window() {
        let mut config = Config::default();
        assert!(wanted(&config), "auto by default");
        config.preferences.accessibility.enabled = AssistiveTech::Off;
        assert!(!wanted(&config));
        let attrs = attributes(Window::default_attributes(), &config);
        assert!(attrs.visible);
        config.preferences.accessibility.enabled = AssistiveTech::Auto;
        assert!(!attributes(Window::default_attributes(), &config).visible);
    }

    #[test]
    fn the_dump_shows_roles_names_and_focus() {
        let mut ui: Ui<()> =
            Ui::new(axion_kit::KitTheme::from_config(&Config::default(), axion_config::Scheme::Light));
        let mut on = true;
        let info = axion_kit::FrameInfo { viewport: [400.0, 300.0], scale: 1.0, time: 0.0 };
        ui.frame(info, |ui| {
            ui.button("reload").icon(axion_kit::Icon::Shield).tooltip("Reload");
            ui.switch("blocking", &mut on).a11y_label("Block trackers");
        });
        let tree =
            ui.accessibility_tree(&WindowA11y { name: "Axion", announcement: Some(("Done", Live::Polite)) });
        let text = dump(&tree);
        assert!(text.starts_with("Window \"Axion\" focused\n"), "{text}");
        assert!(text.contains("  Button \"Reload\"\n"), "{text}");
        assert!(text.contains("  Switch \"Block trackers\" toggled=True\n"), "{text}");
        assert!(text.contains("  Status \"Done\" live=Polite\n"), "{text}");
    }
}

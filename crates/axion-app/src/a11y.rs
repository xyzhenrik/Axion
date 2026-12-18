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
//! Tab moves the focus ring in (keyboard-only use). The visible tab's page is in it too (the
//! dump turns the page's accessibility on, like a screen reader does).
//!
//! # Pages
//!
//! The visible tab's page (`crate::page_access`) is an AccessKit subtree of its own, grafted
//! under a node that covers the page area. The window's tree goes out first (with the graft
//! node), then the page's subtree (whole the first time, after that only what changed); while
//! no control of Axion's has the focus, the focus is on the graft node, so the page's focused
//! node is the reader's.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use accesskit::{ActionRequest, Affine, Node, NodeId, Rect, Role, TreeId, TreeUpdate};
use axion_config::{AssistiveTech, Config};
use axion_kit::{Live, Ui, WindowA11y};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::HasDisplayHandle as _;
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

/// How a window comes up so that AccessKit's adapter exists before the window is shown.
///
/// AccessKit's winit adapter panics when the window is already visible, and a window made with
/// `with_maximized(true)` is: on Windows winit maximizes it with `ShowWindow(SW_MAXIMIZE)`
/// right after creating it, which shows it. So a window that gets an adapter is created hidden
/// and not maximized; [`reveal`] maximizes and shows it once the adapter is attached and the
/// window is placed (so it never flashes at a wrong size or place either).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowPlan {
    /// `with_visible` of the window's attributes.
    pub visible_at_creation: bool,
    /// `with_maximized` of the window's attributes.
    pub maximized_at_creation: bool,
    /// [`reveal`] maximizes the window (it was asked to start maximized).
    pub maximize_on_reveal: bool,
    /// [`reveal`] maximizes before it shows the window (Windows: maximizing shows it, straight
    /// at its final size); else after (X11: the window manager only maximizes a mapped window).
    pub maximize_first: bool,
}

/// What a window is made with. `deferred`: an adapter will be attached to it and the display
/// server has hidden windows (not Wayland, where AccessKit needs none). `maximize_first`: the
/// platform maximizes a hidden window (everything but X11).
pub fn show_plan(deferred: bool, maximized: bool, maximize_first: bool) -> ShowPlan {
    if deferred {
        ShowPlan {
            visible_at_creation: false,
            maximized_at_creation: false,
            maximize_on_reveal: maximized,
            maximize_first,
        }
    } else {
        ShowPlan {
            visible_at_creation: true,
            maximized_at_creation: maximized,
            maximize_on_reveal: false,
            maximize_first,
        }
    }
}

/// The plan for a window of this event loop with this config.
pub fn plan_for(event_loop: &ActiveEventLoop, config: &Config, maximized: bool) -> ShowPlan {
    let wayland = event_loop
        .display_handle()
        .is_ok_and(|d| matches!(d.as_raw(), winit::raw_window_handle::RawDisplayHandle::Wayland(_)));
    show_plan(wanted(config) && !wayland, maximized, !cfg!(target_os = "linux"))
}

/// The window's attributes for `plan` (see [`ShowPlan`]).
pub fn attributes(attributes: WindowAttributes, plan: ShowPlan) -> WindowAttributes {
    attributes.with_visible(plan.visible_at_creation).with_maximized(plan.maximized_at_creation)
}

/// Maximizes (if asked) and shows a window made with [`attributes`]; call it after
/// [`attach`] (whether or not that found an adapter) and after the window is placed.
pub fn reveal(window: &Window, plan: ShowPlan) {
    if plan.visible_at_creation {
        return;
    }
    if plan.maximize_on_reveal && plan.maximize_first {
        window.set_maximized(true);
    }
    window.set_visible(true);
    if plan.maximize_on_reveal && !plan.maximize_first {
        window.set_maximized(true);
    }
}

/// Attaches the adapter to a window made with [`attributes`] (still hidden: [`reveal`] shows
/// it). No adapter (none wanted, or creating it failed: the window then goes without screen
/// reader support, but it starts) is `None`.
pub fn attach(event_loop: &ActiveEventLoop, window: &Window, config: &Config) -> Option<WindowAccess> {
    if !wanted(config) {
        return None;
    }
    let inbox = Arc::new(Inbox::default());
    // The adapter panics when the window was already shown: a start must never die of that.
    let made = crate::survive(|| {
        accesskit_winit::Adapter::with_direct_handlers(
            event_loop,
            window,
            Activation(inbox.clone()),
            Actions(inbox.clone()),
            Deactivation(inbox.clone()),
        )
    });
    let Some(adapter) = made else {
        tracing::warn!(
            "the accessibility adapter could not be created: starting without screen reader support"
        );
        return None;
    };
    tracing::debug!("accessibility adapter attached");
    Some(WindowAccess {
        adapter,
        inbox,
        built: None,
        announcement: String::new(),
        announced: 0,
        dump: std::env::var_os("AXION_A11Y_DUMP").map(std::path::PathBuf::from),
        dumped: None,
        graft: None,
        page_pushed: None,
        focus_on_graft: false,
        kit_unfocused: false,
        dumped_graft: None,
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
    /// The page's graft node the adapter has: its subtree and the page area (pt).
    graft: Option<Graft>,
    /// The page subtree the adapter has.
    page_pushed: Option<TreeId>,
    /// The adapter's focus is on the graft node (the page's focused node).
    focus_on_graft: bool,
    /// None of the kit's controls had the focus in the last tree sent.
    kit_unfocused: bool,
    /// The graft last written to `dump`.
    dumped_graft: Option<Graft>,
}

/// A page subtree's graft: its tree and the page area (x, y, width, height in pt).
type Graft = (TreeId, [f32; 4]);

/// The visible tab's page for [`WindowAccess::sync`].
pub struct PageGraft<'a> {
    pub page: &'a mut crate::page_access::PageAccess,
    /// The page area: x, y, width, height in pt.
    pub rect: [f32; 4],
}

/// The id of the page's graft node in the window's tree.
fn graft_id() -> NodeId {
    NodeId(axion_kit::KeyId::ROOT.child(&"#a11y-page").0)
}

/// Adds the graft node for `graft` to the window's tree (last child of the root).
fn add_graft(tree: &mut TreeUpdate, graft: Graft) {
    let (tree_id, [x, y, w, h]) = graft;
    let mut node = Node::new(Role::GenericContainer);
    node.set_tree_id(tree_id);
    let (x, y) = (f64::from(x), f64::from(y));
    node.set_bounds(Rect::new(x, y, x + f64::from(w), y + f64::from(h)));
    // The page's own coordinates start at the page area's corner.
    node.set_transform(Affine::translate((x, y)));
    let root = tree.tree.as_ref().map(|t| t.root);
    if let Some((_, root)) = tree.nodes.iter_mut().find(|(id, _)| Some(*id) == root) {
        root.push_child(graft_id());
    }
    tree.nodes.push((graft_id(), node));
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

    /// Whether the tree is wanted: an assistive technology listens, or `AXION_A11Y_DUMP` is set.
    pub fn wanted(&self) -> bool {
        self.active() || self.dump.is_some()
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
    /// technology listens and it changed (or was asked for), then the visible tab's page
    /// subtree when it changed, and writes the dump. `name` (the window's name) is only asked
    /// for when the window's tree is built.
    pub fn sync<M>(
        &mut self,
        ui: &Ui<M>,
        build: u64,
        name: impl FnOnce() -> String,
        mut page: Option<PageGraft<'_>>,
    ) {
        let requested = self.inbox.requested.swap(false, Ordering::AcqRel);
        let active = self.active();
        if requested {
            // A full tree: the page's subtree goes again too.
            self.graft = None;
            self.page_pushed = None;
            self.focus_on_graft = false;
        }
        let graft = page.as_ref().filter(|g| g.page.has_tree()).map(|g| (g.page.tree_id(), g.rect));
        let page_changed = page.as_ref().is_some_and(|g| g.page.changed());
        let send_root = active && (requested || self.built != Some(build) || graft != self.graft);
        let write =
            self.dump.is_some() && (self.dumped != Some(build) || page_changed || graft != self.dumped_graft);
        let push_page = active
            && graft.is_some()
            && (send_root || page_changed || self.page_pushed != graft.map(|g| g.0));
        if !send_root && !write && !push_page {
            return;
        }
        let root_tree = (send_root || write).then(|| {
            let name = name();
            let announcement =
                (!self.announcement.is_empty()).then_some((self.announcement.as_str(), Live::Polite));
            let window = WindowA11y { name: &name, announcement };
            let mut tree = ui.accessibility_tree(&window);
            let root = tree.tree.as_ref().map(|t| t.root);
            let unfocused = Some(tree.focus) == root;
            if let Some(graft) = graft {
                add_graft(&mut tree, graft);
                // The page has the focus when no control does (only once its subtree is there).
                if unfocused && self.page_pushed == Some(graft.0) {
                    tree.focus = graft_id();
                }
            }
            (tree, unfocused)
        });
        if send_root && let Some((tree, unfocused)) = &root_tree {
            self.built = Some(build);
            self.graft = graft;
            self.kit_unfocused = *unfocused;
            self.focus_on_graft = tree.focus == graft_id();
            if graft.is_none() {
                // Without its graft node the adapter drops the page's subtree.
                self.page_pushed = None;
            }
            self.adapter.update_if_active(|| tree.clone());
        }
        if let Some(g) = page.as_mut() {
            let width = g.rect[2];
            if push_page && let Some((tree_id, _)) = self.graft {
                let full = self.page_pushed != Some(tree_id);
                if let Some(update) = g.page.build(full, width) {
                    self.adapter.update_if_active(|| update);
                    self.page_pushed = Some(tree_id);
                }
                if self.kit_unfocused && !self.focus_on_graft && self.page_pushed == Some(tree_id) {
                    // The subtree is there now: the focus moves into the page.
                    self.focus_on_graft = true;
                    self.adapter.update_if_active(|| TreeUpdate {
                        nodes: Vec::new(),
                        tree: None,
                        tree_id: TreeId::ROOT,
                        focus: graft_id(),
                    });
                }
            } else if write {
                // Only the dump: the page's nodes as they are now.
                g.page.build(false, width);
            }
        }
        if let Some(path) = &self.dump
            && write
            && let Some((tree, _)) = &root_tree
        {
            self.dumped = Some(build);
            self.dumped_graft = graft;
            let snapshot = page.as_ref().filter(|_| graft.is_some()).and_then(|g| g.page.snapshot());
            let mut text = dump(tree, snapshot.as_ref());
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
/// A graft node's line is followed by `page`'s subtree (the page's nodes).
pub fn dump(tree: &TreeUpdate, page: Option<&TreeUpdate>) -> String {
    use std::collections::HashMap;
    type Index<'a> = HashMap<NodeId, &'a Node>;
    fn line(n: &Node, focused: bool, out: &mut String) {
        out.push_str(&format!("{:?}", n.role()));
        if let Some(label) = n.label() {
            out.push_str(&format!(" {label:?}"));
        }
        if let Some(value) = n.value() {
            out.push_str(&format!(" value={value:?}"));
        }
        if let Some(level) = n.level() {
            out.push_str(&format!(" level={level}"));
        }
        if let Some(url) = n.url() {
            out.push_str(&format!(" url={url:?}"));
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
        if n.is_hidden() {
            out.push_str(" hidden");
        }
        if focused {
            out.push_str(" focused");
        }
        if let Some(live) = n.live() {
            out.push_str(&format!(" live={live:?}"));
        }
        out.push('\n');
    }
    fn walk(
        index: &Index<'_>,
        id: NodeId,
        depth: usize,
        focus: NodeId,
        page: Option<(&Index<'_>, NodeId, NodeId)>,
        in_page: bool,
        out: &mut String,
    ) {
        let Some(n) = index.get(&id) else { return };
        // Layout boxes of a page (generic containers) are not read: only their children.
        let shown = !in_page || n.role() != Role::GenericContainer || n.label().is_some();
        let depth = if shown {
            out.push_str(&"  ".repeat(depth));
            line(n, id == focus, out);
            depth + 1
        } else {
            depth
        };
        if n.tree_id().is_some()
            && let Some((page_index, root, page_focus)) = page
        {
            walk(page_index, root, depth, page_focus, None, true, out);
            return;
        }
        if n.role() == Role::TextRun {
            return;
        }
        for &child in n.children() {
            walk(index, child, depth, focus, page, in_page, out);
        }
    }
    let index: Index<'_> = tree.nodes.iter().map(|(id, n)| (*id, n)).collect();
    let page_index: Option<Index<'_>> = page.map(|p| p.nodes.iter().map(|(id, n)| (*id, n)).collect());
    let page_ref = match (page, &page_index) {
        (Some(p), Some(index)) => p.tree.as_ref().map(|t| (index, t.root, p.focus)),
        _ => None,
    };
    let mut out = String::new();
    if let Some(info) = &tree.tree {
        walk(&index, info.root, 0, tree.focus, page_ref, false, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_means_no_adapter() {
        let mut config = Config::default();
        assert!(wanted(&config), "auto by default");
        config.preferences.accessibility.enabled = AssistiveTech::Off;
        assert!(!wanted(&config));
        config.preferences.accessibility.enabled = AssistiveTech::Auto;
        assert!(wanted(&config));
    }

    #[test]
    fn an_adapter_window_starts_hidden_and_not_maximized() {
        // The crash of Windows starts with a maximized saved state: winit shows a window it
        // maximizes at creation, before the adapter exists.
        for first in [true, false] {
            let plan = show_plan(true, true, first);
            assert!(!plan.visible_at_creation && !plan.maximized_at_creation);
            assert!(plan.maximize_on_reveal);
            assert_eq!(plan.maximize_first, first);
            let attrs = attributes(Window::default_attributes(), plan);
            assert!(!attrs.visible && !attrs.maximized);
        }
        let plan = show_plan(true, false, true);
        assert!(!plan.visible_at_creation && !plan.maximize_on_reveal);
    }

    #[test]
    fn without_an_adapter_the_window_is_made_as_asked() {
        let plan = show_plan(false, true, true);
        assert!(plan.visible_at_creation && plan.maximized_at_creation && !plan.maximize_on_reveal);
        let attrs = attributes(Window::default_attributes(), plan);
        assert!(attrs.visible && attrs.maximized);
        assert!(!attributes(Window::default_attributes(), show_plan(false, false, true)).maximized);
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
        let text = dump(&tree, None);
        assert!(text.starts_with("Window \"Axion\" focused\n"), "{text}");
        assert!(text.contains("  Button \"Reload\"\n"), "{text}");
        assert!(text.contains("  Switch \"Block trackers\" toggled=True\n"), "{text}");
        assert!(text.contains("  Status \"Done\" live=Polite\n"), "{text}");
    }
}

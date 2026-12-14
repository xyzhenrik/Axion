//! Web pages for screen readers (roadmap WP5): Chromium's accessibility tree of the window's
//! visible tab, grafted as an AccessKit subtree under the page area of the window's tree
//! (`crate::a11y`).
//!
//! # Source
//!
//! Off-screen pages have no platform accessibility objects. With the page's accessibility on
//! (`Engine::set_page_accessibility`, only for the visible tab and only while a screen reader
//! listens or `AXION_A11Y_DUMP` is set), Chromium reports every change of its tree
//! (`EngineEvent::PageAccessibility`, `AXTreeUpdate`s as JSON). [`PageAccess`] keeps a mirror
//! of those trees (the page and its frames, one tree each) and turns it into one AccessKit
//! subtree: node ids are `tree index << 32 | Chromium id`, a frame's tree hangs under its
//! `<iframe>` node. Each sync converts what is reachable from the page's root (at most
//! `preferences.accessibility.page_max_nodes`) and hands the adapter only the nodes that
//! changed.
//!
//! # Coordinates
//!
//! Chromium places a node relative to its offset container, in document coordinates. Every
//! node here is in its frame's document coordinates; the page root's transform scrolls and
//! scales them into the page area (the graft node puts the page area into the window), a
//! frame root's moves its frame under its `<iframe>`. CEF does not pass scrolling on, so the
//! scroll position is read with the DevTools protocol while the page changes
//! (`preferences.accessibility.page_scroll_poll_ms`).
//!
//! # Actions
//!
//! A screen reader's click, focus, scroll-into-view or new text goes back through the
//! DevTools protocol: Chromium's accessibility ids are the protocol's `AXNodeId`s, so the
//! node's DOM node is found among its parent's children (`Accessibility.getChildAXNodes`) and
//! clicked (`element.click()` with a user gesture), focused (`DOM.focus`), scrolled
//! (`DOM.scrollIntoViewIfNeeded`) or edited (`execCommand("insertText")`, which fires the
//! page's input events). Nodes in frames are clicked with the mouse at their position.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use accesskit::{
    Action, ActionData, ActionRequest, Affine, Live, Node, NodeId, Rect, Role, TextPosition, TextSelection,
    Toggled, TreeId, TreeInfo, TreeUpdate, Uuid,
};
use axion_engine::{PageAccessibilityKind, ViewId};
use serde_json::{Map, Value};

/// The attributes kept of Chromium's nodes (the rest are fonts, colours, character offsets).
const KEPT: &[&str] = &[
    "name",
    "value",
    "description",
    "placeholder",
    "url",
    "checkedState",
    "hierarchicalLevel",
    "liveStatus",
    "restriction",
    "childTreeId",
    "scrollX",
    "scrollY",
    "textSelStart",
    "textSelEnd",
    "inputType",
    "defaultActionVerb",
    "role",
    "roleDescription",
    "selected",
    "modal",
    "valueForRange",
    "minValueForRange",
    "maxValueForRange",
    "stepValueForRange",
    "keyShortcuts",
];

mod state {
    pub const FOCUSABLE: u32 = 1;
    pub const EDITABLE: u32 = 1 << 1;
    pub const EXPANDED: u32 = 1 << 2;
    pub const COLLAPSED: u32 = 1 << 3;
    pub const INVISIBLE: u32 = 1 << 4;
    pub const IGNORED: u32 = 1 << 5;
    pub const MULTILINE: u32 = 1 << 6;
    pub const PROTECTED: u32 = 1 << 7;
    pub const REQUIRED: u32 = 1 << 8;
    pub const VISITED: u32 = 1 << 9;
    pub const MULTISELECTABLE: u32 = 1 << 10;

    pub fn bit(name: &str) -> u32 {
        match name {
            "focusable" => FOCUSABLE,
            "editable" => EDITABLE,
            "expanded" => EXPANDED,
            "collapsed" => COLLAPSED,
            "invisible" => INVISIBLE,
            "ignored" => IGNORED,
            "multiline" => MULTILINE,
            "protected" => PROTECTED,
            "required" => REQUIRED,
            "visited" => VISITED,
            "multiselectable" => MULTISELECTABLE,
            _ => 0,
        }
    }
}

/// One of Chromium's nodes, as much as the tree needs.
#[derive(Clone, Debug, Default)]
struct AxNode {
    role: Box<str>,
    states: u32,
    /// x, y, width, height relative to the offset container.
    rect: [f64; 4],
    container: i32,
    children: Vec<i32>,
    attrs: Map<String, Value>,
}

impl AxNode {
    fn parse(v: &Value) -> Option<(i32, AxNode)> {
        let id = i32::try_from(v.get("id")?.as_i64()?).ok()?;
        let role: Box<str> = v.get("role").and_then(Value::as_str).unwrap_or("unknown").into();
        let states = v
            .get("state")
            .and_then(Value::as_array)
            .map_or(0, |list| list.iter().filter_map(Value::as_str).fold(0, |s, n| s | state::bit(n)));
        let loc = v.get("location");
        let num = |key: &str| loc.and_then(|l| l.get(key)).and_then(Value::as_f64).unwrap_or(0.0);
        let rect = [num("x"), num("y"), num("width"), num("height")];
        let container = v.get("offset_container_id").and_then(Value::as_i64).unwrap_or(-1) as i32;
        let children = v
            .get("child_ids")
            .and_then(Value::as_array)
            .map(|c| c.iter().filter_map(|i| i.as_i64().and_then(|i| i32::try_from(i).ok())).collect())
            .unwrap_or_default();
        let mut attrs = Map::new();
        if let Some(all) = v.get("attributes").and_then(Value::as_object) {
            for key in KEPT {
                if let Some(value) = all.get(*key) {
                    attrs.insert((*key).to_owned(), value.clone());
                }
            }
        }
        Some((id, AxNode { role, states, rect, container, children, attrs }))
    }

    fn has(&self, bit: u32) -> bool {
        self.states & bit != 0
    }

    fn str(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
    }

    fn num(&self, key: &str) -> Option<f64> {
        self.attrs.get(key).and_then(Value::as_f64)
    }

    fn scroll(&self) -> (f64, f64) {
        (self.num("scrollX").unwrap_or(0.0), self.num("scrollY").unwrap_or(0.0))
    }

    fn is_text_field(&self) -> bool {
        matches!(&*self.role, "textField" | "searchBox" | "textFieldWithComboBox")
    }
}

/// One Chromium tree: the page or one of its frames.
#[derive(Debug, Default)]
struct AxTree {
    /// Its number in node ids.
    index: u32,
    root: Option<i32>,
    /// The tree it is a frame of.
    parent: Option<String>,
    focus: Option<i32>,
    nodes: HashMap<i32, AxNode>,
    /// The root's scroll position read with the DevTools protocol, newer than its attributes.
    scroll: Option<(f64, f64)>,
}

impl AxTree {
    /// The node's origin in its frame's document coordinates.
    fn origin(&self, node: &AxNode) -> (f64, f64) {
        let (mut x, mut y) = (node.rect[0], node.rect[1]);
        let mut container = node.container;
        // Offset containers nest a few levels; the guard only stops a malformed cycle.
        for _ in 0..64 {
            if Some(container) == self.root {
                break;
            }
            let Some(c) = self.nodes.get(&container) else { break };
            let (sx, sy) = c.scroll();
            x += c.rect[0] - sx;
            y += c.rect[1] - sy;
            container = c.container;
        }
        (x, y)
    }

    fn root_scroll(&self) -> (f64, f64) {
        self.scroll
            .or_else(|| self.root.and_then(|r| self.nodes.get(&r)).map(AxNode::scroll))
            .unwrap_or((0.0, 0.0))
    }
}

/// Where a converted node came from.
#[derive(Clone, Copy, Debug)]
struct Source {
    tree: u32,
    id: i32,
    /// Its parent in the same tree (`None`: a tree's root).
    parent: Option<i32>,
}

/// What a screen reader asked of a page node.
#[derive(Clone, Debug, PartialEq)]
enum PageAction {
    Click,
    Focus,
    ScrollIntoView,
    SetValue(String),
    Insert(String),
}

/// A DevTools command whose answer moves an action on.
#[derive(Debug)]
enum Step {
    /// `Accessibility.getChildAXNodes` of the target's parent: finds its DOM node.
    Lookup { action: PageAction, target: i32, at: Option<(f64, f64)> },
    /// `DOM.resolveNode`: the DOM node as a script object.
    Resolve { action: PageAction },
    /// `Runtime.evaluate` of the scroll position.
    Scroll,
    /// Nothing to do with the answer.
    Done,
}

/// The function run on the DOM node for an action (`Runtime.callFunctionOn`).
const CLICK_FN: &str = "function(){const e=this.nodeType===1?this:this.parentElement;if(e)e.click();}";
const SET_VALUE_FN: &str = "function(v){const e=this.nodeType===1?this:this.parentElement;if(!e)return;e.focus();\
if(e.select){e.select();}else{const r=document.createRange();r.selectNodeContents(e);const s=getSelection();\
s.removeAllRanges();s.addRange(r);}\
if(!document.execCommand('insertText',false,v)&&'value' in e){e.value=v;\
e.dispatchEvent(new Event('input',{bubbles:true}));e.dispatchEvent(new Event('change',{bubbles:true}));}}";
const INSERT_FN: &str = "function(v){const e=this.nodeType===1?this:this.parentElement;if(!e)return;\
if(document.activeElement!==e)e.focus();document.execCommand('insertText',false,v);}";
/// The object group of the actions' script objects (released after each action).
const GROUP: &str = "axion-a11y";

/// Sends a DevTools command to the page (`Engine::devtools_call`): returns its id, 0 if not sent.
pub type Send<'a> = &'a mut dyn FnMut(&str, &str) -> u32;

/// The id of a synthesized text run (a text field's text) of node `id`.
fn run_id(id: NodeId) -> NodeId {
    NodeId(id.0 | 1 << 63)
}

/// The page accessibility of one window: its visible tab's trees (see the module docs).
pub struct PageAccess {
    pub view: ViewId,
    tree_id: TreeId,
    /// Chromium computes the page's tree (the page existed when it was turned on).
    pub enabled: bool,
    trees: HashMap<String, AxTree>,
    next_index: u32,
    /// The page's own tree (the others are its frames).
    main: Option<String>,
    focused_tree: Option<String>,
    max_nodes: usize,
    /// The nodes the adapter (or the dump) has, by id.
    sent: HashMap<NodeId, Node>,
    /// Where each of them came from (actions).
    sources: HashMap<NodeId, Source>,
    /// The focused one of them.
    focus: NodeId,
    /// Their root.
    sent_root: Option<NodeId>,
    /// The trees' names by index.
    names: HashMap<u32, String>,
    /// The mirror changed since the last build.
    changed: bool,
    /// The page area's width in pt: Chromium's units are scaled to it.
    width: f64,
    calls: HashMap<u32, Step>,
    /// `Accessibility.enable` was sent (the protocol's node ids are known after it).
    protocol: bool,
    /// The scroll position read last, when, and whether a read is out.
    polled: Option<Instant>,
    poll_out: bool,
    /// The last read moved: read again after the interval even without a frame.
    poll_again: bool,
    /// The page's frame count at the last read.
    serial: Option<u64>,
    /// When the last build ran, and the least time between two.
    built: Option<Instant>,
    update_interval: Duration,
}

impl PageAccess {
    pub fn new(view: ViewId, max_nodes: u32, update_interval: Duration) -> Self {
        // One subtree per view; the id only has to differ from the window's tree.
        let tree_id = TreeId(Uuid::from_u64_pair(0x4158_494f_4e2d_5047, u64::from(view.0)));
        Self {
            view,
            tree_id,
            enabled: false,
            trees: HashMap::new(),
            next_index: 0,
            main: None,
            focused_tree: None,
            max_nodes: max_nodes.max(1) as usize,
            sent: HashMap::new(),
            sources: HashMap::new(),
            focus: NodeId(0),
            sent_root: None,
            names: HashMap::new(),
            changed: false,
            width: 0.0,
            calls: HashMap::new(),
            protocol: false,
            polled: None,
            poll_out: false,
            poll_again: false,
            serial: None,
            built: None,
            update_interval,
        }
    }

    pub fn tree_id(&self) -> TreeId {
        self.tree_id
    }

    /// The page's tree has arrived (a subtree can be grafted).
    pub fn has_tree(&self) -> bool {
        self.main_tree().is_some_and(|t| t.root.is_some_and(|r| t.nodes.contains_key(&r)))
    }

    /// Something changed since the last [`PageAccess::build`] and a build is due (they are at
    /// least `preferences.accessibility.page_update_ms` apart: a page that changes all the
    /// time is converted that often, not every frame).
    pub fn changed(&self) -> bool {
        self.changed && self.built.is_none_or(|at| at.elapsed() >= self.update_interval)
    }

    fn main_tree(&self) -> Option<&AxTree> {
        self.main.as_ref().and_then(|m| self.trees.get(m))
    }

    fn tree_mut(&mut self, name: &str) -> &mut AxTree {
        if !self.trees.contains_key(name) {
            let index = self.next_index;
            self.next_index += 1;
            self.names.insert(index, name.to_owned());
            self.trees.insert(name.to_owned(), AxTree { index, ..AxTree::default() });
        }
        self.trees.get_mut(name).expect("inserted above")
    }

    /// Takes a change Chromium reported.
    pub fn apply(&mut self, kind: PageAccessibilityKind, data: &Value) {
        match kind {
            PageAccessibilityKind::Tree => self.apply_tree(data),
            PageAccessibilityKind::Locations => self.apply_locations(data),
        }
    }

    fn apply_tree(&mut self, data: &Value) {
        let Some(name) = data.get("ax_tree_id").and_then(Value::as_str) else { return };
        let name = name.to_owned();
        for update in data.get("updates").and_then(Value::as_array).into_iter().flatten() {
            self.changed = true;
            let mut main = None;
            let mut focused_tree = None;
            let tree = self.tree_mut(&name);
            if let Some(td) =
                update.get("tree_data").filter(|_| update.get("has_tree_data") != Some(&Value::Bool(false)))
            {
                tree.parent = td
                    .get("parent_tree_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                tree.focus = td.get("focus_id").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok());
                if tree.parent.is_none() {
                    main = Some(name.clone());
                    focused_tree = Some(
                        td.get("focused_tree_id")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned),
                    );
                }
            }
            if let Some(root) =
                update.get("root_id").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok())
                && root != 0
                && tree.root != Some(root)
            {
                tree.root = Some(root);
                tree.nodes.clear();
                tree.scroll = None;
            }
            if let Some(clear) =
                update.get("node_id_to_clear").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok())
                && clear != 0
                && let Some(node) = tree.nodes.get_mut(&clear)
            {
                // Its descendants are sent again; the old ones become unreachable.
                node.children.clear();
            }
            for raw in update.get("nodes").and_then(Value::as_array).into_iter().flatten() {
                let Some((id, node)) = AxNode::parse(raw) else { continue };
                // Inline text boxes repeat their text's characters: not needed.
                if &*node.role == "inlineTextBox" {
                    tree.nodes.remove(&id);
                    continue;
                }
                if Some(id) == tree.root {
                    // Fresh attributes carry the scroll position at that time.
                    tree.scroll = None;
                }
                tree.nodes.insert(id, node);
            }
            if let Some(main) = main {
                if self.main.as_ref() != Some(&main) {
                    tracing::debug!("page accessibility: a new page tree");
                }
                self.main = Some(main);
            }
            if let Some(focused) = focused_tree {
                self.focused_tree = focused;
            }
        }
    }

    fn apply_locations(&mut self, data: &Value) {
        for change in data.as_array().into_iter().flatten() {
            let Some(name) = change.get("ax_tree_id").and_then(Value::as_str) else { continue };
            let Some(id) = change.get("id").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok())
            else {
                continue;
            };
            let Some(tree) = self.trees.get_mut(name) else { continue };
            let Some(node) = tree.nodes.get_mut(&id) else { continue };
            let Some(loc) = change.get("new_location") else { continue };
            let bounds = loc.get("bounds").or_else(|| loc.get("location")).unwrap_or(loc);
            let num = |key: &str| bounds.get(key).and_then(Value::as_f64);
            if let (Some(x), Some(y), Some(w), Some(h)) = (num("x"), num("y"), num("width"), num("height")) {
                node.rect = [x, y, w, h];
                self.changed = true;
            }
            if let Some(c) = loc.get("offset_container_id").and_then(Value::as_i64) {
                node.container = c as i32;
            }
        }
    }

    /// The node id of Chromium's node `id` in tree `tree`.
    fn node_id(tree: u32, id: i32) -> NodeId {
        NodeId(u64::from(tree) << 32 | u64::from(id as u32))
    }

    /// The subtree for the adapter: everything when `full` (and the tree's data), else only the
    /// nodes that changed since the last build; `None` when nothing did. `width` is the page
    /// area's width in pt.
    pub fn build(&mut self, full: bool, width: f32) -> Option<TreeUpdate> {
        if !self.has_tree() {
            return None;
        }
        if !full && !self.changed() && f64::from(width) == self.width {
            return None;
        }
        self.changed = false;
        self.built = Some(Instant::now());
        self.width = f64::from(width);
        let started = Instant::now();
        let (nodes, sources, focus) = self.convert();
        let root = self.main_tree().and_then(|t| t.root.map(|r| Self::node_id(t.index, r)))?;
        // A new page (a new root) goes out whole, with the tree's data naming its root.
        let full = full || self.sent_root != Some(root);
        self.sent_root = Some(root);
        let mut update = Vec::new();
        if full {
            update.extend(nodes.iter().map(|(id, n)| (*id, n.clone())));
        } else {
            for (id, node) in &nodes {
                if self.sent.get(id) != Some(node) {
                    update.push((*id, node.clone()));
                }
            }
        }
        self.sent = nodes;
        self.sources = sources;
        self.focus = focus;
        // Drop trees nothing reaches any more (an old page, a removed frame).
        let live: HashSet<u32> = self.sources.values().map(|s| s.tree).collect();
        if live.len() < self.trees.len() {
            self.trees.retain(|_, t| live.contains(&t.index));
            self.names.retain(|i, _| live.contains(i));
        }
        tracing::debug!(
            nodes = self.sent.len(),
            sent = update.len(),
            full,
            ms = started.elapsed().as_secs_f32() * 1000.0,
            "page accessibility: built"
        );
        if !full && update.is_empty() {
            return None;
        }
        // With the root in it, the tree's data goes too: AccessKit links a subtree's root to its
        // graft node only then (an update of the root without it loses the page's place in
        // the window, and its parent).
        let tree = (full || update.iter().any(|(id, _)| *id == root)).then(|| {
            let mut info = TreeInfo::new(root);
            info.toolkit_name = Some("Chromium".to_owned());
            info
        });
        Some(TreeUpdate { nodes: update, tree, tree_id: self.tree_id, focus })
    }

    /// The whole subtree as the adapter has it (the dump).
    pub fn snapshot(&self) -> Option<TreeUpdate> {
        let root = self.main_tree().and_then(|t| t.root.map(|r| Self::node_id(t.index, r)))?;
        self.sent.contains_key(&root).then(|| TreeUpdate {
            nodes: self.sent.iter().map(|(id, n)| (*id, n.clone())).collect(),
            tree: Some(TreeInfo::new(root)),
            tree_id: self.tree_id,
            focus: if self.sent.contains_key(&self.focus) { self.focus } else { root },
        })
    }

    /// Converts what is reachable from the page's root (within the cap).
    #[allow(clippy::type_complexity)]
    fn convert(&self) -> (HashMap<NodeId, Node>, HashMap<NodeId, Source>, NodeId) {
        let mut nodes = HashMap::new();
        let mut sources = HashMap::new();
        let Some(main) = self.main.as_deref() else { return (nodes, sources, NodeId(0)) };
        let Some(main_tree) = self.trees.get(main) else { return (nodes, sources, NodeId(0)) };
        let Some(root) = main_tree.root else { return (nodes, sources, NodeId(0)) };
        let root_id = Self::node_id(main_tree.index, root);
        let mut seen: HashSet<NodeId> = HashSet::new();
        seen.insert(root_id);
        // (tree name, Chromium id, parent in the same tree, transform of a tree's root)
        let mut stack: Vec<(&str, i32, Option<i32>, Option<Affine>)> = vec![(main, root, None, None)];
        let mut count = 1usize;
        while let Some((name, id, parent, frame)) = stack.pop() {
            let Some(tree) = self.trees.get(name) else { continue };
            let Some(n) = tree.nodes.get(&id) else { continue };
            let ak = Self::node_id(tree.index, id);
            let mut children = Vec::new();
            let is_root = Some(id) == tree.root;
            let child_tree = n
                .str("childTreeId")
                .and_then(|c| self.trees.get_key_value(c))
                .filter(|(_, t)| t.root.is_some_and(|r| t.nodes.contains_key(&r)));
            let hidden = n.has(state::INVISIBLE);
            let origin = tree.origin(n);
            if hidden || n.is_text_field() {
                // Nothing of a hidden node is read; a text field's text is its value.
            } else if let Some((child_name, child)) = child_tree {
                // A frame: its tree's root, moved under the <iframe>.
                let child_root = child.root.unwrap_or_default();
                let child_ak = Self::node_id(child.index, child_root);
                if count < self.max_nodes && seen.insert(child_ak) {
                    count += 1;
                    let (sx, sy) = child.root_scroll();
                    let transform = Affine::translate((origin.0 - sx, origin.1 - sy));
                    children.push(child_ak);
                    stack.push((child_name.as_str(), child_root, None, Some(transform)));
                }
            } else {
                for &c in &n.children {
                    let cid = Self::node_id(tree.index, c);
                    if count >= self.max_nodes {
                        break;
                    }
                    if tree.nodes.contains_key(&c) && seen.insert(cid) {
                        count += 1;
                        children.push(cid);
                    }
                }
                // Pushed in reverse: the stack pops them in order (only the cap cares).
                for &c in n.children.iter().rev() {
                    let cid = Self::node_id(tree.index, c);
                    if children.contains(&cid) {
                        stack.push((name, c, Some(id), None));
                    }
                }
            }
            let mut node = convert_node(n);
            // Bounds in the frame's document coordinates; a root's transform scrolls them.
            let (x, y) = if is_root { tree.root_scroll() } else { origin };
            node.set_bounds(Rect::new(x, y, x + n.rect[2], y + n.rect[3]));
            if is_root {
                let (sx, sy) = tree.root_scroll();
                let transform = match frame {
                    Some(frame) => frame,
                    None => {
                        // Chromium's units to pt (they are CSS pixels at 100 % zoom).
                        let scale =
                            if n.rect[2] > 0.0 && self.width > 0.0 { self.width / n.rect[2] } else { 1.0 };
                        Affine::scale(scale) * Affine::translate((-sx, -sy))
                    }
                };
                if transform != Affine::IDENTITY {
                    node.set_transform(transform);
                }
            }
            if n.is_text_field() && !n.has(state::PROTECTED) {
                let run = text_run(n, &mut node, ak, [x, y, n.rect[2], n.rect[3]]);
                children.push(run.0);
                nodes.insert(run.0, run.1);
            }
            node.set_children(children);
            nodes.insert(ak, node);
            sources.insert(ak, Source { tree: tree.index, id, parent });
        }
        // The focused node, if it is in the subtree (else its root).
        let focus = self
            .focused_tree
            .as_deref()
            .or(Some(main))
            .and_then(|f| self.trees.get(f))
            .and_then(|t| t.focus.map(|id| Self::node_id(t.index, id)))
            .filter(|id| nodes.contains_key(id))
            .unwrap_or(root_id);
        (nodes, sources, focus)
    }

    // ---- Actions ----

    /// Carries out a screen reader's request on a page node; returns whether it was one of
    /// this page's. Focus requests also need the window's keyboard focus moved to the page
    /// (the caller does that).
    pub fn action(&mut self, send: Send<'_>, request: &ActionRequest) -> bool {
        if request.target_tree != self.tree_id {
            return false;
        }
        let action = match (&request.action, &request.data) {
            (Action::Click, _) => PageAction::Click,
            (Action::Focus, _) => PageAction::Focus,
            (Action::ScrollIntoView, _) => PageAction::ScrollIntoView,
            (Action::SetValue, Some(ActionData::Value(v))) => PageAction::SetValue(v.to_string()),
            (Action::ReplaceSelectedText, Some(ActionData::Value(v))) => PageAction::Insert(v.to_string()),
            _ => {
                tracing::debug!(action = ?request.action, "page accessibility: action not supported");
                return true;
            }
        };
        let target = NodeId(request.target_node.0 & !(1 << 63));
        let Some(source) = self.sources.get(&target).copied() else { return true };
        let at = self.view_point(target);
        let main = self.main_tree().map(|t| t.index);
        match source.parent {
            Some(parent) if Some(source.tree) == main => {
                if !self.protocol {
                    self.protocol = true;
                    self.call(send, "Accessibility.enable", "{}", Step::Done);
                }
                let params = serde_json::json!({ "id": parent.to_string() }).to_string();
                self.call(
                    send,
                    "Accessibility.getChildAXNodes",
                    &params,
                    Step::Lookup { action, target: source.id, at },
                );
            }
            // A frame's node (the protocol needs the frame's id, which the tree does not have):
            // the mouse at its position.
            _ => self.by_pointer(send, &action, at),
        }
        true
    }

    fn call(&mut self, send: Send<'_>, method: &str, params: &str, step: Step) {
        let id = send(method, params);
        if id != 0 {
            self.calls.insert(id, step);
        }
    }

    /// A DevTools answer: returns whether it was for one of this page's commands.
    pub fn devtools_result(&mut self, send: Send<'_>, id: u32, ok: bool, result: &str) -> bool {
        let Some(step) = self.calls.remove(&id) else { return false };
        let value: Value = if ok { serde_json::from_str(result).unwrap_or(Value::Null) } else { Value::Null };
        if !ok {
            tracing::debug!(?step, "page accessibility: DevTools command failed");
        }
        match step {
            Step::Done => {}
            Step::Scroll => {
                self.poll_out = false;
                let read = value.pointer("/result/value").and_then(Value::as_array);
                let pair = read.and_then(|v| Some((v.first()?.as_f64()?, v.get(1)?.as_f64()?)));
                if let Some(pos) = pair
                    && let Some(main) = self.main.clone()
                    && let Some(tree) = self.trees.get_mut(&main)
                {
                    let moved = tree.root_scroll() != pos;
                    tree.scroll = Some(pos);
                    self.changed |= moved;
                    self.poll_again = moved;
                }
            }
            Step::Lookup { action, target, at } => {
                let backend = value.get("nodes").and_then(Value::as_array).and_then(|nodes| {
                    nodes
                        .iter()
                        .find(|n| {
                            n.get("nodeId").and_then(Value::as_str) == Some(target.to_string().as_str())
                        })
                        .and_then(|n| n.get("backendDOMNodeId"))
                        .and_then(Value::as_i64)
                });
                match backend {
                    Some(backend) => self.on_dom_node(send, action, backend),
                    None => self.by_pointer(send, &action, at),
                }
            }
            Step::Resolve { action } => {
                let Some(object) = value.pointer("/object/objectId").and_then(Value::as_str) else {
                    return true;
                };
                let (function, args) = match &action {
                    PageAction::Click => (CLICK_FN, Vec::new()),
                    PageAction::SetValue(text) => (SET_VALUE_FN, vec![serde_json::json!({ "value": text })]),
                    PageAction::Insert(text) => (INSERT_FN, vec![serde_json::json!({ "value": text })]),
                    PageAction::Focus | PageAction::ScrollIntoView => return true,
                };
                let params = serde_json::json!({
                    "objectId": object,
                    "functionDeclaration": function,
                    "arguments": args,
                    "userGesture": true,
                    "silent": true,
                })
                .to_string();
                self.call(send, "Runtime.callFunctionOn", &params, Step::Done);
                let release = serde_json::json!({ "objectGroup": GROUP }).to_string();
                self.call(send, "Runtime.releaseObjectGroup", &release, Step::Done);
            }
        }
        true
    }

    fn on_dom_node(&mut self, send: Send<'_>, action: PageAction, backend: i64) {
        let node = serde_json::json!({ "backendNodeId": backend }).to_string();
        match action {
            PageAction::Focus => self.call(send, "DOM.focus", &node, Step::Done),
            PageAction::ScrollIntoView => self.call(send, "DOM.scrollIntoViewIfNeeded", &node, Step::Done),
            PageAction::Click | PageAction::SetValue(_) | PageAction::Insert(_) => {
                let params =
                    serde_json::json!({ "backendNodeId": backend, "objectGroup": GROUP }).to_string();
                self.call(send, "DOM.resolveNode", &params, Step::Resolve { action });
            }
        }
    }

    /// Clicks at a node's position (frames, and nodes without a DOM node of their own); text
    /// goes to what has the focus then.
    fn by_pointer(&mut self, send: Send<'_>, action: &PageAction, at: Option<(f64, f64)>) {
        if let Some((x, y)) = at
            && matches!(
                action,
                PageAction::Click | PageAction::Focus | PageAction::SetValue(_) | PageAction::Insert(_)
            )
        {
            for kind in ["mousePressed", "mouseReleased"] {
                let params = serde_json::json!({
                    "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1,
                })
                .to_string();
                self.call(send, "Input.dispatchMouseEvent", &params, Step::Done);
            }
        }
        if let PageAction::SetValue(text) | PageAction::Insert(text) = action {
            let params = serde_json::json!({ "text": text }).to_string();
            self.call(send, "Input.insertText", &params, Step::Done);
        }
    }

    /// The centre of a node in the page's coordinates (pt from the page area's corner).
    fn view_point(&self, id: NodeId) -> Option<(f64, f64)> {
        let mut transform = Affine::IDENTITY;
        let node = self.sent.get(&id)?;
        let bounds = node.bounds()?;
        // Walk up through the roots' transforms (a node's own transform applies to its
        // bounds; only roots have one).
        let mut current = *self.sources.get(&id)?;
        loop {
            let tree = self.names.get(&current.tree).and_then(|n| self.trees.get(n))?;
            let root = Self::node_id(tree.index, tree.root?);
            if let Some(t) = self.sent.get(&root).and_then(Node::transform) {
                transform = *t * transform;
            }
            if tree.parent.is_none() {
                break;
            }
            // The frame's <iframe> node: its parent tree's node that holds it.
            let name = self.names.get(&current.tree)?;
            let host = self
                .sources
                .iter()
                .find(|(nid, s)| {
                    self.names
                        .get(&s.tree)
                        .and_then(|n| self.trees.get(n))
                        .and_then(|t| t.nodes.get(&s.id))
                        .and_then(|n| n.str("childTreeId"))
                        == Some(name.as_str())
                        && self.sent.contains_key(nid)
                })
                .map(|(_, s)| *s)?;
            current = host;
        }
        let r = transform.transform_rect_bbox(bounds);
        Some(((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0))
    }

    // ---- Scroll position ----

    /// Reads the page's scroll position when it is due (`interval`) and the page drew a new
    /// frame (`serial`: its frame count) since the last read.
    pub fn poll(&mut self, send: Send<'_>, now: Instant, interval: Duration, serial: Option<u64>) {
        let painted = serial.is_some() && serial != self.serial;
        if !self.enabled || self.poll_out || !self.has_tree() || !(painted || self.poll_again) {
            return;
        }
        if self.polled.is_some_and(|at| now.duration_since(at) < interval) {
            return;
        }
        self.polled = Some(now);
        self.serial = serial;
        self.poll_out = true;
        self.poll_again = false;
        let params = r#"{"expression":"[scrollX,scrollY]","returnByValue":true,"silent":true}"#;
        self.call(send, "Runtime.evaluate", params, Step::Scroll);
        if !self.calls.values().any(|s| matches!(s, Step::Scroll)) {
            self.poll_out = false;
        }
    }

    /// When the next scroll read (the last one moved) or the next build (a change waits) is
    /// due without a frame.
    pub fn wake_at(&self, interval: Duration) -> Option<Instant> {
        let poll = (self.poll_again && !self.poll_out)
            .then(|| self.polled.map_or_else(Instant::now, |at| at + interval));
        let build =
            self.changed.then(|| self.built.map_or_else(Instant::now, |at| at + self.update_interval));
        poll.into_iter().chain(build).min()
    }
}

/// Chromium's role names (`ax::mojom::Role`) as AccessKit roles.
fn role(n: &AxNode) -> Role {
    use Role as R;
    let xml = n.str("role");
    match &*n.role {
        "staticText" => R::Label,
        "textField" | "searchBox" => {
            if n.has(state::PROTECTED) || n.str("inputType") == Some("password") {
                R::PasswordInput
            } else if n.has(state::MULTILINE) {
                R::MultilineTextInput
            } else {
                match n.str("inputType") {
                    Some("email") => R::EmailInput,
                    Some("search") => R::SearchInput,
                    Some("tel") => R::PhoneNumberInput,
                    Some("url") => R::UrlInput,
                    Some("number") => R::NumberInput,
                    _ if &*n.role == "searchBox" => R::SearchInput,
                    _ => R::TextInput,
                }
            }
        }
        "textFieldWithComboBox" => R::EditableComboBox,
        "comboBoxSelect" | "comboBoxMenuButton" | "comboBoxGrouping" | "popUpButton" => R::ComboBox,
        "header" if xml == Some("banner") => R::Banner,
        "footer" if xml == Some("contentinfo") => R::ContentInfo,
        "rootWebArea" => R::RootWebArea,
        "webArea" | "document" => R::Document,
        "iframe" => R::Iframe,
        "iframePresentational" => R::IframePresentational,
        "button" | "toggleButton" => R::Button,
        "link" => R::Link,
        "heading" => R::Heading,
        "paragraph" => R::Paragraph,
        "image" => R::Image,
        "list" => R::List,
        "listItem" => R::ListItem,
        "listMarker" => R::ListMarker,
        "listBox" => R::ListBox,
        "listBoxOption" => R::ListBoxOption,
        "menuListOption" => R::MenuListOption,
        "menuListPopup" => R::MenuListPopup,
        "checkBox" => R::CheckBox,
        "radioButton" => R::RadioButton,
        "radioGroup" => R::RadioGroup,
        "switch" => R::Switch,
        "slider" => R::Slider,
        "spinButton" => R::SpinButton,
        "progressIndicator" => R::ProgressIndicator,
        "meter" => R::Meter,
        "navigation" => R::Navigation,
        "main" => R::Main,
        "banner" => R::Banner,
        "header" => R::Header,
        "footer" => R::Footer,
        "contentInfo" => R::ContentInfo,
        "complementary" => R::Complementary,
        "region" => R::Region,
        "search" => R::Search,
        "form" => R::Form,
        "article" => R::Article,
        "section" | "sectionWithoutName" => R::Section,
        "sectionHeader" => R::SectionHeader,
        "sectionFooter" => R::SectionFooter,
        "blockquote" => R::Blockquote,
        "figure" => R::Figure,
        "figcaption" => R::FigureCaption,
        "caption" => R::Caption,
        "group" => R::Group,
        "dialog" => R::Dialog,
        "alertDialog" => R::AlertDialog,
        "alert" => R::Alert,
        "status" => R::Status,
        "log" => R::Log,
        "marquee" => R::Marquee,
        "timer" => R::Timer,
        "tooltip" => R::Tooltip,
        "menu" => R::Menu,
        "menuBar" => R::MenuBar,
        "menuItem" => R::MenuItem,
        "menuItemCheckBox" => R::MenuItemCheckBox,
        "menuItemRadio" => R::MenuItemRadio,
        "tab" => R::Tab,
        "tabList" => R::TabList,
        "tabPanel" => R::TabPanel,
        "table" => R::Table,
        "row" => R::Row,
        "cell" => R::Cell,
        "gridCell" => R::GridCell,
        "columnHeader" => R::ColumnHeader,
        "rowHeader" => R::RowHeader,
        "rowGroup" => R::RowGroup,
        "grid" => R::Grid,
        "treeGrid" => R::TreeGrid,
        "tree" => R::Tree,
        "treeItem" => R::TreeItem,
        "toolbar" => R::Toolbar,
        "details" => R::Details,
        "disclosureTriangle" => R::DisclosureTriangle,
        "descriptionList" => R::DescriptionList,
        "term" | "descriptionListTerm" => R::Term,
        "definition" | "descriptionListDetail" => R::Definition,
        "legend" => R::Legend,
        "lineBreak" => R::LineBreak,
        "code" => R::Code,
        "emphasis" => R::Emphasis,
        "strong" => R::Strong,
        "mark" => R::Mark,
        "abbr" => R::Abbr,
        "time" => R::Time,
        "contentDeletion" => R::ContentDeletion,
        "contentInsertion" => R::ContentInsertion,
        "comment" => R::Comment,
        "suggestion" => R::Suggestion,
        "note" => R::Note,
        "feed" => R::Feed,
        "application" => R::Application,
        "math" | "mathMLMath" => R::Math,
        "audio" => R::Audio,
        "video" => R::Video,
        "canvas" => R::Canvas,
        "svgRoot" => R::SvgRoot,
        "embeddedObject" => R::EmbeddedObject,
        "pluginObject" => R::PluginObject,
        "colorWell" => R::ColorWell,
        "date" => R::DateInput,
        "dateTime" => R::DateTimeInput,
        "inputTime" => R::TimeInput,
        "scrollBar" => R::ScrollBar,
        "splitter" => R::Splitter,
        "ruby" => R::Ruby,
        "rubyAnnotation" => R::RubyAnnotation,
        "graphicsDocument" => R::GraphicsDocument,
        "graphicsObject" => R::GraphicsObject,
        "graphicsSymbol" => R::GraphicsSymbol,
        // Layout boxes, label wrappers (their text is read on its own) and the like.
        _ => R::GenericContainer,
    }
}

fn convert_node(n: &AxNode) -> Node {
    let role = if n.has(state::IGNORED) { Role::GenericContainer } else { role(n) };
    let mut node = Node::new(role);
    if n.has(state::INVISIBLE) {
        node.set_hidden();
    }
    if n.has(state::IGNORED) {
        return node;
    }
    let name = n.str("name");
    match role {
        // AccessKit reads a label's text from its value.
        Role::Label => {
            if let Some(name) = name {
                node.set_value(name);
            }
        }
        _ => {
            if let Some(name) = name {
                node.set_label(name);
            }
            if let Some(value) = n.str("value")
                && role != Role::PasswordInput
            {
                node.set_value(value);
            }
        }
    }
    if let Some(text) = n.str("description") {
        node.set_description(text);
    }
    if let Some(text) = n.str("placeholder") {
        node.set_placeholder(text);
    }
    if let Some(text) = n.str("roleDescription") {
        node.set_role_description(text);
    }
    if let Some(text) = n.str("keyShortcuts") {
        node.set_keyboard_shortcut(text);
    }
    if role == Role::Link
        && let Some(url) = n.str("url")
    {
        node.set_url(url);
    }
    if let Some(level) = n.num("hierarchicalLevel").filter(|l| *l > 0.0) {
        node.set_level(level as usize);
    }
    match n.str("checkedState") {
        Some("true") => node.set_toggled(Toggled::True),
        Some("false") => node.set_toggled(Toggled::False),
        Some("mixed") => node.set_toggled(Toggled::Mixed),
        _ => {}
    }
    if n.has(state::EXPANDED) {
        node.set_expanded(true);
    } else if n.has(state::COLLAPSED) {
        node.set_expanded(false);
    }
    if let Some(selected) = n.attrs.get("selected").and_then(Value::as_bool) {
        node.set_selected(selected);
    }
    if n.has(state::REQUIRED) {
        node.set_required();
    }
    if n.has(state::VISITED) {
        node.set_visited();
    }
    if n.has(state::MULTISELECTABLE) {
        node.set_multiselectable();
    }
    if n.attrs.get("modal").and_then(Value::as_bool) == Some(true) {
        node.set_modal();
    }
    match n.str("liveStatus") {
        Some("polite") => node.set_live(Live::Polite),
        Some("assertive") => node.set_live(Live::Assertive),
        _ => {}
    }
    if let Some(v) = n.num("valueForRange") {
        node.set_numeric_value(v);
        if let Some(min) = n.num("minValueForRange") {
            node.set_min_numeric_value(min);
        }
        if let Some(max) = n.num("maxValueForRange") {
            node.set_max_numeric_value(max);
        }
        if let Some(step) = n.num("stepValueForRange").filter(|s| *s > 0.0) {
            node.set_numeric_value_step(step);
        }
    }
    match n.str("restriction") {
        Some("disabled") => node.set_disabled(),
        Some("readOnly") => node.set_read_only(),
        _ => {
            if n.has(state::FOCUSABLE) {
                node.add_action(Action::Focus);
            }
            if n.str("defaultActionVerb").is_some_and(|v| v != "clickAncestor" && v != "none") {
                node.add_action(Action::Click);
            }
            if n.is_text_field() || n.has(state::EDITABLE) && n.has(state::FOCUSABLE) {
                node.add_action(Action::SetValue);
                node.add_action(Action::ReplaceSelectedText);
            }
        }
    }
    if &*n.role != "rootWebArea" {
        node.add_action(Action::ScrollIntoView);
    }
    node
}

/// A text field's text as a run with its caret: what gives it AT-SPI's Text interface.
fn text_run(n: &AxNode, field: &mut Node, field_id: NodeId, rect: [f64; 4]) -> (NodeId, Node) {
    let id = run_id(field_id);
    let text = n.str("value").unwrap_or("");
    let mut run = Node::new(Role::TextRun);
    run.set_value(text);
    // One character per Unicode scalar (lengths in bytes; each fits a u8).
    run.set_character_lengths(text.chars().map(|c| c.len_utf8() as u8).collect::<Vec<u8>>());
    let mut starts = Vec::new();
    let mut after_space = true;
    for (i, c) in text.chars().enumerate().take(usize::from(u8::MAX)) {
        if !c.is_whitespace() && after_space {
            starts.push(i as u8);
        }
        after_space = c.is_whitespace();
    }
    run.set_word_starts(starts);
    run.set_bounds(Rect::new(rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]));
    let count = text.chars().count();
    let at = |key: &str| n.num(key).map_or(count, |v| (v.max(0.0) as usize).min(count));
    field.set_text_selection(TextSelection {
        anchor: TextPosition { node: id, character_index: at("textSelStart") },
        focus: TextPosition { node: id, character_index: at("textSelEnd") },
    });
    (id, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page like Chromium reports it (trimmed): a heading, a link, a text field, a check
    /// box, an ignored wrapper, an inline text box and an <iframe> with its own tree.
    fn page() -> Value {
        serde_json::json!({
            "ax_tree_id": "MAIN",
            "updates": [{
                "has_tree_data": true,
                "root_id": 1,
                "tree_data": { "focus_id": 1, "focused_tree_id": "MAIN", "title": "Test" },
                "nodes": [
                    { "id": 1, "role": "rootWebArea", "state": ["focusable", ""], "child_ids": [2],
                      "location": { "x": 0.0, "y": 0.0, "width": 1000.0, "height": 800.0 }, "offset_container_id": 0,
                      "attributes": { "name": "Test", "scrollY": 0, "fontFamily": "Serif" } },
                    { "id": 2, "role": "genericContainer", "state": ["ignored"], "child_ids": [3, 5, 7, 8, 9],
                      "location": { "x": 0.0, "y": 0.0, "width": 1000.0, "height": 2000.0 }, "offset_container_id": 1 },
                    { "id": 3, "role": "heading", "child_ids": [4],
                      "location": { "x": 8.0, "y": 20.0, "width": 900.0, "height": 30.0 }, "offset_container_id": 1,
                      "attributes": { "name": "Main Heading", "hierarchicalLevel": 1 } },
                    { "id": 4, "role": "staticText", "child_ids": [-100],
                      "location": { "x": 8.0, "y": 20.0, "width": 200.0, "height": 30.0 }, "offset_container_id": 1,
                      "attributes": { "name": "Main Heading" } },
                    { "id": -100, "role": "inlineTextBox",
                      "location": { "x": 0.0, "y": 0.0, "width": 200.0, "height": 30.0 }, "offset_container_id": 4 },
                    { "id": 5, "role": "link", "state": ["focusable", "linked"], "child_ids": [6],
                      "location": { "x": 8.0, "y": 60.0, "width": 80.0, "height": 18.0 }, "offset_container_id": 1,
                      "attributes": { "name": "Second page", "url": "http://x/2", "defaultActionVerb": "jump" } },
                    { "id": 6, "role": "staticText",
                      "location": { "x": 8.0, "y": 60.0, "width": 80.0, "height": 18.0 }, "offset_container_id": 1,
                      "attributes": { "name": "Second page", "defaultActionVerb": "clickAncestor" } },
                    { "id": 7, "role": "textField", "state": ["editable", "focusable"], "child_ids": [70],
                      "location": { "x": 8.0, "y": 100.0, "width": 180.0, "height": 20.0 }, "offset_container_id": 1,
                      "attributes": { "name": "Your name", "placeholder": "Jane", "value": "Ann",
                                      "textSelStart": 1, "textSelEnd": 3, "defaultActionVerb": "activate" } },
                    { "id": 70, "role": "genericContainer", "state": ["editable"],
                      "location": { "x": 4.0, "y": 3.0, "width": 170.0, "height": 14.0 }, "offset_container_id": 7 },
                    { "id": 8, "role": "checkBox", "state": ["focusable"],
                      "location": { "x": 8.0, "y": 130.0, "width": 13.0, "height": 13.0 }, "offset_container_id": 1,
                      "attributes": { "name": "I agree", "checkedState": "true", "defaultActionVerb": "uncheck" } },
                    { "id": 9, "role": "iframe",
                      "location": { "x": 10.0, "y": 300.0, "width": 300.0, "height": 80.0 }, "offset_container_id": 1,
                      "attributes": { "name": "Inner", "childTreeId": "FRAME" } }
                ]
            }]
        })
    }

    fn frame() -> Value {
        serde_json::json!({
            "ax_tree_id": "FRAME",
            "updates": [{
                "has_tree_data": true,
                "root_id": 1,
                "tree_data": { "focus_id": 1, "parent_tree_id": "MAIN" },
                "nodes": [
                    { "id": 1, "role": "rootWebArea", "child_ids": [2],
                      "location": { "x": 0.0, "y": 0.0, "width": 300.0, "height": 80.0 }, "offset_container_id": 0,
                      "attributes": { "name": "Frame" } },
                    { "id": 2, "role": "button", "state": ["focusable"],
                      "location": { "x": 8.0, "y": 8.0, "width": 95.0, "height": 21.0 }, "offset_container_id": 1,
                      "attributes": { "name": "Frame button", "defaultActionVerb": "press" } }
                ]
            }]
        })
    }

    fn loaded() -> PageAccess {
        let mut p = PageAccess::new(ViewId(3), 1000, Duration::ZERO);
        p.apply(PageAccessibilityKind::Tree, &page());
        p.apply(PageAccessibilityKind::Tree, &frame());
        p
    }

    fn find<'a>(t: &'a TreeUpdate, role: Role, name: &str) -> (NodeId, &'a Node) {
        t.nodes
            .iter()
            .find(|(_, n)| n.role() == role && (n.label() == Some(name) || n.value() == Some(name)))
            .map(|(id, n)| (*id, n))
            .unwrap_or_else(|| panic!("no {role:?} {name:?} in {:#?}", t.nodes))
    }

    #[test]
    fn roles_names_and_states_of_a_page() {
        let mut p = loaded();
        assert!(p.has_tree());
        let t = p.build(true, 1000.0).expect("a full tree");
        assert!(t.tree.is_some(), "the first update names the root");
        assert_eq!(t.tree_id, p.tree_id());
        let root = t.tree.as_ref().map(|i| i.root).expect("root");
        let (_, root_node) = t.nodes.iter().find(|(id, _)| *id == root).expect("root node");
        assert_eq!(root_node.role(), Role::RootWebArea);
        assert_eq!(root_node.label(), Some("Test"));

        let (_, heading) = find(&t, Role::Heading, "Main Heading");
        assert_eq!(heading.level(), Some(1));
        let (_, text) = find(&t, Role::Label, "Main Heading");
        assert_eq!(text.value(), Some("Main Heading"), "static text is a label's value");
        let (_, link) = find(&t, Role::Link, "Second page");
        assert_eq!(link.url(), Some("http://x/2"));
        assert!(link.supports_action(Action::Click) && link.supports_action(Action::Focus));
        let (_, link_text) = find(&t, Role::Label, "Second page");
        assert!(!link_text.supports_action(Action::Click), "text inside a link is not clicked itself");

        let (field_id, field) = find(&t, Role::TextInput, "Your name");
        assert_eq!(field.value(), Some("Ann"));
        assert_eq!(field.placeholder(), Some("Jane"));
        assert!(field.supports_action(Action::SetValue));
        // The field's text is a run with the caret; Chromium's inner editor is left out.
        assert_eq!(field.children(), [run_id(field_id)]);
        let selection = field.text_selection().expect("selection");
        assert_eq!((selection.anchor.character_index, selection.focus.character_index), (1, 3));

        let (_, check) = find(&t, Role::CheckBox, "I agree");
        assert_eq!(check.toggled(), Some(Toggled::True));

        // Inline text boxes are dropped; the ignored wrapper stays as a transparent container.
        assert!(t.nodes.iter().all(|(id, _)| id.0 as u32 != (-100i32) as u32));
        assert!(t.nodes.iter().any(|(_, n)| n.role() == Role::GenericContainer));

        // The frame's tree hangs under the <iframe>, moved to its place.
        let (iframe_id, iframe) = find(&t, Role::Iframe, "Inner");
        let (frame_root, _) = find(&t, Role::RootWebArea, "Frame");
        assert_eq!(iframe.children(), [frame_root]);
        let frame_node = &t.nodes.iter().find(|(id, _)| *id == frame_root).expect("frame").1;
        assert_eq!(frame_node.transform(), Some(&Affine::translate((10.0, 300.0))));
        find(&t, Role::Button, "Frame button");
        assert_ne!(iframe_id, frame_root);
        // Every child named is in the update (AccessKit panics otherwise).
        let ids: HashSet<NodeId> = t.nodes.iter().map(|(id, _)| *id).collect();
        for (_, n) in &t.nodes {
            for c in n.children() {
                assert!(ids.contains(c), "child {c:?} missing");
            }
        }
    }

    #[test]
    fn later_builds_send_only_what_changed() {
        let mut p = loaded();
        p.build(true, 1000.0).expect("full");
        assert!(p.build(false, 1000.0).is_none(), "nothing changed");
        // The heading's text changes: only its nodes go out.
        p.apply(
            PageAccessibilityKind::Tree,
            &serde_json::json!({ "ax_tree_id": "MAIN", "updates": [{ "nodes": [
                { "id": 4, "role": "staticText", "location": { "x": 8.0, "y": 20.0, "width": 220.0, "height": 30.0 },
                  "offset_container_id": 1, "attributes": { "name": "New Heading" } }
            ]}]}),
        );
        let t = p.build(false, 1000.0).expect("a change");
        assert!(t.tree.is_none());
        assert_eq!(t.nodes.len(), 1, "{:#?}", t.nodes);
        assert_eq!(t.nodes[0].1.value(), Some("New Heading"));
        // A scroll read moves only the root (its transform).
        let id = 77;
        p.enabled = true;
        p.calls.insert(id, Step::Scroll);
        let mut send = |_: &str, _: &str| 0;
        assert!(p.devtools_result(&mut send, id, true, r#"{"result":{"type":"object","value":[0,600]}}"#));
        let t = p.build(false, 1000.0).expect("scrolled");
        assert_eq!(t.nodes.len(), 1);
        assert_eq!(t.nodes[0].1.transform(), Some(&Affine::translate((0.0, -600.0))));
        assert!(t.tree.is_some(), "an update of the root keeps it on its graft node");
    }

    #[test]
    fn the_cap_and_hidden_nodes_keep_the_tree_whole() {
        let mut p = PageAccess::new(ViewId(1), 4, Duration::ZERO);
        p.apply(PageAccessibilityKind::Tree, &page());
        let t = p.build(true, 1000.0).expect("full");
        assert_eq!(t.nodes.len(), 4);
        let ids: HashSet<NodeId> = t.nodes.iter().map(|(id, _)| *id).collect();
        for (_, n) in &t.nodes {
            assert!(n.children().iter().all(|c| ids.contains(c)));
        }
    }

    #[test]
    fn a_new_page_replaces_the_old_tree() {
        let mut p = loaded();
        p.build(true, 1000.0).expect("full");
        p.apply(
            PageAccessibilityKind::Tree,
            &serde_json::json!({ "ax_tree_id": "NEXT", "updates": [{
                "has_tree_data": true, "root_id": 5, "tree_data": { "focus_id": 6, "focused_tree_id": "NEXT" },
                "nodes": [
                    { "id": 5, "role": "rootWebArea", "child_ids": [6], "location": { "x": 0.0, "y": 0.0, "width": 1000.0, "height": 800.0 },
                      "attributes": { "name": "Second" } },
                    { "id": 6, "role": "button", "state": ["focusable"], "location": { "x": 1.0, "y": 1.0, "width": 10.0, "height": 10.0 },
                      "offset_container_id": 5, "attributes": { "name": "Go" } }
                ]}]}),
        );
        // Not asked for whole, but a new root needs the tree's data (AccessKit panics otherwise).
        let t = p.build(false, 1000.0).expect("the new page");
        assert!(t.tree.as_ref().is_some_and(|info| info.root == PageAccess::node_id(2, 5)), "{:?}", t.tree);
        assert_eq!(t.nodes.len(), 2);
        let (go, _) = find(&t, Role::Button, "Go");
        assert_eq!(t.focus, go, "the page's focus");
        assert_eq!(p.trees.len(), 1, "the old page and its frame are dropped");
    }

    #[test]
    fn actions_go_through_the_devtools_protocol() {
        let mut p = loaded();
        let t = p.build(true, 1000.0).expect("full");
        let (link, _) = find(&t, Role::Link, "Second page");
        let mut sent: Vec<(String, String)> = Vec::new();
        let mut next = 10u32;
        {
            let mut send = |m: &str, params: &str| {
                sent.push((m.to_owned(), params.to_owned()));
                next += 1;
                next
            };
            let request = ActionRequest {
                action: Action::Click,
                target_tree: p.tree_id(),
                target_node: link,
                data: None,
            };
            assert!(p.action(&mut send, &request));
            // The protocol's node ids are known after Accessibility.enable; the link is found
            // among its parent's children.
            assert!(p.devtools_result(
                &mut send,
                12,
                true,
                r#"{"nodes":[{"nodeId":"3","backendDOMNodeId":30},{"nodeId":"5","backendDOMNodeId":50}]}"#
            ));
            assert!(p.devtools_result(&mut send, 13, true, r#"{"object":{"objectId":"obj-1"}}"#));

            // A new text for the field.
            let (field, _) = find(&t, Role::TextInput, "Your name");
            let value = Some(ActionData::Value("Bob".into()));
            let request = ActionRequest {
                action: Action::SetValue,
                target_tree: p.tree_id(),
                target_node: field,
                data: value,
            };
            assert!(p.action(&mut send, &request));
            assert!(p.devtools_result(
                &mut send,
                16,
                true,
                r#"{"nodes":[{"nodeId":"7","backendDOMNodeId":70}]}"#
            ));
            assert!(p.devtools_result(&mut send, 17, true, r#"{"object":{"objectId":"obj-2"}}"#));

            // Focus goes to the DOM node.
            let request = ActionRequest {
                action: Action::Focus,
                target_tree: p.tree_id(),
                target_node: link,
                data: None,
            };
            assert!(p.action(&mut send, &request));
            assert!(p.devtools_result(
                &mut send,
                20,
                true,
                r#"{"nodes":[{"nodeId":"5","backendDOMNodeId":50}]}"#
            ));

            // A node in a frame is clicked where it is.
            let (button, _) = find(&t, Role::Button, "Frame button");
            let request = ActionRequest {
                action: Action::Click,
                target_tree: p.tree_id(),
                target_node: button,
                data: None,
            };
            assert!(p.action(&mut send, &request));

            // Unknown answers and other trees are not this page's.
            assert!(!p.devtools_result(&mut send, 999, true, "{}"));
            let other = ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: link,
                data: None,
            };
            assert!(!p.action(&mut send, &other));
        }

        let method = |i: usize| sent[i].0.as_str();
        assert_eq!(method(0), "Accessibility.enable");
        assert_eq!(method(1), "Accessibility.getChildAXNodes");
        assert!(sent[1].1.contains(r#""id":"2""#), "{}", sent[1].1);
        assert_eq!(method(2), "DOM.resolveNode");
        assert!(sent[2].1.contains(r#""backendNodeId":50"#), "{}", sent[2].1);
        assert_eq!(method(3), "Runtime.callFunctionOn");
        assert!(
            sent[3].1.contains("click()") && sent[3].1.contains(r#""userGesture":true"#),
            "{}",
            sent[3].1
        );
        assert_eq!(method(4), "Runtime.releaseObjectGroup");
        assert_eq!(method(5), "Accessibility.getChildAXNodes", "enabled once");
        assert_eq!(method(6), "DOM.resolveNode");
        assert!(sent[7].1.contains("insertText") && sent[7].1.contains(r#""value":"Bob""#), "{}", sent[7].1);
        assert_eq!(method(9), "Accessibility.getChildAXNodes");
        assert_eq!(method(10), "DOM.focus");
        assert_eq!(method(11), "Input.dispatchMouseEvent");
        // The button's centre: the frame at (10, 300), the button at (8, 8) and 95 x 21 big.
        assert!(sent[11].1.contains(r#""x":65.5"#) && sent[11].1.contains(r#""y":318.5"#), "{}", sent[11].1);
        assert_eq!(method(12), "Input.dispatchMouseEvent");
    }
}

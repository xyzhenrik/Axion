//! Accessibility metadata of the build (roadmap WP5): what a screen reader needs on top of the
//! [`Role`] every node already has: a name, a value, states and live announcements.
//!
//! The metadata is plain data on each node (text lives in the arena like label text), so a
//! rebuild records it without allocating. The tree for assistive technologies is only made on
//! request, from the last build ([`Ui::accessibility_tree`], feature `accesskit`): an app with
//! no screen reader connected never builds it.
//!
//! What goes into the tree (see [`accesskit_tree`] for the mapping):
//! - every node with a role other than [`Role::Group`], every node that takes clicks or focus,
//!   every named group, dismissable layer and live region;
//! - layout boxes are left out, their children move up to the nearest node that is in;
//! - controls ([`Role::is_control`]) take the text of what they hold as their name unless they
//!   have one of their own ([`Builder::a11y_label`]; a tooltip names its widget too), and only
//!   their interactive children appear below them.
//!
//! ```ignore
//! ui.button("reload").icon(Icon::Reload).tooltip(tr("Reload"));          // named by its tooltip
//! ui.element(("tab", id)).role(Role::Tab).a11y_selected(selected).a11y_label(&title);
//! ```

use crate::node::{NodeId, Role};
use crate::response::{Builder, Widget};
use crate::ui::Ui;

/// How a live region speaks up when its text changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Live {
    /// Not a live region.
    #[default]
    Off,
    /// Announced when the reader is idle (downloads, status lines).
    Polite,
    /// Announced at once (errors that need attention).
    Assertive,
}

/// A range value (sliders, steppers, progress).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Numeric {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    /// The step of one increment (0: continuous).
    pub step: f64,
}

/// The accessibility data of one node (text ranges point into the arena's text).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct A11y {
    pub name: Option<(u32, u32)>,
    pub value: Option<(u32, u32)>,
    pub placeholder: Option<(u32, u32)>,
    /// A longer explanation (a tooltip); the name too when there is no other.
    pub description: Option<(u32, u32)>,
    pub numeric: Option<Numeric>,
    pub toggled: Option<bool>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub live: Live,
    /// Left out of the tree with everything inside it (decoration, a tooltip bubble whose
    /// text already names its widget).
    pub hidden: bool,
    /// Left out of the tree itself; its children move up (a row whose box is the control).
    pub transparent: bool,
    /// A password field: no value is exposed.
    pub secure: bool,
    /// The highlighted item of a widget that keeps the keyboard focus itself (a menu's
    /// highlighted row): assistive technologies treat it as focused.
    pub active: bool,
}

impl Role {
    /// Controls name themselves after their content and hide their non-interactive children.
    pub fn is_control(self) -> bool {
        matches!(
            self,
            Role::Button
                | Role::Toggle
                | Role::CheckBox
                | Role::Radio
                | Role::Tab
                | Role::MenuItem
                | Role::Link
                | Role::ListItem
                | Role::TextInput
                | Role::Slider
                | Role::Label
                | Role::Image
        )
    }
}

impl<M> Ui<M> {
    pub(crate) fn a11y_mut(&mut self, node: NodeId) -> &mut A11y {
        &mut self.node_mut(node).a11y
    }

    /// Names `node` for assistive technologies (control authors; screens use
    /// [`Builder::a11y_label`]).
    pub fn set_a11y_label(&mut self, node: NodeId, text: &str) {
        let range = self.push_text(text);
        self.a11y_mut(node).name = Some(range);
    }

    /// Names the widget whose children are being built now (a modal panel from inside its
    /// content: `ui.modal_panel(.., |ui| { ui.a11y_label_parent(tr("Settings")); .. })`).
    pub fn a11y_label_parent(&mut self, text: &str) {
        let node = NodeId(self.parents.last().copied().unwrap_or(0));
        self.set_a11y_label(node, text);
    }

    /// The text value of `node` (text fields; control authors).
    pub fn set_a11y_value(&mut self, node: NodeId, text: &str) {
        let range = self.push_text(text);
        self.a11y_mut(node).value = Some(range);
    }

    /// The range value of `node` (sliders, steppers; control authors).
    pub fn set_a11y_numeric(&mut self, node: NodeId, numeric: Numeric) {
        self.a11y_mut(node).numeric = Some(numeric);
    }

    /// On or off (switches, check boxes, toggles; control authors).
    pub fn set_a11y_toggled(&mut self, node: NodeId, on: bool) {
        self.a11y_mut(node).toggled = Some(on);
    }

    /// Chosen (tabs, radio choices, segments, list rows; control authors).
    pub fn set_a11y_selected(&mut self, node: NodeId, selected: bool) {
        self.a11y_mut(node).selected = Some(selected);
    }

    /// Leaves `node` and what it holds out of the accessibility tree (control authors).
    pub fn set_a11y_hidden(&mut self, node: NodeId) {
        self.a11y_mut(node).hidden = true;
    }

    /// Leaves `node` itself out of the tree; its children take its place (control authors).
    pub fn set_a11y_transparent(&mut self, node: NodeId) {
        self.a11y_mut(node).transparent = true;
    }

    /// A text that assistive technologies announce when it changes (downloads that finished, a
    /// status line): an invisible live region under the current parent. Keep the key the same
    /// and change the text; an empty text announces nothing.
    pub fn announcement(&mut self, key: impl crate::key::IntoKey, text: &str, live: Live) {
        let node = self.add_node(&key);
        let style = self.style_mut(node);
        style.position = taffy::Position::Absolute;
        style.size =
            taffy::Size { width: taffy::Dimension::length(0.0), height: taffy::Dimension::length(0.0) };
        let n = self.node_mut(node);
        n.role = Role::Status;
        let range = self.push_text(text);
        let a = self.a11y_mut(node);
        a.name = Some(range);
        a.live = live;
    }
}

impl<M, W: Widget<M>> Builder<'_, M, W> {
    /// The widget's name for assistive technologies (an icon-only button, a tab with its title).
    /// Without one a control is named by its text, else by its tooltip.
    pub fn a11y_label(mut self, text: &str) -> Self {
        let node = self.node();
        self.ui().set_a11y_label(node, text);
        self
    }

    /// The widget's value as text (a pop-up button's choice, a status).
    pub fn a11y_value(mut self, text: &str) -> Self {
        let node = self.node();
        self.ui().set_a11y_value(node, text);
        self
    }

    /// On or off (a toggle button).
    pub fn a11y_toggled(mut self, on: bool) -> Self {
        let node = self.node();
        self.ui().set_a11y_toggled(node, on);
        self
    }

    /// Chosen (the selected tab, sidebar row or segment).
    pub fn a11y_selected(mut self, selected: bool) -> Self {
        let node = self.node();
        self.ui().set_a11y_selected(node, selected);
        self
    }

    /// Open or closed (a disclosure, a menu button whose menu is up).
    pub fn a11y_expanded(mut self, expanded: bool) -> Self {
        let node = self.node();
        self.ui().a11y_mut(node).expanded = Some(expanded);
        self
    }

    /// Makes the widget a live region: changes of its name are announced.
    pub fn a11y_live(mut self, live: Live) -> Self {
        let node = self.node();
        self.ui().a11y_mut(node).live = live;
        self
    }

    /// Leaves the widget and what it holds out of the accessibility tree (pure decoration).
    pub fn a11y_hidden(mut self) -> Self {
        let node = self.node();
        self.ui().set_a11y_hidden(node);
        self
    }
}

#[cfg(feature = "accesskit")]
pub mod accesskit_tree {
    //! The AccessKit tree of the last build and the actions it takes (feature `accesskit`).
    //!
    //! Node ids are the widgets' [`KeyId`]s, so they stay the same across rebuilds and the
    //! platform adapter sees changes, not a new tree. Bounds are in pt with the root's transform
    //! scaling them to physical pixels.

    use std::collections::HashSet;

    use accesskit::{
        Action, ActionData, ActionRequest, Affine, Node, NodeId as AkId, Rect, TextPosition, TextSelection,
        Toggled, TreeId, TreeInfo, TreeUpdate,
    };

    use super::Live;
    use crate::key::KeyId;
    use crate::node::{Arena, PaintOp, Role, Sense};
    use crate::ui::Ui;

    /// What the window adds to the tree around the kit's widgets.
    #[derive(Clone, Debug, Default)]
    pub struct WindowA11y<'a> {
        /// The window's name (the page title, "Axion").
        pub name: &'a str,
        /// The newest announcement (a download finished); its text is spoken when it changes.
        pub announcement: Option<(&'a str, Live)>,
    }

    /// The id of the window's announcement region.
    pub fn announcement_id() -> AkId {
        AkId(KeyId::ROOT.child(&"#a11y-announcement").0)
    }

    fn role(role: Role, sense: Sense, dismissable: bool, a11y: &super::A11y) -> accesskit::Role {
        use accesskit::Role as R;
        let secure = a11y.secure;
        match role {
            Role::Group if dismissable => R::Dialog,
            Role::Group if sense.contains(Sense::CLICK) => R::Button,
            Role::Group => R::Group,
            Role::Button => R::Button,
            Role::Label => R::Label,
            Role::Image => R::Image,
            Role::Toggle => R::Switch,
            Role::CheckBox => R::CheckBox,
            Role::Radio => R::RadioButton,
            Role::RadioGroup => R::RadioGroup,
            Role::Slider => R::Slider,
            Role::TextInput if secure => R::PasswordInput,
            Role::TextInput => R::TextInput,
            Role::Menu => R::Menu,
            Role::MenuItem if a11y.toggled.is_some() => R::MenuItemCheckBox,
            Role::MenuItem => R::MenuItem,
            Role::Dialog => R::Dialog,
            Role::Alert => R::AlertDialog,
            Role::Toolbar => R::Toolbar,
            Role::TabList => R::TabList,
            Role::Tab => R::Tab,
            Role::List => R::List,
            Role::ListItem => R::ListItem,
            Role::Link => R::Link,
            Role::Heading => R::Heading,
            Role::Status => R::Status,
            Role::Progress => R::ProgressIndicator,
            Role::Custom => R::GenericContainer,
        }
    }

    fn live(live: Live) -> accesskit::Live {
        match live {
            Live::Off => accesskit::Live::Off,
            Live::Polite => accesskit::Live::Polite,
            Live::Assertive => accesskit::Live::Assertive,
        }
    }

    /// Whether the node itself is in the tree.
    fn included(arena: &Arena, id: u32) -> bool {
        let n = arena.node(id);
        if n.a11y.transparent {
            return false;
        }
        n.role != Role::Group
            || n.sense.contains(Sense::FOCUS)
            || n.sense.contains(Sense::CLICK)
            || n.dismissable
            || n.a11y.name.is_some()
            || n.a11y.live != Live::Off
    }

    /// Visible to the tree at all (hidden subtrees and fully transparent ones are not).
    fn shown(arena: &Arena, id: u32) -> bool {
        let n = arena.node(id);
        !n.a11y.hidden && n.opacity > 0.0
    }

    fn interactive(arena: &Arena, id: u32) -> bool {
        let n = arena.node(id);
        n.sense.contains(Sense::FOCUS)
            || n.sense.contains(Sense::CLICK)
            || n.role.is_control() && n.role != Role::Label && n.role != Role::Image
    }

    /// The text a control is named after: its own and its non-interactive descendants'.
    fn content_text(arena: &Arena, id: u32, out: &mut String) {
        for op in arena.ops(id) {
            if let PaintOp::Text { start, end, .. } = op {
                let text = arena.text(start, end).trim();
                if !text.is_empty() {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(text);
                }
            }
        }
        for child in arena.children(id) {
            if shown(arena, child) && !interactive(arena, child) {
                let c = arena.node(child);
                match c.a11y.name {
                    Some((s, e)) => {
                        let text = arena.text(s, e).trim();
                        if !text.is_empty() {
                            if !out.is_empty() {
                                out.push(' ');
                            }
                            out.push_str(text);
                        }
                    }
                    None => content_text(arena, child, out),
                }
            }
        }
    }

    /// The first text drawn at or under `id` (build order), outside interactive widgets.
    fn first_text(arena: &Arena, id: u32) -> Option<&str> {
        for op in arena.ops(id) {
            if let PaintOp::Text { start, end, .. } = op {
                let text = arena.text(start, end).trim();
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
        arena
            .children(id)
            .filter(|&c| shown(arena, c) && !interactive(arena, c))
            .find_map(|c| first_text(arena, c))
    }

    /// A text field's caret and selection end (bytes), if it is being edited.
    type Selection<'a> = &'a dyn Fn(KeyId) -> Option<(usize, Option<usize>)>;

    struct Builder<'a> {
        arena: &'a Arena,
        selection: Selection<'a>,
        seen: HashSet<u64>,
        nodes: Vec<(AkId, Node)>,
        /// The last active item built (see `A11y::active`).
        active: Option<AkId>,
    }

    impl Builder<'_> {
        /// Adds the included nodes at and under `id`; returns the ids of the nodes that take the
        /// place of `id` in its parent's children (itself, or its included descendants).
        fn visit(&mut self, id: u32, out: &mut Vec<AkId>) {
            if !shown(self.arena, id) {
                return;
            }
            let n = self.arena.node(id);
            if !included(self.arena, id) || !self.seen.insert(n.key.0) {
                // A layout box (or a duplicate key, already reported as a violation): its
                // children move up.
                for child in self.arena.children(id) {
                    self.visit(child, out);
                }
                return;
            }
            let ak = AkId(n.key.0);
            let mut node = Node::new(role(n.role, n.sense, n.dismissable, &n.a11y));
            if n.a11y.active {
                self.active = Some(ak);
            }
            let r = n.rect;
            node.set_bounds(Rect::new(
                f64::from(r.x),
                f64::from(r.y),
                f64::from(r.x + r.w),
                f64::from(r.y + r.h),
            ));
            let control = n.role.is_control() || (n.role == Role::Group && n.sense.contains(Sense::CLICK));
            match n.a11y.name {
                Some((s, e)) => node.set_label(self.arena.text(s, e)),
                None if control && n.role != Role::TextInput => {
                    let mut name = String::new();
                    content_text(self.arena, id, &mut name);
                    if !name.is_empty() {
                        node.set_label(name);
                    }
                }
                None if matches!(n.role, Role::Dialog | Role::Alert) || n.dismissable => {
                    // A sheet, alert or popover is named by its first line of text (its title).
                    if let Some(title) = first_text(self.arena, id) {
                        node.set_label(title);
                    }
                }
                None => {}
            }
            if let Some((s, e)) = n.a11y.description {
                let text = self.arena.text(s, e);
                if node.label().is_none() {
                    node.set_label(text);
                } else if node.label() != Some(text) {
                    node.set_description(text);
                }
            }
            if let Some((s, e)) = n.a11y.value
                && !n.a11y.secure
            {
                node.set_value(self.arena.text(s, e));
            }
            // Static text: AccessKit reads a label's text from its value.
            if node.role() == accesskit::Role::Label
                && let Some(text) = node.label().map(str::to_owned)
            {
                node.clear_label();
                node.set_value(text);
            }
            // A text field's text as a run with the caret: what gives it AT-SPI's Text interface
            // (screen readers read and follow the text with it).
            let run = match n.a11y.value {
                Some((s, e)) if n.role == Role::TextInput && !n.a11y.secure => {
                    Some(self.text_run(n.key, r, self.arena.text(s, e), &mut node))
                }
                _ => None,
            };
            if let Some((s, e)) = n.a11y.placeholder {
                node.set_placeholder(self.arena.text(s, e));
            }
            if let Some(v) = n.a11y.numeric {
                node.set_numeric_value(v.value);
                node.set_min_numeric_value(v.min);
                node.set_max_numeric_value(v.max);
                if v.step > 0.0 {
                    node.set_numeric_value_step(v.step);
                }
            }
            if let Some(on) = n.a11y.toggled {
                node.set_toggled(if on { Toggled::True } else { Toggled::False });
            }
            if let Some(selected) = n.a11y.selected {
                node.set_selected(selected);
            }
            if let Some(expanded) = n.a11y.expanded {
                node.set_expanded(expanded);
            }
            if n.a11y.live != Live::Off {
                node.set_live(live(n.a11y.live));
            }
            if matches!(n.role, Role::Dialog | Role::Alert) || n.dismissable {
                node.set_modal();
            }
            if !n.enabled {
                node.set_disabled();
            } else {
                if n.sense.contains(Sense::CLICK) {
                    node.add_action(Action::Click);
                }
                if n.sense.contains(Sense::FOCUS) {
                    node.add_action(Action::Focus);
                }
                if n.role == Role::TextInput {
                    node.add_action(Action::SetValue);
                    node.add_action(Action::ReplaceSelectedText);
                }
            }
            let mut children = Vec::new();
            children.extend(run);
            for child in self.arena.children(id) {
                if control && !interactive(self.arena, child) {
                    continue;
                }
                self.visit(child, &mut children);
            }
            node.set_children(children);
            self.nodes.push((ak, node));
            out.push(ak);
        }

        /// Adds the text run of the field `key` showing `text` and sets the field's selection.
        fn text_run(&mut self, key: KeyId, r: axion_glass::Rect, text: &str, field: &mut Node) -> AkId {
            let id = AkId(key.child(&"#a11y-text").0);
            let mut run = Node::new(accesskit::Role::TextRun);
            run.set_value(text);
            // One character per Unicode scalar (lengths in bytes; each fits a u8).
            run.set_character_lengths(text.chars().map(|c| c.len_utf8() as u8).collect::<Vec<u8>>());
            let mut starts = Vec::new();
            let mut after_space = true;
            for (i, c) in text.chars().enumerate().take(usize::from(u8::MAX)) {
                if !c.is_whitespace() && after_space {
                    starts.push(i as u8);
                }
                after_space = c.is_whitespace() || matches!(c, '/' | '.' | '-' | '?' | '&' | '=');
            }
            run.set_word_starts(starts);
            run.set_bounds(Rect::new(
                f64::from(r.x),
                f64::from(r.y),
                f64::from(r.x + r.w),
                f64::from(r.y + r.h),
            ));
            let chars = |byte: usize| text.char_indices().take_while(|(i, _)| *i < byte).count();
            let (focus, anchor) = match (self.selection)(key) {
                Some((cursor, anchor)) => (chars(cursor), anchor.map_or(chars(cursor), chars)),
                None => {
                    let end = text.chars().count();
                    (end, end)
                }
            };
            field.set_text_selection(TextSelection {
                anchor: TextPosition { node: id, character_index: anchor },
                focus: TextPosition { node: id, character_index: focus },
            });
            self.nodes.push((id, run));
            id
        }
    }

    impl<M> Ui<M> {
        /// The accessibility tree of the last build (a full update; the adapter finds what
        /// changed). Call it after [`Ui::frame`], and only while an assistive technology
        /// listens: it allocates.
        pub fn accessibility_tree(&self, window: &WindowA11y<'_>) -> TreeUpdate {
            let arena = &self.arena;
            let root_id = AkId(KeyId::ROOT.0);
            let selection = |key: KeyId| crate::controls::editor::selection_of(self, key);
            let mut b = Builder {
                arena,
                selection: &selection,
                seen: HashSet::new(),
                nodes: Vec::new(),
                active: None,
            };
            b.seen.insert(KeyId::ROOT.0);
            let mut children = Vec::new();
            if !arena.nodes.is_empty() {
                for child in arena.children(0) {
                    b.visit(child, &mut children);
                }
            }
            if let Some((text, mode)) = window.announcement {
                let mut node = Node::new(accesskit::Role::Status);
                node.set_live(live(if mode == Live::Off { Live::Polite } else { mode }));
                node.set_label(text);
                node.set_bounds(Rect::new(0.0, 0.0, 0.0, 0.0));
                b.nodes.push((announcement_id(), node));
                children.push(announcement_id());
            }
            let mut root = Node::new(accesskit::Role::Window);
            root.set_label(window.name);
            root.set_children(children);
            let [w, h] = self.frame_info().viewport;
            root.set_bounds(Rect::new(0.0, 0.0, f64::from(w), f64::from(h)));
            let scale = f64::from(self.frame_info().scale);
            if scale != 1.0 {
                root.set_transform(Affine::scale(scale));
            }
            let active = b.active;
            let mut nodes = b.nodes;
            nodes.push((root_id, root));
            let focus = active
                .or_else(|| self.focused().map(|k| AkId(k.0)))
                .filter(|id| nodes.iter().any(|(n, _)| n == id))
                .unwrap_or(root_id);
            let mut tree = TreeInfo::new(root_id);
            tree.toolkit_name = Some("axion-kit".to_owned());
            tree.toolkit_version = Some(env!("CARGO_PKG_VERSION").to_owned());
            TreeUpdate { nodes, tree: Some(tree), tree_id: TreeId::ROOT, focus }
        }

        /// Carries out an assistive technology's request on the widget it names: a click, the
        /// keyboard focus, or a new text for a text field. The next frame sees it as input.
        /// Returns whether the widget exists and took the request.
        pub fn accessibility_action(&mut self, request: &ActionRequest) -> bool {
            let key = KeyId(request.target_node.0);
            let Some(index) = self.arena.nodes.iter().position(|n| n.key == key) else { return false };
            let node = &self.arena.nodes[index];
            if !node.enabled {
                return false;
            }
            let (sense, role) = (node.sense, node.role);
            match request.action {
                Action::Click if sense.contains(Sense::CLICK) => {
                    self.a11y_click(key);
                    true
                }
                Action::Focus if sense.contains(Sense::FOCUS) => {
                    self.focus_with_ring(Some(key));
                    true
                }
                Action::Blur if self.focused() == Some(key) => {
                    self.set_focus(None);
                    true
                }
                Action::SetValue | Action::ReplaceSelectedText if role == Role::TextInput => {
                    let Some(ActionData::Value(text)) = &request.data else { return false };
                    // The field edits only while focused: focus it, then the new text arrives as
                    // input of the next frame.
                    self.set_focus(Some(key));
                    self.push_input(if request.action == Action::SetValue {
                        crate::InputEvent::SetText(key, text.to_string())
                    } else {
                        crate::InputEvent::InsertText(key, text.to_string())
                    });
                    true
                }
                _ => false,
            }
        }
    }
}

#[cfg(all(test, feature = "accesskit"))]
mod tests {
    use accesskit::{Action, ActionData, ActionRequest, NodeId as AkId, Toggled, TreeId, TreeUpdate};
    use axion_config::{Config, Scheme};
    use axion_icons::Icon;

    use super::Live;
    use super::accesskit_tree::{WindowA11y, announcement_id};
    use crate::node::Role;
    use crate::{FrameInfo, KitTheme, Ui};

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Msg {
        Back,
        Tab(u32),
    }

    struct Model {
        address: String,
        password: String,
        blocking: bool,
        borders: bool,
        restore: bool,
        selected: u32,
        sheet: bool,
    }

    fn model() -> Model {
        Model {
            address: "example.com".into(),
            password: "hunter2".into(),
            blocking: true,
            borders: false,
            restore: false,
            selected: 1,
            sheet: false,
        }
    }

    fn build(ui: &mut Ui<Msg>, m: &mut Model) {
        ui.row("toolbar", |ui| {
            ui.toolbar_button("back", Icon::ChevronLeft).tooltip("Back").on_click(Msg::Back);
            ui.text_field("address", &mut m.address).placeholder("Search or enter website name");
        })
        .role(Role::Toolbar)
        .a11y_label("Toolbar");
        ui.row("tabs", |ui| {
            for id in 0..3u32 {
                ui.element(("tab", id))
                    .role(Role::Tab)
                    .a11y_label(&format!("Tab {id}"))
                    .a11y_selected(id == m.selected)
                    .on_click(Msg::Tab(id));
            }
        })
        .role(Role::TabList);
        ui.column("form", |ui| {
            ui.switch("blocking", &mut m.blocking).a11y_label("Block trackers");
            ui.checkbox("borders", &mut m.borders, "Show borders");
            ui.secure_field("password", &mut m.password);
            ui.form_switch("restore", "Reopen all windows", &mut m.restore);
            // Pure layout: left out, its children move up.
            ui.row("spacer-row", |ui| {
                ui.label("Status: ready");
            });
        });
        ui.announcement("downloads-status", "report.pdf finished downloading", Live::Polite);
        ui.sheet("clear", &mut m.sheet, |ui| {
            ui.label("Clear Browsing Data");
            ui.button("ok").label("Clear");
        });
    }

    fn frame(ui: &mut Ui<Msg>, m: &mut Model, time: f32) {
        let info = FrameInfo { viewport: [800.0, 600.0], scale: 2.0, time };
        ui.frame(info, |ui| build(ui, m));
    }

    fn tree(ui: &Ui<Msg>) -> TreeUpdate {
        ui.accessibility_tree(&WindowA11y { name: "Axion", announcement: None })
    }

    fn id(path: &str) -> AkId {
        AkId(Ui::<Msg>::key_for(path).0)
    }

    fn tab(n: u32) -> AkId {
        AkId(Ui::<Msg>::key_for("tabs").child(&("tab", n)).0)
    }

    fn node_of(t: &TreeUpdate, id: AkId) -> &accesskit::Node {
        &t.nodes.iter().find(|(n, _)| *n == id).expect("in the tree").1
    }

    fn node<'a>(t: &'a TreeUpdate, path: &str) -> &'a accesskit::Node {
        let id = id(path);
        &t.nodes.iter().find(|(n, _)| *n == id).unwrap_or_else(|| panic!("{path} is not in the tree")).1
    }

    fn has(t: &TreeUpdate, path: &str) -> bool {
        let id = id(path);
        t.nodes.iter().any(|(n, _)| *n == id)
    }

    /// The tree as indented lines (role, name, states): what a screen reader would walk.
    fn dump(t: &TreeUpdate) -> String {
        fn walk(t: &TreeUpdate, id: AkId, depth: usize, out: &mut String) {
            let Some((_, n)) = t.nodes.iter().find(|(i, _)| *i == id) else { return };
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
            out.push('\n');
            for &child in n.children() {
                walk(t, child, depth + 1, out);
            }
        }
        let mut out = String::new();
        walk(t, t.tree.as_ref().map(|i| i.root).unwrap_or(AkId(0)), 0, &mut out);
        out
    }

    #[test]
    fn the_tree_has_roles_names_and_states() {
        let mut ui = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut m = model();
        frame(&mut ui, &mut m, 0.0);
        let t = tree(&ui);
        let text = dump(&t);
        println!("{text}");
        let root = t.tree.as_ref().map(|i| i.root).expect("tree info");
        let root_node = &t.nodes.iter().find(|(i, _)| *i == root).expect("root").1;
        assert_eq!(root_node.role(), accesskit::Role::Window);
        assert_eq!(root_node.label(), Some("Axion"));
        assert!(root_node.transform().is_some(), "pt are scaled to pixels");

        assert_eq!(node(&t, "toolbar").role(), accesskit::Role::Toolbar);
        let back = node(&t, "toolbar/back");
        assert_eq!(back.role(), accesskit::Role::Button);
        assert_eq!(back.label(), Some("Back"), "an icon-only button is named by its tooltip");
        assert!(back.supports_action(Action::Click) && back.supports_action(Action::Focus));

        let address = node(&t, "toolbar/address");
        assert_eq!(address.role(), accesskit::Role::TextInput);
        assert_eq!(address.value(), Some("example.com"));
        assert_eq!(address.placeholder(), Some("Search or enter website name"));
        // Its text as a run with the caret at the end: screen readers read it as text.
        let run = node_of(&t, address.children()[0]);
        assert_eq!(run.role(), accesskit::Role::TextRun);
        assert_eq!(run.value(), Some("example.com"));
        assert_eq!(run.character_lengths().len(), "example.com".len());
        let selection = address.text_selection().expect("a caret");
        assert_eq!((selection.anchor.character_index, selection.focus.character_index), (11, 11));
        assert!(address.supports_action(Action::SetValue));

        assert_eq!(node(&t, "tabs").role(), accesskit::Role::TabList);
        assert_eq!(node_of(&t, tab(1)).role(), accesskit::Role::Tab);
        assert_eq!(node_of(&t, tab(1)).is_selected(), Some(true));
        assert_eq!(node_of(&t, tab(0)).is_selected(), Some(false));
        assert_eq!(node_of(&t, tab(2)).label(), Some("Tab 2"));

        let switch = node(&t, "form/blocking");
        assert_eq!(switch.role(), accesskit::Role::Switch);
        assert_eq!(switch.toggled(), Some(Toggled::True));
        // A check box is its box, named by the label beside it.
        assert!(!has(&t, "form/borders"));
        let check = node(&t, "form/borders/box");
        assert_eq!(check.role(), accesskit::Role::CheckBox);
        assert_eq!(check.label(), Some("Show borders"));
        assert_eq!(check.toggled(), Some(Toggled::False));
        // A form row's only control is named by the row's title, which is not read twice.
        let restore = node(&t, "form/restore/controls/switch");
        assert_eq!(restore.label(), Some("Reopen all windows"));
        assert!(!text.contains("value=\"Reopen all windows\""), "{text}");
        let password = node(&t, "form/password");
        assert_eq!(password.role(), accesskit::Role::PasswordInput);
        assert_eq!(password.value(), None, "a password is never exposed");

        // Layout boxes are left out; the label inside one moves up to the form.
        assert!(!has(&t, "form/spacer-row"));
        assert!(text.contains("Label value=\"Status: ready\""), "{text}");
        let status = node(&t, "downloads-status");
        assert_eq!(status.role(), accesskit::Role::Status);
        assert_eq!(status.live(), Some(accesskit::Live::Polite));
        assert_eq!(status.label(), Some("report.pdf finished downloading"));

        // Nothing is focused: the window is.
        assert_eq!(t.focus, root);
        assert_eq!(t.tree_id, TreeId::ROOT);
    }

    #[test]
    fn sheets_are_named_dialogs_and_keep_the_focus_inside() {
        let mut ui = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut m = model();
        m.sheet = true;
        frame(&mut ui, &mut m, 0.0);
        frame(&mut ui, &mut m, 1.0);
        let t = tree(&ui);
        let sheet = t
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Dialog)
            .map(|(_, n)| n)
            .unwrap_or_else(|| panic!("no dialog:\n{}", dump(&t)));
        assert_eq!(sheet.label(), Some("Clear Browsing Data"));
        assert!(sheet.is_modal());
        // Focus with the ring goes to the sheet's first control, not the toolbar behind it.
        let focused = ui.focus_with_ring(None).expect("something to focus");
        assert!(ui.key_path(focused).is_some_and(|p| p.contains("clear")), "{:?}", ui.key_path(focused));
    }

    #[test]
    fn actions_click_focus_and_set_text() {
        let mut ui = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut m = model();
        frame(&mut ui, &mut m, 0.0);
        let request_to = |target_node: AkId, action: Action, data: Option<ActionData>| ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node,
            data,
        };
        let request =
            |path: &str, action: Action, data: Option<ActionData>| request_to(id(path), action, data);

        assert!(ui.accessibility_action(&request("toolbar/back", Action::Click, None)));
        assert!(ui.accessibility_action(&request_to(tab(2), Action::Click, None)));
        frame(&mut ui, &mut m, 0.1);
        let messages: Vec<Msg> = ui.drain_messages().collect();
        assert_eq!(messages, [Msg::Back, Msg::Tab(2)]);

        assert!(ui.accessibility_action(&request("form/blocking", Action::Focus, None)));
        frame(&mut ui, &mut m, 0.2);
        assert_eq!(ui.focused(), Some(Ui::<Msg>::key_for("form/blocking")));
        assert!(ui.focus_visible());
        assert_eq!(tree(&ui).focus, id("form/blocking"));

        let value = Some(ActionData::Value("axion.example".into()));
        assert!(ui.accessibility_action(&request("toolbar/address", Action::SetValue, value)));
        frame(&mut ui, &mut m, 0.3);
        assert_eq!(m.address, "axion.example");
        assert_eq!(node(&tree(&ui), "toolbar/address").value(), Some("axion.example"));

        // Unknown widgets and actions they do not take are refused.
        assert!(!ui.accessibility_action(&request("nowhere", Action::Click, None)));
        assert!(!ui.accessibility_action(&request("form/password", Action::Increment, None)));
    }

    #[test]
    fn the_window_announcement_is_a_live_region() {
        let mut ui = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut m = model();
        frame(&mut ui, &mut m, 0.0);
        let t = ui.accessibility_tree(&WindowA11y {
            name: "Axion",
            announcement: Some(("Download finished: report.pdf", Live::Polite)),
        });
        let n = &t.nodes.iter().find(|(i, _)| *i == announcement_id()).expect("announcement").1;
        assert_eq!(n.role(), accesskit::Role::Status);
        assert_eq!(n.live(), Some(accesskit::Live::Polite));
        assert_eq!(n.label(), Some("Download finished: report.pdf"));
    }

    #[test]
    fn a_rebuild_keeps_the_arena_capacity() {
        // The metadata is plain data on the node and text in the arena: a rebuild with names
        // and states reuses the arena (the tree itself is only made on request).
        let mut ui = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut m = model();
        for i in 0..3 {
            frame(&mut ui, &mut m, i as f32);
        }
        let nodes = ui.arena.nodes.capacity();
        let text = ui.arena.text.capacity();
        frame(&mut ui, &mut m, 4.0);
        assert_eq!(ui.arena.nodes.capacity(), nodes);
        assert_eq!(ui.arena.text.capacity(), text);
    }
}

//! [`Ui`]: the builder context. A screen function runs inside [`Ui::frame`] whenever something
//! changed; widgets are named by keys, their state lives on in the store, and the frame ends in
//! a [`DrawList`].

use std::fmt::Write;

use axion_anim::{Motion, MotionToken};
use axion_config::{Chord, Modifiers};
use axion_glass::Rect;

use axion_icons::{Icon, Weight};

use crate::draw::{DrawList, Emitter, Level};
use crate::focus::{FocusEntry, KitKeys};
use crate::input::{Events, InputEvent, InputState};
use crate::key::{AutoKey, IntoKey, KeyId, KeyMap};
use crate::layout::{EstimateMeasure, LayoutEngine, TextMeasure};
use crate::node::{Arena, NIL, Node, NodeId, PaintOp};
use crate::response::{Builder, Container, Element, IconSize, IconWidget, Label};
use crate::store::{StateStore, Touch, WidgetState};
use crate::theme::{ColorRole, KitTheme, TextRole, Tuning};
use crate::transition::{Ghost, Transition};

/// The window a frame is built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameInfo {
    /// Size in pt.
    pub viewport: [f32; 2],
    /// Physical pixels per pt.
    pub scale: f32,
    /// Monotonic time in seconds (animations step by the difference to the previous frame).
    pub time: f32,
}

/// A broken kit rule found while building (a debug build panics on it unless
/// [`Ui::set_strict`] turned that off; tests read them with [`Ui::violations`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Violation {
    /// Glass inside glass of the same or a higher level (plan §3.2: content on glass uses fills).
    GlassInGlass(KeyId),
    /// Two siblings share a key.
    DuplicateKey(KeyId),
}

/// The pointer shape the widget under the pointer asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShape {
    #[default]
    Default,
    /// A link.
    Pointer,
    /// An I-beam over text.
    Text,
    Grab,
    Grabbing,
    ResizeColumn,
    ResizeRow,
}

/// The system clipboard, as the app provides it ([`Ui::set_clipboard`]). Without one the kit
/// keeps what was copied to itself.
pub trait Clipboard {
    fn read(&mut self) -> Option<String>;
    fn write(&mut self, text: &str);
}

#[derive(Default)]
struct LocalClipboard(Option<String>);

impl Clipboard for LocalClipboard {
    fn read(&mut self) -> Option<String> {
        self.0.clone()
    }
    fn write(&mut self, text: &str) {
        self.0 = Some(text.to_owned());
    }
}

/// State that belongs to one `Ui` (one window) and outlives its frames, rather than to the
/// thread: the text fields' editing sessions (undo, selection, composition) and the app's
/// own memos ([`Ui::memo`]). Two windows on one thread each have their own.
#[derive(Default)]
pub struct UiContext {
    pub(crate) edit_sessions: crate::controls::editor::Sessions,
    memos: std::collections::HashMap<std::any::TypeId, Box<dyn std::any::Any>>,
}

/// The builder context; `M` is the screen's message type.
pub struct Ui<M = ()> {
    pub(crate) theme: KitTheme,
    pub(crate) tuning: Tuning,
    pub(crate) keys: KitKeys,
    pub(crate) arena: Arena,
    pub(crate) parents: Vec<u32>,
    pub(crate) store: StateStore,
    pub(crate) input: InputState,
    layout: LayoutEngine,
    measure: Box<dyn TextMeasure>,
    draw: DrawList,
    prev: DrawList,
    outbox: Vec<M>,
    changed: bool,
    epoch: u64,
    time: f32,
    last_time: Option<f32>,
    info: FrameInfo,
    invalidated: bool,
    animating: bool,
    wake: Option<f32>,
    violations: Vec<Violation>,
    strict: bool,
    deferred: Vec<(u32, crate::draw::Ctx)>,
    scratch_keys: Vec<KeyId>,
    /// Light (true) or dark face of small glass containers, from the compositor's probe.
    faces: KeyMap<bool>,
    cursor: CursorShape,
    ime_area: Option<Rect>,
    clipboard: Box<dyn Clipboard>,
    /// Where sheets and alerts built now go (pt): a modal panel's frame while its content is
    /// built ([`Ui::modal_panel`]), else the window.
    pub(crate) sheet_area: Option<(Rect, f32)>,
    /// The highest glass level a sheet or alert built so far this frame uses: the next one goes
    /// above it, so a confirmation opened from a sheet lies over the sheet (and dims it).
    pub(crate) sheet_floor: u8,
    /// Form sections built now are iOS inset grouped cards on the grouped background
    /// ([`Ui::inset_form`]); sheets clear it for their content.
    pub(crate) inset_form: bool,
    /// This `Ui`'s own lasting state (see [`UiContext`]).
    pub(crate) context: UiContext,
}

impl<M> Ui<M> {
    pub fn new(theme: KitTheme) -> Self {
        Self {
            tuning: theme.tuning,
            theme,
            keys: KitKeys::default(),
            arena: Arena::default(),
            parents: Vec::new(),
            store: StateStore::default(),
            input: InputState::new(),
            layout: LayoutEngine::default(),
            measure: Box::new(EstimateMeasure::default()),
            draw: DrawList::default(),
            prev: DrawList::default(),
            outbox: Vec::new(),
            changed: false,
            epoch: 0,
            time: 0.0,
            last_time: None,
            info: FrameInfo { viewport: [0.0, 0.0], scale: 1.0, time: 0.0 },
            invalidated: true,
            animating: false,
            wake: None,
            violations: Vec::new(),
            strict: cfg!(debug_assertions),
            deferred: Vec::new(),
            scratch_keys: Vec::new(),
            faces: KeyMap::default(),
            cursor: CursorShape::Default,
            ime_area: None,
            clipboard: Box::new(LocalClipboard::default()),
            sheet_area: None,
            sheet_floor: 0,
            inset_form: false,
            context: UiContext::default(),
        }
    }

    /// The app's memo of type `T` in this `Ui` (made with `T::default()` on first use): state a
    /// screen keeps between frames that belongs to the window, not to the thread.
    pub fn memo<T: Default + 'static>(&mut self) -> &mut T {
        self.context
            .memos
            .entry(std::any::TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut::<T>()
            // (The entry for `TypeId::of::<T>()` only ever holds a `T`.)
            .unwrap_or_else(|| unreachable!("a memo holds the type it is keyed by"))
    }

    /// The app's memo of type `T`, if it was made ([`Ui::memo`]).
    pub fn memo_ref<T: 'static>(&self) -> Option<&T> {
        self.context.memos.get(&std::any::TypeId::of::<T>()).and_then(|m| m.downcast_ref::<T>())
    }

    // ---------------------------------------------------------------------------------------
    // Setup

    pub fn theme(&self) -> &KitTheme {
        &self.theme
    }

    /// Switches theme (scheme, accent, accessibility, tokens, and the theme's [`Tuning`]): the
    /// next frame rebuilds.
    pub fn set_theme(&mut self, theme: KitTheme) {
        self.tuning = theme.tuning;
        self.theme = theme;
        self.faces.clear();
        self.invalidated = true;
    }

    pub fn tuning(&self) -> &Tuning {
        &self.tuning
    }

    pub fn set_tuning(&mut self, tuning: Tuning) {
        self.tuning = tuning;
    }

    pub fn set_keys(&mut self, keys: KitKeys) {
        self.keys = keys;
    }

    /// Replaces the text measurer (WP-B2: glyphon).
    pub fn set_text_measure(&mut self, measure: Box<dyn TextMeasure>) {
        self.measure = measure;
        self.invalidated = true;
    }

    pub fn set_clipboard(&mut self, clipboard: Box<dyn Clipboard>) {
        self.clipboard = clipboard;
    }

    /// Takes over the faces small glass is drawn with, so content on it contrasts: call it after
    /// the compositor reports new probe results, with
    /// `|key| compositor.glass_face(key.0)`. Returns true when one changed (then run a frame).
    pub fn sync_glass_faces(&mut self, mut face_of: impl FnMut(KeyId) -> Option<bool>) -> bool {
        let keys = &self.draw.layer(Level::CHROME).container_keys;
        self.faces.retain(|key, _| keys.contains(key));
        let mut changed = false;
        for &key in keys {
            if let Some(light) = face_of(key)
                && self.faces.insert(key, light) != Some(light)
            {
                changed = true;
            }
        }
        self.invalidated |= changed;
        changed
    }

    /// The face chrome glass `key` is drawn with, as last reported (`Some(true)`: light), for
    /// content that picks a colour of its own for it.
    pub fn glass_face(&self, key: KeyId) -> Option<bool> {
        self.faces.get(&key).copied()
    }

    /// Whether kit rule violations panic (default: in debug builds).
    pub fn set_strict(&mut self, strict: bool) {
        self.strict = strict;
    }

    // ---------------------------------------------------------------------------------------
    // Driving

    /// Queues window input for the next frame.
    pub fn push_input(&mut self, event: InputEvent) {
        self.input.queue.push(event);
    }

    /// App state changed: the next frame rebuilds.
    pub fn invalidate(&mut self) {
        self.invalidated = true;
    }

    /// Whether a frame is due at `time` (input, a change, a running animation or a timer).
    /// While this is false, nothing needs drawing: idle costs no frames.
    pub fn wants_frame(&self, time: f32) -> bool {
        !self.input.queue.is_empty()
            || self.invalidated
            || self.animating
            || self.wake.is_some_and(|at| time >= at)
    }

    /// When a timer (long press, tooltip delay) wants a frame without input.
    pub fn next_wake(&self) -> Option<f32> {
        self.wake
    }

    /// Asks for a frame at `time` (seconds, the same clock as [`FrameInfo::time`]).
    pub fn request_wake(&mut self, time: f32) {
        self.wake = Some(self.wake.map_or(time, |w| w.min(time)));
    }

    /// Runs one frame: input, `build`, layout, and the draw list.
    pub fn frame(&mut self, info: FrameInfo, build: impl FnOnce(&mut Ui<M>)) -> &DrawList {
        let dt = self.last_time.map_or(0.0, |last| (info.time - last).max(0.0));
        self.last_time = Some(info.time);
        self.time = info.time;
        self.info = info;
        self.epoch += 1;
        self.invalidated = false;
        self.wake = None;

        // 1. Running animations advance; then new targets start from where they are.
        self.store.step(dt);

        // 2. Input against the previous frame's layout.
        self.input.pending.clear();
        self.input.process(info.time, &self.tuning, &self.keys);
        self.input.update_hover();
        self.apply_input_targets();
        if let Some(at) = self.input.long_press_at {
            self.request_wake(at);
        }

        // 3. Build.
        self.cursor = CursorShape::Default;
        self.ime_area = None;
        self.sheet_area = None;
        self.sheet_floor = 0;
        self.arena.clear();
        self.parents.clear();
        self.violations.clear();
        self.store.touch(KeyId::ROOT, self.epoch, false);
        let mut window = Node::new(KeyId::ROOT, (0, 0), NIL);
        // The window stacks its children top to bottom (toolbar, then content).
        window.style.flex_direction = taffy::FlexDirection::Column;
        let root = self.arena.push(window);
        self.parents.push(root);
        build(self);
        self.parents.clear();

        // 4. Focus chain, dismissable layers, keys that left.
        self.collect_focus();
        self.sweep();

        // 5. Layout.
        self.layout.run(&mut self.arena, &mut self.store, &self.theme, self.measure.as_mut(), info.viewport);

        // 6. Draw list.
        std::mem::swap(&mut self.draw, &mut self.prev);
        self.draw.clear();
        self.input.hits.clear();
        let mut emitter = Emitter {
            arena: &self.arena,
            store: &mut self.store,
            theme: &self.theme,
            tuning: &self.tuning,
            draw: &mut self.draw,
            hits: &mut self.input.hits,
            focus: self.input.focus.filter(|_| self.input.focus_visible),
            scale: info.scale,
            viewport: info.viewport,
            violations: &mut self.violations,
            deferred: &mut self.deferred,
            faces: &self.faces,
        };
        emitter.run();
        self.draw.frame = self.epoch;
        self.draw.diff(&self.prev);

        // 7. Did the layout move something else under the pointer?
        if self.input.update_hover() {
            self.invalidated = true;
        }
        self.animating = self.store.map.values().any(|s| {
            s.hover.is_animating()
                || s.press.is_animating()
                || s.focus.is_animating()
                || s.presence.is_animating()
                || s.bounce.is_animating()
                || s.value.is_animating()
                || s.swap.is_animating()
                || (s.rect_anim_on && s.rect_anim.is_animating())
        });
        self.report_violations();
        &self.draw
    }

    /// The last frame's draw list.
    pub fn draw_list(&self) -> &DrawList {
        &self.draw
    }

    /// Messages pushed by widgets since the last drain.
    pub fn drain_messages(&mut self) -> std::vec::Drain<'_, M> {
        self.outbox.drain(..)
    }

    /// Pushes a message (what `.on_click(msg)` does).
    pub fn send(&mut self, msg: M) {
        self.outbox.push(msg);
    }

    /// Builds `build` with a message type of its own: a screen written for `Ui<N>` (with its
    /// own `Msg`) hosted in this `Ui<M>`. Its messages come back beside its result, not through
    /// [`Ui::drain_messages`]; keys, state, focus and layout are shared, as if it were built
    /// here directly.
    pub fn with_own_messages<N, R>(&mut self, build: impl FnOnce(&mut Ui<N>) -> R) -> (R, Vec<N>) {
        // Lend everything to a `Ui<N>` for the build; a cheap stand-in holds the place.
        let stand_in = Ui::new(self.theme.clone());
        let (mut inner, outbox) = std::mem::replace(self, stand_in).retype(Vec::new());
        let result = build(&mut inner);
        let (outer, messages) = inner.retype(outbox);
        *self = outer;
        (result, messages)
    }

    /// The same `Ui` with another message type: `outbox` becomes its outbox, the old one comes
    /// back.
    fn retype<N>(self, outbox: Vec<N>) -> (Ui<N>, Vec<M>) {
        let Ui {
            theme,
            tuning,
            keys,
            arena,
            parents,
            store,
            input,
            layout,
            measure,
            draw,
            prev,
            outbox: old,
            changed,
            epoch,
            time,
            last_time,
            info,
            invalidated,
            animating,
            wake,
            violations,
            strict,
            deferred,
            scratch_keys,
            faces,
            cursor,
            ime_area,
            clipboard,
            sheet_area,
            sheet_floor,
            inset_form,
            context,
        } = self;
        let ui = Ui {
            theme,
            tuning,
            keys,
            arena,
            parents,
            store,
            input,
            layout,
            measure,
            draw,
            prev,
            outbox,
            changed,
            epoch,
            time,
            last_time,
            info,
            invalidated,
            animating,
            wake,
            violations,
            strict,
            deferred,
            scratch_keys,
            faces,
            cursor,
            ime_area,
            clipboard,
            sheet_area,
            sheet_floor,
            inset_form,
            context,
        };
        (ui, old)
    }

    /// Whether a `&mut` binding wrote a value since the last call (config dirty).
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Marks bound state as changed (bindings call this when they write).
    pub fn mark_changed(&mut self) {
        self.changed = true;
    }

    /// A widget used this key: keep it from the app's keymap.
    pub fn consume_key(&mut self, chord: &Chord) {
        self.input.unhandled.retain(|c| c != chord);
    }

    /// Asks for a pointer shape (call while building the hovered or dragged widget).
    pub fn set_cursor(&mut self, cursor: CursorShape) {
        self.cursor = cursor;
    }

    /// The pointer shape of the last frame, for the window.
    pub fn cursor(&self) -> CursorShape {
        self.cursor
    }

    /// Where the text caret is (pt): the focused text input sets it, the app places the IME
    /// there and allows IME only while it is set.
    pub fn set_ime_area(&mut self, area: Rect) {
        self.ime_area = Some(area);
    }

    pub fn ime_area(&self) -> Option<Rect> {
        self.ime_area
    }

    pub fn clipboard_text(&mut self) -> Option<String> {
        self.clipboard.read()
    }

    pub fn set_clipboard_text(&mut self, text: &str) {
        self.clipboard.write(text);
    }

    /// The size (pt) of `text` as a label of `role` would measure it (caret positions,
    /// intrinsic widths).
    pub fn measure_text(
        &mut self,
        text: &str,
        role: TextRole,
        emphasized: bool,
        max_width: Option<f32>,
    ) -> [f32; 2] {
        let style = self.theme.text_style(role);
        self.measure.measure(text, style, emphasized, max_width)
    }

    /// Keys no widget used (route them through the app's keymap).
    pub fn drain_unhandled_keys(&mut self) -> std::vec::Drain<'_, Chord> {
        self.input.unhandled.drain(..)
    }

    pub fn violations(&self) -> &[Violation] {
        &self.violations
    }

    // ---------------------------------------------------------------------------------------
    // Queries

    /// Frame time in seconds.
    pub fn time(&self) -> f32 {
        self.time
    }

    pub fn frame_info(&self) -> FrameInfo {
        self.info
    }

    pub fn modifiers(&self) -> Modifiers {
        self.input.modifiers
    }

    /// Whether the window is in front (inactive windows grey their window buttons).
    pub fn window_active(&self) -> bool {
        self.input.window_active
    }

    /// The pointer position (pt), while it is over the window.
    pub fn pointer(&self) -> Option<[f32; 2]> {
        self.input.pointer
    }

    /// The topmost widget that takes input at `p` (pt), as the last frame laid it out: where a
    /// host sharing the window with other UI routes the pointer to the kit.
    pub fn hit_test(&self, p: [f32; 2]) -> Option<KeyId> {
        self.input.hit_at(p).map(|i| self.input.hits[i].key)
    }

    /// Whether the topmost dismissable layer (a popover, a menu) closes on a press outside it:
    /// a host routes presses outside the kit here ([`InputEvent::PointerButton`] at a point
    /// with no kit widget) so that they close it.
    pub fn light_dismiss_open(&self) -> bool {
        self.input.layers.last().is_some_and(|&(_, light)| light)
    }

    /// Whether a pointer button is held on a kit widget (the kit keeps the pointer until it is
    /// released, wherever it goes).
    pub fn is_pressing(&self) -> bool {
        self.input.press.is_some()
    }

    pub fn focused(&self) -> Option<KeyId> {
        self.input.focus
    }

    /// Whether the focus ring shows (keyboard focus).
    pub fn focus_visible(&self) -> bool {
        self.input.focus_visible
    }

    /// Moves keyboard focus (None clears it).
    pub fn set_focus(&mut self, key: Option<KeyId>) {
        self.input.set_focus(key);
        self.invalidated = true;
    }

    /// Moves keyboard focus to `key` with the focus ring showing, as Tab would (`None`: the
    /// first focusable widget of the window, or of the topmost layer). Returns the widget
    /// that has the focus now.
    pub fn focus_with_ring(&mut self, key: Option<KeyId>) -> Option<KeyId> {
        let key = key.or_else(|| {
            let top = self.input.layers.last().map(|&(k, _)| k);
            self.input.focus_chain.iter().find(|f| top.is_none_or(|t| f.layer == t)).map(|f| f.key)
        });
        if key.is_some() {
            self.input.focus_visible = true;
            self.set_focus(key);
        }
        key
    }

    /// The widgets Tab moves through, in order (as of the last build).
    pub fn focus_chain(&self) -> impl Iterator<Item = KeyId> + '_ {
        self.input.focus_chain.iter().map(|f| f.key)
    }

    /// Clicks `key` as the activate keys would (an assistive technology's click): the next
    /// frame's build sees it.
    pub fn a11y_click(&mut self, key: KeyId) {
        self.push_input(InputEvent::Activate(key));
    }

    pub fn state(&self, key: KeyId) -> Option<&WidgetState> {
        self.store.get(key)
    }

    pub fn state_mut(&mut self, key: KeyId) -> Option<&mut WidgetState> {
        self.store.get_mut(key)
    }

    /// The key's last layout rect (absolute, pt).
    pub fn rect_of(&self, key: KeyId) -> Option<Rect> {
        self.store.get(key).map(|s| s.rect)
    }

    /// Where the widget at `key` was drawn last frame (window pt): its layout rect moved by the
    /// scroll views around it. This is the rect to anchor floating panels to; [`Ui::rect_of`]
    /// ignores scrolling.
    pub fn visual_rect_of(&self, key: KeyId) -> Option<Rect> {
        self.store.get(key).map(|s| s.visual_rect())
    }

    /// The key for a path like `"toolbar/nav/back"` (from the root).
    pub fn key_for(path: &str) -> KeyId {
        path.split('/').filter(|s| !s.is_empty()).fold(KeyId::ROOT, |k, seg| k.child(&seg))
    }

    /// The readable path of a key built in the last frame (`toolbar/nav/back`).
    pub fn key_path(&self, key: KeyId) -> Option<String> {
        let mut index = self.arena.nodes.iter().position(|n| n.key == key)? as u32;
        let mut parts = Vec::new();
        while index != NIL && index != 0 {
            let node = self.arena.node(index);
            parts.push(&self.arena.keys[node.key_seg.0 as usize..node.key_seg.1 as usize]);
            index = node.parent;
        }
        parts.reverse();
        Some(parts.join("/"))
    }

    /// Every key built in the last frame, as paths (tests, debugging).
    pub fn key_paths(&self) -> Vec<String> {
        self.arena.nodes.iter().skip(1).filter_map(|n| self.key_path(n.key)).collect()
    }

    // ---------------------------------------------------------------------------------------
    // Layout containers and basic content

    /// Children side by side (left to right).
    pub fn row(&mut self, key: impl IntoKey, children: impl FnOnce(&mut Ui<M>)) -> Builder<'_, M, Container> {
        let node = self.add_node(&key);
        self.style_mut(node).flex_direction = taffy::FlexDirection::Row;
        self.style_mut(node).align_items = taffy::AlignItems::CENTER;
        self.with_parent(node, children);
        Builder::new(self, node, Container)
    }

    /// Children stacked (top to bottom).
    pub fn column(
        &mut self,
        key: impl IntoKey,
        children: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, Container> {
        let node = self.add_node(&key);
        self.style_mut(node).flex_direction = taffy::FlexDirection::Column;
        self.with_parent(node, children);
        Builder::new(self, node, Container)
    }

    /// A row whose glass children merge into one another when they come close (like
    /// `GlassEffectContainer`; spacing `glass.container_spacing`). Glass outside one container
    /// never merges.
    pub fn glass_container(
        &mut self,
        key: impl IntoKey,
        children: impl FnOnce(&mut Ui<M>),
    ) -> Builder<'_, M, Container> {
        let node = self.add_node(&key);
        let spacing = self.theme.theme.glass.optics.container_spacing;
        self.node_mut(node).container = Some(spacing);
        self.style_mut(node).flex_direction = taffy::FlexDirection::Row;
        self.style_mut(node).align_items = taffy::AlignItems::CENTER;
        self.with_parent(node, children);
        Builder::new(self, node, Container)
    }

    /// A plain box: give it a size, a fill, glass, children, or `.on_click(..)`.
    pub fn element(&mut self, key: impl IntoKey) -> Builder<'_, M, Element> {
        let node = self.add_node(&key);
        Builder::new(self, node, Element)
    }

    /// Empty space that takes the free room.
    pub fn spacer(&mut self) -> Builder<'_, M, Element> {
        let node = self.add_auto_node("spacer");
        self.style_mut(node).flex_grow = 1.0;
        Builder::new(self, node, Element)
    }

    /// Text in the body style; `.text_role(..)`, `.secondary()`, `.emphasized()` change it.
    pub fn label(&mut self, text: &str) -> Builder<'_, M, Label> {
        let node = self.add_auto_node("label");
        let text = self.push_text(text);
        Builder::new(
            self,
            node,
            Label {
                text,
                role: TextRole::Body,
                color: ColorRole::Label,
                emphasized: false,
                align: crate::node::TextAlign::Start,
                ink: None,
            },
        )
    }

    /// An icon in the label colour, as tall as body text (`.icon_size(IconSize::Toolbar)`).
    pub fn icon(&mut self, icon: Icon) -> Builder<'_, M, IconWidget> {
        let node = self.add_auto_node("icon");
        Builder::new(
            self,
            node,
            IconWidget { icon, weight: Weight::Regular, size: IconSize::Body, color: ColorRole::Label },
        )
    }

    // ---------------------------------------------------------------------------------------
    // Building blocks for widgets (controls use these)

    /// The key of the node children are added to now.
    pub fn parent_key(&self) -> KeyId {
        self.arena.node(self.parent()).key
    }

    fn parent(&self) -> u32 {
        self.parents.last().copied().unwrap_or(0)
    }

    /// Adds a node named `key` under the current parent.
    pub fn add_node(&mut self, key: &impl IntoKey) -> NodeId {
        let parent = self.parent();
        let id = self.arena.node(parent).key.child(key);
        let start = self.arena.keys.len() as u32;
        key.write_key(&mut self.arena.keys);
        let end = self.arena.keys.len() as u32;
        self.add_node_with(id, (start, end), parent)
    }

    /// Adds a node with a made-up key (`kind#n` among its siblings).
    pub fn add_auto_node(&mut self, kind: &'static str) -> NodeId {
        let parent = self.parent();
        let n = {
            let p = self.arena.node_mut(parent);
            p.auto_count += 1;
            p.auto_count
        };
        self.add_node(&AutoKey { kind, n })
    }

    fn add_node_with(&mut self, key: KeyId, seg: (u32, u32), parent: u32) -> NodeId {
        let epoch = self.epoch;
        let mut key = key;
        let mut n = 0;
        loop {
            let (state, touch) = self.store.touch(key, epoch, false);
            if touch != Touch::Duplicate {
                // Set again by `.transition(..)` if the build still asks for one.
                state.transition = Transition::None;
                break;
            }
            if n == 0 {
                self.violations.push(Violation::DuplicateKey(key));
            }
            // Keep the duplicate apart so its state and layout do not clash.
            n += 1;
            key = key.child(&AutoKey { kind: "duplicate", n });
        }
        let index = self.arena.push(Node::new(key, seg, parent));
        NodeId(index)
    }

    /// Runs `f` with `node` as the parent of the nodes it adds.
    pub fn with_parent<R>(&mut self, node: NodeId, f: impl FnOnce(&mut Ui<M>) -> R) -> R {
        self.parents.push(node.0);
        let r = f(self);
        self.parents.pop();
        r
    }

    pub fn node_key(&self, node: NodeId) -> KeyId {
        self.arena.node(node.0).key
    }

    pub(crate) fn node(&self, node: NodeId) -> &Node {
        self.arena.node(node.0)
    }

    pub(crate) fn node_mut(&mut self, node: NodeId) -> &mut Node {
        self.arena.node_mut(node.0)
    }

    /// The node's layout style (flexbox).
    pub fn style_mut(&mut self, node: NodeId) -> &mut taffy::Style {
        &mut self.arena.node_mut(node.0).style
    }

    /// Adds something the node draws.
    pub fn paint(&mut self, node: NodeId, op: PaintOp) {
        self.arena.push_op(node.0, op);
    }

    /// Copies text into this build's text arena (for [`PaintOp::Text`]).
    pub fn push_text(&mut self, text: &str) -> (u32, u32) {
        let start = self.arena.text.len() as u32;
        self.arena.text.push_str(text);
        (start, self.arena.text.len() as u32)
    }

    /// Takes the input events queued for `key` (a builder does this when it finishes).
    pub fn take_events(&mut self, key: KeyId) -> Events {
        self.input.take_events(key).unwrap_or_default()
    }

    /// The widget state of `node` (it always exists while the node is built).
    pub fn node_state(&mut self, node: NodeId) -> &mut WidgetState {
        let key = self.arena.node(node.0).key;
        let epoch = self.epoch;
        self.store.touch(key, epoch, false).0
    }

    /// A spring value that survives rebuilds: starts at `target`, then follows it with the
    /// token's motion. Returns the current value.
    pub fn animated(&mut self, key: impl IntoKey, target: f32, token: MotionToken) -> f32 {
        let motion = self.theme.motion.resolve(token);
        self.animated_with(key, target, motion)
    }

    /// Like [`Self::animated`] with a motion of its own (a token's duration that has no
    /// [`MotionToken`]). Instant under Reduce Motion.
    pub fn animated_with(&mut self, key: impl IntoKey, target: f32, motion: Motion) -> f32 {
        let motion = if self.theme.motion.moves() { motion } else { Motion::Instant };
        self.animated_exact(key, target, motion)
    }

    /// Like [`Self::animated_with`], but `motion` runs as given, also under Reduce Motion (for
    /// the plain cross-fades that replace a zoom there).
    pub fn animated_exact(&mut self, key: impl IntoKey, target: f32, motion: Motion) -> f32 {
        let id = self.parent_key().child(&key);
        let epoch = self.epoch;
        let (state, touch) = self.store.touch(id, epoch, true);
        if touch == Touch::New {
            state.value.set(target);
        } else {
            state.value.animate_to(target, motion);
        }
        if state.value.is_animating() {
            self.animating = true;
        }
        state.value.value()
    }

    // ---------------------------------------------------------------------------------------
    // Frame internals

    /// Hover, press and focus targets from the input state.
    fn apply_input_targets(&mut self) {
        let motion = &self.theme.motion;
        let hover_in = motion.resolve(MotionToken::HoverIn);
        let hover_out = motion.resolve(MotionToken::HoverOut);
        let press_in = motion.resolve(MotionToken::PressIn);
        let press_out = motion.resolve(MotionToken::PressRelease);
        let pressed = self.input.press_inside();
        let focus = self.input.focus.filter(|_| self.input.focus_visible);
        let pointer = self.input.pointer;
        let time = self.time;
        let shine = &self.theme.theme.controls.hover_shine;
        let (shine_in, shine_out) = (Motion::linear(shine.fade_in), Motion::linear(shine.fade_out));
        // The light trails the pointer (it sticks to it with Reduce Motion).
        let fill = &self.theme.theme.controls.hover_fill;
        let (fill_in, fill_out) = (Motion::linear(fill.fade_in), Motion::linear(fill.fade_out));
        let follow = (motion.moves() && shine.follow > 0.0).then(|| Motion::spring(shine.follow, 0.0));
        for (key, state) in self.store.map.iter_mut() {
            let hovered = self.input.hover_chain.contains(key);
            state
                .hover
                .animate_to(if hovered { 1.0 } else { 0.0 }, if hovered { hover_in } else { hover_out });
            // The shine: where the pointer is while it is over the widget (also while pressed),
            // fading out where it left.
            if hovered && let Some(p) = pointer {
                let p = glam::Vec2::from(p);
                match follow {
                    Some(m) if state.shine.value() > 0.0 => state.shine_at.animate_to(p, m),
                    _ => state.shine_at.set(p),
                }
            }
            state
                .shine
                .animate_to(if hovered { 1.0 } else { 0.0 }, if hovered { shine_in } else { shine_out });
            state.fill.animate_to(if hovered { 1.0 } else { 0.0 }, if hovered { fill_in } else { fill_out });
            match (hovered, state.hover_since) {
                (true, None) => state.hover_since = Some(time),
                (false, Some(_)) => state.hover_since = None,
                _ => {}
            }
            let down = pressed == Some(*key);
            if down
                && !state.is_pressed()
                && let Some(p) = pointer
            {
                state.press_point = p;
            }
            state.press.animate_to(if down { 1.0 } else { 0.0 }, if down { press_in } else { press_out });
            let focused = focus == Some(*key);
            state
                .focus
                .animate_to(if focused { 1.0 } else { 0.0 }, if focused { hover_in } else { hover_out });
        }
    }

    fn collect_focus(&mut self) {
        let chain = &mut self.input.focus_chain;
        let layers = &mut self.input.layers;
        chain.clear();
        layers.clear();
        for node in &self.arena.nodes {
            if node.dismissable {
                layers.push((node.key, node.light_dismiss));
            }
            if !node.enabled || !node.sense.contains(crate::node::Sense::FOCUS) {
                continue;
            }
            let mut layer = KeyId::NONE;
            let mut p = node.parent;
            while p != NIL {
                let parent = self.arena.node(p);
                if parent.dismissable {
                    layer = parent.key;
                    break;
                }
                p = parent.parent;
            }
            chain.push(FocusEntry {
                key: node.key,
                layer,
                clickable: node.sense.contains(crate::node::Sense::CLICK)
                    && !node.sense.contains(crate::node::Sense::TEXT),
            });
        }
        if let Some(focus) = self.input.focus
            && !chain.iter().any(|f| f.key == focus)
        {
            self.input.focus = None;
        }
        // A popover, menu or sheet over the window takes the keyboard from what is outside it.
        if let Some(focus) = self.input.focus
            && let Some(&(top, _)) = self.input.layers.last()
            && self.input.focus_chain.iter().any(|f| f.key == focus && f.layer != top)
        {
            self.input.set_focus(None);
        }
    }

    /// Keys not built this frame: exit transitions start, the rest is dropped.
    fn sweep(&mut self) {
        let epoch = self.epoch;
        let mut leaving = std::mem::take(&mut self.scratch_keys);
        leaving.clear();
        for (key, state) in &self.store.map {
            if state.epoch != epoch
                && state.ghost.is_none()
                && !state.value_only
                && state.transition != Transition::None
            {
                leaving.push(*key);
            }
        }
        // Ghosts: only the outermost leaving key of a subtree.
        for i in 0..leaving.len() {
            let key = leaving[i];
            let prev = &self.prev;
            let inside_other = leaving.iter().any(|&other| {
                other != key
                    && prev
                        .owners
                        .iter()
                        .any(|o| o.key == key && o.parent != NIL && prev.owned_by(o.parent, other))
            });
            // A split cell slides back into its neighbour: not when that went too (the whole
            // group left).
            let orphan = match self.store.map.get(&key).map(|s| s.transition) {
                Some(Transition::Split { from }) => {
                    self.store.map.get(&from).is_none_or(|f| f.epoch != epoch)
                }
                _ => false,
            };
            let Some(state) = self.store.map.get_mut(&key) else { continue };
            if inside_other || orphan {
                state.transition = Transition::None;
                continue;
            }
            let ghost = Ghost::capture(&self.prev, key, state.transition);
            let motion = self.theme.motion.resolve(state.transition.exit_motion());
            state.presence.animate_to(0.0, motion);
            state.ghost = Some(Box::new(ghost));
            if let Some(id) = state.taffy.take() {
                self.layout.remove(id);
            }
        }
        leaving.clear();
        for (key, state) in &self.store.map {
            if state.epoch == epoch {
                continue;
            }
            let done = match &state.ghost {
                Some(_) => !state.presence.is_animating() && state.presence.value() <= 0.0,
                None => true,
            };
            if done {
                leaving.push(*key);
            }
        }
        for key in &leaving {
            if let Some(state) = self.store.map.remove(key)
                && let Some(id) = state.taffy
            {
                self.layout.remove(id);
            }
        }
        leaving.clear();
        self.scratch_keys = leaving;
    }

    fn report_violations(&mut self) {
        if self.violations.is_empty() {
            return;
        }
        let mut text = String::new();
        for v in &self.violations {
            let (what, key) = match v {
                Violation::GlassInGlass(k) => ("glass inside glass", *k),
                Violation::DuplicateKey(k) => ("duplicate key", *k),
            };
            let path = self.key_path(key).unwrap_or_else(|| format!("{key:?}"));
            let _ = write!(text, "{what}: {path}; ");
        }
        tracing::warn!("axion-kit rule broken: {text}");
        assert!(!self.strict, "axion-kit rule broken: {text}");
    }

    /// Records the transition of a node for its exit (builders call this when they set one).
    pub(crate) fn set_transition(&mut self, node: NodeId, transition: Transition) {
        let key = self.arena.node(node.0).key;
        self.arena.node_mut(node.0).transition = transition;
        let enter = self.theme.motion.resolve(transition.enter_motion());
        let epoch = self.epoch;
        let (state, _) = self.store.touch(key, epoch, false);
        let fresh = state.born == epoch;
        state.transition = transition;
        if transition == Transition::None {
            state.presence.set(1.0);
        } else if fresh {
            state.presence.set(0.0);
            state.presence.animate_to(1.0, enter);
        } else {
            state.presence.animate_to(1.0, enter);
        }
    }

    pub(crate) fn motion(&self, token: MotionToken) -> Motion {
        self.theme.motion.resolve(token)
    }

    pub(crate) fn mark_animating(&mut self) {
        self.animating = true;
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use super::*;
    use crate::draw::Prim;
    use crate::input::{Drag, PointerButton};
    use crate::node::Sense;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Msg {
        A,
        B,
        Close,
        Long,
    }

    fn ui() -> Ui<Msg> {
        Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light))
    }

    fn info(time: f32) -> FrameInfo {
        FrameInfo { viewport: [800.0, 600.0], scale: 2.0, time }
    }

    #[test]
    fn memos_and_edit_sessions_belong_to_their_ui() {
        #[derive(Default)]
        struct Count(u32);
        let (mut a, mut b) = (ui(), ui());
        a.memo::<Count>().0 = 3;
        assert_eq!(b.memo_ref::<Count>().map(|c| c.0), None);
        assert_eq!(b.memo::<Count>().0, 0);
        // The memo travels with the `Ui` through a build with its own messages.
        let ((), _) = a.with_own_messages::<(), _>(|inner| assert_eq!(inner.memo::<Count>().0, 3));
        assert_eq!(a.memo_ref::<Count>().map(|c| c.0), Some(3));
        let key = Ui::<Msg>::key_for("page/name");
        crate::controls::editor::set_text_selecting(&mut a, key, "hello", 0..5);
        assert_eq!(crate::controls::editor::selection_of(&a, key), Some((5, Some(0))));
        assert_eq!(crate::controls::editor::selection_of(&b, key), None);
    }

    fn key(path: &str) -> KeyId {
        Ui::<Msg>::key_for(path)
    }

    fn chord(s: &str) -> Chord {
        s.parse().expect("chord")
    }

    fn click_at(ui: &mut Ui<Msg>, p: [f32; 2]) {
        ui.push_input(InputEvent::PointerMoved(p));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
    }

    fn messages(ui: &mut Ui<Msg>) -> Vec<Msg> {
        ui.drain_messages().collect()
    }

    /// 601 nodes: glass groups, fills, labels, spacers.
    fn big(ui: &mut Ui<Msg>) {
        ui.column("rows", |ui| {
            for r in 0..30u32 {
                ui.row(("row", r), |ui| {
                    ui.glass_container("glass", |ui| {
                        for c in 0..4u32 {
                            ui.element(("g", c))
                                .width(20.0)
                                .height(20.0)
                                .capsule()
                                .glass(Level::CHROME)
                                .on_click(Msg::A);
                        }
                    });
                    for c in 0..12u32 {
                        ui.element(("cell", c)).width(10.0).height(10.0).fill(ColorRole::Fill1);
                    }
                    ui.label("Row title").secondary();
                    ui.spacer();
                })
                .gap(4.0);
            }
        });
    }

    #[test]
    fn steady_state_rebuild_allocates_nothing() {
        let mut ui = ui();
        ui.frame(info(0.0), big);
        assert_eq!(ui.arena.nodes.len(), 602, "root + 601");
        ui.frame(info(0.016), big);
        ui.frame(info(0.033), big);
        let computed = ui.layout.computed;
        let (prims, allocations) = crate::alloc_count::count(|| ui.frame(info(0.05), big).prims().count());
        assert_eq!(allocations, 0, "a steady-state frame must not allocate");
        assert_eq!(prims, 390, "360 fills and 30 labels");
        assert_eq!(ui.layout.computed, computed, "nothing changed: no layout pass");
        assert_eq!(ui.draw_list().layer(Level::CHROME).glass.shapes.len(), 120);
        assert_eq!(ui.draw_list().layer(Level::CHROME).glass.containers.len(), 30);
        assert!(!ui.draw_list().changed());
        assert!(!ui.wants_frame(0.06), "idle: no frames");
    }

    /// Plan §8: build + layout + diff of ≈ 600 nodes within 1 ms. Run with
    /// `cargo test --release -p axion-kit -- --nocapture bench`.
    #[test]
    #[cfg_attr(debug_assertions, ignore = "benchmark: release builds only")]
    fn bench_six_hundred_node_rebuild() {
        use std::io::Write;
        use std::time::{Duration, Instant};

        let mut ui = ui();
        let mut best = Duration::MAX;
        for i in 0..50 {
            let start = Instant::now();
            ui.frame(info(i as f32 / 120.0), big);
            best = best.min(start.elapsed());
        }
        let _ = writeln!(std::io::stdout(), "601-node steady rebuild: {best:?}");
        assert!(best < Duration::from_millis(1), "{best:?}");
    }

    fn pair(ui: &mut Ui<Msg>, a_first: bool) {
        ui.row("bar", |ui| {
            let a = |ui: &mut Ui<Msg>| {
                ui.element("a").width(100.0).height(40.0).on_click(Msg::A);
            };
            let b = |ui: &mut Ui<Msg>| {
                ui.element("b").width(100.0).height(40.0).on_click(Msg::B);
            };
            if a_first {
                a(ui);
                b(ui);
            } else {
                b(ui);
                a(ui);
            }
        })
        .sense(Sense::HOVER);
    }

    fn hovered(ui: &Ui<Msg>, path: &str) -> bool {
        ui.state(key(path)).is_some_and(WidgetState::is_hovered)
    }

    #[test]
    fn hover_and_press_follow_the_layout() {
        let mut ui = ui();
        ui.frame(info(0.0), |ui| pair(ui, true));
        assert_eq!(ui.rect_of(key("bar/a")).map(|r| r.x), Some(0.0));
        ui.push_input(InputEvent::PointerMoved([50.0, 20.0]));
        ui.frame(info(0.1), |ui| pair(ui, true));
        assert!(hovered(&ui, "bar/a"));
        assert!(hovered(&ui, "bar"), "hover reaches the ancestors");

        // B moves under the pointer: this frame's layout shows it, so another frame is due.
        ui.frame(info(0.2), |ui| pair(ui, false));
        assert!(ui.wants_frame(0.2));
        ui.frame(info(0.3), |ui| pair(ui, false));
        assert!(hovered(&ui, "bar/b"));
        assert!(!hovered(&ui, "bar/a"));

        click_at(&mut ui, [50.0, 20.0]);
        ui.frame(info(0.4), |ui| pair(ui, false));
        assert_eq!(messages(&mut ui), [Msg::B]);
        click_at(&mut ui, [150.0, 20.0]);
        ui.frame(info(0.5), |ui| pair(ui, false));
        assert_eq!(messages(&mut ui), [Msg::A]);
    }

    #[test]
    fn press_shows_only_inside_and_a_drag_off_cancels_the_click() {
        let mut ui = ui();
        ui.frame(info(0.0), |ui| pair(ui, true));
        ui.push_input(InputEvent::PointerMoved([50.0, 20.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(0.1), |ui| pair(ui, true));
        assert!(ui.state(key("bar/a")).is_some_and(WidgetState::is_pressed));
        ui.push_input(InputEvent::PointerMoved([150.0, 20.0]));
        ui.frame(info(0.2), |ui| pair(ui, true));
        assert!(!ui.state(key("bar/a")).is_some_and(WidgetState::is_pressed));
        assert!(!hovered(&ui, "bar/b"), "no hover elsewhere while pressing");
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.3), |ui| pair(ui, true));
        assert!(messages(&mut ui).is_empty());
    }

    fn focus_screen(ui: &mut Ui<Msg>, open: bool) {
        ui.row("bar", |ui| {
            ui.element("one").width(50.0).height(20.0).on_click(Msg::A);
            ui.element("two").width(50.0).height(20.0).on_click(Msg::B);
            if open {
                ui.column("popover", |ui| {
                    ui.element("p1").width(50.0).height(20.0).on_click(Msg::A);
                    ui.element("p2").width(50.0).height(20.0).on_click(Msg::A);
                })
                .at([10.0, 100.0])
                .glass(Level::FLOATING)
                .on_dismiss(Msg::Close);
            }
        });
    }

    fn press(ui: &mut Ui<Msg>, chord_name: &str, open: bool, time: f32) {
        ui.push_input(InputEvent::Key { chord: chord(chord_name), pressed: true });
        ui.frame(info(time), |ui| focus_screen(ui, open));
    }

    #[test]
    fn tab_moves_focus_and_space_activates() {
        let mut ui = ui();
        ui.frame(info(0.0), |ui| focus_screen(ui, false));
        press(&mut ui, "Tab", false, 0.1);
        assert_eq!(ui.focused(), Some(key("bar/one")));
        assert!(ui.focus_visible());
        press(&mut ui, "Tab", false, 0.2);
        assert_eq!(ui.focused(), Some(key("bar/two")));
        press(&mut ui, "Tab", false, 0.3);
        assert_eq!(ui.focused(), Some(key("bar/one")), "wraps");
        press(&mut ui, "Shift+Tab", false, 0.4);
        assert_eq!(ui.focused(), Some(key("bar/two")));

        // The ring fades in, in the accent colour.
        ui.frame(info(0.8), |ui| focus_screen(ui, false));
        let accent = ui.theme().color(ColorRole::Accent);
        let ring = ui
            .draw_list()
            .prims()
            .any(|p| matches!(p, Prim::Stroke { color, .. } if color[..3] == accent[..3]));
        assert!(ring, "focus ring drawn");

        press(&mut ui, "Space", false, 0.9);
        assert_eq!(messages(&mut ui), [Msg::B]);
        // A click hides the ring and focuses what was clicked.
        click_at(&mut ui, [25.0, 10.0]);
        ui.frame(info(1.0), |ui| focus_screen(ui, false));
        assert_eq!(ui.focused(), Some(key("bar/one")));
        assert!(!ui.focus_visible());
        assert_eq!(messages(&mut ui), [Msg::A]);
        // Esc without a layer clears focus; keys nobody used go to the app.
        press(&mut ui, "Escape", false, 1.1);
        assert_eq!(ui.focused(), None);
        let _ = ui.drain_unhandled_keys().count();
        press(&mut ui, "Ctrl+T", false, 1.2);
        assert_eq!(ui.drain_unhandled_keys().collect::<Vec<_>>(), [chord("Ctrl+T")]);
    }

    #[test]
    fn esc_closes_the_topmost_layer_and_tab_stays_inside_it() {
        let mut ui = ui();
        ui.frame(info(0.0), |ui| focus_screen(ui, true));
        press(&mut ui, "Tab", true, 0.1);
        assert_eq!(ui.focused(), Some(key("bar/popover/p1")));
        press(&mut ui, "Tab", true, 0.2);
        assert_eq!(ui.focused(), Some(key("bar/popover/p2")));
        press(&mut ui, "Tab", true, 0.3);
        assert_eq!(ui.focused(), Some(key("bar/popover/p1")), "trapped in the popover");
        press(&mut ui, "Escape", true, 0.4);
        assert_eq!(messages(&mut ui), [Msg::Close]);
        ui.frame(info(0.5), |ui| focus_screen(ui, false));
        assert_eq!(ui.focused(), None, "focus left with the popover");
        assert!(ui.state(key("bar/popover")).is_none());
    }

    #[test]
    fn floating_layers_lay_out_on_their_own_and_win_hit_tests() {
        let mut ui = ui();
        ui.frame(info(0.0), |ui| focus_screen(ui, true));
        let popover = ui.rect_of(key("bar/popover")).expect("rect");
        assert_eq!((popover.x, popover.y, popover.w, popover.h), (10.0, 100.0, 50.0, 40.0));
        assert_eq!(ui.rect_of(key("bar/popover/p2")).map(|r| r.y), Some(120.0));
        assert_eq!(ui.draw_list().layer(Level::FLOATING).glass.shapes.len(), 1);
        click_at(&mut ui, [20.0, 105.0]);
        ui.frame(info(0.1), |ui| focus_screen(ui, true));
        assert_eq!(messages(&mut ui), [Msg::A]);
    }

    #[test]
    fn glass_inside_glass_is_refused() {
        let mut ui = ui();
        ui.set_strict(false);
        ui.frame(info(0.0), |ui| {
            ui.element("outer").width(100.0).height(40.0).glass(Level::CHROME).children(|ui| {
                ui.element("inner").width(20.0).height(20.0).glass(Level::CHROME);
                // A popover over chrome glass is fine.
                ui.element("menu").width(20.0).height(20.0).at([0.0, 50.0]).glass(Level::FLOATING);
            });
        });
        assert_eq!(ui.violations(), [Violation::GlassInGlass(key("outer/inner"))]);
        assert_eq!(ui.draw_list().layer(Level::CHROME).glass.shapes.len(), 1);
        assert_eq!(ui.draw_list().layer(Level::FLOATING).glass.shapes.len(), 1);
    }

    #[test]
    #[should_panic(expected = "glass inside glass: a/b")]
    fn glass_inside_glass_panics_when_strict() {
        let mut ui = ui();
        ui.set_strict(true);
        ui.frame(info(0.0), |ui| {
            ui.element("a").glass(Level::CHROME).children(|ui| {
                ui.element("b").glass(Level::CHROME);
            });
        });
    }

    #[test]
    fn duplicate_keys_are_reported() {
        let mut ui = ui();
        ui.set_strict(false);
        ui.frame(info(0.0), |ui| {
            ui.element("x");
            ui.element("x");
        });
        assert_eq!(ui.violations(), [Violation::DuplicateKey(key("x"))]);
    }

    #[test]
    fn flat_mode_draws_fills_instead_of_glass() {
        let mut config = Config::default();
        config.glass.style = axion_config::GlassStyle::Flat;
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Dark));
        ui.frame(info(0.0), |ui| {
            ui.glass_container("group", |ui| {
                ui.element("a").width(36.0).height(36.0).capsule().glass(Level::CHROME);
                ui.element("b").width(36.0).height(36.0).capsule().glass(Level::CHROME);
            });
        });
        let list = ui.draw_list();
        assert_eq!(list.glass_style, axion_glass::Style::Flat);
        assert!(list.layers().iter().all(|l| l.glass.is_empty()));
        assert_eq!(list.layer(Level::CHROME).prims.len(), 2);
    }

    #[test]
    fn glass_in_one_container_shares_it_and_others_do_not() {
        let mut ui = ui();
        ui.frame(info(0.0), |ui| {
            ui.glass_container("nav", |ui| {
                ui.element("back").width(36.0).height(36.0).capsule().glass(Level::CHROME);
                ui.element("fwd").width(36.0).height(36.0).capsule().glass(Level::CHROME);
            });
            ui.element("share").width(36.0).height(36.0).capsule().glass(Level::CHROME);
        });
        let scene = &ui.draw_list().layer(Level::CHROME).glass;
        assert_eq!(scene.containers.len(), 2);
        assert_eq!(scene.shapes[0].container, scene.shapes[1].container);
        assert_ne!(scene.shapes[0].container, scene.shapes[2].container);
        assert_eq!(scene.containers[scene.shapes[2].container].spacing, 0.0);
        // Physical pixels at scale 2.
        assert_eq!(scene.shapes[1].rect.x, 72.0);
        assert_eq!(scene.shapes[1].rect.w, 72.0);
    }

    #[test]
    fn clicked_and_bindings() {
        let mut ui = ui();
        let mut on = false;
        let screen = |ui: &mut Ui<Msg>, on: &mut bool| {
            if ui.element("toggle").width(40.0).height(20.0).sense(Sense::CLICK).clicked() {
                *on = !*on;
                ui.mark_changed();
            }
        };
        ui.frame(info(0.0), |ui| screen(ui, &mut on));
        click_at(&mut ui, [10.0, 10.0]);
        ui.frame(info(0.1), |ui| screen(ui, &mut on));
        assert!(on);
        assert!(ui.take_changed());
        assert!(!ui.take_changed());
    }

    #[test]
    fn long_press_fires_from_a_timer_and_skips_the_click() {
        let mut ui = ui();
        let screen = |ui: &mut Ui<Msg>| {
            ui.element("back").width(40.0).height(20.0).on_click(Msg::A).on_long_press(Msg::Long);
        };
        ui.frame(info(0.0), screen);
        ui.push_input(InputEvent::PointerMoved([10.0, 10.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.frame(info(0.1), screen);
        let wake = ui.next_wake().expect("timer");
        assert!((wake - 0.6).abs() < 1e-4);
        assert!(ui.wants_frame(wake));
        ui.frame(info(wake), screen);
        assert_eq!(messages(&mut ui), [Msg::Long]);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(wake + 0.1), screen);
        assert!(messages(&mut ui).is_empty());
    }

    #[test]
    fn drags_report_movement() {
        let mut ui = ui();
        let mut last: Option<Drag> = None;
        let screen = |ui: &mut Ui<Msg>, last: &mut Option<Drag>| {
            let r = ui.element("knob").width(40.0).height(20.0).sense(Sense::DRAG).response();
            if r.drag().is_some() {
                *last = r.drag();
            }
        };
        ui.frame(info(0.0), |ui| screen(ui, &mut last));
        ui.push_input(InputEvent::PointerMoved([10.0, 10.0]));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerMoved([30.0, 12.0]));
        ui.frame(info(0.1), |ui| screen(ui, &mut last));
        let drag = last.expect("drag");
        assert!(drag.active && !drag.released);
        assert_eq!(drag.delta, [20.0, 2.0]);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.2), |ui| screen(ui, &mut last));
        assert!(last.is_some_and(|d| d.released));
    }

    fn toast(ui: &mut Ui<Msg>, show: bool) {
        if show {
            ui.element("toast").width(100.0).height(30.0).fill(ColorRole::Fill1).transition(Transition::Fade);
        }
    }

    fn alpha(ui: &Ui<Msg>) -> Option<f32> {
        ui.draw_list().prims().find_map(|p| match p {
            Prim::Rect { color, .. } => Some(color[3]),
            _ => None,
        })
    }

    #[test]
    fn transitions_fade_in_and_leave_a_ghost() {
        let mut ui = ui();
        ui.frame(info(0.0), |ui| toast(ui, true));
        assert_eq!(alpha(&ui), Some(0.0), "starts invisible");
        assert!(ui.wants_frame(0.0));
        ui.frame(info(0.05), |ui| toast(ui, true));
        assert!(alpha(&ui).is_some_and(|a| a > 0.0));
        ui.frame(info(1.0), |ui| toast(ui, true));
        let full = alpha(&ui).expect("drawn");
        assert!(full > 0.05);

        // Gone from the build: drawn from its copy while fading out.
        ui.frame(info(1.01), |ui| toast(ui, false));
        assert!(alpha(&ui).is_some_and(|a| a > 0.0 && a <= full));
        assert!(ui.state(key("toast")).is_some());
        ui.frame(info(1.1), |ui| toast(ui, false));
        ui.frame(info(2.0), |ui| toast(ui, false));
        ui.frame(info(2.1), |ui| toast(ui, false));
        assert!(ui.state(key("toast")).is_none());
        assert_eq!(alpha(&ui), None);
        assert!(!ui.wants_frame(2.2));

        // Coming back mid-exit carries on from where it was.
        ui.frame(info(3.0), |ui| toast(ui, true));
        ui.frame(info(4.0), |ui| toast(ui, true));
        ui.frame(info(4.01), |ui| toast(ui, false));
        ui.frame(info(4.05), |ui| toast(ui, false));
        ui.frame(info(4.06), |ui| toast(ui, true));
        assert!(alpha(&ui).is_some_and(|a| a > 0.0), "back without restarting at 0");
    }

    #[test]
    fn keys_and_paths() {
        let mut ui = ui();
        ui.frame(info(0.0), |ui| {
            ui.row("toolbar", |ui| {
                ui.row("nav", |ui| {
                    ui.element("back");
                    ui.element(("tab", 7u32));
                    ui.label("hi");
                });
            });
        });
        assert_eq!(ui.key_path(key("toolbar/nav/back")).as_deref(), Some("toolbar/nav/back"));
        assert_eq!(
            ui.key_paths(),
            ["toolbar", "toolbar/nav", "toolbar/nav/back", "toolbar/nav/tab-7", "toolbar/nav/label#1"]
        );
    }

    #[test]
    fn animated_values_start_at_the_target_then_spring() {
        let mut ui = ui();
        let mut value = 0.0;
        ui.frame(info(0.0), |ui| value = ui.animated("w", 10.0, MotionToken::Layout));
        assert_eq!(value, 10.0);
        ui.frame(info(0.1), |ui| value = ui.animated("w", 20.0, MotionToken::Layout));
        assert_eq!(value, 10.0);
        assert!(ui.wants_frame(0.11));
        ui.frame(info(0.2), |ui| value = ui.animated("w", 20.0, MotionToken::Layout));
        assert!(value > 10.0 && value < 20.0, "{value}");
    }

    #[test]
    fn labels_measure_and_relayout_when_text_changes() {
        let mut ui = ui();
        let screen = |ui: &mut Ui<Msg>, text: &str| {
            ui.row("r", |ui| {
                ui.label(text);
            });
        };
        ui.frame(info(0.0), |ui| screen(ui, "abc"));
        let short = ui.rect_of(key("r/label#1")).expect("rect").w;
        ui.frame(info(0.1), |ui| screen(ui, "abcdef"));
        let long = ui.rect_of(key("r/label#1")).expect("rect").w;
        assert!(short > 0.0 && (long - 2.0 * short).abs() < 1e-3, "{short} {long}");
        let (text, size) = ui
            .draw_list()
            .prims()
            .find_map(|p| match p {
                Prim::Text { text, size, .. } => Some((*text, *size)),
                _ => None,
            })
            .expect("text prim");
        assert_eq!(ui.draw_list().text(text), "abcdef");
        assert_eq!(size, ui.theme().text_style(TextRole::Body).size * 2.0);
    }

    #[test]
    fn click_bounce_springs_glass() {
        // On by default (`controls.buttons.click_bounce`).
        let config = axion_config::Config::default();
        assert!(config.controls.buttons.click_bounce);
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let screen = |ui: &mut Ui<Msg>| {
            ui.element("b").width(40.0).height(40.0).capsule().glass(Level::CHROME).bounce().on_click(Msg::A);
        };
        ui.frame(info(0.0), screen);
        click_at(&mut ui, [20.0, 20.0]);
        ui.frame(info(0.1), screen);
        assert!(ui.wants_frame(0.11));
        ui.frame(info(0.15), screen);
        let w = ui.draw_list().layer(Level::CHROME).glass.shapes[0].rect.w;
        assert!(w > 80.0, "{w}");
    }

    fn glass_label(ui: &mut Ui<Msg>) {
        ui.glass_container("bar", |ui| {
            ui.element("a").width(80.0).height(36.0).capsule().glass(Level::CHROME).children(|ui| {
                ui.label("A");
            });
            ui.element("go")
                .width(80.0)
                .height(36.0)
                .capsule()
                .glass(Level::CHROME)
                .glass_tint(ColorRole::Accent)
                .children(|ui| {
                    ui.label("Go").color(ColorRole::OnAccent);
                });
        });
        ui.label("outside");
    }

    fn text_colors(list: &DrawList) -> Vec<(String, [f32; 4])> {
        list.prims()
            .filter_map(|p| match p {
                Prim::Text { text, color, .. } => Some((list.text(*text).to_owned(), *color)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn content_on_flipped_glass_takes_that_faces_colours() {
        let config = Config::default();
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Dark));
        let light = KitTheme::from_config(&config, Scheme::Light);
        let dark_label = ui.theme().color(ColorRole::Label);
        let on_accent = ui.theme().color(ColorRole::OnAccent);
        let colour = |ui: &Ui<Msg>, name: &str| {
            text_colors(ui.draw_list()).into_iter().find(|(t, _)| t == name).map(|(_, c)| c)
        };
        ui.frame(info(0.0), glass_label);
        assert_eq!(colour(&ui, "A"), Some(dark_label), "before the probe: the appearance");

        // The glass turned light (bright content under it).
        assert!(ui.sync_glass_faces(|k| (k == key("bar")).then_some(true)));
        assert!(ui.wants_frame(0.1));
        ui.frame(info(0.1), glass_label);
        assert_eq!(colour(&ui, "A"), Some(light.color(ColorRole::Label)));
        assert_eq!(colour(&ui, "Go"), Some(on_accent), "on-accent never flips");
        assert_eq!(colour(&ui, "outside"), Some(dark_label), "off the glass: the appearance");
        assert!(ui.draw_list().layer(Level::CHROME).changed);
        assert!(!ui.sync_glass_faces(|_| Some(true)), "unchanged");
        // A missing probe result keeps the face; turning back restores the colours.
        assert!(!ui.sync_glass_faces(|_| None));
        assert!(ui.sync_glass_faces(|_| Some(false)));
        ui.frame(info(0.2), glass_label);
        assert_eq!(colour(&ui, "A"), Some(dark_label));
    }

    #[test]
    fn glass_appearance_ignores_the_backdrop_flip() {
        let config = Config::default();
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Dark));
        let dark_label = ui.theme().color(ColorRole::Label);
        let build = |ui: &mut Ui<Msg>| {
            ui.element("a")
                .width(80.0)
                .height(36.0)
                .capsule()
                .glass(Level::CHROME)
                .glass_appearance()
                .children(|ui| {
                    ui.label("A");
                });
        };
        ui.frame(info(0.0), build);
        ui.sync_glass_faces(|_| Some(true));
        ui.frame(info(0.1), build);
        let c = text_colors(ui.draw_list()).into_iter().find(|(t, _)| t == "A").map(|(_, c)| c);
        assert_eq!(c, Some(dark_label), "a light backdrop does not turn the label dark");
    }

    #[test]
    fn flat_mode_keeps_the_tint_of_prominent_glass() {
        let mut config = Config::default();
        config.glass.style = axion_config::GlassStyle::Flat;
        let mut ui: Ui<Msg> = Ui::new(KitTheme::from_config(&config, Scheme::Light));
        ui.frame(info(0.0), glass_label);
        let accent = ui.theme().color(ColorRole::Accent);
        let plain = ui.theme().color(ColorRole::Fill2);
        let fills: Vec<[f32; 4]> = ui
            .draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Rect { color, .. } => Some(*color),
                _ => None,
            })
            .collect();
        assert_eq!(fills.len(), 2);
        // Opaque: the translucent fill role over the window background.
        let window = ui.theme().color(ColorRole::WindowBackground);
        for i in 0..3 {
            let want = window[i] + (plain[i] - window[i]) * plain[3];
            assert!((fills[0][i] - want).abs() < 1e-5, "{:?}", fills[0]);
        }
        assert!((fills[0][3] - 1.0).abs() < 1e-5);
        for (got, want) in fills[1].iter().zip([accent[0], accent[1], accent[2], 1.0]) {
            assert!((got - want).abs() < 1e-5, "{:?}", fills[1]);
        }
    }

    #[test]
    fn a_press_outside_a_light_dismiss_layer_closes_it_and_does_nothing_else() {
        fn screen(ui: &mut Ui<Msg>) {
            ui.element("under").width(100.0).height(40.0).on_click(Msg::A);
            ui.column("menu", |ui| {
                ui.element("item").width(100.0).height(20.0).on_click(Msg::B);
            })
            .at([200.0, 0.0])
            .light_dismiss()
            .on_dismiss(Msg::Close);
        }
        let mut ui = ui();
        ui.frame(info(0.0), screen);
        click_at(&mut ui, [250.0, 10.0]);
        ui.frame(info(0.1), screen);
        assert_eq!(messages(&mut ui), [Msg::B], "inside");
        click_at(&mut ui, [50.0, 10.0]);
        ui.frame(info(0.2), screen);
        assert_eq!(messages(&mut ui), [Msg::Close], "outside: closed, the button not clicked");
    }

    #[test]
    fn text_inputs_get_space_and_enter_as_keys() {
        let mut ui = ui();
        let mut seen = Vec::new();
        let mut run = |ui: &mut Ui<Msg>, time: f32| {
            ui.frame(info(time), |ui| {
                let r = ui.element("field").width(100.0).height(20.0).sense(Sense::TEXT).response();
                seen.extend(r.events.keys.iter().cloned());
                assert!(!r.clicked() || !r.events.activated);
                for k in &r.events.keys {
                    ui.consume_key(k);
                }
            });
        };
        run(&mut ui, 0.0);
        ui.push_input(InputEvent::Key { chord: chord("Tab"), pressed: true });
        run(&mut ui, 0.1);
        ui.push_input(InputEvent::Key { chord: chord("Enter"), pressed: true });
        run(&mut ui, 0.2);
        assert_eq!(seen, [chord("Enter")]);
        assert_eq!(ui.drain_unhandled_keys().count(), 0, "consumed");
    }
}

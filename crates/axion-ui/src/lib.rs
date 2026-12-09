//! Axion's retained UI: a tree of widgets laid out with taffy (flexbox), drawn as Liquid Glass,
//! shapes, text and icons through the compositor.
//!
//! The app builds the tree once and updates it in place (`set_text`, `set_visible`, …).
//! Input goes through [`Ui::handle`], which hit-tests, tracks hover/press/focus and edits
//! text fields, and reports [`UiEvent`]s. Layout is in logical pixels; painting converts to
//! physical pixels with the window's scale factor.

mod cover;
mod editor;
mod knob;
mod theme;
mod widget;

use std::cell::{Cell, RefCell, RefMut};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use axion_compositor::axion_liquid::{Animated, Spring as KitSpring};
use axion_compositor::glyphon::{self, FontSystem};
use axion_compositor::{Blend, Content, GlassRole, GlassShape, IconDraw, ImageDraw, Layer, Quad, Rect};
use axion_config::{Key, Modifiers};
use axion_physics::Spring;
use glam::{Mat2, Vec2};
pub use taffy;
use taffy::prelude::*;

use cover::{Covers, LivePopup};
pub use editor::Editor;
use knob::Knob;
pub use theme::{FLAT_BORDER, FlatPaint, GlassLevel, Paint, TextStyle, Theme};
pub use widget::{
    ActionId, Align, Background, Backing, CAPSULE, Fillet, FlatRole, MergeGroup, Popup, Shadow, Tooltip,
    Widget, WidgetKind,
};
use widget::{break_lines, caret_x, index_at, layout_wrapped, measure, new_buffer, set_buffer_text};

const CARET_BLINK: Duration = Duration::from_millis(530);
const CARET_WIDTH: f32 = 1.5;
/// Feedback fills over buttons, as a fraction of the label colour.
const HOVER_ALPHA: f32 = 0.07;
const PRESS_ALPHA: f32 = 0.13;
const DISABLED_ALPHA: f32 = 0.4;
/// Toggle track size and slider knob diameter (logical px), as on iOS.
/// iPadOS 26 switch: track, and the pill knob inside it (logical px).
const TOGGLE_SIZE: Vec2 = Vec2::new(63.0, 28.0);
const TOGGLE_INSET: f32 = 2.5;
/// Switches are green when on, whatever the accent (system convention).
const SWITCH_ON: [f32; 4] = [0.204, 0.780, 0.349, 1.0];
const TOGGLE_KNOB_ASPECT: f32 = 1.55;
/// A held knob's lens, relative to the knob (width, height).
const LENS_GROWTH: Vec2 = Vec2::new(1.5, 1.5);
/// A moving lens stretches up to this many times `glass.squash`.
const LENS_SQUASH_RATIO: f32 = 1.75;
const SLIDER_KNOB: f32 = 24.0;
const SLIDER_TRACK: f32 = 4.0;
/// Line slider thickness at rest and while dragged.
const LINE_SLIDER: f32 = 4.0;
const LINE_SLIDER_HELD: f32 = 8.0;
/// A line slider with its own thickness swells to this many times it while dragged.
const LINE_SLIDER_SWELL: f32 = 1.5;
/// The lens of a dragged line slider, as a multiple of the track's thickness at rest.
const LINE_LENS: f32 = 2.4;
/// Below this opacity a widget (and its subtree) isn't drawn.
/// Glass this far turned into a solid card is drawn as the card alone.
const SOLID_AT: f32 = 0.995;
const MIN_VISIBLE: f32 = 0.01;
/// Limits of `appearance.text_scale`.
const MIN_TEXT_SCALE: f32 = 0.5;
const MAX_TEXT_SCALE: f32 = 3.0;
/// Surfaces bigger than this (sheets, the sidebar) don't react at all.
const PRESS_MAX_SIZE: f32 = 200.0;
/// How much held glass stretches toward the pointer (relative to the pull over the glass's
/// size; how far it follows is `glass.drag_follow_px`).
const PULL_STRETCH: f32 = 1.4;
/// The fill of a pressed button is white within a frame: its glow spring's response (s).
const PRESS_FILL_RESPONSE: f32 = 0.03;
/// Clicks closer together than this (time, then distance in logical px) count as a double
/// (or triple) click in a text field.
const MULTI_CLICK_TIME: std::time::Duration = std::time::Duration::from_millis(450);
const MULTI_CLICK_DISTANCE: f32 = 4.0;
/// A pressed button on glass becomes a glass lens of its own: it swells by at most
/// `motion.feel.press_round_scale` (the round back button, like iPadOS 26), growing at most
/// this many logical px at each edge (wide menu rows barely swell).
const LENS_PRESS_GROW_PX: f32 = 8.0;
/// Glass buttons up to this size (logical px) turn into a lens themselves when pressed;
/// bigger glass (bars, the address field) swells as a group with its content held in place.
const LENS_BUTTON_MAX: f32 = 64.0;
/// A button at least this many times longer than wide is a row: its lens stays inside the
/// glass along its length.
const LENS_ROW_ASPECT: f32 = 2.5;
/// How much lighter a fully pressed lens is than the glass around it (light, dark scheme).
const LENS_PRESS_GLOW: [f32; 2] = [0.16, 0.09];
/// Content on glass whose background is animated (`Widget::visual_frame`: popovers dripping
/// out of a button, alerts scaling in) is mapped onto that background and shows only once it
/// has grown to `motion.content_reveal_from` of its layout size, fully from
/// `motion.content_reveal_to` on, so glass and content appear and vanish together and text is
/// never drawn much smaller than it is.
/// Fading glass is grouped into this many opacity steps (each step is one glass pass).
const GLASS_FADE_STEPS: f32 = 24.0;
/// A rebuilt control this close (logical px) to where a moving one was takes its knob over.
const KNOB_ADOPT_DISTANCE: f32 = 40.0;
/// The resting pill of a segmented control, relative to the surface colour.
const SEGMENT_PILL_OPACITY: f32 = 0.92;

/// Input in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum UiInput {
    PointerMove(Vec2),
    PointerLeave,
    PointerDown,
    PointerUp,
    Key { key: Key, modifiers: Modifiers },
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {
    Clicked {
        action: ActionId,
        node: NodeId,
    },
    /// Enter in a text field.
    Submitted {
        node: NodeId,
        text: String,
    },
    /// Escape in a text field (it loses focus).
    Cancelled {
        node: NodeId,
    },
    FocusChanged {
        node: Option<NodeId>,
    },
    /// The user copied or cut text from a field; put it on the clipboard.
    Copy(String),
    /// The user asked to paste (Ctrl+V) into a field; call [`Ui::paste`] with the clipboard.
    PasteRequested {
        node: NodeId,
    },
    /// A toggle (0 or 1) or slider (0–1) changed.
    ValueChanged {
        node: NodeId,
        value: f32,
    },
}

/// What a text field's edit menu depends on (see [`Ui::field_edit_state`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldEditState {
    pub has_selection: bool,
    pub empty: bool,
    pub secure: bool,
}

/// What the pointer is over, for choosing the mouse cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiCursor {
    Default,
    Pointer,
    Text,
}

pub struct Ui {
    tree: TaffyTree<Widget>,
    root: NodeId,
    // In a RefCell so painted layers (borrowing the tree) and text rendering (needing the
    // font system mutably) can coexist.
    fonts: RefCell<FontSystem>,
    theme: Theme,
    /// The theme in dark, for planes that are always dark (see `set_plane_dark`) and glass over
    /// dark content (see `Ui::set_backdrop`).
    dark_theme: Theme,
    /// … and in light, for glass over light content under a dark scheme.
    light_theme: Theme,
    dark_planes: HashSet<NodeId>,
    /// Nodes that take up screen space other floating things keep clear of (see `claim_space`).
    space_claims: Vec<NodeId>,
    /// Where a claiming node is heading (a popover still growing): its area counts in full at once.
    claim_targets: HashMap<NodeId, Rect>,
    /// The scheme the subtree being painted is in: the theme's, or forced by a dark plane or by
    /// the face of the adaptive glass it lies on.
    painting: Cell<Scheme>,
    /// Set inside a dark plane: its scheme is not up to the glass faces.
    plane_forced: Cell<bool>,
    /// What lies behind the glass, as the compositor measured it (see `Ui::set_backdrop`).
    backdrop: Option<Vec<f32>>,
    /// The face each adaptive glass showed in the last paint (`true`: light), for hysteresis.
    faces: RefCell<HashMap<NodeId, bool>>,
    /// The last merge group id handed out (`Ui::new_merge_group`).
    last_group: u32,
    /// Popup layers (`Widget::popup`) and glass sheets (`Widget::popup_cover`) that were added;
    /// the ones that are gone are dropped when looked at (see `update_covers`).
    popups: Vec<NodeId>,
    sheets: Vec<NodeId>,
    /// How far each covered sheet has turned into a solid card.
    covers: Covers,
    /// How far the sheet being painted (or the one the painted node lies in) is covered.
    covering: Cell<f32>,
    scale: f32,
    size: Vec2,
    pointer: Option<Vec2>,
    hover: Option<NodeId>,
    pressed: Option<NodeId>,
    /// A text field whose selection follows the held pointer, and how: by characters, or by
    /// whole words from the word a double click picked (its start, end).
    field_select: Option<(NodeId, Option<(usize, usize)>)>,
    /// The last click in a text field: when, where, and how many in a row.
    last_click: Option<(Instant, Vec2, u8)>,
    /// Glass that swells while a button on it is held, springing back on release.
    press_scale: HashMap<NodeId, Press>,
    /// The glass (or lens) being held and where the pointer went down (for the pull toward
    /// the pointer).
    press_anchor: Option<(NodeId, Vec2)>,
    /// Set while painting a clipped subtree (its glass is drawn in passes of its own, so a
    /// lens there could not flow out of the glass around it).
    painting_clipped: Cell<u32>,
    /// The clip rectangles (physical px) of the clipped subtrees being painted, innermost last:
    /// glass cannot be cut to one, so glass that is not wholly inside it is painted flat.
    clip_stack: RefCell<Vec<Rect>>,
    /// Switch and slider knobs that are held or still animating.
    knobs: HashMap<NodeId, Knob>,
    /// Knobs that were still moving when their control was rebuilt (a settings page is rebuilt
    /// after every change): the rebuilt control at the same place takes over, so a click
    /// animates instead of jumping (see `Ui::adopt_retired_knobs`).
    retired_knobs: Vec<RetiredKnob>,
    focus: Option<NodeId>,
    /// A slider being dragged.
    dragging: Option<NodeId>,
    caret_epoch: Instant,
    needs_layout: bool,
    /// Containing blocks that still list a removed absolute box (see `refresh_stale_hoists`).
    stale_hoists: Vec<NodeId>,
}

impl Ui {
    pub fn new(theme: Theme, scale: f32) -> Self {
        let mut tree = TaffyTree::new();
        let root_style =
            Style { size: Size { width: percent(1.0), height: percent(1.0) }, ..Default::default() };
        let root =
            tree.new_leaf_with_context(root_style, Widget::container()).unwrap_or_else(|_| unreachable!());
        Self {
            tree,
            root,
            fonts: RefCell::new(FontSystem::new()),
            dark_theme: Theme::new(theme.config(), true),
            light_theme: Theme::new(theme.config(), false),
            dark_planes: HashSet::new(),
            space_claims: Vec::new(),
            claim_targets: HashMap::new(),
            painting: Cell::new(Scheme::Default),
            plane_forced: Cell::new(false),
            backdrop: None,
            faces: RefCell::new(HashMap::new()),
            last_group: 0,
            popups: Vec::new(),
            sheets: Vec::new(),
            covers: Covers::default(),
            covering: Cell::new(0.0),
            theme,
            scale,
            size: Vec2::ONE,
            pointer: None,
            hover: None,
            pressed: None,
            field_select: None,
            last_click: None,
            focus: None,
            dragging: None,
            press_scale: HashMap::new(),
            press_anchor: None,
            painting_clipped: Cell::new(0),
            clip_stack: RefCell::new(Vec::new()),
            knobs: HashMap::new(),
            retired_knobs: Vec::new(),
            caret_epoch: Instant::now(),
            needs_layout: true,
            stale_hoists: Vec::new(),
        }
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// The font system, for the compositor's text rendering.
    pub fn fonts(&self) -> RefMut<'_, FontSystem> {
        self.fonts.borrow_mut()
    }

    pub fn set_theme(&mut self, theme: Theme) {
        let text_changed =
            theme.font_family() != self.theme.font_family() || theme.text_scale() != self.theme.text_scale();
        self.dark_theme = Theme::new(theme.config(), true);
        self.light_theme = Theme::new(theme.config(), false);
        self.theme = theme;
        if text_changed {
            self.reshape_all();
            self.needs_layout = true;
        }
    }

    /// Text is shaped at the display scale times the user's text size.
    fn text_scale(&self) -> f32 {
        self.scale * self.theme.text_scale().clamp(MIN_TEXT_SCALE, MAX_TEXT_SCALE)
    }

    /// Paints a plane (a child of the root) in the dark scheme whatever the theme — for
    /// controls over video, which is dark-surrounded however the browser looks.
    pub fn set_plane_dark(&mut self, plane: NodeId, dark: bool) {
        if dark {
            self.dark_planes.insert(plane);
        } else {
            self.dark_planes.remove(&plane);
        }
    }

    fn paint_theme(&self) -> &Theme {
        self.theme_of(self.painting.get())
    }

    fn theme_of(&self, scheme: Scheme) -> &Theme {
        match scheme {
            Scheme::Default => &self.theme,
            Scheme::Dark => &self.dark_theme,
            Scheme::Light => &self.light_theme,
        }
    }

    /// Hands in what lies behind the glass: the compositor's grid of `BACKDROP_CELLS`² sRGB
    /// luminances over the whole window (see `Compositor::backdrop`). Adaptive glass (small
    /// glass flips light or dark with the content behind it, `glass.adapt_to_content`) paints
    /// its labels and icons in the scheme of the face it shows. Returns whether the grid
    /// changed enough to matter (a face may have flipped): the host repaints then.
    pub fn set_backdrop(&mut self, grid: Option<&[f32]>) -> bool {
        let changed = match (&self.backdrop, grid) {
            (None, None) => false,
            (Some(old), Some(new)) => {
                old.len() != new.len() || old.iter().zip(new).any(|(a, b)| (a - b).abs() > BACKDROP_STEP)
            }
            _ => true,
        };
        if changed {
            self.backdrop = grid.map(<[f32]>::to_vec);
            if grid.is_none() {
                self.faces.borrow_mut().clear();
            }
        }
        changed
    }

    /// The luminance behind `rect` (logical px): the mean of the measured cells it covers, which
    /// is what the glass's own face choice looks at (a pyramid level about as wide as the glass
    /// is thick), not a wider area that would pull in a bright page next to a dark bar.
    fn backdrop_over(&self, rect: Rect) -> Option<f32> {
        let grid = self.backdrop.as_deref()?;
        let n = (grid.len() as f32).sqrt() as usize;
        if n == 0 || n * n != grid.len() || self.size.x <= 0.0 || self.size.y <= 0.0 {
            return None;
        }
        let cell = |v: f32, extent: f32| ((v / extent * n as f32).floor() as i64).clamp(0, n as i64 - 1);
        let (x0, x1) = (cell(rect.origin.x, self.size.x), cell(rect.origin.x + rect.size.x, self.size.x));
        let (y0, y1) = (cell(rect.origin.y, self.size.y), cell(rect.origin.y + rect.size.y, self.size.y));
        let (mut sum, mut count) = (0.0, 0.0);
        for y in y0..=y1 {
            for x in x0..=x1 {
                sum += grid[y as usize * n + x as usize];
                count += 1.0;
            }
        }
        Some(sum / count)
    }

    /// Which vibrancy content a label or icon in `paint` on stack `depth` joins: over glass
    /// (`depth` > 0), ink in the theme's own label colours blends with it instead of covering
    /// it: the scheme's light ink is added (plus-lighter), its dark ink multiplied (plus-darker).
    /// Fixed and accent colours, and anything off glass, paint normally.
    fn ink_of(&self, paint: Paint, depth: usize) -> Option<Ink> {
        let theme = self.paint_theme();
        if depth == 0 || !theme.config().glass.vibrancy || theme.flat() {
            return None;
        }
        match paint {
            Paint::Label | Paint::Secondary => Some(if theme.dark { Ink::Light } else { Ink::Dark }),
            _ => None,
        }
    }

    /// The scheme the labels on `node`'s glass are painted in, when the glass adapts to what is
    /// behind it: the face the compositor's shader shows there (`Material::face_lightness`).
    /// `None` leaves the subtree in the scheme it is in.
    fn adaptive_scheme(&self, node: NodeId, depth: usize) -> Option<Scheme> {
        // Glass on glass sees the glass below it, not the page: it keeps that glass's face.
        if depth > 0 {
            return None;
        }
        let widget = self.widget(node)?;
        let level = match widget.background {
            Background::Glass(level) if !widget.bridge && level != GlassLevel::Lens => level,
            _ => return None,
        };
        let theme = self.paint_theme();
        let glass = &theme.config().glass;
        if !glass.adapt_to_content || theme.flat() || self.plane_forced.get() || glass.reduce_transparency {
            return None;
        }
        let frame = widget.visual_frame.unwrap_or(widget.frame);
        let luma = self.backdrop_over(frame)?;
        let params = theme.glass(level, self.scale);
        // Hysteresis: a glass keeps its face until the backdrop is `glass.face_hysteresis` past the
        // flip point on the other side, so content hovering around it (video) doesn't flicker.
        let hysteresis = glass.face_hysteresis.max(0.0);
        let mut faces = self.faces.borrow_mut();
        let biased = match faces.get(&node) {
            Some(true) => luma + hysteresis,
            Some(false) => luma - hysteresis,
            None => luma,
        };
        let light =
            params.material.face_lightness(frame.size.min_element(), &params.appearance(), biased) >= 0.5;
        faces.insert(node, light);
        drop(faces);
        Some(if light == self.theme.dark {
            if light { Scheme::Light } else { Scheme::Dark }
        } else {
            Scheme::Default
        })
    }

    /// Window size in logical pixels and the scale factor to physical pixels.
    pub fn set_viewport(&mut self, size: Vec2, scale: f32) {
        if self.size != size {
            self.size = size;
            self.needs_layout = true;
        }
        if self.scale != scale {
            self.scale = scale;
            self.reshape_all();
        }
    }

    fn reshape_all(&mut self) {
        let family = self.theme.font_family().to_owned();
        let text_scale = self.text_scale();
        let nodes = self.descendants(self.root);
        for node in nodes {
            let Some(widget) = self.tree.get_node_context_mut(node) else { continue };
            match &mut widget.kind {
                WidgetKind::Label(label) => {
                    label.buffer = new_buffer(self.fonts.get_mut(), label.style, text_scale);
                    set_buffer_text(
                        &mut label.buffer,
                        self.fonts.get_mut(),
                        &family,
                        &label.text,
                        label.style,
                        label.align,
                    );
                }
                WidgetKind::TextField(field) => {
                    field.buffer = new_buffer(self.fonts.get_mut(), field.style, text_scale);
                    field.placeholder = new_buffer(self.fonts.get_mut(), field.style, text_scale);
                    let text = field.display_text();
                    set_buffer_text(
                        &mut field.buffer,
                        self.fonts.get_mut(),
                        &family,
                        &text,
                        field.style,
                        Align::Start,
                    );
                    let placeholder = field.placeholder_text.clone();
                    set_buffer_text(
                        &mut field.placeholder,
                        self.fonts.get_mut(),
                        &family,
                        &placeholder,
                        field.style,
                        Align::Start,
                    );
                }
                _ => {}
            }
            let _ = self.tree.mark_dirty(node);
        }
        self.needs_layout = true;
    }

    // ---- building ----

    pub fn add(&mut self, parent: NodeId, widget: Widget, style: Style) -> NodeId {
        let (popup, sheet) = (widget.popup != Popup::None, widget.popup_cover);
        let node = self.tree.new_leaf_with_context(style, widget).unwrap_or_else(|_| unreachable!());
        let _ = self.tree.add_child(parent, node);
        if popup {
            self.popups.push(node);
        }
        if sheet {
            self.sheets.push(node);
        }
        self.needs_layout = true;
        node
    }

    /// Marks a popup layer open or closing (see [`Widget::popup`]): a closing popup no longer
    /// covers the glass sheets under it, so they turn back while it still flows out.
    pub fn set_popup(&mut self, node: NodeId, state: Popup) {
        if let Some(widget) = self.tree.get_node_context_mut(node) {
            widget.popup = state;
            if state != Popup::None && !self.popups.contains(&node) {
                self.popups.push(node);
            }
        }
    }

    /// Whether `node` and all its ancestors are shown.
    fn is_shown(&self, node: NodeId) -> bool {
        let mut at = Some(node);
        while let Some(n) = at {
            if !self.is_visible(n) {
                return false;
            }
            at = self.tree.parent(n);
        }
        true
    }

    /// The child indices from the root down to `node`: paint order within the tree.
    fn paint_path(&self, node: NodeId) -> Vec<usize> {
        let mut path = Vec::new();
        let mut at = node;
        while let Some(parent) = self.tree.parent(at) {
            path.push(
                self.tree.children(parent).unwrap_or_default().iter().position(|&c| c == at).unwrap_or(0),
            );
            at = parent;
        }
        path.reverse();
        path
    }

    /// Points each glass sheet's cover at 1 while a popup is open over it, and 0 otherwise, and
    /// advances the springs (see the `cover` module).
    fn update_covers(&mut self, dt: f32) {
        let config = self.theme.config();
        let ms = config.glass.sheet_cover_ms.max(0.0);
        let snap = config.glass.reduce_motion || ms <= 0.0;
        let spring = Spring::new(ms / 1000.0, 1.0);
        let enabled = config.glass.sheet_under_popup != axion_config::SheetUnderPopup::Keep;
        let tree = &self.tree;
        self.popups.retain(|&n| tree.get_node_context(n).is_some());
        self.sheets.retain(|&n| tree.get_node_context(n).is_some());
        let live: Vec<LivePopup> = if enabled && !self.sheets.is_empty() {
            self.popups
                .iter()
                .filter(|&&n| self.widget(n).is_some_and(|w| w.popup == Popup::Open) && self.is_shown(n))
                .filter_map(|&n| Some(LivePopup { path: self.paint_path(n), frame: self.widget(n)?.frame }))
                .collect()
        } else {
            Vec::new()
        };
        let mut targets = Vec::with_capacity(self.sheets.len());
        for &sheet in &self.sheets {
            let shown = self.is_shown(sheet);
            let covered = shown
                && !live.is_empty()
                && self
                    .widget(sheet)
                    .is_some_and(|w| cover::covering(&self.paint_path(sheet), w.frame, &live) > 0);
            targets.push((sheet, shown, covered));
        }
        for (sheet, shown, covered) in targets {
            if shown {
                self.covers.set_target(sheet, covered, spring);
            } else {
                // A sheet that was closed starts as glass the next time it opens.
                self.covers.forget(sheet);
            }
        }
        for node in self.covers.nodes() {
            if !self.sheets.contains(&node) {
                self.covers.forget(node);
            }
        }
        self.covers.step(dt, snap);
    }

    /// Whether a sheet is still turning into a solid card or back (so frames keep coming).
    pub fn covers_moving(&self) -> bool {
        self.covers.is_moving()
    }

    /// How far the glass sheet `node` has turned into a solid card under a popup (0 glass, 1 solid).
    pub fn sheet_cover(&self, node: NodeId) -> f32 {
        self.covers.amount(node)
    }

    pub fn add_label(&mut self, parent: NodeId, text: &str, style: TextStyle, layout: Style) -> NodeId {
        let family = self.theme.font_family().to_owned();
        let text_scale = self.text_scale();
        let widget = Widget::label(self.fonts.get_mut(), &family, text_scale, text, style);
        self.add(parent, widget, layout)
    }

    pub fn add_text_field(
        &mut self,
        parent: NodeId,
        placeholder: &str,
        style: TextStyle,
        layout: Style,
    ) -> NodeId {
        let family = self.theme.font_family().to_owned();
        let text_scale = self.text_scale();
        let widget = Widget::text_field(self.fonts.get_mut(), &family, text_scale, placeholder, style);
        self.add(parent, widget, layout)
    }

    /// Removes `node` and everything below it.
    pub fn remove(&mut self, node: NodeId) {
        let doomed = self.descendants(node);
        // An absolutely positioned box stays in the list of its containing block (see
        // `refresh_stale_hoists`): remember the blocks that outlive it.
        for &n in &doomed {
            if self.tree.style(n).is_ok_and(|s| s.position == Position::Absolute) {
                let mut up = self.tree.parent(n);
                while let Some(u) = up {
                    if self.tree.hoisted_children(u).is_ok_and(|h| h.contains(&n))
                        && !doomed.contains(&u)
                        && !self.stale_hoists.contains(&u)
                    {
                        self.stale_hoists.push(u);
                    }
                    up = self.tree.parent(u);
                }
            }
        }
        for n in doomed.into_iter().rev() {
            if self.focus == Some(n) {
                self.focus = None;
            }
            if self.hover == Some(n) {
                self.hover = None;
            }
            if self.pressed == Some(n) {
                self.pressed = None;
            }
            if self.dragging == Some(n) {
                self.dragging = None;
            }
            if self.press_anchor.is_some_and(|(held, _)| held == n) {
                self.press_anchor = None;
            }
            if self.field_select.is_some_and(|(f, _)| f == n) {
                self.field_select = None;
            }
            if let Some(knob) = self.knobs.remove(&n) {
                self.retire_knob(n, knob);
            }
            let _ = self.tree.remove(n);
        }
        self.needs_layout = true;
    }

    /// Replaces `node`'s children with `children` (existing nodes, in this order). Nodes that
    /// are dropped from the list stay alive; remove them with [`Ui::remove`].
    pub fn set_children(&mut self, node: NodeId, children: &[NodeId]) {
        let _ = self.tree.set_children(node, children);
        self.needs_layout = true;
    }

    pub fn parent(&self, node: NodeId) -> Option<NodeId> {
        // taffy panics on a removed node's key: a stale node (the tree was rebuilt) has no parent.
        self.widget(node)?;
        self.tree.parent(node)
    }

    pub fn children(&self, node: NodeId) -> Vec<NodeId> {
        self.tree.children(node).unwrap_or_default()
    }

    /// `node`'s children without collecting them (hit testing and painting walk every node,
    /// every frame: a list copied per node added up in long lists).
    fn child_ids(&self, node: NodeId) -> impl DoubleEndedIterator<Item = NodeId> + '_ {
        let count = self.tree.child_count(node);
        (0..count).filter_map(move |i| self.tree.child_at_index(node, i).ok())
    }

    /// Whether `px` (physical px) lies so far outside the clip of the clipped subtree being
    /// painted that nothing of it can show: more than the clip's own size away, which leaves
    /// room for anything a widget draws beyond its frame (shadows, lenses). A long scrolled list
    /// then paints only the rows near its visible part.
    fn far_outside_clip(&self, px: Rect) -> bool {
        let stack = self.clip_stack.borrow();
        let Some(c) = stack.last() else { return false };
        let margin = c.size.max_element();
        let (min, max) = (c.origin - Vec2::splat(margin), c.origin + c.size + Vec2::splat(margin));
        px.origin.x > max.x
            || px.origin.y > max.y
            || px.origin.x + px.size.x < min.x
            || px.origin.y + px.size.y < min.y
    }

    pub fn clear_children(&mut self, node: NodeId) {
        for child in self.tree.children(node).unwrap_or_default() {
            self.remove(child);
        }
    }

    pub fn widget(&self, node: NodeId) -> Option<&Widget> {
        self.tree.get_node_context(node)
    }

    /// Changes appearance (paint, selected, enabled…). Changing the kind's size needs `relayout`.
    pub fn widget_mut(&mut self, node: NodeId) -> Option<&mut Widget> {
        self.tree.get_node_context_mut(node)
    }

    pub fn set_style(&mut self, node: NodeId, style: Style) {
        // Callers re-apply styles every frame (positions that follow other boxes); an unchanged
        // one must not dirty the tree, or every frame lays everything out again.
        if self.tree.style(node).is_ok_and(|s| *s == style) {
            return;
        }
        let _ = self.tree.set_style(node, style);
        self.needs_layout = true;
    }

    pub fn style(&self, node: NodeId) -> Style {
        self.tree.style(node).cloned().unwrap_or_default()
    }

    pub fn set_visible(&mut self, node: NodeId, visible: bool) {
        let mut style = self.style(node);
        let display = if visible { Display::Flex } else { Display::None };
        if style.display != display {
            style.display = display;
            self.set_style(node, style);
            if !visible && self.is_holding() {
                // A hidden control can't receive its button-up: it lets go now.
                let below = self.descendants(node);
                let held =
                    self.dragging.into_iter().chain(self.pressed).chain(self.press_anchor.map(|(g, _)| g));
                if held.into_iter().any(|h| below.contains(&h)) {
                    self.end_interaction();
                }
            }
        }
    }

    pub fn is_visible(&self, node: NodeId) -> bool {
        // Borrowed, not `style()`: hit testing and painting ask this of every node, and a copy
        // of the whole style each time added up in long lists. (A missing node has the default
        // style, which is shown.)
        self.tree.style(node).map_or(true, |s| s.display != Display::None)
    }

    pub fn set_text(&mut self, node: NodeId, text: &str) {
        let family = self.theme.font_family().to_owned();
        let Some(widget) = self.tree.get_node_context_mut(node) else { return };
        if let WidgetKind::Label(label) = &mut widget.kind
            && label.text != text
        {
            label.text = text.to_owned();
            set_buffer_text(&mut label.buffer, self.fonts.get_mut(), &family, text, label.style, label.align);
            let _ = self.tree.mark_dirty(node);
            self.needs_layout = true;
        }
    }

    /// Changes a text field's placeholder (the hint shown while it is empty).
    pub fn set_placeholder(&mut self, node: NodeId, text: &str) {
        let family = self.theme.font_family().to_owned();
        let Some(widget) = self.tree.get_node_context_mut(node) else { return };
        if let WidgetKind::TextField(field) = &mut widget.kind
            && field.placeholder_text != text
        {
            field.placeholder_text = text.to_owned();
            set_buffer_text(
                &mut field.placeholder,
                self.fonts.get_mut(),
                &family,
                text,
                field.style,
                Align::Start,
            );
            let _ = self.tree.mark_dirty(node);
            self.needs_layout = true;
        }
    }

    /// Lets a label wrap onto up to `lines` lines (ellipsis after the last) instead of staying
    /// on one line. The label should be allowed to shrink (`min_size.width: 0`).
    pub fn set_label_lines(&mut self, node: NodeId, lines: usize) {
        let lines = lines.max(1);
        if let Some(Widget { kind: WidgetKind::Label(label), .. }) = self.tree.get_node_context_mut(node)
            && label.max_lines != lines
        {
            label.max_lines = lines;
            label.buffer.set_ellipsize(glyphon::cosmic_text::Ellipsize::None);
            let _ = self.tree.mark_dirty(node);
            self.needs_layout = true;
        }
    }

    /// Sets a label's font size and line height (logical px, before the text scale), instead of
    /// its [`TextStyle`]'s: for text whose size is a setting (captions).
    pub fn set_label_size(&mut self, node: NodeId, size: f32, line: f32) {
        let family = self.theme.font_family().to_owned();
        let scale = self.text_scale();
        let metrics = glyphon::Metrics::new(size * scale, line * scale);
        let Some(Widget { kind: WidgetKind::Label(label), .. }) = self.tree.get_node_context_mut(node) else {
            return;
        };
        if label.buffer.metrics() == metrics {
            return;
        }
        label.buffer.set_metrics(metrics);
        let text = label.text.clone();
        set_buffer_text(&mut label.buffer, self.fonts.get_mut(), &family, &text, label.style, label.align);
        let _ = self.tree.mark_dirty(node);
        self.needs_layout = true;
    }

    pub fn set_label_align(&mut self, node: NodeId, align: Align) {
        let family = self.theme.font_family().to_owned();
        if let Some(Widget { kind: WidgetKind::Label(label), .. }) = self.tree.get_node_context_mut(node)
            && label.align != align
        {
            label.align = align;
            let text = label.text.clone();
            set_buffer_text(&mut label.buffer, self.fonts.get_mut(), &family, &text, label.style, align);
        }
    }

    /// Shows `view` (a texture of `size` pixels) in an image widget, or nothing.
    pub fn set_image(&mut self, node: NodeId, image: Option<(wgpu::TextureView, (u32, u32))>) {
        if let Some(Widget { kind: WidgetKind::Image { view, size, .. }, .. }) =
            self.tree.get_node_context_mut(node)
        {
            match image {
                Some((v, s)) => {
                    *view = Some(v);
                    *size = (s.0.max(1), s.1.max(1));
                }
                None => *view = None,
            }
        }
    }

    /// Shows only part of an image's texture (0–1 coordinates), stretched over its frame.
    pub fn set_image_crop(&mut self, node: NodeId, uv: Option<Rect>) {
        if let Some(Widget { kind: WidgetKind::Image { crop, .. }, .. }) =
            self.tree.get_node_context_mut(node)
        {
            *crop = uv;
        }
    }

    /// Registers `node` as occupying screen space: whenever it is shown, floating things that
    /// place themselves (toasts) keep clear of it. Popovers, menus and sheets claim their glass
    /// when they are built, so a new one needs no special case anywhere else.
    pub fn claim_space(&mut self, node: NodeId) {
        if !self.space_claims.contains(&node) {
            self.space_claims.push(node);
        }
    }

    /// Declares where a claiming node ends up (`None` once it is leaving), so others keep clear
    /// of the whole area while it still grows or shrinks.
    pub fn set_claim_target(&mut self, node: NodeId, target: Option<Rect>) {
        match target {
            Some(r) => self.claim_targets.insert(node, r),
            None => self.claim_targets.remove(&node),
        };
    }

    /// The frames (as drawn now, logical px) of every shown node that claimed space, except
    /// `except` and their descendants' owners.
    pub fn claimed_areas(&self, except: &[NodeId]) -> Vec<Rect> {
        self.space_claims
            .iter()
            .filter(|n| !except.contains(n) && self.is_visible(**n))
            .filter_map(|&n| {
                let w = self.widget(n)?;
                let mut r = w.visual_frame.unwrap_or(w.frame);
                if let Some(t) = self.claim_targets.get(&n) {
                    let lo = r.origin.min(t.origin);
                    let hi = (r.origin + r.size).max(t.origin + t.size);
                    r = Rect { origin: lo, size: hi - lo };
                }
                (r.size.x > 1.0 && r.size.y > 1.0 && w.opacity > 0.01).then_some(r)
            })
            .collect()
    }

    /// Declares a new merge group: glass widgets that carry it (`Widget::merge_group`) flow into
    /// each other within `fillet`, and into nothing else. Members must lie in the same glass
    /// pass (same plane, nesting depth, level and fade) to connect; see `merge_violations`.
    pub fn new_merge_group(&mut self, fillet: Fillet) -> MergeGroup {
        self.last_group += 1;
        MergeGroup { id: self.last_group, fillet }
    }

    /// Puts `node`'s glass into `group` (or takes it out of its group).
    pub fn set_merge_group(&mut self, node: NodeId, group: Option<MergeGroup>) {
        if let Some(w) = self.tree.get_node_context_mut(node) {
            w.merge_group = group;
        }
    }

    /// The merge group of `node`'s glass.
    pub fn merge_group(&self, node: NodeId) -> Option<MergeGroup> {
        self.widget(node).and_then(|w| w.merge_group)
    }

    /// The group's shape-level form for painting (physical px; flat mode: no fillet at all).
    fn shape_group(&self, widget: &Widget) -> Option<axion_compositor::MergeGroup> {
        let group = widget.merge_group?;
        let glass = &self.theme.config().glass;
        let fillet = match group.fillet {
            Fillet::Group => glass.group_fillet(),
            Fillet::Bridge => glass.bridge_fillet(),
            Fillet::Lens => glass.lens_fillet(),
            Fillet::Px(px) => px,
        };
        Some(axion_compositor::MergeGroup { id: group.id, fillet: fillet * self.scale })
    }

    pub fn set_visual_frame(&mut self, node: NodeId, frame: Option<Rect>) {
        if let Some(w) = self.tree.get_node_context_mut(node) {
            w.visual_frame = frame;
        }
    }

    /// Lets the pointer pass through `node` and everything inside it.
    pub fn set_passthrough(&mut self, node: NodeId, passthrough: bool) {
        if let Some(w) = self.tree.get_node_context_mut(node) {
            w.passthrough = passthrough;
        }
    }

    pub fn set_opacity(&mut self, node: NodeId, opacity: f32) {
        if let Some(w) = self.tree.get_node_context_mut(node) {
            w.opacity = opacity.clamp(0.0, 1.0);
        }
    }

    pub fn set_progress(&mut self, node: NodeId, value: f32) {
        if let Some(Widget { kind: WidgetKind::Progress { value: v, .. }, .. }) =
            self.tree.get_node_context_mut(node)
        {
            *v = value.clamp(0.0, 1.0);
        }
    }

    // ---- text fields ----

    pub fn field_text(&self, node: NodeId) -> Option<&str> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(f) => Some(f.editor.text()),
            _ => None,
        }
    }

    /// Makes a field show bullets instead of its text and refuse copy/cut (passwords).
    pub fn set_secure(&mut self, node: NodeId, secure: bool) {
        let family = self.theme.font_family().to_owned();
        if let Some(Widget { kind: WidgetKind::TextField(field), .. }) = self.tree.get_node_context_mut(node)
        {
            field.secure = secure;
            let text = field.display_text();
            set_buffer_text(
                &mut field.buffer,
                self.fonts.get_mut(),
                &family,
                &text,
                field.style,
                Align::Start,
            );
        }
    }

    pub fn set_field_text(&mut self, node: NodeId, text: &str) {
        self.edit_field(node, |e| e.set_text(text));
    }

    /// Replaces a field's text and selects `selected` (byte range), caret at its end — an
    /// inline completion that the next keystroke replaces.
    pub fn set_field_text_selecting(&mut self, node: NodeId, text: &str, selected: std::ops::Range<usize>) {
        self.edit_field(node, |e| {
            e.set_text(text);
            e.move_to(selected.start, false);
            e.move_to(selected.end, true);
        });
    }

    /// A field's caret (byte index) and selection.
    pub fn field_caret(&self, node: NodeId) -> Option<(usize, Option<std::ops::Range<usize>>)> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(f) => Some((f.editor.cursor(), f.editor.selection())),
            _ => None,
        }
    }

    pub fn focused(&self) -> Option<NodeId> {
        self.focus
    }

    /// Focuses a text field and selects its content (like clicking the address bar).
    pub fn focus(&mut self, node: NodeId) -> Vec<UiEvent> {
        if !self.widget(node).is_some_and(Widget::is_focusable) {
            return Vec::new();
        }
        self.edit_field(node, Editor::select_all);
        if self.focus == Some(node) {
            return Vec::new();
        }
        self.focus = Some(node);
        self.caret_epoch = Instant::now();
        vec![UiEvent::FocusChanged { node: Some(node) }]
    }

    pub fn blur(&mut self) -> Vec<UiEvent> {
        if self.focus.take().is_some() { vec![UiEvent::FocusChanged { node: None }] } else { Vec::new() }
    }

    /// The text field at `p`, if one is the topmost thing there.
    pub fn text_field_at(&self, p: Vec2) -> Option<NodeId> {
        let hit = self.hit(p)?;
        matches!(self.widget(hit)?.kind, WidgetKind::TextField(_)).then_some(hit)
    }

    /// What a field's edit menu needs: whether it has a selection, whether it is empty, and
    /// whether it is a password field (which never gives its text away).
    pub fn field_edit_state(&self, node: NodeId) -> Option<FieldEditState> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(f) => Some(FieldEditState {
                has_selection: f.editor.selected_text().is_some_and(|s| !s.is_empty()),
                empty: f.editor.text().is_empty(),
                secure: f.secure,
            }),
            _ => None,
        }
    }

    /// The selected text of a field (none for a password field), for a menu's Copy.
    pub fn field_selected_text(&self, node: NodeId) -> Option<String> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(f) if !f.secure => f.editor.selected_text().map(str::to_owned),
            _ => None,
        }
    }

    /// Deletes a field's selection and returns it (a menu's Cut); none for a password field.
    pub fn field_cut(&mut self, node: NodeId) -> Option<String> {
        let text = self.field_selected_text(node).filter(|t| !t.is_empty())?;
        self.edit_field(node, Editor::backspace);
        Some(text)
    }

    pub fn field_select_all(&mut self, node: NodeId) {
        self.edit_field(node, Editor::select_all);
    }

    /// Inserts `text` into field `node` (replacing its selection), focused or not.
    pub fn field_insert(&mut self, node: NodeId, text: &str) {
        self.edit_field(node, |e| e.insert(text));
    }

    /// Inserts clipboard text into the focused field.
    pub fn paste(&mut self, text: &str) {
        if let Some(node) = self.focus {
            self.edit_field(node, |e| e.insert(text));
        }
    }

    fn edit_field(&mut self, node: NodeId, edit: impl FnOnce(&mut Editor)) {
        let family = self.theme.font_family().to_owned();
        let Some(Widget { kind: WidgetKind::TextField(field), .. }) = self.tree.get_node_context_mut(node)
        else {
            return;
        };
        let before = field.editor.text().to_owned();
        edit(&mut field.editor);
        if field.editor.text() != before {
            let text = field.display_text();
            set_buffer_text(
                &mut field.buffer,
                self.fonts.get_mut(),
                &family,
                &text,
                field.style,
                Align::Start,
            );
        }
        self.caret_epoch = Instant::now();
        self.needs_layout = true;
    }

    // ---- layout ----

    pub fn layout(&mut self) {
        if !self.needs_layout {
            return;
        }
        self.needs_layout = false;
        self.refresh_stale_hoists();
        self.compute_layout();
        self.update_frames(self.root, Vec2::ZERO);
        self.adopt_retired_knobs();
    }

    /// Debug aid for translations: every visible label whose text does not fit its box (cut by
    /// an ellipsis or the box's edge) and every text field whose placeholder is wider than the
    /// field, as `(text, box width, text width)` in logical px. Lays out first.
    pub fn clipped_texts(&mut self) -> Vec<(String, f32, f32)> {
        use glyphon::cosmic_text::{Ellipsize, EllipsizeHeightLimit};
        self.layout();
        let scale = self.scale;
        let mut out = Vec::new();
        let mut nodes = vec![self.root];
        let mut i = 0;
        while i < nodes.len() {
            let n = nodes[i];
            i += 1;
            if self.style(n).display == Display::None {
                continue;
            }
            nodes.extend(self.tree.children(n).unwrap_or_default());
            let fonts = self.fonts.get_mut();
            let Some(widget) = self.tree.get_node_context_mut(n) else { continue };
            let frame = widget.frame;
            if frame.size.x <= 0.0 || widget.opacity <= 0.0 {
                continue;
            }
            match &mut widget.kind {
                WidgetKind::Label(label) => {
                    if label.max_lines > 1 {
                        let family = self.theme.font_family();
                        let width = frame.size.x * scale + 1.0;
                        let (style, align) = (label.style, label.align);
                        let broken =
                            break_lines(&mut label.buffer, fonts, family, (&label.text, style, align), width);
                        if broken.len() > label.max_lines {
                            out.push((label.text.clone(), frame.size.x, frame.size.x * broken.len() as f32));
                        }
                        // Lines enough, but maybe a word wider than the box.
                        let ((w, _), _) = layout_wrapped(label, fonts, family, Some(width));
                        if w > width && broken.len() <= label.max_lines {
                            out.push((label.text.clone(), frame.size.x, w / scale));
                        }
                    } else {
                        label.buffer.set_ellipsize(Ellipsize::None);
                        label.buffer.set_size(None, None);
                        label.buffer.shape_until_scroll(fonts, false);
                        let (w, _) = measure(&label.buffer);
                        if w > frame.size.x * scale + 1.0 {
                            out.push((label.text.clone(), frame.size.x, w / scale));
                        }
                        label.buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
                        label.buffer.set_size(Some(frame.size.x * scale + 1.0), Some(frame.size.y * scale));
                        label.buffer.shape_until_scroll(fonts, false);
                    }
                }
                WidgetKind::TextField(field)
                    if field.editor.text().is_empty() && !field.placeholder_text.is_empty() =>
                {
                    let (w, _) = measure(&field.placeholder);
                    if w / scale > frame.size.x + 1.0 {
                        out.push((field.placeholder_text.clone(), frame.size.x, w / scale));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Taffy records the absolutely positioned boxes of a containing block while it lays that
    /// block out, but a hidden block (`display: none` itself or below a hidden node) is not laid
    /// out, so a box removed from it stays in its list and the next layout panics ("invalid
    /// SlotMap key"). Such blocks are shown for one layout pass so the list is rebuilt.
    /// A block left without children is laid out as a leaf, which keeps its old list too (even
    /// when shown): it gets a stand-in child for that pass.
    fn refresh_stale_hoists(&mut self) {
        let blocks = std::mem::take(&mut self.stale_hoists);
        let mut hidden = Vec::new();
        let mut stand_ins = Vec::new();
        for block in blocks {
            // Gone with the removed subtree (a shown block with children is refreshed by the
            // ordinary layout).
            if self.tree.get_node_context(block).is_none() {
                continue;
            }
            if self.tree.child_count(block) == 0 {
                stand_ins.push(self.add(block, Widget::container(), Style::default()));
            }
            let mut node = Some(block);
            while let Some(n) = node {
                if self.style(n).display == Display::None && !hidden.contains(&n) {
                    hidden.push(n);
                }
                node = self.tree.parent(n);
            }
        }
        // A shown block with children: the ordinary layout refreshes it.
        let shown_with_children = hidden.is_empty() && stand_ins.is_empty();
        if shown_with_children {
            return;
        }
        for &n in &hidden {
            let mut style = self.style(n);
            style.display = Display::Flex;
            self.set_style(n, style);
        }
        self.compute_layout();
        for &n in &hidden {
            let mut style = self.style(n);
            style.display = Display::None;
            self.set_style(n, style);
        }
        for n in stand_ins {
            self.remove(n);
        }
    }

    fn compute_layout(&mut self) {
        let scale = self.scale;
        let available = Size {
            width: AvailableSpace::Definite(self.size.x),
            height: AvailableSpace::Definite(self.size.y),
        };
        let family = self.theme.font_family().to_owned();
        let fonts = self.fonts.get_mut();
        let _ =
            self.tree.compute_layout_with_measure(self.root, available, |input, _node, widget, _style| {
                let known = input.known_dimensions;
                let size = match widget.map(|w| &mut w.kind) {
                    Some(WidgetKind::Label(label)) => {
                        // Measure the natural size; the last layout may have squeezed the buffer
                        // (e.g. to 0 while hidden).
                        label.buffer.set_size(None, None);
                        label.buffer.shape_until_scroll(fonts, false);
                        let (mut w, mut h) = measure(&label.buffer);
                        if label.max_lines > 1 {
                            // A wrapping label takes the width it is given (or that is left) and
                            // grows taller instead of wider.
                            let limit = known.width.or(match input.available_space.width {
                                AvailableSpace::Definite(a) => Some(a),
                                _ => None,
                            });
                            ((w, h), _) = layout_wrapped(label, fonts, &family, limit.map(|l| l * scale));
                        }
                        Size {
                            width: known.width.unwrap_or(w / scale),
                            height: known.height.unwrap_or(h / scale),
                        }
                    }
                    Some(WidgetKind::TextField(field)) => {
                        let (_, h) = measure(&field.buffer);
                        Size { width: known.width.unwrap_or(0.0), height: known.height.unwrap_or(h / scale) }
                    }
                    Some(WidgetKind::Toggle { .. }) => Size {
                        width: known.width.unwrap_or(TOGGLE_SIZE.x),
                        height: known.height.unwrap_or(TOGGLE_SIZE.y),
                    },
                    Some(WidgetKind::Slider { .. }) => Size {
                        width: known.width.unwrap_or(0.0),
                        height: known.height.unwrap_or(SLIDER_KNOB + 4.0),
                    },
                    Some(WidgetKind::Icon { size, .. }) => {
                        Size { width: known.width.unwrap_or(*size), height: known.height.unwrap_or(*size) }
                    }
                    _ => Size { width: known.width.unwrap_or(0.0), height: known.height.unwrap_or(0.0) },
                };
                taffy::LayoutOutput::from_outer_size(size)
            });
    }

    /// Stores absolute frames and sizes text buffers to their final widths.
    fn update_frames(&mut self, node: NodeId, parent_origin: Vec2) {
        let Ok(layout) = self.tree.layout(node).copied() else { return };
        let origin = parent_origin + Vec2::new(layout.location.x, layout.location.y);
        let frame = Rect { origin, size: Vec2::new(layout.size.width, layout.size.height) };
        let scale = self.scale;
        let focused = self.focus == Some(node);
        if let Some(widget) = self.tree.get_node_context_mut(node) {
            widget.frame = frame;
            match &mut widget.kind {
                // A label that has no room (hidden: taffy gives it no box) has nothing to shape;
                // shaping a wrapped one at a width of one pixel costs about a millisecond each,
                // on every layout. It is measured and sized again when it is shown.
                WidgetKind::Label(_) if frame.size.x <= 0.0 && frame.size.y <= 0.0 => {}
                WidgetKind::Label(label) => {
                    // A little slack so rounding never ellipsizes a label that fits.
                    if label.max_lines > 1 {
                        let family = self.theme.font_family();
                        layout_wrapped(label, self.fonts.get_mut(), family, Some(frame.size.x * scale + 1.0));
                    }
                    let height = (label.max_lines <= 1).then_some(frame.size.y * scale);
                    label.buffer.set_size(Some(frame.size.x * scale + 1.0), height);
                    label.buffer.shape_until_scroll(self.fonts.get_mut(), false);
                }
                WidgetKind::TextField(field) => {
                    field.buffer.set_size(None, Some(frame.size.y * scale));
                    field.buffer.shape_until_scroll(self.fonts.get_mut(), false);
                    // Keep the caret in view.
                    let caret = caret_x(&field.buffer, field.display_index(field.editor.cursor())) / scale;
                    let width = frame.size.x;
                    if !focused || caret < field.scroll_x {
                        field.scroll_x = 0.0f32.max(caret - width).min(caret);
                    }
                    if caret > field.scroll_x + width - CARET_WIDTH {
                        field.scroll_x = caret - width + CARET_WIDTH;
                    }
                    if !focused || caret + CARET_WIDTH <= width {
                        // Unfocused, or the field grew until the caret fits again (the compact
                        // address expands while it is edited): back to the start.
                        field.scroll_x = 0.0;
                    }
                }
                _ => {}
            }
        }
        for child in self.tree.children(node).unwrap_or_default() {
            self.update_frames(child, origin);
        }
    }

    /// Absolute frame of `node` in logical pixels (after [`Ui::layout`]).
    pub fn frame(&self, node: NodeId) -> Rect {
        self.widget(node).map(Widget::frame).unwrap_or_default()
    }

    fn descendants(&self, node: NodeId) -> Vec<NodeId> {
        let mut out = vec![node];
        let mut i = 0;
        while i < out.len() {
            out.extend(self.tree.children(out[i]).unwrap_or_default());
            i += 1;
        }
        out
    }

    // ---- hit testing & input ----

    /// The topmost visible node under `p` that paints something or reacts to input.
    pub fn hit(&self, p: Vec2) -> Option<NodeId> {
        self.hit_in(self.root, p)
    }

    fn hit_in(&self, node: NodeId, p: Vec2) -> Option<NodeId> {
        if !self.is_visible(node) {
            return None;
        }
        let widget = self.widget(node)?;
        if widget.passthrough || widget.clip && !widget.frame.contains(p) {
            return None;
        }
        // A segmented control takes the pointer itself (its segments may carry actions).
        if !matches!(widget.kind, WidgetKind::Segmented { .. }) {
            for child in self.child_ids(node).rev() {
                if let Some(hit) = self.hit_in(child, p) {
                    return Some(hit);
                }
            }
        }
        let solid = !widget.bridge && widget.background != Background::None
            || widget.action.is_some()
            || matches!(
                widget.kind,
                WidgetKind::TextField(_)
                    | WidgetKind::Toggle { .. }
                    | WidgetKind::Slider { .. }
                    | WidgetKind::Segmented { .. }
            );
        (solid && node != self.root && rounded_contains(widget.frame, widget.radius, p)).then_some(node)
    }

    /// The nearest node at or above `node` with an action.
    fn actionable(&self, mut node: NodeId) -> Option<NodeId> {
        loop {
            let widget = self.widget(node)?;
            if widget.action.is_some() && widget.enabled {
                return Some(node);
            }
            node = self.tree.parent(node)?;
        }
    }

    /// The button being held down, if any.
    pub fn pressed_action(&self) -> Option<NodeId> {
        self.pressed
    }

    /// Ends whatever the pointer holds without a click: a slider/toggle drag (it settles where
    /// it is, springing back), a held button (its glass springs back), a text selection.
    /// For a button-up that never reached the UI: pointer outside the window, focus lost, Esc,
    /// the held control hidden or removed. Returns the events of the settled drag.
    pub fn end_interaction(&mut self) -> Vec<UiEvent> {
        let mut events = Vec::new();
        self.field_select = None;
        if let Some(node) = self.dragging.take() {
            events.extend(self.release_knob(node));
        }
        self.pressed = None;
        if let Some((held, _)) = self.press_anchor.take() {
            self.release_press(held);
        }
        events
    }

    /// Whether the pointer holds something (a drag or a pressed button).
    pub fn is_holding(&self) -> bool {
        self.dragging.is_some() || self.pressed.is_some() || self.press_anchor.is_some()
    }

    /// Lets go of the held button without a click (the press became a drag of it).
    /// The held glass (or lens) springs back.
    pub fn cancel_press(&mut self) {
        self.pressed = None;
        if let Some((held, _)) = self.press_anchor.take() {
            self.release_press(held);
        }
    }

    /// The button under the pointer, if any.
    pub fn hovered(&self) -> Option<NodeId> {
        self.hover
    }

    /// The hovered button with a tooltip: its node, its frame and the tooltip.
    pub fn hovered_tooltip(&self) -> Option<(NodeId, Rect, &Tooltip)> {
        let node = self.hover?;
        let widget = self.widget(node)?;
        Some((node, widget.frame, widget.tooltip.as_ref()?))
    }

    /// The clickable node at `p`, if any.
    pub fn hit_action(&self, p: Vec2) -> Option<NodeId> {
        self.hit(p).and_then(|n| self.actionable(n))
    }

    /// Whether the UI covers `p` (so pointer input there must not reach the page).
    pub fn covers(&self, p: Vec2) -> bool {
        self.hit(p).is_some()
    }

    pub fn cursor(&self) -> Option<UiCursor> {
        let node = self.hit(self.pointer?)?;
        let widget = self.widget(node)?;
        Some(if matches!(widget.kind, WidgetKind::TextField(_)) {
            UiCursor::Text
        } else if self.actionable(node).is_some()
            || matches!(
                widget.kind,
                WidgetKind::Toggle { .. } | WidgetKind::Slider { .. } | WidgetKind::Segmented { .. }
            )
        {
            UiCursor::Pointer
        } else {
            UiCursor::Default
        })
    }

    /// Feeds input in. Returns whether the UI consumed it, and what happened.
    pub fn handle(&mut self, input: UiInput) -> (bool, Vec<UiEvent>) {
        let mut events = Vec::new();
        let consumed = match input {
            UiInput::PointerMove(p) => {
                self.pointer = Some(p);
                if let Some(node) = self.dragging {
                    if self.is_toggle(node) || self.is_segmented(node) {
                        let travel = if self.is_toggle(node) {
                            self.toggle_travel(node)
                        } else {
                            self.segment_travel(node)
                        };
                        if let Some(knob) = self.knobs.get_mut(&node) {
                            knob.drag_to(p.x, travel);
                        }
                    } else {
                        events.extend(self.slide_to(node, p));
                        // Dragged: the knob is under the pointer, not on its way there.
                        if let Some(value) = self.slider_value(node)
                            && let Some(knob) = self.knobs.get_mut(&node)
                        {
                            knob.follow = true;
                            knob.pos.snap(value);
                        }
                    }
                    return (true, events);
                }
                if let Some((node, word)) = self.field_select
                    && let Some(index) = self.field_index_at(node, p)
                {
                    match word {
                        Some((start, end)) => self.edit_field(node, |e| e.extend_by_words(start, end, index)),
                        None => self.edit_field(node, |e| e.move_to(index, true)),
                    }
                    return (true, events);
                }
                self.pull_glass(p);
                let hit = self.hit(p);
                let before = self.hover;
                self.hover = hit.and_then(|n| self.actionable(n));
                if self.hover != before && self.pressed.is_none() {
                    if let Some(old) = before {
                        self.unhover_glass(old);
                    }
                    if let Some(new) = self.hover {
                        self.hover_glass(new);
                    }
                }
                hit.is_some() || self.pressed.is_some()
            }
            UiInput::PointerLeave => {
                self.pointer = None;
                if let Some(old) = self.hover.take() {
                    self.unhover_glass(old);
                }
                false
            }
            UiInput::PointerDown => self.pointer_down(&mut events),
            UiInput::PointerUp => {
                self.field_select = None;
                if let Some(node) = self.dragging.take() {
                    events.extend(self.release_knob(node));
                    return (true, events);
                }
                let pressed = self.pressed.take();
                if let Some((held, _)) = self.press_anchor.take() {
                    self.release_press(held);
                }
                if let (Some(node), Some(p)) = (pressed, self.pointer)
                    && self.hit(p).and_then(|n| self.actionable(n)) == Some(node)
                    && let Some(action) = self.widget(node).and_then(|w| w.action)
                {
                    events.push(UiEvent::Clicked { action, node });
                }
                pressed.is_some() || self.pointer.is_some_and(|p| self.covers(p))
            }
            UiInput::Key { key, modifiers } => match self.focus {
                Some(node) => {
                    self.field_key(node, &key, modifiers, &mut events);
                    true
                }
                None => false,
            },
            UiInput::Text(text) => match self.focus {
                Some(node) => {
                    self.edit_field(node, |e| e.insert(&text));
                    true
                }
                None => false,
            },
        };
        (consumed, events)
    }

    fn pointer_down(&mut self, events: &mut Vec<UiEvent>) -> bool {
        let Some(p) = self.pointer else { return false };
        let Some(hit) = self.hit(p) else {
            // Clicking the page takes focus away from the UI.
            events.extend(self.blur());
            return false;
        };
        match self.widget(hit).map(|w| &w.kind) {
            Some(WidgetKind::Toggle { on }) => {
                // Decided on release: a tap flips it, a drag puts it where the knob is let go.
                let pos = if *on { 1.0 } else { 0.0 };
                events.extend(self.blur());
                self.knob(hit, pos).press(p.x);
                self.dragging = Some(hit);
                return true;
            }
            Some(WidgetKind::Segmented { selected }) => {
                let pos = self.segment_pos(hit, *selected);
                events.extend(self.blur());
                self.knob(hit, pos).press(p.x);
                self.dragging = Some(hit);
                return true;
            }
            Some(WidgetKind::Slider { value, .. }) => {
                let value = *value;
                events.extend(self.blur());
                self.knob(hit, value).press(p.x);
                self.dragging = Some(hit);
                events.extend(self.slide_to(hit, p));
                return true;
            }
            _ => {}
        }
        let is_field = self.widget(hit).is_some_and(Widget::is_focusable);
        if is_field {
            if self.focus == Some(hit) {
                // One click places the caret (and dragging selects), two select a word, three
                // everything.
                let now = Instant::now();
                let count = match self.last_click {
                    Some((at, q, n))
                        if now.duration_since(at) < MULTI_CLICK_TIME
                            && q.distance(p) < MULTI_CLICK_DISTANCE =>
                    {
                        n % 3 + 1
                    }
                    _ => 1,
                };
                self.last_click = Some((now, p, count));
                if let Some(index) = self.field_index_at(hit, p) {
                    match count {
                        1 => {
                            self.edit_field(hit, |e| e.move_to(index, false));
                            self.field_select = Some((hit, None));
                        }
                        2 => {
                            self.edit_field(hit, |e| e.select_word_at(index));
                            let word = self.field_editor(hit).map(|e| e.word_at(index));
                            self.field_select = word.map(|w| (hit, Some(w)));
                        }
                        _ => self.edit_field(hit, Editor::select_all),
                    }
                }
            } else {
                events.extend(self.focus(hit));
            }
        } else if !self.actionable(hit).and_then(|n| self.widget(n)).is_some_and(|w| w.keeps_focus) {
            events.extend(self.blur());
        }
        self.pressed = self.actionable(hit);
        // A field takes the press for its caret and selection: its glass stays put.
        if let Some((held, lens)) = self.pressed.filter(|_| !is_field).and_then(|n| self.press_target(n)) {
            self.press_glass(held, lens);
            self.press_anchor = Some((held, p));
        }
        true
    }

    fn field_editor(&self, node: NodeId) -> Option<&Editor> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(field) => Some(&field.editor),
            _ => None,
        }
    }

    /// The text index under `p` (logical px) in text field `node`.
    fn field_index_at(&self, node: NodeId, p: Vec2) -> Option<usize> {
        let Some(Widget { kind: WidgetKind::TextField(field), frame, .. }) = self.widget(node) else {
            return None;
        };
        let x = (p.x - frame.origin.x + field.scroll_x) * self.scale;
        Some(field.real_index(index_at(&field.buffer, x)))
    }

    fn is_toggle(&self, node: NodeId) -> bool {
        matches!(self.widget(node).map(|w| &w.kind), Some(WidgetKind::Toggle { .. }))
    }

    /// Which kind of knob control `node` is: 0 switch, 1 segmented control, 2 slider.
    fn knob_kind(&self, node: NodeId) -> Option<u8> {
        match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Toggle { .. }) => Some(0),
            Some(WidgetKind::Segmented { .. }) => Some(1),
            Some(WidgetKind::Slider { .. }) => Some(2),
            _ => None,
        }
    }

    /// Where the knob of `node` rests (its value): 0–1 along the travel.
    fn knob_rest(&self, node: NodeId) -> f32 {
        match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Toggle { on }) => f32::from(u8::from(*on)),
            Some(WidgetKind::Segmented { selected }) => self.segment_pos(node, *selected),
            Some(WidgetKind::Slider { value, .. }) => *value,
            _ => 0.0,
        }
    }

    /// A control about to be removed keeps its moving knob for a rebuilt twin.
    fn retire_knob(&mut self, node: NodeId, knob: Knob) {
        if self.theme.config().glass.reduce_motion || knob.is_settled() {
            return;
        }
        if let Some(kind) = self.knob_kind(node) {
            self.retired_knobs.push(RetiredKnob { kind, center: self.frame(node).center(), knob });
        }
    }

    /// After a rebuild: a new control of the same kind at (nearly) the place of a retired one
    /// continues its knob, which now springs to the new value from where it was.
    fn adopt_retired_knobs(&mut self) {
        if self.retired_knobs.is_empty() {
            return;
        }
        let mut retired = std::mem::take(&mut self.retired_knobs);
        let mut stack = vec![self.root];
        while let Some(node) = stack.pop() {
            stack.extend(self.tree.children(node).unwrap_or_default());
            let Some(kind) = self.knob_kind(node) else { continue };
            if self.knobs.contains_key(&node) {
                continue;
            }
            let at = self.frame(node).center();
            let best = retired
                .iter()
                .enumerate()
                .filter(|(_, r)| r.kind == kind && r.center.distance(at) < KNOB_ADOPT_DISTANCE)
                .min_by(|a, b| a.1.center.distance(at).total_cmp(&b.1.center.distance(at)))
                .map(|(i, _)| i);
            if let Some(i) = best {
                let mut knob = retired.swap_remove(i).knob;
                let rest = self.knob_rest(node);
                if knob.is_held() {
                    knob.release(rest);
                } else {
                    knob.go(rest);
                }
                self.knobs.insert(node, knob);
            }
        }
    }

    /// The knob state of a switch or slider, created at `pos` if it isn't animating yet.
    fn knob(&mut self, node: NodeId, pos: f32) -> &mut Knob {
        let spring = self.knob_spring();
        let reduce_motion = self.theme.config().glass.reduce_motion;
        let knob = self.knobs.entry(node).or_insert_with(|| Knob::new(pos, spring, reduce_motion));
        knob.configure(spring, reduce_motion);
        knob
    }

    /// The spring a knob travels on (`motion.switch`, in the kit's duration and bounce).
    fn knob_spring(&self) -> KitSpring {
        let motion = &self.theme.config().motion;
        if self.theme.config().glass.reduce_motion {
            KitSpring::new(0.15, 0.0)
        } else {
            let damping = self.theme.config().glass.damping(motion.switch.damping);
            let bounce = if damping <= 1.0 { 1.0 - damping } else { 1.0 / damping - 1.0 };
            KitSpring::new(motion.switch.response * motion.speed, bounce)
        }
    }

    /// (track size, knob size) of a switch, logical px.
    fn toggle_geometry() -> (Vec2, Vec2) {
        let knob_h = TOGGLE_SIZE.y - 2.0 * TOGGLE_INSET;
        (TOGGLE_SIZE, Vec2::new(knob_h * TOGGLE_KNOB_ASPECT, knob_h))
    }

    fn toggle_travel(&self, _node: NodeId) -> f32 {
        let (track, knob) = Self::toggle_geometry();
        track.x - 2.0 * TOGGLE_INSET - knob.x
    }

    fn is_segmented(&self, node: NodeId) -> bool {
        matches!(self.widget(node).map(|w| &w.kind), Some(WidgetKind::Segmented { .. }))
    }

    /// The knob position (0–1) of segment `index` of a segmented control.
    fn segment_pos(&self, node: NodeId, index: usize) -> f32 {
        let count = self.tree.children(node).map_or(1, |c| c.len());
        if count < 2 { 0.0 } else { index.min(count - 1) as f32 / (count - 1) as f32 }
    }

    /// Distance between the first and the last segment's centres (logical px).
    fn segment_travel(&self, node: NodeId) -> f32 {
        let children = self.tree.children(node).unwrap_or_default();
        match (children.first(), children.last()) {
            (Some(&a), Some(&b)) => (self.frame(b).center().x - self.frame(a).center().x).abs(),
            _ => 1.0,
        }
    }

    /// The selection pill of a segmented control at knob position `pos` (logical px):
    /// between two segments it takes the in-between position and width.
    fn segment_pill(&self, node: NodeId, pos: f32) -> Option<Rect> {
        let children = self.tree.children(node).unwrap_or_default();
        let n = children.len();
        if n == 0 {
            return None;
        }
        let f = pos.clamp(0.0, 1.0) * (n - 1) as f32;
        let i = (f.floor() as usize).min(n - 1);
        let j = (i + 1).min(n - 1);
        let t = f - i as f32;
        let (a, b) = (self.frame(children[i]), self.frame(children[j]));
        let width = a.size.x + (b.size.x - a.size.x) * t;
        let mut centre = a.center() + (b.center() - a.center()) * t;
        // Pulled past an end: the pill follows a little (the knob is rubber-banded).
        if pos < 0.0 || pos > 1.0 {
            let over = if pos < 0.0 { pos } else { pos - 1.0 };
            centre.x += over * self.segment_travel(node).max(width);
        }
        Some(Rect { origin: centre - Vec2::new(width, a.size.y) / 2.0, size: Vec2::new(width, a.size.y) })
    }

    /// Lets go of a held segmented control: a drag snaps to the nearest segment, a tap selects
    /// the segment under the pointer.
    fn release_segmented(&mut self, node: NodeId) -> Option<UiEvent> {
        let selected = match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Segmented { selected }) => *selected,
            _ => return None,
        };
        let children = self.tree.children(node).unwrap_or_default();
        let n = children.len().max(1);
        let tapped = self.pointer.and_then(|p| children.iter().position(|&c| self.frame(c).contains(p)));
        let knob = self.knobs.get_mut(&node)?;
        let moved = knob.release(0.0);
        let dragged_to = knob.projected;
        let index = if moved {
            ((dragged_to.clamp(0.0, 1.0) * (n - 1) as f32).round() as usize).min(n - 1)
        } else {
            tapped.unwrap_or(selected)
        };
        let target = if n < 2 { 0.0 } else { index as f32 / (n - 1) as f32 };
        if let Some(knob) = self.knobs.get_mut(&node) {
            knob.go(target);
        }
        if index == selected {
            return None;
        }
        if let Some(WidgetKind::Segmented { selected }) =
            self.tree.get_node_context_mut(node).map(|w| &mut w.kind)
        {
            *selected = index;
        }
        // A segment with an action reports that (settings rows); else the new index.
        match children.get(index).and_then(|&c| self.widget(c).and_then(|w| w.action.map(|a| (a, c)))) {
            Some((action, child)) => Some(UiEvent::Clicked { action, node: child }),
            None => Some(UiEvent::ValueChanged { node, value: index as f32 }),
        }
    }

    /// Lets go of a held switch or slider.
    fn release_knob(&mut self, node: NodeId) -> Option<UiEvent> {
        if self.is_segmented(node) {
            return self.release_segmented(node);
        }
        let on = match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Toggle { on }) => Some(*on),
            Some(WidgetKind::Slider { value, .. }) => {
                let value = *value;
                if let Some(knob) = self.knobs.get_mut(&node) {
                    knob.release(value);
                }
                return None;
            }
            _ => None,
        }?;
        let knob = self.knobs.get_mut(&node)?;
        let moved = knob.release(0.0);
        let dragged_to = knob.projected;
        let now_on = if moved { dragged_to > 0.5 } else { !on };
        knob.go(if now_on { 1.0 } else { 0.0 });
        if now_on == on {
            return None;
        }
        let value = if now_on { 1.0 } else { 0.0 };
        if let Some(WidgetKind::Toggle { on }) = self.tree.get_node_context_mut(node).map(|w| &mut w.kind) {
            *on = now_on;
        }
        Some(UiEvent::ValueChanged { node, value })
    }

    /// The value of `node` if it is a slider.
    fn slider_value(&self, node: NodeId) -> Option<f32> {
        match self.widget(node).map(|w| &w.kind) {
            Some(WidgetKind::Slider { value, .. }) => Some(*value),
            _ => None,
        }
    }

    /// Moves a slider's knob under the pointer.
    fn slide_to(&mut self, slider: NodeId, p: Vec2) -> Option<UiEvent> {
        let frame = self.frame(slider);
        let line =
            matches!(self.widget(slider).map(|w| &w.kind), Some(WidgetKind::Slider { line: true, .. }));
        let inset = if line { 0.0 } else { SLIDER_KNOB / 2.0 };
        let span = (frame.size.x - 2.0 * inset).max(1.0);
        let value = ((p.x - frame.origin.x - inset) / span).clamp(0.0, 1.0);
        match self.widget(slider).map(|w| &w.kind) {
            Some(WidgetKind::Slider { value: v, .. }) if (*v - value).abs() > f32::EPSILON => {
                self.set_value(slider, value);
                Some(UiEvent::ValueChanged { node: slider, value })
            }
            _ => None,
        }
    }

    /// Sets a toggle (> 0.5 is on) or slider (0–1) without emitting an event.
    /// Swaps an icon widget's glyph.
    pub fn set_icon(&mut self, node: NodeId, icon: axion_compositor::Icon) {
        if let Some(WidgetKind::Icon { icon: i, .. }) =
            self.tree.get_node_context_mut(node).map(|w| &mut w.kind)
        {
            *i = icon;
        }
    }

    /// Resizes an icon widget's glyph (logical px).
    pub fn set_icon_size(&mut self, node: NodeId, side: f32) {
        if let Some(WidgetKind::Icon { size, .. }) = self.tree.get_node_context_mut(node).map(|w| &mut w.kind)
            && (*size - side).abs() > f32::EPSILON
        {
            *size = side;
            let _ = self.tree.mark_dirty(node);
            self.needs_layout = true;
        }
    }

    /// The slider being dragged, if any.
    pub fn dragging(&self) -> Option<NodeId> {
        self.dragging
    }

    pub fn set_value(&mut self, node: NodeId, value: f32) {
        let target = if self.is_toggle(node) {
            (value > 0.5) as u8 as f32
        } else if self.is_segmented(node) {
            self.segment_pos(node, value.max(0.0).round() as usize)
        } else {
            value.clamp(0.0, 1.0)
        };
        if let Some(knob) = self.knobs.get_mut(&node) {
            knob.set(target);
        }
        match self.tree.get_node_context_mut(node).map(|w| &mut w.kind) {
            Some(WidgetKind::Toggle { on }) => *on = value > 0.5,
            Some(WidgetKind::Segmented { selected }) => *selected = value.max(0.0).round() as usize,
            Some(WidgetKind::Slider { value: v, .. }) => *v = value.clamp(0.0, 1.0),
            _ => {}
        }
    }

    fn field_key(&mut self, node: NodeId, key: &Key, m: Modifiers, events: &mut Vec<UiEvent>) {
        let word = m.ctrl;
        match key {
            Key::Named(name) => match name.as_str() {
                "Left" => self.edit_field(node, |e| e.move_left(m.shift, word)),
                "Right" => self.edit_field(node, |e| e.move_right(m.shift, word)),
                "Home" => self.edit_field(node, |e| e.home(m.shift)),
                "End" => self.edit_field(node, |e| e.end(m.shift)),
                "Backspace" if word => self.edit_field(node, Editor::backspace_word),
                "Backspace" => self.edit_field(node, Editor::backspace),
                "Delete" => self.edit_field(node, Editor::delete),
                "Enter" => {
                    let text = self.field_text(node).unwrap_or_default().to_owned();
                    events.push(UiEvent::Submitted { node, text });
                }
                "Escape" => {
                    events.push(UiEvent::Cancelled { node });
                    events.extend(self.blur());
                }
                _ => {}
            },
            Key::Char(c) if m.ctrl && !m.alt => {
                let selected = |ui: &Self| match ui.widget(node).map(|w| &w.kind) {
                    // Passwords never leave the field.
                    Some(WidgetKind::TextField(f)) if !f.secure => {
                        f.editor.selected_text().map(str::to_owned)
                    }
                    _ => None,
                };
                match c {
                    'a' => self.edit_field(node, Editor::select_all),
                    'c' => events.extend(selected(self).map(UiEvent::Copy)),
                    'x' => {
                        if let Some(text) = selected(self) {
                            events.push(UiEvent::Copy(text));
                            self.edit_field(node, Editor::backspace);
                        }
                    }
                    'v' => events.push(UiEvent::PasteRequested { node }),
                    _ => {}
                }
            }
            Key::Char(_) => {}
        }
    }

    /// The nearest glass at or above `node` (the surface a button sits on).
    fn glass_of(&self, mut node: NodeId) -> Option<NodeId> {
        loop {
            if matches!(self.widget(node)?.background, Background::Glass(_) | Background::TintedGlass(..)) {
                return Some(node);
            }
            node = self.tree.parent(node)?;
        }
    }

    /// What swells while `button` is held, and whether it is a lens: a button without a
    /// background lying on glass, or a small glass button, becomes a lens (its content rides
    /// along with it); anything else swells the glass it lies on as a group.
    /// Glass that is one element (`Widget::press_whole`) becomes one lens as a whole,
    /// whichever of its buttons is pressed.
    fn press_target(&self, button: NodeId) -> Option<(NodeId, bool)> {
        // Flat mode: nothing swells or becomes a lens; the button's own tint is the feedback.
        if self.theme.flat() {
            return None;
        }
        let widget = self.widget(button)?;
        if widget.feedback
            && let Some(whole) =
                self.glass_of(button).filter(|&g| self.widget(g).is_some_and(|w| w.press_whole))
        {
            return Some((whole, true));
        }
        match widget.background {
            Background::None if widget.feedback => self.glass_of(button).map(|_| (button, true)),
            Background::Glass(_) | Background::TintedGlass(..)
                if widget.feedback && widget.frame.size.max_element() <= LENS_BUTTON_MAX =>
            {
                Some((button, true))
            }
            _ => self.glass_of(button).map(|glass| (glass, false)),
        }
    }

    /// Starts the swell of held glass, or of a pressed button's lens.
    fn press_glass(&mut self, node: NodeId, lens: bool) {
        self.swell_glass(node, lens, 1.0, 1.0);
    }

    /// Hover: the glass under the pointer grows a little and brightens (a share of a press).
    fn hover_glass(&mut self, node: NodeId) {
        let Some((glass, true)) = self.press_target(node) else { return };
        if self.theme.flat() {
            return;
        }
        let feel = self.theme.config().motion.feel;
        let share = (feel.hover_scale - 1.0) / (feel.press_round_scale - 1.0).max(0.01);
        self.swell_glass(glass, true, share.clamp(0.0, 1.0), feel.hover_glow.clamp(0.0, 1.0));
    }

    /// The pointer left a hovered button: its glass settles back (unless it is being pressed).
    fn unhover_glass(&mut self, node: NodeId) {
        if self.pressed.is_some() {
            return;
        }
        let Some((glass, _)) = self.press_target(node) else { return };
        let out = self.press_out_spring();
        let jelly = self.jelly_spring();
        if let Some(press) = self.press_scale.get_mut(&glass)
            && !press.releasing
        {
            press.release();
            press.set_spring(out, jelly);
        }
    }

    /// `strength` scales the swell (1 = a press, less = a hover), `glow` is how clear and
    /// light the lens gets (0-1).
    fn swell_glass(&mut self, node: NodeId, lens: bool, strength: f32, glow: f32) {
        let frame = self.frame(node);
        let size = frame.size;
        let feel = self.theme.config().motion.feel;
        let still = self.widget(node).is_some_and(|w| w.press_in_place);
        // The glass follows the pointer a little (a button the finger carries), unless it is a
        // long element that only grows (the address field, a tab).
        let mut pull = if still { Vec2::ZERO } else { Vec2::splat(self.pull_limit()) };
        let swell = if lens {
            let mut grow = LENS_PRESS_GROW_PX;
            // A row nearly as long as the glass it lies on (a menu row) stays inside it along
            // its length, where it neither swells past nor follows the pointer out of it.
            let long = if size.x >= size.y { 0 } else { 1 };
            if size[long] >= LENS_ROW_ASPECT * size[1 - long]
                && let Some(glass) = self.tree.parent(node).and_then(|p| self.glass_of(p))
            {
                let g = self.frame(glass);
                let (lo, hi) = (
                    frame.origin[long] - g.origin[long],
                    (g.origin + g.size)[long] - (frame.origin + frame.size)[long],
                );
                grow = grow.min(lo.min(hi).max(0.0));
                pull[long] = 0.0;
            }
            (grow / (size.max_element() / 2.0).max(1.0)).min(feel.press_round_scale - 1.0)
        } else {
            // Only surfaces big in both directions (sheets, the sidebar) stay still; bars swell.
            if size.min_element() > PRESS_MAX_SIZE {
                return;
            }
            (feel.press_pill_grow_px / (size.max_element() / 2.0).max(1.0)).min(feel.press_pill_scale - 1.0)
        } * strength;
        // Round buttons arrive in ~`press_in_ms` (the fill is white at once, see the glow);
        // a held pill creeps to its size over `hold_pill_ms`. Nothing overshoots.
        let spring = self.press_in_spring(lens);
        let press = self.press_scale.entry(node).or_insert_with(|| Press {
            scale: Animated::new(1.0, spring),
            offset: [Animated::new(0.0, spring); 2],
            lens,
            held: Animated::new(0.0, spring),
            pull,
            distance: Animated::new(0.0, spring),
            dir: Vec2::X,
            held_for: 0.0,
            releasing: false,
        });
        press.held_for = 0.0;
        press.releasing = false;
        press.scale.spring = spring;
        press.offset.iter_mut().for_each(|a| a.spring = spring);
        press.distance.spring = spring;
        press.lens = lens;
        press.held.spring = KitSpring::new(PRESS_FILL_RESPONSE, 0.0);
        press.held.target = glow;
        press.pull = pull;
        press.scale.target = 1.0 + swell;
    }

    /// Lets held glass (or a lens) spring back.
    fn release_press(&mut self, node: NodeId) {
        let hold = self.theme.config().motion.tap_hold.max(0.0);
        let out = self.press_out_spring();
        let jelly = self.jelly_spring();
        if let Some(press) = self.press_scale.get_mut(&node) {
            if press.held_for < hold && !self.theme.config().glass.reduce_motion {
                // A tap, over within a frame or two: the swell is shown first (see `animate`).
                press.releasing = true;
            } else {
                press.release();
                press.set_spring(out, jelly);
            }
        }
    }

    /// While glass is held, it follows the pointer a little (rubber band) when dragged away.
    fn pull_glass(&mut self, p: Vec2) {
        let Some((glass, anchor)) = self.press_anchor else { return };
        // Reduce Motion: it swells in place and does not drift, but it still stretches.
        let still = self.theme.config().glass.reduce_motion;
        if let Some(press) = self.press_scale.get_mut(&glass) {
            let d = p - anchor;
            // The stretch follows how far the pointer is from where it went down (only along
            // the axes the glass may be pulled on), however little the glass itself follows.
            let free = Vec2::new(f32::from(press.pull.x > 0.0), f32::from(press.pull.y > 0.0));
            let reach = d * free;
            if reach.length() > 0.0 {
                press.dir = reach / reach.length();
            }
            press.distance.target = reach.length();
            let pulled = if still {
                Vec2::ZERO
            } else if press.pull.x == press.pull.y {
                axion_physics::rubber_band_vec(d, press.pull.x)
            } else {
                Vec2::new(
                    axion_physics::rubber_band(d.x, press.pull.x),
                    axion_physics::rubber_band(d.y, press.pull.y),
                )
            };
            press.offset[0].target = pulled.x;
            press.offset[1].target = pulled.y;
        }
    }

    /// The innermost visible glass under `p` in `within`'s subtree, leaving out `skip` (and
    /// what lies inside them): its frame as drawn (logical px), corner radius (clamped to the
    /// frame) and tint density. Popovers use it to find the glass they flow out of.
    pub fn glass_at(
        &self,
        within: NodeId,
        p: Vec2,
        skip: &[NodeId],
    ) -> Option<(Rect, f32, Option<GlassLevel>)> {
        self.glass_node_at(within, p, skip).map(|(_, frame, radius, level)| (frame, radius, level))
    }

    /// [`Ui::glass_at`] with the glass's node: popovers put it into their merge group.
    pub fn glass_node_at(
        &self,
        within: NodeId,
        p: Vec2,
        skip: &[NodeId],
    ) -> Option<(NodeId, Rect, f32, Option<GlassLevel>)> {
        if skip.contains(&within) || !self.is_visible(within) {
            return None;
        }
        let widget = self.widget(within)?;
        if widget.passthrough {
            return None;
        }
        for child in self.tree.children(within).unwrap_or_default().into_iter().rev() {
            if let Some(found) = self.glass_node_at(child, p, skip) {
                return Some(found);
            }
        }
        // Glass that only joins other glass (a popover's bridge) is not a surface of its own.
        if widget.bridge || !matches!(widget.background, Background::Glass(_) | Background::TintedGlass(..)) {
            return None;
        }
        let frame = widget.visual_frame.unwrap_or(widget.frame);
        let radius = widget.radius.min(frame.size.min_element() / 2.0);
        rounded_contains(frame, radius, p).then_some((within, frame, radius, widget.glass_density))
    }

    /// A kit spring (`motion.feel.*`: duration and bounce) at the configured speed.
    fn kit_spring(&self, spec: axion_config::BounceSpec) -> KitSpring {
        KitSpring::new(spec.duration * self.theme.config().motion.speed, spec.bounce)
    }

    /// The spring of the swell of a pressed round button (`round`) or a held pill: the kit's
    /// `PRESS_DOWN` (`motion.feel.press_down`), or the slow creep of `hold_pill_ms` (measured on
    /// iPadOS 26) for a pill.
    fn press_in_spring(&self, round: bool) -> KitSpring {
        if self.theme.config().glass.reduce_motion {
            return KitSpring::new(0.15, 0.0);
        }
        let feel = &self.theme.config().motion.feel;
        if round {
            return self.kit_spring(feel.press_down);
        }
        KitSpring::new(
            axion_config::Feel::response_for(feel.hold_pill_ms) * self.theme.config().motion.speed,
            0.0,
        )
    }

    /// The spring back to rest after a press: the kit's `PRESS_RELEASE`, with its little bounce
    /// (`motion.feel.press_release`).
    fn press_out_spring(&self) -> KitSpring {
        if self.theme.config().glass.reduce_motion {
            return KitSpring::new(0.15, 0.0);
        }
        self.kit_spring(self.theme.config().motion.feel.press_release)
    }

    /// The spring a stretched glass settles back on: the kit's `JELLY`.
    fn jelly_spring(&self) -> KitSpring {
        if self.theme.config().glass.reduce_motion {
            return KitSpring::new(0.15, 0.0);
        }
        self.kit_spring(self.theme.config().motion.feel.jelly)
    }

    /// How far held glass follows the pointer at most (logical px).
    fn pull_limit(&self) -> f32 {
        self.theme.config().glass.drag_follow_px.max(0.0)
    }

    /// Advances UI animations (glass press feedback). Call once per frame.
    pub fn animate(&mut self, dt: f32) {
        self.update_covers(dt);
        let hold = self.theme.config().motion.tap_hold.max(0.0);
        let out = self.press_out_spring();
        let jelly = self.jelly_spring();
        self.press_scale.retain(|_, press| {
            press.held_for += dt;
            if press.releasing && press.held_for >= hold {
                press.release();
                press.set_spring(out, jelly);
            }
            let moving = [
                press.scale.step(dt),
                press.held.step(dt),
                press.offset[0].step(dt),
                press.offset[1].step(dt),
                press.distance.step(dt),
            ];
            let resting = press.scale.target == 1.0
                && press.held.target == 0.0
                && press.offset.iter().all(|a| a.target == 0.0)
                && press.distance.target == 0.0;
            !(resting && !moving.contains(&true))
        });
        // A slider's knob is under the pointer while dragged; after a click on the track (or a
        // value set from outside) it springs to the value (snapping under Reduce Motion).
        let snap = self.theme.config().glass.reduce_motion;
        let sliders: Vec<(NodeId, f32)> =
            self.knobs.keys().filter_map(|&n| self.slider_value(n).map(|v| (n, v))).collect();
        for (node, value) in sliders {
            if let Some(knob) = self.knobs.get_mut(&node) {
                if knob.follow || snap {
                    knob.pos.snap(value);
                } else {
                    knob.go(value);
                }
            }
        }
        let tree = &self.tree;
        self.knobs.retain(|node, knob| {
            knob.step(dt);
            tree.get_node_context(*node).is_some() && !knob.is_settled()
        });
    }

    // ---- painting ----

    /// Appends this UI's layers (content and glass, in stacking order) to `layers`.
    pub fn paint<'a>(&'a self, layers: &mut Vec<Layer<'a>>) {
        // Each child of the root is its own plane (sidebar, bar, overlays…), painted completely
        // before the next one, so later planes cover earlier ones — including their text.
        for plane in self.tree.children(self.root).unwrap_or_default() {
            let mut stacks: Vec<Stack<'a>> = Vec::new();
            self.painting.set(Scheme::Default);
            self.plane_forced.set(false);
            self.paint_node(plane, 0, 1.0, 1.0, &mut stacks);
            self.flush(stacks, layers);
            self.painting.set(Scheme::Default);
        }
    }

    fn flush<'a>(&'a self, stacks: Vec<Stack<'a>>, layers: &mut Vec<Layer<'a>>) {
        let s = self.scale;
        // Stack k holds the glass that has k-1 glass ancestors, and the content sitting on it.
        // Glass is drawn in one pass per (thickness, opacity) group; only shapes in the same
        // pass flow into each other.
        for stack in stacks {
            let mut groups: Vec<GlassPass> = Vec::new();
            for item in &stack.glass {
                let key = (item.level, item.fade, item.tint, item.scheme);
                if !groups.contains(&key) {
                    groups.push(key);
                }
            }
            groups.sort_by_key(|(level, fade, tint, scheme)| {
                (*level as u8, (fade * GLASS_FADE_STEPS) as u32, tint.is_some(), *scheme as u8)
            });
            for (level, fade, tint, scheme) in groups {
                let theme = self.theme_of(scheme);
                let shapes: Vec<GlassShape> = stack
                    .glass
                    .iter()
                    .filter(|g| g.level == level && g.fade == fade && g.tint == tint && g.scheme == scheme)
                    .map(|g| g.shape)
                    .collect();
                let mut params = theme.glass(level, s);
                if let Some(tint) = tint {
                    // The kit's `Glass.regular.tint(colour)`: the primary action, stained glass.
                    let glass = theme.tinted_glass(tint).0;
                    params.material = params.material.tint(axion_compositor::axion_liquid::Color {
                        r: glass[0],
                        g: glass[1],
                        b: glass[2],
                        a: theme.config().glass.tinted_opacity.clamp(0.0, 1.0),
                    });
                }
                // Fading glass loses lensing, tone, tint, light and shadow together.
                params.presence = fade;
                layers.push(Layer::Glass { shapes, params });
            }
            let have_glass = !stack.glass.is_empty();
            let Stack { mut content, light_ink, dark_ink, after, .. } = stack;
            // Vibrancy only over glass this stack really draws: elsewhere (a flat card, a sheet
            // gone solid) the ink is ordinary content.
            let inks = [(light_ink, Blend::PlusLighter), (dark_ink, Blend::PlusDarker)];
            if have_glass {
                if !content.is_empty() {
                    layers.push(Layer::Content(content));
                }
                for (mut ink, blend) in inks {
                    if !ink.is_empty() {
                        ink.blend = blend;
                        layers.push(Layer::Content(ink));
                    }
                }
            } else {
                for (ink, _) in inks {
                    content.icons.extend(ink.icons);
                    content.text.extend(ink.text);
                }
                if !content.is_empty() {
                    layers.push(Layer::Content(content));
                }
            }
            layers.extend(after);
        }
    }

    /// `depth` = number of glass ancestors. A glass node goes to stack `depth + 1`, where its
    /// content is drawn on top of it.
    fn paint_node<'a>(
        &'a self,
        node: NodeId,
        depth: usize,
        inherited_alpha: f32,
        inherited_fade: f32,
        stacks: &mut Vec<Stack<'a>>,
    ) {
        // A dark plane may also be nested (the Playlist's black video area): its whole subtree
        // paints in the dark scheme.
        let (outer, outer_forced) = (self.painting.get(), self.plane_forced.get());
        if self.dark_planes.contains(&node) {
            self.painting.set(Scheme::Dark);
            self.plane_forced.set(true);
        } else if let Some(scheme) = self.adaptive_scheme(node, depth) {
            // Adaptive glass over content of the other lightness: it shows the other face, and
            // its labels and icons are drawn in that face's scheme.
            self.painting.set(scheme);
        }
        // A glass sheet under a popup is turning into a solid card, and so is the glass in it;
        // a popup inside the sheet (a dropdown) is glass of its own again.
        let outer_cover = self.covering.get();
        if let Some(widget) = self.widget(node) {
            if widget.popup != Popup::None {
                self.covering.set(0.0);
            } else if widget.popup_cover && self.sheet_solid_under_popup() {
                self.covering.set(outer_cover.max(self.covers.amount(node)));
            }
        }
        self.paint_node_inner(node, depth, inherited_alpha, inherited_fade, stacks);
        self.covering.set(outer_cover);
        self.painting.set(outer);
        self.plane_forced.set(outer_forced);
    }

    /// `glass.sheet_under_popup` is `solid` and there is glass to turn (not flat mode).
    fn sheet_solid_under_popup(&self) -> bool {
        self.theme.config().glass.sheet_under_popup == axion_config::SheetUnderPopup::Solid
            && !self.paint_theme().flat()
    }

    fn paint_node_inner<'a>(
        &'a self,
        node: NodeId,
        depth: usize,
        inherited_alpha: f32,
        inherited_fade: f32,
        stacks: &mut Vec<Stack<'a>>,
    ) {
        if !self.is_visible(node) {
            return;
        }
        let Some(widget) = self.widget(node) else { return };
        // `fade` (opacity) applies to everything; `alpha` additionally dims disabled content.
        let fade = inherited_fade * widget.opacity;
        if fade <= MIN_VISIBLE {
            return;
        }
        while stacks.len() <= depth + 1 {
            stacks.push(Stack::default());
        }
        let s = self.scale;
        let theme = self.paint_theme();
        let frame = widget.frame;
        let px = Rect { origin: frame.origin * s, size: frame.size * s };
        let radius = widget.radius.min(frame.size.min_element() / 2.0) * s;
        // The background may be animated separately from the layout (see `visual_frame`).
        let (bg_px, bg_radius) = match widget.visual_frame {
            Some(v) => (
                Rect { origin: v.origin * s, size: v.size * s },
                widget.radius.min(v.size.min_element() / 2.0) * s,
            ),
            None => (px, radius),
        };
        // Disabled widgets dim themselves and everything inside them.
        let dim = inherited_alpha * if widget.enabled { 1.0 } else { DISABLED_ALPHA };
        let alpha = dim * fade;
        let faded = |mut c: [f32; 4]| {
            c[3] *= fade;
            c
        };

        // Held glass swells and leans toward the pointer; its content moves with it.
        let flat = theme.flat();
        let press_xf = self.press_scale.get(&node).filter(|_| !flat).map(|press| {
            let offset = Vec2::new(press.offset[0].value, press.offset[1].value) * s;
            // The stretch grows with the pointer's distance but resists more and more; its
            // limit is what a pull used to reach at most (and never more than the glass's
            // size allows: wide bars barely stretch).
            let glass = &self.theme.config().glass;
            let limit = glass
                .drag_stretch_max()
                .min(PULL_STRETCH * self.pull_limit() * s / bg_px.size.max_element().max(1.0));
            // UIScrollView's rubber band over the glass's own size, but at least
            // `glass.drag_range_min` (its "range"): small buttons need a long pull.
            let range = (bg_px.size.max_element() / s).max(glass.drag_range_min());
            let e = axion_physics::drag_stretch(press.distance.value, limit, range, glass.rubber_band_c());
            let (angle, lin) = stretch_matrix(press.dir, e, press.scale.value);
            // Everything inside the glass (icons, labels, nested glass, at any depth) is a
            // texture painted on it: it undergoes the glass's own transform about the glass's
            // centre (`lin`: swell and stretch) and moves with the glass's centre (`offset`).
            PressXf {
                scale: press.scale.value,
                offset,
                stretch: Vec2::new(1.0 + e, 1.0 / (1.0 + e)),
                angle,
                lin,
                text_scale: lin.x_axis.x.abs(),
                carry: Some(Carry { from: bg_px.center(), to: bg_px.center() + offset }),
            }
        });
        // How far a lens has formed (0 at rest, 1 held): it lightens with it.
        // Reduce Transparency: opaque glass has no clearer lens to show, so a pressed button
        // keeps its plain highlight (the lens still swells).
        let opaque = self.theme.config().glass.reduce_transparency || flat;
        let lens_glow = self.press_scale.get(&node).filter(|p| p.lens).map(|press| {
            let t = press.held.value.clamp(0.0, 1.0);
            if opaque { 0.0 } else { LENS_PRESS_GLOW[usize::from(theme.dark)] * t }
        });
        // A lens of a button without glass of its own is drawn in the pass of the glass it
        // lies on, so it flows out of it; inside a clipped list it would be a pass of its own,
        // so there the button keeps its plain highlight.
        let lens_on = match widget.background {
            Background::None if lens_glow.is_some() && self.painting_clipped.get() == 0 => {
                self.tree.parent(node).and_then(|p| self.glass_of(p)).and_then(|g| self.widget(g))
            }
            _ => None,
        };
        let lensed = lens_glow.is_some()
            && (lens_on.is_some()
                || matches!(widget.background, Background::Glass(_) | Background::TintedGlass(..)));
        let press_xf = press_xf.filter(|_| lensed || lens_glow.is_none());
        // Far outside a scrolled list's visible part: the row and everything in it is cut away
        // (nothing moves it in: not held, not animating its frame).
        if press_xf.is_none() && widget.visual_frame.is_none() && self.far_outside_clip(px) {
            return;
        }
        let mark = press_xf.as_ref().map(|_| marks(stacks));
        // An animated background carries its content along (mapped from the layout frame onto
        // it), and the content fades with the background's growth: both share one value.
        let (frame_xf, reveal) = match widget.visual_frame {
            Some(_) if px.size.min_element() > 0.0 => {
                let ratio = bg_px.size / px.size;
                let xf = PressXf {
                    scale: 1.0,
                    offset: Vec2::ZERO,
                    stretch: Vec2::ONE,
                    angle: 0.0,
                    lin: Mat2::from_diagonal(ratio),
                    text_scale: ratio.min_element(),
                    carry: Some(Carry { from: px.center(), to: bg_px.center() }),
                };
                let (from, to) =
                    (theme.config().motion.content_reveal_from, theme.config().motion.content_reveal_to);
                let t = ((ratio.min_element() - from) / (to - from).max(1e-3)).clamp(0.0, 1.0);
                (Some(xf), t * t * (3.0 - 2.0 * t))
            }
            _ => (None, 1.0),
        };
        let frame_mark = frame_xf.as_ref().map(|_| marks(stacks));
        let child_fade = fade * reveal;
        let mut child_depth = depth;
        let content = &mut stacks[depth].content;
        // Glass in a clipped subtree (a scrolled settings page) cannot be cut to the clip: where
        // it is not wholly inside it, it is a flat card (clipped like any content) or, wholly
        // outside, nothing.
        let glass_clipped = self.clip_stack.borrow().last().is_some_and(|c| !contains_rect(*c, bg_px));
        let glass_unseen = self.clip_stack.borrow().last().is_some_and(|c| {
            let hit = clip(bg_px, *c);
            hit.size.x <= 0.0 || hit.size.y <= 0.0
        });
        // How far the glass here has turned into a solid card (a sheet under a popup).
        let covering = self.covering.get();
        match widget.background {
            Background::Glass(_) | Background::TintedGlass(..) if glass_unseen => {
                child_depth = depth + 1;
            }
            Background::Glass(_) | Background::TintedGlass(..)
                if flat || glass_clipped || covering >= SOLID_AT =>
            {
                // No glass: the same surface as a plain card (see `Theme::flat_paint`).
                // A bare group draws nothing and is no surface for what lies in it.
                if widget.flat_role == FlatRole::Bare {
                    child_depth = depth;
                } else {
                    self.paint_flat_card(widget, theme, bg_px, bg_radius, fade, depth, stacks);
                    child_depth = depth + 1;
                }
            }
            Background::Glass(_) | Background::TintedGlass(..) => {
                let (level, tint) = match widget.background {
                    Background::TintedGlass(level, paint) => (level, Some(theme.color(paint))),
                    Background::Glass(level) => (level, None),
                    _ => unreachable!("matched above"),
                };
                let mut shape = GlassShape::rounded_rect(bg_px.center(), bg_px.size * 0.5, bg_radius);
                shape.shadow = glass_shadow(widget, theme);
                // Glass only connects with the members of its own merge group; every other
                // shape is a drop of its own, however close its neighbours are.
                shape.group = self.shape_group(widget);
                if widget.bridge {
                    shape.role = GlassRole::Bridge;
                }
                if let Some(xf) = &press_xf {
                    shape.center += xf.offset;
                    shape.half_size *= xf.scale;
                    shape.corner_radius *= xf.scale;
                    shape.stretch = xf.stretch;
                    shape.stretch_angle = xf.angle;
                }
                shape.glow = lens_glow.unwrap_or(0.0);
                // Turning solid: the glass fades (blur, tint, refraction and light together)
                // as the card comes in over it, then only the card is left.
                let glass_fade = fade * (1.0 - covering);
                if glass_fade > MIN_VISIBLE {
                    stacks[depth + 1].glass.push(GlassItem {
                        level,
                        fade: quantize_fade(glass_fade),
                        tint,
                        shape,
                        scheme: self.painting.get(),
                    });
                }
                // Everything this glass owns that sits behind its content (its backing plate, the
                // solid card it turns into under a popup, the veil) is painted here in its
                // layout space, inside the node's subtree: the carry below applies the glass's
                // own transform (swell, pull, stretch, drip growth) to all of it together with
                // the glass shape and the content, so no plate stays behind when glass moves.
                let (surface, surface_radius) = (bg_px, bg_radius);
                if let Some(backing) = widget.backing.filter(|_| glass_fade > MIN_VISIBLE) {
                    let (paint, opacity, softness) = match backing {
                        Backing::Soft { paint, opacity, blur } => (paint, opacity, blur),
                        Backing::Card { paint, opacity } => (paint, opacity, 0.0),
                    };
                    let mut color = theme.color(paint);
                    color[3] *= opacity * glass_fade;
                    stacks[depth + 1].content.quads.push(
                        Quad { softness: softness * s, ..Quad::fill(surface, surface_radius, color) }
                            .as_backing(),
                    );
                }
                if covering > MIN_VISIBLE && widget.flat_role != FlatRole::Bare {
                    let from = stacks[depth + 1].content.quads.len();
                    self.paint_flat_card(
                        widget,
                        theme,
                        surface,
                        surface_radius,
                        fade * covering,
                        depth,
                        stacks,
                    );
                    // The card's fill replaces the glass in place: it is the glass's backing.
                    for q in &mut stacks[depth + 1].content.quads[from..] {
                        q.backing = q.softness == 0.0 && q.ring == 0.0;
                    }
                }
                if widget.popup_cover
                    && self.theme.config().glass.sheet_under_popup == axion_config::SheetUnderPopup::Dim
                {
                    // A veil over the sheet's glass, under its content.
                    let veil = self.theme.config().glass.sheet_dim_opacity.clamp(0.0, 1.0)
                        * self.covers.amount(node)
                        * fade;
                    if veil > MIN_VISIBLE {
                        stacks[depth + 1]
                            .content
                            .quads
                            .push(Quad::fill(surface, surface_radius, [0.0, 0.0, 0.0, veil]).as_backing());
                    }
                }
                child_depth = depth + 1;
            }
            // A soft plate only helps text over glass; a flat card is solid already.
            Background::Soft(..) if flat => {}
            Background::Soft(paint, opacity, blur) => {
                let mut color = theme.color(paint);
                color[3] *= opacity * fade;
                content
                    .quads
                    .push(Quad { softness: blur * s, ..Quad::fill(bg_px, bg_radius, color) }.as_backing());
            }
            Background::Fill(paint, opacity) => {
                if let Some(shadow) = widget.shadow {
                    let (dy, blur, opacity) =
                        theme.flat_shadow_if_flat(shadow.offset_y, shadow.blur, shadow.opacity);
                    content.quads.push(Quad::shadow(
                        bg_px,
                        bg_radius,
                        dy * s,
                        blur * s,
                        [0.0, 0.0, 0.0, opacity * fade],
                    ));
                }
                let mut color = theme.color(paint);
                color[3] *= opacity * fade;
                content.quads.push(Quad::fill(bg_px, bg_radius, color));
            }
            Background::None => {
                if let (Some(glass), Some(xf)) = (lens_on, &press_xf)
                    && depth > 0
                {
                    let (level, tint) = match glass.background {
                        Background::TintedGlass(level, paint) => (level, Some(theme.color(paint))),
                        Background::Glass(level) => (level, None),
                        _ => unreachable!("glass_of returns glass"),
                    };
                    let mut shape = GlassShape::rounded_rect(
                        bg_px.center() + xf.offset,
                        bg_px.size * 0.5 * xf.scale,
                        bg_radius * xf.scale,
                    );
                    shape.stretch = xf.stretch;
                    shape.stretch_angle = xf.angle;
                    shape.shadow = glass_shadow(glass, theme);
                    shape.glow = lens_glow.unwrap_or(0.0);
                    stacks[depth].glass.push(GlassItem {
                        level,
                        fade: quantize_fade(fade),
                        tint,
                        shape,
                        scheme: self.painting.get(),
                    });
                }
            }
        }

        // Buttons: selected / hover / pressed feedback. Switches, segmented controls and sliders
        // have their own knob as feedback: no highlight plate behind them, even with an action.
        let content = &mut stacks[child_depth].content;
        let own_feedback = matches!(
            widget.kind,
            WidgetKind::Toggle { .. } | WidgetKind::Segmented { .. } | WidgetKind::Slider { .. }
        );
        if widget.action.is_some() && widget.enabled && !own_feedback {
            let label = theme.color(Paint::Label);
            if widget.selected {
                let surface = theme.color(Paint::Surface);
                content.quads.push(Quad::shadow(px, radius, 1.0 * s, 4.0 * s, [0.0, 0.0, 0.0, 0.08 * fade]));
                content.quads.push(Quad::fill(px, radius, faded([surface[0], surface[1], surface[2], 0.7])));
            }
            let feedback = if !widget.feedback {
                0.0
            } else if lensed && !opaque {
                // The button is glass: its lens is the feedback.
                0.0
            } else if !opaque
                && matches!(widget.background, Background::Glass(_) | Background::TintedGlass(..))
            {
                // A glass button at rest under the pointer (no lens yet): never a grey plate on
                // the glass (a 7 % white fill is +18 levels on black, a visible disc). Glass
                // reacts only through its lens when pressed.
                0.0
            } else if !opaque
                && self.pressed == Some(node)
                && self.press_target(node).is_some_and(|(glass, lens)| lens && glass != node)
            {
                // A button in glass that is pressed as a whole: the whole lens is the feedback.
                0.0
            } else if self.pressed == Some(node) {
                PRESS_ALPHA
            } else if self.hover == Some(node) && self.pressed.is_none() && widget.hover_fill {
                // While a button is held, others under the pointer don't light up.
                HOVER_ALPHA
            } else {
                0.0
            };
            if feedback > 0.0 {
                content.quads.push(Quad::fill(px, radius, faded([label[0], label[1], label[2], feedback])));
            }
        }

        match &widget.kind {
            WidgetKind::Container => {}
            WidgetKind::Label(label) => {
                let mut color = theme.color(label.paint);
                color[3] *= alpha;
                let (_, h) = measure(&label.buffer);
                let top = px.origin.y + ((px.size.y - h) / 2.0).max(0.0);
                let area = text_area(&label.buffer, px.origin.x, top, px, color);
                match self.ink_of(label.paint, child_depth) {
                    Some(Ink::Light) => stacks[child_depth].light_ink.text.push(area),
                    Some(Ink::Dark) => stacks[child_depth].dark_ink.text.push(area),
                    None => content.text.push(area),
                }
            }
            WidgetKind::Icon { icon, weight, size, paint } => {
                let mut color = theme.color(*paint);
                color[3] *= alpha;
                let side = size * s;
                let origin = (px.center() - Vec2::splat(side / 2.0)).round();
                let draw = IconDraw {
                    icon: *icon,
                    weight: theme.icon_weight(*weight),
                    rect: Rect { origin, size: Vec2::splat(side) },
                    color,
                    rotation: widget.rotation,
                };
                match self.ink_of(*paint, child_depth) {
                    Some(Ink::Light) => stacks[child_depth].light_ink.icons.push(draw),
                    Some(Ink::Dark) => stacks[child_depth].dark_ink.icons.push(draw),
                    None => content.icons.push(draw),
                }
            }
            WidgetKind::Progress { value, paint } => {
                if *value > 0.0 && *value < 1.0 {
                    let bar = Rect { origin: px.origin, size: Vec2::new(px.size.x * value, px.size.y) };
                    content.quads.push(Quad::fill(bar, px.size.y / 2.0, faded(theme.color(*paint))));
                }
            }
            WidgetKind::TextField(field) => {
                self.paint_field(node, field, px, &mut stacks[child_depth].content);
            }
            WidgetKind::Image { view: Some(view), size, crop } => {
                // Cover the frame, cropping the texture's bottom (or sides) if aspects differ.
                let tex = Vec2::new(size.0 as f32, size.1 as f32);
                let scale = (px.size / tex).max_element();
                let visible = (px.size / (tex * scale)).min(Vec2::ONE);
                let uv =
                    crop.unwrap_or(Rect { origin: Vec2::new((1.0 - visible.x) / 2.0, 0.0), size: visible });
                content.images.push(ImageDraw { texture: view, rect: px, uv, radius, opacity: alpha });
            }
            WidgetKind::Image { view: None, .. } => {}
            WidgetKind::Segmented { selected } => {
                let held = self.knobs.get(&node);
                let pos = held.map_or_else(|| self.segment_pos(node, *selected), |k| k.pos.value);
                let lens = held.map_or(0.0, |k| k.lens().clamp(0.0, 1.0));
                if let Some(pill) = self.segment_pill(node, pos) {
                    let surface = theme.color(Paint::Surface);
                    let rest = [surface[0], surface[1], surface[2], SEGMENT_PILL_OPACITY];
                    let rect = Rect { origin: pill.origin * s, size: pill.size * s };
                    let stretch = self.knob_stretch(held, px.size.x);
                    self.paint_pill(rect, rest, lens, stretch, glow_of(held), fade, depth, stacks);
                }
            }
            WidgetKind::Toggle { on } => {
                let held = self.knobs.get(&node);
                let pos = held.map_or(if *on { 1.0 } else { 0.0 }, |k| k.pos.value);
                let lens = held.map_or(0.0, |k| k.lens().clamp(0.0, 1.0));
                // The track blends from grey to the accent with the knob's position.
                let t = pos.clamp(0.0, 1.0);
                let off = theme.color(Paint::Label);
                let accent = SWITCH_ON;
                let mix = |a: f32, b: f32| a + (b - a) * t;
                let track = faded([
                    mix(off[0], accent[0]),
                    mix(off[1], accent[1]),
                    mix(off[2], accent[2]),
                    mix(0.16, 1.0),
                ]);
                let (track_size, knob_size) = Self::toggle_geometry();
                let size = track_size * s;
                let origin = px.origin + (px.size - size) / 2.0;
                content.quads.push(Quad::fill(Rect { origin, size }, size.y / 2.0, track));
                let knob = knob_size * s;
                let travel = size.x - 2.0 * TOGGLE_INSET * s - knob.x;
                let center = Vec2::new(
                    origin.x + TOGGLE_INSET * s + knob.x / 2.0 + travel * pos,
                    origin.y + size.y / 2.0,
                );
                let stretch = self.knob_stretch(held, travel);
                self.paint_knob(center, knob, lens, stretch, glow_of(held), fade, depth, true, stacks);
            }
            WidgetKind::Slider { value, line: true } => {
                let held = self.knobs.get(&node);
                let lens = held.map_or(0.0, |k| k.lens().clamp(0.0, 1.0));
                // Where the knob is (it springs to a clicked place), not only the value.
                let value = &held.map_or(*value, |k| k.pos.value.clamp(0.0, 1.0));
                let rest = widget.track.unwrap_or(LINE_SLIDER);
                let swollen = widget.track.map_or(LINE_SLIDER_HELD, |t| t * LINE_SLIDER_SWELL);
                let h = (rest + (swollen - rest) * lens) * s;
                let y = px.origin.y + px.size.y / 2.0;
                let track = Rect::new(px.origin.x, y - h / 2.0, px.size.x, h);
                let label = theme.color(Paint::Label);
                content.quads.push(Quad::fill(track, h / 2.0, faded([label[0], label[1], label[2], 0.28])));
                let filled = Rect { size: Vec2::new(px.size.x * value, h), ..track };
                content.quads.push(Quad::fill(filled, h / 2.0, faded([label[0], label[1], label[2], 0.95])));
                // A dragged slider's fill end is a glass lens (no knob at rest).
                if lens > MIN_VISIBLE {
                    let stretch = self.knob_stretch(held, px.size.x);
                    let center = Vec2::new(px.origin.x + px.size.x * value, y);
                    let side = rest.max(LINE_SLIDER) * LINE_LENS * s;
                    self.paint_knob(
                        center,
                        Vec2::splat(side),
                        lens,
                        stretch,
                        glow_of(held),
                        fade,
                        depth,
                        false,
                        stacks,
                    );
                }
            }
            WidgetKind::Slider { value, line: false } => {
                let knob = SLIDER_KNOB * s;
                let inset = knob / 2.0;
                let y = px.origin.y + px.size.y / 2.0;
                let track_h = SLIDER_TRACK * s;
                let width = (px.size.x - 2.0 * inset).max(0.0);
                let track = Rect::new(px.origin.x + inset, y - track_h / 2.0, width, track_h);
                let label = theme.color(Paint::Label);
                content.quads.push(Quad::fill(
                    track,
                    track_h / 2.0,
                    faded([label[0], label[1], label[2], 0.15]),
                ));
                let held = self.knobs.get(&node);
                let lens = held.map_or(0.0, |k| k.lens().clamp(0.0, 1.0));
                // Where the knob is (it springs to a clicked place), not only the value.
                let value = &held.map_or(*value, |k| k.pos.value.clamp(0.0, 1.0));
                let filled = Rect { size: Vec2::new(width * value, track_h), ..track };
                content.quads.push(Quad::fill(filled, track_h / 2.0, faded(theme.color(Paint::Accent))));
                let stretch = self.knob_stretch(held, width);
                let center = Vec2::new(px.origin.x + inset + width * value, y);
                self.paint_knob(
                    center,
                    Vec2::splat(knob),
                    lens,
                    stretch,
                    glow_of(held),
                    fade,
                    depth,
                    true,
                    stacks,
                );
            }
        }

        // Glass shapes of the subtree start after this node's own (already placed).
        let glass_mark = (press_xf.is_some() || frame_xf.is_some()).then(|| marks(stacks));
        if widget.clip {
            // The subtree as its own layers, each cut to this widget's frame.
            let mut sub: Vec<Stack<'a>> = Vec::new();
            self.painting_clipped.set(self.painting_clipped.get() + 1);
            {
                let mut stack = self.clip_stack.borrow_mut();
                let cut = stack.last().map_or(px, |outer| clip(px, *outer));
                stack.push(cut);
            }
            for child in self.child_ids(node) {
                self.paint_node(child, child_depth, dim, child_fade, &mut sub);
            }
            self.painting_clipped.set(self.painting_clipped.get() - 1);
            self.clip_stack.borrow_mut().pop();
            let mut layers = Vec::new();
            self.flush(sub, &mut layers);
            for layer in &mut layers {
                if let Layer::Content(content) = layer {
                    // A clipped box inside a clipped page (release notes in Settings) keeps its
                    // own clip, cut to this one's.
                    content.clip = Some(content.clip.map_or(px, |inner| clip(inner, px)));
                }
            }
            stacks[child_depth].after.extend(layers);
            Self::carry_subtree(
                stacks,
                press_xf,
                mark,
                frame_xf,
                frame_mark,
                glass_mark.as_deref(),
                child_depth,
            );
            return;
        }
        for child in self.child_ids(node) {
            self.paint_node(child, child_depth, dim, child_fade, stacks);
        }
        Self::carry_subtree(stacks, press_xf, mark, frame_xf, frame_mark, glass_mark.as_deref(), child_depth);
    }

    /// Carries everything a subtree painted along with its root: the animated background
    /// (`visual_frame`: popover, menu, sheet opening) and then a held glass's swell and pull.
    /// Content, nested glass (any depth) and clipped lists all move together.
    fn carry_subtree(
        stacks: &mut [Stack<'_>],
        press_xf: Option<PressXf>,
        mark: Option<Vec<Mark>>,
        frame_xf: Option<PressXf>,
        frame_mark: Option<Vec<Mark>>,
        glass_mark: Option<&[Mark]>,
        child_depth: usize,
    ) {
        if let (Some(xf), Some(mark)) = (frame_xf, frame_mark) {
            transform_since(stacks, &mark, glass_mark, &xf, child_depth);
        }
        if let (Some(xf), Some(mark)) = (press_xf, mark) {
            transform_since(stacks, &mark, glass_mark, &xf, child_depth);
        }
    }

    /// A glass background painted without glass (flat mode): a solid card with a hairline border
    /// and a soft shadow, in the plane's content at the glass's stacking position (glass on glass
    /// is an inset instead, see `Theme::flat_paint`). Bridges between shapes aren't drawn.
    #[allow(clippy::too_many_arguments)]
    fn paint_flat_card(
        &self,
        widget: &Widget,
        theme: &Theme,
        rect: Rect,
        radius: f32,
        fade: f32,
        depth: usize,
        stacks: &mut [Stack<'_>],
    ) {
        if widget.bridge {
            return;
        }
        let nested = depth > 0;
        let (level, tint) = match widget.background {
            Background::TintedGlass(level, paint) => (level, Some(theme.color(paint))),
            Background::Glass(level) => (level, None),
            _ => return,
        };
        // A panel that carries text (a popover on the bar's thin glass) is as solid as its
        // density says: with no blur behind it, anything less would show the page through.
        let level = if level == GlassLevel::Lens { level } else { widget.glass_density.unwrap_or(level) };
        let s = self.scale;
        let paint = match (tint, widget.flat_role) {
            (Some(tint), _) => theme.flat_tinted(tint),
            (None, FlatRole::Field) => theme.flat_paint(level, true),
            (None, FlatRole::Raised) => theme.flat_raised(),
            (None, _) => theme.flat_paint(level, nested),
        };
        let faded = |mut c: [f32; 4]| {
            c[3] *= fade;
            c
        };
        let content = &mut stacks[depth + 1].content;
        if paint.shadow[3] > 0.0 && paint.shadow_blur > 0.0 {
            // A plain shadow, not `card_shadow`: a knockout trims the shadow where its own
            // (offset) shape lies, which leaves a bright crescent of the backdrop under a card
            // (very visible over video). A flat card is >= 94% opaque: nothing shows through it.
            content.quads.push(Quad::shadow(
                rect,
                radius,
                paint.shadow_dy * s,
                paint.shadow_blur * s,
                faded(paint.shadow),
            ));
        }
        content.quads.push(Quad::fill(rect, radius, faded(paint.fill)));
        if paint.border[3] > 0.0 {
            content.quads.push(Quad::ring(rect, radius, (FLAT_BORDER * s).max(1.0), faded(paint.border)));
        }
    }

    /// How far a held knob's lens stretches along its travel (`travel_px`, physical px): the
    /// kit's own jelly (it stretches with the drag's velocity), and, on top, how far the pointer
    /// is pulled past the ends of the travel, on the saturating drag curve (up to
    /// `glass.drag_stretch_max`, a little more for a long lens).
    fn knob_stretch(&self, knob: Option<&knob::Knob>, travel_px: f32) -> f32 {
        let Some(k) = knob else { return 0.0 };
        let glass = &self.theme.config().glass;
        let over_px = k.over * travel_px / self.scale;
        let by_pull = axion_physics::drag_stretch(
            over_px,
            glass.drag_stretch_max() * LENS_SQUASH_RATIO,
            (travel_px / self.scale).max(glass.drag_range_min()),
            glass.rubber_band_c(),
        );
        k.stretch().max(by_pull)
    }

    /// A switch or slider knob (physical px): opaque white at rest (a line slider has
    /// none: `rest_knob` off), a clear glass lens while held (`lens` 0→1), stretched along fast
    /// motion.
    #[allow(clippy::too_many_arguments)]
    fn paint_knob(
        &self,
        center: Vec2,
        knob: Vec2,
        lens: f32,
        stretch: f32,
        glow: f32,
        fade: f32,
        depth: usize,
        rest_knob: bool,
        stacks: &mut [Stack<'_>],
    ) {
        let s = self.scale;
        // Flat mode: a plain knob that never swells into a lens.
        let lens = if self.theme.flat() { 0.0 } else { lens };
        let grow = Vec2::ONE + (LENS_GROWTH - Vec2::ONE) * lens;
        let stretch = stretch * lens;
        let size = knob * grow * Vec2::new(1.0 + stretch, 1.0 / (1.0 + stretch).sqrt());
        let rect = Rect { origin: center - size / 2.0, size };
        let radius = size.y / 2.0;
        // The opaque knob fades out as the lens forms, and back in as it frosts over.
        let opaque = if rest_knob { (1.0 - lens) * fade } else { 0.0 };
        if opaque > MIN_VISIBLE {
            let content = &mut stacks[depth].content;
            let (dy, blur, alpha) = self.paint_theme().flat_shadow_if_flat(2.0, 6.0, 0.18);
            content.quads.push(Quad::shadow(rect, radius, dy * s, blur * s, [0.0, 0.0, 0.0, alpha * opaque]));
            content.quads.push(Quad::fill(rect, radius, [1.0, 1.0, 1.0, opaque]));
        }
        let glass = lens * fade;
        if glass > MIN_VISIBLE {
            let shape = GlassShape { glow, ..GlassShape::rounded_rect(center, size / 2.0, radius) };
            stacks[depth + 1].glass.push(GlassItem {
                level: GlassLevel::Lens,
                fade: quantize_fade(glass),
                tint: None,
                shape,
                scheme: self.painting.get(),
            });
        }
    }

    /// A segmented control's selection pill (physical px): `rest` colour at rest, a glass lens
    /// (grown like a held switch knob) while held.
    #[allow(clippy::too_many_arguments)]
    fn paint_pill(
        &self,
        rect: Rect,
        rest: [f32; 4],
        lens: f32,
        stretch: f32,
        glow: f32,
        fade: f32,
        depth: usize,
        stacks: &mut [Stack<'_>],
    ) {
        let s = self.scale;
        let lens = if self.theme.flat() { 0.0 } else { lens };
        let grow = Vec2::ONE + (Vec2::new(1.12, 1.25) - Vec2::ONE) * lens;
        let size = rect.size * grow * Vec2::new(1.0 + stretch * lens, 1.0 / (1.0 + stretch * lens).sqrt());
        let center = rect.center();
        let radius = size.y / 2.0;
        let r = Rect { origin: center - size / 2.0, size };
        let opaque = (1.0 - lens) * fade;
        if opaque > MIN_VISIBLE {
            let content = &mut stacks[depth].content;
            let (dy, blur, alpha) = self.paint_theme().flat_shadow_if_flat(1.0, 4.0, 0.10);
            content.quads.push(Quad::shadow(r, radius, dy * s, blur * s, [0.0, 0.0, 0.0, alpha * opaque]));
            content.quads.push(Quad::fill(r, radius, [rest[0], rest[1], rest[2], rest[3] * opaque]));
        }
        let glass = lens * fade;
        if glass > MIN_VISIBLE {
            let shape = GlassShape { glow, ..GlassShape::rounded_rect(center, size / 2.0, radius) };
            stacks[depth + 1].glass.push(GlassItem {
                level: GlassLevel::Lens,
                fade: quantize_fade(glass),
                tint: None,
                shape,
                scheme: self.painting.get(),
            });
        }
    }

    fn paint_field<'a>(
        &'a self,
        node: NodeId,
        field: &'a widget::TextField,
        px: Rect,
        content: &mut Content<'a>,
    ) {
        let s = self.scale;
        let theme = self.paint_theme();
        let focused = self.focus == Some(node);
        let empty = field.editor.text().is_empty();
        let (_, h) = measure(&field.buffer);
        let top = px.origin.y + ((px.size.y - h) / 2.0).max(0.0);
        let left = px.origin.x - field.scroll_x * s;

        if focused && let Some(range) = field.editor.selection() {
            let x0 = caret_x(&field.buffer, field.display_index(range.start));
            let x1 = caret_x(&field.buffer, field.display_index(range.end));
            let mut color = theme.color(Paint::Accent);
            color[3] = 0.28;
            let rect = Rect::new(left + x0, top, x1 - x0, h);
            content.quads.push(Quad::fill(clip(rect, px), 3.0 * s, color));
        }
        if empty {
            let mut color = theme.color(Paint::Secondary);
            if field.paint != Paint::Label {
                // A recoloured field (e.g. light text on dark) gets a matching placeholder.
                color = theme.color(field.paint);
                color[3] *= 0.6;
            }
            content.text.push(text_area(&field.placeholder, left, top, px, color));
        } else {
            content.text.push(text_area(&field.buffer, left, top, px, theme.color(field.paint)));
        }
        let blink_on = (self.caret_epoch.elapsed().as_millis() / CARET_BLINK.as_millis()).is_multiple_of(2);
        if focused && field.editor.selection().is_none() && blink_on {
            let x = left + caret_x(&field.buffer, field.display_index(field.editor.cursor()));
            let caret = Rect::new(x.round(), top, CARET_WIDTH * s, h);
            content.quads.push(Quad::fill(caret, 0.0, theme.color(Paint::Accent)));
        }
    }
}

#[derive(Default)]
struct Stack<'a> {
    content: Content<'a>,
    /// Labels and icons in the scheme's light ink on this stack's glass (drawn plus-lighter) and
    /// in its dark ink (plus-darker): vibrancy, see `glass.vibrancy`. Merged back into
    /// `content` when the stack has no glass of its own (a flat card, a solid sheet).
    light_ink: Content<'a>,
    dark_ink: Content<'a>,
    glass: Vec<GlassItem>,
    /// Layers of clipped subtrees on this stack, drawn after its content.
    after: Vec<Layer<'a>>,
}

/// A held (or springing back) glass: its swell and its pull toward the pointer.
struct Press {
    scale: Animated,
    /// The pull toward the pointer, per axis.
    offset: [Animated; 2],
    /// A button's own lens (see `Ui::press_target`), not group glass.
    lens: bool,
    /// 1 while held, 0 at rest (on the same spring): how far a lens has formed.
    held: Animated,
    /// How far it follows the pointer along each axis (rubber band limits, logical px).
    pull: Vec2,
    /// How far the pointer is from where it went down (logical px, sprung): what the stretch
    /// grows with, along `dir`, on a saturating curve (`axion_physics::drag_stretch`).
    distance: Animated,
    /// Unit direction of the pull (kept while the stretch springs back).
    dir: Vec2,
    /// How long it has been held (s, summed frame times): a tap still shows its swell for
    /// `motion.tap_hold` before it springs back.
    held_for: f32,
    /// Let go, but still waiting out `motion.tap_hold`.
    releasing: bool,
}

impl Press {
    /// The spring everything moves on from now on.
    fn set_spring(&mut self, spring: KitSpring, jelly: KitSpring) {
        self.scale.spring = spring;
        self.offset.iter_mut().for_each(|a| a.spring = spring);
        self.held.spring = spring;
        self.distance.spring = jelly;
    }

    /// Everything springs back to rest.
    fn release(&mut self) {
        self.releasing = false;
        self.scale.target = 1.0;
        self.offset.iter_mut().for_each(|a| a.target = 0.0);
        self.held.target = 0.0;
        self.distance.target = 0.0;
    }
}

/// The press glow of a held knob's lens.
fn glow_of(knob: Option<&Knob>) -> f32 {
    knob.map_or(0.0, Knob::glow)
}

/// A moving knob whose control was removed (see `Ui::retire_knob`).
struct RetiredKnob {
    kind: u8,
    center: Vec2,
    knob: Knob,
}

struct GlassItem {
    level: GlassLevel,
    fade: f32,
    /// A strong tint colour (tinted glass), instead of the level's own.
    tint: Option<[f32; 4]>,
    shape: GlassShape,
    /// The scheme it is painted in (a dark plane, see `Ui::set_plane_dark`, or the face of
    /// adaptive glass, see `Ui::set_backdrop`).
    scheme: Scheme,
}

/// What glass is drawn together in one pass: level, fade, tint, scheme.
type GlassPass = (GlassLevel, f32, Option<[f32; 4]>, Scheme);

/// Ink that blends with the glass under it (see `Ui::ink_of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ink {
    Light,
    Dark,
}

/// The scheme a subtree is painted in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scheme {
    /// The UI's theme.
    Default,
    /// Dark, whatever the theme is.
    Dark,
    /// Light, whatever the theme is.
    Light,
}

/// A change of a backdrop luminance smaller than this does not repaint (about one 8-bit step).
const BACKDROP_STEP: f32 = 1.0 / 128.0;

/// The press transform of held glass (physical px).
struct PressXf {
    scale: f32,
    offset: Vec2,
    stretch: Vec2,
    angle: f32,
    /// The glass's own linear transform (swell × stretch along its pull axis), also applied to
    /// everything inside it about the glass's centre: positions map exactly, sizes by the
    /// matrix's diagonal (exact for pulls along an axis).
    lin: Mat2,
    /// Text can only scale uniformly: it follows the horizontal scale, so a line of text
    /// grows and shrinks in width with the glass.
    text_scale: f32,
    /// Set for an animated frame (popover growing): the whole subtree is mapped from the
    /// layout frame onto the visual one, so items move with it instead of staying put.
    carry: Option<Carry>,
}

/// The shared stretch transform of glass and its content: `e` along the unit direction `dir`
/// (the glass's own shader: `(1 + e, 1 / (1 + e))` along/across, area preserving) after the
/// uniform `swell`. Returns the stretch angle and the full 2×2 matrix `swell · R·diag·Rᵀ`
/// the glass applies to its own points about its centre.
fn stretch_matrix(dir: Vec2, e: f32, swell: f32) -> (f32, Mat2) {
    let (along, across) = (1.0 + e, 1.0 / (1.0 + e));
    let (c, s) = (dir.x, dir.y);
    let m = Mat2::from_cols(
        Vec2::new(along * c * c + across * s * s, (along - across) * c * s),
        Vec2::new((along - across) * c * s, along * s * s + across * c * c),
    );
    (dir.y.atan2(dir.x), m * swell)
}

/// Maps the layout frame's centre onto the visual frame's.
struct Carry {
    from: Vec2,
    to: Vec2,
}

impl PressXf {
    /// Where an item centred at `c` ends up (the glass's transform about its centre).
    fn place(&self, c: Vec2) -> Vec2 {
        match &self.carry {
            Some(carry) => carry.to + self.lin * (c - carry.from),
            None => c,
        }
    }

    /// Per-axis scale of a box.
    fn diag(&self) -> Vec2 {
        Vec2::new(self.lin.x_axis.x.abs(), self.lin.y_axis.y.abs())
    }

    fn rect(&self, r: Rect) -> Rect {
        let size = r.size * self.diag();
        Rect { origin: self.place(r.center()) - size / 2.0, size }
    }

    /// For corner radii: the smaller scale.
    fn uniform(&self) -> f32 {
        self.diag().min_element()
    }
}

/// How much each stack held before a subtree was painted.
struct Mark {
    quads: usize,
    images: usize,
    icons: usize,
    text: usize,
    /// Layers of clipped subtrees.
    after: usize,
    /// Glass shapes of the pass (see `glass_marks`: taken after the node's own shape).
    glass: usize,
    /// Icons and text already in the stack's light-ink and dark-ink contents.
    light: (usize, usize),
    dark: (usize, usize),
}

impl Mark {
    const NONE: Mark =
        Mark { quads: 0, images: 0, icons: 0, text: 0, after: 0, glass: 0, light: (0, 0), dark: (0, 0) };

    /// The mark of a light-ink or dark-ink content: only icons and text.
    fn ink((icons, text): (usize, usize)) -> Mark {
        Mark { icons, text, ..Mark::NONE }
    }
}

fn marks(stacks: &[Stack<'_>]) -> Vec<Mark> {
    stacks
        .iter()
        .map(|s| Mark {
            quads: s.content.quads.len(),
            images: s.content.images.len(),
            icons: s.content.icons.len(),
            text: s.content.text.len(),
            after: s.after.len(),
            glass: s.glass.len(),
            light: (s.light_ink.icons.len(), s.light_ink.text.len()),
            dark: (s.dark_ink.icons.len(), s.dark_ink.text.len()),
        })
        .collect()
}

/// Moves what a held glass's subtree painted (from `from_depth` on) along with the glass,
/// clipped lists (a sheet's scrolled page) and their clip included.
fn transform_since(
    stacks: &mut [Stack<'_>],
    mark: &[Mark],
    glass_mark: Option<&[Mark]>,
    xf: &PressXf,
    from_depth: usize,
) {
    for (d, stack) in stacks.iter_mut().enumerate().skip(from_depth) {
        let m = mark.get(d).unwrap_or(&Mark::NONE);
        // Glass nested in the subtree is deformed like everything else on the held glass.
        if let Some(gm) = glass_mark {
            let from = gm.get(d).map_or(0, |g| g.glass);
            for item in stack.glass.iter_mut().skip(from) {
                let shape = &mut item.shape;
                shape.center = xf.place(shape.center);
                shape.half_size *= xf.diag();
                shape.corner_radius *= xf.uniform();
            }
        }
        transform_content(&mut stack.content, m, xf);
        transform_content(&mut stack.light_ink, &Mark::ink(m.light), xf);
        transform_content(&mut stack.dark_ink, &Mark::ink(m.dark), xf);
        for layer in stack.after.iter_mut().skip(m.after) {
            match layer {
                Layer::Content(c) => {
                    transform_content(c, &Mark::NONE, xf);
                    c.clip = c.clip.map(|r| xf.rect(r));
                }
                Layer::Glass { shapes, .. } if glass_mark.is_some() => {
                    for shape in shapes {
                        shape.center = xf.place(shape.center);
                        shape.half_size *= xf.diag();
                        shape.corner_radius *= xf.uniform();
                    }
                }
                _ => {}
            }
        }
    }
}

fn transform_content(c: &mut Content<'_>, m: &Mark, xf: &PressXf) {
    for q in c.quads.iter_mut().skip(m.quads) {
        q.rect = xf.rect(q.rect);
        q.radius *= xf.uniform();
    }
    for i in c.images.iter_mut().skip(m.images) {
        i.rect = xf.rect(i.rect);
    }
    for i in c.icons.iter_mut().skip(m.icons) {
        i.rect = xf.rect(i.rect);
    }
    for t in c.text.iter_mut().skip(m.text) {
        // Text scales uniformly about the centre of its box.
        let b = &mut t.bounds;
        let center = Vec2::new(b.left as f32 + b.right as f32, b.top as f32 + b.bottom as f32) / 2.0;
        let u = xf.text_scale;
        let placed = xf.place(center);
        let about = |p: Vec2| placed + (p - center) * u;
        let p = about(Vec2::new(t.left, t.top));
        t.left = p.x;
        t.top = p.y;
        t.scale *= u;
        let tl = about(Vec2::new(b.left as f32, b.top as f32));
        let br = about(Vec2::new(b.right as f32, b.bottom as f32));
        *b = glyphon::TextBounds {
            left: tl.x.floor() as i32,
            top: tl.y.floor() as i32,
            right: br.x.ceil() as i32,
            bottom: br.y.ceil() as i32,
        };
    }
}

/// How much of the pass's drop shadow a glass widget's shape casts: all of it for a panel, only
/// `glass.button_shadow` (none by default) for a button (a widget with an action, or a tinted
/// primary button), so nothing dark hangs around a button.
fn glass_shadow(widget: &Widget, theme: &Theme) -> f32 {
    if widget.action.is_some() || widget.button_tint { theme.glass_button_shadow() } else { 1.0 }
}

/// Merge audit: the members of one merge group only connect when they are drawn in the same
/// glass pass. A group whose members ended up in different layers (another plane, nesting
/// depth, level or fade) silently stays unmerged: this finds it. One line per violation.
pub fn merge_violations(layers: &[Layer<'_>]) -> Vec<String> {
    let mut seen: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, layer) in layers.iter().enumerate() {
        if let Layer::Glass { shapes, .. } = layer {
            for g in shapes.iter().filter_map(|s| s.group) {
                let at = seen.entry(g.id).or_default();
                if !at.contains(&i) {
                    at.push(i);
                }
            }
        }
    }
    let mut out: Vec<String> = seen
        .into_iter()
        .filter(|(_, at)| at.len() > 1)
        .map(|(id, at)| {
            format!("merge group {id} is split over glass layers {at:?}: its members cannot connect")
        })
        .collect();
    out.sort();
    out
}

/// Backing audit: every plate that backs glass (`Quad::backing`: a menu's soft plate, the card
/// a sheet turns into under a popup, a veil) must lie within the bounds of some glass shape (grown
/// by `tol` physical px). A plate that stayed behind when its glass was dragged, pressed or
/// swollen pokes out of the glass it belongs to, which is what this finds. One line per
/// violation (empty: clean).
pub fn backing_violations(layers: &[Layer<'_>], tol: f32) -> Vec<String> {
    let shapes: Vec<&GlassShape> = layers
        .iter()
        .filter_map(|l| match l {
            Layer::Glass { shapes, .. } => Some(shapes.iter()),
            _ => None,
        })
        .flatten()
        .collect();
    let inside = |q: &Quad| {
        shapes.iter().any(|g| {
            // A stretched shape reaches `stretch` times further along its pull axis.
            let reach = g.half_size * g.stretch.max_element().max(1.0);
            let (lo, hi) = (g.center - reach - Vec2::splat(tol), g.center + reach + Vec2::splat(tol));
            let (qlo, qhi) = (q.rect.origin, q.rect.origin + q.rect.size);
            // Soft plates blur past their rect by their softness; only the rect has to fit.
            qlo.x >= lo.x && qlo.y >= lo.y && qhi.x <= hi.x && qhi.y <= hi.y
        })
    };
    let mut out = Vec::new();
    for (i, layer) in layers.iter().enumerate() {
        let Layer::Content(content) = layer else { continue };
        for q in content.quads.iter().filter(|q| q.backing) {
            if !inside(q) {
                out.push(format!(
                    "layer {i}: a backing plate at ({:.0}, {:.0}) {:.0}x{:.0} sticks out of its glass",
                    q.rect.origin.x, q.rect.origin.y, q.rect.size.x, q.rect.size.y
                ));
            }
        }
    }
    out
}

/// Flat mode audit: what in a painted frame is glass or imitates it. Flat mode draws solid
/// cards with a hairline border and a subtle shadow, nothing else: no glass pass, no ring
/// thicker than the border (a rim), no knocked-out shadow (it leaves a bright crescent) and no
/// shadow heavier than the heaviest flat card. One line per violation (empty: clean).
pub fn flat_violations(layers: &[Layer<'_>], scale: f32) -> Vec<String> {
    let (_, max_blur, strength) = theme::FLAT_SHADOW[2];
    // The darkest chrome (the player's, dark in every scheme) has the strongest shadows.
    let max_alpha = strength[0].max(strength[1]);
    let mut out = Vec::new();
    for (i, layer) in layers.iter().enumerate() {
        match layer {
            Layer::Glass { shapes, .. } => {
                out.push(format!("layer {i}: a glass pass of {} shapes", shapes.len()));
            }
            Layer::Content(content) => {
                for q in &content.quads {
                    let at = format!(
                        "layer {i} quad at ({:.0}, {:.0}) {:.0}x{:.0}",
                        q.rect.origin.x, q.rect.origin.y, q.rect.size.x, q.rect.size.y
                    );
                    if q.ring > FLAT_BORDER * scale * 1.5 + 0.5 {
                        out.push(format!("{at}: a {:.1}px ring (rim)", q.ring));
                    }
                    if q.knockout {
                        out.push(format!("{at}: a knockout shadow"));
                    }
                    if q.softness > max_blur * scale + 0.5
                        || (q.softness > 0.0 && q.color[3] > max_alpha + 0.01)
                    {
                        out.push(format!(
                            "{at}: a heavy shadow (blur {:.0}, alpha {:.2})",
                            q.softness, q.color[3]
                        ));
                    }
                }
            }
            Layer::Image(_) => {}
        }
    }
    out
}

fn quantize_fade(fade: f32) -> f32 {
    ((fade * GLASS_FADE_STEPS).round() / GLASS_FADE_STEPS).clamp(0.0, 1.0)
}

fn text_area(
    buffer: &glyphon::Buffer,
    left: f32,
    top: f32,
    clip: Rect,
    color: [f32; 4],
) -> glyphon::TextArea<'_> {
    let [r, g, b, a] = color.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    glyphon::TextArea {
        buffer,
        left,
        top,
        scale: 1.0,
        bounds: glyphon::TextBounds {
            left: clip.origin.x.floor() as i32,
            top: clip.origin.y.floor() as i32,
            right: (clip.origin.x + clip.size.x).ceil() as i32,
            bottom: (clip.origin.y + clip.size.y).ceil() as i32,
        },
        default_color: glyphon::Color::rgba(r, g, b, a),
        custom_glyphs: &[],
    }
}

fn clip(rect: Rect, to: Rect) -> Rect {
    let min = rect.origin.max(to.origin);
    let max = (rect.origin + rect.size).min(to.origin + to.size);
    Rect { origin: min, size: (max - min).max(Vec2::ZERO) }
}

/// `inner` lies wholly inside `outer` (half a pixel of slack).
fn contains_rect(outer: Rect, inner: Rect) -> bool {
    let slack = 0.5;
    inner.origin.x >= outer.origin.x - slack
        && inner.origin.y >= outer.origin.y - slack
        && inner.origin.x + inner.size.x <= outer.origin.x + outer.size.x + slack
        && inner.origin.y + inner.size.y <= outer.origin.y + outer.size.y + slack
}

fn rounded_contains(frame: Rect, radius: f32, p: Vec2) -> bool {
    if !frame.contains(p) {
        return false;
    }
    let r = radius.min(frame.size.min_element() / 2.0);
    if r <= 0.0 {
        return true;
    }
    let half = frame.size / 2.0;
    let q = (p - frame.center()).abs() - half + Vec2::splat(r);
    q.max(Vec2::ZERO).length() + q.max_element().min(0.0) - r <= 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> Ui {
        let mut ui = Ui::new(Theme::new(&axion_config::Config::default(), false), 1.0);
        ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
        ui
    }

    #[test]
    fn long_labels_wrap_and_clipped_ones_are_reported() {
        let mut ui = ui();
        let root = ui.root();
        let column = ui.add(
            root,
            Widget::container(),
            Style {
                flex_direction: FlexDirection::Column,
                size: Size { width: length(120.0), height: auto() },
                ..Default::default()
            },
        );
        let text = "Zwischenablage nach dem Kopieren leeren";
        let wrapping = ui.add_label(column, text, TextStyle::Body, Style::default());
        ui.set_label_lines(wrapping, 3);
        let _single = ui.add_label(column, text, TextStyle::Body, Style::default());
        ui.layout();
        let line = ui.widget(wrapping).unwrap().frame().size.y;
        assert!(line > 30.0, "the wrapping label grows taller: {line}");
        let WidgetKind::Label(l) = &ui.widget(wrapping).unwrap().kind else { unreachable!() };
        let lines: Vec<String> = l
            .buffer
            .layout_runs()
            .map(|r| r.glyphs.iter().map(|g| &r.text[g.start..g.end]).collect())
            .collect();
        assert_eq!(lines, ["Zwischenablage", "nach dem", "Kopieren leeren"]);
        assert!(ui.clipped_texts().iter().any(|(t, ..)| t == text), "the one-line copy is clipped");
        assert_eq!(ui.clipped_texts().len(), 1, "the wrapping one is not");
    }

    /// Linear-light relative luminance of an sRGB colour (WCAG).
    fn luminance(c: [f32; 3]) -> f32 {
        let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    }

    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    fn over(top: [f32; 4], alpha: f32, below: [f32; 3]) -> [f32; 3] {
        [0, 1, 2].map(|i| top[i] * alpha + below[i] * (1.0 - alpha))
    }

    /// Text and icons stay legible on every hover / selected / pressed surface, in both themes
    /// and with Reduce Transparency on or off (text 4.5:1, icons 3:1).
    #[test]
    fn feedback_surfaces_keep_contrast() {
        for dark in [false, true] {
            for reduce in [false, true] {
                let mut config = axion_config::Config::default();
                config.glass.reduce_transparency = reduce;
                let theme = Theme::new(&config, dark);
                let label = theme.color(Paint::Label);
                let secondary = theme.color(Paint::Secondary);
                let surface = theme.color(Paint::Surface);
                let ground = theme.color(Paint::Ground);
                // What a row lies on: the sidebar/bar glass (near-opaque tint over the ground).
                let glass = theme.glass(GlassLevel::Regular, 1.0);
                let _ = glass;
                let panel = [ground[0], ground[1], ground[2]];
                let mut surfaces = vec![
                    ("rest", panel),
                    ("hover", over(label, HOVER_ALPHA, panel)),
                    ("pressed", over(label, PRESS_ALPHA, panel)),
                    ("selected", over(surface, 0.7, panel)),
                    ("selected+hover", over(label, HOVER_ALPHA, over(surface, 0.7, panel))),
                ];
                if reduce {
                    let tint =
                        theme.glass(GlassLevel::Lens, 1.0).material.tint.expect("a reduced lens is tinted");
                    let lens = [tint.r, tint.g, tint.b, tint.a];
                    // A see-through highlight over the label it lies on: the label's own colour
                    // must stay legible on it (the lens never hides what it lies over).
                    assert!(lens[3] < 0.5, "a see-through lens");
                    surfaces.push(("lens", over(lens, lens[3], panel)));
                }
                for (name, bg) in surfaces {
                    for (what, fg, min) in
                        [("label", label, 4.5), ("secondary", secondary, 4.5), ("icon", label, 3.0)]
                    {
                        let c = contrast([fg[0], fg[1], fg[2]], bg);
                        assert!(c >= min, "{what} on {name} (dark {dark}, reduce {reduce}): {c:.2} < {min}");
                    }
                }
            }
        }
    }

    #[test]
    fn glass_buttons_are_clear_glass_not_a_plate() {
        let theme = Theme::new(&axion_config::Config::default(), false);
        let panel = Widget::container().with_background(Background::Glass(GlassLevel::Thin));
        let button =
            Widget::container().with_action(ActionId(1)).with_background(Background::Glass(GlassLevel::Thin));
        let primary = Widget::container()
            .with_action(ActionId(1))
            .with_background(Background::TintedGlass(GlassLevel::Thin, Paint::Accent));
        // Plain glass of every level is the kit's untinted material: no colour, no fill. Only the
        // primary button is stained glass, and no button casts a shadow plate around itself.
        for level in [GlassLevel::Thin, GlassLevel::Regular, GlassLevel::Thick] {
            assert_eq!(theme.glass(level, 1.0).material.tint, None);
        }
        assert_eq!(glass_shadow(&panel, &theme), 1.0);
        assert_eq!(glass_shadow(&button, &theme), 0.0);
        assert_eq!(glass_shadow(&primary, &theme), 0.0);
        for w in [&button, &primary] {
            assert!(matches!(w.background, Background::Glass(_) | Background::TintedGlass(..)));
        }
    }

    fn row(ui: &mut Ui) -> (NodeId, NodeId, NodeId) {
        let root = ui.root();
        let bar = ui.add(
            root,
            Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(CAPSULE),
            Style {
                size: Size { width: length(400.0), height: length(56.0) },
                padding: taffy::Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(6.0),
                    bottom: length(6.0),
                },
                gap: Size { width: length(4.0), height: length(0.0) },
                ..Default::default()
            },
        );
        let button = ui.add(
            bar,
            Widget::container().with_action(ActionId(7)).with_radius(CAPSULE),
            Style { size: Size { width: length(44.0), height: length(44.0) }, ..Default::default() },
        );
        let field = ui.add_text_field(
            bar,
            "Search or enter website",
            TextStyle::Body,
            Style { flex_grow: 1.0, ..Default::default() },
        );
        ui.layout();
        (bar, button, field)
    }

    #[test]
    fn field_edit_menu_helpers() {
        let mut ui = ui();
        let (_, button, field) = row(&mut ui);
        assert_eq!(ui.text_field_at(Vec2::new(200.0, 28.0)), Some(field));
        assert_eq!(ui.text_field_at(Vec2::new(28.0, 28.0)), None);
        assert_ne!(Some(button), ui.text_field_at(Vec2::new(200.0, 28.0)));
        ui.set_field_text(field, "hello world");
        let state = ui.field_edit_state(field).unwrap();
        assert!(!state.empty && !state.has_selection && !state.secure);
        assert_eq!(ui.field_cut(field), None);
        ui.field_select_all(field);
        assert!(ui.field_edit_state(field).unwrap().has_selection);
        assert_eq!(ui.field_selected_text(field).as_deref(), Some("hello world"));
        ui.field_insert(field, "x");
        assert_eq!(ui.field_text(field), Some("x"));
        ui.field_select_all(field);
        assert_eq!(ui.field_cut(field).as_deref(), Some("x"));
        assert!(ui.field_edit_state(field).unwrap().empty);
        ui.set_secure(field, true);
        ui.set_field_text(field, "pw");
        ui.field_select_all(field);
        assert_eq!(ui.field_selected_text(field), None);
        assert_eq!(ui.field_cut(field), None);
    }

    #[test]
    fn lays_out_and_hits() {
        let mut ui = ui();
        let (bar, button, field) = row(&mut ui);
        assert_eq!(ui.frame(bar).size, Vec2::new(400.0, 56.0));
        assert_eq!(ui.frame(button).origin, Vec2::new(6.0, 6.0));
        assert_eq!(ui.frame(field).origin.x, 54.0);
        assert_eq!(ui.hit(Vec2::new(28.0, 28.0)), Some(button));
        assert_eq!(ui.hit(Vec2::new(200.0, 28.0)), Some(field));
        assert_eq!(ui.hit(Vec2::new(600.0, 300.0)), None);
        // Rounded corners don't catch clicks.
        assert_eq!(ui.hit(Vec2::new(1.0, 1.0)), None);
    }

    #[test]
    fn click_and_type() {
        let mut ui = ui();
        let (_, button, field) = row(&mut ui);
        ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
        ui.handle(UiInput::PointerDown);
        let (_, events) = ui.handle(UiInput::PointerUp);
        assert_eq!(events, vec![UiEvent::Clicked { action: ActionId(7), node: button }]);

        ui.handle(UiInput::PointerMove(Vec2::new(200.0, 28.0)));
        let (_, events) = ui.handle(UiInput::PointerDown);
        assert_eq!(events, vec![UiEvent::FocusChanged { node: Some(field) }]);
        ui.handle(UiInput::Text("rust".into()));
        let (consumed, events) =
            ui.handle(UiInput::Key { key: Key::Named("Enter".into()), modifiers: Modifiers::default() });
        assert!(consumed);
        assert_eq!(events, vec![UiEvent::Submitted { node: field, text: "rust".into() }]);
    }

    #[test]
    fn typing_dirties_the_layout_and_the_next_frame_has_every_letter() {
        let mut ui = ui();
        let (_, _, field) = row(&mut ui);
        ui.set_secure(field, true);
        ui.focus(field);
        ui.layout();
        assert!(!ui.needs_layout);
        for (i, letter) in "hunter2".chars().enumerate() {
            ui.handle(UiInput::Text(letter.to_string()));
            // Each keystroke asks for a layout, and the text shown after it is complete.
            assert!(ui.needs_layout, "typing {letter:?} must dirty the layout");
            ui.layout();
            let Some(Widget { kind: WidgetKind::TextField(f), .. }) = ui.widget(field) else {
                panic!("no field");
            };
            assert_eq!(f.display_text().chars().count(), i + 1);
        }
        assert_eq!(ui.field_text(field), Some("hunter2"));
    }

    #[test]
    fn secure_fields_hide_and_keep_their_text() {
        let mut ui = ui();
        let (_, _, field) = row(&mut ui);
        ui.set_secure(field, true);
        ui.focus(field);
        ui.handle(UiInput::Text("pässwort".into()));
        assert_eq!(ui.field_text(field), Some("pässwort"));
        let ctrl = Modifiers { ctrl: true, ..Default::default() };
        ui.handle(UiInput::Key { key: Key::Char('a'), modifiers: ctrl });
        let (_, events) = ui.handle(UiInput::Key { key: Key::Char('c'), modifiers: ctrl });
        assert!(events.is_empty(), "copying a password must do nothing");
        // Caret positions map between "ä" (2 bytes) and "•" (3 bytes).
        if let Some(Widget { kind: WidgetKind::TextField(f), .. }) = ui.widget(field) {
            assert_eq!(f.display_text().chars().count(), 8);
            // "pä" is 3 bytes; shown as two bullets, 6 bytes.
            assert_eq!(f.display_index(3), 6);
            assert_eq!(f.real_index(6), 3);
        }
        ui.layout();
        let mut layers = Vec::new();
        ui.paint(&mut layers);
    }

    #[test]
    fn segmented_taps_and_slides() {
        let mut ui = ui();
        let root = ui.root();
        let seg = ui.add(
            root,
            Widget::segmented(1),
            Style { flex_direction: FlexDirection::Row, ..Default::default() },
        );
        let cell =
            || Style { size: Size { width: length(100.0), height: length(30.0) }, ..Default::default() };
        let a = ui.add(seg, Widget::container(), cell());
        let b = ui.add(seg, Widget::container(), cell());
        ui.layout();
        // A tap on the other segment selects it when let go.
        ui.handle(UiInput::PointerMove(ui.frame(a).center()));
        ui.handle(UiInput::PointerDown);
        let (_, events) = ui.handle(UiInput::PointerUp);
        assert_eq!(events, vec![UiEvent::ValueChanged { node: seg, value: 0.0 }]);
        // Holding the pill and sliding it most of the way across snaps to that segment.
        ui.handle(UiInput::PointerMove(ui.frame(a).center()));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(ui.frame(a).center() + Vec2::new(70.0, 0.0)));
        let (_, events) = ui.handle(UiInput::PointerUp);
        assert_eq!(events, vec![UiEvent::ValueChanged { node: seg, value: 1.0 }]);
        // A short slide snaps back: nothing changes.
        ui.handle(UiInput::PointerMove(ui.frame(b).center()));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(ui.frame(b).center() - Vec2::new(20.0, 0.0)));
        let (_, events) = ui.handle(UiInput::PointerUp);
        assert!(events.is_empty(), "{events:?}");
    }

    /// The selection pill is the selected segment's real frame, whatever the segments' widths
    /// (translated labels make them unequal), and in between it moves and grows from one
    /// segment's frame to the next one's.
    #[test]
    fn segmented_pill_matches_unequal_segments() {
        let mut ui = ui();
        let root = ui.root();
        let seg = ui.add(
            root,
            Widget::segmented(0),
            Style { flex_direction: FlexDirection::Row, ..Default::default() },
        );
        let widths = [60.0_f32, 140.0, 90.0];
        let cells: Vec<NodeId> = widths
            .iter()
            .map(|&w| {
                ui.add(
                    seg,
                    Widget::container(),
                    Style { size: Size { width: length(w), height: length(30.0) }, ..Default::default() },
                )
            })
            .collect();
        ui.layout();
        for (i, &cell) in cells.iter().enumerate() {
            let pill = ui.segment_pill(seg, ui.segment_pos(seg, i)).expect("pill");
            let frame = ui.frame(cell);
            assert!(
                (pill.origin - frame.origin).abs().max_element() < 0.01
                    && (pill.size - frame.size).abs().max_element() < 0.01,
                "segment {i}: pill {pill:?} vs frame {frame:?}"
            );
        }
        // Half way between segments 0 and 1: the mean of both frames.
        let half = ui.segment_pill(seg, 0.25).expect("pill");
        let (a, b) = (ui.frame(cells[0]), ui.frame(cells[1]));
        assert!((half.size.x - (a.size.x + b.size.x) / 2.0).abs() < 0.01);
        assert!((half.center().x - (a.center().x + b.center().x) / 2.0).abs() < 0.01);
        // After the labels change width the pill follows the new frames at once.
        ui.set_style(
            cells[1],
            Style { size: Size { width: length(40.0), height: length(30.0) }, ..Default::default() },
        );
        ui.layout();
        let pill = ui.segment_pill(seg, ui.segment_pos(seg, 1)).expect("pill");
        assert!(
            (pill.size.x - 40.0).abs() < 0.01 && (pill.origin.x - ui.frame(cells[1]).origin.x).abs() < 0.01
        );
    }

    #[test]
    fn toggles_and_sliders() {
        let mut ui = ui();
        let root = ui.root();
        let toggle = ui.add(root, Widget::toggle(false), Style::default());
        let slider = ui.add(
            root,
            Widget::slider(0.0),
            Style { size: Size { width: length(224.0), height: auto() }, ..Default::default() },
        );
        ui.layout();
        let t = ui.frame(toggle);
        ui.handle(UiInput::PointerMove(t.center()));
        // A switch flips when let go (a held knob is a lens that can still be dragged back).
        let (_, events) = ui.handle(UiInput::PointerDown);
        assert!(events.iter().all(|e| !matches!(e, UiEvent::ValueChanged { .. })));
        let (_, events) = ui.handle(UiInput::PointerUp);
        assert!(events.contains(&UiEvent::ValueChanged { node: toggle, value: 1.0 }));
        // Dragging the knob back to the start and letting go turns it off again.
        ui.handle(UiInput::PointerMove(t.center()));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(t.center() - Vec2::new(40.0, 0.0)));
        let (_, events) = ui.handle(UiInput::PointerUp);
        assert!(events.contains(&UiEvent::ValueChanged { node: toggle, value: 0.0 }));

        let f = ui.frame(slider);
        ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 12.0, f.center().y)));
        ui.handle(UiInput::PointerDown);
        // Drag to the middle of the track (the knob is inset 12 px on each side).
        let (_, events) = ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 112.0, f.center().y)));
        assert_eq!(events, vec![UiEvent::ValueChanged { node: slider, value: 0.5 }]);
        ui.handle(UiInput::PointerUp);
        let (_, events) = ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 200.0, f.center().y)));
        assert!(events.is_empty(), "no drag after release");
    }

    #[test]
    fn drag_ends_on_release_outside_focus_loss_or_hiding() {
        let mut ui = ui();
        let root = ui.root();
        let slider = ui.add(
            root,
            Widget::slider(0.0),
            Style { size: Size { width: length(224.0), height: auto() }, ..Default::default() },
        );
        let button = ui.add(
            root,
            Widget::container().with_action(ActionId(3)),
            Style { size: Size { width: length(44.0), height: length(44.0) }, ..Default::default() },
        );
        ui.layout();
        let f = ui.frame(slider);
        let grab = |ui: &mut Ui| {
            ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 12.0, f.center().y)));
            ui.handle(UiInput::PointerDown);
            assert_eq!(ui.dragging(), Some(slider));
        };
        // Press, move far outside the control, release there: the drag ends.
        grab(&mut ui);
        ui.handle(UiInput::PointerMove(Vec2::new(700.0, 500.0)));
        assert_eq!(ui.dragging(), Some(slider));
        ui.handle(UiInput::PointerUp);
        assert!(!ui.is_holding());
        // The button-up never arrives (focus lost, Esc, pointer outside): explicit end.
        grab(&mut ui);
        assert!(ui.is_holding());
        ui.end_interaction();
        assert!(!ui.is_holding());
        let (_, events) = ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 200.0, f.center().y)));
        assert!(events.is_empty(), "no drag after the forced end");
        // A held button lets go without a click.
        let b = ui.frame(button);
        ui.handle(UiInput::PointerMove(b.center()));
        ui.handle(UiInput::PointerDown);
        assert!(ui.is_holding());
        let events = ui.end_interaction();
        assert!(events.is_empty() && !ui.is_holding());
        let (_, events) = ui.handle(UiInput::PointerUp);
        assert!(events.iter().all(|e| !matches!(e, UiEvent::Clicked { .. })));
        // Hiding or removing the held control ends the drag too.
        grab(&mut ui);
        ui.set_visible(slider, false);
        assert!(!ui.is_holding());
        ui.set_visible(slider, true);
        grab(&mut ui);
        ui.remove(slider);
        assert!(!ui.is_holding());
    }

    #[test]
    fn removing_the_last_child_of_a_block_with_absolute_boxes_does_not_break_the_next_layout() {
        // The separate tab strip: every tab has an absolute hairline; switching to the compact
        // bar removes all tabs, and the empty strip (laid out as a leaf) kept the hairlines in
        // its list of absolute boxes, shown or hidden.
        for hide in [false, true] {
            let mut ui = ui();
            let root = ui.root();
            let strip = ui.add(
                root,
                Widget::container(),
                Style {
                    position: Position::Absolute,
                    size: Size { width: length(400.0), height: length(40.0) },
                    ..Default::default()
                },
            );
            let mut tabs = Vec::new();
            for _ in 0..3 {
                let tab = ui.add(
                    strip,
                    Widget::container(),
                    Style { size: Size { width: length(100.0), height: length(30.0) }, ..Default::default() },
                );
                ui.add(
                    tab,
                    Widget::container(),
                    Style {
                        position: Position::Absolute,
                        size: Size { width: length(1.0), height: length(16.0) },
                        ..Default::default()
                    },
                );
                tabs.push(tab);
            }
            ui.layout();
            ui.set_visible(strip, !hide);
            for tab in tabs {
                ui.remove(tab);
            }
            ui.layout();
            assert!(ui.children(strip).is_empty(), "the stand-in child is gone again");
            ui.set_visible(strip, true);
            ui.layout();
            assert_eq!(ui.frame(strip).size.x, 400.0);
        }
    }

    #[test]
    fn removing_an_absolute_box_below_a_hidden_block_does_not_break_the_next_layout() {
        // The Playlist page: an absolute badge in a list row; the page is hidden (fullscreen
        // player) and its rows are rebuilt meanwhile. Taffy kept the removed badge in the
        // page's list of absolute boxes and panicked in the next layout.
        let mut ui = ui();
        let root = ui.root();
        let page = ui.add(
            root,
            Widget::container(),
            Style {
                position: Position::Absolute,
                size: Size { width: length(400.0), height: length(300.0) },
                ..Default::default()
            },
        );
        let list = ui.add(page, Widget::container(), Style::default());
        let row = |ui: &mut Ui, list: NodeId| {
            let thumb = ui.add(
                list,
                Widget::container(),
                Style { size: Size { width: length(40.0), height: length(30.0) }, ..Default::default() },
            );
            ui.add(
                thumb,
                Widget::container(),
                Style {
                    position: Position::Absolute,
                    size: Size { width: length(10.0), height: length(8.0) },
                    ..Default::default()
                },
            )
        };
        row(&mut ui, list);
        ui.layout();
        for hidden_ancestor in [page, root] {
            // Hidden (itself or higher up), rows rebuilt, laid out again.
            let was = ui.is_visible(hidden_ancestor);
            ui.set_visible(hidden_ancestor, false);
            ui.clear_children(list);
            row(&mut ui, list);
            ui.layout();
            ui.set_visible(hidden_ancestor, was);
            ui.layout();
            // Still consistent when shown: the new badge is laid out.
            let badge = *ui.children(*ui.children(list).last().unwrap()).first().unwrap();
            assert!(ui.frame(badge).size.x > 0.0);
        }
    }

    #[test]
    fn a_line_slider_covers_the_pointer_and_maps_x_to_its_value() {
        let mut ui = ui();
        let root = ui.root();
        let bar = ui.add(
            root,
            Widget::container(),
            Style { size: Size { width: length(400.0), height: length(40.0) }, ..Default::default() },
        );
        let slider = ui.add(
            bar,
            Widget::line_slider(0.0).with_track(8.0),
            Style {
                flex_grow: 1.0,
                min_size: Size { width: length(40.0), height: length(28.0) },
                ..Default::default()
            },
        );
        ui.layout();
        let f = ui.frame(slider);
        assert!(f.size.y >= 24.0, "the grab area is tall: {f:?}");
        let at = |t: f32| Vec2::new(f.origin.x + f.size.x * t, f.center().y);
        // It takes the pointer but is no button: `hit_action` misses it, `covers` doesn't (the
        // fullscreen Playlist player let sliders' presses fall through because of that).
        assert!(ui.covers(at(0.5)));
        assert!(ui.hit_action(at(0.5)).is_none());
        // A click seeks to where it lands, a drag follows.
        ui.handle(UiInput::PointerMove(at(0.25)));
        let (consumed, events) = ui.handle(UiInput::PointerDown);
        assert!(consumed);
        let value = |events: &[UiEvent]| match events.last() {
            Some(UiEvent::ValueChanged { value, .. }) => *value,
            other => panic!("no value change: {other:?}"),
        };
        assert!((value(&events) - 0.25).abs() < 1e-3);
        let (_, events) = ui.handle(UiInput::PointerMove(at(0.8)));
        assert!((value(&events) - 0.8).abs() < 1e-3);
        ui.handle(UiInput::PointerUp);
        assert!(!ui.is_holding());
    }

    /// Glass in a clipped (scrolling) box cannot be cut to it: wholly outside it is not drawn
    /// (a scrolled-out tinted button used to float below its page), straddling the edge it is a
    /// clipped flat card, wholly inside it stays glass.
    #[test]
    fn glass_in_a_clipped_box_never_leaves_it() {
        let mut ui = ui();
        let root = ui.root();
        let boxed = ui.add(
            root,
            Widget::container().with_clip(),
            Style { size: Size { width: length(200.0), height: length(100.0) }, ..Default::default() },
        );
        let tall = ui.add(
            boxed,
            Widget::container(),
            Style {
                size: Size { width: length(200.0), height: length(400.0) },
                flex_direction: FlexDirection::Column,
                justify_content: taffy::JustifyContent::SPACE_BETWEEN,
                flex_shrink: 0.0,
                ..Default::default()
            },
        );
        let button = |ui: &mut Ui| {
            ui.add(
                tall,
                Widget::container()
                    .with_radius(10.0)
                    .with_background(Background::TintedGlass(GlassLevel::Thin, Paint::Accent)),
                Style { size: Size { width: length(80.0), height: length(30.0) }, ..Default::default() },
            )
        };
        let inside = button(&mut ui);
        let outside = button(&mut ui);
        ui.layout();
        assert!(ui.frame(inside).origin.y + 30.0 <= 100.0 && ui.frame(outside).origin.y >= 100.0);
        let glass_shapes = |ui: &Ui| {
            let mut layers = Vec::new();
            ui.paint(&mut layers);
            layers
                .iter()
                .map(|l| if let Layer::Glass { shapes, .. } = l { shapes.len() } else { 0 })
                .sum::<usize>()
        };
        assert_eq!(glass_shapes(&ui), 1, "the visible button is glass, the scrolled-out one is not drawn");
    }

    #[test]
    fn a_long_clipped_list_paints_only_rows_near_its_visible_part() {
        let mut ui = ui();
        let root = ui.root();
        let boxed = ui.add(
            root,
            Widget::container().with_clip(),
            Style { size: Size { width: length(200.0), height: length(100.0) }, ..Default::default() },
        );
        let list = ui.add(
            boxed,
            Widget::container(),
            Style { flex_direction: FlexDirection::Column, flex_shrink: 0.0, ..Default::default() },
        );
        let rows: Vec<NodeId> = (0..200)
            .map(|_| {
                ui.add(
                    list,
                    Widget::container().with_background(Background::Fill(Paint::Accent, 1.0)),
                    Style {
                        size: Size { width: length(200.0), height: length(20.0) },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                )
            })
            .collect();
        ui.layout();
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        let quads: usize =
            layers.iter().map(|l| if let Layer::Content(c) = l { c.quads.len() } else { 0 }).sum();
        // 5 rows show; those within the clip's own height of it are kept (a margin for shadows
        // and lenses), the other ~185 are left out.
        assert!((5..=20).contains(&quads), "{quads} rows painted");
        assert!(ui.frame(rows[199]).origin.y > 3000.0);
    }

    fn flat_ui() -> Ui {
        let mut config = axion_config::Config::default();
        config.glass.style = axion_config::GlassStyle::Flat;
        let mut ui = Ui::new(Theme::new(&config, false), 1.0);
        ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
        ui
    }

    #[test]
    fn flat_mode_paints_no_glass_layers_at_all() {
        let mut ui = flat_ui();
        row(&mut ui);
        ui.layout();
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        assert!(layers.iter().all(|l| !matches!(l, Layer::Glass { .. })), "flat mode skips glass passes");
        // The bar became a card: a shadow, a fill and a one-px ring.
        let quads: Vec<&Quad> = layers
            .iter()
            .filter_map(|l| if let Layer::Content(c) = l { Some(c.quads.iter()) } else { None })
            .flatten()
            .collect();
        assert!(quads.iter().any(|q| q.softness > 0.0 && !q.knockout), "a shadow");
        assert!(quads.iter().any(|q| q.ring >= 1.0), "a border");
        assert!(quads.iter().any(|q| q.ring == 0.0 && q.softness == 0.0 && q.color[3] > 0.9), "a solid fill");
    }

    /// Every kind of glass surface the app uses, painted in flat mode in both schemes, at rest,
    /// hovered, held and with a held knob: nothing is glass (no pass) and nothing imitates it (no
    /// rim, no knocked-out or heavy shadow, no lens). `flat_violations` is also the audit the
    /// `flat-audit` capture aid runs on the real windows.
    #[test]
    fn flat_mode_draws_no_glass_and_no_glass_lookalikes() {
        for dark in [false, true] {
            let mut config = axion_config::Config::default();
            config.glass.style = axion_config::GlassStyle::Flat;
            let mut ui = Ui::new(Theme::new(&config, dark), 2.0);
            ui.set_viewport(Vec2::new(900.0, 700.0), 2.0);
            let (_, button, _) = row(&mut ui);
            let root = ui.root();
            let cell = |w: f32, h: f32| Style {
                size: Size { width: length(w), height: length(h) },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            };
            let mut buttons = Vec::new();
            // A text button of each tint (accent, destructive) and of each level, a player disc
            // over video (thick glass with an icon), a hover highlight (lens level) and a card
            // with a nested card on it.
            let backgrounds = [
                Background::TintedGlass(GlassLevel::Thin, Paint::Accent),
                Background::TintedGlass(GlassLevel::Thin, Paint::Fixed(axion_config::Color::rgb(0xD0362B))),
                Background::Glass(GlassLevel::Thin),
                Background::Glass(GlassLevel::Regular),
                Background::Glass(GlassLevel::Thick),
                Background::Glass(GlassLevel::Lens),
                Background::Soft(Paint::Surface, 0.6, 8.0),
            ];
            for background in backgrounds {
                let b = ui.add(
                    root,
                    Widget::container()
                        .with_action(ActionId(9))
                        .with_radius(CAPSULE)
                        .with_background(background),
                    cell(120.0, 40.0),
                );
                ui.add(b, Widget::icon(axion_compositor::Icon::Close, 14.0), Style::default());
                ui.add_label(b, "Import", TextStyle::Callout, Style::default());
                buttons.push(b);
            }
            let card = ui.add(
                root,
                Widget::container().with_background(Background::Glass(GlassLevel::Thick)).with_radius(18.0),
                cell(200.0, 80.0),
            );
            ui.add(
                card,
                Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(CAPSULE),
                cell(80.0, 30.0),
            );
            let seg = ui.add(root, Widget::segmented(0), Style::default());
            ui.add(seg, Widget::container(), cell(100.0, 30.0));
            ui.add(seg, Widget::container(), cell(100.0, 30.0));
            let toggle = ui.add(root, Widget::toggle(true), Style::default());
            let slider = ui.add(
                root,
                Widget::slider(0.4),
                Style { size: Size { width: length(224.0), height: auto() }, ..Default::default() },
            );
            ui.layout();

            let audit = |ui: &mut Ui, when: &str| {
                let mut layers = Vec::new();
                ui.paint(&mut layers);
                let violations = flat_violations(&layers, 2.0);
                assert!(violations.is_empty(), "flat, dark {dark}, {when}: {violations:#?}");
            };
            audit(&mut ui, "at rest");
            for target in buttons.iter().copied().chain([button, toggle, slider, seg]) {
                ui.handle(UiInput::PointerMove(ui.frame(target).center()));
                audit(&mut ui, "hovered");
                ui.handle(UiInput::PointerDown);
                audit(&mut ui, "held");
                ui.handle(UiInput::PointerMove(ui.frame(target).center() + Vec2::new(30.0, 6.0)));
                audit(&mut ui, "dragged");
                ui.handle(UiInput::PointerUp);
            }
        }
    }

    /// The audit does catch what it is about (so the test above means something).
    #[test]
    fn flat_audit_flags_glass_rims_and_knockouts() {
        let rect = Rect::new(0.0, 0.0, 40.0, 40.0);
        let mut content = Content::default();
        content.quads.push(Quad::ring(rect, 20.0, 6.0, [1.0; 4]));
        content.quads.push(Quad::card_shadow(rect, 20.0, 2.0, 10.0, [0.0, 0.0, 0.0, 0.1]));
        content.quads.push(Quad::shadow(rect, 20.0, 8.0, 60.0, [0.0, 0.0, 0.0, 0.5]));
        content.quads.push(Quad::ring(rect, 20.0, 2.0, [1.0; 4]));
        let layers = vec![
            Layer::Glass { shapes: vec![GlassShape::circle(Vec2::ZERO, 10.0)], params: Default::default() },
            Layer::Content(content),
        ];
        assert_eq!(flat_violations(&layers, 2.0).len(), 4);
    }

    #[test]
    fn liquid_mode_still_paints_glass() {
        let mut ui = ui();
        row(&mut ui);
        ui.layout();
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        assert!(layers.iter().any(|l| matches!(l, Layer::Glass { .. })));
    }

    #[test]
    fn flat_mode_stops_presses_stretch_and_merging() {
        let mut ui = flat_ui();
        let (_, button, _) = row(&mut ui);
        ui.layout();
        assert!(ui.press_target(button).is_none(), "no lens, no swell");
        assert_eq!(ui.theme().config().glass.squash(), 0.0);
        assert_eq!(ui.theme().config().glass.group_fillet(), 0.0);
    }

    #[test]
    fn paint_orders_glass_before_its_content() {
        let mut ui = ui();
        row(&mut ui);
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        let kinds: Vec<&str> = layers
            .iter()
            .map(|l| match l {
                Layer::Glass { .. } => "glass",
                Layer::Content(_) => "content",
                Layer::Image(_) => "image",
            })
            .collect();
        assert_eq!(kinds, vec!["glass", "content"]);
    }

    /// Every icon is drawn after all the glass that could cover it: in the same stack's content
    /// layer, which follows its glass, and no later glass layer reaches over it. So the glass'
    /// blur, refraction and dispersion never touch an icon's pixels.
    fn assert_icons_above_glass(layers: &[Layer<'_>]) {
        let mut icon_layers = 0;
        for (i, layer) in layers.iter().enumerate() {
            let Layer::Content(c) = layer else { continue };
            for icon in &c.icons {
                icon_layers += 1;
                for later in &layers[i + 1..] {
                    let Layer::Glass { shapes, .. } = later else { continue };
                    for shape in shapes {
                        let reach = shape.half_size * shape.stretch.max_element().max(1.0) + Vec2::splat(1.0);
                        let covers =
                            (icon.rect.center() - shape.center).abs().cmple(reach + icon.rect.size / 2.0);
                        assert!(
                            !covers.all(),
                            "glass {:?} lies over the icon {:?} drawn before it",
                            (shape.center, shape.half_size),
                            icon.rect
                        );
                    }
                }
            }
        }
        assert!(icon_layers > 0, "the scene has icons");
    }

    #[test]
    fn icons_are_drawn_above_every_glass_that_could_cover_them() {
        // A bar (glass) holding a glass button with an icon, a glass card with its own button
        // and icon (glass nested in glass), and a plain icon button, at rest and held.
        let mut ui = ui();
        let bar = ui.add(
            ui.root(),
            Widget::container().with_background(Background::Glass(GlassLevel::Regular)).with_radius(CAPSULE),
            Style {
                size: Size { width: length(300.0), height: length(56.0) },
                align_items: AlignItems::CENTER,
                gap: Size { width: length(12.0), height: length(0.0) },
                padding: taffy::Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
        );
        let button = |ui: &mut Ui, parent: NodeId, id: u32, glass: bool| {
            let mut widget = Widget::container().with_action(ActionId(id)).with_radius(CAPSULE);
            if glass {
                widget = widget.with_background(Background::Glass(GlassLevel::Thin));
            }
            let b = ui.add(
                parent,
                widget,
                Style {
                    size: Size { width: length(44.0), height: length(44.0) },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
            );
            ui.add(b, Widget::icon(axion_compositor::Icon::Plus, 20.0), Style::default());
        };
        button(&mut ui, bar, 1, false);
        button(&mut ui, bar, 2, true);
        let card = ui.add(
            bar,
            Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(CAPSULE),
            Style {
                size: Size { width: length(100.0), height: length(48.0) },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
        );
        button(&mut ui, card, 3, false);
        ui.layout();
        for held in [false, true] {
            if held {
                ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
                ui.handle(UiInput::PointerDown);
                ui.handle(UiInput::PointerMove(Vec2::new(40.0, 36.0)));
                for _ in 0..30 {
                    ui.animate(1.0 / 60.0);
                }
            }
            let mut layers = Vec::new();
            ui.paint(&mut layers);
            assert_icons_above_glass(&layers);
        }
    }

    #[test]
    fn a_held_button_stretches_its_icon_with_its_glass() {
        let mut ui = ui();
        let (_, button, _) = row(&mut ui);
        ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
        let mut style = ui.style(button);
        style.justify_content = JustifyContent::CENTER;
        style.align_items = AlignItems::CENTER;
        ui.set_style(button, style);
        ui.layout();
        ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(Vec2::new(60.0, 28.0)));
        for _ in 0..40 {
            ui.animate(1.0 / 60.0);
        }
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        assert_icons_above_glass(&layers);
        let lens = layers
            .iter()
            .filter_map(|l| if let Layer::Glass { shapes, .. } = l { shapes.last().copied() } else { None })
            .next_back()
            .expect("the lens");
        let icon = layers
            .iter()
            .filter_map(|l| if let Layer::Content(c) = l { c.icons.first().copied() } else { None })
            .next_back()
            .expect("the icon");
        // Same transform as the glass: scaled by the same amount and carried along with the
        // lens as it follows the pointer a little.
        assert!((icon.rect.center() - lens.center).length() < 0.01);
        assert!(lens.center.x > 28.5);
        assert!(icon.rect.size.x > 20.0 * 1.2, "scaled with the lens: {:?}", icon.rect.size);
        // Stretched along the pull (x) and narrower across it, like the glass.
        assert!(icon.rect.size.x / icon.rect.size.y > 1.0 + 1e-3, "{:?}", icon.rect.size);
        assert!(lens.stretch.x > 1.0 && lens.stretch.y < 1.0);
    }

    fn glass_and_icons(ui: &Ui) -> (Vec<GlassShape>, Vec<Rect>, usize) {
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        let mut shapes = Vec::new();
        let mut icons = Vec::new();
        let mut quads = 0;
        for layer in &layers {
            match layer {
                Layer::Glass { shapes: s, .. } => shapes.extend(s.iter().copied()),
                Layer::Content(c) => {
                    icons.extend(c.icons.iter().map(|i| i.rect));
                    quads += c.quads.len();
                }
                Layer::Image(_) => {}
            }
        }
        (shapes, icons, quads)
    }

    /// The stretch of a held button at a pointer distance: (icon size ratio x/y, glass stretch).
    fn pulled(distance: f32) -> (f32, f32) {
        let mut ui = ui();
        let (_, button, _) = row(&mut ui);
        ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
        let mut style = ui.style(button);
        style.justify_content = JustifyContent::CENTER;
        style.align_items = AlignItems::CENTER;
        ui.set_style(button, style);
        ui.layout();
        ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(Vec2::new(28.0 + distance, 28.0)));
        for _ in 0..200 {
            ui.animate(1.0 / 60.0);
        }
        let (shapes, icons, _) = glass_and_icons(&ui);
        (icons[0].size.x / icons[0].size.y, shapes[1].stretch.x)
    }

    #[test]
    fn the_drag_stretch_grows_with_distance_but_saturates_at_the_maximum() {
        let max = 1.0 + axion_config::Config::default().glass.drag_stretch_max;
        let (_, near) = pulled(5.0);
        let (_, mid) = pulled(30.0);
        let (_, far) = pulled(150.0);
        let (icon_far, huge) = pulled(1.0e6);
        assert!(near > 1.0 && near < mid && mid < far && far <= huge, "{near} {mid} {far} {huge}");
        // Resistance: the second 25 px add less than the first 25.
        assert!((mid - near) / 25.0 < (near - 1.0) / 5.0, "per-px gain falls");
        assert!((huge - max).abs() < 0.002, "asymptote {huge} vs {max}");
        // The icon is deformed by the same amount (its aspect, not just its place).
        assert!(icon_far > 1.0 + (max - 1.0) * 0.8, "{icon_far}");
    }

    #[test]
    fn small_buttons_need_a_long_pull_to_approach_the_maximum() {
        let max = axion_config::Config::default().glass.drag_stretch_max;
        let (_, at_80) = pulled(80.0);
        let (_, at_300) = pulled(300.0);
        let (_, at_5000) = pulled(1.0e6);
        // 44 px buttons use the 24 px minimum range (a thumb's pull): 80 px is well on the way
        // (the real glass stretches up to x1.6 within a finger's travel), 300 px nearly there.
        assert!((at_80 - 1.0) > max * 0.5, "{at_80}");
        assert!((at_300 - 1.0) < max * 0.95 && at_300 > at_80, "{at_300}");
        assert!((at_5000 - 1.0) > max * 0.95, "{at_5000}");
    }

    /// Half extents of a glass shape's bounding box as drawn (the shader's stretch about the
    /// centre along `stretch_angle`).
    fn shape_half_extents(shape: &GlassShape) -> Vec2 {
        let (c, s) = (shape.stretch_angle.cos(), shape.stretch_angle.sin());
        let (a, b) = (shape.stretch.x, shape.stretch.y);
        let m00 = a * c * c + b * s * s;
        let m11 = a * s * s + b * c * c;
        let m01 = (a - b) * c * s;
        Vec2::new(
            shape.half_size.x * m00.abs() + shape.half_size.y * m01.abs(),
            shape.half_size.x * m01.abs() + shape.half_size.y * m11.abs(),
        )
    }

    /// Pointer pulls of the numerical checks: along x and along y, at several distances.
    const PULLS: [f32; 6] = [0.0, 6.0, 25.0, 80.0, 300.0, 600.0];

    #[test]
    fn a_held_buttons_icon_deforms_exactly_like_its_glass() {
        for axis in [Vec2::X, Vec2::Y] {
            let mut rest: Option<(Vec2, Vec2)> = None;
            for distance in PULLS {
                let mut ui = ui();
                let (_, button, _) = row(&mut ui);
                ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
                let mut style = ui.style(button);
                style.justify_content = JustifyContent::CENTER;
                style.align_items = AlignItems::CENTER;
                ui.set_style(button, style);
                ui.layout();
                let start = Vec2::new(28.0, 28.0);
                ui.handle(UiInput::PointerMove(start));
                ui.handle(UiInput::PointerDown);
                ui.handle(UiInput::PointerMove(start + axis * distance));
                for _ in 0..240 {
                    ui.animate(1.0 / 120.0);
                }
                let (shapes, icons, _) = glass_and_icons(&ui);
                let (glass, icon) = (shape_half_extents(&shapes[1]) * 2.0, icons[0]);
                // The held glass is bigger than at rest by its swell; compare against the
                // unpressed 44 px lens and 20 px icon.
                let (gw, gh) = (glass.x / 44.0, glass.y / 44.0);
                let (iw, ih) = (icon.size.x / 20.0, icon.size.y / 20.0);
                println!("{axis:?} pull {distance:>4}: glass {gw:.4} x {gh:.4}, icon {iw:.4} x {ih:.4}");
                assert!((gw - iw).abs() < 0.01 * gw, "width ratio: glass {gw} icon {iw}");
                assert!((gh - ih).abs() < 0.01 * gh, "height ratio: glass {gh} icon {ih}");
                // Where it sits inside the glass is where it sits at rest: still centred.
                assert!((icon.center() - shapes[1].center).length() < 0.01);
                if distance == 0.0 {
                    rest = Some((glass, icon.size));
                } else if let Some((g0, i0)) = rest {
                    // It really changes with the pull: the glass's growth is the icon's.
                    assert!(glass.x != g0.x || glass.y != g0.y);
                    assert!(icon.size.x != i0.x || icon.size.y != i0.y);
                }
            }
        }
    }

    /// A glass capsule of three icon buttons (`press_whole`, like the toolbar's nav group).
    fn group(ui: &mut Ui) -> Vec<NodeId> {
        let root = ui.root();
        let group = ui.add(
            root,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thin))
                .with_radius(CAPSULE)
                .pressed_whole(),
            Style {
                size: Size { width: length(148.0), height: length(44.0) },
                padding: taffy::Rect {
                    left: length(4.0),
                    right: length(4.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                gap: Size { width: length(2.0), height: length(0.0) },
                ..Default::default()
            },
        );
        (0..3)
            .map(|i| {
                let button = ui.add(
                    group,
                    Widget::container().with_action(ActionId(10 + i)).with_radius(CAPSULE),
                    Style {
                        size: Size { width: length(44.0), height: length(44.0) },
                        justify_content: JustifyContent::CENTER,
                        align_items: AlignItems::CENTER,
                        ..Default::default()
                    },
                );
                ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
                button
            })
            .collect()
    }

    #[test]
    fn every_icon_of_a_pulled_glass_group_deforms_with_the_group() {
        let mut rest_icons: Vec<Rect> = Vec::new();
        let mut rest_glass = Vec2::ZERO;
        for axis in [Vec2::X, Vec2::Y] {
            for distance in PULLS {
                let mut ui = ui();
                group(&mut ui);
                ui.layout();
                let start = Vec2::new(72.0, 22.0);
                if distance == 0.0 && axis == Vec2::X {
                    // The unpressed group.
                    let (shapes, icons, _) = glass_and_icons(&ui);
                    rest_glass = shape_half_extents(&shapes[0]) * 2.0;
                    rest_icons = icons;
                }
                ui.handle(UiInput::PointerMove(start));
                ui.handle(UiInput::PointerDown);
                ui.handle(UiInput::PointerMove(start + axis * distance));
                for _ in 0..240 {
                    ui.animate(1.0 / 120.0);
                }
                let (shapes, icons, _) = glass_and_icons(&ui);
                assert_eq!(shapes.len(), 1, "one glass for the whole group");
                let glass = &shapes[0];
                let g = shape_half_extents(glass) * 2.0 / rest_glass;
                assert_eq!(icons.len(), 3);
                for (rest, held) in rest_icons.iter().zip(&icons) {
                    // Each icon keeps its place inside the glass, scaled by the glass's own
                    // stretch about the group's centre.
                    let rest_off = rest.center() - Vec2::new(74.0, 22.0);
                    let want = glass.center + rest_off * g;
                    let (iw, ih) = (held.size.x / rest.size.x, held.size.y / rest.size.y);
                    println!(
                        "{axis:?} pull {distance:>4}: glass {:.4} x {:.4}, icon size {iw:.4} x {ih:.4}, \
                         offset err {:.3} px",
                        g.x,
                        g.y,
                        (held.center() - want).length()
                    );
                    assert!((iw - g.x).abs() < 0.01 * g.x && (ih - g.y).abs() < 0.01 * g.y);
                    assert!((held.center() - want).length() < 0.6, "{:?} vs {want:?}", held.center());
                }
            }
        }
    }

    #[test]
    fn glass_nested_in_a_pulled_group_is_deformed_with_it() {
        let mut ui = ui();
        let buttons = group(&mut ui);
        // A small glass pill inside the group's last button slot.
        let pill = ui.add(
            buttons[2],
            Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(CAPSULE),
            Style {
                position: Position::Absolute,
                inset: taffy::Rect { left: length(4.0), top: length(10.0), right: auto(), bottom: auto() },
                size: Size { width: length(36.0), height: length(24.0) },
                ..Default::default()
            },
        );
        ui.layout();
        let at_rest = ui.frame(pill).center();
        let (rest_shapes, _, _) = glass_and_icons(&ui);
        let start = Vec2::new(72.0, 22.0);
        ui.handle(UiInput::PointerMove(start));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(start + Vec2::new(600.0, 0.0)));
        for _ in 0..240 {
            ui.animate(1.0 / 120.0);
        }
        let (shapes, _, _) = glass_and_icons(&ui);
        assert_eq!(shapes.len(), rest_shapes.len());
        let group = shapes.iter().max_by(|a, b| a.half_size.x.total_cmp(&b.half_size.x)).expect("group");
        let inner = shapes.iter().min_by(|a, b| a.half_size.x.total_cmp(&b.half_size.x)).expect("pill");
        let g = shape_half_extents(group) / (Vec2::new(148.0, 44.0) / 2.0);
        let want = group.center + (at_rest - Vec2::new(74.0, 22.0)) * g;
        assert!((inner.center - want).length() < 0.6, "{:?} vs {want:?}", inner.center);
        assert!((inner.half_size.x / 18.0 - g.x).abs() < 0.01, "{} vs {}", inner.half_size.x / 18.0, g.x);
    }

    /// A popover opening: its glass buttons (and glass nested in them) follow the popover's
    /// animated frame exactly like its content: same scale, offset and overshoot.
    #[test]
    fn glass_nested_in_an_opening_popover_follows_its_visual_frame() {
        for flat in [false, true] {
            let mut config = axion_config::Config::default();
            if flat {
                config.glass.style = axion_config::GlassStyle::Flat;
            }
            let mut ui = Ui::new(Theme::new(&config, false), 1.0);
            ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
            let root = ui.root();
            let popover = ui.add(
                root,
                Widget::container().with_background(Background::Glass(GlassLevel::Regular)).with_radius(24.0),
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(300.0),
                        top: length(100.0),
                        right: auto(),
                        bottom: auto(),
                    },
                    size: Size { width: length(200.0), height: length(160.0) },
                    ..Default::default()
                },
            );
            let button = ui.add(
                popover,
                Widget::container()
                    .with_background(Background::Glass(GlassLevel::Thin))
                    .with_action(ActionId(77))
                    .with_radius(CAPSULE),
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(140.0),
                        top: length(100.0),
                        right: auto(),
                        bottom: auto(),
                    },
                    size: Size { width: length(44.0), height: length(44.0) },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
            );
            ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
            ui.layout();
            let layout = ui.frame(popover);
            let inner = ui.frame(button);
            // Growing from a small drop, overshooting past the final size, settled.
            // (From just past `motion.content_reveal_from`: below it the content is hidden.)
            let steps = [(0.86, 0.85), (0.9, 0.9), (1.0, 1.0), (1.12, 1.08), (0.97, 0.98)];
            for (kx, ky) in steps {
                let size = layout.size * Vec2::new(kx, ky);
                let origin = layout.origin + Vec2::new(10.0, -6.0) * (1.0 - kx) + (layout.size - size) / 2.0;
                ui.set_visual_frame(popover, Some(Rect { origin, size }));
                let mut layers = Vec::new();
                ui.paint(&mut layers);
                // The expected rect of the button: the layout rect mapped like the content.
                let ratio = size / layout.size;
                let centre = origin + size / 2.0 + (inner.center() - layout.center()) * ratio;
                let want = Rect { origin: centre - inner.size * ratio / 2.0, size: inner.size * ratio };
                let icon = layers
                    .iter()
                    .filter_map(|l| if let Layer::Content(c) = l { c.icons.first().copied() } else { None })
                    .next_back()
                    .expect("the icon");
                assert!(
                    (icon.rect.center() - want.center()).length() < 0.01,
                    "flat {flat} {kx}: icon {:?} vs {want:?}",
                    icon.rect
                );
                if flat {
                    assert!(layers.iter().all(|l| !matches!(l, Layer::Glass { .. })));
                    continue;
                }
                let thin = layers
                    .iter()
                    .filter_map(|l| {
                        if let Layer::Glass { shapes, .. } = l { shapes.last().copied() } else { None }
                    })
                    .next_back()
                    .expect("the button's glass");
                assert!(
                    (thin.center - want.center()).length() < 0.01,
                    "{kx}: glass centre {:?} vs {:?}",
                    thin.center,
                    want.center()
                );
                assert!((thin.half_size - want.size / 2.0).length() < 0.01, "{kx}: {:?}", thin.half_size);
                assert!((thin.center - icon.rect.center()).length() < 0.01);
            }
        }
    }

    #[test]
    fn no_drag_stretch_in_flat_mode() {
        let mut config = axion_config::Config::default();
        config.glass.style = axion_config::GlassStyle::Flat;
        let mut ui = Ui::new(Theme::new(&config, false), 1.0);
        ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
        let (_, button, _) = row(&mut ui);
        ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
        ui.layout();
        ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(Vec2::new(280.0, 28.0)));
        for _ in 0..120 {
            ui.animate(1.0 / 60.0);
        }
        let (shapes, _, _) = glass_and_icons(&ui);
        assert!(shapes.iter().all(|s| (s.stretch.x - 1.0).abs() < 1e-5), "{:?}", shapes);
    }

    #[test]
    fn a_switch_with_an_action_has_no_highlight_plate() {
        let mut ui = ui();
        let (_, parent, _) = row(&mut ui);
        let toggle = ui.add(parent, Widget::toggle(true).with_action(ActionId(7)), Style::default());
        ui.layout();
        let rest = glass_and_icons(&ui).2;
        let c = ui.frame(toggle).center();
        ui.handle(UiInput::PointerMove(c));
        assert_eq!(glass_and_icons(&ui).2, rest, "hover adds no fill");
        ui.handle(UiInput::PointerDown);
        assert!(glass_and_icons(&ui).2 <= rest, "pressed adds no fill");
    }

    #[test]
    fn a_pressed_button_is_a_lens_carrying_its_icon() {
        let mut ui = ui();
        let (_, button, _) = row(&mut ui);
        ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
        let mut style = ui.style(button);
        style.justify_content = JustifyContent::CENTER;
        style.align_items = AlignItems::CENTER;
        ui.set_style(button, style);
        ui.layout();
        let (rest_shapes, rest_icons, _) = glass_and_icons(&ui);
        assert_eq!(rest_shapes.len(), 1);
        ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(Vec2::new(48.0, 28.0)));
        for _ in 0..60 {
            ui.animate(1.0 / 60.0);
        }
        let (shapes, icons, quads) = glass_and_icons(&ui);
        // The bar's glass and the button's lens, in one pass, so they flow together.
        assert_eq!(shapes.len(), 2);
        let lens = shapes[1];
        assert!(lens.half_size.x > 22.0 * 1.3, "it swells");
        assert!(lens.center.x > 28.5, "it follows the pointer");
        assert!(lens.glow > 0.0, "it is lighter");
        // No plain highlight: the lens is the feedback.
        assert_eq!(quads, 0);
        // The icon grows and stretches with the glass and moves with it.
        let (rest, held) = (rest_icons[0], icons[0]);
        assert!((rest.center() - Vec2::splat(28.0)).length() < 1.0);
        assert!((held.center() - lens.center).length() < 0.01, "rides: {:?}", held.center());
        assert!(held.size.x > rest.size.x * 1.3);
        // Released, it springs back into the bar.
        ui.handle(UiInput::PointerUp);
        for _ in 0..120 {
            ui.animate(1.0 / 60.0);
        }
        assert_eq!(glass_and_icons(&ui).0.len(), 1);
    }

    #[test]
    fn glass_pressed_whole_is_one_lens_carrying_all_its_buttons() {
        let mut ui = ui();
        // A capsule of three buttons (the toolbar's nav group), one element.
        let capsule = ui.add(
            ui.root(),
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thin))
                .with_radius(CAPSULE)
                .pressed_whole(),
            Style {
                size: Size { width: length(140.0), height: length(44.0) },
                padding: taffy::Rect {
                    left: length(4.0),
                    right: length(4.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
        );
        for id in 1..=3 {
            let button = ui.add(
                capsule,
                Widget::container().with_action(ActionId(id)).with_radius(CAPSULE),
                Style {
                    size: Size { width: length(44.0), height: length(44.0) },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
            );
            ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
        }
        ui.layout();
        let (_, rest_icons, _) = glass_and_icons(&ui);
        ui.handle(UiInput::PointerMove(Vec2::new(26.0, 22.0)));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(Vec2::new(46.0, 22.0)));
        for _ in 0..60 {
            ui.animate(1.0 / 60.0);
        }
        let (shapes, icons, quads) = glass_and_icons(&ui);
        // One shape: the whole capsule is the lens, no lens of the button inside it.
        assert_eq!(shapes.len(), 1);
        let lens = shapes[0];
        assert!(lens.half_size.x > 70.0, "it swells");
        assert!(lens.center.x > 70.5, "it follows the pointer");
        assert!(lens.glow > 0.0, "it is lighter");
        assert_eq!(quads, 0, "no plain highlight on the pressed button");
        // Every icon keeps its place inside the glass: scaled about the capsule's centre with
        // the glass and moving with it.
        for (rest, held) in rest_icons.iter().zip(&icons) {
            let expected = lens.center.x + (rest.center().x - 70.0) * (lens.half_size.x / 70.0);
            assert!((held.center().x - expected).abs() < 3.0, "{rest:?} → {held:?}");
            assert!((held.center().y - rest.center().y).abs() < 0.5);
        }
        ui.handle(UiInput::PointerUp);
        for _ in 0..120 {
            ui.animate(1.0 / 60.0);
        }
        let (shapes, icons, _) = glass_and_icons(&ui);
        assert!((shapes[0].half_size.x - 70.0).abs() < 0.5);
        assert!((icons[0].center() - rest_icons[0].center()).length() < 0.5);
    }

    #[test]
    fn joining_glass_is_neither_hit_nor_a_surface() {
        let mut ui = ui();
        let (bar, _, _) = row(&mut ui);
        let join = ui.add(
            ui.root(),
            Widget::container().with_background(Background::Glass(GlassLevel::Thin)).as_bridge(),
            Style {
                position: Position::Absolute,
                size: Size { width: length(100.0), height: length(100.0) },
                ..Default::default()
            },
        );
        ui.layout();
        let p = Vec2::new(200.0, 28.0);
        assert_ne!(ui.hit(Vec2::new(50.0, 80.0)), Some(join));
        assert_eq!(ui.glass_at(ui.root(), p, &[]).map(|g| g.0), Some(ui.frame(bar)));
        assert!(ui.glass_at(ui.root(), Vec2::new(50.0, 80.0), &[]).is_none());
    }

    /// A segmented control with three 100 x 30 segments at the top left.
    fn segmented_three(ui: &mut Ui, selected: usize) -> (NodeId, Vec<NodeId>) {
        let root = ui.root();
        let seg = ui.add(
            root,
            Widget::segmented(selected),
            Style { flex_direction: FlexDirection::Row, ..Default::default() },
        );
        let cell =
            || Style { size: Size { width: length(100.0), height: length(30.0) }, ..Default::default() };
        let cells = (0..3).map(|_| ui.add(seg, Widget::container(), cell())).collect();
        ui.layout();
        (seg, cells)
    }

    /// A plain click (press and release, no movement) on a segment makes the pill travel there
    /// on a spring: it starts where it was, is in between a few frames later and settles.
    #[test]
    fn a_click_on_a_segment_animates_the_pill() {
        let mut ui = ui();
        let (seg, cells) = segmented_three(&mut ui, 0);
        ui.handle(UiInput::PointerMove(ui.frame(cells[2]).center()));
        ui.handle(UiInput::PointerDown);
        let (_, events) = ui.handle(UiInput::PointerUp);
        assert_eq!(events, vec![UiEvent::ValueChanged { node: seg, value: 2.0 }]);
        let pos = |ui: &Ui| ui.knobs.get(&seg).map(|k| k.pos.value);
        assert_eq!(pos(&ui), Some(0.0), "the knob starts at the old segment");
        let mut seen = Vec::new();
        for _ in 0..8 {
            ui.animate(1.0 / 120.0);
            seen.push(pos(&ui).expect("still animating"));
        }
        assert!(seen.windows(2).all(|w| w[1] > w[0]), "moving right every frame: {seen:?}");
        assert!(seen[7] > 0.05 && seen[7] < 0.95, "in between after 8 frames: {seen:?}");
        for _ in 0..240 {
            ui.animate(1.0 / 120.0);
        }
        assert!(!ui.knobs.contains_key(&seg), "settled: the knob is gone");
        assert_eq!(ui.segment_pos(seg, 2), 1.0);
    }

    /// Settings rebuilds its page after every change: the rebuilt control takes the moving knob
    /// over, so the pill still travels instead of jumping.
    #[test]
    fn a_rebuilt_segmented_control_continues_the_pills_motion() {
        let mut ui = ui();
        let root = ui.root();
        let page = ui.add(root, Widget::container(), Style::default());
        let row_style = || Style { flex_direction: FlexDirection::Row, ..Default::default() };
        let cell =
            || Style { size: Size { width: length(100.0), height: length(30.0) }, ..Default::default() };
        let seg = ui.add(page, Widget::segmented(0), row_style());
        let cells: Vec<NodeId> = (0..3).map(|_| ui.add(seg, Widget::container(), cell())).collect();
        ui.layout();
        ui.handle(UiInput::PointerMove(ui.frame(cells[2]).center()));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerUp);
        for _ in 0..6 {
            ui.animate(1.0 / 120.0);
        }
        let before = ui.knobs.get(&seg).expect("moving").pos.value;
        assert!(before > 0.0 && before < 0.9);
        // The page is rebuilt with the new selection.
        ui.clear_children(page);
        let seg2 = ui.add(page, Widget::segmented(2), row_style());
        for _ in 0..3 {
            ui.add(seg2, Widget::container(), cell());
        }
        ui.layout();
        let adopted = ui.knobs.get(&seg2).expect("the rebuilt control took the knob over");
        assert!((adopted.pos.value - before).abs() < 1e-6, "continues from where it was");
        assert_eq!(adopted.pos.target, 1.0);
        ui.animate(1.0 / 120.0);
        let after = ui.knobs.get(&seg2).expect("still moving").pos.value;
        assert!(after > before && after < 1.0, "{before} -> {after}");
        assert!(ui.retired_knobs.is_empty());
    }

    /// A click on a slider's track makes the knob spring to that place (the value is set at
    /// once); dragging keeps it under the pointer.
    #[test]
    fn a_click_on_a_slider_track_animates_the_knob() {
        let mut ui = ui();
        let root = ui.root();
        let slider = ui.add(
            root,
            Widget::slider(0.0),
            Style { size: Size { width: length(200.0), height: length(24.0) }, ..Default::default() },
        );
        ui.layout();
        let frame = ui.frame(slider);
        let at = |x: f32| Vec2::new(frame.origin.x + x, frame.center().y);
        ui.handle(UiInput::PointerMove(at(188.0)));
        let (_, events) = ui.handle(UiInput::PointerDown);
        assert!(matches!(events[..], [UiEvent::ValueChanged { value, .. }] if value > 0.9));
        ui.handle(UiInput::PointerUp);
        assert_eq!(ui.knobs.get(&slider).map(|k| k.pos.value), Some(0.0), "starts at the old value");
        let mut seen = Vec::new();
        for _ in 0..6 {
            ui.animate(1.0 / 120.0);
            seen.push(ui.knobs.get(&slider).expect("moving").pos.value);
        }
        assert!(seen.windows(2).all(|w| w[1] > w[0]) && seen[5] < 0.9, "{seen:?}");
        for _ in 0..240 {
            ui.animate(1.0 / 120.0);
        }
        assert!(!ui.knobs.contains_key(&slider), "settled");
        // Dragging: the knob is where the pointer is, at once.
        ui.handle(UiInput::PointerMove(at(100.0)));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(at(40.0)));
        let value = ui.slider_value(slider).expect("slider");
        assert_eq!(ui.knobs.get(&slider).map(|k| k.pos.value), Some(value));
    }

    /// A tap that is over within one frame (touchpad tap) still shows the press swell for
    /// `motion.tap_hold` before it springs back.
    #[test]
    fn a_tap_shows_its_press_swell_before_springing_back() {
        let mut ui = ui();
        let (_, button, _) = row(&mut ui);
        ui.layout();
        ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerUp);
        let size = |ui: &Ui| ui.press_scale.get(&button).map(|p| p.scale.value);
        for _ in 0..4 {
            ui.animate(1.0 / 120.0);
        }
        assert!(size(&ui).is_some_and(|s| s > 1.0), "still swelling after 33 ms: {:?}", size(&ui));
        for _ in 0..240 {
            ui.animate(1.0 / 120.0);
        }
        assert!(size(&ui).is_none(), "sprung back and settled");
    }

    // ---- glass sheets under popups ----

    /// A glass sheet (with a glass button on it) and a popup glass over it, plus a toast of glass.
    struct SheetScene {
        ui: Ui,
        sheet: NodeId,
        menu: NodeId,
    }

    fn sheet_scene(config: &axion_config::Config) -> SheetScene {
        let mut ui = Ui::new(Theme::new(config, false), 1.0);
        ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
        let root = ui.root();
        let abs = |x: f32, y: f32, w: f32, h: f32| Style {
            position: Position::Absolute,
            inset: taffy::Rect { left: length(x), right: auto(), top: length(y), bottom: auto() },
            size: Size { width: length(w), height: length(h) },
            ..Default::default()
        };
        let plane = ui.add(root, Widget::container(), abs(0.0, 0.0, 800.0, 600.0));
        let sheet = ui.add(
            plane,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thick))
                .with_popup_cover()
                .with_radius(20.0),
            abs(100.0, 100.0, 500.0, 400.0),
        );
        ui.add(
            sheet,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thin))
                .with_action(ActionId(1))
                .with_radius(CAPSULE),
            abs(20.0, 20.0, 80.0, 30.0),
        );
        let overlay = ui.add(root, Widget::container(), abs(0.0, 0.0, 800.0, 600.0));
        let menu = ui.add(
            overlay,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Regular))
                .as_popup()
                .with_radius(14.0),
            abs(300.0, 200.0, 200.0, 150.0),
        );
        // A toast: glass over the sheet that is no popup.
        ui.add(
            overlay,
            Widget::container().with_background(Background::Glass(GlassLevel::Regular)).with_radius(14.0),
            abs(300.0, 520.0, 200.0, 40.0),
        );
        ui.set_visible(menu, false);
        ui.layout();
        SheetScene { ui, sheet, menu }
    }

    fn solid_config() -> axion_config::Config {
        let mut config = axion_config::Config::default();
        config.glass.sheet_under_popup = axion_config::SheetUnderPopup::Solid;
        config
    }

    fn settle_covers(ui: &mut Ui) {
        for _ in 0..120 {
            ui.animate(1.0 / 60.0);
        }
    }

    fn glass_count(ui: &Ui) -> usize {
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        layers.iter().map(|l| if let Layer::Glass { shapes, .. } = l { shapes.len() } else { 0 }).sum()
    }

    #[test]
    fn an_open_popup_turns_the_sheet_under_it_solid_and_closing_it_brings_the_glass_back() {
        let mut scene = sheet_scene(&solid_config());
        // Sheet, its button, and the toast: three live glass shapes.
        settle_covers(&mut scene.ui);
        assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0, "a toast is no popup");
        assert_eq!(glass_count(&scene.ui), 3);
        scene.ui.set_visible(scene.menu, true);
        scene.ui.set_popup(scene.menu, Popup::Open);
        scene.ui.layout();
        scene.ui.animate(1.0 / 60.0);
        let first = scene.ui.sheet_cover(scene.sheet);
        assert!(first > 0.0 && first < 1.0, "it starts turning: {first}");
        settle_covers(&mut scene.ui);
        assert!(scene.ui.sheet_cover(scene.sheet) > 0.99);
        // Only the popup and the toast are glass now; the sheet and its button are cards.
        assert_eq!(glass_count(&scene.ui), 2);
        // Closing: the sheet turns back while the popup is still shown.
        scene.ui.set_popup(scene.menu, Popup::Closing);
        scene.ui.animate(1.0 / 60.0);
        assert!(scene.ui.sheet_cover(scene.sheet) < 0.999);
        settle_covers(&mut scene.ui);
        assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0);
        assert_eq!(glass_count(&scene.ui), 4, "sheet, button, the (closing) popup and the toast");
        assert!(!scene.ui.covers_moving());
    }

    #[test]
    fn halfway_the_sheet_is_glass_and_card_at_once_without_a_jump() {
        let mut scene = sheet_scene(&solid_config());
        scene.ui.set_visible(scene.menu, true);
        scene.ui.layout();
        let cards = |ui: &Ui| {
            let mut layers = Vec::new();
            ui.paint(&mut layers);
            layers
                .iter()
                .filter_map(|l| if let Layer::Content(c) = l { Some(c.quads.iter()) } else { None })
                .flatten()
                .map(|q| q.color[3])
                .fold(0.0_f32, f32::max)
        };
        let before = cards(&scene.ui);
        let mut last = before;
        for _ in 0..40 {
            scene.ui.animate(1.0 / 120.0);
            let now = cards(&scene.ui);
            assert!((now - last).abs() < 0.2, "the card comes in smoothly: {last} -> {now}");
            last = now;
        }
        assert!(last > before, "a card is there now");
    }

    #[test]
    fn keep_flat_and_a_popup_that_is_not_over_the_sheet_change_nothing() {
        let mut keep = axion_config::Config::default();
        keep.glass.sheet_under_popup = axion_config::SheetUnderPopup::Keep;
        let mut scene = sheet_scene(&keep);
        scene.ui.set_visible(scene.menu, true);
        scene.ui.layout();
        settle_covers(&mut scene.ui);
        assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0);
        assert_eq!(glass_count(&scene.ui), 4);

        let mut scene = sheet_scene(&solid_config());
        scene.ui.set_visible(scene.menu, true);
        // A menu far from the sheet (and not over it).
        scene.ui.set_style(
            scene.menu,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect { left: length(650.0), right: auto(), top: length(10.0), bottom: auto() },
                size: Size { width: length(100.0), height: length(60.0) },
                ..Default::default()
            },
        );
        scene.ui.layout();
        settle_covers(&mut scene.ui);
        assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0);

        let mut flat = axion_config::Config::default();
        flat.glass.style = axion_config::GlassStyle::Flat;
        let mut scene = sheet_scene(&flat);
        scene.ui.set_visible(scene.menu, true);
        scene.ui.layout();
        settle_covers(&mut scene.ui);
        assert_eq!(glass_count(&scene.ui), 0, "flat mode has no glass, covered or not");
    }

    #[test]
    fn dim_keeps_the_glass_and_puts_a_veil_over_it() {
        let mut dim = axion_config::Config::default();
        dim.glass.sheet_under_popup = axion_config::SheetUnderPopup::Dim;
        let mut scene = sheet_scene(&dim);
        scene.ui.set_visible(scene.menu, true);
        scene.ui.layout();
        settle_covers(&mut scene.ui);
        assert_eq!(glass_count(&scene.ui), 4, "the sheet stays glass");
        let mut layers = Vec::new();
        scene.ui.paint(&mut layers);
        let veil = layers.iter().any(|l| {
            matches!(l, Layer::Content(c) if c.quads.iter().any(|q| q.color[..3] == [0.0, 0.0, 0.0] && q.color[3] > 0.2))
        });
        assert!(veil, "a veil lies over the sheet");
    }

    #[test]
    fn reduce_motion_turns_the_sheet_at_once_and_a_hidden_sheet_forgets_it() {
        let mut config = solid_config();
        config.glass.reduce_motion = true;
        let mut scene = sheet_scene(&config);
        scene.ui.set_visible(scene.menu, true);
        scene.ui.layout();
        scene.ui.animate(1.0 / 60.0);
        assert_eq!(scene.ui.sheet_cover(scene.sheet), 1.0);
        scene.ui.set_visible(scene.sheet, false);
        scene.ui.animate(1.0 / 60.0);
        assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0, "closed sheets reopen as glass");
    }

    /// A glass button with a backing card at (100, 100), 120 x 48.
    fn backed_button(ui: &mut Ui) -> NodeId {
        let node = ui.add(
            ui.root(),
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Regular))
                .with_backing(Backing::Card { paint: Paint::Surface, opacity: 0.8 })
                .with_action(ActionId(3))
                .with_radius(CAPSULE),
            Style {
                position: Position::Absolute,
                inset: taffy::Rect { left: length(100.0), top: length(100.0), right: auto(), bottom: auto() },
                size: Size { width: length(120.0), height: length(48.0) },
                ..Default::default()
            },
        );
        ui.layout();
        node
    }

    fn backing_quads(layers: &[Layer<'_>]) -> Vec<Rect> {
        layers
            .iter()
            .filter_map(|l| match l {
                Layer::Content(c) => Some(c.quads.iter().filter(|q| q.backing).map(|q| q.rect)),
                _ => None,
            })
            .flatten()
            .collect()
    }

    #[test]
    fn a_backing_plate_moves_with_its_glass_when_pressed_and_dragged() {
        let mut ui = ui();
        backed_button(&mut ui);
        let at_rest = {
            let mut layers = Vec::new();
            ui.paint(&mut layers);
            assert!(backing_violations(&layers, 1.0).is_empty());
            backing_quads(&layers)
        };
        assert_eq!(at_rest.len(), 1, "the plate is painted with the glass");
        ui.handle(UiInput::PointerMove(Vec2::new(160.0, 124.0)));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(Vec2::new(160.0 + 90.0, 124.0 + 30.0)));
        for _ in 0..90 {
            ui.animate(1.0 / 60.0);
        }
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        let (shapes, _, _) = glass_and_icons(&ui);
        let plates = backing_quads(&layers);
        assert_eq!(plates.len(), 1);
        // The glass has swollen and been pulled toward the pointer; the plate did the same.
        let glass = &shapes[0];
        assert!((plates[0].center() - glass.center).length() < 1.0, "{:?} vs {:?}", plates[0], glass.center);
        assert!(plates[0].size.x > at_rest[0].size.x, "the plate swells with the glass");
        assert!((glass.center - Vec2::new(160.0, 124.0)).length() > 1.0, "the glass followed the pointer");
        let bad = backing_violations(&layers, 1.0);
        assert!(bad.is_empty(), "{bad:?}");
    }

    #[test]
    fn backing_violations_finds_a_plate_left_behind() {
        use axion_compositor::Content;
        let glass = GlassShape::rounded_rect(Vec2::new(300.0, 200.0), Vec2::new(60.0, 24.0), 24.0);
        let mut content = Content::default();
        // The plate stayed where the glass was before it moved 120 px.
        content.quads.push(
            Quad::fill(
                Rect { origin: Vec2::new(120.0, 176.0), size: Vec2::new(120.0, 48.0) },
                24.0,
                [1.0; 4],
            )
            .as_backing(),
        );
        let layers =
            vec![Layer::Glass { shapes: vec![glass], params: Default::default() }, Layer::Content(content)];
        assert_eq!(backing_violations(&layers, 1.0).len(), 1);
    }

    #[test]
    fn merge_violations_finds_a_group_split_over_passes() {
        let group = Some(axion_compositor::MergeGroup { id: 4, fillet: 10.0 });
        let shape = |x: f32| GlassShape { group, ..GlassShape::circle(Vec2::new(x, 50.0), 20.0) };
        let glass = |shapes: Vec<GlassShape>| Layer::Glass { shapes, params: Default::default() };
        let together = vec![glass(vec![shape(10.0), shape(60.0)])];
        assert!(merge_violations(&together).is_empty());
        let split = vec![glass(vec![shape(10.0)]), glass(vec![shape(60.0)])];
        assert_eq!(merge_violations(&split).len(), 1);
    }

    #[test]
    fn plain_neighbours_carry_no_group_and_declared_ones_the_configs_fillet() {
        let mut ui = ui();
        let a = backed_button(&mut ui);
        let (shapes, _, _) = glass_and_icons(&ui);
        assert!(shapes.iter().all(|s| s.group.is_none()));
        let group = ui.new_merge_group(Fillet::Group);
        ui.set_merge_group(a, Some(group));
        let (shapes, _, _) = glass_and_icons(&ui);
        let fillet = ui.theme().config().glass.group_fillet();
        assert_eq!(shapes[0].group.map(|g| (g.id, g.fillet)), Some((group.id, fillet)));
    }

    /// A glass button at (100, 100), `w` x 40, with an action.
    fn glass_button(ui: &mut Ui, w: f32, in_place: bool) -> NodeId {
        let mut widget = Widget::container()
            .with_background(Background::Glass(GlassLevel::Regular))
            .with_action(ActionId(5))
            .with_radius(CAPSULE);
        if in_place {
            widget = widget.pressing_in_place();
        }
        let node = ui.add(
            ui.root(),
            widget,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect { left: length(100.0), top: length(100.0), right: auto(), bottom: auto() },
                size: Size { width: length(w), height: length(40.0) },
                ..Default::default()
            },
        );
        ui.layout();
        node
    }

    #[test]
    fn a_round_button_grows_on_hover_and_swells_on_press_without_overshooting_on_the_way_in() {
        let feel = axion_config::Config::default().motion.feel;
        let mut ui = ui();
        glass_button(&mut ui, 40.0, false);
        ui.handle(UiInput::PointerMove(Vec2::new(120.0, 120.0)));
        for _ in 0..60 {
            ui.animate(1.0 / 120.0);
        }
        let hover = glass_and_icons(&ui).0[0].half_size.x / 20.0;
        assert!((hover - feel.hover_scale).abs() < 0.02, "hover {hover}");
        let glow = glass_and_icons(&ui).0[0].glow;
        assert!(glow > 0.0, "the glass brightens on hover");
        ui.handle(UiInput::PointerDown);
        let mut peak: f32 = 0.0;
        let mut at_down = 0.0;
        // The kit's `PRESS_DOWN` lasts `press_down.duration`: the swell has arrived by then.
        let down_frame = (feel.press_down.duration * 120.0).ceil() as usize;
        for i in 1..=120 {
            ui.animate(1.0 / 120.0);
            let scale = glass_and_icons(&ui).0[0].half_size.x / 20.0;
            peak = peak.max(scale);
            if i == down_frame {
                at_down = scale;
            }
        }
        // x1.38 within the press-down time, never past it (no bounce on the way in).
        assert!(peak <= feel.press_round_scale + 0.005, "overshoot: {peak}");
        assert!(at_down > 1.0 + (feel.press_round_scale - 1.0) * 0.9, "{at_down}");
        ui.handle(UiInput::PointerUp);
        for _ in 0..120 {
            ui.animate(1.0 / 120.0);
        }
        let _ = ui.handle(UiInput::PointerMove(Vec2::new(600.0, 500.0)));
        for _ in 0..120 {
            ui.animate(1.0 / 120.0);
        }
        let rest = glass_and_icons(&ui).0[0].half_size.x / 20.0;
        assert!((rest - 1.0).abs() < 0.01, "back to rest: {rest}");
    }

    #[test]
    fn a_long_pill_pressed_in_place_grows_but_neither_follows_nor_stretches() {
        let mut ui = ui();
        glass_button(&mut ui, 300.0, true);
        ui.handle(UiInput::PointerMove(Vec2::new(250.0, 120.0)));
        ui.handle(UiInput::PointerDown);
        ui.handle(UiInput::PointerMove(Vec2::new(250.0 + 90.0, 120.0 + 40.0)));
        for _ in 0..240 {
            ui.animate(1.0 / 120.0);
        }
        let shape = glass_and_icons(&ui).0[0];
        assert!((shape.center - Vec2::new(250.0, 120.0)).length() < 0.01, "stays put: {:?}", shape.center);
        assert_eq!(shape.stretch, Vec2::ONE, "no stretch");
        let grown = shape.half_size.x / 150.0;
        assert!(
            grown > 1.04 && grown <= axion_config::Config::default().motion.feel.press_pill_scale + 0.005
        );
    }

    /// Whether the glass button's layer is painted in the dark scheme.
    fn button_is_dark(theme_dark: bool, adapt: bool, backdrop: Option<f32>) -> bool {
        let mut config = axion_config::Config::default();
        config.glass.adapt_to_content = adapt;
        let mut ui = Ui::new(Theme::new(&config, theme_dark), 1.0);
        ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
        glass_button(&mut ui, 40.0, false);
        let grid = backdrop.map(|v| vec![v; 32 * 32]);
        ui.set_backdrop(grid.as_deref());
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        layers
            .iter()
            .find_map(|l| if let Layer::Glass { params, .. } = l { Some(params.dark) } else { None })
            .expect("a glass layer")
    }

    #[test]
    fn small_glass_paints_its_labels_in_the_scheme_of_the_face_it_shows() {
        // Dark content under a light chrome: the glass shows its dark face, so its labels and
        // icons are painted dark-scheme (light); the other way round likewise.
        assert!(button_is_dark(false, true, Some(0.05)));
        assert!(!button_is_dark(false, true, Some(0.9)));
        assert!(!button_is_dark(true, true, Some(0.9)));
        assert!(button_is_dark(true, true, Some(0.05)));
        // Without a measurement, or when adapting is off, the scheme is the theme's.
        for dark in [false, true] {
            assert_eq!(button_is_dark(dark, true, None), dark);
            assert_eq!(button_is_dark(dark, false, Some(0.05)), dark);
            assert_eq!(button_is_dark(dark, false, Some(0.9)), dark);
        }
    }

    #[test]
    fn a_new_measurement_asks_for_a_repaint_only_when_it_differs() {
        let mut ui = ui();
        let flat = vec![0.5; 32 * 32];
        assert!(ui.set_backdrop(Some(&flat)));
        assert!(!ui.set_backdrop(Some(&flat)));
        let mut nearly = flat.clone();
        nearly[0] += 0.001;
        assert!(!ui.set_backdrop(Some(&nearly)), "below one 8-bit step");
        nearly[0] += 0.2;
        assert!(ui.set_backdrop(Some(&nearly)));
        assert!(ui.set_backdrop(None));
    }

    /// The blend of every content layer that holds an icon, in drawing order.
    fn icon_blends(
        mut config: axion_config::Config,
        dark: bool,
        tweak: impl Fn(&mut axion_config::Config),
    ) -> Vec<Blend> {
        tweak(&mut config);
        let mut ui = Ui::new(Theme::new(&config, dark), 1.0);
        ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
        let button = glass_button(&mut ui, 60.0, false);
        ui.add(button, Widget::icon(axion_compositor::Icon::Plus, 20.0), Style::default());
        ui.layout();
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        layers
            .iter()
            .filter_map(|l| if let Layer::Content(c) = l { Some(c) } else { None })
            .filter(|c| !c.icons.is_empty())
            .map(|c| c.blend)
            .collect()
    }

    #[test]
    fn icons_on_glass_blend_with_it_in_the_ink_of_their_scheme() {
        let config = axion_config::Config::default;
        assert_eq!(icon_blends(config(), false, |_| {}), [Blend::PlusDarker], "dark ink multiplies");
        assert_eq!(icon_blends(config(), true, |_| {}), [Blend::PlusLighter], "light ink adds");
        // Off: the ordinary blend. Flat mode has no glass to blend with.
        assert_eq!(icon_blends(config(), false, |c| c.glass.vibrancy = false), [Blend::Normal]);
        assert_eq!(
            icon_blends(config(), true, |c| c.glass.style = axion_config::GlassStyle::Flat),
            [Blend::Normal]
        );
    }

    #[test]
    fn a_label_off_glass_is_painted_normally() {
        let mut ui = ui();
        let root = ui.root();
        ui.add_label(root, "plain", TextStyle::Body, Style::default());
        ui.layout();
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        assert!(layers.iter().all(|l| !matches!(l, Layer::Content(c) if c.blend != Blend::Normal)));
    }

    #[test]
    fn a_face_does_not_flicker_while_the_backdrop_hovers_around_the_flip_point() {
        let faces = |hysteresis: f32, lumas: &[f32]| -> Vec<bool> {
            let mut config = axion_config::Config::default();
            config.glass.face_hysteresis = hysteresis;
            let mut ui = Ui::new(Theme::new(&config, false), 1.0);
            ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
            glass_button(&mut ui, 40.0, false);
            lumas
                .iter()
                .map(|&luma| {
                    ui.set_backdrop(Some(&vec![luma; 32 * 32]));
                    let mut layers = Vec::new();
                    ui.paint(&mut layers);
                    layers
                        .iter()
                        .find_map(
                            |l| if let Layer::Glass { params, .. } = l { Some(params.dark) } else { None },
                        )
                        .expect("a glass layer")
                })
                .collect()
        };
        // Video hovering either side of the flip point (0.36).
        let video = [0.33, 0.39, 0.33, 0.39, 0.34, 0.38];
        let without = faces(0.0, &video);
        assert!(without.windows(2).any(|w| w[0] != w[1]), "flickers without hysteresis: {without:?}");
        let with = faces(axion_config::Config::default().glass.face_hysteresis, &video);
        assert!(with.windows(2).all(|w| w[0] == w[1]), "steady with it: {with:?}");
        // A real change of content still flips it, both ways.
        let flips = faces(axion_config::Config::default().glass.face_hysteresis, &[0.05, 0.9, 0.05]);
        assert_eq!(flips, [true, false, true]);
    }
}

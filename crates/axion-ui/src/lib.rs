//! Axion's retained UI: a tree of widgets laid out with taffy (flexbox), drawn as
//! surfaces, shapes, text and icons through the compositor.
//!
//! The app builds the tree once and updates it in place (`set_text`, `set_visible`, …).
//! Input goes through [`Ui::handle`], which hit-tests, tracks hover/press/focus and edits
//! text fields, and reports [`UiEvent`]s. Layout is in logical pixels; painting converts to
//! physical pixels with the window's scale factor.

mod controls;
mod editor;
mod fields;
mod input;
mod layout;
mod paint;
mod theme;
mod tree;
mod widget;

use controls::{Held, toggle_geometry};
use paint::rounded_contains;

use std::cell::{Cell, RefCell, RefMut};
use std::collections::HashSet;
use std::time::{Duration, Instant};

use axion_compositor::glyphon::{self, FontSystem};
use axion_compositor::{Content, IconDraw, ImageDraw, Layer, Quad, Rect};
use axion_config::{Key, Modifiers};
use glam::Vec2;
pub use taffy;
use taffy::prelude::*;

pub use editor::Editor;
pub use theme::{BORDER, Paint, SurfaceLevel, SurfacePaint, TextStyle, Theme};
pub use widget::{ActionId, Align, Background, CAPSULE, Shadow, SurfaceRole, Tooltip, Widget, WidgetKind};
use widget::{break_lines, caret_x, index_at, layout_wrapped, measure, new_buffer, set_buffer_text};

const CARET_BLINK: Duration = Duration::from_millis(530);
const CARET_WIDTH: f32 = 1.5;
const DISABLED_ALPHA: f32 = 0.4;
/// Switch track size (logical px), the gap around its knob and the knob's shape.
const TOGGLE_SIZE: Vec2 = Vec2::new(63.0, 28.0);
const TOGGLE_INSET: f32 = 2.5;
/// Switches are green when on, whatever the accent (system convention).
const SWITCH_ON: [f32; 4] = [0.204, 0.780, 0.349, 1.0];
const TOGGLE_KNOB_ASPECT: f32 = 1.55;
const SLIDER_KNOB: f32 = 24.0;
const SLIDER_TRACK: f32 = 4.0;
/// A line slider's track thickness unless the widget sets its own.
const LINE_SLIDER: f32 = 4.0;
/// Below this opacity a widget (and its subtree) isn't drawn.
const MIN_VISIBLE: f32 = 0.01;
/// Limits of `appearance.text_scale`.
const MIN_TEXT_SCALE: f32 = 0.5;
const MAX_TEXT_SCALE: f32 = 3.0;
/// Clicks closer together than this (time, then distance in logical px) count as a double
/// (or triple) click in a text field.
const MULTI_CLICK_TIME: std::time::Duration = std::time::Duration::from_millis(450);
const MULTI_CLICK_DISTANCE: f32 = 4.0;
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
    /// The theme in dark, for planes that are always dark (see `set_plane_dark`).
    dark_theme: Theme,
    dark_planes: HashSet<NodeId>,
    /// Nodes that take up screen space other floating things keep clear of (see `claim_space`).
    space_claims: Vec<NodeId>,
    /// Whether the subtree being painted lies in a dark plane.
    painting_dark: Cell<bool>,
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
    /// The clip rectangles (physical px) of the clipped subtrees being painted, innermost last.
    clip_stack: RefCell<Vec<Rect>>,
    focus: Option<NodeId>,
    /// A slider, switch or segmented control being dragged.
    dragging: Option<NodeId>,
    held: Option<Held>,
    caret_epoch: Instant,
    needs_layout: bool,
    /// Containing blocks that still list a removed absolute box (see `refresh_stale_hoists`).
    stale_hoists: Vec<NodeId>,
}

/// A font system with the system's fonts. Loading them (scanning the font folders) is the slow
/// part: it is done once per process; every later window's UI starts from a copy of the
/// loaded database.
fn new_font_system() -> FontSystem {
    static LOADED: std::sync::OnceLock<(String, glyphon::fontdb::Database)> = std::sync::OnceLock::new();
    if let Some((locale, db)) = LOADED.get() {
        return FontSystem::new_with_locale_and_db(locale.clone(), db.clone());
    }
    let fonts = FontSystem::new();
    let _ = LOADED.set((fonts.locale().to_owned(), fonts.db().clone()));
    fonts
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
            fonts: RefCell::new(new_font_system()),
            dark_theme: Theme::new(theme.config(), true),
            dark_planes: HashSet::new(),
            space_claims: Vec::new(),
            painting_dark: Cell::new(false),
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
            held: None,
            clip_stack: RefCell::new(Vec::new()),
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

    /// Paints a plane (a child of the root) in the dark scheme whatever the theme - for
    /// controls over video, which is dark-surrounded however the browser looks.
    pub fn set_plane_dark(&mut self, plane: NodeId, dark: bool) {
        if dark {
            self.dark_planes.insert(plane);
        } else {
            self.dark_planes.remove(&plane);
        }
    }

    fn paint_theme(&self) -> &Theme {
        if self.painting_dark.get() { &self.dark_theme } else { &self.theme }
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
}

#[cfg(test)]
mod tests;

//! Axion's retained UI: a tree of widgets laid out with taffy (flexbox), drawn as Liquid Glass,
//! shapes, text and icons through the compositor.
//!
//! The app builds the tree once and updates it in place (`set_text`, `set_visible`, …).
//! Input goes through [`Ui::handle`], which hit-tests, tracks hover/press/focus and edits
//! text fields, and reports [`UiEvent`]s. Layout is in logical pixels; painting converts to
//! physical pixels with the window's scale factor.

mod cover;
mod editor;
mod fields;
mod glass;
mod input;
mod knob;
mod knobs;
mod layout;
mod paint;
mod press;
mod theme;
mod tree;
mod widget;

use glass::{Carry, Mark, PressXf, glass_shadow, marks, stretch_matrix, transform_since};
pub use glass::{backing_violations, flat_violations, merge_violations};
use knobs::{RetiredKnob, glow_of};
use paint::{Stack, rounded_contains};
use press::Press;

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

#[cfg(test)]
mod tests;

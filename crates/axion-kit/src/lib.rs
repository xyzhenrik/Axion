//! Axion's component library (docs/macos plan §3): immediate-mode builders on top of a
//! retained, keyed state store.
//!
//! - A screen is a function over [`Ui`]; it runs inside [`Ui::frame`] whenever something
//!   changed (input, a timer, a running animation, app state), not every display frame.
//! - Every widget has a string key, unique among its siblings: `ui.element("back")`. The full
//!   path (`toolbar/nav/back`) is the widget's id ([`KeyId`]) for state, tests and actions.
//! - Hover, press, focus, springs and control values live in the [`StateStore`] under that id,
//!   so they survive rebuilds. Keys that disappear can leave with a [`Transition`].
//! - Input is hit-tested against the previous frame's layout and queued per key; a builder
//!   takes its events when it finishes (dropped, or a terminal method like
//!   [`Builder::clicked`]).
//! - Layout is taffy (flexbox); sizes, radii and colours come from theme tokens through
//!   semantic methods ([`ControlSize`], [`ColorRole`], [`TextRole`]); raw numbers are for layout
//!   only.
//! - The output is a [`DrawList`] of layers in compositing order, with glass as
//!   `axion_glass` scenes (see [`draw`] for the compositor contract). Glass inside glass is
//!   refused ([`Violation::GlassInGlass`]).
//!
//! - Text is shaped with glyphon in the bundled Inter ([`TextEngine`], shared with the
//!   compositor through [`SharedText`]); icons are rasterised into a mask atlas ([`IconCache`]).
//!   `axion-compositor`'s `kit` module draws the list.

pub mod a11y;
pub mod atlas;
pub mod controls;
pub mod draw;
mod focus;
pub mod icons;
mod input;
mod key;
mod layout;
mod node;
mod response;
mod store;
pub mod text;
mod theme;
mod transition;
mod ui;

#[cfg(feature = "accesskit")]
pub use a11y::accesskit_tree::WindowA11y;
pub use a11y::{Live, Numeric};
pub use atlas::{AtlasSlot, MaskAtlas};
pub use axion_anim::{Motion, MotionToken};
pub use axion_config::{Chord, Modifiers, Scheme};
pub use axion_glass::{Arrow, ArrowEdge, Rect, ShapeKind};
pub use axion_icons::{Icon, Weight};
pub use draw::{CalloutPaint, DrawList, LAYER_COUNT, Layer, Level, MAX_GLASS_LEVEL, Prim, TextRef};
pub use focus::KitKeys;
pub use icons::{IconCache, IconPlace};
pub use input::{Drag, Events, InputEvent, PointerButton};
pub use key::{IntoKey, KeyHasher, KeyId};
pub use layout::{EstimateMeasure, TextMeasure};
pub use node::{Corner, GlassSpec, Ink, NodeId, PaintOp, Role, Sense, Shine, TextAlign};
pub use response::{
    Align, Builder, Container, Element, IconSize, IconWidget, Justify, Label, Response, Widget,
};
pub use store::{StateStore, WidgetState};
pub use text::{PlacedText, SharedText, TextBuffers, TextEngine, TextHandle};
pub use theme::{ColorRole, ControlSize, KitTheme, TextRole, Tuning, motion_table, rgba};
pub use transition::Transition;
pub use ui::{Clipboard, CursorShape, FrameInfo, Ui, UiContext, Violation};

/// Builder methods that take raw numbers on purpose (layout in pt). Everything else takes
/// tokens; the lint below enforces that in `axion-app`.
pub const LAYOUT_METHODS: &[&str] = &[
    "grow",
    "shrink",
    "width",
    "height",
    "min_width",
    "max_width",
    "min_height",
    "max_height",
    "gap",
    "padding",
    "padding_x",
    "padding_y",
    "at",
    "scroll_offset",
];

#[cfg(test)]
pub(crate) mod alloc_count {
    //! Counts heap allocations of the current thread while enabled.

    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    pub struct Counting;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    fn note() {
        // `try_with`: the thread-local may be gone while a thread shuts down.
        let _ = ON.try_with(|on| {
            if on.get() {
                let _ = COUNT.try_with(|c| c.set(c.get() + 1));
            }
        });
    }

    // SAFETY: forwards to the system allocator unchanged; only counts.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            note();
            // SAFETY: same contract as the caller's.
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: same contract as the caller's.
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            note();
            // SAFETY: same contract as the caller's.
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            note();
            // SAFETY: same contract as the caller's.
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    #[global_allocator]
    static GLOBAL: Counting = Counting;

    /// Allocations made by `f` on this thread.
    pub fn count<R>(f: impl FnOnce() -> R) -> (R, usize) {
        COUNT.with(|c| c.set(0));
        ON.with(|on| on.set(true));
        let r = f();
        ON.with(|on| on.set(false));
        (r, COUNT.with(Cell::get))
    }
}

#[cfg(test)]
mod lint {
    //! No numeric literals in kit builder calls inside `axion-app`, except the layout methods.

    use std::path::{Path, PathBuf};

    use super::LAYOUT_METHODS;

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Public method names of the kit's builders (`impl … Builder<…>` blocks, scanned from this
    /// crate's sources, controls included).
    fn kit_methods() -> Vec<String> {
        let mut files = Vec::new();
        rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut names = Vec::new();
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            let mut in_builder = false;
            for line in text.lines() {
                if line.starts_with("impl") {
                    in_builder = line.contains("Builder<");
                } else if line.starts_with('}') {
                    in_builder = false;
                }
                let line = line.trim_start();
                if !in_builder {
                    continue;
                }
                if let Some(rest) = line.strip_prefix("pub fn ") {
                    let name: String =
                        rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    if !name.is_empty() && !LAYOUT_METHODS.contains(&name.as_str()) {
                        names.push(name);
                    }
                }
            }
        }
        names.sort();
        names.dedup();
        names
    }

    /// Strips `//` comments and string/char literal contents.
    fn code_only(line: &str) -> String {
        let mut out = String::new();
        let mut chars = line.chars().peekable();
        let mut in_str = false;
        while let Some(c) = chars.next() {
            if in_str {
                if c == '\\' {
                    chars.next();
                } else if c == '"' {
                    in_str = false;
                    out.push('"');
                }
                continue;
            }
            match c {
                '"' => {
                    in_str = true;
                    out.push('"');
                }
                '/' if chars.peek() == Some(&'/') => break,
                _ => out.push(c),
            }
        }
        out
    }

    /// Whether `args` holds a bare number (not part of an identifier like `Glass2`).
    fn has_number(args: &str) -> bool {
        let bytes = args.as_bytes();
        bytes.iter().enumerate().any(|(i, b)| {
            b.is_ascii_digit() && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        })
    }

    /// Finds `.method(args)` calls with a numeric literal in their (single-line) arguments.
    pub(super) fn offences(source: &str, methods: &[String]) -> Vec<String> {
        let mut found = Vec::new();
        for (n, raw) in source.lines().enumerate() {
            let line = code_only(raw);
            let mut rest = line.as_str();
            while let Some(dot) = rest.find('.') {
                rest = &rest[dot + 1..];
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                let after = &rest[name.len()..];
                if name.is_empty() || !after.starts_with('(') || !methods.contains(&name) {
                    continue;
                }
                let mut depth = 0;
                let mut end = after.len();
                for (i, c) in after.char_indices() {
                    match c {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                end = i;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                if has_number(&after[1..end.max(1)]) {
                    found.push(format!("line {}: .{name}{}", n + 1, &after[..=end.min(after.len() - 1)]));
                }
            }
        }
        found
    }

    #[test]
    fn the_lint_finds_literals() {
        let methods = vec!["size".to_owned(), "corner".to_owned(), "glass".to_owned()];
        let src = "ui.element(\"a\").size(ControlSize::Large).width(40.0);\n\
                   ui.element(\"b\").corner(Corner::Radius(6.0)); // .corner(3)\n\
                   ui.element(\"c\").glass(Level::CHROME).label(\"12\");";
        let found = offences(src, &methods);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("line 2: .corner("));
    }

    #[test]
    fn no_numeric_literals_in_builder_calls_in_axion_app() {
        let methods = kit_methods();
        assert!(methods.iter().any(|m| m == "glass") && !methods.iter().any(|m| m == "gap"));
        let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../axion-app/src");
        let mut files = Vec::new();
        rust_files(&app, &mut files);
        let mut all = Vec::new();
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            if !text.contains("axion_kit") {
                continue;
            }
            for offence in offences(&text, &methods) {
                all.push(format!("{}: {offence}", file.display()));
            }
        }
        assert!(all.is_empty(), "use theme tokens, not numbers, in kit builder calls:\n{}", all.join("\n"));
    }
}

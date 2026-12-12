//! Gallery page `motion`: the two places where glass still changes shape (everything else, the
//! popovers and menus included, only fades).
//!
//! - **Split:** a glass button becoming two. A toolbar capsule gains a cell (back gains
//!   forward): the new cell comes out of its neighbour while the capsule grows, and goes back
//!   into it when it leaves. A lone glass button turns into two in a glass container with
//!   `.splits()`: the second circle slides out from under the first (`motion.split`).
//! - **Swap:** a button that stays where it is while its glyph changes (reload ↔ stop, play ↔
//!   pause, Shields on ↔ off): it swells briefly and cross-swaps the glyph in place
//!   (`motion.swap`, `motion.swap_swell`).
//!
//! Variants (`--variant`): `split` (`--capture-sequence`: the cells come at frame 10 and go at
//! frame 90), `swap` (glyphs change at frame 10 and back at frame 90), `two` (the split state,
//! settled). A `-reduced` suffix turns Reduce Motion on (everything at once).

use axion_kit::controls::media::MediaSize;
use axion_kit::{Align, Icon, IconSize, Justify, Level, PaintOp, Ui};

use super::{Msg, State};

/// What this page shows (`state.motion`).
#[derive(Debug, Default)]
pub struct PageState {
    /// The split state: two cells, two buttons.
    pub two: bool,
    /// The swapped glyphs: stop, pause, Shields off.
    pub swapped: bool,
}

/// A bright canvas behind the bar, so the glass has something to show.
const BLOCKS: &[[f32; 4]] = &[[1.0, 0.55, 0.16, 1.0], [0.0, 0.53, 1.0, 1.0], [0.2, 0.78, 0.35, 1.0]];

fn glass_circle(ui: &mut Ui<Msg>, key: &'static str, icon: Icon) {
    ui.element(key)
        .width(36.0)
        .height(36.0)
        .circle()
        .glass(Level::CHROME)
        .on_click(Msg::Clicked(key))
        .justify(Justify::Center)
        .align(Align::Center)
        .children(|ui| {
            ui.icon(icon).icon_size(IconSize::Toolbar);
        });
}

pub fn page(ui: &mut Ui<Msg>, state: &mut State) {
    let s = &state.motion;
    let (two, swapped) = (s.two, s.swapped);
    ui.column("page", |ui| {
        let bar = ui
            .row("bar", |ui| {
                // A capsule gaining a cell.
                ui.glass_group("nav", |ui| {
                    ui.toolbar_button("back", Icon::ChevronLeft).on_click(Msg::Clicked("back"));
                    if two {
                        ui.toolbar_button("forward", Icon::ChevronRight).on_click(Msg::Clicked("forward"));
                    }
                })
                .dividers();
                // A lone button turning into two.
                ui.glass_container("pair", |ui| {
                    glass_circle(ui, "share", Icon::Share);
                    if two {
                        glass_circle(ui, "bookmark", Icon::Bookmark);
                    }
                })
                .gap(8.0)
                .splits();
                ui.spacer();
                // Buttons whose glyph changes in place.
                let shield = if swapped { Icon::Shield } else { Icon::ShieldHalf };
                ui.toolbar_button("shields", shield).on_click(Msg::Clicked("shields"));
                ui.glass_group("actions", |ui| {
                    let reload = if swapped { Icon::X } else { Icon::ArrowClockwise };
                    ui.toolbar_button("reload", reload).on_click(Msg::Clicked("reload"));
                    ui.toolbar_button("new-tab", Icon::Plus).on_click(Msg::Clicked("new-tab"));
                });
                let play = if swapped { Icon::Pause } else { Icon::Play };
                ui.media_button("play", play, MediaSize::Custom(36.0)).on_click(Msg::Clicked("play"));
            })
            .padding(12.0)
            .gap(10.0)
            .align(Align::Center)
            .node();
        // A coloured backdrop, so the glass shows its edges.
        ui.paint(bar, PaintOp::Fill { color: BLOCKS[1].into(), inset: 0.0 });
        ui.row("canvas", |ui| {
            for (i, &color) in BLOCKS.iter().enumerate() {
                let block = ui.element(("block", i as u32)).grow(1.0).fill_height().node();
                ui.paint(block, PaintOp::Fill { color: color.into(), inset: 0.0 });
            }
        })
        .grow(1.0)
        .fill_height();
    })
    .grow(1.0)
    .align(Align::Stretch);
}

pub fn script(ui: &mut Ui<Msg>, state: &mut State, frame: usize) {
    let variant = state.variant.clone();
    let (base, reduced) = match variant.strip_suffix("-reduced") {
        Some(base) => (base, true),
        None => (variant.as_str(), false),
    };
    if frame == 0 && reduced {
        let mut theme = ui.theme().clone();
        theme.motion.reduce.enabled = true;
        ui.set_theme(theme);
    }
    let s = &mut state.motion;
    match (base, frame) {
        ("two", 0) => s.two = true,
        ("split", 10) => s.two = true,
        ("split", 90) => s.two = false,
        ("swap", 10) => s.swapped = true,
        ("swap", 90) => s.swapped = false,
        _ => {}
    }
}

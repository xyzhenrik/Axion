//! Pointer tests for the lists that float over the page (command palette, tab search, menus): a
//! real press, move and release at a row's pixels through `Ui::handle` must end in
//! `UiEvent::Clicked` with that row's action, however the browser reacts to the events in
//! between (a field losing focus) and whatever window-frame region (move / resize) lies under
//! it. (The address suggestions are kit rows: `browser::screens::toolbar`'s tests.)

use axion_compositor::Rect as Frame;
use axion_config::Config;
use axion_ui::taffy::NodeId;
use axion_ui::taffy::prelude::*;
use axion_ui::{ActionId, Ui, UiEvent, UiInput, Widget};
use glam::Vec2;

use crate::chrome::Chrome;

use crate::popover::Popover;

const WINDOW: Vec2 = Vec2::new(1400.0, 900.0);

/// A chrome in a 1400 x 900 window with its layout done.
struct Rig {
    config: Config,
    ui: Ui,
    chrome: Chrome,
}

impl Rig {
    fn new() -> Self {
        let config = Config::default();
        let mut ui = Ui::new(axion_ui::Theme::new(&config, false), 1.0);
        let chrome = Chrome::build(&mut ui, &config);
        ui.set_viewport(WINDOW, 1.0);
        let mut rig = Self { config, ui, chrome };
        rig.settle(|_| {});
        rig
    }

    /// Lays the window out, calling `each` once per frame.
    fn settle(&mut self, mut each: impl FnMut(&mut Ui)) {
        for _ in 0..3 {
            self.chrome.update(&mut self.ui);
            each(&mut self.ui);
            self.chrome.apply_layout(&mut self.ui, &self.config, WINDOW);
            self.ui.layout();
        }
    }

    fn page_top(&self) -> f32 {
        self.chrome.page_rect(&self.config, WINDOW).origin.y
    }
}

/// A left click at `p` as the browser feeds it: move, press, (the browser reacts to the press's
/// events in `between`), move again, release. Returns every event of the click.
fn click(ui: &mut Ui, p: Vec2, between: impl FnOnce(&mut Ui, &[UiEvent])) -> Vec<UiEvent> {
    ui.handle(UiInput::PointerMove(p));
    let (_, mut events) = ui.handle(UiInput::PointerDown);
    between(ui, &events);
    ui.handle(UiInput::PointerMove(p));
    events.extend(ui.handle(UiInput::PointerUp).1);
    events
}

fn clicked(events: &[UiEvent]) -> Vec<ActionId> {
    events
        .iter()
        .filter_map(|e| match e {
            UiEvent::Clicked { action, .. } => Some(*action),
            _ => None,
        })
        .collect()
}

fn focus_lost(events: &[UiEvent]) -> bool {
    events.iter().any(|e| matches!(e, UiEvent::FocusChanged { node: None }))
}

/// A popover built inside the bar it opens below (the page menu, Shields, the palette, the
/// suggestions) that reaches up into the bar's rows is not free toolbar space.
#[test]
fn a_popover_over_the_bar_is_not_a_drag_region() {
    let mut rig = Rig::new();
    let mut popover = Popover::build(
        &mut rig.ui,
        rig.chrome.bar_node(),
        22.0,
        Style { size: Size { width: length(300.0), height: length(220.0) }, ..Default::default() },
    );
    let target = Frame::new(500.0, 4.0, 300.0, 220.0);
    popover.open(&mut rig.ui, target);
    rig.settle(|_| {});
    let inside = Vec2::new(650.0, 40.0);
    assert!(rig.page_top() > inside.y, "the point lies in the bar's rows");
    assert!(rig.ui.covers(inside));
    assert!(
        !rig.chrome.is_drag_region(&rig.ui, &rig.config, inside),
        "the popover's padding moves the window"
    );
}

/// A text field in the window (as the old UI's fields are), for focus tests.
fn text_field(ui: &mut Ui) -> NodeId {
    let root = ui.root();
    ui.add_text_field(
        root,
        "",
        axion_ui::TextStyle::Body,
        Style {
            position: Position::Absolute,
            inset: Rect { left: length(500.0), top: length(10.0), right: auto(), bottom: auto() },
            size: Size { width: length(300.0), height: length(30.0) },
            ..Default::default()
        },
    )
}

/// A widget built for a list row keeps the focus; ordinary buttons still take it away.
#[test]
fn only_rows_that_ask_keep_the_focus() {
    let mut rig = Rig::new();
    let field = text_field(&mut rig.ui);
    rig.ui.focus(field);
    let button = rig.ui.add(
        rig.ui.root(),
        Widget::container().with_action(ActionId(90_999)),
        Style {
            position: Position::Absolute,
            inset: Rect { left: length(700.0), top: length(400.0), right: auto(), bottom: auto() },
            size: Size { width: length(100.0), height: length(40.0) },
            ..Default::default()
        },
    );
    rig.ui.layout();
    let at = rig.ui.frame(button).center();
    let events = click(&mut rig.ui, at, |_, _| {});
    assert!(focus_lost(&events));
    assert_eq!(clicked(&events), [ActionId(90_999)]);
}

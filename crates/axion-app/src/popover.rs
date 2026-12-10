//! A popover beside the bar or button it belongs to: a plain card that is shown at its place at
//! once and hidden at once.
//!
//! The page menu, account menu (and its submenus), Shields and downloads popovers, address
//! suggestions and the password prompt are built on it.

use axion_compositor::Rect as Frame;
use axion_ui::taffy::prelude::*;
use axion_ui::{Background, SurfaceLevel, Ui, Widget};
use glam::Vec2;

/// The surface of a popover.
pub const LEVEL: SurfaceLevel = SurfaceLevel::Thick;

pub struct Popover {
    parent: NodeId,
    root: NodeId,
    open: bool,
    target: Frame,
}

impl Popover {
    /// The popover's card as an absolute child of `parent`. `style` lays out its content (it is
    /// made absolute).
    pub fn build(ui: &mut Ui, parent: NodeId, radius: f32, style: Style) -> Self {
        let root = ui.add(
            parent,
            Widget::container().with_background(Background::Surface(LEVEL)).with_radius(radius).as_overlay(),
            Style { position: Position::Absolute, ..style },
        );
        ui.claim_space(root);
        ui.set_visible(root, false);
        Self { parent, root, open: false, target: Frame::default() }
    }

    /// Where it opens to (logical px).
    pub fn target(&self) -> Frame {
        self.target
    }

    /// The card: the popover's content goes in here.
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// Moves the popover to the front of its plane's children, so it is drawn above planes made
    /// after it.
    pub fn raise(&self, ui: &mut Ui) {
        let mut children = ui.children(self.parent);
        children.retain(|&n| n != self.root);
        children.push(self.root);
        ui.set_children(self.parent, &children);
    }

    /// The card's top edge (logical px; `None` while closed).
    pub fn top(&self) -> Option<f32> {
        self.open.then_some(self.target.origin.y)
    }

    /// The card's frame (`None` while closed).
    pub fn frame(&self) -> Option<Frame> {
        self.open.then_some(self.target)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Shows the popover at `target` (logical px); if already open it moves there.
    pub fn open(&mut self, ui: &mut Ui, target: Frame) {
        self.target = target;
        self.open = true;
        crate::menu::place(ui, self.root, self.parent, target);
        ui.set_visible(self.root, true);
    }

    /// Moves an open popover to `target` (the window or the layout changed).
    pub fn retarget(&mut self, ui: &mut Ui, target: Frame) {
        self.target = target;
        if self.open {
            crate::menu::place(ui, self.root, self.parent, target);
        }
    }

    /// Hides the popover.
    pub fn close(&mut self, ui: &mut Ui) {
        self.open = false;
        ui.set_visible(self.root, false);
    }

    /// Whether a point (logical px) is inside the open popover.
    pub fn contains(&self, ui: &Ui, p: Vec2) -> bool {
        self.is_open() && ui.frame(self.root).contains(p)
    }
}

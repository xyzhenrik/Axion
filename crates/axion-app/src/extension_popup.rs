//! The card an extension's toolbar popup (`action.default_popup`) is shown in: it appears below
//! the icon that was clicked, holding the popup page. The page is its own off-screen browser (see
//! `browser/ext_popup.rs`); its frames are drawn into the card's picture, the card only follows
//! the size the page wants. Built on [`Popover`] like the other popovers.

use axion_compositor::Rect as Frame;
use axion_config::Config;
use axion_ui::taffy::prelude::*;
use axion_ui::{Ui, Widget};
use glam::Vec2;

use crate::home::Image;
use crate::popover::Popover;

/// Padding around the page.
const PADDING: f32 = 6.0;
const RADIUS: f32 = 22.0;
/// The page's own corners, inside the card.
const PAGE_RADIUS: f32 = 16.0;
/// Clear space between the anchor and the card.
const GAP: f32 = 26.0;
/// The card stays this far from the window's edges.
const EDGE: f32 = 8.0;
/// Space kept between the card and the extensions list.
const CLEARANCE: f32 = 16.0;

pub struct ExtensionPopupCard {
    popover: Popover,
    picture: NodeId,
    /// Where the card was last sent (logical px).
    placed: Frame,
}

/// Moves `natural` (the card with nothing in the way) clear of `list` (the extensions list,
/// which lies above it): below it when that fits in the window, else beside it on the left,
/// else where it was (the list then covers part of it).
pub fn place_clear(natural: Frame, list: Option<Frame>, window: Vec2) -> Frame {
    let Some(list) = list else { return natural };
    let overlaps = natural.origin.x < list.origin.x + list.size.x + CLEARANCE
        && natural.origin.x + natural.size.x + CLEARANCE > list.origin.x
        && natural.origin.y < list.origin.y + list.size.y + CLEARANCE
        && natural.origin.y + natural.size.y + CLEARANCE > list.origin.y;
    if !overlaps {
        return natural;
    }
    let below = list.origin.y + list.size.y + CLEARANCE;
    if below + natural.size.y <= window.y - EDGE {
        return Frame::new(natural.origin.x, below, natural.size.x, natural.size.y);
    }
    let left = list.origin.x - CLEARANCE - natural.size.x;
    if left >= EDGE {
        return Frame::new(left, natural.origin.y, natural.size.x, natural.size.y);
    }
    natural
}

impl ExtensionPopupCard {
    /// A plane on the root of `ui`: build it after the chrome (see [`crate::browser`]).
    pub fn build(ui: &mut Ui) -> Self {
        let root = ui.root();
        let popover = Popover::build(
            ui,
            root,
            RADIUS,
            Style {
                flex_direction: FlexDirection::Column,
                padding: Rect {
                    left: length(PADDING),
                    right: length(PADDING),
                    top: length(PADDING),
                    bottom: length(PADDING),
                },
                ..Default::default()
            },
        );
        let picture = ui.add(
            popover.root(),
            Widget::image().with_radius(PAGE_RADIUS),
            Style {
                size: Size { width: length(1.0), height: length(1.0) },
                flex_shrink: 0.0,
                ..Default::default()
            },
        );
        Self { popover, picture, placed: Frame::default() }
    }

    /// How far below its anchor the card sits.
    pub fn gap(_config: &Config) -> f32 {
        GAP
    }

    /// The largest page that fits under `anchor` in a window of `window` (logical px).
    pub fn room(anchor: Frame, window: Vec2, gap: f32) -> Vec2 {
        let top = anchor.origin.y + anchor.size.y + gap;
        Vec2::new(
            (window.x - 2.0 * (EDGE + PADDING)).max(1.0),
            (window.y - top - EDGE - 2.0 * PADDING).max(1.0),
        )
    }

    /// Where the card goes for a page of `content` px: right-aligned with the anchor, inside
    /// the window.
    pub fn natural(anchor: Frame, window: Vec2, content: Vec2, gap: f32) -> Frame {
        let size = content + Vec2::splat(2.0 * PADDING);
        let right = anchor.origin.x + anchor.size.x + PADDING;
        let left = (right - size.x).clamp(EDGE, (window.x - size.x - EDGE).max(EDGE));
        Frame::new(left, anchor.origin.y + anchor.size.y + gap, size.x, size.y)
    }

    /// Opens below `anchor` for a page of `content` px; an open card takes the new size.
    pub fn show(&mut self, ui: &mut Ui, config: &Config, anchor: Frame, window: Vec2, content: Vec2) {
        let mut style = ui.style(self.picture);
        style.size = Size { width: length(content.x), height: length(content.y) };
        ui.set_style(self.picture, style);
        let target = Self::natural(anchor, window, content, Self::gap(config));
        self.placed = target;
        if self.popover.is_open() {
            self.popover.retarget(ui, target);
        } else {
            self.popover.open(ui, target);
        }
    }

    /// Moves an open card to `target`, e.g. out of the extensions list's way.
    pub fn follow(&mut self, ui: &mut Ui, target: Frame) {
        if (target.origin - self.placed.origin).abs().max_element() > 0.5
            || (target.size - self.placed.size).abs().max_element() > 0.5
        {
            self.placed = target;
            self.popover.retarget(ui, target);
        }
    }

    /// The page's latest frame (`None`: nothing yet). Only the part the card shows is drawn
    /// while the page is resized to a new size.
    pub fn set_picture(&mut self, ui: &mut Ui, image: Option<Image>, shown_px: Vec2) {
        let crop = image.as_ref().map(|(_, (w, h))| {
            let tex = Vec2::new(*w as f32, *h as f32).max(Vec2::ONE);
            Frame { origin: Vec2::ZERO, size: (shown_px / tex).min(Vec2::ONE) }
        });
        ui.set_image(self.picture, image);
        ui.set_image_crop(self.picture, crop);
    }

    /// Where the page is on screen (logical px).
    pub fn page_frame(&self, ui: &Ui) -> Frame {
        ui.frame(self.picture)
    }

    pub fn close(&mut self, ui: &mut Ui) {
        self.popover.close(ui);
    }

    /// Whether `p` is on the card (its page or its border).
    pub fn contains(&self, ui: &Ui, p: Vec2) -> bool {
        self.popover.contains(ui, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome::Chrome;
    use axion_ui::Theme;

    const WINDOW: Vec2 = Vec2::new(1200.0, 800.0);

    #[test]
    fn card_is_right_aligned_below_the_anchor() {
        let anchor = Frame::new(1000.0, 10.0, 40.0, 40.0);
        let card = ExtensionPopupCard::natural(anchor, WINDOW, Vec2::new(420.0, 480.0), GAP);
        assert_eq!(card.size, Vec2::new(432.0, 492.0));
        assert_eq!(card.origin.y, 10.0 + 40.0 + GAP);
        assert_eq!(card.origin.x + card.size.x, 1000.0 + 40.0 + PADDING);
    }

    #[test]
    fn card_stays_inside_the_window() {
        // An anchor near the left edge: the card is pushed in, never off-screen.
        let anchor = Frame::new(4.0, 10.0, 40.0, 40.0);
        let card = ExtensionPopupCard::natural(anchor, WINDOW, Vec2::new(420.0, 480.0), GAP);
        assert_eq!(card.origin.x, EDGE);
        // A small window: the room limits the page, the card fits.
        let small = Vec2::new(640.0, 480.0);
        let anchor = Frame::new(590.0, 10.0, 40.0, 40.0);
        let room = ExtensionPopupCard::room(anchor, small, GAP);
        assert!(room.x <= small.x - 2.0 * (EDGE + PADDING));
        let card = ExtensionPopupCard::natural(anchor, small, room, GAP);
        assert!(card.origin.x >= EDGE && card.origin.x + card.size.x <= small.x - EDGE + 0.5);
        assert!(card.origin.y + card.size.y <= small.y - EDGE + 0.5);
    }

    #[test]
    fn card_gives_way_to_the_extensions_list() {
        let natural = Frame::new(700.0, 76.0, 432.0, 300.0);
        let list = Frame::new(800.0, 60.0, 300.0, 200.0);
        let placed = place_clear(natural, Some(list), WINDOW);
        assert_eq!(placed.origin.y, 60.0 + 200.0 + CLEARANCE);
        assert_eq!(place_clear(natural, None, WINDOW), natural);
    }

    /// The card must be a plane after the chrome's anchor planes: the kit draws between the
    /// anchors and the planes stacked after them, so a card inside (or before) an anchor is
    /// drawn under the kit's Start page, sidebar and toolbar.
    #[test]
    fn card_plane_is_above_the_kit_anchors() {
        let config = Config::default();
        let mut ui = Ui::new(Theme::new(&config, true), 1.0);
        let chrome = Chrome::build(&mut ui, &config);
        let card = ExtensionPopupCard::build(&mut ui);
        let root = ui.root();
        let planes = ui.children(root);
        let at =
            planes.iter().position(|&n| n == card.popover.root()).expect("the card is a plane on the root");
        let last_anchor = chrome
            .kit_anchor_planes()
            .iter()
            .map(|a| planes.iter().position(|n| n == a).expect("anchor is a plane"))
            .max()
            .unwrap_or(0);
        assert!(at > last_anchor, "the card (plane {at}) must follow the anchors (last: {last_anchor})");
    }
}

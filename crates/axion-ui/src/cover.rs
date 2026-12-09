//! Glass sheets under popups.
//!
//! A popup (context menu, dropdown, confirm dialog: a widget with `Widget::popup`) is real
//! refractive glass that samples what is painted under it. Over a glass sheet (History,
//! Settings…) that is glass on glass: two blurs and two tints, so the popup loses its
//! refraction and reads as a flat grey card, and two live glass surfaces compete for attention.
//! So while a popup is open over a sheet (`Widget::popup_cover`), the sheet turns into a calm
//! solid card, on a spring, and back into glass when the popup closes.
//!
//! This module is the state: which sheets are covered, by how many popups, and how far each
//! sheet has turned (0 glass, 1 solid). Painting reads `Ui::cover_amount`; the painter decides
//! what "turned" looks like (`glass.sheet_under_popup`).

use axion_motion::{Animated, Transaction};

use taffy::NodeId;

use crate::{Rect, Ui};


/// A shown popup: where it is painted in the tree and the screen area it takes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LivePopup {
    /// Child indices from the root: paint order is the lexicographic order of these (a node
    /// inside another one comes after it).
    pub path: Vec<usize>,
    /// Logical px.
    pub frame: Rect,
}

/// How many of `popups` are painted over `sheet` (a node at `path`, with `frame`) and overlap it.
/// Toasts and tooltips are no popups and never get here.
pub(crate) fn covering(path: &[usize], frame: Rect, popups: &[LivePopup]) -> usize {
    popups.iter().filter(|p| p.path.as_slice() > path && overlaps(p.frame, frame)).count()
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.origin.x < b.origin.x + b.size.x
        && b.origin.x < a.origin.x + a.size.x
        && a.origin.y < b.origin.y + b.size.y
        && b.origin.y < a.origin.y + a.size.y
}

/// Settled below this.
const SETTLED: f32 = 0.002;

impl Ui {
    /// How far `node` has turned into a solid card (0: glass).
    pub(crate) fn cover_amount(&self, node: NodeId) -> f32 {
        self.entry_of(node).and_then(|e| e.cover.as_ref()).map_or(0.0, |c| c.value().clamp(0.0, 1.0))
    }

    /// Sets where the sheet `node` is heading (1 covered, 0 glass) on `tx`. The state lives
    /// under the node's key, so a sheet that is rebuilt while it turns keeps turning.
    pub(crate) fn set_cover(&mut self, node: NodeId, covered: bool, tx: &Transaction) {
        let target = if covered { 1.0 } else { 0.0 };
        let turning = self.entry_of(node).is_some_and(|e| e.cover.is_some());
        if !covered && !turning {
            return;
        }
        let cover = self.state_entry(node).cover.get_or_insert_with(|| Animated::new(0.0));
        cover.set(target, tx);
        // Close enough to rest: lands, so a sheet never keeps a state it cannot see.
        if cover.target() <= 0.0 && cover.value() < SETTLED && cover.velocity().abs() < SETTLED {
            cover.snap(0.0);
        }
    }

    /// A sheet that is gone (hidden or removed) forgets its state: it comes back as glass.
    pub(crate) fn forget_cover(&mut self, node: NodeId) {
        if let Some(entry) = self.entry_of_mut(node) {
            entry.cover = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::{Anim, Prop};
    use crate::{Background, GlassLevel, Theme, Widget};
    use glam::Vec2;
    use taffy::Style;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { origin: Vec2::new(x, y), size: Vec2::new(w, h) }
    }

    fn popup(path: &[usize], frame: Rect) -> LivePopup {
        LivePopup { path: path.to_vec(), frame }
    }

    const SHEET: Rect = Rect { origin: Vec2::new(100.0, 100.0), size: Vec2::new(600.0, 500.0) };

    #[test]
    fn a_popup_painted_after_the_sheet_and_over_it_covers_it() {
        let menu = popup(&[5, 2], rect(300.0, 200.0, 200.0, 150.0));
        assert_eq!(covering(&[3, 0], SHEET, &[menu]), 1);
    }

    #[test]
    fn a_popup_inside_the_sheet_covers_it_too() {
        // A dropdown that is a child of the sheet panel itself (painted after it).
        let dropdown = popup(&[3, 0, 4, 1], rect(300.0, 200.0, 200.0, 150.0));
        assert_eq!(covering(&[3, 0], SHEET, &[dropdown]), 1);
    }

    #[test]
    fn a_popup_painted_before_the_sheet_or_beside_it_does_not() {
        let under = popup(&[1, 0], rect(300.0, 200.0, 200.0, 150.0));
        let beside = popup(&[5, 0], rect(900.0, 200.0, 100.0, 100.0));
        assert_eq!(covering(&[3, 0], SHEET, &[under, beside]), 0);
    }

    #[test]
    fn covered_count_is_the_number_of_popups_over_it() {
        let a = popup(&[5, 0], rect(300.0, 200.0, 100.0, 100.0));
        let b = popup(&[6, 0], rect(320.0, 220.0, 100.0, 100.0));
        assert_eq!(covering(&[3, 0], SHEET, &[a.clone(), b]), 2);
        assert_eq!(covering(&[3, 0], SHEET, &[a]), 1);
        assert_eq!(covering(&[3, 0], SHEET, &[]), 0);
    }


    fn sheet_ui() -> (Ui, NodeId) {
        let mut ui = Ui::new(Theme::new(&axion_config::Config::default(), false), 1.0);
        let root = ui.root();
        let sheet = ui.add(
            root,
            Widget::container().with_background(Background::Glass(GlassLevel::Regular)).with_popup_cover(),
            Style::default(),
        );
        ui.layout();
        (ui, sheet)
    }

    #[test]
    fn the_spring_heads_for_one_when_covered_and_back_to_zero_when_not() {
        let (mut ui, sheet) = sheet_ui();
        let tx = ui.tx(Anim::Cover, Prop::Layout);
        ui.set_cover(sheet, true, &tx);
        assert_eq!(ui.cover_amount(sheet), 0.0);
        for _ in 0..8 {
            ui.step_states(1.0 / 60.0);
        }
        let mid = ui.cover_amount(sheet);
        assert!(mid > 0.1 && mid < 1.0, "in motion after 8 frames: {mid}");
        for _ in 0..120 {
            ui.step_states(1.0 / 60.0);
        }
        assert!(ui.cover_amount(sheet) > 0.99);
        ui.set_cover(sheet, false, &tx);
        for _ in 0..180 {
            ui.step_states(1.0 / 60.0);
        }
        assert_eq!(ui.cover_amount(sheet), 0.0);
        assert!(!ui.has_state(sheet), "a settled glass sheet keeps no state");
        assert!(!ui.covers_moving());
    }

    #[test]
    fn it_never_overshoots_and_a_disabled_transaction_snaps() {
        let (mut ui, sheet) = sheet_ui();
        let tx = ui.tx(Anim::Cover, Prop::Layout);
        ui.set_cover(sheet, true, &tx);
        for _ in 0..90 {
            ui.step_states(1.0 / 60.0);
            assert!(ui.cover_amount(sheet) <= 1.0);
        }
        let (mut snapping, other) = sheet_ui();
        snapping.set_cover(other, true, &Transaction::disabled());
        assert_eq!(snapping.cover_amount(other), 1.0);
    }

    #[test]
    fn an_uncovered_glass_sheet_gets_no_state() {
        let (mut ui, sheet) = sheet_ui();
        let tx = ui.tx(Anim::Cover, Prop::Layout);
        ui.set_cover(sheet, false, &tx);
        assert!(!ui.has_state(sheet));
    }

    #[test]
    fn reduce_motion_snaps_the_cover() {
        let mut config = axion_config::Config::default();
        config.glass.reduce_motion = true;
        let mut ui = Ui::new(Theme::new(&config, false), 1.0);
        let root = ui.root();
        let sheet = ui.add(root, Widget::container().with_popup_cover(), Style::default());
        let tx = ui.tx(Anim::Cover, Prop::Layout);
        ui.set_cover(sheet, true, &tx);
        assert_eq!(ui.cover_amount(sheet), 1.0, "no turning under Reduce Motion");
    }
}

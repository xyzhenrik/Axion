//! Dragging tabs: in the sidebar's lists (also from the normal tabs into the private ones and
//! back). A press on a tab becomes a drag once the pointer moved `tabs.drag_threshold`;
//! shorter moves stay clicks. The tab bar's tabs are kit widgets that drag themselves
//! (`browser::screens::tab_bar`); [`bar_target`] is their drop place.
//!
//! While dragging, a copy of the tab (icon and title) follows the pointer, and its own row
//! stays as an empty slot at the place it would drop.

use axion_compositor::Rect as Frame;
use axion_config::Config;
use axion_engine::ViewId;
use axion_ui::taffy::prelude::*;
use axion_ui::{Background, CAPSULE, SurfaceLevel, TextStyle, Ui, Widget};
use glam::Vec2;

#[cfg(test)]
use crate::chrome::SidebarHeader;
use crate::chrome::{Chrome, SidebarLayout, SidebarRow, TabItem};
use crate::favicons::{Favicons, favicon_node};
use crate::tabs::Tab;

/// How far outside the sidebar (or the bar's band) a drop still counts, logical px.
const DROP_MARGIN: f32 = 48.0;

/// Where a dragged tab would go: its group (normal or private), its index there (among the
/// list's other tabs; `usize::MAX` for the end) and its tab group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub private: bool,
    pub index: usize,
    /// The tab group it joins (`None`: it is ungrouped there).
    pub tab_group: Option<u32>,
    /// Dropped onto the tab group's header (it becomes the group's first tab).
    pub on_header: bool,
}

/// A finished drag.
pub struct Dropped {
    pub item: TabItem,
    /// `None`: let go away from the tabs (nothing moves).
    pub target: Option<Target>,
}

struct Pending {
    item: TabItem,
    start: Vec2,
}

struct Active {
    item: TabItem,
    /// Pointer minus the item's top-left when the drag started.
    grab: Vec2,
    size: Vec2,
    pointer: Vec2,
    target: Option<Target>,
    sidebar: SidebarLayout,
    /// The sidebar's frame, for drops near it.
    area: Frame,
    /// `controls.tab_bar.drag_hysteresis`: how far past a boundary the drop place moves on.
    hysteresis: f32,
}

pub struct TabDrag {
    pending: Option<Pending>,
    active: Option<Active>,
    /// The dragged copy's plane, its capsule and content.
    plane: NodeId,
    ghost: NodeId,
}

/// A row's index among the list's other tabs once the dragged tab (at `source`, when it is
/// in the list) is out of it.
fn rank(row: &SidebarRow, source: Option<usize>) -> usize {
    if source.is_some_and(|s| s < row.index) { row.index - 1 } else { row.index }
}

/// The index and tab group of a drop before the `k`th of `rows`, the list's rows without the
/// dragged one. `stays` says whether a drop right behind the last tab of a group's run keeps
/// the tab in that group.
fn drop_among(
    rows: &[&SidebarRow],
    source: Option<usize>,
    k: usize,
    stays: impl Fn(&SidebarRow) -> bool,
) -> (usize, Option<u32>) {
    let index = match rows.get(k) {
        Some(next) => rank(next, source),
        None => rows.last().map_or(0, |last| rank(last, source) + 1),
    };
    let prev = k.checked_sub(1).and_then(|i| rows.get(i));
    let next = rows.get(k);
    let group = match (prev.and_then(|p| p.group), next.and_then(|n| n.group)) {
        (Some(a), Some(b)) if a == b => Some(a),
        (Some(a), _) if prev.is_some_and(|p| stays(p)) => Some(a),
        _ => None,
    };
    (index, group)
}

/// The sidebar target for a dragged row whose centre is at `y`: the normal list above
/// "Private", the private list from it on (onto "Private" itself: the private tabs' start).
/// A folded or locked list takes the tab at its end. In the normal list, a tab group's
/// header takes the tab as the group's first one, and rows in the middle of a group (or
/// over the last row of one) put it into the group.
pub fn sidebar_target(layout: &SidebarLayout, source: ViewId, y: f32) -> Target {
    let private = y >= layout.private_header.origin.y;
    let (open, rows) =
        if private { (layout.private_open, &layout.private) } else { (layout.normal_open, &layout.normal) };
    let plain = |index| Target { private, index, tab_group: None, on_header: false };
    if !open {
        return plain(usize::MAX);
    }
    let source_index = rows.iter().find(|r| r.view == source).map(|r| r.index);
    if !private
        && let Some(h) =
            layout.headers.iter().find(|h| y >= h.frame.origin.y && y < h.frame.origin.y + h.frame.size.y)
    {
        let index = if source_index.is_some_and(|s| s < h.first) { h.first - 1 } else { h.first };
        return Target { private, index, tab_group: Some(h.group), on_header: true };
    }
    let others: Vec<&SidebarRow> = rows.iter().filter(|r| r.view != source).collect();
    let k = others.iter().filter(|r| r.frame.center().y < y).count();
    if private {
        return plain(drop_among(&others, source_index, k, |_| false).0);
    }
    // Over the lower half of a group's last row the tab stays in the group; further down it
    // leaves.
    let (index, tab_group) = drop_among(&others, source_index, k, |p| y <= p.frame.origin.y + p.frame.size.y);
    Target { private, index, tab_group, on_header: false }
}

/// The bar target for a dragged segment whose centre is at `x`: its index among the other
/// tabs and its tab group. `group` is the dragged tab's own: reordering inside it keeps it
/// there.
pub fn bar_target(items: &[SidebarRow], source: ViewId, group: Option<u32>, x: f32) -> (usize, Option<u32>) {
    let source_index = items.iter().find(|r| r.view == source).map(|r| r.index);
    let others: Vec<&SidebarRow> = items.iter().filter(|r| r.view != source).collect();
    let k = others.iter().filter(|r| r.frame.center().x < x).count();
    drop_among(&others, source_index, k, |p| group.is_some() && p.group == group)
}

/// The bar's landing slot for a tab `dragged_w` wide being dragged with its left edge at
/// `left`: how many of the other tabs (`others`: their widths in order, laid out from 0) lie
/// before the gap it would drop into. The gap (`dragged_w` wide) sits at `prev` and moves past
/// a neighbour only once the dragged tab's leading edge is `hysteresis` beyond that
/// neighbour's midpoint, as the neighbour stands with the gap where it is now (macOS): so the
/// slot does not flicker while the pointer rests near a midpoint. A fast drag crosses several.
pub fn landing_slot(others: &[f32], dragged_w: f32, left: f32, prev: usize, hysteresis: f32) -> usize {
    let n = others.len();
    let before = |j: usize| others[..j].iter().sum::<f32>();
    let mut k = prev.min(n);
    // Each step strictly moves towards the pointer (going right needs the left edge past the
    // midpoint the step back would test), so this ends after at most `n` steps.
    loop {
        if k < n && left + dragged_w > before(k) + dragged_w + others[k] / 2.0 + hysteresis {
            k += 1;
        } else if k > 0 && left < before(k - 1) + others[k - 1] / 2.0 - hysteresis {
            k -= 1;
        } else {
            return k;
        }
    }
}

/// The drop place for a pointer at `y`, given what `at` makes of a position and the place
/// shown so far (`prev`): it keeps `prev` while the pointer is within `hysteresis` of a
/// position that still gives it, so the place does not flicker at a boundary.
fn settled<T: PartialEq + Copy>(prev: Option<T>, at: impl Fn(f32) -> T, y: f32, hysteresis: f32) -> T {
    let fresh = at(y);
    match prev {
        Some(prev) if prev != fresh && (at(y - hysteresis) == prev || at(y + hysteresis) == prev) => prev,
        _ => fresh,
    }
}

/// The bar target for a drop into landing slot `k` (see [`landing_slot`]) of `items` (the
/// dragged tab among them, as in [`bar_target`]).
pub fn bar_target_at(
    items: &[SidebarRow],
    source: ViewId,
    group: Option<u32>,
    k: usize,
) -> (usize, Option<u32>) {
    let source_index = items.iter().find(|r| r.view == source).map(|r| r.index);
    let others: Vec<&SidebarRow> = items.iter().filter(|r| r.view != source).collect();
    drop_among(&others, source_index, k.min(others.len()), |p| group.is_some() && p.group == group)
}

impl TabDrag {
    /// Builds the ghost's plane (call last, so it lies above the chrome).
    pub fn build(ui: &mut Ui) -> Self {
        let plane = ui.add(
            ui.root(),
            Widget::container(),
            Style {
                position: Position::Absolute,
                inset: Rect { left: length(0.0), right: length(0.0), top: length(0.0), bottom: length(0.0) },
                ..Default::default()
            },
        );
        let ghost = ui.add(
            plane,
            Widget::container().with_background(Background::Surface(SurfaceLevel::Thin)).with_radius(CAPSULE),
            Style {
                position: Position::Absolute,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size { width: length(10.0), height: length(0.0) },
                padding: Rect {
                    left: length(14.0),
                    right: length(14.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
        );
        ui.set_visible(plane, false);
        Self { pending: None, active: None, plane, ghost }
    }

    pub fn is_dragging(&self) -> bool {
        self.active.is_some()
    }

    /// The tab being dragged, while dragging.
    pub fn dragged(&self) -> Option<TabItem> {
        self.active.as_ref().map(|a| a.item)
    }

    /// A press on a tab: it may become a drag.
    pub fn press(&mut self, item: TabItem, at: Vec2) {
        self.pending = Some(Pending { item, start: at });
    }

    /// The pointer went up without dragging (a click).
    pub fn release_press(&mut self) {
        self.pending = None;
    }

    /// The pointer moved with the button down. Returns true when a drag starts now (the UI's
    /// press must then be cancelled, so no click follows).
    pub fn pointer_moved(
        &mut self,
        ui: &mut Ui,
        chrome: &Chrome,
        config: &Config,
        tab: Option<&Tab>,
        favicons: &Favicons,
        p: Vec2,
    ) -> bool {
        if let Some(active) = &mut self.active {
            active.pointer = p;
            return false;
        }
        let Some(pending) = &self.pending else { return false };
        if p.distance(pending.start) < config.tabs.drag_threshold.max(0.0) {
            return false;
        }
        let Some(pending) = self.pending.take() else { return false };
        let item = pending.item;
        // The tabs were rebuilt since the press (their nodes are gone): there is nothing to drag.
        if ui.widget(item.node).is_none() {
            return false;
        }
        let frame = ui.frame(item.node);
        let area = ui.frame(chrome.sidebar_node());
        self.active = Some(Active {
            item,
            grab: pending.start - frame.origin,
            size: frame.size,
            pointer: p,
            target: None,
            sidebar: chrome.sidebar_layout(ui),
            area,
            hysteresis: config.controls.tab_bar.drag_hysteresis.max(0.0),
        });
        // The copy: the tab's icon and title.
        ui.clear_children(self.ghost);
        if let Some(tab) = tab {
            favicon_node(ui, self.ghost, &tab.url, 18.0, favicons);
            ui.add_label(
                self.ghost,
                &tab.label(),
                TextStyle::BodyEmphasis,
                Style {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size { width: length(0.0), height: auto() },
                    ..Default::default()
                },
            );
        }
        ui.set_visible(self.plane, true);
        tracing::debug!(view = ?item.view, surface = ?item.surface, "tab drag started");
        true
    }

    /// Before layout, every frame: the drop place follows the pointer, the dragged tab's slot
    /// moves there, the copy follows.
    pub fn update(&mut self, ui: &mut Ui, chrome: &mut Chrome) {
        let Some(active) = &mut self.active else { return };
        let centre = active.pointer - active.grab + active.size / 2.0;
        let near = Frame {
            origin: active.area.origin - Vec2::splat(DROP_MARGIN),
            size: active.area.size + Vec2::splat(2.0 * DROP_MARGIN),
        }
        .contains(active.pointer);
        let (layout, view) = (&active.sidebar, active.item.view);
        active.target = near.then(|| {
            settled(active.target, |y| sidebar_target(layout, view, y), centre.y, active.hysteresis)
        });
        // Between the groups the index counts the target group's own rows only.
        let preview =
            active.target.map(|t| (t.private, t.index, t.on_header.then_some(t.tab_group).flatten()));
        chrome.preview_drag(ui, active.item.view, active.item.surface, preview);

        let origin = active.pointer - active.grab;
        let mut style = ui.style(self.ghost);
        style.inset = Rect { left: length(origin.x), right: auto(), top: length(origin.y), bottom: auto() };
        style.size = Size { width: length(active.size.x), height: length(active.size.y) };
        ui.set_style(self.ghost, style);
    }

    /// The pointer went up during a drag.
    pub fn finish(&mut self, ui: &mut Ui) -> Option<Dropped> {
        self.pending = None;
        let active = self.active.take()?;
        ui.set_visible(self.plane, false);
        Some(Dropped { item: active.item, target: active.target })
    }

    /// Drops the drag without moving anything (Escape, or the tab went away).
    pub fn cancel(&mut self, ui: &mut Ui) {
        self.pending = None;
        if self.active.take().is_some() {
            ui.set_visible(self.plane, false);
        }
    }
}

/// Where a dragged tab of the tab bar or the sidebar's list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// Over its strip or list (or near it): it reorders there.
    Home,
    /// Pulled off it inside the window: let go, it opens in a window of its own there.
    TornOff,
    /// Out of the window: the system drag takes over (another window, or a new one).
    Outside,
}

/// The zone of a tab dragged at `p` (window px) out of `home` (the strip or list, window px),
/// in a window `window` big: it tears off once it is `tear_off` px outside `home` (0: never
/// inside the window), and leaves the window `out` px past its edge.
pub fn drag_zone(home: Frame, window: Vec2, p: Vec2, tear_off: f32, out: f32) -> Zone {
    let out = out.max(0.0);
    if p.x < -out || p.y < -out || p.x > window.x + out || p.y > window.y + out {
        return Zone::Outside;
    }
    if tear_off <= 0.0 {
        return Zone::Home;
    }
    let near = p.x >= home.origin.x - tear_off
        && p.x <= home.origin.x + home.size.x + tear_off
        && p.y >= home.origin.y - tear_off
        && p.y <= home.origin.y + home.size.y + tear_off;
    if near { Zone::Home } else { Zone::TornOff }
}

/// The distance (logical px) a tab must be off its strip or list to count as torn off: the
/// configured one, less the hysteresis while it is torn already (it comes back onto the strip
/// only once it is that much closer). 0 stays 0 (tearing off inside the window is off).
pub fn tear_distance(tabs: &axion_config::Tabs, was_torn: bool) -> f32 {
    let d = tabs.tear_off_distance.max(0.0);
    if d > 0.0 && was_torn { (d - tabs.tear_off_hysteresis.max(0.0)).max(1.0) } else { d }
}

/// What letting go of a dragged tab of this window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    /// On its strip or list: it takes the landing slot there (a reorder).
    Reorder,
    /// Anywhere else in the window: a new window opens with the tab as its only tab.
    NewWindow,
}

/// What a release in `zone` does. (Out of the window ([`Zone::Outside`]) the system drag has
/// the tab, and a drop there goes to the window under it or opens a new one.)
pub fn release_action(zone: Zone) -> Release {
    match zone {
        Zone::Home => Release::Reorder,
        Zone::TornOff | Zone::Outside => Release::NewWindow,
    }
}

/// Where the window of a tab torn off and let go goes (physical px, its outer top-left): the
/// source window's place moved by how far the pointer went from its press (`from` to `to`,
/// logical px), so the tab lands under the pointer where it was grabbed.
pub fn torn_off_origin(window_origin: (i32, i32), from: Vec2, to: Vec2, scale: f32) -> (i32, i32) {
    let d = (to - from) * scale;
    (window_origin.0 + d.x.round() as i32, window_origin.1 + d.y.round() as i32)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tab_tears_off_past_the_distance_and_leaves_past_the_edge() {
        use super::{Zone, drag_zone};
        let window = Vec2::new(1200.0, 800.0);
        // The separate tab strip.
        let strip = Frame::new(0.0, 52.0, 1200.0, 36.0);
        let zone = |x: f32, y: f32| drag_zone(strip, window, Vec2::new(x, y), 40.0, 12.0);
        assert_eq!(zone(300.0, 70.0), Zone::Home, "on the strip");
        assert_eq!(zone(300.0, 52.0 + 36.0 + 39.0), Zone::Home, "just below it");
        assert_eq!(zone(300.0, 20.0), Zone::Home, "the toolbar above is near");
        assert_eq!(zone(300.0, 52.0 + 36.0 + 41.0), Zone::TornOff, "pulled down onto the page");
        assert_eq!(zone(300.0, 500.0), Zone::TornOff);
        assert_eq!(zone(300.0, -5.0), Zone::TornOff, "pulled up, still inside the margin");
        assert_eq!(zone(300.0, -13.0), Zone::Outside, "out of the window");
        assert_eq!(zone(1213.0, 70.0), Zone::Outside);
        assert_eq!(zone(300.0, 813.0), Zone::Outside);
        // The sidebar's list: pulled sideways onto the page.
        let list = Frame::new(0.0, 60.0, 260.0, 700.0);
        let zone = |x: f32, y: f32| drag_zone(list, window, Vec2::new(x, y), 40.0, 12.0);
        assert_eq!(zone(120.0, 300.0), Zone::Home);
        assert_eq!(zone(290.0, 300.0), Zone::Home);
        assert_eq!(zone(301.0, 300.0), Zone::TornOff);
        assert_eq!(zone(-20.0, 300.0), Zone::Outside);
        // No tear-off distance: only leaving the window counts.
        assert_eq!(drag_zone(strip, window, Vec2::new(300.0, 500.0), 0.0, 12.0), Zone::Home);
    }

    #[test]
    fn a_torn_off_tab_has_no_landing_slot_and_a_release_makes_a_window() {
        use super::{Release, Zone, drag_zone, release_action, tear_distance};
        let mut tabs = axion_config::Tabs::default();
        assert_eq!(release_action(Zone::Home), Release::Reorder, "on the strip: reorder");
        assert_eq!(release_action(Zone::TornOff), Release::NewWindow, "off the strip: a window");
        assert_eq!(release_action(Zone::Outside), Release::NewWindow);
        let window = Vec2::new(1200.0, 800.0);
        let strip = Frame::new(0.0, 52.0, 1200.0, 36.0);
        let zone = |y: f32, torn: bool| {
            drag_zone(strip, window, Vec2::new(300.0, y), tear_distance(&tabs, torn), tabs.drag_out_distance)
        };
        let below = 52.0 + 36.0;
        assert_eq!(zone(below + tabs.tear_off_distance - 1.0, false), Zone::Home);
        assert_eq!(zone(below + tabs.tear_off_distance + 1.0, false), Zone::TornOff);
        // Torn off, it needs to come back by the hysteresis before it reorders again.
        let y = below + tabs.tear_off_distance - 1.0;
        assert_eq!(zone(y, true), Zone::TornOff, "hysteresis keeps it torn");
        assert_eq!(zone(below + tabs.tear_off_distance - tabs.tear_off_hysteresis - 1.0, true), Zone::Home);
        // Tearing off inside the window can be switched off.
        tabs.tear_off_distance = 0.0;
        assert_eq!(tear_distance(&tabs, true), 0.0);
    }

    #[test]
    fn a_torn_off_window_lands_where_the_tab_was_let_go() {
        let origin = super::torn_off_origin((100, 50), Vec2::new(300.0, 70.0), Vec2::new(500.0, 400.0), 2.0);
        assert_eq!(origin, (500, 710));
        let up = super::torn_off_origin((100, 50), Vec2::new(300.0, 70.0), Vec2::new(250.0, 20.0), 1.0);
        assert_eq!(up, (50, 0));
    }

    use super::*;

    fn rows(views: &[u32], top: f32) -> Vec<SidebarRow> {
        views
            .iter()
            .enumerate()
            .map(|(i, &v)| SidebarRow {
                view: ViewId(v),
                frame: Frame::new(0.0, top + i as f32 * 44.0, 200.0, 42.0),
                index: i,
                group: None,
            })
            .collect()
    }

    fn layout() -> SidebarLayout {
        SidebarLayout {
            normal: rows(&[1, 2, 3], 44.0),
            private_header: Frame::new(0.0, 176.0, 200.0, 42.0),
            private: rows(&[7, 8], 220.0),
            headers: Vec::new(),
            normal_open: true,
            private_open: true,
        }
    }

    fn at(l: &SidebarLayout, source: u32, y: f32) -> (bool, usize, Option<u32>, bool) {
        let t = sidebar_target(l, ViewId(source), y);
        (t.private, t.index, t.tab_group, t.on_header)
    }

    #[test]
    fn reordering_within_the_normal_list() {
        let l = layout();
        // Row 1 (first) dragged below row 2's centre: it goes after it.
        assert_eq!(at(&l, 1, 44.0 + 44.0 + 22.0), (false, 1, None, false));
        // Above everything: the top.
        assert_eq!(at(&l, 3, 10.0), (false, 0, None, false));
        // Just above "Private": the normal list's end.
        assert_eq!(at(&l, 1, 170.0), (false, 2, None, false));
    }

    #[test]
    fn dropping_into_the_private_list() {
        let mut l = layout();
        // Onto "Private": the private tabs' start; between its rows: in between.
        assert_eq!(at(&l, 2, 190.0), (true, 0, None, false));
        assert_eq!(at(&l, 2, 250.0), (true, 1, None, false));
        // Locked (or folded) private tabs take it at their end.
        l.private_open = false;
        assert_eq!(at(&l, 2, 250.0), (true, usize::MAX, None, false));
    }

    /// Tabs 1 and 2 ungrouped, 3 and 4 in group 9 (header between 2 and 3), 5 ungrouped.
    fn grouped() -> SidebarLayout {
        let mut l = layout();
        l.normal = rows(&[1, 2, 3, 4, 5], 44.0);
        l.normal[2].group = Some(9);
        l.normal[3].group = Some(9);
        // The header takes a place between 2 and 3.
        for r in l.normal.iter_mut().skip(2) {
            r.frame.origin.y += 34.0;
        }
        l.headers =
            vec![SidebarHeader { group: 9, frame: Frame::new(0.0, 44.0 + 88.0, 200.0, 34.0), first: 2 }];
        l.private_header = Frame::new(0.0, 400.0, 200.0, 42.0);
        l
    }

    #[test]
    fn tab_groups_take_drops_on_their_header_and_inside() {
        let l = grouped();
        // Onto the header: the group's first place.
        assert_eq!(at(&l, 1, 44.0 + 88.0 + 10.0), (false, 1, Some(9), true));
        assert_eq!(at(&l, 5, 44.0 + 88.0 + 10.0), (false, 2, Some(9), true));
        // Between the group's two rows: inside it.
        let between = l.normal[2].frame.center().y + 1.0;
        assert_eq!(at(&l, 1, between), (false, 2, Some(9), false));
        // Over the lower half of its last row: still in the group, at its end.
        let last = l.normal[3].frame;
        assert_eq!(at(&l, 1, last.center().y + 5.0), (false, 3, Some(9), false));
        // Below that row: out of it.
        assert_eq!(at(&l, 3, last.origin.y + last.size.y + 2.0), (false, 3, None, false));
        // Between ungrouped rows: ungrouped.
        assert_eq!(at(&l, 5, 100.0), (false, 1, None, false));
    }

    #[test]
    fn folded_tabs_do_not_shift_the_index() {
        // Tab 3 of group 9 is folded away: its row is missing, the others keep their indices.
        let mut l = grouped();
        l.normal.remove(2);
        let last = l.normal[2].frame;
        assert_eq!(at(&l, 1, last.origin.y + last.size.y + 2.0), (false, 3, None, false));
    }

    fn bar(groups: [Option<u32>; 4]) -> Vec<SidebarRow> {
        (0..4)
            .map(|i| SidebarRow {
                view: ViewId(i),
                frame: Frame::new(i as f32 * 100.0, 0.0, 96.0, 36.0),
                index: i as usize,
                group: groups[i as usize],
            })
            .collect()
    }

    #[test]
    fn bar_segments_reorder_by_centre() {
        let items = bar([None; 4]);
        assert_eq!(bar_target(&items, ViewId(0), None, 160.0).0, 1);
        assert_eq!(bar_target(&items, ViewId(2), None, 10.0).0, 0);
        assert_eq!(bar_target(&items, ViewId(1), None, 260.0).0, 2);
    }

    #[test]
    fn bar_drops_between_group_tabs_join_the_group() {
        let items = bar([None, Some(5), Some(5), None]);
        // Tab 3 between the group's two tabs.
        assert_eq!(bar_target(&items, ViewId(3), None, 150.0), (2, Some(5)));
        // A group tab reordered past its group's end stays in it.
        assert_eq!(bar_target(&items, ViewId(1), Some(5), 260.0), (2, Some(5)));
        // An ungrouped tab behind the group stays out.
        assert_eq!(bar_target(&items, ViewId(0), None, 300.0), (2, None));
    }

    /// Five 100 pt tabs, the second (slot 1) dragged: the gap moves on only past a
    /// neighbour's midpoint plus the hysteresis, and back only that far before it.
    #[test]
    fn landing_slot_moves_past_midpoints_with_hysteresis() {
        let others = [100.0; 4];
        let h = 6.0;
        // At rest in its own gap.
        assert_eq!(landing_slot(&others, 100.0, 100.0, 1, h), 1);
        // The right neighbour (others[1]) stands at 200..300, midpoint 250: the right edge
        // must pass 256.
        assert_eq!(landing_slot(&others, 100.0, 155.0, 1, h), 1, "short of the midpoint + h");
        assert_eq!(landing_slot(&others, 100.0, 157.0, 1, h), 2, "past it");
        // In slot 2 that neighbour moved to 100..200 (midpoint 150): the left edge must go
        // below 144 to come back, so the region in between keeps either slot.
        for left in [145.0, 150.0, 155.0] {
            assert_eq!(landing_slot(&others, 100.0, left, 2, h), 2, "{left} stays in 2");
            assert_eq!(landing_slot(&others, 100.0, left, 1, h), 1, "{left} stays in 1");
        }
        assert_eq!(landing_slot(&others, 100.0, 143.0, 2, h), 1, "back");
        // A fast drag crosses several at once, and the ends hold.
        assert_eq!(landing_slot(&others, 100.0, 390.0, 0, h), 4);
        assert_eq!(landing_slot(&others, 100.0, 900.0, 1, h), 4);
        assert_eq!(landing_slot(&others, 100.0, -300.0, 4, h), 0);
        assert_eq!(landing_slot(&[], 100.0, 50.0, 3, h), 0);
    }

    /// The sidebar's drop place keeps its row within the hysteresis of a boundary.
    #[test]
    fn sidebar_drop_place_has_hysteresis() {
        let l = layout();
        let at = |y| sidebar_target(&l, ViewId(1), y);
        // Rows are 44 pt from 44 on: the boundary past row 2's centre is at 110.
        let before = at(100.0);
        let after = at(120.0);
        assert_ne!(before, after);
        assert_eq!(settled(Some(before), at, 113.0, 6.0), before, "within the band");
        assert_eq!(settled(Some(before), at, 117.0, 6.0), after, "past it");
        assert_eq!(settled(Some(after), at, 107.0, 6.0), after, "and back the same");
        assert_eq!(settled(None, at, 113.0, 6.0), after, "no place yet: the plain one");
    }

    /// Mixed widths (pinned squares first): the gap is the dragged tab's own width.
    #[test]
    fn landing_slot_with_pinned_squares() {
        // Two 30 pt pinned tabs, then two 200 pt tabs; a 200 pt tab dragged from slot 2.
        let others = [30.0, 30.0, 200.0, 200.0];
        assert_eq!(landing_slot(&others, 200.0, 60.0, 2, 0.0), 2);
        // Into the pinned zone: past the second pinned tab's midpoint (45) with the left edge.
        assert_eq!(landing_slot(&others, 200.0, 46.0, 2, 0.0), 2);
        assert_eq!(landing_slot(&others, 200.0, 44.0, 2, 0.0), 1);
        // Right: the right edge past the next tab's midpoint (60 + 200 + 100).
        assert_eq!(landing_slot(&others, 200.0, 161.0, 2, 0.0), 3);
    }

    /// The landing slot maps to the index the tab ends up at (its own slot leaves it there).
    #[test]
    fn landing_slots_map_to_final_indices() {
        let items = bar([None; 4]);
        for k in 0..=3 {
            assert_eq!(bar_target_at(&items, ViewId(1), None, k).0, k, "slot {k}");
        }
        assert_eq!(bar_target_at(&items, ViewId(1), None, 9).0, 3, "clamped to the end");
        let items = bar([None, Some(5), Some(5), None]);
        assert_eq!(bar_target_at(&items, ViewId(3), None, 2), (2, Some(5)));
    }
}

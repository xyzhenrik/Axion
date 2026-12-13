//! History as a sheet (the sidebar's History entry, `axion://history`, Ctrl+H): a title, a
//! search field, the entries grouped under day headings that fold, and the selection (checkboxes
//! in selection mode, Shift+click for a range, Ctrl+click to toggle, the day heading's checkbox,
//! Ctrl+A) to delete several at once.
//!
//! This is the sheet's state; the kit draws it (`browser/screens/history.rs`). The list is
//! **windowed**: the rows are only data; the view builds the lines in view plus a margin
//! (`lists.overscan_rows`), however long the history is. A line is a day heading or a row;
//! folded days contribute their heading only (`history.collapse_older_days`).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

use axion_config::Config;
use axion_i18n::tr;

use crate::chrome::PanelItem;

/// Which list the sheet shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetKind {
    History,
}

impl SheetKind {
    pub fn title(self) -> &'static str {
        match self {
            SheetKind::History => tr("History"),
        }
    }
}

/// What a click in the sheet asks for. Rows are named by their index in the item list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Close,
    /// The header's clear button.
    Clear,
    /// The header's Select button: selection mode on or off.
    Select,
    DeleteSelected,
    CancelSelection,
    /// The selection bar's Select All / Deselect All.
    SelectAll,
    Open(usize),
    Delete(usize),
    /// A row's checkbox.
    Check(usize),
    /// The clear form's Clear History button.
    ClearConfirm,
    /// The clear form's Cancel button.
    ClearCancel,
    /// A day heading: fold or open it.
    Group(usize),
    /// A day heading's checkbox.
    GroupCheck(usize),
}

/// One line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Header(usize),
    Row(usize),
}

/// A day: its heading and the rows under it (`items[start..start + len]`).
struct Group {
    label: String,
    start: usize,
    len: usize,
}

/// The state of a heading's checkbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tri {
    None,
    Some,
    All,
}

// ---- pure logic (tested below) ----

/// The selected rows, by their index in the item list.
///
/// Two modes. Normally `set` holds the selected rows. After Select All (`all`) every matching
/// entry is selected, however many the list holds or the database has beyond it, and `set`
/// holds the rows that were taken out again: a selection of 100 000 entries is a flag and a
/// handful of exclusions, never 100 000 rows.
#[derive(Default, Debug)]
pub struct Selection {
    set: HashSet<usize>,
    /// Everything matching is selected except the rows in `set`.
    all: bool,
    /// Where a Shift+click range starts: the last row clicked.
    anchor: Option<usize>,
}

impl Selection {
    /// How many entries are selected, given `total` entries match.
    pub fn count(&self, total: usize) -> usize {
        if self.all { total.saturating_sub(self.set.len()) } else { self.set.len() }
    }

    pub fn is_empty(&self, total: usize) -> bool {
        self.count(total) == 0
    }

    /// Whether "all matching" is the mode (the entries beyond the loaded rows are selected too).
    pub fn is_all(&self) -> bool {
        self.all
    }

    pub fn contains(&self, i: usize) -> bool {
        self.all != self.set.contains(&i)
    }

    pub fn clear(&mut self) {
        self.set.clear();
        self.all = false;
        self.anchor = None;
    }

    /// Ctrl+click and a plain click on a checkbox: flips one row and makes it the anchor.
    pub fn toggle(&mut self, i: usize) {
        if !self.set.remove(&i) {
            self.set.insert(i);
        }
        self.anchor = Some(i);
    }

    /// Shift+click: selects `between` (the shown rows from the anchor to the clicked one,
    /// both ends included). Without an anchor it is a plain toggle.
    pub fn extend(&mut self, i: usize, between: impl IntoIterator<Item = usize>) {
        if self.anchor.is_none() {
            self.toggle(i);
            return;
        }
        self.add(between);
    }

    fn add(&mut self, rows: impl IntoIterator<Item = usize>) {
        if self.all {
            for i in rows {
                self.set.remove(&i);
            }
        } else {
            self.set.extend(rows);
        }
    }

    fn remove(&mut self, rows: impl IntoIterator<Item = usize>) {
        if self.all {
            self.set.extend(rows);
        } else {
            for i in rows {
                self.set.remove(&i);
            }
        }
    }

    /// These rows, and nothing else.
    pub fn select_rows(&mut self, rows: impl IntoIterator<Item = usize>) {
        self.all = false;
        self.set = rows.into_iter().collect();
    }

    /// Select All / Ctrl+A: everything that matches, except the rows in `excluded` (those that
    /// cannot be deleted).
    pub fn select_everything(&mut self, excluded: impl IntoIterator<Item = usize>) {
        self.all = true;
        self.set = excluded.into_iter().collect();
        self.anchor = None;
    }

    /// A day's checkbox: when every one of `rows` is selected, unselects them, else selects
    /// them all.
    pub fn toggle_day(&mut self, rows: impl Iterator<Item = usize> + Clone) {
        if rows.clone().all(|i| self.contains(i)) {
            self.remove(rows);
        } else {
            self.add(rows);
        }
    }

    pub fn day_state(&self, rows: Range<usize>) -> Tri {
        let selected = rows.clone().filter(|&i| self.contains(i)).count();
        match selected {
            0 => Tri::None,
            n if n == rows.len() => Tri::All,
            _ => Tri::Some,
        }
    }

    /// The selected rows among the first `loaded`, ascending.
    pub fn sorted(&self, loaded: usize) -> Vec<usize> {
        if self.all {
            return (0..loaded).filter(|i| !self.set.contains(i)).collect();
        }
        let mut rows: Vec<usize> = self.set.iter().copied().collect();
        rows.sort_unstable();
        rows
    }

    /// The rows taken out of an "all" selection, ascending (empty otherwise).
    pub fn excluded(&self) -> Vec<usize> {
        if !self.all {
            return Vec::new();
        }
        let mut rows: Vec<usize> = self.set.iter().copied().collect();
        rows.sort_unstable();
        rows
    }

    /// Row numbers after the rows `removed` (ascending) left the list: the selection keeps what
    /// is still there, renumbered.
    fn after_removal(&mut self, removed: &[usize]) {
        let shift = |i: usize| i - removed.partition_point(|&r| r < i);
        self.set = self.set.iter().filter(|i| removed.binary_search(i).is_err()).map(|&i| shift(i)).collect();
        self.anchor = self.anchor.filter(|a| removed.binary_search(a).is_err()).map(shift);
    }
}

/// What deleting the selection means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeletePlan {
    /// These rows of the loaded list.
    Rows(Vec<usize>),
    /// Every entry matching the sheet's query except the `keep` rows of the loaded list: this
    /// includes entries beyond the loaded ones. `rows` are the loaded rows that go.
    Matching { rows: Vec<usize>, keep: Vec<usize> },
}

/// The lines to build for a list scrolled to `scroll` showing `height` px: `offsets[i]` is the
/// top of line `i` (one more entry than lines: the total height). The lines in view plus
/// `overscan` on both sides, at most `max` of them.
pub fn visible_lines(offsets: &[f32], scroll: f32, height: f32, overscan: usize, max: usize) -> Range<usize> {
    let lines = offsets.len().saturating_sub(1);
    if lines == 0 {
        return 0..0;
    }
    // The line containing the top edge, and the first one that starts below the bottom edge.
    let first = offsets[..lines].partition_point(|&o| o <= scroll).saturating_sub(1);
    let end = offsets[..lines].partition_point(|&o| o < scroll + height).max(first + 1);
    let start = first.saturating_sub(overscan);
    let end = (end + overscan).min(lines);
    start..end.min(start.saturating_add(max))
}

/// The top of every line (and, last, the total height) of a list whose lines are headings
/// (`true`, `header_h` tall) or rows (`row_h` tall).
pub fn line_offsets(headers: impl Iterator<Item = bool>, header_h: f32, row_h: f32) -> Vec<f32> {
    let mut offsets = Vec::new();
    let mut y = 0.0;
    for header in headers {
        offsets.push(y);
        y += if header { header_h } else { row_h };
    }
    offsets.push(y);
    offsets
}

/// The days of `items`: a day starts at each item that carries a heading.
fn day_groups(items: &[PanelItem]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        match (&item.section, groups.last_mut()) {
            (Some(label), _) => groups.push(Group { label: label.clone(), start: i, len: 1 }),
            (None, Some(group)) => group.len += 1,
            // Rows before the first heading (a list without headings) form one day without a name.
            (None, None) => groups.push(Group { label: String::new(), start: i, len: 1 }),
        }
    }
    groups
}

// ---- the sheet's state ----

/// One line as the view shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum LineView {
    /// A day: its label, whether it is open, and its checkbox's state.
    Header { group: usize, label: String, open: bool, check: Tri },
    /// A row: its index in the items.
    Row(usize),
}

pub struct ListSheet {
    open: bool,
    /// The query the list was last filtered with.
    query: String,
    /// What the search field says now and since when (the query is sent after it rests).
    typed: Option<(String, Instant)>,
    /// What the search field holds (the kit edits it).
    search: String,
    debounce: Duration,
    collapse_older: bool,
    /// The rows' data.
    items: Vec<PanelItem>,
    groups: Vec<Group>,
    /// Days the user opened (true) or folded (false), by heading, while the sheet stays open.
    user_open: HashMap<String, bool>,
    lines: Vec<Line>,
    selection: Selection,
    /// How many entries match the query in the database (more than `items` when the list is
    /// capped); 0 while unknown.
    matching_total: usize,
    /// How many of `items` cannot be deleted.
    undeletable: usize,
    /// The query Select All was made under: another query ends an "all matching" selection.
    selection_query: String,
    /// Selection mode: checkboxes show on every row.
    selecting: bool,
    empty_text: String,
    clear_label: Option<String>,
    loading: bool,
    /// Counts the list's returns to the top (a new list that does not keep the scroll).
    scroll_epoch: u64,
}

impl Default for ListSheet {
    fn default() -> Self {
        Self::new()
    }
}

impl ListSheet {
    pub fn new() -> Self {
        Self {
            open: false,
            query: String::new(),
            typed: None,
            search: String::new(),
            debounce: Duration::ZERO,
            collapse_older: true,
            items: Vec::new(),
            groups: Vec::new(),
            user_open: HashMap::new(),
            lines: Vec::new(),
            selection: Selection::default(),
            matching_total: 0,
            undeletable: 0,
            selection_query: String::new(),
            selecting: false,
            empty_text: String::new(),
            clear_label: None,
            loading: false,
            scroll_epoch: 0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn scroll_epoch(&self) -> u64 {
        self.scroll_epoch
    }

    /// The address of row `i` (a history entry's page).
    pub fn item_url(&self, i: usize) -> Option<&str> {
        self.items.get(i).map(|item| item.url.as_str())
    }

    pub fn item(&self, i: usize) -> Option<&PanelItem> {
        self.items.get(i)
    }

    /// How many rows the list has.
    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    pub fn open(&mut self, config: &Config) {
        self.open = true;
        self.debounce = Duration::from_millis(u64::from(config.history.search_debounce_ms));
        self.collapse_older = config.history.collapse_older_days;
        self.user_open.clear();
        self.selection.clear();
        self.selecting = false;
        self.typed = None;
        self.loading = true;
        self.scroll_epoch += 1;
    }

    pub fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        self.search.clear();
        self.query.clear();
        self.typed = None;
        // The rows' memory goes with the sheet.
        self.items = Vec::new();
        self.groups = Vec::new();
        self.lines = Vec::new();
        self.selection.clear();
        self.selecting = false;
    }

    /// What the search field holds (from the kit).
    pub fn search_text(&self) -> &str {
        &self.search
    }

    pub fn set_search_text(&mut self, text: &str) {
        if text != self.search {
            text.clone_into(&mut self.search);
        }
    }

    /// Returns the search text once it changed and rested for the debounce time. Call while open.
    pub fn update(&mut self) -> Option<String> {
        if !self.open {
            return None;
        }
        let text = self.search.trim().to_owned();
        if text == self.query {
            self.typed = None;
            return None;
        }
        let since = match &self.typed {
            Some((t, since)) if *t == text => *since,
            _ => Instant::now(),
        };
        self.typed = Some((text.clone(), since));
        if since.elapsed() >= self.debounce {
            self.typed = None;
            self.query = text.clone();
            return Some(text);
        }
        None
    }

    /// When the typed query is due (to wake the window then).
    pub fn search_due(&self) -> Option<Instant> {
        self.typed.as_ref().map(|(_, since)| *since + self.debounce)
    }

    /// Whether a typed query waits for its debounce.
    #[cfg(test)]
    fn search_pending(&self) -> bool {
        self.typed.is_some()
    }

    /// The search text the list was filtered with.
    pub fn query(&self) -> &str {
        &self.query
    }

    // ---- items, days and lines ----

    /// Shows `items`; `clear` is the clear button's label (none: no button). `keep_scroll` after
    /// a change in the list (a row removed). The selection stays on the rows that are still there.
    pub fn set_items(
        &mut self,
        items: Vec<PanelItem>,
        clear: Option<&str>,
        empty_text: &str,
        keep_scroll: bool,
    ) {
        self.clear_label = clear.map(str::to_owned);
        empty_text.clone_into(&mut self.empty_text);
        self.loading = false;
        self.carry_selection(&items);
        self.undeletable = items.iter().filter(|i| !i.deletable).count();
        self.items = items;
        self.groups = day_groups(&self.items);
        self.relayout();
        if !keep_scroll {
            self.scroll_epoch += 1;
        }
    }

    /// History rows are told apart by address.
    fn carry_selection(&mut self, new_items: &[PanelItem]) {
        if !self.selection.is_all() && self.selection.is_empty(0) {
            return;
        }
        // "All matching" was made for one query: another one starts over.
        if self.selection.is_all() && self.selection_query != self.query {
            self.selection.clear();
            return;
        }
        let urls: HashSet<&str> =
            self.selection.set.iter().filter_map(|&i| self.items.get(i)).map(|i| i.url.as_str()).collect();
        let kept: Vec<usize> = new_items
            .iter()
            .enumerate()
            .filter(|(_, item)| urls.contains(item.url.as_str()))
            .map(|(i, _)| i)
            .collect();
        self.selection.anchor = None;
        if self.selection.is_all() {
            // The rows taken out stay out (by address); everything else matching is in.
            self.selection.select_everything(kept);
        } else {
            self.selection.select_rows(kept);
        }
    }

    /// Whether the day `g` shows its rows.
    fn group_open(&self, g: usize) -> bool {
        let group = &self.groups[g];
        if let Some(&open) = self.user_open.get(&group.label) {
            return open;
        }
        let folds = self.collapse_older && self.query.is_empty();
        !folds || group.label == tr("Today")
    }

    /// Lines from the days and which of them are open.
    fn relayout(&mut self) {
        let mut lines = Vec::with_capacity(self.items.len() + self.groups.len());
        for (g, group) in self.groups.iter().enumerate() {
            if !group.label.is_empty() {
                lines.push(Line::Header(g));
            }
            if group.label.is_empty() || self.group_open(g) {
                lines.extend((group.start..group.start + group.len).map(Line::Row));
            }
        }
        self.lines = lines;
    }

    /// How many lines the list shows (headings and rows of open days).
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Whether line `i` is a day's heading.
    pub fn is_header(&self, i: usize) -> bool {
        matches!(self.lines.get(i), Some(Line::Header(_)))
    }

    /// Line `i` as the view shows it.
    pub fn line(&self, i: usize) -> Option<LineView> {
        Some(match *self.lines.get(i)? {
            Line::Header(g) => {
                let group = &self.groups[g];
                let rows = group.start..group.start + group.len;
                LineView::Header {
                    group: g,
                    label: group.label.clone(),
                    open: self.group_open(g),
                    check: self.selection.day_state(rows),
                }
            }
            Line::Row(i) => LineView::Row(i),
        })
    }

    /// Folds or opens the day `g`.
    pub fn toggle_group(&mut self, g: usize) {
        let Some(group) = self.groups.get(g) else { return };
        let open = !self.group_open(g);
        self.user_open.insert(group.label.clone(), open);
        self.relayout();
    }

    /// What the list says instead of rows ("Loading…", nothing found), if anything.
    pub fn message(&self) -> Option<&str> {
        if !self.items.is_empty() {
            None
        } else if self.loading {
            Some(tr("Loading…"))
        } else {
            Some(self.empty_text.as_str()).filter(|t| !t.is_empty())
        }
    }

    /// Whether the list is empty because there is nothing to list at all (not while loading,
    /// not for a search): the sheet shows its empty state.
    pub fn is_nothing_yet(&self) -> bool {
        self.items.is_empty() && !self.loading && self.query.is_empty()
    }

    /// The clear button's label (none: no button).
    pub fn clear_label(&self) -> Option<&str> {
        self.clear_label.as_deref()
    }

    // ---- selection ----

    pub fn is_selecting(&self) -> bool {
        self.selecting
    }

    /// How many entries match the sheet's query: the loaded rows, or more when the database has
    /// more than the list holds.
    pub fn total_matching(&self) -> usize {
        self.matching_total.max(self.items.len())
    }

    /// The database's count of matches; the loaded rows are fewer when it is capped.
    pub fn set_total_matching(&mut self, total: usize) {
        self.matching_total = total;
    }

    /// How many entries are selected (all matching ones after Select All, loaded or not).
    pub fn selected_count(&self) -> usize {
        self.selection.count(self.total_matching())
    }

    /// Every entry that can be deleted is selected (the button then reads Deselect All).
    pub fn all_selected(&self) -> bool {
        let deletable = self.total_matching().saturating_sub(self.undeletable);
        deletable > 0 && self.selected_count() >= deletable
    }

    pub fn is_selected(&self, i: usize) -> bool {
        self.selection.contains(i)
    }

    /// The selected rows, ascending.
    pub fn selected_items(&self) -> Vec<usize> {
        self.selection.sorted(self.items.len())
    }

    /// What deleting the selection deletes: the selected rows, or (after Select All) every
    /// matching entry but the ones taken out again.
    pub fn delete_plan(&self) -> DeletePlan {
        let rows = self.selected_items();
        if self.selection.is_all() {
            DeletePlan::Matching { rows, keep: self.selection.excluded() }
        } else {
            DeletePlan::Rows(rows)
        }
    }

    /// Selection mode on (checkboxes everywhere) or off (and nothing selected).
    pub fn toggle_selecting(&mut self) {
        if self.selecting {
            self.end_selection();
        } else {
            self.selecting = true;
        }
    }

    /// Leaves selection mode and unselects everything.
    pub fn end_selection(&mut self) {
        self.selecting = false;
        self.selection.clear();
    }

    /// The rows from the anchor to `i` among those shown (rows of folded days are not).
    fn shown_between(&self, i: usize) -> Vec<usize> {
        let Some(anchor) = self.selection.anchor else { return vec![i] };
        let (lo, hi) = (anchor.min(i), anchor.max(i));
        let mut rows = Vec::new();
        for (g, group) in self.groups.iter().enumerate() {
            let (start, end) = (group.start.max(lo), (group.start + group.len).min(hi + 1));
            if start < end && (group.label.is_empty() || self.group_open(g)) {
                rows.extend((start..end).filter(|&r| self.items[r].deletable));
            }
        }
        rows
    }

    /// A click on row `i` in selection mode, or with Ctrl (toggle) or Shift (range) held.
    pub fn click_row(&mut self, i: usize, shift: bool) {
        if !self.items.get(i).is_some_and(|item| item.deletable) {
            return;
        }
        if shift {
            let between = self.shown_between(i);
            self.selection.extend(i, between);
        } else {
            self.selection.toggle(i);
        }
        self.selecting = true;
    }

    /// A click on the checkbox of the day `g`.
    pub fn click_group_check(&mut self, g: usize) {
        let Some(group) = self.groups.get(g) else { return };
        // Only the rows that can be removed take part.
        let deletable: Vec<usize> =
            (group.start..group.start + group.len).filter(|&i| self.items[i].deletable).collect();
        if deletable.is_empty() {
            return;
        }
        self.selection.toggle_day(deletable.into_iter());
        self.selecting = true;
    }

    /// Ctrl+A and the bar's Select All: every entry matching the filter, the rows of folded days
    /// and the entries beyond the loaded ones included. It is a flag, not a set of rows.
    pub fn select_all(&mut self) {
        let excluded = (0..self.items.len()).filter(|&i| !self.items[i].deletable);
        self.selection.select_everything(excluded);
        self.selection_query = self.query.clone();
        self.selecting = true;
    }

    /// The bar's button: Select All, or (when everything is selected) Deselect All.
    pub fn toggle_select_all(&mut self) {
        if self.all_selected() {
            self.selection.clear();
            self.selecting = true;
        } else {
            self.select_all();
        }
    }

    /// The rows left the list (deleted): the list closes the gaps without a reload, what was
    /// selected besides stays selected (the mode ends with the last selected row).
    pub fn remove_items(&mut self, removed: &[usize]) {
        let mut removed: Vec<usize> = removed.iter().copied().filter(|&i| i < self.items.len()).collect();
        removed.sort_unstable();
        removed.dedup();
        if removed.is_empty() {
            return;
        }
        // A removed first row of a day hands its heading to the next row of that day.
        for &i in &removed {
            if let Some(label) = self.items[i].section.take()
                && let Some(next) = self.items.get_mut(i + 1)
                && next.section.is_none()
                && !removed.contains(&(i + 1))
            {
                next.section = Some(label);
            }
        }
        // Drop the rows (a single pass over the list).
        let mut index = 0;
        self.items.retain(|_| {
            let keep = removed.binary_search(&index).is_err();
            index += 1;
            keep
        });
        self.selection.after_removal(&removed);
        self.groups = day_groups(&self.items);
        self.matching_total = self.matching_total.saturating_sub(removed.len());
        self.undeletable = self.items.iter().filter(|i| !i.deletable).count();
        self.selecting = self.selecting && !self.selection.is_empty(self.total_matching());
        self.relayout();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `days` days of `per_day` history rows each, newest first, headings on each day's first row.
    fn history(days: usize, per_day: usize) -> Vec<PanelItem> {
        let mut out = Vec::new();
        for d in 0..days {
            for r in 0..per_day {
                out.push(PanelItem {
                    title: format!("Page {d}/{r}"),
                    url: format!("https://site{}.example/{d}/{r}", r % 7),
                    detail: format!("site{}.example", r % 7),
                    section: (r == 0).then(|| if d == 0 { "Today".to_owned() } else { format!("Day {d}") }),
                    deletable: true,
                    ..PanelItem::default()
                });
            }
        }
        out
    }

    fn opened(items: Vec<PanelItem>, config: &Config) -> ListSheet {
        let mut sheet = ListSheet::new();
        sheet.open(config);
        sheet.set_items(items, Some("Clear"), "Nothing here", false);
        sheet
    }

    /// The height of the list as the History screen counts it.
    fn height_of(sheet: &ListSheet, header: f32, row: f32) -> f32 {
        (0..sheet.line_count()).map(|i| if sheet.is_header(i) { header } else { row }).sum()
    }

    #[test]
    fn folding_and_unfolding_a_day_changes_the_height_by_its_rows() {
        let mut config = Config::default();
        config.history.collapse_older_days = false;
        let mut sheet = opened(history(5, 4), &config);
        let (h, r) = (28.0, 36.0);
        assert_eq!(sheet.line_count(), 5 + 20);
        assert_eq!(height_of(&sheet, h, r), 5.0 * h + 20.0 * r);
        sheet.toggle_group(2);
        assert_eq!(sheet.line_count(), 5 + 16);
        assert_eq!(height_of(&sheet, h, r), 5.0 * h + 16.0 * r);
        sheet.toggle_group(0);
        sheet.toggle_group(4);
        assert_eq!(height_of(&sheet, h, r), 5.0 * h + 8.0 * r);
        sheet.toggle_group(2);
        sheet.toggle_group(0);
        sheet.toggle_group(4);
        assert_eq!(height_of(&sheet, h, r), 5.0 * h + 20.0 * r, "unfolding restores the full height");
        // Every day keeps its heading however it is folded.
        assert_eq!((0..sheet.line_count()).filter(|&i| sheet.is_header(i)).count(), 5);
    }

    #[test]
    fn the_windows_tile_the_whole_list_without_gaps_at_every_scroll() {
        let mut config = Config::default();
        config.history.collapse_older_days = false;
        let sheet = opened(history(40, 7), &config);
        let (h, r) = (28.0, 36.0);
        let offsets = line_offsets((0..sheet.line_count()).map(|i| sheet.is_header(i)), h, r);
        let total = *offsets.last().expect("total");
        assert_eq!(total, height_of(&sheet, h, r));
        let view = 600.0;
        let mut scroll = 0.0;
        let mut covered_last = false;
        while scroll <= total - view {
            let w = visible_lines(&offsets, scroll, view, 0, usize::MAX);
            assert!(offsets[w.start] <= scroll, "the first line reaches the top edge at {scroll}");
            assert!(
                offsets[w.end] >= (scroll + view).min(total),
                "the last line reaches the bottom edge at {scroll}"
            );
            covered_last |= w.end == sheet.line_count();
            scroll += 17.0;
        }
        // At the end of the range the last line is in the window.
        let w = visible_lines(&offsets, total - view, view, 0, usize::MAX);
        assert_eq!(w.end, sheet.line_count());
        assert!(covered_last || w.end == sheet.line_count());
        // Scrolled past the end (a stale offset after folding): still the last lines, never empty.
        let w = visible_lines(&offsets, total + 5_000.0, view, 2, usize::MAX);
        assert!(!w.is_empty() && w.end == sheet.line_count());
    }

    #[test]
    fn a_reload_that_keeps_the_scroll_keeps_the_epoch_and_the_folds() {
        let config = Config::default();
        let mut sheet = opened(history(6, 3), &config);
        let epoch = sheet.scroll_epoch();
        sheet.toggle_group(3);
        let lines = sheet.line_count();
        sheet.set_items(history(6, 3), Some("Clear"), "Nothing here", true);
        assert_eq!(sheet.scroll_epoch(), epoch, "loading again does not jump to the top");
        assert_eq!(sheet.line_count(), lines, "the folds stay");
        sheet.set_items(history(6, 3), Some("Clear"), "Nothing here", false);
        assert_eq!(sheet.scroll_epoch(), epoch + 1);
    }

    #[test]
    fn selection_toggles_and_extends_over_a_range() {
        let mut s = Selection::default();
        s.toggle(3);
        s.toggle(5);
        s.toggle(3);
        assert_eq!(s.sorted(100), [5]);
        // Shift+click from the last click (5) to 8, then back up to 2: both ends included.
        s.extend(8, 5..=8);
        assert_eq!(s.sorted(100), [5, 6, 7, 8]);
        s.extend(2, 2..=5);
        assert_eq!(s.sorted(100), [2, 3, 4, 5, 6, 7, 8]);
        // Without an anchor Shift+click is a plain toggle.
        let mut s = Selection::default();
        s.extend(4, 0..=4);
        assert_eq!(s.sorted(100), [4]);
    }

    #[test]
    fn a_day_checkbox_selects_and_unselects_the_whole_day() {
        let mut s = Selection::default();
        s.toggle(11);
        assert_eq!(s.day_state(10..14), Tri::Some);
        s.toggle_day(10..14);
        assert_eq!(s.day_state(10..14), Tri::All);
        assert_eq!(s.count(100), 4);
        s.toggle_day(10..14);
        assert_eq!(s.day_state(10..14), Tri::None);
        assert!(s.is_empty(100));
    }

    /// Select All is a flag with exclusions: it counts and lists without a set of 100 000 rows.
    #[test]
    fn select_everything_is_a_flag_with_exclusions() {
        let mut s = Selection::default();
        s.toggle(2);
        s.select_everything([5]);
        assert!(s.is_all() && s.contains(0) && s.contains(2) && !s.contains(5));
        assert_eq!(s.count(1_000_000), 999_999);
        assert_eq!(s.set.len(), 1);
        assert_eq!(s.sorted(8), [0, 1, 2, 3, 4, 6, 7]);
        s.toggle(3);
        assert_eq!(s.count(10), 8);
        s.toggle(3);
        assert_eq!(s.count(10), 9);
        s.toggle_day(10..14);
        assert_eq!(s.day_state(10..14), Tri::None);
        s.toggle_day(10..14);
        assert_eq!(s.day_state(10..14), Tri::All);
        s.toggle(7);
        s.extend(9, 7..=9);
        assert!(s.contains(8) && s.contains(9) && s.contains(7));
        assert_eq!(s.excluded(), [5]);
        s.clear();
        assert!(!s.is_all() && s.is_empty(100));
    }

    #[test]
    fn the_exclusions_are_renumbered_when_rows_leave() {
        let mut s = Selection::default();
        s.select_everything([1, 6]);
        s.after_removal(&[0, 2, 3]);
        assert_eq!(s.excluded(), [0, 3]);
        assert_eq!(s.count(10), 8);
    }

    #[test]
    fn the_selection_is_renumbered_when_rows_leave() {
        let mut s = Selection::default();
        s.select_rows([1, 4, 6, 9]);
        s.anchor = Some(6);
        s.after_removal(&[2, 4, 5]);
        assert_eq!(s.sorted(100), [1, 3, 6]);
        assert_eq!(s.anchor, Some(3));
    }

    #[test]
    fn the_window_covers_the_view_plus_the_margin() {
        // 1000 lines of 56 px.
        let offsets: Vec<f32> = (0..=1000).map(|i| i as f32 * 56.0).collect();
        assert_eq!(visible_lines(&offsets, 0.0, 520.0, 6, 63), 0..16);
        assert_eq!(visible_lines(&offsets, 3.0 * 56.0 + 10.0, 520.0, 6, 63), 0..19);
        let r = visible_lines(&offsets, 500.0 * 56.0, 520.0, 6, 63);
        assert_eq!(r, 494..516);
        assert!(visible_lines(&offsets, 0.0, 100_000.0, 6, 63).len() <= 63);
        assert_eq!(visible_lines(&offsets, 990.0 * 56.0, 520.0, 6, 63).end, 1000);
        assert_eq!(visible_lines(&[0.0], 0.0, 520.0, 6, 63), 0..0);
    }

    /// Older days are folded when the sheet opens (today stays open), and a day the user opened
    /// stays open.
    #[test]
    fn older_days_start_folded_and_keep_what_the_user_opened() {
        let config = Config::default();
        let mut sheet = opened(history(5, 10), &config);
        assert_eq!(sheet.line_count(), 1 + 10 + 4);
        assert!(sheet.is_header(11));
        sheet.toggle_group(1);
        assert_eq!(sheet.line_count(), 1 + 10 + 1 + 10 + 3);
        sheet.set_items(history(5, 10), Some("Clear"), "", true);
        assert_eq!(sheet.line_count(), 1 + 10 + 1 + 10 + 3);
        sheet.toggle_group(0);
        assert_eq!(sheet.line_count(), 1 + 1 + 10 + 3);
        let mut config = Config::default();
        config.history.collapse_older_days = false;
        assert_eq!(opened(history(5, 10), &config).line_count(), 5 + 50);
    }

    #[test]
    fn range_select_skips_rows_of_folded_days() {
        let mut config = Config::default();
        config.history.collapse_older_days = false;
        let mut sheet = opened(history(3, 4), &config);
        sheet.toggle_group(1);
        sheet.click_row(1, false);
        sheet.click_row(9, true);
        assert_eq!(sheet.selected_items(), [1, 2, 3, 8, 9]);
        assert!(sheet.is_selecting());
    }

    #[test]
    fn select_all_day_and_delete_through_the_sheet() {
        let mut config = Config::default();
        config.history.collapse_older_days = false;
        let mut sheet = opened(history(3, 4), &config);
        sheet.click_group_check(1);
        assert_eq!(sheet.selected_items(), [4, 5, 6, 7]);
        sheet.click_row(0, false);
        assert_eq!(sheet.selected_count(), 5);
        sheet.select_all();
        assert_eq!(sheet.selected_count(), 12);
        sheet.selection.select_rows(4..8);
        let gone = sheet.selected_items();
        sheet.remove_items(&gone);
        assert_eq!(sheet.item_count(), 8);
        assert_eq!(sheet.groups.len(), 2);
        assert!(!sheet.is_selecting() && sheet.selected_count() == 0);
        sheet.remove_items(&[4]);
        assert_eq!(sheet.groups.len(), 2);
        assert_eq!(sheet.items[4].section.as_deref(), Some("Day 2"));
    }

    #[test]
    fn select_all_reaches_everything_matching() {
        let mut sheet = opened(history(30, 100), &Config::default());
        sheet.set_total_matching(50_000);
        assert_eq!(sheet.total_matching(), 50_000);
        sheet.select_all();
        assert_eq!(sheet.selected_count(), 50_000);
        assert!(sheet.all_selected());
        sheet.click_row(7, false);
        assert_eq!(sheet.selected_count(), 49_999);
        assert!(!sheet.all_selected());
        match sheet.delete_plan() {
            DeletePlan::Matching { rows, keep } => {
                assert_eq!(keep, [7]);
                assert_eq!(rows.len(), 2_999);
            }
            other => panic!("{other:?}"),
        }
        sheet.toggle_select_all();
        assert!(sheet.all_selected());
        sheet.toggle_select_all();
        assert_eq!(sheet.selected_count(), 0);
        assert!(sheet.is_selecting(), "the mode stays on");
        assert_eq!(sheet.delete_plan(), DeletePlan::Rows(Vec::new()));
        sheet.select_all();
        sheet.remove_items(&[0, 1, 2]);
        assert_eq!(sheet.selected_count(), 49_997);
    }

    #[test]
    fn a_new_query_ends_select_all() {
        let mut sheet = opened(history(2, 5), &Config::default());
        sheet.select_all();
        sheet.query = "x".into();
        sheet.set_items(history(1, 3), Some("Clear"), "", false);
        assert_eq!(sheet.selected_count(), 0);
    }

    #[test]
    fn the_selection_survives_a_reload_by_address() {
        let mut config = Config::default();
        config.history.collapse_older_days = false;
        let mut sheet = opened(history(2, 4), &config);
        sheet.click_row(5, false);
        let url = sheet.item_url(5).map(str::to_owned);
        let mut reloaded = history(2, 4);
        reloaded.remove(0);
        sheet.set_items(reloaded, None, "", true);
        assert_eq!(sheet.selected_items().len(), 1);
        assert_eq!(sheet.item_url(sheet.selected_items()[0]).map(str::to_owned), url);
    }

    /// Typing rests for the debounce time before the query is handed out.
    #[test]
    fn a_query_waits_for_the_debounce() {
        let mut config = Config::default();
        config.history.search_debounce_ms = 50;
        let mut sheet = opened(history(1, 3), &config);
        sheet.set_search_text("rust");
        assert_eq!(sheet.update(), None);
        assert!(sheet.search_pending());
        std::thread::sleep(Duration::from_millis(70));
        assert_eq!(sheet.update().as_deref(), Some("rust"));
        assert_eq!(sheet.query(), "rust");
        assert!(!sheet.search_pending());
    }
}

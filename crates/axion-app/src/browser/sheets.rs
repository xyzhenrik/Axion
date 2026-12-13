//! The browser's side of the History sheet (`list_sheet`): opening them out of the
//! sidebar row, filling them with the same rows the sidebar lists have, and what a click in them
//! does. With `general.list_sheets` off the sidebar lists are used as before.

use super::*;
use crate::list_sheet::{Click, DeletePlan, ListSheet, SheetKind};

impl Browser {
    pub(super) fn sheet(&self, kind: SheetKind) -> &ListSheet {
        match kind {
            SheetKind::History => &self.history_sheet,
        }
    }

    /// A list sheet is open.
    pub(super) fn any_list_sheet_open(&self) -> bool {
        self.history_sheet.is_open()
    }

    /// The sidebar's History or Downloads row (or a shortcut): the sheet, or the sidebar list when
    /// sheets are off.
    pub(super) fn show_list(&mut self, kind: SheetKind) {
        if !self.config.general.list_sheets {
            self.show_panel(Panel::History);
            return;
        }
        self.open_list_sheet(kind);
    }

    pub(super) fn open_list_sheet(&mut self, kind: SheetKind) {
        tracing::debug!(?kind, open = self.sheet(kind).is_open(), "open list sheet");
        if self.sheet(kind).is_open() {
            self.close_list_sheet(kind);
            return;
        }
        self.downloads_ui.sheet = false;
        self.close_popovers();
        self.close_downloads_popover();
        self.history_clear = None;
        match kind {
            SheetKind::History => self.history_sheet.open(&self.config),
        }
        self.refresh_sheet(kind, false);
        // Typing right away searches the history.
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, false);
        }
        self.kit_focus_after_build = Some(format!("{}/body/search", super::screens::history::KEY));
        self.kit.invalidate();
    }

    pub(super) fn close_list_sheet(&mut self, kind: SheetKind) {
        match kind {
            SheetKind::History => self.history_sheet.close(),
        }
        self.context_menus.close();
        self.kit.invalidate();
    }

    /// Fills the open sheet: History asks the worker thread (the answer arrives in
    /// `update_list_sheets`), Downloads is read from the store and the running downloads.
    pub(super) fn refresh_sheet(&mut self, kind: SheetKind, keep_scroll: bool) {
        if !self.sheet(kind).is_open() {
            return;
        }
        if self.store.is_none() {
            return;
        }
        let now = unix_now();
        match kind {
            SheetKind::History => {
                let Some(worker) = &self.list_worker else { return };
                self.list_generation += 1;
                self.list_keep_scroll = keep_scroll;
                worker.send(crate::list_worker::Job::Load {
                    generation: self.list_generation,
                    query: self.history_sheet.query().to_owned(),
                    limit: self.config.history.sheet_max_entries as usize,
                    now,
                });
            }
        }
    }

    /// History rows the worker read: shown if they answer the newest question.
    fn history_loaded(&mut self, generation: u64, items: Vec<PanelItem>, total: usize, took: Duration) {
        if generation != self.list_generation || !self.history_sheet.is_open() {
            return;
        }
        tracing::debug!(rows = items.len(), ms = took.as_millis(), "history loaded");
        let query = self.history_sheet.query().to_owned();
        let clear = (!items.is_empty() && query.is_empty()).then(|| tr(CLEAR_HISTORY));
        let empty = if query.is_empty() {
            tr("Nothing here yet").to_owned()
        } else {
            tr_fmt!("No results for “{query}”", query = query)
        };
        self.history_sheet.set_total_matching(total);
        self.history_sheet.set_items(items, clear, &empty, self.list_keep_scroll);
        self.kit.invalidate();
    }

    /// Refreshes whatever list shows history or downloads (the sheets, the sidebar panel).
    pub(super) fn refresh_lists(&mut self) {
        self.refresh_sheet(SheetKind::History, true);
        self.downloads.borrow_mut().touch();
        self.refresh_download_rows();
        if let Some((panel, _)) = self.panel {
            self.show_panel_with(panel, true);
        }
    }

    /// Deletes rows of a sheet: History's entries go to the worker thread and leave the list at
    /// once (no reload); Downloads leave the list (their files stay).
    pub(super) fn delete_sheet_rows(&mut self, kind: SheetKind, rows: &[usize]) {
        if rows.is_empty() {
            return;
        }
        match kind {
            SheetKind::History => {
                let urls: Vec<String> =
                    rows.iter().filter_map(|&i| self.history_sheet.item_url(i).map(str::to_owned)).collect();
                if let Some(worker) = &self.list_worker {
                    worker.send(crate::list_worker::Job::DeleteHistory(urls));
                }
                self.history_sheet.remove_items(rows);
                // A reload that was already on its way would bring the rows back.
                self.list_generation += 1;
                self.bookmarks_changed = true;
            }
        }
    }

    /// The selection of a sheet (the bar's Delete button, the Delete key, the context menu).
    /// More entries than `lists.confirm_delete_over` ask first.
    pub(super) fn delete_sheet_selection_of(&mut self, kind: SheetKind) {
        let count = self.sheet(kind).selected_count();
        if count == 0 {
            return;
        }
        if count > self.config.lists.confirm_delete_over as usize {
            self.confirm_sheet_delete(kind, count);
            return;
        }
        self.delete_sheet_plan(kind);
    }

    /// The small confirmation "Delete N entries?" with a red Delete.
    fn confirm_sheet_delete(&mut self, kind: SheetKind, count: usize) {
        self.gpu_confirm = false;
        self.sheet_delete_confirm = Some(kind);
        let title = match kind {
            SheetKind::History => tr_fmt!("Delete {count} history entries?", count = count),
        };
        let line = match kind {
            SheetKind::History => tr("This cannot be undone."),
        };
        self.update_alert.show(AlertView {
            icon: Some(Icon::Trash),
            title,
            lines: vec![line.to_owned()],
            primary: Some((tr("Delete").to_owned(), Tone::Destructive)),
            secondary: Some(tr("Cancel").to_owned()),
            dismissable: true,
            error: true,
            ..Default::default()
        });
    }

    /// The confirmation was answered.
    pub(super) fn sheet_delete_answered(&mut self, kind: SheetKind, action: AlertAction) {
        self.update_alert.close();
        if action == AlertAction::Primary {
            self.delete_sheet_plan(kind);
        }
    }

    /// Deletes what the sheet's selection stands for: its rows, or after Select All every entry
    /// matching the query (History: through the worker in one transaction, the entries beyond the
    /// loaded rows included).
    fn delete_sheet_plan(&mut self, kind: SheetKind) {
        match self.sheet(kind).delete_plan() {
            DeletePlan::Rows(rows) => self.delete_sheet_rows(kind, &rows),
            DeletePlan::Matching { rows, keep } => match kind {
                SheetKind::History => {
                    let query = self.history_sheet.query().to_owned();
                    let keep: Vec<String> = keep
                        .iter()
                        .filter_map(|&i| self.history_sheet.item_url(i).map(str::to_owned))
                        .collect();
                    if let Some(worker) = &self.list_worker {
                        worker.send(crate::list_worker::Job::DeleteHistoryMatching { query, keep });
                    }
                    self.history_sheet.remove_items(&rows);
                    self.history_sheet.end_selection();
                    self.bookmarks_changed = true;
                    // Entries beyond the loaded rows are gone too: read the list again.
                    self.refresh_sheet(kind, true);
                }
            },
        }
    }

    /// The Delete key and test aid: the open sheet's selection.
    pub(super) fn delete_sheet_selection(&mut self) {
        if self.history_sheet.is_open() {
            self.delete_sheet_selection_of(SheetKind::History);
        }
    }

    /// Ctrl+A in the open sheet (test aid `sheet-select-all`).
    pub(super) fn sheet_select_all(&mut self) {
        if self.history_sheet.is_open() {
            self.history_sheet.select_all();
            self.kit.invalidate();
        }
    }

    /// Keys of the open sheet that no kit widget used (the search field keeps its own Ctrl+A
    /// and Delete): Ctrl+A selects every row, Delete deletes the selection. Returns whether the
    /// key was used.
    pub(super) fn list_sheet_chord(&mut self, chord: &axion_config::Chord) -> bool {
        if !self.history_sheet.is_open() {
            return false;
        }
        let m = chord.modifiers;
        match &chord.key {
            Key::Char(c) if c.eq_ignore_ascii_case(&'a') && m.ctrl && !m.shift && !m.alt => {
                self.sheet_select_all();
                true
            }
            Key::Named(name) if name == "Delete" => {
                let any = self.history_sheet.selected_count() > 0;
                if any {
                    self.delete_sheet_selection();
                }
                any
            }
            _ => false,
        }
    }

    /// A click in a list sheet.
    pub(super) fn list_sheet_click(&mut self, kind: SheetKind, click: Click) {
        let (shift, ctrl) = (self.modifiers.shift, self.modifiers.ctrl);
        let sheet = &mut self.history_sheet;
        match click {
            Click::Close => self.close_list_sheet(kind),
            Click::Select => sheet.toggle_selecting(),
            Click::CancelSelection => sheet.end_selection(),
            Click::SelectAll => sheet.toggle_select_all(),
            Click::DeleteSelected => self.delete_sheet_selection_of(kind),
            Click::Check(i) => sheet.click_row(i, shift),
            Click::Group(g) => sheet.toggle_group(g),
            Click::GroupCheck(g) => sheet.click_group_check(g),
            // In selection mode (or with Ctrl or Shift held) a click on a row selects it.
            Click::Open(i) if sheet.is_selecting() || ctrl || shift => sheet.click_row(i, shift),
            Click::Clear => match kind {
                // The button opens the clear form (range and what else goes).
                SheetKind::History => self.history_clear = Some(screens::history::ClearForm::default()),
            },
            Click::ClearCancel => self.history_clear = None,
            Click::ClearConfirm => {
                if let Some(form) = self.history_clear.take() {
                    self.clear_history_range(&form);
                    self.refresh_sheet(kind, false);
                }
            }
            Click::Open(i) => match kind {
                SheetKind::History => {
                    if let Some(url) = self.history_sheet.item_url(i).map(str::to_owned) {
                        self.close_list_sheet(kind);
                        self.navigate_to(url);
                    }
                }
            },
            Click::Delete(i) => self.delete_sheet_rows(kind, &[i]),
        }
    }

    /// The clear form's Clear History: the history of its range goes, and the cookies and the
    /// cache when they are ticked. Downloads and bookmarks stay.
    fn clear_history_range(&mut self, form: &screens::history::ClearForm) {
        let mut config = self.config.clone();
        config.data.clear_history = true;
        config.data.clear_downloads = false;
        config.data.clear_cookies = form.cookies;
        config.data.clear_cache = form.cache;
        config.data.clear_range = form.range();
        self.clear_data(clear::ClearJob::Browsing { config: Box::new(config), now: unix_now() });
    }

    /// Every frame: the sheets' flow, the history search, what the worker read, icons that arrived.
    pub(super) fn update_list_sheets(&mut self) {
        let query = self.history_sheet.update();
        if let Some(due) = self.history_sheet.search_due() {
            // The window wakes when the typed query is due.
            self.idle_redraw_at = Some(self.idle_redraw_at.map_or(due, |at| at.min(due)));
        }
        if query.is_some() {
            self.history_clear = None;
            self.refresh_sheet(SheetKind::History, false);
        }
        let done = self.list_worker.as_ref().map(|w| w.poll()).unwrap_or_default();
        for done in done {
            let crate::list_worker::Done::Loaded { generation, items, total, took } = done;
            self.history_loaded(generation, items, total, took);
        }
    }

    // ---- capture and test aids (never in normal use) ----

    /// Test aid (`--open=seed-lists`, needs `AXION_PROFILE_DIR`): history over three days, finished
    /// downloads (one whose file is gone) and a site icon for example.org.
    pub(super) fn seed_lists_for_test(&mut self) {
        let Some(store) = self.store.as_ref() else { return };
        let now = unix_now();
        let day = 86_400;
        for (i, (url, title)) in [
            ("https://example.org/docs", "Example documentation"),
            ("https://news.example.com/today", "Today's headlines"),
            ("https://rust-lang.org/", "Rust Programming Language"),
            ("https://example.org/old", "An older page"),
            ("https://wiki.example.net/a", "A wiki article"),
        ]
        .iter()
        .enumerate()
        {
            let at = now - [60, 3_600, 7_200, day + 100, 3 * day][i];
            if let Err(e) = store.record_visit(url, title, at) {
                tracing::warn!("seeding history failed: {e}");
            }
        }
        if let Err(e) = store.pin_top_site("example.org", "https://example.org/", "Example") {
            tracing::warn!("seeding a start page tile failed: {e}");
        }
        let dir = std::env::var_os("AXION_PROFILE_DIR").map(PathBuf::from).unwrap_or_default();
        let file = dir.join("seeded-download.pdf");
        if let Err(e) = std::fs::write(&file, b"%PDF-1.4 test") {
            tracing::warn!("seeding a download failed: {e}");
        }
        for (i, (url, name, path, state)) in [
            ("https://example.org/files/report.pdf", "report.pdf", file.clone(), "complete"),
            ("https://cdn.example.com/archive.zip", "archive.zip", dir.join("gone.zip"), "complete"),
            ("https://example.net/broken.iso", "broken.iso", dir.join("broken.iso"), "failed"),
        ]
        .iter()
        .enumerate()
        {
            let record = axion_store::StoredDownload {
                id: 0,
                url: (*url).into(),
                path: path.to_string_lossy().into_owned(),
                file_name: (*name).into(),
                mime_type: String::new(),
                size: 2_400_000,
                state: (*state).into(),
                finished: now - 600 * (i as i64 + 1),
            };
            if let Err(e) = store.add_download(&record) {
                tracing::warn!("seeding a download failed: {e}");
            }
        }
        // A blue square as example.org's icon.
        let rgba: Vec<u8> = (0..32 * 32).flat_map(|_| [0x2D, 0x7B, 0xF0, 0xFF]).collect();
        self.favicons.insert("https://example.org/", "https://example.org/favicon.png", 32, 32, &rgba, false);
        self.downloads.borrow_mut().mark_seen();
        self.refresh_lists();
        self.home.icons_changed();
        self.update_home();
    }

    /// Test aid (`--open=seed-search`, needs `AXION_PROFILE_DIR`): named history, bookmarks (some
    /// in folders) and downloads for the Search Everything captures ("rust", "git", "tab"...).
    pub(super) fn seed_search_for_test(&mut self) {
        let Some(store) = self.store.as_ref() else { return };
        let now = unix_now();
        let day = 86_400;
        let history = [
            ("https://www.rust-lang.org/", "Rust Programming Language", 40, 1),
            ("https://doc.rust-lang.org/book/", "The Rust Programming Language - The Book", 18, 2),
            ("https://crates.io/", "crates.io: Rust Package Registry", 22, 3),
            ("https://github.com/rust-lang/rust", "rust-lang/rust: Empowering everyone", 9, 4),
            ("https://github.com/", "GitHub", 30, 1),
            ("https://news.example.com/rust-in-the-kernel", "Rust in the Linux kernel - Example News", 3, 6),
            ("https://trust.example.org/", "Trust and safety on the web", 12, 2),
            ("https://rustacean.example.net/blog", "Rustacean station blog", 2, 40),
            ("https://example.org/docs", "Example documentation", 5, 8),
            ("https://wiki.example.net/recipes", "Recipes - Wiki", 1, 20),
        ];
        let items: Vec<axion_store::NewHistory> = history
            .iter()
            .map(|(url, title, visits, days_ago)| axion_store::NewHistory {
                url: (*url).into(),
                title: (*title).into(),
                visit_count: *visits,
                last_visit: now - days_ago * day,
            })
            .collect();
        if let Err(e) = store.import_history(&items) {
            tracing::warn!("seeding history failed: {e}");
        }
        for (url, title, folder) in [
            ("https://www.rust-lang.org/learn", "Learn Rust", "Dev / Rust"),
            ("https://rust-lang.github.io/rustup/", "Rustup - the toolchain installer", "Dev / Rust"),
            ("https://www.gnu.org/", "GNU Operating System", ""),
            ("https://example.org/bakery", "Rustic sourdough bakery", "Food"),
        ] {
            match store.add_bookmark(url, title, now) {
                Ok(id) => {
                    if let Err(e) = store.update_bookmark(id, title, url, folder) {
                        tracing::warn!("seeding a bookmark folder failed: {e}");
                    }
                }
                Err(e) => tracing::warn!("seeding a bookmark failed: {e}"),
            }
        }
        let dir = std::env::var_os("AXION_PROFILE_DIR").map(PathBuf::from).unwrap_or_default();
        for (i, name) in
            ["rust-cheatsheet.pdf", "rust-1.80-installer.tar.gz", "holiday-photos.zip"].iter().enumerate()
        {
            let record = axion_store::StoredDownload {
                id: 0,
                url: format!("https://files.example.com/{name}"),
                path: dir.join(name).to_string_lossy().into_owned(),
                file_name: (*name).into(),
                mime_type: String::new(),
                size: 1_200_000,
                state: "complete".into(),
                finished: now - 3_600 * (i as i64 + 1),
            };
            if let Err(e) = store.add_download(&record) {
                tracing::warn!("seeding a download failed: {e}");
            }
        }
    }

    /// Test aid (`seed-history:N`): N history rows spread over the last 90 days.
    pub(super) fn seed_history_for_test(&mut self, count: &str) {
        let (Some(store), Ok(count)) = (self.store.as_ref(), count.trim().parse::<i64>()) else { return };
        let now = unix_now();
        let span = 90 * 86_400;
        let items: Vec<axion_store::NewHistory> = (0..count)
            .map(|i| {
                // Every seventh day has no visit at all.
                let mut day = i * span / count.max(1) / 86_400;
                if day % 7 == 3 {
                    day += 1;
                }
                axion_store::NewHistory {
                    url: format!("https://site{}.example.com/page/{i}", i % 3000),
                    title: format!("Page {i}: an article about topic {}", i % 977),
                    visit_count: 1 + (i % 5) as u32,
                    last_visit: now - day * 86_400 - (i * 37) % 80_000 - 30,
                }
            })
            .collect();
        let started = Instant::now();
        match store.import_history(&items) {
            Ok(counts) => {
                tracing::info!(added = counts.added, ms = started.elapsed().as_millis(), "seeded history")
            }
            Err(e) => tracing::warn!("seeding history failed: {e}"),
        }
        self.refresh_lists();
    }

    /// Test aid (`sheet-scroll:PX`): the pointer rests on the open sheet's list and the wheel
    /// scrolls it by PX.
    pub(super) fn sheet_scroll_for_test(&mut self, px: &str) {
        let Ok(px) = px.trim().parse::<f32>() else { return };
        let path =
            format!("{}/body/scroll-{}", super::screens::history::KEY, self.history_sheet.scroll_epoch());
        let key = axion_kit::Ui::<super::screens::Msg>::key_for(&path);
        let Some(r) = self.kit.ui_ref().rect_of(key) else { return };
        let p = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.kit.pointer_moved(p, true);
        self.kit.scroll(Some(Vec2::new(0.0, px)));
        self.kit.invalidate();
    }

    /// Test aid (`sheet-stats`): how many kit widgets there are and how many rows the open
    /// sheet's list holds (the windowing keeps the first small however long the second is).
    pub(super) fn sheet_stats_for_test(&mut self) {
        let widgets = self.kit.ui_ref().key_paths().len();
        let rows = self.history_sheet.item_count();
        tracing::info!(widgets, rows, lines = self.history_sheet.line_count(), "sheet stats");
    }

    /// The node that carries `action` (a test aid's way to find a button without coordinates).
    fn node_with_action(&self, action: axion_ui::ActionId) -> Option<axion_ui::taffy::NodeId> {
        fn find(
            ui: &Ui,
            node: axion_ui::taffy::NodeId,
            action: axion_ui::ActionId,
        ) -> Option<axion_ui::taffy::NodeId> {
            if ui.is_visible(node) && ui.widget(node).and_then(|w| w.action) == Some(action) {
                return Some(node);
            }
            ui.children(node).into_iter().find_map(|c| find(ui, c, action))
        }
        find(&self.ui, self.ui.root(), action)
    }

    /// Test aid (`click-action:N`, `context-action:N`): the real pointer path (move, press, release)
    /// at the centre of the visible node with action id N, with the left or right button.
    pub(super) fn click_action_for_test(&mut self, id: &str, right: bool) {
        let Ok(n) = id.trim().parse::<u32>() else { return };
        self.ui.layout();
        let Some(node) = self.node_with_action(axion_ui::ActionId(n)) else {
            tracing::warn!(action = n, "test click: no such button is shown");
            return;
        };
        let frame = self.ui.frame(node);
        let p = frame.center();
        tracing::info!(action = n, ?p, right, "test click");
        let button = if right { winit::event::MouseButton::Right } else { winit::event::MouseButton::Left };
        self.pointer_moved(p);
        // A real pointer rests a frame or more before it clicks: the sheet reveals the checkbox
        // under it in that time.
        self.update_list_sheets();
        self.ui.layout();
        self.mouse_button(ElementState::Pressed, button);
        self.mouse_button(ElementState::Released, button);
    }

    /// Test aid (`context:XxY`): a right click at a point of the window, as a real pointer event.
    pub(super) fn context_click_for_test(&mut self, at: &str) {
        let Some((x, y)) =
            at.split_once('x').and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)))
        else {
            return;
        };
        self.ui.layout();
        self.pointer_moved(Vec2::new(x, y));
        self.mouse_button(ElementState::Pressed, winit::event::MouseButton::Right);
        self.mouse_button(ElementState::Released, winit::event::MouseButton::Right);
    }
}

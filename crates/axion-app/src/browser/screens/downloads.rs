//! Downloads on the kit (E5, design spec §4.6): the toolbar's downloads popover and the
//! Downloads sheet (the sidebar's Downloads entry, `axion://downloads`, "Show All Downloads").
//!
//! - **Popover** (Safari): it grows out of the toolbar's downloads button. A header with
//!   "Downloads" and **Clear**, the newest `controls.downloads.popover_rows` downloads, and
//!   "Show All Downloads" (Brave's link to the full list) at the bottom.
//! - **Rows** (`controls.downloads.row_height`): the file kind's glyph, the name (cut in the
//!   middle so the extension stays), a thin accent progress capsule while it runs, and the
//!   status ("7.9 of 40.0 MB - 2 s left", "Done, 12.3 MB", "Failed"). Hovering shows plain glyph
//!   buttons at the right (Brave): Pause/Resume and Cancel while running; Show in Folder, Open
//!   and Delete when done; Remove from List otherwise. Delete asks in the row itself and moves
//!   the file to the trash. A double click opens the file; a right click has the same commands
//!   plus Copy Address.
//! - **Drag out:** a finished file's row is a drag source: past the drag threshold the system
//!   drag of the file starts (D2, `platform::dragout`, copy only). The popover and the sheet
//!   themselves never move.
//! - **Sheet:** the whole list grouped by day in a scroll view, with Open Downloads Folder,
//!   Clear List and Done.
//!

use std::path::PathBuf;
use std::rc::Rc;

use axion_engine::{DownloadAction, Engine as _};
use axion_i18n::tr;
use axion_kit::{Align, ColorRole, ControlSize, Corner, Icon, PaintOp, Response, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::downloads::{self, Downloads, Entry, EntryId, Status};

/// The toolbar's downloads button where it was built last (the popover's anchor): in the
/// pill or alone, wherever `[toolbar]` puts it.
pub(crate) fn button_key<M>(ui: &Ui<M>) -> Option<axion_kit::KeyId> {
    super::popovers::button_paths(ui, "downloads")
        .iter()
        .map(|p| Ui::<ScreenMsg>::key_for(p))
        .find(|k| ui.key_path(*k).is_some() && ui.rect_of(*k).is_some_and(|r| r.w > 0.0))
}
/// The popover's and the sheet's keys.
pub(crate) const POPOVER: &str = "downloads-popover";
pub(crate) const SHEET: &str = "downloads-sheet";

/// What the downloads popover and sheet send.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// The popover was dismissed (Esc, a click outside).
    PopoverClosed,
    /// The sheet was dismissed (Esc) or its Done clicked.
    CloseSheet,
    /// "Show All Downloads": the sheet.
    ShowAll,
    Open(EntryId),
    Show(EntryId),
    Pause(u32),
    Resume(u32),
    Cancel(u32),
    /// The trash button: the row asks first.
    AskDelete(EntryId),
    /// The row's question answered.
    Delete(EntryId),
    KeepFile,
    Remove(EntryId),
    CopyAddress(EntryId),
    /// "Clear" / "Clear List": every ended download leaves the list (the files stay).
    Clear,
    OpenFolder,
    /// A finished file's row was dragged past the threshold.
    DragOut(EntryId),
}

/// The list as last read, shared with the views without copying; equal when read at the same
/// time.
#[derive(Clone, Debug, Default)]
pub(crate) struct Rows {
    entries: Rc<Vec<Entry>>,
    serial: u64,
}

impl PartialEq for Rows {
    fn eq(&self, other: &Self) -> bool {
        self.serial == other.serial
    }
}

impl Rows {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
}

/// The browser's downloads UI state.
#[derive(Default)]
pub(crate) struct DownloadsUi {
    pub popover: bool,
    pub sheet: bool,
    /// The row whose trash button asks.
    pub confirm: Option<EntryId>,
    rows: Rows,
    /// What `rows` was read for: the downloads' generation and the limit.
    read: Option<(u64, usize)>,
}

impl DownloadsUi {
    /// Shows the list (popover or sheet).
    pub fn is_open(&self) -> bool {
        self.popover || self.sheet
    }

    pub fn rows(&self) -> &[Entry] {
        self.rows.entries()
    }
}

/// What the popover and the sheet show.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub popover: bool,
    pub sheet: bool,
    pub confirm: Option<EntryId>,
    pub rows: Rows,
    /// Rows can be dragged out as files (`downloads.drag_out`, not while private browsing is
    /// locked).
    pub drag_out: bool,
}

impl State {
    fn any_ended(&self) -> bool {
        self.rows.entries().iter().any(|e| !e.active())
    }
}

pub(crate) fn state(b: &Browser) -> State {
    let d = &b.downloads_ui;
    State {
        popover: d.popover,
        sheet: d.sheet,
        confirm: d.confirm,
        rows: if d.is_open() { d.rows.clone() } else { Rows::default() },
        drag_out: b.config.downloads.drag_out && !b.is_locked(),
    }
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView) {
    if s.popover
        && let Some(anchor) = button_key(ui)
    {
        let mut open = true;
        let anchor = Response { key: anchor, ..Response::default() };
        ui.popover(POPOVER, &mut open, &anchor, |ui| popover(ui, s));
        if !open {
            ui.send(ScreenMsg::Downloads(Msg::PopoverClosed));
        }
    }
    let mut open = s.sheet;
    ui.sheet(SHEET, &mut open, |ui| sheet(ui, s, window));
    if s.sheet && !open {
        ui.send(ScreenMsg::Downloads(Msg::CloseSheet));
    }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Downloads(msg)
}

/// The popover's content: header with Clear, the rows, Show All Downloads.
fn popover(ui: &mut Ui<ScreenMsg>, s: &State) {
    let t = ui.theme().theme.controls.downloads.clone();
    let padding = ui.theme().theme.controls.popover.padding;
    let count = t.popover_rows as usize;
    let (pad, line) = (row_padding(ui), row_line(ui));
    ui.column("body", |ui| {
        ui.row("header", |ui| {
            ui.label(tr("Downloads")).emphasized();
            ui.spacer();
            if s.any_ended() {
                ui.link("clear", tr("Clear")).on_click(send(Msg::Clear));
            }
        })
        .align(Align::Center)
        .padding_x(pad)
        .min_height(line);
        ui.list("list", |ui| {
            let rows = s.rows.entries();
            if rows.is_empty() {
                empty(ui);
            }
            for e in rows.iter().take(count) {
                entry_row(ui, e, s, false);
            }
        });
        ui.row("footer", |ui| {
            ui.link("all", tr("Show All Downloads")).on_click(send(Msg::ShowAll));
            ui.spacer();
        })
        .padding_x(pad)
        .min_height(line);
    })
    .width(t.popover_width - 2.0 * padding)
    .gap(t.line_gap);
}

/// The sheet: title, the whole list by day, the buttons.
fn sheet(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView) {
    let (width, height) = super::sheet_list::sheet_size(ui, window);
    let pad = row_padding(ui);
    let (day_pad, day_pad_x) = (super::sheet_list::day_padding(ui), super::sheet_list::day_padding_x(ui));
    let (column_gap, footer_gap) = (super::sheet_list::column_gap(ui), super::sheet_list::footer_gap(ui));
    ui.column("body", |ui| {
        ui.row("title", |ui| {
            ui.label(tr("Downloads")).text_role(TextRole::Headline);
        })
        .padding_x(pad);
        ui.scroll_view("scroll", |ui| {
            ui.list("list", |ui| {
                let rows = s.rows.entries();
                if rows.is_empty() {
                    empty(ui);
                }
                for e in rows {
                    if let Some(day) = &e.day {
                        let key = ("day", key_of(e.id).1);
                        ui.row(key, |ui| {
                            ui.label(day).text_role(TextRole::Subheadline).emphasized().secondary();
                        })
                        .padding_x(day_pad_x)
                        .padding_y(day_pad);
                    }
                    entry_row(ui, e, s, true);
                }
            });
        })
        .grow(1.0);
        ui.row("buttons", |ui| {
            ui.button("folder").label(tr("Open Downloads Folder")).on_click(send(Msg::OpenFolder));
            ui.spacer();
            if s.any_ended() {
                ui.button("clear").label(tr("Clear List")).on_click(send(Msg::Clear));
            }
            ui.button("done").label(tr("Done")).default_button().on_click(send(Msg::CloseSheet));
        })
        .gap(footer_gap)
        .align(Align::Center);
    })
    .width(width)
    .height(height)
    .gap(column_gap);
}

/// "No Downloads": a centred glyph, title and a line, in place of the rows.
fn empty(ui: &mut Ui<ScreenMsg>) {
    ui.empty_state("empty", Icon::DownloadSimple, tr("No Downloads"), tr("Files you download appear here."));
}

/// A list row's text inset (what the header and footer line up with).
fn row_padding(ui: &Ui<ScreenMsg>) -> f32 {
    super::sheet_list::row_padding(ui)
}

/// The height of one line of body text.
fn row_line(ui: &Ui<ScreenMsg>) -> f32 {
    ui.theme().theme.controls.list.row_height
}

/// A row's key: one per download, stable while it runs and after.
fn key_of(id: EntryId) -> (&'static str, i64) {
    match id {
        EntryId::Running(id) => ("run", i64::from(id)),
        EntryId::Stored(id) => ("file", id),
    }
}

/// One download (see the module docs). `wide`: the sheet's row also names the site.
fn entry_row(ui: &mut Ui<ScreenMsg>, e: &Entry, s: &State, wide: bool) {
    let t = ui.theme().theme.controls.downloads.clone();
    let asking = s.confirm == Some(e.id);
    let key = key_of(e.id);
    let mut row = ui
        .list_row(key, |ui| {
            // Asking leaves the question the room of the glyph.
            if !asking {
                file_glyph(ui, e);
            }
            text(ui, e, asking, wide);
            if asking {
                ui.button("keep").label(tr("Cancel")).size(ControlSize::Small).on_click(send(Msg::KeepFile));
                ui.button("delete")
                    .label(tr("Delete"))
                    .size(ControlSize::Small)
                    .destructive()
                    .default_button()
                    .on_click(send(Msg::Delete(e.id)));
            }
        })
        .min_height(t.row_height);
    if !asking {
        row = row.hover_actions(|ui| actions(ui, e));
    }
    if e.has_file() {
        row = row.on_double_click(send(Msg::Open(e.id)));
        if s.drag_out && !asking {
            row = row.on_drag_start(send(Msg::DragOut(e.id)));
        }
    }
    let r = row.response();
    ui.context_menu(("menu", key.1 * 2 + i64::from(key.0 == "run")), &r, |m| {
        if e.has_file() {
            m.item(tr("Open")).on_click(send(Msg::Open(e.id)));
            m.item(tr("Show in Folder")).on_click(send(Msg::Show(e.id)));
            m.separator();
        }
        if let EntryId::Running(id) = e.id {
            if e.status == Status::Paused {
                m.item(tr("Resume")).on_click(send(Msg::Resume(id)));
            } else {
                m.item(tr("Pause")).on_click(send(Msg::Pause(id)));
            }
            m.item(tr("Cancel Download")).on_click(send(Msg::Cancel(id)));
            m.separator();
        }
        m.item(tr("Copy Address")).on_click(send(Msg::CopyAddress(e.id)));
        if !e.active() {
            m.item(tr("Remove from List")).on_click(send(Msg::Remove(e.id)));
        }
        if e.has_file() {
            m.separator();
            m.item(tr("Delete File")).on_click(send(Msg::AskDelete(e.id)));
        }
    });
}

/// The file's type icon (dimmed once the file is gone, with a red warning over its corner for a
/// failed download).
fn file_glyph(ui: &mut Ui<ScreenMsg>, e: &Entry) {
    let size = ui.theme().theme.controls.downloads.icon_size;
    let opacity = match e.status {
        Status::Failed | Status::Missing | Status::Cancelled => 0.4,
        _ => 1.0,
    };
    let badge = (size * 0.5).round();
    let failed = e.status == Status::Failed;
    let mut b = ui.element("icon").width(size).height(size).shrink(0.0);
    let node = b.node();
    b.ui().paint(node, PaintOp::Image { id: e.kind.image_id(), opacity });
    // The containing block of the badge.
    b.ui().style_mut(node).position = taffy::Position::Relative;
    if failed {
        b = b.children(|ui| {
            let n = ui.add_auto_node("badge");
            let s = ui.style_mut(n);
            s.position = taffy::Position::Absolute;
            s.inset.right = taffy::LengthPercentageAuto::length(-badge * 0.15);
            s.inset.bottom = taffy::LengthPercentageAuto::length(-badge * 0.15);
            s.size = taffy::Size {
                width: taffy::Dimension::length(badge),
                height: taffy::Dimension::length(badge),
            };
            ui.paint(
                n,
                PaintOp::Icon {
                    icon: Icon::Warning,
                    weight: Weight::Bold,
                    size: badge,
                    color: ColorRole::Destructive.into(),
                },
            );
        });
    }
    drop(b);
}

/// Name, progress and status (or the delete question).
fn text(ui: &mut Ui<ScreenMsg>, e: &Entry, asking: bool, wide: bool) {
    let t = ui.theme().theme.controls.downloads.clone();
    // Cut to the width the column had last frame (the first frame clips).
    let column = ui.parent_key().child(&"text");
    let width = ui.rect_of(column).map(|r| r.w);
    let name = match width {
        Some(w) => middle_truncated(ui, &e.name, w),
        None => e.name.clone(),
    };
    // Asking: the question on top, the name under it.
    let (first, detail) = if asking {
        (tr("Move to Trash?").to_owned(), name)
    } else if wide && !e.host.is_empty() {
        (name, format!("{} - {}", e.detail, e.host))
    } else {
        (name, e.detail.clone())
    };
    super::sheet_list::text_lines(
        ui,
        &first,
        asking,
        |ui| {
            if e.active() {
                progress(ui, e.progress, t.progress_height);
            }
        },
        &detail,
    );
}

/// The thin accent capsule under a running download's name; without a size a piece of it slides
/// across (`controls.progress`' indeterminate timing).
fn progress(ui: &mut Ui<ScreenMsg>, value: Option<f32>, height: f32) {
    let p = ui.theme().theme.controls.progress.clone();
    let (left, width) = match value {
        Some(v) => (0.0, v.clamp(0.0, 1.0)),
        None => {
            let phase = (ui.time() / p.indeterminate_period.max(f32::EPSILON)).fract();
            ui.invalidate();
            let share = p.indeterminate_share.clamp(0.0, 1.0);
            (phase * (1.0 + share) - share, share)
        }
    };
    // The track's width last frame places the fill (the first frame shows the empty track).
    let key = ui.parent_key().child(&"progress");
    let w = ui.rect_of(key).map_or(0.0, |r| r.w);
    let (start, end) = (left.max(0.0) * w, (left + width).min(1.0) * w);
    ui.row("progress", |ui| {
        if end > start {
            ui.element("lead").width(start).height(height);
            ui.element("fill")
                .width(end - start)
                .height(height)
                .corner(Corner::Capsule)
                .fill(ColorRole::Accent);
        }
    })
    .height(height)
    .fill_width()
    .corner(Corner::Capsule)
    .fill(ColorRole::Fill2)
    .clip();
}

/// The plain glyph buttons a hovered row shows.
fn actions(ui: &mut Ui<ScreenMsg>, e: &Entry) {
    let button = |ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, tip: &str, msg: Msg| {
        let t = ui.theme().theme.controls.downloads.clone();
        ui.button(key)
            .icon(icon)
            .borderless()
            .width(t.action_size)
            .height(t.action_size)
            .tooltip(tip)
            .on_click(send(msg));
    };
    match (e.id, e.status) {
        (EntryId::Running(id), Status::Paused) => {
            button(ui, "resume", Icon::Play, tr("Resume"), Msg::Resume(id));
            button(ui, "cancel", Icon::X, tr("Cancel Download"), Msg::Cancel(id));
        }
        (EntryId::Running(id), _) => {
            button(ui, "pause", Icon::Pause, tr("Pause"), Msg::Pause(id));
            button(ui, "cancel", Icon::X, tr("Cancel Download"), Msg::Cancel(id));
        }
        (_, Status::Done) => {
            button(ui, "show", Icon::Search, tr("Show in Folder"), Msg::Show(e.id));
            button(ui, "open", Icon::OpenExternal, tr("Open"), Msg::Open(e.id));
            button(ui, "delete", Icon::Trash, tr("Delete File"), Msg::AskDelete(e.id));
        }
        _ => button(ui, "remove", Icon::X, tr("Remove from List"), Msg::Remove(e.id)),
    }
}

/// `name` cut in the middle with "…" to fit `width` (pt) as body text, keeping the end (the
/// extension) and as much of the start as fits.
fn middle_truncated(ui: &mut Ui<ScreenMsg>, name: &str, width: f32) -> String {
    let fits = |ui: &mut Ui<ScreenMsg>, s: &str| ui.measure_text(s, TextRole::Body, false, None)[0] <= width;
    if width <= 0.0 || fits(ui, name) {
        return name.to_owned();
    }
    let chars: Vec<char> = name.chars().collect();
    let cut = |keep: usize| {
        let tail = keep / 2;
        let head = keep - tail;
        let mut s: String = chars[..head].iter().collect();
        s.push('…');
        s.extend(&chars[chars.len() - tail..]);
        s
    };
    // The most characters that still fit.
    let (mut lo, mut hi) = (0, chars.len().saturating_sub(1));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(ui, &cut(mid)) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    cut(lo)
}

impl Browser {
    pub(super) fn downloads_message(&mut self, msg: Msg) {
        match msg {
            Msg::PopoverClosed => self.close_downloads_popover(),
            Msg::CloseSheet => {
                self.downloads_ui.sheet = false;
                self.downloads_ui.confirm = None;
            }
            Msg::ShowAll => self.show_all_downloads(),
            Msg::Open(id) => {
                if let Some(path) = self.download_file(id) {
                    downloads::open_path(&path);
                }
            }
            Msg::Show(id) => {
                if let Some(path) = self.download_file(id) {
                    downloads::show_in_folder(&path);
                }
            }
            // The Playlist's own downloads (they run in Axion, not in the engine) can only be
            // stopped; the item keeps its partial files, so downloading it again continues.
            Msg::Pause(id) | Msg::Cancel(id) if self.playlist.jobs.item_of_entry(id).is_some() => {
                if let Some(item) = self.playlist.jobs.item_of_entry(id) {
                    self.playlist_cancel_download(item);
                }
            }
            Msg::Resume(id) if self.playlist.jobs.item_of_entry(id).is_some() => {}
            Msg::Pause(id) => self.download_control(id, DownloadAction::Pause),
            Msg::Resume(id) => self.download_control(id, DownloadAction::Resume),
            Msg::Cancel(id) => self.download_control(id, DownloadAction::Cancel),
            Msg::AskDelete(id) => self.downloads_ui.confirm = Some(id),
            Msg::KeepFile => self.downloads_ui.confirm = None,
            Msg::Delete(id) => {
                self.downloads_ui.confirm = None;
                if let (EntryId::Stored(stored), Some(path)) = (id, self.download_file(id)) {
                    self.downloads.borrow().trash(stored, path);
                }
            }
            Msg::Remove(EntryId::Stored(id)) => {
                self.downloads.borrow_mut().remove(id, self.store.as_ref());
                self.refresh_download_rows();
            }
            Msg::Remove(EntryId::Running(_)) => {}
            Msg::CopyAddress(id) => {
                let url = self.downloads_ui.rows().iter().find(|e| e.id == id).map(|e| e.url.clone());
                if let (Some(url), Some(clipboard)) = (url, &mut self.clipboard)
                    && let Err(e) = clipboard.set_text(url)
                {
                    tracing::warn!("copying a download's address failed: {e}");
                }
            }
            Msg::Clear => {
                Downloads::clear_list(self.store.as_ref());
                self.downloads.borrow_mut().touch();
                self.downloads_ui.confirm = None;
                self.refresh_download_rows();
            }
            Msg::OpenFolder => downloads::open_path(&downloads::download_dir(&self.config)),
            Msg::DragOut(id) => {
                if let Some(path) = self.download_file(id) {
                    self.drag_download_out(path);
                }
            }
        }
    }

    /// A finished download's file, if it is still there.
    fn download_file(&self, id: EntryId) -> Option<PathBuf> {
        let e = self.downloads_ui.rows().iter().find(|e| e.id == id)?;
        (e.has_file() && e.path.exists()).then(|| e.path.clone())
    }

    /// The toolbar's downloads button (or its command): the popover opens or closes. Without
    /// the button (hidden, or nothing downloaded yet) the sheet opens instead.
    /// Cancel, pause or resume the running download `id`. When the engine has no handle on it
    /// (it ended without a report, or never got past the save dialog) the row ends here: a click
    /// never does nothing.
    fn download_control(&mut self, id: u32, action: DownloadAction) {
        if self.engine.download_action(id, action) {
            return;
        }
        let ended = self.downloads.borrow_mut().end_running(
            id,
            false,
            self.store.as_ref(),
            &self.config,
            crate::browser::unix_now(),
        );
        if ended {
            self.refresh_download_rows();
        }
    }

    /// The watchdog: downloads that got all their bytes and then went quiet are settled from
    /// the file on disk (`downloads.finish_watchdog_seconds`).
    pub(in crate::browser) fn downloads_watchdog(&mut self) {
        let limit = std::time::Duration::from_secs(u64::from(self.config.downloads.finish_watchdog_seconds));
        let stalled =
            self.downloads.borrow().stalled(std::time::Instant::now(), limit, self.file_chooser_open());
        for (info, stall) in stalled {
            tracing::warn!(id = info.id, path = %info.path.display(), ?stall, "download stalled after its last byte");
            if stall == downloads::Stall::Abandoned {
                // Best effort: the item may still exist in Chromium.
                self.engine.download_action(info.id, DownloadAction::Cancel);
            }
            self.downloads.borrow_mut().end_running(
                info.id,
                stall == downloads::Stall::Abandoned,
                self.store.as_ref(),
                &self.config,
                crate::browser::unix_now(),
            );
            self.refresh_download_rows();
        }
    }

    pub(in crate::browser) fn toggle_downloads_popover(&mut self) {
        if self.downloads_ui.popover {
            self.close_downloads_popover();
            return;
        }
        if button_key(self.kit.ui_ref()).is_none() {
            self.show_all_downloads();
            return;
        }
        self.close_popovers();
        self.downloads_ui.popover = true;
        self.refresh_download_rows();
        tracing::debug!(rows = self.downloads_ui.rows().len(), "downloads popover opened");
    }

    pub(in crate::browser) fn close_downloads_popover(&mut self) {
        self.downloads_ui.popover = false;
        if !self.downloads_ui.sheet {
            self.downloads_ui.confirm = None;
        }
    }

    /// The full Downloads list (the sheet).
    pub(in crate::browser) fn show_all_downloads(&mut self) {
        self.close_downloads_popover();
        if self.downloads_ui.sheet {
            return;
        }
        if self.settings.is_open() {
            self.close_settings();
        }
        self.downloads_ui.sheet = true;
        self.refresh_download_rows();
        tracing::debug!(rows = self.downloads_ui.rows().len(), "downloads sheet opened");
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, false);
        }
    }

    /// Esc while a downloads panel is open: the question first, then the popover, then the
    /// sheet. Returns whether it was used.
    pub(in crate::browser) fn downloads_escape(&mut self) -> bool {
        if self.downloads_ui.confirm.take().is_some() {
            return true;
        }
        if self.downloads_ui.popover {
            self.close_downloads_popover();
            return true;
        }
        if self.downloads_ui.sheet {
            self.downloads_ui.sheet = false;
            return true;
        }
        false
    }

    /// Reads the list again for the open popover or sheet when the downloads changed since.
    pub(in crate::browser) fn refresh_download_rows(&mut self) {
        let d = &self.downloads_ui;
        if !d.is_open() {
            return;
        }
        let limit = if d.sheet { usize::MAX } else { self.config.controls.downloads.popover_rows as usize };
        let wanted = (self.downloads.borrow().generation(), limit);
        if d.read == Some(wanted) {
            return;
        }
        let entries =
            self.downloads.borrow().entries(self.store.as_ref(), &self.config, super::unix_now(), limit);
        let d = &mut self.downloads_ui;
        if d.confirm.is_some_and(|id| !entries.iter().any(|e| e.id == id && e.has_file())) {
            d.confirm = None;
        }
        d.rows = Rows { entries: Rc::new(entries), serial: d.rows.serial + 1 };
        d.read = Some(wanted);
    }

    /// A file went to the trash (or not): it leaves the list.
    pub(in crate::browser) fn download_trashed(&mut self, id: i64, ok: bool) {
        if ok {
            self.downloads.borrow_mut().remove(id, self.store.as_ref());
        } else {
            let name = self
                .downloads_ui
                .rows()
                .iter()
                .find(|e| e.id == EntryId::Stored(id))
                .map(|e| e.name.clone())
                .unwrap_or_default();
            tracing::warn!(%name, "the file could not be moved to the trash");
        }
        self.refresh_download_rows();
    }

    // ---- capture aids (never in normal use) ----

    /// Capture aid (`--open=seed-downloads:N`, needs `AXION_PROFILE_DIR`): a running and a
    /// paused download (made up: the engine knows nothing of them) and N more finished ones.
    pub(in crate::browser) fn seed_downloads_for_test(&mut self, count: &str) {
        use axion_engine::{DownloadInfo, DownloadState};
        let now = super::unix_now();
        let mb = 1024 * 1024;
        let fake = |id, name: &str, received, total, speed, state| DownloadInfo {
            id,
            url: format!("https://downloads.example.com/{name}"),
            original_url: String::new(),
            path: PathBuf::from("/nonexistent").join(name),
            file_name: name.into(),
            mime_type: String::new(),
            received_bytes: received,
            total_bytes: total,
            speed,
            state,
        };
        let running = [
            fake(
                9001,
                "ubuntu-26.04-desktop-amd64.iso",
                1_400 * mb,
                5_900 * mb,
                38 * mb,
                DownloadState::InProgress,
            ),
            fake(9002, "holiday-photos.zip", 12 * mb, 80 * mb, 0, DownloadState::Paused),
            fake(9003, "stream-recording.webm", 3 * mb, -1, mb, DownloadState::InProgress),
        ];
        for info in running {
            self.downloads.borrow_mut().update(info, self.store.as_ref(), &self.config, now, false);
        }
        if let (Some(store), Ok(count)) = (self.store.as_ref(), count.trim().parse::<i64>()) {
            let names = [
                "slides.pdf",
                "song.flac",
                "clip.mp4",
                "backup.tar.gz",
                "report.docx",
                "photo.jpg",
                "budget.xlsx",
                "notes.md",
                "talk.pptx",
                "installer.AppImage",
                "Inter.ttf",
                "novel.epub",
                "logo.svg",
                "config.toml",
                "data.json",
                "app-release.apk",
                "linux.pkg.tar.zst",
                "movie.torrent",
                "setup.exe",
                "unknown.xyz",
            ];
            // The files exist (empty) under the profile, so the rows read "Done"; every ninth
            // is left out to show a moved file.
            let dir = std::env::var_os("AXION_PROFILE_DIR").map(|d| PathBuf::from(d).join("seed-downloads"));
            if let Some(dir) = &dir {
                let _ = std::fs::create_dir_all(dir);
            }
            for i in 0..count {
                let base = names[i as usize % names.len()];
                let name = if (i as usize) < names.len() { base.to_owned() } else { format!("{i}-{base}") };
                let path =
                    dir.as_ref().map_or_else(|| PathBuf::from("/nonexistent"), PathBuf::clone).join(&name);
                if i % 9 != 5 && i % 7 != 3 {
                    let _ = std::fs::write(&path, b"");
                }
                let record = axion_store::StoredDownload {
                    id: 0,
                    url: format!("https://files.example.org/{name}"),
                    path: path.to_string_lossy().into_owned(),
                    file_name: name,
                    mime_type: String::new(),
                    size: (i + 1) * 310_000,
                    state: if i % 7 == 3 { "failed" } else { "complete" }.into(),
                    finished: now - 3_000 * (i + 1),
                };
                if let Err(e) = store.add_download(&record) {
                    tracing::warn!("seeding a download failed: {e}");
                }
            }
        }
        self.downloads.borrow_mut().touch();
        self.refresh_download_rows();
    }

    /// Capture aid (`--open=downloads-confirm`): the first finished row asks about deleting.
    pub(in crate::browser) fn confirm_first_download_for_test(&mut self) {
        self.downloads_ui.confirm = self.downloads_ui.rows().iter().find(|e| e.has_file()).map(|e| e.id);
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};
    use axion_kit::{FrameInfo, InputEvent, KitTheme, PointerButton};
    use glam::Vec2;

    use super::*;
    use crate::file_icons::FileIcon;

    fn entry(id: EntryId, name: &str, status: Status) -> Entry {
        Entry {
            id,
            name: name.into(),
            url: format!("https://example.org/{name}"),
            host: "example.org".into(),
            path: PathBuf::from(format!("/tmp/{name}")),
            kind: FileIcon::of(name, ""),
            status,
            detail: "Done, 1.0 MB".into(),
            progress: (status == Status::Running).then_some(0.4),
            day: None,
        }
    }

    fn state(confirm: Option<EntryId>) -> State {
        let entries = vec![
            entry(EntryId::Running(3), "film.mp4", Status::Running),
            entry(EntryId::Stored(1), "report.pdf", Status::Done),
            entry(EntryId::Stored(2), "broken.iso", Status::Failed),
        ];
        State {
            popover: false,
            sheet: true,
            confirm,
            rows: Rows { entries: Rc::new(entries), serial: 1 },
            drag_out: true,
        }
    }

    fn window() -> WindowView {
        WindowView {
            size: Vec2::new(1000.0, 800.0),
            fullscreen: false,
            button_colors: axion_kit::controls::window_buttons::WindowButtonColors::from_config(
                &Config::default().window,
            ),
        }
    }

    fn run(ui: &mut Ui<ScreenMsg>, s: &State, t: &mut f32) -> Vec<ScreenMsg> {
        let mut out = Vec::new();
        // The sheet drops in: let it settle.
        for _ in 0..90 {
            *t += 1.0 / 60.0;
            ui.frame(FrameInfo { viewport: [1000.0, 800.0], scale: 1.0, time: *t }, |ui| {
                view(ui, s, &window())
            });
            out.extend(ui.drain_messages());
        }
        out
    }

    fn row_key(ui: &Ui<ScreenMsg>, suffix: &str) -> Option<String> {
        ui.key_paths().into_iter().find(|p| p.ends_with(suffix))
    }

    #[test]
    fn the_sheet_lists_every_download_with_hover_actions_by_state() {
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut t = 0.0;
        let s = state(None);
        run(&mut ui, &s, &mut t);
        let done = row_key(&ui, "list/file-1").expect("the finished row");
        assert!(row_key(&ui, "list/run-3").is_some() && row_key(&ui, "list/file-2").is_some());
        assert!(row_key(&ui, "list/run-3/content/text/progress").is_some(), "a running row has its bar");
        let rect = ui.rect_of(Ui::<ScreenMsg>::key_for(&done)).expect("laid out");
        assert_eq!(rect.h, Config::default().controls.downloads.row_height);
        ui.push_input(InputEvent::PointerMoved(rect.center()));
        run(&mut ui, &s, &mut t);
        for action in ["show", "open", "delete"] {
            assert!(row_key(&ui, &format!("file-1/actions/{action}")).is_some(), "{action} on hover");
        }
        assert!(row_key(&ui, "file-2/actions/show").is_none());
    }

    #[test]
    fn rows_show_their_type_icon_and_a_failed_one_a_warning_badge() {
        use axion_kit::Prim;
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut t = 0.0;
        run(&mut ui, &state(None), &mut t);
        let images: Vec<u64> = ui
            .draw_list()
            .prims()
            .filter_map(|p| match p {
                Prim::Image { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        for icon in [FileIcon::Video, FileIcon::Pdf, FileIcon::DiskImage] {
            assert!(images.contains(&icon.image_id()), "{icon:?} is drawn");
        }
        let warnings =
            ui.draw_list().prims().filter(|p| matches!(p, Prim::Icon { icon: Icon::Warning, .. })).count();
        assert_eq!(warnings, 1, "only the failed row carries the badge");
        let rect = ui
            .draw_list()
            .prims()
            .find_map(|p| match p {
                Prim::Icon { rect, icon: Icon::Warning, .. } => Some(*rect),
                _ => None,
            })
            .expect("the badge");
        assert!(rect.x > 200.0 && rect.x < 320.0, "over the row's icon, not elsewhere: {rect:?}");
    }

    #[test]
    fn a_finished_row_drags_out_once_and_rows_ask_before_deleting() {
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut t = 0.0;
        let s = state(None);
        run(&mut ui, &s, &mut t);
        let done = row_key(&ui, "list/file-1").expect("row");
        let rect = ui.rect_of(Ui::<ScreenMsg>::key_for(&done)).expect("laid out");
        let start = [rect.x + 50.0, rect.center()[1]];
        ui.push_input(InputEvent::PointerMoved(start));
        run(&mut ui, &s, &mut t);
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        let mut sent = run(&mut ui, &s, &mut t);
        for i in 1..=10 {
            ui.push_input(InputEvent::PointerMoved([start[0] + 4.0 * i as f32, start[1]]));
            sent.extend(run(&mut ui, &s, &mut t));
        }
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        sent.extend(run(&mut ui, &s, &mut t));
        let drags: Vec<_> =
            sent.iter().filter(|m| matches!(m, ScreenMsg::Downloads(Msg::DragOut(_)))).collect();
        assert_eq!(drags, [&ScreenMsg::Downloads(Msg::DragOut(EntryId::Stored(1)))]);

        // The question replaces the hover actions in that row only.
        let asking = state(Some(EntryId::Stored(1)));
        run(&mut ui, &asking, &mut t);
        assert!(row_key(&ui, "file-1/content/delete").is_some());
        assert!(row_key(&ui, "file-1/content/keep").is_some());
        assert!(row_key(&ui, "file-2/content/delete").is_none());
    }

    #[test]
    fn long_names_are_cut_in_the_middle_keeping_the_extension() {
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let name = "a-very-long-file-name-for-a-quarterly-report-2026.pdf";
        assert_eq!(middle_truncated(&mut ui, "short.pdf", 400.0), "short.pdf");
        let cut = middle_truncated(&mut ui, name, 120.0);
        assert!(cut.contains('…') && cut.ends_with("pdf") && cut.starts_with("a-"), "{cut}");
        assert!(ui.measure_text(&cut, TextRole::Body, false, None)[0] <= 120.0);
    }
}

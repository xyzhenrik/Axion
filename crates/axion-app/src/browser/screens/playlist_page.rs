//! The Playlist page on the kit: flat, like the Music app's lists (no glass; the fullscreen
//! player it opens keeps its own glass controls). It fills the window beside a docked sidebar
//! (the toolbar gives way to it).
//!
//! - **List column:** the list's name and size, Add (the resting tab's videos), Sort and
//!   Edit/Done; the search field; in edit mode a bar with Select All, Download and Remove; then
//!   the videos in a grouped list: thumbnail (filled with its picture's middle; the site's icon
//!   without one) with badges for downloaded and watched, the title and a detail line (length,
//!   download state), a download's bar, and the speaker on the one that plays. Hover shows a
//!   "…" button (the row's menu, also on a right click); in edit mode each row has a checkbox
//!   and buttons that move it up and down. An empty list says how to add videos.
//! - **Player column:** Picture in Picture and Close at the top, the video area (black, the
//!   picture fitted into it, a note with Open Page / Retry when it can't play, the loading
//!   ring) with a play button that opens the fullscreen player, the title and site, the
//!   timeline, the transport (shuffle, previous, play/pause, next, repeat) and speed, volume,
//!   sleep timer and fullscreen.
//!
//! The browser keeps the model (`browser/playlist.rs`); `state` copies what is in view. The
//! list is windowed like History's: only the rows in view (plus `lists.overscan_rows`) are
//! built, spacers stand for the rest.

use axion_i18n::{tr, tr_fmt};
use axion_kit::controls::picture::fit_size;
use axion_kit::controls::playlist::RoundSize;
use axion_kit::controls::scroll::scroll_offset_of;
use axion_kit::{
    Align, ColorRole, ControlSize, Corner, Icon, Ink, Justify, PaintOp, Rect, Sense, TextAlign, TextRole, Ui,
    Weight,
};

use super::media_text::{MediaTitle, fit};
use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::playlist::Repeat;

/// What the page sends. Rows are named by their item's id.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Close,
    PlayAll,
    Edit,
    /// The Sort, Add, Speed and Sleep buttons open their menus below these frames (pt).
    Sort(Rect),
    Add(Rect),
    Speed(Rect),
    Sleep(Rect),
    PictureInPicture,
    /// The fullscreen player (starting the video when none plays).
    Fullscreen,
    Shuffle,
    Previous,
    PlayPause,
    Next,
    Repeat,
    Mute,
    SelectAll,
    DeleteSelected,
    DownloadSelected,
    /// The video area's *Open Page* and *Retry* (a video that could not play).
    OpenPage,
    Retry,
    Row(i64),
    /// A row's menu at a point (pt).
    RowMenu(i64, [f32; 2]),
    RowSelect(i64),
    RowUp(i64),
    RowDown(i64),
    /// The timeline (0–1) and the volume moved.
    Seek(f32),
    Volume(f32),
}

/// A row as shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub id: i64,
    /// Its place among the shown rows.
    pub index: usize,
    pub title: String,
    pub detail: String,
    /// The thumbnail's kit image and size (px).
    pub thumb: Option<(u64, [f32; 2])>,
    pub favicon: Option<u64>,
    pub downloaded: bool,
    pub watched: bool,
    pub playing: bool,
    pub selected: bool,
    /// A download in progress (0–1), or `Some(None)` while its size is unknown.
    pub progress: Option<Option<f32>>,
}

/// The video's picture: a frame of the view playing it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Video {
    pub image: u64,
    /// The video's part of the frame (0–1).
    pub uv: Rect,
    /// Width / height of the picture.
    pub aspect: f32,
}

/// What the player column shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Player {
    pub title: String,
    pub site: String,
    pub elapsed: String,
    /// "−3:12", *Live*, or nothing.
    pub remaining: String,
    /// The timeline's position (0–1).
    pub position: f32,
    /// The ring turns over the video area.
    pub loading: bool,
    pub playing: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// "1×", "1.25×".
    pub rate: String,
    pub sleep: bool,
    /// The slider's volume (0 while muted) and whether the speaker is crossed out.
    pub volume: f32,
    pub muted: bool,
    /// Text over the black area instead of a picture.
    pub note: Option<String>,
    /// The note comes with *Open Page* and *Retry*.
    pub open_page: bool,
    pub video: Option<Video>,
}

/// The page as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// Where the page lies (pt) and its corner radius; `None` while it is closed or covered by
    /// the fullscreen player.
    pub page: Option<(Rect, f32)>,
    /// How far the list's header keeps clear of the toolbar's sidebar button.
    pub inset: f32,
    pub name: String,
    pub summary: String,
    pub editing: bool,
    pub selected: usize,
    pub all_selected: bool,
    pub search: String,
    /// Rows that match the search, and items in the list.
    pub shown: usize,
    pub total: usize,
    /// The scroll view's generation (opening the page starts at the top).
    pub epoch: u64,
    /// The height of the rows above the built ones, and below them.
    pub above: f32,
    pub below: f32,
    pub rows: Vec<Row>,
    pub player: Player,
}

/// The page's key, and the paths the browser reads back.
pub(crate) const KEY: &str = "playlist-page";
pub(crate) const VIDEO: &str = "playlist-page/player/video";
pub(crate) const SEARCH: &str = "playlist-page/list/search";

/// The scroll view's key path for `epoch`.
pub(crate) fn scroll_path(epoch: u64) -> String {
    format!("{KEY}/list/scroll-{epoch}")
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Playlist(msg)
}

pub(crate) fn state(b: &Browser) -> State {
    let p = &b.playlist_ui;
    if !p.open || b.playlist.fullscreen {
        return State::default();
    }
    let t = &b.config.controls.playlist;
    let epoch = p.epoch;
    let ui = b.kit.ui_ref();
    let key = Ui::<ScreenMsg>::key_for(&scroll_path(epoch));
    let scroll = scroll_offset_of(ui, key);
    let height = ui.rect_of(key).map_or(b.logical_size().y, |r| r.h);
    let row_h = t.row_height.max(1.0);
    let overscan = b.config.lists.overscan_rows as usize;
    let count = p.rows.len();
    let first = ((scroll / row_h).floor().max(0.0) as usize).saturating_sub(overscan).min(count);
    let last = (((scroll + height) / row_h).ceil().max(0.0) as usize + overscan).min(count);
    let rows = p.rows[first..last]
        .iter()
        .enumerate()
        .map(|(i, m)| Row {
            id: m.id,
            index: first + i,
            title: m.title.clone(),
            detail: m.detail.clone(),
            thumb: m.thumb.as_ref().map(|(view, (w, h))| (thumb_image_id(view), [*w as f32, *h as f32])),
            favicon: if m.thumb.is_none() { b.kit_favicon(&m.site_url) } else { None },
            downloaded: m.downloaded,
            watched: m.watched,
            playing: m.playing,
            selected: m.selected,
            progress: m.progress,
        })
        .collect();
    State {
        page: Some((Rect::new(p.rect.origin.x, p.rect.origin.y, p.rect.size.x, p.rect.size.y), p.radius)),
        inset: p.inset,
        name: p.name.clone(),
        summary: p.summary.clone(),
        editing: b.playlist.editing,
        selected: b.playlist.selected.len(),
        all_selected: !p.rows.is_empty() && p.rows.iter().all(|r| r.selected),
        search: p.query.clone(),
        shown: count,
        total: b.playlist.items.len(),
        epoch,
        above: first as f32 * row_h,
        below: (count - last) as f32 * row_h,
        rows,
        player: p.player.clone(),
    }
}

/// The kit image id of a thumbnail (its own namespace: the page drops its images freely).
pub(crate) fn thumb_image_id(view: &wgpu::TextureView) -> u64 {
    image_id("thumb", view)
}

pub(crate) fn image_id(kind: &str, view: &wgpu::TextureView) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("playlist", kind).hash(&mut h);
    view.hash(&mut h);
    h.finish()
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    let Some((page, radius)) = s.page else { return };
    let t = ui.theme().theme.controls.playlist.clone();
    let list_width = t.list_width.min((page.w * t.list_share).max(t.list_min_width));
    ui.row(KEY, |ui| {
        ui.column("list", |ui| list_column(ui, s))
            .width(list_width)
            .padding(t.margin)
            .gap(t.gap)
            .shrink(0.0)
            .align(Align::Stretch);
        ui.column("player", |ui| player_column(ui, &s.player, s.total == 0))
            .grow(1.0)
            .shrink(1.0)
            .min_width(0.0)
            .padding(t.margin)
            .gap(t.gap)
            .align(Align::Stretch);
    })
    .at([page.x, page.y])
    .width(page.w)
    .height(page.h)
    .align(Align::Stretch)
    .corner(Corner::Radius(radius))
    .clip()
    .fill(ColorRole::WindowBackground)
    .sense(Sense::CLICK);
}

/// The header, the search field, the edit bar and the rows (or the empty list's note).
fn list_column(ui: &mut Ui<ScreenMsg>, s: &mut State) {
    let t = ui.theme().theme.controls.playlist.clone();
    let editing = s.editing;
    let inset = s.inset;
    ui.row("head", |ui| {
        if inset > 0.0 {
            // Clear of the toolbar's sidebar button while the sidebar is closed.
            ui.element("inset").width(inset).shrink(0.0);
        }
        ui.column("titles", |ui| {
            ui.label(&s.name).text_role(TextRole::Title2).emphasized().shrink(1.0);
            ui.label(&s.summary).text_role(TextRole::Subheadline).secondary().shrink(1.0);
        })
        .grow(1.0)
        .shrink(1.0)
        .min_width(0.0)
        .clip();
        let r = ui.button("add").icon(Icon::Plus).borderless().tooltip(tr("Add Video")).response();
        if r.clicked() {
            ui.send(send(Msg::Add(r.rect)));
        }
        let r = ui.button("sort").icon(Icon::Sort).borderless().tooltip(tr("Sort")).response();
        if r.clicked() {
            ui.send(send(Msg::Sort(r.rect)));
        }
        if s.total > 0 {
            ui.button("edit").label(if editing { tr("Done") } else { tr("Edit") }).on_click(send(Msg::Edit));
        }
    })
    .gap(t.gap / 2.0)
    .align(Align::Center)
    .min_height(t.small_button);
    if s.total > 0 && !editing {
        ui.row("actions", |ui| {
            ui.button("play-all")
                .icon(Icon::Play)
                .label(tr("Play All"))
                .prominent()
                .on_click(send(Msg::PlayAll));
        })
        .gap(t.gap / 2.0);
    }
    ui.search_field("search", &mut s.search).placeholder(tr("Search Videos")).fill_width();
    if editing {
        let (selected, all) = (s.selected, s.all_selected);
        let any = selected > 0;
        ui.row("edit-bar", |ui| {
            let label = if all { tr("Deselect All") } else { tr("Select All") };
            ui.button("select-all").label(label).size(ControlSize::Small).on_click(send(Msg::SelectAll));
            ui.spacer();
            ui.button("download")
                .label(tr("Download"))
                .size(ControlSize::Small)
                .enabled(any)
                .on_click(send(Msg::DownloadSelected));
            let remove = if selected > 0 {
                tr_fmt!("Remove ({count})", count = selected)
            } else {
                tr("Remove").to_owned()
            };
            ui.button("remove")
                .label(&remove)
                .size(ControlSize::Small)
                .destructive()
                .enabled(any)
                .on_click(send(Msg::DeleteSelected));
        })
        .gap(t.gap / 2.0)
        .align(Align::Center);
    }
    if s.total == 0 {
        empty(ui);
        return;
    }
    if s.shown == 0 {
        ui.column("no-match", |ui| {
            ui.label(tr("No Results")).secondary();
        })
        .grow(1.0)
        .align(Align::Center)
        .justify(Justify::Center);
        return;
    }
    let (above, below) = (s.above, s.below);
    let rows = std::mem::take(&mut s.rows);
    ui.scroll_view(("scroll", s.epoch), |ui| {
        ui.grouped_list("rows", |ui| {
            ui.element("above").height(above).fill_width();
            for row in &rows {
                list_row(ui, row, editing);
            }
            ui.element("below").height(below).fill_width();
        });
    })
    .grow(1.0);
    s.rows = rows;
}

/// The empty list: what it is for and how to fill it.
fn empty(ui: &mut Ui<ScreenMsg>) {
    let t = ui.theme().theme.controls.playlist.clone();
    ui.column("empty", |ui| {
        let size = t.empty_glyph;
        let n = ui.element("glyph").width(size).height(size).node();
        let ink = ColorRole::TertiaryLabel.into();
        ui.paint(n, PaintOp::Icon { icon: Icon::Playlist, weight: Weight::Regular, size, color: ink });
        ui.label(tr("No Videos")).text_role(TextRole::Title3).emphasized();
        ui.label(tr("Save videos with the Playlist button in the address field, then watch them here."))
            .secondary()
            .align_text(TextAlign::Center);
    })
    .grow(1.0)
    .gap(t.note_gap)
    .align(Align::Center)
    .justify(Justify::Center);
}

/// One video: thumbnail, title and detail, the state at the end.
fn list_row(ui: &mut Ui<ScreenMsg>, row: &Row, editing: bool) {
    let first = row.index == 0;
    let t = ui.theme().theme.controls.playlist.clone();
    let id = row.id;
    let r = ui
        .grouped_row(("row", id), |ui| {
            if editing {
                let mut on = row.selected;
                ui.checkbox("check", &mut on, "");
                if on != row.selected {
                    ui.send(send(Msg::RowSelect(id)));
                }
            }
            thumbnail(ui, row);
            ui.column("text", |ui| {
                // The cleaned title and its second line, each one line with an ellipsis (the
                // row's tooltip has the whole name).
                let name = MediaTitle::new(&row.title);
                let color = if row.playing { ColorRole::Accent } else { ColorRole::Label };
                let title = fit(ui, &name.title, TextRole::Body, false, 1);
                ui.label(&title).color(color).shrink(1.0);
                let detail = if name.secondary.is_empty() {
                    row.detail.clone()
                } else {
                    format!("{} · {}", name.secondary, row.detail)
                };
                let detail = fit(ui, &detail, TextRole::Subheadline, false, 1);
                ui.label(&detail).text_role(TextRole::Subheadline).secondary().shrink(1.0);
                if let Some(p) = row.progress {
                    ui.progress("download", p).height(t.progress_height).fill_width();
                }
            })
            .grow(1.0)
            .shrink(1.0)
            .min_width(0.0)
            .gap(t.line_gap)
            .clip();
            if row.playing && !editing {
                let size = t.now_playing_glyph;
                let n = ui.element("now-playing").width(size).height(size).shrink(0.0).node();
                let ink = ColorRole::Accent.into();
                ui.paint(n, PaintOp::Icon { icon: Icon::Volume, weight: Weight::Regular, size, color: ink });
            }
            if editing {
                ui.button("up")
                    .icon(Icon::ChevronUp)
                    .borderless()
                    .tooltip(tr("Move Up"))
                    .on_click(send(Msg::RowUp(id)));
                ui.button("down")
                    .icon(Icon::ChevronDown)
                    .borderless()
                    .tooltip(tr("Move Down"))
                    .on_click(send(Msg::RowDown(id)));
            } else {
                let more = ui.button("more").icon(Icon::More).borderless().tooltip(tr("More")).response();
                if more.clicked() {
                    let at = ui.pointer().unwrap_or([more.rect.x, more.rect.y + more.rect.h]);
                    ui.send(send(Msg::RowMenu(id, at)));
                }
            }
        })
        .separator(!first)
        .selected(editing && row.selected)
        .tooltip(&row.title)
        .on_click(send(if editing { Msg::RowSelect(id) } else { Msg::Row(id) }))
        .response();
    if let Some(p) = r.context_click() {
        ui.send(send(Msg::RowMenu(id, p)));
    }
}

/// The thumbnail (or the site's icon on a grey tile) with its badges.
fn thumbnail(ui: &mut Ui<ScreenMsg>, row: &Row) {
    let t = ui.theme().theme.controls.playlist.clone();
    let thumb = ui
        .column("thumb", |ui| {
            match row.thumb {
                Some((image, size)) => {
                    ui.picture("picture", Some(image))
                        .cover(size)
                        .width(t.thumb_width)
                        .height(t.thumb_height);
                }
                None => {
                    let side = t.thumb_icon;
                    let n = ui.element("icon").width(side).height(side).node();
                    match row.favicon {
                        Some(id) => ui.paint(n, PaintOp::Image { id, opacity: 1.0 }),
                        None => {
                            let ink = ColorRole::SecondaryLabel.into();
                            let op = PaintOp::Icon {
                                icon: Icon::Media,
                                weight: Weight::Regular,
                                size: side,
                                color: ink,
                            };
                            ui.paint(n, op);
                        }
                    }
                }
            }
            let badges: Vec<Icon> = [(row.downloaded, Icon::Download), (row.watched, Icon::Check)]
                .into_iter()
                .filter_map(|(on, icon)| on.then_some(icon))
                .collect();
            if !badges.is_empty() {
                ui.picture_badge("badge", &badges);
            }
        })
        .width(t.thumb_width)
        .height(t.thumb_height)
        .shrink(0.0)
        .align(Align::Center)
        .justify(Justify::Center)
        .corner(Corner::Radius(t.thumb_radius))
        .clip()
        .fill(ColorRole::Fill3)
        .overlay_host();
    drop(thumb);
}

/// The video area, its title and the controls.
fn player_column(ui: &mut Ui<ScreenMsg>, p: &Player, empty: bool) {
    let t = ui.theme().theme.controls.playlist.clone();
    ui.row("top", |ui| {
        ui.spacer();
        ui.round_button("pip", Icon::PictureInPicture, RoundSize::Small)
            .tooltip(tr("Picture in Picture"))
            .on_click(send(Msg::PictureInPicture));
        ui.round_button("close", Icon::Close, RoundSize::Small)
            .tooltip(tr("Close Playlist"))
            .on_click(send(Msg::Close));
    })
    .gap(t.gap / 2.0)
    .align(Align::Center);
    video_area(ui, p, empty);
    ui.column("info", |ui| {
        // The cleaned title on at most two lines, then "Season 1, Episode 11 - site".
        let name = MediaTitle::new(&p.title);
        let title = fit(ui, &name.title, TextRole::Title3, true, 2);
        ui.label(&title).text_role(TextRole::Title3).emphasized().shrink(1.0);
        let second = fit(ui, &name.secondary_with(&p.site), TextRole::Subheadline, false, 1);
        ui.label(&second).text_role(TextRole::Subheadline).secondary().shrink(1.0);
    })
    .min_width(0.0)
    .clip()
    .tooltip(&p.title);
    // The timeline.
    ui.row("timeline", |ui| {
        ui.label(&p.elapsed).text_role(TextRole::Caption1).secondary();
        let mut at = p.position;
        ui.media_slider("track", &mut at).track(t.track).height(t.track_row);
        if (at - p.position).abs() > f32::EPSILON {
            ui.send(send(Msg::Seek(at)));
        }
        ui.label(&p.remaining).text_role(TextRole::Caption1).secondary();
    })
    .height(t.track_row)
    .gap(t.gap)
    .align(Align::Center);
    // Shuffle, previous, play/pause, next, repeat.
    ui.row("transport", |ui| {
        ui.round_button("shuffle", Icon::Shuffle, RoundSize::Small)
            .on(p.shuffle)
            .tooltip(tr("Shuffle"))
            .on_click(send(Msg::Shuffle));
        ui.round_button("previous", Icon::Previous, RoundSize::Medium)
            .transport()
            .tooltip(tr("Previous"))
            .on_click(send(Msg::Previous));
        ui.round_button("play", if p.playing { Icon::Pause } else { Icon::Play }, RoundSize::Play)
            .transport()
            .filled()
            .tooltip(tr("Play or Pause"))
            .on_click(send(Msg::PlayPause));
        ui.round_button("next", Icon::Next, RoundSize::Medium)
            .transport()
            .tooltip(tr("Next"))
            .on_click(send(Msg::Next));
        let tip = match p.repeat {
            Repeat::One => tr("Repeat One"),
            _ => tr("Repeat"),
        };
        ui.round_button("repeat", Icon::Repeat, RoundSize::Small)
            .on(p.repeat != Repeat::Off)
            .tooltip(tip)
            .on_click(send(Msg::Repeat));
    })
    .gap(t.transport_gap)
    .align(Align::Center)
    .justify(Justify::Center);
    // Speed, volume, sleep timer, fullscreen.
    ui.row("bottom", |ui| {
        let r = ui.button("speed").label(&p.rate).tooltip(tr("Playback Speed")).response();
        if r.clicked() {
            ui.send(send(Msg::Speed(r.rect)));
        }
        let speaker = if p.muted || p.volume <= 0.0 { Icon::Muted } else { Icon::Volume };
        ui.round_button("mute", speaker, RoundSize::Small)
            .tooltip(if p.muted { tr("Unmute") } else { tr("Mute") })
            .on_click(send(Msg::Mute));
        let mut volume = p.volume;
        ui.media_slider("volume", &mut volume)
            .track(t.track)
            .height(t.track_row)
            .width(t.volume_width)
            .shrink(1.0);
        if (volume - p.volume).abs() > f32::EPSILON {
            ui.send(send(Msg::Volume(volume)));
        }
        ui.spacer();
        let r = ui
            .round_button("sleep", Icon::Moon, RoundSize::Small)
            .on(p.sleep)
            .tooltip(tr("Sleep Timer"))
            .response();
        if r.clicked() {
            ui.send(send(Msg::Sleep(r.rect)));
        }
        ui.round_button("fullscreen", Icon::Fullscreen, RoundSize::Small)
            .tooltip(tr("Fullscreen"))
            .on_click(send(Msg::Fullscreen));
    })
    .gap(t.gap / 2.0)
    .align(Align::Center);
}

/// The play button over the video area: opens the fullscreen player (and starts the video).
/// A grey disc on the empty black area, a dark one over a picture.
fn play_button(ui: &mut Ui<ScreenMsg>, over_picture: bool) {
    let button = ui.round_button("play", Icon::Play, RoundSize::Overlay).transport();
    let button = if over_picture { button.veil() } else { button.filled() };
    button.tooltip(tr("Play in Fullscreen")).on_click(send(Msg::Fullscreen));
}

/// Black, with the picture fitted into it, or a note; the loading ring and the play button over
/// it.
fn video_area(ui: &mut Ui<ScreenMsg>, p: &Player, empty: bool) {
    let t = ui.theme().theme.controls.playlist.clone();
    let area = ui.rect_of(Ui::<ScreenMsg>::key_for(VIDEO));
    let area = area.map_or([0.0, 0.0], |r| [r.w, r.h]);
    let video = ui
        .column("video", |ui| {
            match &p.video {
                Some(v) if area[0] > 1.0 => {
                    let [w, h] = fit_size(area, v.aspect);
                    // A picture that fills the area shares its rounded corners.
                    let fills = (area[0] - w).abs().max((area[1] - h).abs()) < 1.5;
                    let corner = if fills { Corner::Radius(t.video_radius) } else { Corner::Radius(0.0) };
                    ui.picture("picture", Some(v.image)).crop(v.uv).width(w).height(h).corner(corner);
                }
                _ => {
                    ui.column("note", |ui| {
                        if p.loading {
                            ui.spinner("loading");
                        } else if !empty && !p.open_page {
                            // Nothing shows yet: the button that plays it in the fullscreen player.
                            play_button(ui, false);
                        } else {
                            let size = t.note_glyph;
                            let n = ui.element("glyph").width(size).height(size).node();
                            let ink = ColorRole::SecondaryLabel.into();
                            ui.paint(
                                n,
                                PaintOp::Icon {
                                    icon: Icon::Playlist,
                                    weight: Weight::Regular,
                                    size,
                                    color: ink,
                                },
                            );
                        }
                        let note = match &p.note {
                            Some(note) => note.as_str(),
                            None if empty => tr("No Videos"),
                            None => tr("Choose a video"),
                        };
                        ui.label(note).secondary();
                        if p.open_page {
                            ui.row("failure", |ui| {
                                ui.button("open-page")
                                    .icon(Icon::Globe)
                                    .label(tr("Open Page"))
                                    .on_click(send(Msg::OpenPage));
                                ui.button("retry")
                                    .icon(Icon::Reload)
                                    .label(tr("Retry"))
                                    .on_click(send(Msg::Retry));
                            })
                            .gap(t.gap);
                        }
                    })
                    .gap(t.note_gap)
                    .align(Align::Center);
                }
            }
            if p.video.is_some() && p.loading {
                // Over the picture, in the middle (buffering).
                ui.column("ring", |ui| {
                    ui.spinner("loading");
                })
                .overlay()
                .align(Align::Center)
                .justify(Justify::Center);
            }
            if p.video.is_some() && !p.playing && !p.loading {
                ui.column("overlay", |ui| play_button(ui, true))
                    .overlay()
                    .align(Align::Center)
                    .justify(Justify::Center);
            }
        })
        .grow(1.0)
        .shrink(1.0)
        .min_height(t.video_min_height)
        .align(Align::Center)
        .justify(Justify::Center)
        .corner(Corner::Radius(t.video_radius))
        .clip()
        .over_media()
        .overlay_host()
        .node();
    ui.paint(video, PaintOp::Fill { color: Ink::Rgba(BLACK), inset: 0.0 });
}

/// The video area's ground in every appearance.
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

impl Browser {
    /// The search field after a kit frame; the video area's size for the view playing in it;
    /// a row to scroll into view.
    pub(super) fn playlist_page_after_kit(&mut self, s: &State) {
        if s.page.is_none() {
            return;
        }
        if s.search != self.playlist_ui.query {
            self.playlist_ui.query = s.search.clone();
            self.playlist.dirty = true;
        }
        let ui = self.kit.ui_ref();
        if let Some(r) = ui.rect_of(Ui::<ScreenMsg>::key_for(VIDEO)) {
            self.playlist_ui.video_area = glam::Vec2::new(r.w, r.h);
        }
        if let Some(id) = self.playlist_ui.reveal.take() {
            self.playlist_reveal(id);
        }
    }

    /// Scrolls the list so the row of `id` is in view.
    fn playlist_reveal(&mut self, id: i64) {
        let Some(i) = self.playlist_ui.rows.iter().position(|r| r.id == id) else { return };
        let row_h = self.config.controls.playlist.row_height;
        let key = Ui::<ScreenMsg>::key_for(&scroll_path(self.playlist_ui.epoch));
        let ui = self.kit.ui_ref();
        let Some(port) = ui.rect_of(key) else { return };
        let scroll = scroll_offset_of(ui, key);
        let top = i as f32 * row_h;
        let max = (self.playlist_ui.rows.len() as f32 * row_h - port.h).max(0.0);
        let offset = if top < scroll {
            top
        } else if top + row_h > scroll + port.h {
            top + row_h - port.h
        } else {
            return;
        };
        if let Some(state) = self.kit.ui().state_mut(key) {
            state.value.set(offset.clamp(0.0, max));
            self.kit.invalidate();
        }
    }

    pub(super) fn playlist_page_message(&mut self, msg: Msg) {
        self.playlist_action(msg);
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }

    /// Registers the thumbnails and the video's picture the page shows with the kit (and
    /// drops the ones it no longer shows).
    pub(super) fn sync_playlist_images(&mut self) {
        let mut wanted: std::collections::HashSet<u64> = std::collections::HashSet::new();
        if self.playlist_ui.open {
            let images: Vec<(u64, wgpu::TextureView)> = self
                .playlist_ui
                .rows
                .iter()
                .filter_map(|r| r.thumb.as_ref())
                .map(|(view, _)| (thumb_image_id(view), view.clone()))
                .chain(self.playlist_ui.video_texture.iter().map(|(id, view)| (*id, view.clone())))
                .collect();
            for (id, view) in images {
                if !self.playlist_ui.images.contains(&id) {
                    self.kit.set_image(id, view, false);
                }
                wanted.insert(id);
            }
            // Site icons for rows without a thumbnail (shared with the other screens).
            let urls: Vec<String> = self
                .playlist_ui
                .rows
                .iter()
                .filter(|r| r.thumb.is_none())
                .map(|r| r.site_url.clone())
                .collect();
            for url in urls {
                let id = super::favicon_image_id(&url);
                if self.kit_images.1.contains(&id) {
                    continue;
                }
                if let Some((texture, _)) = self.favicons.get(&url) {
                    self.kit.set_image(id, texture, false);
                    self.kit_images.1.insert(id);
                }
            }
        }
        for id in std::mem::take(&mut self.playlist_ui.images) {
            if !wanted.contains(&id) {
                self.kit.remove_image(id);
            }
        }
        self.playlist_ui.images = wanted;
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};
    use axion_kit::{FrameInfo, KitTheme};

    use super::*;

    fn window() -> WindowView {
        WindowView {
            size: glam::Vec2::new(1200.0, 800.0),
            fullscreen: false,
            button_colors: axion_kit::controls::window_buttons::WindowButtonColors::from_config(
                &Config::default().window,
            ),
        }
    }

    fn rows(n: usize) -> Vec<Row> {
        (0..n)
            .map(|i| Row {
                id: i as i64 + 1,
                index: i,
                title: format!("Video {i}"),
                detail: "12:05".into(),
                thumb: None,
                favicon: None,
                downloaded: i == 0,
                watched: false,
                playing: i == 1,
                selected: false,
                progress: None,
            })
            .collect()
    }

    fn page(editing: bool, n: usize) -> State {
        State {
            page: Some((Rect::new(0.0, 0.0, 1200.0, 800.0), 0.0)),
            name: "Playlist".into(),
            summary: "3 videos".into(),
            editing,
            shown: n,
            total: n,
            rows: rows(n),
            player: Player { title: "Video 1".into(), rate: "1×".into(), ..Player::default() },
            ..State::default()
        }
    }

    fn run(ui: &mut Ui<ScreenMsg>, s: &mut State, time: f32) -> Vec<ScreenMsg> {
        let w = window();
        ui.frame(FrameInfo { viewport: [1200.0, 800.0], scale: 1.0, time }, |ui| view(ui, s, &w));
        ui.drain_messages().collect()
    }

    #[test]
    fn the_page_is_flat_and_rows_play() {
        for scheme in [Scheme::Light, Scheme::Dark] {
            let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&Config::default(), scheme));
            let mut s = page(false, 3);
            run(&mut ui, &mut s, 0.0);
            run(&mut ui, &mut s, 0.1);
            assert!(ui.draw_list().layers().iter().all(|l| l.glass.shapes.is_empty()), "no glass");
            let path = format!("{}/viewport/content/rows/row-2", scroll_path(0));
            let row = ui.rect_of(Ui::<ScreenMsg>::key_for(&path)).expect("row");
            ui.push_input(axion_kit::InputEvent::PointerMoved([row.x + row.w / 2.0, row.y + row.h / 2.0]));
            ui.push_input(axion_kit::InputEvent::PointerButton {
                button: axion_kit::PointerButton::Primary,
                pressed: true,
            });
            let mut sent = run(&mut ui, &mut s, 0.2);
            ui.push_input(axion_kit::InputEvent::PointerButton {
                button: axion_kit::PointerButton::Primary,
                pressed: false,
            });
            sent.extend(run(&mut ui, &mut s, 0.3));
            let hit = ui.hit_test([row.x + row.w / 2.0, row.y + row.h / 2.0]).and_then(|k| ui.key_path(k));
            assert!(sent.contains(&send(Msg::Row(2))), "{sent:?} hit {hit:?} row {row:?}");
            assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(VIDEO)).is_some());
        }
    }

    #[test]
    fn edit_mode_has_checkboxes_and_an_empty_list_says_so() {
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
        let mut s = page(true, 3);
        run(&mut ui, &mut s, 0.0);
        let check = format!("{}/viewport/content/rows/row-1/check", scroll_path(0));
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(&check)).is_some(), "checkbox");
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for("playlist-page/list/edit-bar")).is_some());
        let mut s = page(false, 0);
        run(&mut ui, &mut s, 0.1);
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for("playlist-page/list/empty")).is_some());
    }
}

//! The start page (`axion://home/`) on the kit, in the page's place: the clock and the greeting as
//! plain text over the wallpaper, the search field (with the engine picker at its start), the
//! top site tiles, the Shields pill at the bottom and the gear button as glass. The gear opens a
//! popover with the page's switches, the clock format, the background thumbnails (a click picks
//! one, the X on a hovered one deletes it, "+" opens the system's file chooser), dim and blur.
//!
//! The wallpaper (or the plain ground) and its dim are drawn by the browser under the kit (see
//! `browser/start.rs`), so the glass refracts the picture. Text that lies on the picture itself
//! takes the light colours of media ([`axion_kit::Builder::over_media`]); content on glass takes
//! its glass's face. Private tabs get the dark ground, the search field and a card about private
//! browsing.

use std::hash::{DefaultHasher, Hash, Hasher};

use axion_compositor::Rect as Frame;
use axion_config::ClockFormat;
use axion_i18n::{tr, tr_fmt};
use axion_kit::controls::common::interaction;
use axion_kit::{
    Align, ColorRole, ControlSize, Corner, Icon, Ink, Justify, KeyId, Level, PaintOp, Sense, Shine,
    TextAlign, TextRole, Ui, Weight, rgba,
};
use axion_ui::taffy;
use glam::Vec2;

use super::start_widgets::{self, NoteEdit};
use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::home::{self, Kind, StartModel, Widget as HomeWidget};

/// Key paths the browser looks up.
pub(crate) const ROOT: &str = "start";
pub(crate) const SEARCH: &str = "start/main/search";
pub(crate) const ENGINE: &str = "start/main/search/engine";
pub(crate) const SITES: &str = "start/main/lists/sites";
#[cfg(test)]
pub(crate) const GEAR: &str = "start-gear/gear";
pub(crate) const PANEL: &str = "start-gear/panel";
const EDITOR: &str = "start-editor";

/// What the page sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// The engine button: the engine menu.
    Engine,
    /// Return in the search field (the text is the state's `query`).
    Search,
    /// The microphone button of the search field.
    Voice,
    /// A tile: open its site (`true`: in a background tab).
    Open(usize, bool),
    /// A right click on a tile (where, pt).
    TileMenu(usize, Vec2),
    /// The same for a bookmark tile (`true`: in a background tab).
    BookmarkOpen(usize, bool),
    BookmarkMenu(usize, Vec2),
    BookmarkEdit(usize),
    BookmarkRemove(usize),
    Pin(usize),
    Edit(usize),
    Remove(usize),
    AddSite,
    /// A page dot.
    Page(usize),
    /// A switch of the gear's popover.
    Widget(HomeWidget, bool),
    Format(ClockFormat),
    Restore,
    MoreSettings,
    /// "+" among the backgrounds: the system's file chooser.
    ChooseBackground,
    /// A thumbnail (`None`: the plain ground).
    SelectBackground(Option<usize>),
    /// The "random landscape" cell.
    SelectRandom,
    /// The X on a hovered thumbnail.
    RemoveBackground(usize),
    Dim(f32),
    Blur(f32),
    EditorSave,
    EditorCancel,
    /// Return in line N of the note.
    NoteEnter(usize),
    /// The note's Clear.
    NoteClear,
    /// A suggestion under the city field was clicked.
    CityPick(usize),
    /// Return in the city field.
    CitySubmit,
    /// The weather card's "Choose City…": the gear's popover opens.
    OpenPanel,
}

/// A registered picture and its size (px).
pub(crate) type Picture = Option<(u64, [f32; 2])>;

/// The Add / Edit Site dialog.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Editor {
    /// The site's address before the edit (empty: a new site).
    pub old: String,
    /// It edits a bookmark (not a top site).
    pub bookmark: bool,
    pub name: String,
    pub url: String,
}

/// What the page shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The page's place (pt); `None`: not shown.
    pub area: Option<Frame>,
    pub model: Option<StartModel>,
    /// The clock's digits and AM/PM mark.
    pub clock: (String, Option<String>),
    pub greeting: String,
    /// Text on the page lies on a picture (a wallpaper, or the dark private ground): it takes
    /// the light colours.
    pub over_picture: bool,
    /// The search field's text (the view edits it; the browser takes it back).
    pub query: String,
    /// The search field's microphone button: `Some(listening)`.
    pub voice: Option<bool>,
    /// The top sites' page.
    pub page: usize,
    /// The gear's popover (the view closes it on Esc or a click outside).
    pub panel: bool,
    pub editor: Option<Editor>,
    /// Each tile's site icon, and each bookmark tile's.
    pub tile_icons: Vec<Picture>,
    pub bookmark_icons: Vec<Picture>,
    pub engine_icon: Picture,
    /// Each background's thumbnail.
    pub thumbs: Vec<Picture>,
    /// The colour of the plain ground (the "no picture" thumbnail).
    pub ground: [f32; 4],
    /// The Notes card's text (the view edits it).
    pub note: NoteEdit,
    /// What the Weather pill shows (`None`: the widget is off).
    pub weather: Option<crate::home::weather::View>,
    /// The weather card stays open after a click on the pill.
    pub weather_pinned: bool,
    /// The city field of the gear's popover: its text (the view edits it) and the suggestions.
    pub city: crate::home::city::CityView,
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Start(msg)
}

fn image_id(kind: &str, name: &str) -> u64 {
    let mut h = DefaultHasher::new();
    kind.hash(&mut h);
    name.hash(&mut h);
    h.finish()
}

/// The kit image of a tile's site icon.
pub(crate) fn tile_image(url: &str) -> u64 {
    image_id("start-tile", url)
}

/// The kit image of a search engine's icon.
pub(crate) fn engine_image(host: &str) -> u64 {
    image_id("start-engine", host)
}

/// The kit image of a background's thumbnail.
pub(crate) fn thumb_image(name: &str) -> u64 {
    image_id("start-thumb", name)
}

/// Where a thumbnail's picture lies in its cell: inset by the ring and its gap on every side, its
/// corner concentric with the ring's (so the picture is clipped to the selection's shape).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ThumbGeometry {
    pub inset: f32,
    pub radius: f32,
}

pub(crate) fn thumb_geometry(t: &axion_config::StartPage) -> ThumbGeometry {
    let inset = (t.thumb_ring + t.thumb_ring_gap).max(0.0);
    ThumbGeometry { inset, radius: (t.thumb_radius - inset).max(0.0) }
}

/// What a thumbnail stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ThumbKind {
    /// The plain ground (no picture): cannot be deleted.
    Plain,
    /// An added picture.
    Picture,
    /// One of the built-in landscapes: cannot be deleted.
    Landscape,
}

/// Whether a thumbnail shows its delete X: added pictures only, while hovered.
pub(crate) fn delete_visible(kind: ThumbKind, hovered: bool) -> bool {
    kind == ThumbKind::Picture && hovered
}

/// The size of an icon of `pixels` shown inside a `side` square without distortion: the longer
/// edge is `side`.
fn contain(side: f32, pixels: [f32; 2]) -> [f32; 2] {
    let (w, h) = (pixels[0].max(1.0), pixels[1].max(1.0));
    let scale = side / w.max(h);
    [(w * scale).round().max(1.0), (h * scale).round().max(1.0)]
}

/// Text in a colour of its own (the Shields numbers): measured, then painted.
fn ink_text(
    ui: &mut Ui<ScreenMsg>,
    key: &'static str,
    text: &str,
    role: TextRole,
    emphasized: bool,
    ink: Ink,
) {
    let [w, h] = ui.measure_text(text, role, emphasized, None);
    let (start, end) = ui.push_text(text);
    let mut e = ui.element(key).width(w.ceil()).height(h.ceil()).shrink(0.0);
    let n = e.node();
    e.ui().paint(n, PaintOp::Text { start, end, role, emphasized, color: ink, align: TextAlign::Start });
}

/// A glyph `size` pt square in `ink`.
fn glyph(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, weight: Weight, size: f32, ink: Ink) {
    let mut e = ui.element(key).width(size).height(size).shrink(0.0);
    let n = e.node();
    e.ui().paint(n, PaintOp::Icon { icon, weight, size, color: ink });
}

/// Whether the widget at `key` was hovered last frame.
fn hovered(ui: &Ui<ScreenMsg>, key: KeyId) -> bool {
    ui.state(key).is_some_and(|s| s.is_hovered())
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    let (Some(area), Some(model)) = (s.area, s.model.clone()) else { return };
    let t = ui.theme().theme.controls.start_page.clone();
    let top = ((area.origin.y + area.size.y) * t.top_share).max(t.top_min);
    let over = s.over_picture;
    // In a wide window the widgets stand in a column at the right; the page's own content
    // centres in what is left. Narrower, they wrap below the lists.
    let wide = start_widgets::any(&model) && start_widgets::is_wide(area.size.x, model.wide_width);
    let main_area = if wide {
        let taken = t.widget_width + t.widget_gap + t.side_margin;
        Frame::new(area.origin.x, area.origin.y, (area.size.x - taken).max(1.0), area.size.y)
    } else {
        area
    };
    let (area_all, area) = (area, main_area);
    let root = ui.column(ROOT, |ui| {
        ui.column("main", |ui| {
            if model.clock_show || model.greeting_show {
                clock_block(ui, s, &model, &t, over);
            }
            if model.private {
                private_card(ui, &t, area);
            }
            if model.search.show {
                search_field(ui, s, &model, &t, area);
            }
            if model.sites.show || (model.bookmarks.show && !model.bookmarks.bookmarks.is_empty()) {
                ui.column("lists", |ui| {
                    if model.sites.show {
                        sites(ui, s, &model, &t, area, over);
                    }
                    if model.bookmarks.show && !model.bookmarks.bookmarks.is_empty() {
                        bookmarks(ui, s, &model, &t, area, over);
                    }
                })
                .gap(t.block_gap)
                .align(Align::Center);
            }
            if !wide && start_widgets::any(&model) {
                let width = (area.size.x - 2.0 * t.side_margin).max(1.0);
                start_widgets::cards(ui, s, &model, &t, width, false);
            }
        })
        .align(Align::Center)
        .gap(t.gap)
        .shrink(0.0)
        .fill_width();
    });
    let mut root = root
        .at([area.origin.x, area.origin.y])
        .width(area.size.x)
        .height(area.size.y)
        .padding_x(t.side_margin)
        .align(Align::Center)
        .clip()
        .sense(Sense::CLICK);
    // The content starts a share of the window's height down.
    let n = root.node();
    root.ui().style_mut(n).padding.top = taffy::LengthPercentage::length(top);
    drop(root);
    if wide {
        let [x, y] = start_widgets::column_origin(area_all, top, &t);
        ui.column("widgets-column", |ui| start_widgets::cards(ui, s, &model, &t, t.widget_width, true))
            .at([x, y])
            .width(t.widget_width);
    }
    let area = area_all;
    if model.stats.show {
        stats(ui, &model, &t, area, false);
    }
    if !model.private {
        gear(ui, s, &model, &t, area);
        if model.weather.show {
            let gear = ui.theme().size(ControlSize::ExtraLarge).height;
            start_widgets::weather(ui, s, &model, &t, area, gear);
        }
    }
    editor(ui, s);
}

/// A plain box filled with `ink`.
fn plate(ui: &mut Ui<ScreenMsg>, key: &'static str, size: [f32; 2], corner: Corner, ink: Ink) {
    let mut e = ui.element(key).width(size[0]).height(size[1]).shrink(0.0).corner(corner);
    let n = e.node();
    e.ui().paint(n, PaintOp::Fill { color: ink, inset: 0.0 });
}

/// The clock and the greeting, plain text on the page.
fn clock_block(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    model: &StartModel,
    t: &axion_config::StartPage,
    over: bool,
) {
    ui.column("clock", |ui| {
        if model.clock_show {
            ui.row("time", |ui| {
                let time = s.clock.0.as_str();
                let digits = ui.label(time).text_role(TextRole::Clock);
                if over {
                    digits.over_media();
                } else {
                    drop(digits);
                }
                if let Some(mark) = &s.clock.1 {
                    let mark = ui.label(mark).text_role(TextRole::Title2).secondary();
                    if over {
                        mark.over_media();
                    } else {
                        drop(mark);
                    }
                }
            })
            .gap(t.ampm_gap)
            .align(Align::Center);
        }
        if model.greeting_show && !s.greeting.is_empty() {
            let g =
                ui.label(&s.greeting).text_role(TextRole::Title1).emphasized().align_text(TextAlign::Center);
            if over {
                g.over_media();
            } else {
                drop(g);
            }
        }
    })
    .gap(t.clock_gap)
    .align(Align::Center);
}

/// The private tab's card: what private browsing keeps and what not.
fn private_card(ui: &mut Ui<ScreenMsg>, t: &axion_config::StartPage, area: Frame) {
    let width = t.private_width.min(area.size.x - 2.0 * t.side_margin).max(1.0);
    let text_width = (width - 2.0 * t.private_padding).max(1.0);
    ui.column("private", |ui| {
        ui.row("title", |ui| {
            glyph(ui, "glyph", Icon::EyeOff, Weight::Regular, t.private_glyph, ColorRole::Label.into());
            ui.label(tr("Private Browsing")).text_role(TextRole::Title2).emphasized();
        })
        .gap(t.ampm_gap)
        .align(Align::Center);
        ui.label(tr(
            "Axion doesn't remember the pages you visit in private tabs, your searches or what you type into forms. Their cookies and site data are gone when the private tabs close. Downloads and bookmarks you save are kept.",
        ))
        .text_role(TextRole::Callout)
        .secondary()
        .width(text_width);
    })
    .width(width)
    .padding(t.private_padding)
    .gap(t.ampm_gap)
    .corner(Corner::Radius(t.private_radius))
    .glass(Level::CHROME)
.glass_appearance();
}

/// The search field: a glass capsule with the engine button at its start.
fn search_field(
    ui: &mut Ui<ScreenMsg>,
    s: &mut State,
    model: &StartModel,
    t: &axion_config::StartPage,
    area: Frame,
) {
    let width = t.search_width.min(area.size.x - 2.0 * t.side_margin).max(1.0);
    let name = model.search.engine_name().unwrap_or_else(|| tr("your search engine").to_owned());
    let placeholder = tr_fmt!("Search with {engine} or enter website", engine = name);
    let engine_icon = s.engine_icon;
    let host = model.search.icon_host().to_owned();
    let s_voice = s.voice;
    let field = ui.search_field("search", &mut s.query).glass_capsule(t.search_height);
    // Private tabs get the same field as normal ones (the card above says what the page is).
    let field =
        field.glass_appearance().no_magnifier().placeholder(&placeholder).on_submit(send(Msg::Search));
    let field = match s_voice {
        Some(listening) => {
            let tip = if listening { tr("Stop Voice Search") } else { tr("Search by Voice") };
            field.voice(listening, tip, send(Msg::Voice))
        }
        None => field,
    };
    field.width(width).children(|ui| {
        ui.row("engine", |ui| {
            match engine_icon {
                Some((id, size)) => {
                    let [w, h] = contain(t.engine_icon, size);
                    ui.picture("icon", Some(id)).width(w).height(h).corner(Corner::Radius(t.engine_radius));
                }
                None => monogram(ui, &host, t.engine_icon, t.engine_radius, TextRole::Callout),
            }
            glyph(
                ui,
                "chevron",
                Icon::ChevronDown,
                Weight::Bold,
                t.chevron,
                ColorRole::SecondaryLabel.into(),
            );
        })
        .height(t.search_height - 2.0 * t.engine_padding)
        .padding_x(t.engine_padding)
        .gap(t.engine_padding)
        .align(Align::Center)
        .capsule()
        .shrink(0.0)
        .sense(Sense::CLICK | Sense::FOCUS)
        .shine(Shine::Container)
        .tooltip(tr("Search engine"))
        .on_click(send(Msg::Engine));
    });
}

/// A site's letter on a plate of its colour.
fn monogram(ui: &mut Ui<ScreenMsg>, host: &str, side: f32, radius: f32, role: TextRole) {
    let color = rgba(home::monogram_color(host));
    let letter = home::monogram(host);
    let mut b = ui
        .row("letter", |ui| {
            ink_text(ui, "glyph", &letter, role, true, Ink::Rgba([1.0, 1.0, 1.0, 1.0]));
        })
        .width(side)
        .height(side)
        .shrink(0.0)
        .corner(Corner::Radius(radius))
        .align(Align::Center)
        .justify(Justify::Center);
    let n = b.node();
    b.ui().paint(n, PaintOp::Fill { color: Ink::Rgba(color), inset: 0.0 });
}

/// The top sites: the page of tiles that fits, and dots when there are more pages.
fn sites(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    model: &StartModel,
    t: &axion_config::StartPage,
    area: Frame,
    over: bool,
) {
    let width = t.sites_width.min(area.size.x - 2.0 * t.side_margin).max(1.0);
    let layout = SitesLayout::new(model, t, width);
    let page = s.page.min(layout.pages - 1);
    let first = page * layout.per_page;
    let last = (first + layout.per_page).min(layout.items);
    let sites = &model.sites.sites;
    ui.column("sites", |ui| {
        caption(ui, tr("Top Sites"), t, over, t.tile_gap_y, layout.tile_width);
        ui.column("grid", |ui| {
            for (r, row) in (first..last).collect::<Vec<_>>().chunks(layout.columns).enumerate() {
                ui.row(("row", r), |ui| {
                    for &i in row {
                        match sites.get(i) {
                            Some(site) => {
                                let icon = s.tile_icons.get(i).copied().flatten();
                                tile(ui, Group::Sites, i, site, icon, t, layout.tile_width, over);
                            }
                            None => add_tile(ui, t, layout.tile_width, over),
                        }
                    }
                })
                .gap(t.tile_gap_x);
            }
        })
        .gap(t.tile_gap_y)
        .align(Align::Start);
        if layout.pages > 1 {
            ui.row("dots", |ui| {
                for p in 0..layout.pages {
                    let on = p == page;
                    let w = if on { t.dot_wide } else { t.dot };
                    let ink = if on {
                        Ink::from(ColorRole::Accent)
                    } else if over {
                        Ink::Rgba([1.0, 1.0, 1.0, 0.45])
                    } else {
                        Ink::Role(ColorRole::SecondaryLabel, 0.45)
                    };
                    let tip = tr_fmt!("Page {n}", n = p + 1);
                    ui.row(("dot", p), |ui| plate(ui, "dot", [w, t.dot], Corner::Capsule, ink))
                        .width(w + t.dot_gap)
                        .height(t.dot_hit)
                        .align(Align::Center)
                        .justify(Justify::Center)
                        .sense(Sense::CLICK)
                        .tooltip(&tip)
                        .on_click(send(Msg::Page(p)));
                }
            })
            .align(Align::Center);
        }
    })
    .width(layout.grid_width)
    .gap(t.tile_gap_y)
    .align(Align::Center);
}

/// A small caption over a row of tiles, at the row's left edge. `column_gap` is the gap its
/// column puts under it (the caption's distance to the tiles is `caption_gap` regardless).
fn caption(
    ui: &mut Ui<ScreenMsg>,
    text: &str,
    t: &axion_config::StartPage,
    over: bool,
    column_gap: f32,
    tile_width: f32,
) {
    let ink = if over {
        Ink::Rgba([1.0, 1.0, 1.0, t.caption_opacity])
    } else {
        Ink::from(ColorRole::SecondaryLabel)
    };
    let mut row = ui
        .row("caption", |ui| ink_text(ui, "text", text, TextRole::Body, true, ink))
        .fill_width()
        // In line with the first face, not the first cell.
        .padding_x(0.5 * (tile_width - t.face).max(0.0))
        .justify(Justify::Start);
    let n = row.node();
    row.ui().style_mut(n).margin.bottom = taffy::LengthPercentageAuto::length(t.caption_gap - column_gap);
}

/// The bookmark tiles under the top sites: the same tiles in rows that wrap (no pages).
fn bookmarks(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    model: &StartModel,
    t: &axion_config::StartPage,
    area: Frame,
    over: bool,
) {
    let width = t.sites_width.min(area.size.x - 2.0 * t.side_margin).max(1.0);
    let layout = BookmarksLayout::new(model, t, width);
    let marks = &model.bookmarks.bookmarks;
    ui.column("bookmarks", |ui| {
        caption(ui, tr("Bookmarks"), t, over, 0.0, layout.tile_width);
        ui.column("grid", |ui| {
            for (r, row) in (0..marks.len()).collect::<Vec<_>>().chunks(layout.columns).enumerate() {
                ui.row(("row", r), |ui| {
                    for &i in row {
                        let icon = s.bookmark_icons.get(i).copied().flatten();
                        tile(ui, Group::Bookmarks, i, &marks[i], icon, t, layout.tile_width, over);
                    }
                })
                .gap(t.tile_gap_x);
            }
        })
        .gap(t.tile_gap_y)
        .align(Align::Start);
    })
    .width(layout.grid_width)
    .align(Align::Center);
}

/// How the bookmark tiles are laid out in `width`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BookmarksLayout {
    pub columns: usize,
    pub rows: usize,
    pub tile_width: f32,
    pub grid_width: f32,
}

impl BookmarksLayout {
    pub(crate) fn new(model: &StartModel, t: &axion_config::StartPage, width: f32) -> Self {
        let n = model.bookmarks.bookmarks.len().max(1);
        let fit = home::columns_for(width, t.column_estimate, model.sites.columns) as usize;
        let columns = fit.clamp(1, n);
        let gaps = (columns as f32 - 1.0) * t.tile_gap_x;
        let tile_width = t.tile_width.min((width - gaps) / columns as f32).max(t.face);
        Self {
            columns,
            rows: n.div_ceil(columns),
            tile_width,
            grid_width: columns as f32 * tile_width + gaps,
        }
    }
}

/// Which row of tiles a tile belongs to: the top sites (pin, edit, remove) or the bookmarks
/// (edit, remove).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Sites,
    Bookmarks,
}

/// How the top sites are laid out in `width`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SitesLayout {
    pub columns: usize,
    pub per_page: usize,
    /// Sites plus the Add Site tile.
    pub items: usize,
    pub pages: usize,
    pub tile_width: f32,
    pub grid_width: f32,
}

impl SitesLayout {
    pub(crate) fn new(model: &StartModel, t: &axion_config::StartPage, width: f32) -> Self {
        let sites = model.sites.sites.len();
        let with_add = sites < model.sites.count as usize;
        let items = sites + usize::from(with_add);
        let mut columns = home::columns_for(width, t.column_estimate, model.sites.columns) as usize;
        let per_page = (columns * model.sites.rows.max(1) as usize).max(1);
        let pages = home::page_count(items, per_page);
        // A single page with fewer tiles than columns is as wide as its tiles (centred).
        if pages == 1 {
            columns = items.clamp(1, columns);
        }
        let gaps = (columns as f32 - 1.0) * t.tile_gap_x;
        let tile_width = t.tile_width.min((width - gaps) / columns as f32).max(t.face);
        let grid_width = columns as f32 * tile_width + gaps;
        Self { columns, per_page, items, pages, tile_width, grid_width }
    }
}

/// A site's tile: its glass face with the icon, the name under it, and (hovered or focused) the
/// pin, edit and remove buttons above it.
#[allow(clippy::too_many_arguments)]
fn tile(
    ui: &mut Ui<ScreenMsg>,
    group: Group,
    i: usize,
    site: &home::Site,
    icon: Picture,
    t: &axion_config::StartPage,
    width: f32,
    over: bool,
) {
    let key = ui.parent_key().child(&("tile", i as u64));
    let face_key = key.child(&"face");
    let actions = key.child(&"actions");
    let show = hovered(ui, key)
        || hovered(ui, face_key)
        || ["pin", "edit", "remove"].iter().any(|b| hovered(ui, actions.child(b)))
        || ui.focused() == Some(face_key);
    let name = if site.title.is_empty() {
        site.host.trim_start_matches("www.").to_owned()
    } else {
        site.title.clone()
    };
    let mut response = None;
    ui.column(("tile", i as u64), |ui| {
        ui.row("actions", |ui| {
            if !show {
                return;
            }
            let pin = if site.pinned { tr("Unpin") } else { tr("Pin") };
            let buttons = match group {
                Group::Sites => vec![
                    ("pin", Icon::Pin, pin, Msg::Pin(i)),
                    ("edit", Icon::Pencil, tr("Edit"), Msg::Edit(i)),
                    ("remove", Icon::X, tr("Remove"), Msg::Remove(i)),
                ],
                Group::Bookmarks => vec![
                    ("edit", Icon::Pencil, tr("Edit"), Msg::BookmarkEdit(i)),
                    ("remove", Icon::X, tr("Remove"), Msg::BookmarkRemove(i)),
                ],
            };
            for (b, glyph_icon, tip, msg) in buttons {
                mini_button(ui, b, glyph_icon, tip, msg, t);
            }
        })
        .height(t.mini)
        .shrink(0.0)
        .gap(t.mini_gap)
        .justify(Justify::Center);
        let face = ui
            .element("face")
            .width(t.face)
            .height(t.face)
            .shrink(0.0)
            .corner(Corner::Radius(t.face_radius))
            .glass(Level::CHROME)
            .glass_appearance()
            .shine(Shine::Own)
            .bounce()
            .sense(Sense::CLICK | Sense::FOCUS)
            .align(Align::Center)
            .justify(Justify::Center)
            .tooltip(&tile_tip(site))
            .children(|ui| match icon {
                Some((id, size)) => {
                    let [w, h] = contain(t.icon, size);
                    ui.picture("icon", Some(id)).width(w).height(h).corner(Corner::Radius(t.icon_radius));
                }
                None => monogram(ui, &site.host, t.icon, t.icon_radius, TextRole::Title1),
            });
        response = Some(face.response());
        if site.pinned && group == Group::Sites {
            let mut dot = ui.element("pinned").width(t.pin_dot).height(t.pin_dot).circle();
            let n = dot.node();
            dot.ui().paint(n, PaintOp::Fill { color: ColorRole::Accent.into(), inset: 0.0 });
            let st = dot.ui().style_mut(n);
            st.position = taffy::Position::Absolute;
            st.inset.left = taffy::LengthPercentageAuto::length(0.5 * (width - t.face) - 1.5 * t.pin_dot);
            st.inset.top = taffy::LengthPercentageAuto::length(t.mini + t.mini_gap);
        }
        let label =
            ui.label(&name).text_role(TextRole::Callout).align_text(TextAlign::Center).width(width).clip();
        if over {
            label.over_media();
        } else {
            drop(label);
        }
    })
    .width(width)
    .height(t.tile_height)
    .shrink(0.0)
    .gap(t.label_gap)
    .align(Align::Center)
    .sense(Sense::HOVER);
    let Some(r) = response else { return };
    let open = |background| match group {
        Group::Sites => Msg::Open(i, background),
        Group::Bookmarks => Msg::BookmarkOpen(i, background),
    };
    if r.clicked() {
        let background = ui.modifiers().ctrl;
        ui.send(send(open(background)));
    }
    if r.middle_click().is_some() {
        ui.send(send(open(true)));
    }
    if let Some([x, y]) = r.context_click() {
        let at = Vec2::new(x, y);
        ui.send(send(match group {
            Group::Sites => Msg::TileMenu(i, at),
            Group::Bookmarks => Msg::BookmarkMenu(i, at),
        }));
    }
}

/// "Title · host" for a tile's tooltip.
fn tile_tip(site: &home::Site) -> String {
    let host = site.host.trim_start_matches("www.");
    if site.title.is_empty() || site.title == site.host || site.title == host {
        host.to_owned()
    } else {
        format!("{} \u{b7} {host}", site.title)
    }
}

/// A small dark translucent circle with a white glyph (a tile's hover buttons).
fn mini_button(
    ui: &mut Ui<ScreenMsg>,
    key: &'static str,
    icon: Icon,
    tip: &str,
    msg: Msg,
    t: &axion_config::StartPage,
) {
    let mut b = ui.element(key).width(t.mini).height(t.mini).circle().shrink(0.0).sense(Sense::CLICK);
    let n = b.node();
    let look = interaction(b.ui(), n);
    let opacity = (t.mini_opacity + 0.25 * look.hover + 0.15 * look.press.clamp(0.0, 1.0)).min(1.0);
    b.ui().paint(n, PaintOp::Fill { color: Ink::Rgba([0.0, 0.0, 0.0, opacity]), inset: 0.0 });
    b.ui().paint(
        n,
        PaintOp::Icon {
            icon,
            weight: Weight::Bold,
            size: t.mini_glyph,
            color: Ink::Rgba([1.0, 1.0, 1.0, 0.95]),
        },
    );
    drop(b.tooltip(tip).on_click(send(msg)));
}

/// The Add Site tile: a glass face with a plus.
fn add_tile(ui: &mut Ui<ScreenMsg>, t: &axion_config::StartPage, width: f32, over: bool) {
    ui.column("add", |ui| {
        ui.element("actions").height(t.mini).shrink(0.0);
        ui.element("face")
            .width(t.face)
            .height(t.face)
            .shrink(0.0)
            .corner(Corner::Radius(t.face_radius))
            .glass(Level::CHROME)
            .glass_appearance()
            .shine(Shine::Own)
            .bounce()
            .sense(Sense::CLICK | Sense::FOCUS)
            .align(Align::Center)
            .justify(Justify::Center)
            .tooltip(tr("Add Site"))
            .on_click(send(Msg::AddSite))
            .children(|ui| {
                glyph(
                    ui,
                    "plus",
                    Icon::Plus,
                    Weight::Regular,
                    t.thumb_glyph * 1.5,
                    ColorRole::SecondaryLabel.into(),
                );
            });
        let label =
            ui.label(tr("Add Site")).text_role(TextRole::Callout).secondary().align_text(TextAlign::Center);
        if over {
            label.over_media();
        } else {
            drop(label);
        }
    })
    .width(width)
    .height(t.tile_height)
    .shrink(0.0)
    .gap(t.label_gap)
    .align(Align::Center);
}

/// The Shields pill at the bottom: trackers and ads blocked (orange), bandwidth saved (blue),
/// time saved (white; grey on light glass); numbers semibold, labels secondary. It hides while the
/// content above reaches into it.
/// The Shields pill at the bottom; `hide` when stacked widgets fill the page down to it.
fn stats(ui: &mut Ui<ScreenMsg>, model: &StartModel, t: &axion_config::StartPage, area: Frame, hide: bool) {
    let top = area.origin.y + area.size.y - t.stats_bottom - t.stats_height;
    let main = ui.rect_of(Ui::<ScreenMsg>::key_for("start/main"));
    if hide || main.is_some_and(|m| m.y + m.h > top - t.stats_clearance) {
        return;
    }
    let tag = axion_i18n::language().tag().to_owned();
    let light = ui.theme().theme.scheme != axion_config::Scheme::Dark;
    let pick = |light_ink, dark_ink| Ink::Rgba(rgba(if light { light_ink } else { dark_ink }));
    let numbers = [
        (
            home::format_count(model.stats.blocked, &tag),
            pick(t.stat_blocked_light, t.stat_blocked_dark),
            tr("trackers & ads blocked"),
        ),
        (
            tr_fmt!("≈ {value}", value = home::format_bytes(model.stats.bytes, &tag)),
            pick(t.stat_bandwidth_light, t.stat_bandwidth_dark),
            tr("bandwidth saved"),
        ),
        (
            tr_fmt!("≈ {value}", value = home::format_seconds(model.stats.seconds, &tag)),
            pick(t.stat_time_light, t.stat_time_dark),
            tr("time saved"),
        ),
    ];
    ui.row("start-stats", |ui| {
        ui.row("pill", |ui| {
            for (i, (number, ink, label)) in numbers.iter().enumerate() {
                ui.row(("stat", i as u64), |ui| {
                    ink_text(ui, "number", number, TextRole::Body, true, *ink);
                    ui.label(label).text_role(TextRole::Callout).secondary();
                })
                .gap(t.stat_gap)
                .align(Align::Center);
            }
        })
        .height(t.stats_height)
        .padding_x(t.stats_padding_x)
        .gap(t.stats_gap)
        .align(Align::Center)
        .capsule()
        .glass(Level::CHROME)
        .glass_appearance();
    })
    .at([area.origin.x, top])
    .width(area.size.x)
    .height(t.stats_height)
    .justify(Justify::Center);
}

/// The gear button (top right) and its popover.
fn gear(ui: &mut Ui<ScreenMsg>, s: &mut State, model: &StartModel, t: &axion_config::StartPage, area: Frame) {
    let size = ui.theme().size(ControlSize::ExtraLarge).height;
    let at = [area.origin.x + area.size.x - t.gear_margin - size, area.origin.y + t.gear_margin];
    let mut open = s.panel;
    ui.row("start-gear", |ui| {
        let gear = ui
            .button("gear")
            .icon(Icon::Gear)
            .size(ControlSize::ExtraLarge)
            .glass(Level::CHROME)
            .glass_appearance()
            .tooltip(tr("Customize Start Page"))
            .response();
        if gear.clicked() {
            open = !open;
        }
        ui.popover("panel", &mut open, &gear, |ui| panel(ui, s, model, t));
    })
    .at(at);
    s.panel = open;
}

/// The gear's popover: compact rows of switches, the clock format, the backgrounds, dim and
/// blur, and a link to Settings.
fn panel(ui: &mut Ui<ScreenMsg>, s: &mut State, m: &StartModel, t: &axion_config::StartPage) {
    let width = t.panel_width;
    let switch_row = |ui: &mut Ui<ScreenMsg>, key: &'static str, text: &str, widget: HomeWidget, on: bool| {
        ui.row(key, |ui| {
            ui.label(text).grow(1.0).shrink(1.0).min_width(0.0);
            let mut value = on;
            ui.switch("switch", &mut value).compact();
            if value != on {
                ui.send(send(Msg::Widget(widget, value)));
            }
        })
        .height(t.panel_row)
        .align(Align::Center)
        .fill_width();
    };
    ui.column("rows", |ui| {
        switch_row(ui, "clock", tr("Clock"), HomeWidget::Clock, m.clock_show);
        if m.clock_show {
            let current = match m.clock_format {
                ClockFormat::Auto => 0,
                ClockFormat::H12 => 1,
                ClockFormat::H24 => 2,
            };
            let mut chosen = current;
            let labels = [tr("Auto"), tr("12 h"), tr("24 h")];
            ui.row("format", |ui| {
                ui.segmented("segments", &mut chosen, &labels).fill_width();
            })
            .height(t.panel_row)
            .align(Align::Center)
            .fill_width();
            if chosen != current {
                let format = [ClockFormat::Auto, ClockFormat::H12, ClockFormat::H24][chosen.min(2)];
                ui.send(send(Msg::Format(format)));
            }
        }
        switch_row(ui, "greeting", tr("Greeting"), HomeWidget::Greeting, m.greeting_show);
        switch_row(ui, "search", tr("Search field"), HomeWidget::Search, m.search.show);
        switch_row(ui, "sites", tr("Top sites"), HomeWidget::TopSites, m.sites.show);
        if m.sites.hidden > 0 {
            ui.row("removed", |ui| {
                let text = tr_fmt!("{n} removed sites", n = m.sites.hidden);
                ui.label(&text).secondary().grow(1.0).shrink(1.0).min_width(0.0);
                ui.link("restore", tr("Restore")).on_click(send(Msg::Restore));
            })
            .height(t.panel_row)
            .align(Align::Center)
            .fill_width();
        }
        switch_row(ui, "bookmarks", tr("Bookmarks"), HomeWidget::Bookmarks, m.bookmarks.show);
        switch_row(ui, "stats", tr("Shields statistics"), HomeWidget::Stats, m.stats.show);
        switch_row(ui, "notes", tr("Notes"), HomeWidget::Notes, m.notes_show);
        switch_row(ui, "weather", tr("Weather"), HomeWidget::Weather, m.weather.show);
        if m.weather.show {
            city_section(ui, s, t);
        }
        separator(ui, "line");
        backgrounds(ui, s, m, t);
        if let Some(entry) = &m.background.selected {
            if entry.kind != Kind::Image {
                switch_row(
                    ui,
                    "live",
                    tr("Live wallpaper"),
                    HomeWidget::LiveWallpapers,
                    m.background.live_setting,
                );
            }
            let rows = [
                ("dim", tr("Dim"), m.background.dim, t.dim_max, true),
                ("blur", tr("Blur"), m.background.blur, t.blur_max, false),
            ];
            for (key, text, value, max, dim) in rows {
                ui.row(key, |ui| {
                    ui.label(text).grow(1.0).shrink(1.0).min_width(0.0);
                    let mut v = value.clamp(0.0, max);
                    let before = v;
                    ui.slider("slider", &mut v, 0.0..=max).width(t.slider_width);
                    if (v - before).abs() > f32::EPSILON {
                        let v = if dim { v } else { v.round() };
                        ui.send(send(if dim { Msg::Dim(v) } else { Msg::Blur(v) }));
                    }
                })
                .height(t.panel_row)
                .align(Align::Center)
                .fill_width();
            }
        }
        if !m.background.error.is_empty() {
            ui.label(&m.background.error).text_role(TextRole::Footnote).secondary().width(width);
        }
        separator(ui, "line-2");
        ui.row("more", |ui| {
            ui.link("settings", tr("More Settings…")).on_click(send(Msg::MoreSettings));
        })
        .height(t.panel_row)
        .align(Align::Center);
    })
    .width(width);
}

/// The Weather section of the panel: the city field with its suggestions under it. Typing is
/// read back by the browser (`start_after_kit`), which searches and fills the list.
fn city_section(ui: &mut Ui<ScreenMsg>, s: &mut State, t: &axion_config::StartPage) {
    use crate::city_picker;
    ui.column("city", |ui| {
        city_picker::field(ui, &mut s.city.text, send(Msg::CitySubmit));
        city_picker::results(ui, &s.city, |i| send(Msg::CityPick(i)));
    })
    .gap(4.0)
    .padding_y(t.thumb_gap / 2.0)
    .align(Align::Stretch)
    .fill_width();
}

fn separator(ui: &mut Ui<ScreenMsg>, key: &'static str) {
    ui.element(key).height(1.0).fill_width().fill(ColorRole::Separator);
}

/// The background thumbnails: shuffle, every added picture, and "+" (the file chooser).
fn backgrounds(ui: &mut Ui<ScreenMsg>, s: &State, m: &StartModel, t: &axion_config::StartPage) {
    let columns = (((t.panel_width + t.thumb_gap) / (t.thumb_width + t.thumb_gap)).floor() as usize).max(1);
    let selected = m.background.selected.as_ref().map(|e| e.name.as_str());
    // Cells: shuffle (the default), the added pictures, the "+" (the file chooser), then the
    // built-in landscapes.
    let list = &m.background.list;
    let added = (0..list.len()).filter(|i| !list[*i].builtin);
    let built_in = (0..list.len()).filter(|i| list[*i].builtin);
    let mut cells: Vec<Cell> = vec![Cell::Random];
    cells.extend(added.map(Cell::Picture));
    if m.background.can_add {
        cells.push(Cell::Add);
    }
    cells.extend(built_in.map(Cell::Picture));
    ui.column("backgrounds", |ui| {
        for (r, row) in cells.chunks(columns).enumerate() {
            ui.row(("row", r as u64), |ui| {
                for cell in row {
                    match cell {
                        Cell::Random => random_thumb(ui, t, m.background.random),
                        Cell::Picture(i) => {
                            let on = !m.background.random
                                && selected == m.background.list.get(*i).map(|e| e.name.as_str());
                            thumb(ui, s, m, t, Some(*i), on);
                        }
                        Cell::Add => add_thumb(ui, t),
                    }
                }
            })
            .gap(t.thumb_gap);
        }
    })
    .gap(t.thumb_gap)
    .padding_y(t.thumb_gap / 2.0);
}

/// A cell of the background panel.
enum Cell {
    Random,
    Picture(usize),
    Add,
}

/// The "random landscape" cell: a shuffle glyph on a quiet plate.
fn random_thumb(ui: &mut Ui<ScreenMsg>, t: &axion_config::StartPage, selected: bool) {
    let g = thumb_geometry(t);
    let mut cell = ui
        .element("thumb-random")
        .width(t.thumb_width)
        .height(t.thumb_height)
        .shrink(0.0)
        .corner(Corner::Radius(t.thumb_radius))
        .padding(g.inset)
        .align(Align::Center)
        .sense(Sense::CLICK | Sense::HOVER | Sense::FOCUS)
        .tooltip(tr("Shuffle"))
        .on_click(send(Msg::SelectRandom));
    let n = cell.node();
    if selected {
        cell.ui().paint(
            n,
            PaintOp::Stroke {
                color: ColorRole::Accent.into(),
                width: t.thumb_ring,
                inset: 0.5 * t.thumb_ring,
            },
        );
    }
    cell.ui().with_parent(n, |ui| {
        ui.column("picture", |ui| {
            glyph(
                ui,
                "glyph",
                Icon::Shuffle,
                Weight::Regular,
                t.thumb_glyph,
                ColorRole::SecondaryLabel.into(),
            );
        })
        .width(t.thumb_width - 2.0 * g.inset)
        .height(t.thumb_height - 2.0 * g.inset)
        .align(Align::Center)
        .justify(Justify::Center)
        .corner(Corner::Radius(g.radius))
        .fill(ColorRole::Fill3);
    });
}

/// One thumbnail: its picture (or the plain ground) clipped to the ring's shape, the accent ring
/// when selected, and the delete X while hovered (pictures only).
fn thumb(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    m: &StartModel,
    t: &axion_config::StartPage,
    index: Option<usize>,
    selected: bool,
) {
    let g = thumb_geometry(t);
    let entry = index.and_then(|i| m.background.list.get(i));
    let kind = match entry {
        None => ThumbKind::Plain,
        Some(e) if e.builtin => ThumbKind::Landscape,
        Some(_) => ThumbKind::Picture,
    };
    let key_name: (&str, u64) = match index {
        Some(i) => ("thumb", i as u64),
        None => ("thumb-plain", 0),
    };
    let key = ui.parent_key().child(&key_name);
    let show_x = delete_visible(kind, hovered(ui, key) || hovered(ui, key.child(&"delete")));
    let tip = match index.and_then(|i| m.background.list.get(i).map(|e| (i, e))) {
        None => tr("No picture").to_owned(),
        Some((_, e)) if e.builtin => {
            crate::home::landscapes::get(&e.name).map_or_else(String::new, |l| tr(l.title).to_owned())
        }
        Some((i, e)) if e.kind == Kind::Image => tr_fmt!("Background {n}", n = i + 1),
        Some((i, _)) => tr_fmt!("{label} (animated)", label = tr_fmt!("Background {n}", n = i + 1)),
    };
    let picture = index.and_then(|i| s.thumbs.get(i).copied().flatten());
    let ground = s.ground;
    let mut cell = ui
        .element(key_name)
        .width(t.thumb_width)
        .height(t.thumb_height)
        .shrink(0.0)
        .corner(Corner::Radius(t.thumb_radius))
        .padding(g.inset)
        .sense(Sense::CLICK | Sense::HOVER | Sense::FOCUS)
        .tooltip(&tip)
        .on_click(send(Msg::SelectBackground(index)));
    let n = cell.node();
    if selected {
        cell.ui().paint(
            n,
            PaintOp::Stroke {
                color: ColorRole::Accent.into(),
                width: t.thumb_ring,
                inset: 0.5 * t.thumb_ring,
            },
        );
    }
    cell.ui().with_parent(n, |ui| {
        let inner_w = t.thumb_width - 2.0 * g.inset;
        let inner_h = t.thumb_height - 2.0 * g.inset;
        match (index, picture) {
            (None, _) => {
                // The plain ground, with a hairline so it reads on a ground of its own colour.
                let mut e =
                    ui.element("picture").width(inner_w).height(inner_h).corner(Corner::Radius(g.radius));
                let n = e.node();
                e.ui().paint(n, PaintOp::Fill { color: Ink::Rgba(ground), inset: 0.0 });
                let hairline = PaintOp::Stroke { color: ColorRole::Separator.into(), width: 1.0, inset: 0.5 };
                e.ui().paint(n, hairline);
            }
            (Some(_), Some((id, size))) => {
                ui.picture("picture", Some(id))
                    .cover(size)
                    .width(inner_w)
                    .height(inner_h)
                    .corner(Corner::Radius(g.radius));
            }
            (Some(_), None) => {
                // Not made yet: a quiet plate in the picture's shape.
                ui.element("picture")
                    .width(inner_w)
                    .height(inner_h)
                    .corner(Corner::Radius(g.radius))
                    .fill(ColorRole::Fill3);
            }
        }
        if show_x && let Some(i) = index {
            delete_x(ui, t, g, i);
        }
    });
}

/// The X on a hovered thumbnail: a small dark translucent circle with a white x, at the
/// picture's top right corner. No glass.
fn delete_x(ui: &mut Ui<ScreenMsg>, t: &axion_config::StartPage, g: ThumbGeometry, i: usize) {
    let at = [t.thumb_width - g.inset - t.delete_inset - t.delete_size, g.inset + t.delete_inset];
    delete_button(ui, t, at, send(Msg::RemoveBackground(i)));
}

/// The X that deletes a background picture (also Settings › Start Page's): a small dark
/// translucent circle with a white x at `at` (pt, its top left in the parent). No glass.
pub(crate) fn delete_button<M>(ui: &mut Ui<M>, t: &axion_config::StartPage, at: [f32; 2], msg: M) {
    let mut b = ui.element("delete").width(t.delete_size).height(t.delete_size).circle().sense(Sense::CLICK);
    let n = b.node();
    let look = interaction(b.ui(), n);
    let opacity = (t.delete_opacity + 0.25 * look.hover + 0.15 * look.press.clamp(0.0, 1.0)).min(1.0);
    {
        let ui = b.ui();
        let st = ui.style_mut(n);
        st.position = taffy::Position::Absolute;
        st.inset.left = taffy::LengthPercentageAuto::length(at[0]);
        st.inset.top = taffy::LengthPercentageAuto::length(at[1]);
        ui.paint(n, PaintOp::Fill { color: Ink::Rgba([0.0, 0.0, 0.0, opacity]), inset: 0.0 });
        ui.paint(
            n,
            PaintOp::Icon {
                icon: Icon::X,
                weight: Weight::Bold,
                size: t.delete_glyph,
                color: Ink::Rgba([1.0, 1.0, 1.0, 0.95]),
            },
        );
    }
    drop(b.tooltip(tr("Remove background")).on_click(msg));
}

/// The Add cell: "+" in the thumbnails' shape; opens the system's file chooser.
fn add_thumb(ui: &mut Ui<ScreenMsg>, t: &axion_config::StartPage) {
    let g = thumb_geometry(t);
    add_background_tile(
        ui,
        t,
        [t.thumb_width, t.thumb_height],
        g.inset,
        t.thumb_radius,
        send(Msg::ChooseBackground),
    );
}

/// A "+" tile (`size` pt, `inset` around its plate, the plate's outer corner `radius`) that adds a
/// background picture: a plain glyph on a quiet plate, no outline (also Settings › Start
/// Page's).
pub(crate) fn add_background_tile<M>(
    ui: &mut Ui<M>,
    t: &axion_config::StartPage,
    size: [f32; 2],
    inset: f32,
    radius: f32,
    msg: M,
) {
    let inner = (radius - inset).max(0.0);
    ui.element("thumb-add")
        .width(size[0])
        .height(size[1])
        .shrink(0.0)
        .padding(inset)
        .corner(Corner::Radius(radius))
        .sense(Sense::CLICK | Sense::FOCUS)
        .shine(Shine::Own)
        .tooltip(tr("Add Background Image…"))
        .on_click(msg)
        .children(|ui| {
            ui.row("plate", |ui| {
                let size = t.thumb_glyph;
                let mut e = ui.element("plus").width(size).height(size).shrink(0.0);
                let n = e.node();
                let color = ColorRole::SecondaryLabel.into();
                e.ui().paint(n, PaintOp::Icon { icon: Icon::Plus, weight: Weight::Regular, size, color });
            })
            .width(size[0] - 2.0 * inset)
            .height(size[1] - 2.0 * inset)
            .corner(Corner::Radius(inner))
            .fill(ColorRole::Fill3)
            .align(Align::Center)
            .justify(Justify::Center);
        });
}

/// The Add / Edit Site dialog.
fn editor(ui: &mut Ui<ScreenMsg>, s: &mut State) {
    let Some(editor) = &mut s.editor else { return };
    let title = match (editor.bookmark, editor.old.is_empty()) {
        (true, _) => tr("Edit Bookmark"),
        (false, true) => tr("Add Site"),
        (false, false) => tr("Edit Site"),
    };
    let a = ui.theme().theme.controls.alert.clone();
    let width = a.width - 2.0 * a.text_inset;
    let mut open = true;
    let mut save = false;
    let new = editor.old.is_empty();
    ui.alert(EDITOR, &mut open, |al| {
        al.title(title);
        al.accessory(|ui| {
            ui.column("accessory", |ui| {
                ui.text_field("name", &mut editor.name)
                    .placeholder(tr("Name"))
                    .on_submit(send(Msg::EditorSave))
                    .fill_width();
                ui.text_field("url", &mut editor.url)
                    .placeholder(tr("Address"))
                    .on_submit(send(Msg::EditorSave))
                    .fill_width();
            })
            .width(width)
            .gap(a.text_gap * 2.0);
        });
        save = al.button(tr("Save")).clicked();
        al.button(tr("Cancel")).cancel();
    });
    if save {
        ui.send(send(Msg::EditorSave));
    } else if !open {
        ui.send(send(Msg::EditorCancel));
    }
    let field =
        Ui::<ScreenMsg>::key_for(&format!("{EDITOR}/text/accessory/{}", if new { "url" } else { "name" }));
    if ui.focused().is_none() && ui.rect_of(field).is_some() {
        ui.set_focus(Some(field));
    }
}

impl Browser {
    pub(in crate::browser) fn start_page_message(&mut self, msg: Msg) {
        self.start_message(msg);
        self.kit.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use axion_config::Config;
    use axion_kit::controls::window_buttons::WindowButtonColors;
    use axion_kit::{FrameInfo, InputEvent, KitTheme};

    use super::*;
    use crate::home::{BackgroundEntry, BackgroundFacts};

    fn window() -> WindowView {
        let config = Config::default();
        WindowView {
            size: Vec2::new(1200.0, 800.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&config.window),
        }
    }

    fn state(sites: usize, backgrounds: usize) -> State {
        let config = Config::default();
        let entries: Vec<BackgroundEntry> = (0..backgrounds)
            .map(|i| BackgroundEntry { name: format!("bg-{i}.png"), kind: Kind::Image, builtin: false })
            .collect();
        let facts =
            BackgroundFacts { selected: Some("bg-0.png"), entries, live: true, error: "", random: false };
        let mut model = StartModel::build(&config, None, 1234, "Ada Lovelace", false, &facts, 0);
        model.sites.sites = (0..sites)
            .map(|i| home::Site {
                url: format!("https://site{i}.example/"),
                title: format!("Site {i}"),
                host: format!("site{i}.example"),
                pinned: i == 0,
            })
            .collect();
        State {
            area: Some(Frame::new(0.0, 52.0, 1200.0, 748.0)),
            model: Some(model),
            clock: ("09:41".into(), None),
            greeting: "Good morning, Ada".into(),
            thumbs: (0..backgrounds).map(|i| Some((100 + i as u64, [320.0, 200.0]))).collect(),
            ..State::default()
        }
    }

    fn frames(ui: &mut Ui<ScreenMsg>, s: &mut State, from: f32) {
        let w = window();
        for k in 0..4 {
            let time = from + k as f32 * 0.3;
            ui.frame(FrameInfo { viewport: [1200.0, 800.0], scale: 1.0, time }, |ui| view(ui, s, &w));
        }
    }

    fn kit() -> Ui<ScreenMsg> {
        let mut ui = Ui::new(KitTheme::from_config(&Config::default(), axion_config::Scheme::Dark));
        ui.set_strict(false);
        ui
    }

    #[test]
    fn the_thumbnail_picture_is_clipped_to_the_rings_shape() {
        let t = axion_config::StartPage::default();
        let g = thumb_geometry(&t);
        // Concentric: the picture's corner is the ring's, less the inset.
        assert_eq!(g.inset, t.thumb_ring + t.thumb_ring_gap);
        assert!((g.radius + g.inset - t.thumb_radius).abs() < 1e-4);
        assert!(g.radius > 0.0, "the picture is rounded too");
        // In the built popover the picture lies inset in its cell by that much on every side.
        let mut ui = kit();
        let mut s = state(3, 2);
        s.panel = true;
        frames(&mut ui, &mut s, 0.0);
        let paths = ui.key_paths();
        let cell = paths.iter().find(|p| p.ends_with("/thumb-1")).expect("thumbnail").clone();
        let outer = ui.rect_of(Ui::<ScreenMsg>::key_for(&cell)).expect("cell");
        let inner = ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{cell}/picture"))).expect("picture");
        assert!((inner.x - outer.x - g.inset).abs() < 0.5, "{outer:?} {inner:?}");
        assert!((inner.y - outer.y - g.inset).abs() < 0.5, "{outer:?} {inner:?}");
        assert!((outer.x + outer.w - inner.x - inner.w - g.inset).abs() < 0.5, "{outer:?} {inner:?}");
        assert!((outer.y + outer.h - inner.y - inner.h - g.inset).abs() < 0.5, "{outer:?} {inner:?}");
    }

    #[test]
    fn the_delete_x_shows_on_hovered_pictures_only() {
        assert!(delete_visible(ThumbKind::Picture, true));
        assert!(!delete_visible(ThumbKind::Picture, false));
        assert!(!delete_visible(ThumbKind::Plain, true), "the plain ground cannot be deleted");
        assert!(!delete_visible(ThumbKind::Landscape, true), "a built-in landscape cannot be deleted");
        let mut ui = kit();
        let mut s = state(3, 2);
        s.panel = true;
        frames(&mut ui, &mut s, 0.0);
        let paths = ui.key_paths();
        assert!(!paths.iter().any(|p| p.ends_with("/delete")), "no X without the pointer");
        let cell = ui.key_paths().into_iter().find(|p| p.ends_with("/thumb-1")).expect("thumbnail");
        let r = ui.rect_of(Ui::<ScreenMsg>::key_for(&cell)).expect("cell");
        ui.push_input(InputEvent::PointerMoved([r.x + r.w / 2.0, r.y + r.h / 2.0]));
        frames(&mut ui, &mut s, 2.0);
        let x = format!("{cell}/delete");
        assert!(
            ui.rect_of(Ui::<ScreenMsg>::key_for(&x)).is_some(),
            "the X shows on a hovered picture: {:?}",
            ui.key_paths()
        );
    }

    #[test]
    fn tiles_fill_a_row_and_page() {
        let t = axion_config::StartPage::default();
        let s = state(30, 0);
        let model = s.model.as_ref().expect("model");
        let mut m = model.clone();
        m.sites.count = 40;
        let layout = SitesLayout::new(&m, &t, 880.0);
        assert_eq!(layout.columns, 6);
        assert_eq!(layout.per_page, 12);
        assert_eq!(layout.pages, 3);
        // Few sites: as wide as the tiles, Add Site included.
        m.sites.sites.truncate(3);
        m.sites.count = 5;
        let few = SitesLayout::new(&m, &t, 880.0);
        assert_eq!((few.columns, few.items, few.pages), (4, 4, 1));
        assert!(few.grid_width < 880.0);
        // A narrow page uses fewer columns.
        assert!(SitesLayout::new(&m, &t, 300.0).columns <= 3);
    }

    #[test]
    fn the_page_builds_its_parts_and_a_click_on_a_tile_opens_it() {
        let mut ui = kit();
        let mut s = state(3, 1);
        frames(&mut ui, &mut s, 0.0);
        for path in [SEARCH, ENGINE, SITES, GEAR] {
            assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(path)).is_some(), "{path}: {:?}", ui.key_paths());
        }
        let face = ui.key_paths().into_iter().find(|p| p.ends_with("tile-1/face")).expect("a tile");
        let r = ui.rect_of(Ui::<ScreenMsg>::key_for(&face)).expect("face");
        let p = [r.x + r.w / 2.0, r.y + r.h / 2.0];
        ui.push_input(InputEvent::PointerMoved(p));
        ui.push_input(InputEvent::PointerButton { button: axion_kit::PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton {
            button: axion_kit::PointerButton::Primary,
            pressed: false,
        });
        frames(&mut ui, &mut s, 2.0);
        let messages: Vec<ScreenMsg> = ui.drain_messages().collect();
        assert!(messages.contains(&send(Msg::Open(1, false))), "{messages:?}");
        // The hovered tile shows its buttons.
        assert!(ui.key_paths().iter().any(|p| p.ends_with("tile-1/actions/remove")));
    }

    /// The gear panel's Weather section: with the widget on it has the city field, the suggestions
    /// show under it (name, region and country), and a click on one sends its index.
    #[test]
    fn a_suggestion_in_the_gear_panel_can_be_clicked() {
        use crate::home::city::{CityRow, CityView};
        let mut ui = kit();
        let mut s = with_widgets(state(3, 1));
        s.panel = true;
        s.city = CityView {
            text: "kref".into(),
            rows: vec![
                CityRow { title: "Krefeld".into(), detail: "North Rhine-Westphalia, Germany".into() },
                CityRow { title: "Krefeld".into(), detail: "Missouri, United States".into() },
            ],
            selected: Some(1),
            message: None,
            searching: false,
        };
        frames(&mut ui, &mut s, 0.0);
        let paths = ui.key_paths();
        let field = paths.iter().find(|p| p.ends_with("/city/city-field")).expect("the field");
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(field)).is_some());
        let row = paths.iter().find(|p| p.ends_with("/list/row-1")).expect("the second suggestion");
        let r = ui.rect_of(Ui::<ScreenMsg>::key_for(row)).expect("row");
        ui.push_input(InputEvent::PointerMoved([r.x + r.w / 2.0, r.y + r.h / 2.0]));
        ui.push_input(InputEvent::PointerButton { button: axion_kit::PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton {
            button: axion_kit::PointerButton::Primary,
            pressed: false,
        });
        frames(&mut ui, &mut s, 2.0);
        let messages: Vec<ScreenMsg> = ui.drain_messages().collect();
        assert!(messages.contains(&send(Msg::CityPick(1))), "{messages:?}");
    }

    fn with_bookmarks(mut s: State, n: usize) -> State {
        let model = s.model.as_mut().expect("model");
        model.bookmarks.bookmarks = (0..n)
            .map(|i| home::Site {
                url: format!("https://mark{i}.example/"),
                title: format!("Mark {i}"),
                host: format!("mark{i}.example"),
                pinned: false,
            })
            .collect();
        s
    }

    fn rect(ui: &Ui<ScreenMsg>, path: &str) -> axion_kit::Rect {
        ui.rect_of(Ui::<ScreenMsg>::key_for(path)).unwrap_or_else(|| panic!("{path}: {:?}", ui.key_paths()))
    }

    const MARKS: &str = "start/main/lists/bookmarks";

    #[test]
    fn bookmark_layout_wraps_and_stays_inside() {
        let t = axion_config::StartPage::default();
        let mut m = with_bookmarks(state(5, 0), 5).model.expect("model");
        let wide = BookmarksLayout::new(&m, &t, 880.0);
        assert_eq!((wide.columns, wide.rows), (5, 1));
        assert!(wide.grid_width <= 880.0);
        let mid = BookmarksLayout::new(&m, &t, 592.0);
        assert_eq!((mid.columns, mid.rows), (5, 1));
        assert!(mid.grid_width <= 592.0 + 0.01, "{mid:?}");
        let narrow = BookmarksLayout::new(&m, &t, 300.0);
        assert_eq!((narrow.columns, narrow.rows), (2, 3));
        assert!(narrow.grid_width <= 300.0 + 0.01, "{narrow:?}");
        // Fewer tiles than columns: as wide as the tiles.
        m.bookmarks.bookmarks.truncate(2);
        assert_eq!(BookmarksLayout::new(&m, &t, 880.0).columns, 2);
    }

    #[test]
    fn both_rows_are_centred_and_do_not_overlap() {
        for width in [640.0_f32, 1440.0, 360.0] {
            let mut ui = kit();
            let mut s = with_bookmarks(state(5, 0), 5);
            s.area = Some(Frame::new(0.0, 52.0, width, 748.0));
            let w = window();
            for k in 0..4 {
                ui.frame(FrameInfo { viewport: [width, 800.0], scale: 1.0, time: k as f32 * 0.3 }, |ui| {
                    view(ui, &mut s, &w)
                });
            }
            let faces: Vec<(String, axion_kit::Rect)> = ui
                .key_paths()
                .into_iter()
                .filter(|p| p.ends_with("/face") && p.contains("/tile-"))
                .map(|p| {
                    let r = rect(&ui, &p);
                    (p, r)
                })
                .collect();
            // A narrow page pages the top sites (4 of 5 on the first page).
            assert_eq!(faces.len(), if width < 400.0 { 9 } else { 10 }, "{width}: {faces:?}");
            for (path, r) in &faces {
                assert!(r.x >= 0.0 && r.x + r.w <= width + 0.5, "{width} {path}: {r:?}");
            }
            for (i, (pa, a)) in faces.iter().enumerate() {
                for (pb, b) in &faces[i + 1..] {
                    let apart = a.x + a.w <= b.x + 0.01
                        || b.x + b.w <= a.x + 0.01
                        || a.y + a.h <= b.y + 0.01
                        || b.y + b.h <= a.y + 0.01;
                    assert!(apart, "{width}: {pa} {a:?} overlaps {pb} {b:?}");
                }
            }
            // Each block is centred on the page, the bookmarks under the sites.
            for block in [SITES, MARKS] {
                let r = rect(&ui, block);
                assert!((r.x + r.w / 2.0 - width / 2.0).abs() < 1.0, "{width} {block}: {r:?}");
            }
            let (sites, marks) = (rect(&ui, SITES), rect(&ui, MARKS));
            assert!(marks.y >= sites.y + sites.h - 0.5, "{width}: {sites:?} {marks:?}");
            // The captions start at their row's left edge.
            for block in [SITES, MARKS] {
                let caption = rect(&ui, &format!("{block}/caption/text"));
                let first = faces
                    .iter()
                    .filter(|(p, _)| p.starts_with(block))
                    .map(|(_, r)| r.x)
                    .fold(f32::MAX, f32::min);
                assert!((caption.x - first).abs() < 1.0, "{width} {block}: {caption:?} {first}");
            }
        }
    }

    fn with_widgets(mut s: State) -> State {
        use crate::home::weather::{Day, Forecast, Kind, View};
        if let Some(model) = &mut s.model {
            model.notes_show = true;
            model.weather.show = true;
            model.weather.city = "Berlin".into();
        }
        s.note = NoteEdit::from_text("Shopping", "milk\neggs");
        let day = |d: u32, kind| Day { date: format!("2026-12-{:02}", 14 + d), min: 1.0, max: 6.0, kind };
        s.weather = Some(View::Ready(Forecast {
            place: "Berlin, Germany".into(),
            now: 3.4,
            feels: 1.0,
            low: 0.0,
            high: 5.0,
            kind: Kind::Rain,
            days: vec![day(0, Kind::Cloudy), day(1, Kind::Snow), day(2, Kind::Clear)],
        }));
        s
    }

    /// Lays the page out in a window `width` wide with the given weather placement.
    fn weather_page(
        width: f32,
        position: axion_config::WeatherPosition,
        weather: bool,
    ) -> (Ui<ScreenMsg>, State) {
        let mut ui = kit();
        let mut s = with_widgets(with_bookmarks(state(5, 0), 5));
        if let Some(m) = &mut s.model {
            m.weather.show = weather;
            m.weather.position = position;
        }
        s.area = Some(Frame::new(0.0, 52.0, width, 748.0));
        let w = window();
        for k in 0..4 {
            ui.frame(FrameInfo { viewport: [width, 900.0], scale: 1.0, time: k as f32 * 0.3 }, |ui| {
                view(ui, &mut s, &w)
            });
        }
        (ui, s)
    }

    fn overlaps(a: axion_kit::Rect, b: axion_kit::Rect) -> bool {
        a.x < b.x + b.w - 0.01 && b.x < a.x + a.w - 0.01 && a.y < b.y + b.h - 0.01 && b.y < a.y + a.h - 0.01
    }

    /// The weather never moves the page's own content: the clock, search field, top sites and
    /// bookmarks stand exactly where they do without it, in a narrow and a wide window, and the
    /// pill (and its open card) stays on the page, off the gear, the Notes card and the Shields
    /// pill. Notes stack below on narrow pages and stand right on wide ones.
    #[test]
    fn the_weather_never_moves_the_page_and_keeps_clear_of_its_neighbours() {
        use axion_config::WeatherPosition::*;
        let t = axion_config::StartPage::default();
        for width in [640.0_f32, 1200.0, 1920.0] {
            let wide = width >= 1100.0;
            let (off, _) = weather_page(width, TopRight, false);
            let content = ["start/main/clock", SEARCH, SITES, MARKS];
            for position in [TopRight, TopLeft, BottomLeft, BottomRight] {
                let (ui, _) = weather_page(width, position, true);
                for path in content {
                    assert_eq!(rect(&ui, path), rect(&off, path), "{width} {position:?}: {path} moved");
                }
                let pill = rect(&ui, start_widgets::WEATHER_BOX);
                assert!(
                    pill.x >= 0.0 && pill.x + pill.w <= width && pill.y >= 52.0 && pill.y + pill.h <= 800.0,
                    "{width} {position:?}: {pill:?}"
                );
                let gear = rect(&ui, GEAR);
                assert!(!overlaps(pill, gear), "{width} {position:?}: {pill:?} {gear:?}");
                let notes_path =
                    if wide { "widgets-column/widgets/notes" } else { "start/main/widgets/notes" };
                assert!(!overlaps(pill, rect(&ui, notes_path)), "{width} {position:?}: notes");
                if let Some(stats) = ui.rect_of(Ui::<ScreenMsg>::key_for("start-stats/pill")) {
                    assert!(!overlaps(pill, stats), "{width} {position:?}: {pill:?} {stats:?}");
                }
                for path in content {
                    assert!(!overlaps(pill, rect(&ui, path)), "{width} {position:?}: over {path}");
                }
            }
            // Notes: a column at the right edge on wide pages, below the lists on narrow ones.
            let (ui, _) = weather_page(width, TopRight, true);
            if wide {
                let notes = rect(&ui, "widgets-column/widgets/notes");
                assert!((notes.x + notes.w - (width - t.side_margin)).abs() < 1.0, "{width}: {notes:?}");
                assert!(rect(&ui, SITES).x + rect(&ui, SITES).w <= notes.x + 0.5);
            } else {
                let (notes, marks) = (rect(&ui, "start/main/widgets/notes"), rect(&ui, MARKS));
                assert!(notes.y >= marks.y + marks.h - 0.5, "{width}: {marks:?} {notes:?}");
                assert!((notes.x + notes.w / 2.0 - width / 2.0).abs() < 1.0, "{width}: {notes:?}");
            }
        }
    }

    /// The pill keeps its size while the forecast loads, fails or arrives (nothing around it
    /// shifts), and a small page shows the symbol only.
    #[test]
    fn the_pill_keeps_its_size_through_loading_error_and_ready() {
        use crate::home::weather::View;
        let t = axion_config::StartPage::default();
        let mut sizes = Vec::new();
        for view_state in [Some(View::Loading), Some(View::Error("x".into())), None, Some(View::NeedsCity)] {
            let (_, mut s) = weather_page(1200.0, axion_config::WeatherPosition::TopRight, true);
            s.weather = view_state;
            let mut ui = kit();
            frames(&mut ui, &mut s, 0.0);
            sizes.push(rect(&ui, start_widgets::WEATHER_BOX));
        }
        let (ready, _) = weather_page(1200.0, axion_config::WeatherPosition::TopRight, true);
        sizes.push(rect(&ready, start_widgets::WEATHER_BOX));
        for r in &sizes {
            assert_eq!(r.h, t.weather_pill_height, "{r:?}");
            assert!(r.w >= t.weather_pill_width - 0.01, "{r:?}");
        }
        // The same right edge whatever it shows.
        assert!(sizes.windows(2).all(|w| (w[0].x + w[0].w - (w[1].x + w[1].w)).abs() < 0.5), "{sizes:?}");
        // Small page: the symbol only, a circle.
        let (small, _) = weather_page(500.0, axion_config::WeatherPosition::TopRight, true);
        let r = rect(&small, start_widgets::WEATHER_BOX);
        assert_eq!((r.w, r.h), (t.weather_pill_height, t.weather_pill_height));
    }

    #[test]
    fn widgets_are_not_built_when_off() {
        let mut ui = kit();
        let mut s = state(3, 0);
        frames(&mut ui, &mut s, 0.0);
        assert!(!ui.key_paths().iter().any(|p| p.contains("widgets")));
    }

    #[test]
    fn bookmarks_hide_when_off_or_empty() {
        let mut ui = kit();
        let mut s = state(3, 0);
        frames(&mut ui, &mut s, 0.0);
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(MARKS)).is_none(), "empty");
        let mut s = with_bookmarks(state(3, 0), 3);
        s.model.as_mut().expect("model").bookmarks.show = false;
        let mut ui = kit();
        frames(&mut ui, &mut s, 0.0);
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(MARKS)).is_none(), "off");
        // Without the top sites the bookmarks still show.
        let mut s = with_bookmarks(state(3, 0), 3);
        s.model.as_mut().expect("model").sites.show = false;
        let mut ui = kit();
        frames(&mut ui, &mut s, 0.0);
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(MARKS)).is_some());
    }

    #[test]
    fn a_bookmark_tile_opens_and_has_its_own_menu_and_buttons() {
        let mut ui = kit();
        let mut s = with_bookmarks(state(3, 0), 4);
        frames(&mut ui, &mut s, 0.0);
        let r = rect(&ui, &format!("{MARKS}/grid/row-0/tile-2/face"));
        let p = [r.x + r.w / 2.0, r.y + r.h / 2.0];
        ui.push_input(InputEvent::PointerMoved(p));
        frames(&mut ui, &mut s, 2.0);
        let actions = format!("{MARKS}/grid/row-0/tile-2/actions");
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{actions}/edit"))).is_some());
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{actions}/remove"))).is_some());
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{actions}/pin"))).is_none(), "no pin");
        for button in [axion_kit::PointerButton::Primary, axion_kit::PointerButton::Secondary] {
            ui.push_input(InputEvent::PointerButton { button, pressed: true });
            ui.push_input(InputEvent::PointerButton { button, pressed: false });
            frames(&mut ui, &mut s, 4.0);
        }
        let messages: Vec<ScreenMsg> = ui.drain_messages().collect();
        assert!(messages.contains(&send(Msg::BookmarkOpen(2, false))), "{messages:?}");
        assert!(
            messages.iter().any(|m| matches!(m, ScreenMsg::Start(Msg::BookmarkMenu(2, _)))),
            "{messages:?}"
        );
    }
}

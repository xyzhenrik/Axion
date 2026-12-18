//! The tab overview on the kit (E4; Safari's iPad layout is the reference).
//!
//! - **Where:** the page's place (below the bars, beside a docked sidebar); the toolbar, the
//!   tab bar and the sidebar stay. The ground is the window's flat colour.
//! - **Header:** a "more" button at the left (the set's menu), the set pill in the middle
//!   ("Private | N Tabs": a segmented glass capsule, the shown set selected; the other segment
//!   switches the set), the **+** (new tab) and the accent **Done** button at the right. Under
//!   it a full-width **Search Tabs** field; it has the keyboard while the overview is open, so
//!   typing filters at once. A search also lists the matching tabs of the other sets, each set
//!   under its name (a click there shows that set).
//! - **Cards:** the thumbnail alone (full bleed, large corner radius), a small dark close
//!   button in its top-right corner (always visible) and the favicon and title centred below.
//!   A middle click closes the tab (as in the tab bar), a right click opens its menu. The
//!   current tab is not framed.
//! - **Thumbnails:** the tab's last frame, scaled to the card (the card has the page's shape).
//!   A tab without a frame (never shown yet, discarded, a blank page) shows Safari's
//!   placeholder: the page colour with the site's icon in the middle, nothing for a blank page.
//!   Locked private tabs are never shown: the overview does not open over the lock screen.
//! - **Zoom:** opening, the page shrinks into its card; leaving, the chosen card grows back
//!   into the page (`motion.overview`). While it leaves, the overview keeps showing what it
//!   showed (a frozen [`State`]) and the page is not drawn: the growing card is the page.
//!
//! The browser keeps an [`Overview`] (open or not, the search text, the pictures registered
//! with the kit); [`state`] gathers what the grid shows from it and the tabs.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use axion_compositor::Rect as Frame;
use axion_config::Color;
use axion_engine::{Engine as _, ViewId};
use axion_i18n::{tr, tr_n};
use axion_kit::controls::common::interaction;
use axion_kit::controls::scroll::scroll_offset_of;
use axion_kit::{
    Align, ColorRole, ControlSize, Corner, Icon, Ink, Justify, KeyId, Level, MotionToken, PaintOp, Sense,
    TextRole, Ui, Weight, rgba,
};
use glam::Vec2;

use super::{Browser, Msg as ScreenMsg, WindowView};

/// The zoom's spring (0: the page, 1: the grid).
const ZOOM: &str = "overview-zoom";
/// Key paths of the parts the browser looks up.
const ROOT: &str = "overview";
const GRID: &str = "overview/grid";
const CONTENT: &str = "overview/grid/viewport/content";
const SEARCH: &str = "overview/search-row/search";
/// Below this the zoom counts as back in the page.
const SETTLED: f32 = 0.002;

/// The overview's own messages.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// A card: leave into its tab (showing its set if it is another's).
    Select(ViewId),
    Close(ViewId),
    /// A right click on a card (where, pt).
    Menu(ViewId, Vec2),
    /// The header's "+" button.
    NewTab,
    /// The Done button: leave into the shown tab.
    Done,
    /// A segment of the set pill: show the private (true) or the normal tabs.
    ShowPrivate(bool),
    /// The "more" button (where, pt): the shown set's menu.
    More(Vec2),
    /// Return in the search field: the first match.
    Submit,
}

/// One card.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Card {
    pub view: ViewId,
    pub title: String,
    /// The site icon's image id.
    pub icon: Option<u64>,
    /// The glyph shown while the tab has no site icon (the crossed-out globe on the error page).
    pub fallback: Icon,
    /// The thumbnail's image id (`None`: the placeholder).
    pub image: Option<u64>,
    /// The picture's size (px) when it is not the page's shape (a start page's wallpaper): it is
    /// cover-cropped to the card instead of stretched.
    pub cover: Option<[f32; 2]>,
    /// A blank page: its placeholder has no icon.
    pub blank: bool,
    /// The page's colour (sRGB), for the placeholder while the tab has no picture.
    pub color: Option<[f32; 3]>,
    pub active: bool,
}

/// Matches of another tab set (while searching).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Section {
    pub title: String,
    pub color: Option<Color>,
    /// The group's icon (none for the tabs outside every group).
    pub icon: Option<Icon>,
    pub cards: Vec<Card>,
}

/// What the overview shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// Drawn at all (open, or zooming back into the page).
    pub shown: bool,
    /// The zoom's target: the grid (true) or the page.
    pub open: bool,
    /// The page's place (pt).
    pub area: Frame,
    /// The normal tabs' segment of the set pill ("8 Tabs", or the group's name).
    pub title: String,
    /// That segment's icon: the group's (`None`: the pages, for the tabs outside every group).
    pub icon: Option<Icon>,
    /// The private tabs are shown (their segment is selected); in a private window the pill
    /// has that segment only.
    pub private: bool,
    pub private_window: bool,
    /// The search text (the field edits it; the browser takes it back after the frame).
    pub query: String,
    pub cards: Vec<Card>,
    pub others: Vec<Section>,
    /// The tab the page zooms out of and into.
    pub focus: Option<ViewId>,
    /// Leaving into a new tab: the page grows out of the "+" button.
    pub from_plus: bool,
    /// The cards' shape (the page's width / height).
    pub aspect: f32,
    pub middle_click_closes: bool,
}

/// The browser's side: open or not, the search, the pictures registered with the kit.
#[derive(Default)]
pub(crate) struct Overview {
    open: bool,
    /// What was shown when it began to leave (drawn until the zoom is back in the page).
    frozen: Option<State>,
    query: String,
    focus: Option<ViewId>,
    from_plus: bool,
    /// Wanted after the next kit frame: the search field's focus, the active card in view.
    focus_search: bool,
    scroll_to_focus: bool,
    /// Thumbnails registered with the kit: view → (image id).
    thumbs: HashMap<ViewId, u64>,
    /// The size of the thumbnails that need cropping to the card (see [`Card::cover`]).
    covers: HashMap<ViewId, [f32; 2]>,
    /// Site icons registered with the kit.
    icons: HashSet<u64>,
    /// Capture aid: the pointer rests on this card.
    hover_aid: Option<usize>,
    /// The tab that became the active one while the overview covered the page: its view is
    /// shown (unhidden, sized) once the zoom has ended, not while it moves.
    pending_show: Option<ViewId>,
}

impl Overview {
    /// The overview covers the page (open, or zooming back into it).
    pub(crate) fn is_open(&self) -> bool {
        self.open || self.frozen.is_some()
    }

    /// Remembers that `view` must be shown when the overview has gone.
    pub(crate) fn defer_show(&mut self, view: ViewId) {
        self.pending_show = Some(view);
    }

    /// The view to show now that the overview has gone (once).
    pub(crate) fn take_pending_show(&mut self) -> Option<ViewId> {
        self.pending_show.take()
    }
}

/// An image id of the overview's (its own namespace: other screens drop theirs freely).
fn image_id(kind: &str, view: &wgpu::TextureView) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ("overview", kind).hash(&mut h);
    view.hash(&mut h);
    h.finish()
}

/// Whether every word of `query` (lower case) is in one of `haystacks` (lower case).
fn matches(query: &str, haystacks: &[&str]) -> bool {
    query.split_whitespace().all(|word| haystacks.iter().any(|h| h.contains(word)))
}

fn is_blank(url: &str) -> bool {
    url.is_empty() || url == "about:blank"
}

/// Cards of a frozen state take the pictures registered now (a tab's frame texture may have
/// been replaced meanwhile: the old image id is gone and its card would flash empty).
fn refresh_images(cards: &mut [Card], thumbs: &HashMap<ViewId, u64>, covers: &HashMap<ViewId, [f32; 2]>) {
    for c in cards {
        if let Some(id) = thumbs.get(&c.view) {
            c.image = Some(*id);
            c.cover = covers.get(&c.view).copied();
        }
    }
}

pub(crate) fn state(b: &Browser) -> State {
    let o = &b.overview;
    if let Some(frozen) = &o.frozen {
        // What it showed, with the pictures as they are now: a tab's frame texture may have
        // been replaced since, and the zoom must not lose its picture for a frame.
        let mut state = State { query: o.query.clone(), ..frozen.clone() };
        refresh_images(&mut state.cards, &o.thumbs, &o.covers);
        state.others.iter_mut().for_each(|s| refresh_images(&mut s.cards, &o.thumbs, &o.covers));
        return state;
    }
    if !o.open {
        return State::default();
    }
    let page = b.page_rect();
    let mut tint = crate::page_color::TintParams::from_config(&b.config.appearance);
    tint.mode = axion_config::TintMode::Dominant;
    let card = |t: &crate::tabs::Tab, active: bool| Card {
        view: t.view,
        title: t.label(),
        icon: t.icon_page().and_then(|u| b.favicons.get(u)).map(|(view, _)| image_id("icon", &view)),
        fallback: t.fallback_icon(),
        image: o.thumbs.get(&t.view).copied(),
        cover: o.covers.get(&t.view).copied(),
        blank: is_blank(&t.url),
        color: b.page_colors.color(t.view, &tint),
        active,
    };
    let query = o.query.trim().to_lowercase();
    let wanted = |t: &crate::tabs::Tab, set_name: &str| {
        query.is_empty()
            || matches(&query, &[&t.label().to_lowercase(), &t.url.to_lowercase(), &set_name.to_lowercase()])
    };
    // The pill's normal segment names the normal tabs' set, shown or parked.
    let tabs = &b.tabs;
    let shown = tabs.current_set();
    let normal = if b.private_mode { &b.parked } else { tabs };
    let (title, icon) = if b.private_window {
        (tr("Private").to_owned(), None)
    } else {
        match normal.current_set().and_then(|id| normal.group(id)) {
            Some(g) => (crate::chrome::group_title(g), Some(g.icon.icon())),
            None => (tr_n("{n} Tab", "{n} Tabs", normal.len()), None),
        }
    };
    let color = shown.and_then(|id| tabs.group(id)).filter(|_| !b.private_mode).map(|g| g.color.color());
    let set_name = if color.is_some() { title.as_str() } else { "" };
    let cards = tabs
        .all()
        .iter()
        .enumerate()
        .filter(|(_, t)| wanted(t, set_name))
        .map(|(i, t)| card(t, i == tabs.active_index()))
        .collect();
    // A search finds the other sets' tabs too (not private ones from the normal tabs).
    let mut others = Vec::new();
    if !query.is_empty() && !b.private_mode {
        let sets = std::iter::once(None).chain(tabs.groups().iter().map(|g| Some(g.id)));
        for set in sets.filter(|&s| s != shown) {
            let (name, color, icon) = match set.and_then(|id| tabs.group(id)) {
                Some(g) => (crate::chrome::group_title(g), Some(g.color.color()), Some(g.icon.icon())),
                None => (tr("Tabs").to_owned(), None, None),
            };
            let group_name = if set.is_some() { name.as_str() } else { "" };
            let cards: Vec<Card> =
                tabs.set_tabs(set).iter().filter(|t| wanted(t, group_name)).map(|t| card(t, false)).collect();
            if !cards.is_empty() {
                others.push(Section { title: name, color, icon, cards });
            }
        }
    }
    let t = &b.config.controls.overview;
    let aspect = (page.size.x / page.size.y.max(1.0)).clamp(t.min_aspect, t.max_aspect.max(t.min_aspect));
    State {
        shown: true,
        open: true,
        area: page,
        title,
        icon,
        private: b.private_mode,
        private_window: b.private_window,
        query: o.query.clone(),
        cards,
        others,
        focus: o.focus,
        from_plus: o.from_plus,
        aspect,
        middle_click_closes: b.config.tabs.middle_click_closes_tab,
    }
}

/// The grid's columns and card size for a width (pt).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    pub columns: usize,
    pub card_width: f32,
    pub thumb_height: f32,
    /// The room at each side.
    pub side: f32,
}

pub(crate) fn grid(width: f32, aspect: f32, t: &axion_config::Overview) -> Grid {
    let max_columns = (t.max_columns as usize).max(1);
    let available = (width - 2.0 * t.margin).max(t.card_min_width);
    let fits = ((available + t.column_gap) / (t.card_min_width + t.column_gap)).floor() as usize;
    let columns = fits.clamp(1, max_columns);
    let card_width = ((available - t.column_gap * (columns - 1) as f32) / columns as f32)
        .min(t.card_max_width)
        .max(1.0)
        .floor();
    let grid_width = card_width * columns as f32 + t.column_gap * (columns - 1) as f32;
    Grid {
        columns,
        card_width,
        thumb_height: (card_width / aspect.max(0.1)).round(),
        side: ((width - grid_width) / 2.0).max(0.0).floor(),
    }
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    let target = if s.open { 1.0 } else { 0.0 };
    // Reduce Motion: no zoom, the grid fades in over the page (and out) instead.
    let moves = ui.theme().motion.moves();
    let zoom = if moves {
        ui.animated(ZOOM, target, MotionToken::Overview)
    } else {
        let fade = ui.theme().theme.motion.overview_reduced.max(0.0);
        ui.animated_exact(ZOOM, target, axion_kit::Motion::linear(fade))
    };
    if !s.shown {
        return;
    }
    // Everything but the page fades with the zoom.
    let fade = zoom.clamp(0.0, 1.0);
    let t = ui.theme().theme.controls.overview.clone();
    let g = grid(s.area.size.x, s.aspect, &t);
    let area = s.area;
    let button = ControlSize::Large;
    // The two buttons at the right fix the width of both side zones: the pill is centred.
    let zone = 2.0 * ui.theme().size(button).height + t.button_gap;
    // The tab the page zooms out of / into: its thumbnail's key (laid out last frame).
    let mut focus_thumb: Option<KeyId> = None;
    let mut plus_key: Option<KeyId> = None;
    let ghost = zoom < 1.0 - SETTLED || !s.open;
    // The grid's parts fade in while the page zooms; under Reduce Motion the whole grid fades
    // over the page, which stays under it.
    let (part_alpha, root_alpha) = if moves { (fade, 1.0) } else { (1.0, fade) };
    if ghost && !moves {
        ghost_card(ui, s, zoom, None, &t, false);
    }
    let mut root = ui
        .column(ROOT, |ui| {
            ui.row("header", |ui| {
                ui.row("left", |ui| {
                    let more = ui
                        .button("more")
                        .icon(Icon::More)
                        .size(button)
                        .glass(Level::CHROME)
                        .tooltip(tr("Tab Set Options"));
                    let id = more.id();
                    if more.clicked() {
                        let at = ui.rect_of(id).map_or(Vec2::ZERO, |r| Vec2::new(r.x, r.y + r.h));
                        ui.send(ScreenMsg::Overview(Msg::More(at)));
                    }
                })
                .width(zone)
                .shrink(1.0)
                .min_width(0.0)
                .align(Align::Center);
                set_pill(ui, s);
                ui.row("right", |ui| {
                    let plus = ui
                        .button("new-tab")
                        .icon(Icon::Plus)
                        .size(button)
                        .glass(Level::CHROME)
                        .tooltip(tr("New Tab"))
                        .on_click(ScreenMsg::Overview(Msg::NewTab));
                    plus_key = Some(plus.id());
                    drop(plus);
                    ui.button("done")
                        .icon(Icon::Check)
                        .size(button)
                        .glass(Level::CHROME)
                        .prominent()
                        .tooltip(tr("Done"))
                        .on_click(ScreenMsg::Overview(Msg::Done));
                })
                .width(zone)
                .shrink(1.0)
                .min_width(0.0)
                .gap(t.button_gap)
                .align(Align::Center)
                .justify(Justify::End);
            })
            .height(t.header_height)
            .padding_x(g.side)
            .gap(t.button_gap)
            .align(Align::Center)
            .justify(Justify::SpaceBetween)
            .opacity(part_alpha);
            ui.row("search-row", |ui| {
                ui.search_field("search", &mut s.query)
                    .placeholder(tr("Search Tabs"))
                    .control_size(button)
                    .on_submit(ScreenMsg::Overview(Msg::Submit))
                    .fill_width();
            })
            .height(t.search_height)
            .padding_x(g.side)
            .align(Align::Center)
            .opacity(part_alpha);
            let searching = !s.query.trim().is_empty();
            ui.scroll_view("grid", |ui| {
                ui.column("cards", |ui| {
                    let hide = if ghost && moves { s.focus } else { None };
                    for (row, chunk) in s.cards.chunks(g.columns).enumerate() {
                        ui.row(("row", row as u64), |ui| {
                            for c in chunk {
                                let thumb = card(
                                    ui,
                                    c,
                                    &g,
                                    &t,
                                    s.middle_click_closes,
                                    hide == Some(c.view),
                                    part_alpha,
                                );
                                if s.focus == Some(c.view) {
                                    focus_thumb = Some(thumb);
                                }
                            }
                        })
                        .gap(t.column_gap);
                    }
                    if searching && s.cards.is_empty() && s.others.is_empty() {
                        ui.row("none", |ui| {
                            ui.label(tr("No Results")).text_role(TextRole::Title3).secondary();
                        })
                        .height(g.thumb_height)
                        .justify(Justify::Center)
                        .align(Align::Center);
                    }
                    for (i, section) in s.others.iter().enumerate() {
                        ui.row(("set", i as u64), |ui| {
                            if let (Some(c), Some(icon)) = (section.color, section.icon) {
                                let size = t.favicon_size;
                                let n = ui.element("glyph").width(size).height(size).shrink(0.0).node();
                                let color = Ink::Rgba(rgba(c));
                                ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color });
                            }
                            ui.label(&section.title).text_role(TextRole::Headline).secondary();
                        })
                        .gap(t.favicon_gap)
                        .align(Align::Center)
                        .height(t.title_height);
                        for (row, chunk) in section.cards.chunks(g.columns).enumerate() {
                            ui.row(("set-row", (i as u64) << 32 | row as u64), |ui| {
                                for c in chunk {
                                    card(ui, c, &g, &t, s.middle_click_closes, false, part_alpha);
                                }
                            })
                            .gap(t.column_gap);
                        }
                    }
                })
                .gap(t.row_gap)
                .padding_x(g.side)
                .width(area.size.x);
                ui.element("bottom").height(t.bottom_padding).width(0.0);
            })
            .grow(1.0);
        })
        .at([area.origin.x, area.origin.y])
        .width(area.size.x)
        .height(area.size.y)
        .clip()
        .sense(Sense::HOVER)
        .opacity(root_alpha);
    let node = root.node();
    root.ui().paint(node, PaintOp::Fill { color: ColorRole::WindowBackground.into(), inset: 0.0 });
    drop(root);

    if ghost && moves {
        ghost_card(ui, s, zoom, if s.from_plus { plus_key } else { focus_thumb }, &t, true);
    }
}

/// The set pill: a segmented glass capsule "Private | N Tabs" with the shown set selected (a
/// private window has its one segment only).
fn set_pill(ui: &mut Ui<ScreenMsg>, s: &State) {
    let private = tr("Private");
    let labels: Vec<&str> = if s.private_window { vec![private] } else { vec![private, s.title.as_str()] };
    let icons: Vec<Icon> = if s.private_window {
        vec![Icon::Hand]
    } else {
        vec![Icon::Hand, s.icon.unwrap_or(Icon::TabOverview)]
    };
    let current = if s.private_window || s.private { 0 } else { 1 };
    let mut chosen = current;
    ui.segmented("sets", &mut chosen, &labels).icons(&icons).toolbar();
    if chosen != current {
        ui.send(ScreenMsg::Overview(Msg::ShowPrivate(chosen == 0)));
    }
}

/// A card: the thumbnail (full bleed, the close button in its top-right corner) over the
/// favicon and title centred. Returns the thumbnail's key. `hidden`: the zoom draws its
/// picture.
fn card(
    ui: &mut Ui<ScreenMsg>,
    c: &Card,
    g: &Grid,
    t: &axion_config::Overview,
    middle_closes: bool,
    hidden: bool,
    alpha: f32,
) -> KeyId {
    let key = ("card", c.view.0 as u64);
    let line = ui.theme().text_style(TextRole::Callout).leading;
    let view = c.view;
    let mut thumb_key = ui.parent_key().child(&key);
    let b = ui
        .column(key, |ui| {
            let mut thumb = ui
                .element("thumb")
                .width(g.card_width)
                .height(g.thumb_height)
                .shrink(0.0)
                .corner(Corner::Radius(t.card_radius))
                .clip();
            thumb_key = thumb.id();
            let n = thumb.node();
            let ui = thumb.ui();
            let s = t.card_shadow;
            ui.paint(
                n,
                PaintOp::Shadow {
                    offset_y: s.offset_y,
                    blur: s.blur,
                    color: Ink::Rgba([0.0, 0.0, 0.0, s.opacity]),
                },
            );
            let fill = match (c.image, c.color) {
                (None, Some([r, g, b])) => Ink::Rgba([r, g, b, 1.0]),
                _ => ColorRole::ContentBackground.into(),
            };
            ui.paint(n, PaintOp::Fill { color: fill, inset: 0.0 });
            match c.image {
                Some(id) if !hidden => paint_picture(ui, n, id, c.cover, [g.card_width, g.thumb_height]),
                _ if hidden || c.blank => {}
                _ => placeholder(ui, n, c, t),
            }
            if !hidden {
                ui.with_parent(n, |ui| close_button(ui, view, g.card_width, t));
            }
            ui.row("caption", |ui| {
                if let Some(icon) = c.icon {
                    let mut img = ui
                        .element("icon")
                        .width(t.favicon_size)
                        .height(t.favicon_size)
                        .shrink(0.0)
                        .corner(Corner::Radius(t.favicon_radius));
                    let n = img.node();
                    img.ui().paint(n, PaintOp::Image { id: icon, opacity: 1.0 });
                }
                ui.row("text", |ui| {
                    ui.label(&c.title).text_role(TextRole::Callout);
                })
                .shrink(1.0)
                .min_width(0.0)
                .height(line)
                .clip();
            })
            .height(t.title_height)
            .gap(t.favicon_gap)
            .align(Align::Center)
            .justify(Justify::Center);
        })
        .width(g.card_width)
        .shrink(0.0)
        .gap(t.title_gap)
        .sense(Sense::CLICK)
        .opacity(alpha);
    let r = b.response();
    if r.clicked() {
        ui.send(ScreenMsg::Overview(Msg::Select(view)));
    }
    if middle_closes && r.middle_click().is_some() {
        ui.send(ScreenMsg::Overview(Msg::Close(view)));
    }
    if let Some([x, y]) = r.context_click() {
        ui.send(ScreenMsg::Overview(Msg::Menu(view, Vec2::new(x, y))));
    }
    thumb_key
}

/// A tab's picture filling `node` (`frame` pt): whole, or (`cover`: its size in px) the middle of
/// it, cut to the frame's shape like CSS `cover`.
fn paint_picture(
    ui: &mut Ui<ScreenMsg>,
    node: axion_kit::NodeId,
    id: u64,
    cover: Option<[f32; 2]>,
    frame: [f32; 2],
) {
    match cover {
        Some(image) => {
            let uv = axion_kit::controls::picture::cover_uv(image, frame);
            ui.paint(node, PaintOp::ImagePart { id, opacity: 1.0, uv });
        }
        None => ui.paint(node, PaintOp::Image { id, opacity: 1.0 }),
    }
}

/// A card without a picture: the site's icon (or a globe) in the middle of the page colour.
fn placeholder(ui: &mut Ui<ScreenMsg>, thumb: axion_kit::NodeId, c: &Card, t: &axion_config::Overview) {
    let size = t.placeholder_icon;
    let icon_radius = size * t.favicon_radius / t.favicon_size;
    ui.with_parent(thumb, |ui| {
        ui.row("placeholder", |ui| match c.icon {
            Some(id) => {
                let mut img = ui.element("icon").width(size).height(size).corner(Corner::Radius(icon_radius));
                let n = img.node();
                img.ui().paint(n, PaintOp::Image { id, opacity: 1.0 });
            }
            None => {
                let mut glyph = ui.element("icon").width(size).height(size);
                let n = glyph.node();
                glyph.ui().paint(
                    n,
                    PaintOp::Icon {
                        icon: c.fallback,
                        weight: Weight::Regular,
                        size,
                        color: ColorRole::TertiaryLabel.into(),
                    },
                );
            }
        })
        .fill_width()
        .fill_height()
        .align(Align::Center)
        .justify(Justify::Center);
    });
}

/// The close button in a card's top-right corner: a small dark translucent circle, always
/// there (as on the iPad).
fn close_button(ui: &mut Ui<ScreenMsg>, view: ViewId, card_width: f32, t: &axion_config::Overview) {
    let mut b = ui.element("close").width(t.close_size).height(t.close_size).circle().sense(Sense::CLICK);
    let node = b.node();
    let look = interaction(b.ui(), node);
    {
        let ui = b.ui();
        let st = ui.style_mut(node);
        st.position = axion_ui::taffy::Position::Absolute;
        st.inset.left =
            axion_ui::taffy::LengthPercentageAuto::length(card_width - t.close_size - t.close_inset);
        st.inset.top = axion_ui::taffy::LengthPercentageAuto::length(t.close_inset);
        let opacity = (t.close_opacity + 0.25 * look.hover + 0.15 * look.press.clamp(0.0, 1.0)).min(1.0);
        ui.paint(node, PaintOp::Fill { color: Ink::Rgba([0.0, 0.0, 0.0, opacity]), inset: 0.0 });
        ui.paint(
            node,
            PaintOp::Icon {
                icon: Icon::X,
                weight: Weight::Bold,
                size: t.close_glyph,
                color: Ink::Rgba([1.0, 1.0, 1.0, 0.92]),
            },
        );
    }
    b.tooltip(tr("Close Tab")).on_click(ScreenMsg::Overview(Msg::Close(view))).response();
}

/// The rectangle of the page's picture while the zoom is at `k` (0: the page, 1: its card):
/// one continuous move and resize between the two. Exactly `page` at 0 and `card` at 1.
pub(crate) fn zoom_rect(page: Frame, card: Frame, k: f32) -> Frame {
    let k = k.max(0.0);
    let lerp = |a: f32, b: f32| a + (b - a) * k;
    Frame::new(
        lerp(page.origin.x, card.origin.x),
        lerp(page.origin.y, card.origin.y),
        lerp(page.size.x, card.size.x).max(0.0),
        lerp(page.size.y, card.size.y).max(0.0),
    )
}

/// The page on its way into (or out of) its card: its picture between the page's place
/// (`zoom` 0) and the card's thumbnail (1), clipped to the overview. `moves` is false under
/// Reduce Motion: the picture stays in the page's place, under the fading grid.
fn ghost_card(
    ui: &mut Ui<ScreenMsg>,
    s: &State,
    zoom: f32,
    target: Option<KeyId>,
    t: &axion_config::Overview,
    moves: bool,
) {
    let area = s.area;
    let scroll = scroll_offset_of(ui, Ui::<ScreenMsg>::key_for(GRID));
    let to = target
        .and_then(|k| ui.rect_of(k))
        .map(|r| Frame::new(r.x, r.y - scroll, r.w, r.h))
        // Not laid out yet (the first frame): the page's own place, so it does not jump.
        .unwrap_or(area);
    let rect = if moves { zoom_rect(area, to, zoom) } else { area };
    let focus =
        s.cards.iter().chain(s.others.iter().flat_map(|o| &o.cards)).find(|c| Some(c.view) == s.focus);
    let image = if s.from_plus { None } else { focus.and_then(|c| c.image) };
    let color = focus.and_then(|c| c.color);
    let ghost_radius = if moves { t.card_radius * zoom.clamp(0.0, 1.0) } else { 0.0 };
    ui.column("overview-ghost", |ui| {
        let mut b = ui
            .element("page")
            .width(rect.size.x)
            .height(rect.size.y)
            .corner(Corner::Radius(ghost_radius))
            .clip();
        let n = b.node();
        let ui = b.ui();
        // Placed inside the overview (`at` would float above its clip, in window pt).
        let st = ui.style_mut(n);
        st.position = axion_ui::taffy::Position::Absolute;
        st.inset.left = axion_ui::taffy::LengthPercentageAuto::length(rect.origin.x - area.origin.x);
        st.inset.top = axion_ui::taffy::LengthPercentageAuto::length(rect.origin.y - area.origin.y);
        // A tab without a picture: its page colour, not a white flash.
        let fill = match color {
            Some([r, g, b]) if image.is_none() => Ink::Rgba([r, g, b, 1.0]),
            _ => ColorRole::ContentBackground.into(),
        };
        ui.paint(n, PaintOp::Fill { color: fill, inset: 0.0 });
        if let Some(id) = image {
            paint_picture(ui, n, id, focus.and_then(|c| c.cover), [rect.size.x, rect.size.y]);
        }
    })
    .at([area.origin.x, area.origin.y])
    .width(area.size.x)
    .height(area.size.y)
    .clip();
}

impl Browser {
    /// Opens the overview (the page zooms into its card), or brings the search field back.
    pub(in crate::browser) fn open_overview(&mut self) {
        if self.is_locked() {
            // Locked private tabs are never shown: the password first.
            self.show_unlock_alert();
            return;
        }
        if self.overview.open {
            self.overview.focus_search = true;
            return;
        }
        self.close_playlist();
        self.close_popups();
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, false);
        }
        self.end_address_editing();
        // The native start page is hidden from now on: its card is a picture of it as it is now.
        self.snapshot_start_page();
        let o = &mut self.overview;
        o.open = true;
        o.frozen = None;
        o.query.clear();
        o.focus = self.tabs.active().map(|t| t.view);
        o.from_plus = false;
        o.focus_search = true;
        o.scroll_to_focus = true;
        // Every tab gets a picture: the hidden ones are sized like the page.
        let size = self.view_size();
        for view in self.tabs.all().iter().map(|t| t.view) {
            self.engine.resize(view, size);
        }
        self.sync_overview_images();
        self.kit.invalidate();
        self.idle_redraw_at = None;
        tracing::info!("tab overview opened");
    }

    /// Leaves the overview into `view`'s tab (showing its set if needed): its card grows into
    /// the page.
    pub(in crate::browser) fn close_overview_into(&mut self, view: Option<ViewId>) {
        if !self.overview.open {
            return;
        }
        let frozen = self.kit_view.as_ref().map(|v| v.overview.clone()).filter(|s| s.shown);
        if let Some(view) = view {
            self.show_view(view);
        }
        let o = &mut self.overview;
        o.open = false;
        o.focus = view.or(o.focus);
        o.frozen =
            Some(State { open: false, focus: o.focus, from_plus: o.from_plus, ..frozen.unwrap_or_default() });
        self.leave_overview_focus();
        if let Some(view) = self.active_view() {
            self.engine.set_focus(view, true);
        }
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }

    /// Leaves the overview at once, no zoom (locked private tabs, a capture of the page).
    pub(in crate::browser) fn close_overview_instantly(&mut self) {
        if !self.overview.is_open() {
            return;
        }
        self.overview.open = false;
        self.overview.frozen = None;
        self.show_pending_view();
        self.leave_overview_focus();
        self.sync_overview_images();
        self.kit.invalidate();
    }

    /// The zoom has ended: the tab that became active meanwhile gets its view shown and sized
    /// (its picture stays the same one, the page paints into it).
    fn show_pending_view(&mut self) {
        let Some(view) = self.overview.take_pending_show() else { return };
        if self.active_view() != Some(view) {
            return;
        }
        self.engine.set_hidden(view, false);
        self.engine.resize(view, self.view_size());
        self.engine.set_focus(view, true);
        self.engine.request_frame(view);
    }

    /// The search field gives the keyboard back.
    fn leave_overview_focus(&mut self) {
        let search = Ui::<ScreenMsg>::key_for(SEARCH);
        if self.kit.ui_ref().focused() == Some(search) {
            self.kit.set_focus(None);
        }
    }

    /// Escape: clears the search, else leaves into the shown tab.
    pub(in crate::browser) fn overview_escape(&mut self) -> bool {
        if !self.overview.open {
            return false;
        }
        if !self.overview.query.is_empty() {
            self.overview.query.clear();
            self.kit.invalidate();
        } else {
            let view = self.active_view();
            self.close_overview_into(view);
        }
        true
    }

    /// The overview button, its keys: open, or leave into the shown tab.
    pub(in crate::browser) fn toggle_overview(&mut self) {
        if self.overview.open {
            let view = self.active_view();
            self.close_overview_into(view);
        } else {
            self.open_overview();
        }
    }

    pub(super) fn overview_message(&mut self, msg: Msg) {
        match msg {
            Msg::Select(view) => self.close_overview_into(Some(view)),
            Msg::Close(view) => {
                let private = self.private_mode;
                self.close_tab_in(private, view);
                // The shown set changed (its last tab gave way to a new one).
                if self.overview.focus == Some(view) {
                    self.overview.focus = self.active_view();
                }
            }
            Msg::Menu(view, at) => self.open_card_menu(view, at),
            Msg::Done => {
                let view = self.active_view();
                self.close_overview_into(view);
            }
            Msg::ShowPrivate(private) => {
                if private != self.private_mode && !self.private_window {
                    self.show_group(private);
                    if self.is_locked() {
                        // Locked private tabs are never shown.
                        self.close_overview_instantly();
                    } else {
                        self.overview.focus = self.active_view();
                        self.overview.scroll_to_focus = true;
                    }
                    self.kit.invalidate();
                }
            }
            Msg::More(at) => self.open_set_menu(at),
            Msg::NewTab => {
                let home = self.config.general.effective_homepage().to_owned();
                if let Err(e) = self.open_tab(&home, true) {
                    tracing::error!("opening a new tab failed: {e:#}");
                    return;
                }
                self.overview.from_plus = true;
                let view = self.active_view();
                self.close_overview_into(view);
            }
            Msg::Submit => {
                let first = self.kit_view.as_ref().and_then(|v| {
                    v.overview.cards.iter().chain(v.overview.others.iter().flat_map(|o| &o.cards)).next()
                });
                if let Some(view) = first.map(|c| c.view) {
                    self.close_overview_into(Some(view));
                }
            }
        }
    }

    /// The "more" button's menu: the shown set's commands (as the sidebar's set row has them),
    /// opening at `at` (pt).
    fn open_set_menu(&mut self, at: Vec2) {
        use crate::context_menu::{TabMenuInfo, group_items};
        let private = self.private_mode;
        let group = self.group(private);
        let Some(tab) = group.active() else { return };
        let info = TabMenuInfo {
            pinned: tab.pinned,
            muted: tab.muted,
            private,
            others: group.all().iter().any(|t| !t.pinned && t.view != tab.view),
            right: false,
            can_reopen: group.has_closed(),
            can_bookmark: self.store.is_some(),
            ..Default::default()
        };
        let view = tab.view;
        let items = group_items(info, &self.keymap);
        self.close_other_menus();
        self.context_tab = Some((view, private));
        self.menu_target = None;
        self.context_menus.open(crate::menu::MenuAnchor::Point(at), items, crate::menu::MenuOwner::Chrome);
    }

    /// The search text after a kit frame. Returns whether it changed.
    pub(super) fn overview_query_changed(&mut self, query: String) -> bool {
        if !self.overview.open || query == self.overview.query {
            return false;
        }
        self.overview.query = query;
        true
    }

    /// Before the kit builds: the thumbnails and site icons it shows are registered with the
    /// kit's compositor (again when a tab's frame texture changed), the others dropped.
    pub(super) fn sync_overview_images(&mut self) {
        let shown = self.overview.is_open();
        let mut thumbs: HashMap<ViewId, u64> = HashMap::new();
        let mut covers: HashMap<ViewId, [f32; 2]> = HashMap::new();
        let mut icons: HashSet<u64> = HashSet::new();
        if shown {
            // A start tab's web view is hidden behind the native page and has no picture: its card
            // shows the snapshot of the page taken when the overview opened (else the wallpaper).
            let native = self.config.home.native;
            let tabs: Vec<(ViewId, String)> = self.tabs.every().map(|t| (t.view, t.url.clone())).collect();
            let failed: HashSet<ViewId> =
                self.tabs.every().filter(|t| t.error.is_some()).map(|t| t.view).collect();
            for (view, url) in tabs {
                let start =
                    native && crate::home::is_home_url(&url) && !super::super::start::wants_html(&url);
                let picture = if start {
                    self.start_card_picture(view).map(|(v, size, cropped)| {
                        if cropped {
                            covers.insert(view, [size.0 as f32, size.1 as f32]);
                        }
                        let srgb = v.texture().format().is_srgb();
                        (v, srgb)
                    })
                } else {
                    self.engine.frame(view).map(|f| (self.overview_views.view(view, &f.texture), false))
                };
                if let Some((texture, srgb)) = picture {
                    let id = image_id("thumb", &texture);
                    if self.overview.thumbs.get(&view) != Some(&id) {
                        self.kit.set_image(id, texture, srgb);
                    }
                    thumbs.insert(view, id);
                }
                if let Some((texture, _)) = self.favicons.get(&url).filter(|_| !failed.contains(&view)) {
                    let id = image_id("icon", &texture);
                    if !self.overview.icons.contains(&id) && !icons.contains(&id) {
                        let srgb = texture.texture().format().is_srgb();
                        self.kit.set_image(id, texture, srgb);
                    }
                    icons.insert(id);
                }
            }
        } else {
            self.overview_views.clear();
            self.start_ui.card_snapshots.clear();
        }
        let kept: HashSet<u64> = thumbs.values().copied().collect();
        for (_, id) in self.overview.thumbs.drain() {
            if !kept.contains(&id) {
                self.kit.remove_image(id);
            }
        }
        for id in self.overview.icons.drain() {
            if !icons.contains(&id) {
                self.kit.remove_image(id);
            }
        }
        self.overview.thumbs = thumbs;
        self.overview.covers = covers;
        self.overview.icons = icons;
    }

    /// After a kit frame: the zoom back into the page ends the overview; the search field gets
    /// the keyboard and the active card comes into view once they are built. Returns whether
    /// the kit must build again.
    pub(super) fn overview_after_kit(&mut self) -> bool {
        if self.overview.frozen.is_some() {
            let zoom =
                self.kit.ui_ref().state(Ui::<ScreenMsg>::key_for(ZOOM)).map_or(0.0, |s| s.value.value());
            if zoom <= SETTLED {
                self.overview.frozen = None;
                self.overview.from_plus = false;
                self.show_pending_view();
                self.sync_overview_images();
                self.update_layout();
                tracing::info!("tab overview closed");
                return true;
            }
            return false;
        }
        if !self.overview.open {
            return false;
        }
        let mut again = false;
        let search = Ui::<ScreenMsg>::key_for(SEARCH);
        if self.overview.focus_search && self.kit.ui_ref().key_path(search).is_some() {
            self.overview.focus_search = false;
            self.kit.set_focus(Some(search));
            again = true;
        }
        if self.overview.scroll_to_focus && self.scroll_overview_to_focus() {
            self.overview.scroll_to_focus = false;
            again = true;
        }
        if let Some(i) = self.overview.hover_aid {
            let card = self.kit_view.as_ref().and_then(|v| v.overview.cards.get(i)).map(|c| c.view);
            if let Some(rect) = card.and_then(|v| self.overview_card_rect(v)) {
                let p = Vec2::new(rect.origin.x + rect.size.x * 0.5, rect.origin.y + rect.size.y * 0.5);
                if self.kit.ui_ref().pointer() != Some([p.x, p.y]) {
                    self.kit.pointer_moved(p, true);
                    again = true;
                }
            }
        }
        again
    }

    /// The card of `view` as laid out (pt, scrolled), if built.
    fn overview_card_rect(&self, view: ViewId) -> Option<Frame> {
        let ui = self.kit.ui_ref();
        let scroll = scroll_offset_of(ui, Ui::<ScreenMsg>::key_for(GRID));
        let card = format!("card-{}", view.0);
        let key = ui.key_paths().into_iter().find(|p| p.ends_with(&card) && p.starts_with(CONTENT))?;
        let r = ui.rect_of(Ui::<ScreenMsg>::key_for(&key))?;
        Some(Frame::new(r.x, r.y - scroll, r.w, r.h))
    }

    /// Scrolls the grid so the focused card sits in view. Returns whether it is laid out.
    fn scroll_overview_to_focus(&mut self) -> bool {
        let Some(view) = self.overview.focus else { return true };
        let ui = self.kit.ui_ref();
        let grid = Ui::<ScreenMsg>::key_for(GRID);
        let (Some(port), Some(content)) = (ui.rect_of(grid), ui.rect_of(Ui::<ScreenMsg>::key_for(CONTENT)))
        else {
            return false;
        };
        let scroll = scroll_offset_of(ui, grid);
        let Some(card) = self.overview_card_rect(view) else { return true };
        let top = card.origin.y + scroll - port.y;
        let max = (content.h - port.h).max(0.0);
        let offset = (top - (port.h - card.size.y) * 0.5).clamp(0.0, max);
        if (offset - scroll).abs() > 0.5
            && let Some(state) = self.kit.ui().state_mut(grid)
        {
            state.value.set(offset);
            self.kit.invalidate();
        }
        true
    }

    /// A key while the overview is open and no field has the keyboard: the search field takes
    /// it (typing searches at once, no click needed).
    pub(in crate::browser) fn overview_type(&mut self, event: &winit::event::KeyEvent) {
        if !self.overview.open {
            return;
        }
        let Some(chord) = crate::input::chord(event, self.modifiers) else { return };
        self.kit.set_focus(Some(Ui::<ScreenMsg>::key_for(SEARCH)));
        let text = (!self.modifiers.ctrl && !self.modifiers.logo).then_some(event.text.as_deref()).flatten();
        self.kit.key(chord, event.state.is_pressed(), text);
        self.idle_redraw_at = None;
    }

    /// Capture aids: "overview-search:TEXT" searches, "overview-hover:N" rests the pointer on
    /// card N, "overview-close:N" closes card N's tab. Returns whether `what` was one.
    pub(in crate::browser) fn overview_capture_aid(&mut self, what: &str) -> bool {
        if let Some(n) = what.strip_prefix("overview-close:") {
            let card = self.kit_view.as_ref().zip(n.parse::<usize>().ok());
            if let Some(view) = card.and_then(|(v, i)| v.overview.cards.get(i)).map(|c| c.view) {
                self.overview_message(Msg::Close(view));
            }
            return true;
        }
        if let Some(text) = what.strip_prefix("overview-search:") {
            if !self.overview.open {
                self.open_overview();
            }
            self.overview.query = text.to_owned();
            self.kit.invalidate();
            return true;
        }
        if let Some(n) = what.strip_prefix("overview-hover:") {
            if !self.overview.open {
                self.open_overview();
            }
            self.overview.hover_aid = n.parse().ok();
            self.kit.invalidate();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use axion_config::Config;

    use super::*;

    #[test]
    fn the_grid_fits_up_to_four_columns_and_centres() {
        let t = Config::default().controls.overview;
        let wide = grid(1440.0, 1.6, &t);
        assert_eq!(wide.columns, 4);
        assert!(wide.card_width <= t.card_max_width);
        let used = wide.card_width * 4.0 + t.column_gap * 3.0;
        assert!((wide.side * 2.0 + used - 1440.0).abs() <= 2.0, "{wide:?}");
        let narrow = grid(500.0, 1.6, &t);
        assert_eq!(narrow.columns, 1);
        assert!(narrow.side >= 0.0);
        let tiny = grid(100.0, 1.6, &t);
        assert_eq!(tiny.columns, 1);
        assert!((tiny.thumb_height - (tiny.card_width / 1.6).round()).abs() < 0.01);
    }

    #[test]
    fn search_words_match_anywhere() {
        assert!(matches("git hub", &["github - home", "https://github.com"]));
        assert!(matches("work", &["inbox", "mail.example", "work"]));
        assert!(!matches("rust axion", &["rust", "lang"]));
        assert!(matches("", &["anything"]));
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Frame {
        Frame::new(x, y, w, h)
    }

    #[test]
    fn the_zoom_starts_exactly_at_the_page_ends_exactly_at_the_card_and_never_jumps() {
        let page = rect(0.0, 100.0, 1200.0, 700.0);
        let card = rect(310.0, 420.0, 280.0, 164.0);
        assert_eq!(zoom_rect(page, card, 0.0), page);
        assert_eq!(zoom_rect(page, card, 1.0), card);
        // Monotone: the width and the corner only ever shrink on the way in.
        let mut last = zoom_rect(page, card, 0.0);
        for i in 1..=100 {
            let r = zoom_rect(page, card, i as f32 / 100.0);
            assert!(r.size.x <= last.size.x && r.size.y <= last.size.y, "{i}: {r:?}");
            assert!((r.size.x - last.size.x).abs() < 20.0, "no jump at {i}");
            last = r;
        }
    }

    #[test]
    fn a_frozen_overview_takes_the_current_pictures() {
        let card = |view: u32, image: Option<u64>| Card {
            view: ViewId(view),
            title: String::new(),
            icon: None,
            fallback: Icon::Globe,
            image,
            cover: Some([1.0, 1.0]),
            blank: false,
            color: None,
            active: false,
        };
        let mut cards = vec![card(1, Some(10)), card(2, None), card(3, Some(30))];
        let thumbs = HashMap::from([(ViewId(1), 11), (ViewId(2), 22)]);
        let covers = HashMap::from([(ViewId(2), [3200.0, 900.0])]);
        refresh_images(&mut cards, &thumbs, &covers);
        let images: Vec<_> = cards.iter().map(|c| c.image).collect();
        // A new picture replaces the old id; a card gains one; one without is left alone.
        assert_eq!(images, [Some(11), Some(22), Some(30)]);
        // A new picture brings its own crop (a wallpaper's shape), or none (a page's).
        let crops: Vec<_> = cards.iter().map(|c| c.cover).collect();
        assert_eq!(crops, [None, Some([3200.0, 900.0]), Some([1.0, 1.0])]);
    }

    #[test]
    fn the_tab_that_becomes_active_is_shown_once_after_the_zoom() {
        // While the overview covers the page, nothing is shown or resized: the view is only
        // remembered, and handed out exactly once.
        let mut o = Overview { open: true, ..Default::default() };
        assert!(o.take_pending_show().is_none());
        o.defer_show(ViewId(4));
        o.defer_show(ViewId(5));
        assert_eq!(o.take_pending_show(), Some(ViewId(5)));
        assert_eq!(o.take_pending_show(), None);
    }
}

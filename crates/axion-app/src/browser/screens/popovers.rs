//! The toolbar's popovers on the kit (E7; design spec §3.7, §4.7): Shields (the privacy report
//! slot), the page menu, Reader, Translate, Extensions, the network chip's, the tab's media
//! (volume) popover and its overlay twin, Add to Playlist and page info (the padlock's).
//!
//! One popover is open at a time ([`PopoverUi::open`]); opening another closes it. Each hangs
//! from its button with the arrow's tip on the button's centre and appears like on macOS, a
//! quick fade with a tiny scale from the tip (`motion.popover_in` / `popover_out`); the page
//! menu is a menu with the same arrow. The anchor is the button's kit key, looked up where the
//! toolbar built it ([`anchor_path`]). A button that went
//! into the overflow menu hands its popover to the "»" button; with no toolbar (a page in
//! fullscreen) the popover hangs from an invisible anchor at the top of the window.
//!
//! The kit closes a popover on Esc or a press outside it (light dismiss) and the view reports
//! it ([`Msg::Closed`]); a press on the page or the old UI reaches the kit for that
//! (`KitHost::press_outside`).
//!
//! The content of each popover is in its own file below `popovers/`: a `State` gathered from
//! the browser for every kit frame while it is open, a `view`, and the actions its clicks
//! send (handled by the browser code that owned the old popover).

mod extensions;
mod network;
pub(crate) mod page_info;
mod page_menu;
mod playlist;
mod reader;
mod shields;
mod tab_groups;
mod translate;
pub(crate) mod volume;

pub(crate) use extensions::Action as ExtensionsAction;
pub(crate) use network::{Action as NetworkAction, MAX_SESSION, NetworkInfo};
pub(crate) use page_info::Action as PageInfoAction;
pub(crate) use playlist::{Action as PlaylistAction, VideoInfo};
pub(crate) use reader::Action as ReaderAction;
pub(crate) use translate::{Action as TranslateAction, Content as TranslateContent, Pick as TranslatePick};
pub(crate) use volume::{Action as VolumeAction, Entry as VolumeEntry, State as VolumeState};

use std::time::{Duration, Instant};

use axion_kit::{Align, ColorRole, Icon, Ink, PaintOp, Response, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::player::MenuKind;

/// Which popover.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    Shields,
    PageMenu,
    Reader,
    Translate,
    Extensions,
    Network,
    /// The media popover from the speaker in the address field.
    Volume,
    /// The same, hanging from the top of the window (the `media_menu` key while the toolbar is
    /// hidden).
    MediaOverlay,
    Playlist,
    PageInfo,
    /// The tab group capsule's: the tab sets and the ways to make a group or a window.
    TabGroups,
}

impl Kind {
    /// The popover's key below `popovers/`.
    fn key(self) -> &'static str {
        match self {
            Kind::Shields => "shields",
            Kind::PageMenu => "page-menu",
            Kind::Reader => "reader",
            Kind::Translate => "translate",
            Kind::Extensions => "extensions",
            Kind::Network => "network",
            Kind::Volume => "volume",
            Kind::MediaOverlay => "media",
            Kind::Playlist => "playlist",
            Kind::PageInfo => "page-info",
            Kind::TabGroups => "tab-groups",
        }
    }

    /// The name of the toolbar button it hangs from (see [`anchor_path`]).
    fn button(self, info_from: Kind) -> Option<&'static str> {
        Some(match self {
            Kind::Shields => "shields",
            Kind::PageMenu | Kind::Reader => "page-menu",
            Kind::Translate => "translate",
            Kind::Extensions => "extensions",
            Kind::Network => "network",
            Kind::Volume => "audio",
            Kind::Playlist => "playlist",
            Kind::TabGroups => "tab-groups",
            Kind::PageInfo => return info_from.button(Kind::PageMenu),
            Kind::MediaOverlay => return None,
        })
    }
}

/// The browser's popover state (what the kit view does not keep).
#[derive(Default)]
pub(crate) struct PopoverUi {
    pub open: Option<Kind>,
    /// The media popover's open list (`None`: its first page).
    pub volume_menu: Option<MenuKind>,
    /// The volume the slider set and when: the page's reports lag behind it for a moment.
    pub volume_set: Option<(f32, Instant)>,
    /// The page info popover shows the certificate.
    pub certificate: bool,
    /// What the page info popover was opened from (the page menu or Shields): its anchor.
    pub info_from: Kind,
    /// The Shields popover's "Trackers on This Webpage" list is folded.
    pub shields_list_folded: bool,
    /// The Shields popover shows the (i) explanation.
    pub shields_details: bool,
    /// The kit images registered for popovers (extension icons).
    pub images: std::collections::HashSet<u64>,
}

/// Registers the images the open popover shows with the kit.
pub(crate) fn register_images(b: &mut Browser) {
    if b.popovers.open == Some(Kind::Extensions) {
        extensions::register_images(b);
    }
}

/// After the slider moved, the page's reports still carry the old volume for a moment.
const VOLUME_SETTLE: Duration = Duration::from_millis(600);

/// What the open popover shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Content {
    Shields(shields::State),
    PageMenu(page_menu::State),
    Reader(reader::State),
    Translate(TranslateContent),
    Extensions(extensions::State),
    Network(NetworkInfo),
    Volume(VolumeState),
    Playlist(Vec<VideoInfo>),
    PageInfo(page_info::State),
    TabGroups(tab_groups::State),
}

/// The popover layer as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: Option<(Kind, Content)>,
    /// The key path of the widget it grows out of (`None`: the top of the window).
    pub anchor: Option<String>,
    /// Where the invisible anchor at the top of the window sits (pt from the top).
    pub overlay_top: f32,
}

/// What the popovers send.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// Esc or a press outside closed this popover.
    Closed(Kind),
    Shields(shields::Action),
    PageMenu(page_menu::Action),
    Reader(ReaderAction),
    Translate(TranslateAction),
    Extensions(ExtensionsAction),
    Network(NetworkAction),
    Volume(VolumeAction),
    Playlist(PlaylistAction),
    PageInfo(PageInfoAction),
    TabGroups(tab_groups::Action),
}

/// The toolbar paths a button named `name` may have (in a capsule, in the address field,
/// alone), in the order they are looked up: alone, in the address field, in each pill the
/// toolbar built last (`toolbar::built_pills`), in the default pills.
pub(crate) fn button_paths<M>(ui: &Ui<M>, name: &str) -> Vec<String> {
    let mut paths = vec![format!("toolbar/content/{name}"), format!("toolbar/content/address/{name}")];
    let mut pills = super::toolbar::built_pills(ui);
    for fallback in ["actions", "nav", "side"] {
        if !pills.iter().any(|p| p == fallback) {
            pills.push(fallback.to_owned());
        }
    }
    paths.extend(pills.into_iter().map(|pill| format!("toolbar/content/{pill}/{name}")));
    paths
}

/// The key path of the widget `kind` hangs from: its button where the toolbar built it last,
/// else the "»" button (a button that did not fit), else the address field; `None` without a
/// toolbar.
pub(crate) fn anchor_path(b: &Browser, kind: Kind, info_from: Kind) -> Option<String> {
    let ui = b.kit.ui_ref();
    let built = |path: &str| {
        let key = Ui::<ScreenMsg>::key_for(path);
        ui.key_path(key).is_some() && ui.rect_of(key).is_some_and(|r| r.w > 0.0)
    };
    let name = kind.button(info_from)?;
    let mut paths = button_paths(ui, name);
    if matches!(kind, Kind::Extensions | Kind::TabGroups) {
        paths.push("toolbar/content/overflow".into());
    }
    paths.push(super::toolbar::ADDRESS.into());
    paths.into_iter().find(|p| built(p))
}

pub(crate) fn state(b: &Browser) -> State {
    let p = &b.popovers;
    let overlay_top = b.config.media.menu_overlay_top;
    let Some(kind) = p.open else { return State { overlay_top, ..State::default() } };
    let content = match kind {
        Kind::Shields => {
            b.shields_info().map(|info| Content::Shields(b.shields_state(info, page_info::summary_of(b))))
        }
        Kind::PageMenu => Some(Content::PageMenu(page_menu::state(b))),
        Kind::Reader => reader::state(b).map(Content::Reader),
        Kind::Translate => b.active_view().and_then(|v| b.translate_content(v)).map(Content::Translate),
        Kind::Extensions => Some(Content::Extensions(extensions::state(b))),
        Kind::Network => b.network_info().map(Content::Network),
        Kind::Volume | Kind::MediaOverlay => b.tab_media_state(p.volume_menu).map(|mut s| {
            if let Some((value, at)) = p.volume_set
                && at.elapsed() < VOLUME_SETTLE
            {
                s.volume = value;
            }
            Content::Volume(s)
        }),
        Kind::Playlist => Some(b.video_infos()).filter(|v| !v.is_empty()).map(Content::Playlist),
        Kind::PageInfo => page_info::state(b).map(Content::PageInfo),
        Kind::TabGroups => Some(Content::TabGroups(tab_groups::state(b))),
    };
    let anchor = if kind == Kind::MediaOverlay { None } else { anchor_path(b, kind, p.info_from) };
    State { open: content.map(|c| (kind, c)), anchor, overlay_top }
}

/// Builds the open popover (after the toolbar, whose buttons it points at).
pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView) {
    let Some((kind, content)) = &s.open else { return };
    ui.row("popovers", |ui| {
        let anchor = match &s.anchor {
            Some(path) => Ui::<ScreenMsg>::key_for(path),
            None => {
                // An invisible anchor at the top centre of the window.
                let w = 2.0 * ui.theme().theme.controls.popover.radius;
                let x = 0.5 * (window.size.x - w);
                ui.element("overlay-anchor").at([x, s.overlay_top]).width(w).height(0.0).id()
            }
        };
        let anchor = Response { key: anchor, ..Response::default() };
        let mut open = true;
        match content {
            // Safari's page menu is a menu (here with the popover's arrow).
            Content::PageMenu(m) => page_menu::view(ui, kind.key(), &mut open, anchor.key, m),
            _ => {
                let popover = ui.popover(kind.key(), &mut open, &anchor, |ui| match content {
                    Content::Shields(c) => shields::view(ui, c),
                    Content::PageMenu(_) => {}
                    Content::Reader(c) => reader::view(ui, c),
                    Content::Translate(c) => translate::view(ui, c),
                    Content::Extensions(c) => extensions::view(ui, c),
                    Content::Network(c) => network::view(ui, c),
                    Content::Volume(c) => volume::view(ui, c),
                    Content::Playlist(c) => playlist::view(ui, c),
                    Content::PageInfo(c) => page_info::view(ui, c),
                    Content::TabGroups(c) => tab_groups::view(ui, c),
                });
                // Hanging from the top of the window, it has no control to point at.
                if *kind == Kind::MediaOverlay {
                    popover.arrowless();
                }
            }
        }
        if !open {
            ui.send(ScreenMsg::Popover(Msg::Closed(*kind)));
        }
    })
    .at([0.0, 0.0])
    .width(0.0)
    .height(0.0);
}

// ---- shared pieces of the popovers' content ----

/// Sends `msg` from a popover.
fn send(ui: &mut Ui<ScreenMsg>, msg: Msg) {
    ui.send(ScreenMsg::Popover(msg));
}

/// A symbol of `size` pt in any colour (the kit's icon takes a colour role only).
fn glyph(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, size: f32, ink: Ink) {
    let n = ui.element(key).width(size).height(size).shrink(0.0).node();
    ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color: ink });
}

/// The popover's head: a symbol, a title and an optional line under it.
fn header(ui: &mut Ui<ScreenMsg>, icon: Icon, ink: Ink, title: &str, subtitle: Option<&str>) {
    ui.row("header", |ui| {
        glyph(ui, "symbol", icon, HEADER_GLYPH, ink);
        ui.column("titles", |ui| {
            ui.label(title).text_role(TextRole::Headline).shrink(1.0);
            if let Some(subtitle) = subtitle.filter(|s| !s.is_empty()) {
                ui.label(subtitle).text_role(TextRole::Subheadline).secondary().shrink(1.0);
            }
        })
        .gap(1.0)
        .grow(1.0)
        .shrink(1.0)
        .min_width(0.0);
    })
    .gap(10.0)
    .align(Align::Center);
}

/// Secondary small text that wraps at the popover's width.
fn note(ui: &mut Ui<ScreenMsg>, text: &str) {
    ui.label(text).text_role(TextRole::Subheadline).secondary().shrink(1.0);
}

/// A thin line across the popover between groups.
fn separator(ui: &mut Ui<ScreenMsg>, key: impl axion_kit::IntoKey) {
    let width = ui.theme().theme.controls.menu.separator_width;
    let n = ui.element(key).height(width).fill_width().node();
    ui.paint(n, PaintOp::Fill { color: ColorRole::Separator.into(), inset: 0.0 });
}

/// A row that leads somewhere (another page of the popover, Settings): `title` with an
/// optional symbol before it, `detail` and a chevron at the right. Returns whether it was
/// clicked.
fn nav_row(
    ui: &mut Ui<ScreenMsg>,
    key: impl axion_kit::IntoKey,
    icon: Option<(Icon, Ink)>,
    title: &str,
    detail: Option<&str>,
) -> bool {
    ui.list_row(key, |ui| {
        if let Some((icon, ink)) = icon {
            glyph(ui, "symbol", icon, ROW_GLYPH, ink);
        }
        ui.label(title).shrink(1.0);
        ui.spacer();
        if let Some(detail) = detail {
            ui.label(detail).secondary().shrink(0.0);
        }
        ui.icon(Icon::ChevronRight).color(ColorRole::TertiaryLabel);
    })
    .clicked()
}

/// A row with a checkmark at the left when `checked` (a choice among several). Returns whether
/// it was clicked.
fn check_row(ui: &mut Ui<ScreenMsg>, key: impl axion_kit::IntoKey, title: &str, checked: bool) -> bool {
    ui.list_row(key, |ui| {
        let n = ui.element("check").width(ROW_GLYPH).height(ROW_GLYPH).shrink(0.0).node();
        if checked {
            let ink: Ink = ColorRole::Accent.into();
            ui.paint(
                n,
                PaintOp::Icon { icon: Icon::Check, weight: Weight::Bold, size: ROW_GLYPH, color: ink },
            );
        }
        ui.label(title).shrink(1.0);
    })
    .clicked()
}

/// A column `width` pt wide holding a popover's content, its groups `GAP` apart.
fn content(ui: &mut Ui<ScreenMsg>, width: f32, children: impl FnOnce(&mut Ui<ScreenMsg>)) {
    ui.column("content", children).width(width).gap(GAP).align(Align::Stretch);
}

/// The size of a popover's head symbol, and of a row's (pt).
const HEADER_GLYPH: f32 = 26.0;
const ROW_GLYPH: f32 = 17.0;
/// Room between a popover's groups (pt).
const GAP: f32 = 10.0;

/// Shields' green (the toolbar's).
fn green() -> Ink {
    Ink::Rgba(axion_kit::rgba(axion_config::Color::rgb(0x34C759)))
}

/// A warning's red, and a caution's amber.
fn red() -> Ink {
    Ink::Rgba(axion_kit::rgba(axion_config::Color::rgb(0xE2453A)))
}

fn amber() -> Ink {
    Ink::Rgba(axion_kit::rgba(axion_config::Color::rgb(0xE0A100)))
}

// ---- the browser's side ----

impl Browser {
    /// Whether popover `kind` is open.
    pub(crate) fn popover_open(&self, kind: Kind) -> bool {
        self.popovers.open == Some(kind)
    }

    /// Opens popover `kind` (closing any other), or closes it when it is open.
    pub(crate) fn toggle_popover(&mut self, kind: Kind) {
        if self.popover_open(kind) {
            self.close_popover(kind);
        } else {
            self.open_popover(kind);
        }
    }

    /// Opens popover `kind` in place of any other (it shows what the page has now).
    pub(crate) fn open_popover(&mut self, kind: Kind) {
        if self.popovers.open != Some(kind) {
            self.popovers.volume_menu = None;
            self.popovers.volume_set = None;
            if kind == Kind::PageInfo {
                self.popovers.certificate = false;
            }
            if kind == Kind::Shields {
                self.popovers.shields_list_folded = false;
                self.popovers.shields_details = false;
            }
        }
        // The old UI's page menus and the account menu give way.
        self.context_menus.close_for(crate::menu::MenuOwner::Account);
        self.close_downloads_popover();
        self.popovers.open = Some(kind);
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }

    /// Closes popover `kind` if it is the open one.
    pub(crate) fn close_popover(&mut self, kind: Kind) {
        if self.popovers.open == Some(kind) {
            self.close_popovers();
        }
    }

    /// Closes whichever popover is open.
    pub(crate) fn close_popovers(&mut self) {
        if self.popovers.open.take().is_some() {
            self.kit.invalidate();
            self.idle_redraw_at = None;
        }
    }

    /// Whether any popover is open.
    pub(crate) fn any_popover_open(&self) -> bool {
        self.popovers.open.is_some()
    }

    /// Where the open popover `kind` is (logical px), once it was laid out.
    pub(crate) fn popover_frame(&self, kind: Kind) -> Option<axion_compositor::Rect> {
        if !self.popover_open(kind) {
            return None;
        }
        self.kit_frame_of(&format!("popovers/{}", kind.key()))
    }

    /// The page info popover, opened from the page menu or Shields (its anchor).
    pub(crate) fn open_page_info_from(&mut self, from: Kind) {
        self.popovers.info_from = from;
        self.open_popover(Kind::PageInfo);
    }

    /// Settings at `category` (opened if they are not).
    pub(crate) fn open_settings_at(&mut self, category: crate::settings::Category) {
        self.settings.set_category(category);
        if self.settings.is_open() {
            self.refresh_settings();
        } else {
            self.run(axion_config::Action::OpenSettings);
        }
    }

    pub(super) fn popover_message(&mut self, msg: Msg) {
        match msg {
            Msg::Closed(kind) => self.close_popover(kind),
            Msg::Shields(action) => self.shields_action(action),
            Msg::PageMenu(action) => self.page_menu_action(action),
            Msg::Reader(action) => self.reader_popover_action(action),
            Msg::Translate(action) => self.translate_popover_action(action),
            Msg::Extensions(action) => self.extensions_action(action),
            Msg::Network(action) => self.network_popover_action(action),
            Msg::Volume(action) => self.volume_popover_action(action),
            Msg::Playlist(action) => self.playlist_popover_action(action),
            Msg::PageInfo(action) => self.page_info_action(action),
            Msg::TabGroups(action) => self.tab_groups_action(action),
        }
    }
}

#[cfg(test)]
mod tests {
    use axion_config::Config;
    use axion_kit::controls::window_buttons::WindowButtonColors;
    use axion_kit::{FrameInfo, InputEvent, KitTheme, Prim, Transition};
    use glam::Vec2;

    use super::*;

    const ANCHOR: &str = "toolbar/content/actions/share";

    fn state() -> State {
        let video = VideoInfo {
            title: "A video".into(),
            subtitle: "example.com · 1:00".into(),
            can_download: true,
            note: None,
            added: false,
        };
        State {
            open: Some((Kind::Playlist, Content::Playlist(vec![video]))),
            anchor: Some(ANCHOR.into()),
            overlay_top: 60.0,
        }
    }

    fn window(config: &Config) -> WindowView {
        WindowView {
            size: Vec2::new(1000.0, 700.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&config.window),
        }
    }

    fn info(t: f32) -> FrameInfo {
        FrameInfo { viewport: [1000.0, 700.0], scale: 1.0, time: t }
    }

    /// A toolbar with the anchor button `lead` pt from the window's left edge.
    fn build(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView, lead: f32) {
        ui.row("toolbar", |ui| {
            ui.row("content", |ui| {
                ui.element("lead").width(lead).height(36.0).shrink(0.0);
                ui.glass_group("actions", |ui| {
                    ui.toolbar_button("share", Icon::Share);
                });
            })
            .padding(20.0);
        });
        view(ui, s, window);
    }

    /// A popover hangs from the toolbar button it belongs to (a cell of a glass group) and
    /// pops in about its arrow's tip, never growing out of the button; Esc closes it with a
    /// message for the browser.
    #[test]
    fn popovers_pop_in_under_their_button_and_report_closing() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let (s, window) = (state(), window(&config));
        for t in [0.0, 0.1, 0.2] {
            ui.frame(info(t), |ui| build(ui, &s, &window, 200.0));
        }
        let panel = ui.rect_of(Ui::<ScreenMsg>::key_for("popovers/playlist")).expect("laid out");
        let anchor = ui.rect_of(Ui::<ScreenMsg>::key_for(ANCHOR)).expect("the button");
        let tip = panel.y - config.controls.popover.arrow_height;
        let t = ui.state(Ui::<ScreenMsg>::key_for("popovers/playlist")).map(|s| s.transition());
        assert_eq!(t, Some(Transition::Pop { origin: [anchor.center()[0], tip] }));
        let _ = ui.drain_messages().count();
        for pressed in [true, false] {
            ui.push_input(InputEvent::Key { chord: "Escape".parse().expect("chord"), pressed });
        }
        ui.frame(info(0.3), |ui| build(ui, &s, &window, 200.0));
        let messages: Vec<_> = ui.drain_messages().collect();
        assert!(messages.contains(&ScreenMsg::Popover(Msg::Closed(Kind::Playlist))), "{messages:?}");
    }

    /// The arrow's tip (px) of what is drawn on the floating layers, glass or Flat card.
    fn arrow_tip(ui: &Ui<ScreenMsg>) -> Option<f32> {
        let list = ui.draw_list();
        list.layers().iter().find_map(|l| {
            l.glass.shapes.iter().find_map(|g| g.arrow).map(|a| a.x).or_else(|| {
                l.prims.iter().find_map(|p| match p {
                    Prim::Callout { arrow, .. } => Some(arrow.x),
                    _ => None,
                })
            })
        })
    }

    /// Every toolbar popover, and the page menu, has the arrow with its tip exactly on its
    /// button's centre, in Liquid Glass and Flat, wherever the button is (at the window's edges
    /// the panel is pushed inside, the arrow stays on its button).
    #[test]
    fn the_arrow_sits_under_the_clicked_button() {
        let mut flat = Config::default();
        flat.glass.style = axion_config::GlassStyle::Flat;
        let page_menu = Content::PageMenu(page_menu::State { zoom: "100%".into(), ..Default::default() });
        for config in [Config::default(), flat] {
            for lead in [0.0, 400.0, 920.0] {
                for content in [state().open.map(|o| o.1), Some(page_menu.clone())] {
                    let kind = match content {
                        Some(Content::PageMenu(_)) => Kind::PageMenu,
                        _ => Kind::Playlist,
                    };
                    let s = State { open: content.map(|c| (kind, c)), ..state() };
                    let mut ui: Ui<ScreenMsg> =
                        Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
                    let window = window(&config);
                    for t in [0.0, 0.1, 0.2, 1.0, 2.0] {
                        ui.frame(info(t), |ui| build(ui, &s, &window, lead));
                    }
                    let anchor = ui.rect_of(Ui::<ScreenMsg>::key_for(ANCHOR)).expect("the button");
                    let tip = arrow_tip(&ui).expect("an arrow");
                    assert!(
                        (tip - anchor.center()[0]).abs() < 0.5,
                        "{kind:?} at {lead}: tip {tip}, button centre {}",
                        anchor.center()[0]
                    );
                }
            }
        }
    }

    /// Without a toolbar the popover hangs from the top of the window, centred.
    #[test]
    fn without_an_anchor_the_popover_hangs_from_the_top() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Dark));
        let window = window(&config);
        let s = State { anchor: None, ..state() };
        for t in [0.0, 0.1, 0.2, 2.0] {
            ui.frame(info(t), |ui| view(ui, &s, &window));
        }
        let panel = ui.rect_of(Ui::<ScreenMsg>::key_for("popovers/playlist")).expect("laid out");
        assert!(panel.y >= s.overlay_top && panel.y < s.overlay_top + 40.0, "{panel:?}");
        assert!((panel.x + panel.w / 2.0 - 500.0).abs() < 1.0, "centred: {panel:?}");
    }
}

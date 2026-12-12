//! Every context menu of the window on the kit (E8, design spec §3.6): the page's (link, image,
//! media, selection, field, plain page), the tabs', tab sets', bookmarks', the registry's (sidebar
//! entries, list rows, toolbar buttons, fields, the player), the account menu and the start
//! page's and Playlist's menus.
//!
//! The browser decides the rows (`context_menu`, `page_menu`, `context_registry`) and opens one
//! menu at a time (`crate::menu::ContextMenus`); this view draws it as a kit menu: 24 pt rows with
//! the accent highlight, section headers, separators, submenus, checkmarks and the keymap's
//! shortcuts written the macOS way. A chosen row sends its [`MenuAction`] at once (the menu
//! blinks and fades by itself); Esc or a click outside closes it.

use axion_kit::Ui;
use axion_kit::controls::menu::{Menu as KitMenu, MenuPlacement};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::menu::{MenuAction, MenuAnchor, MenuItem, OpenMenu};

/// What the menus send.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// A row was chosen.
    Chose(MenuAction),
    /// Menu `serial` closed (chosen, Esc, a click outside).
    Closed(u64),
}

/// The open menu, as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub menu: Option<OpenMenu>,
}

pub(crate) fn state(b: &Browser) -> State {
    State { menu: b.context_menus.shown().cloned() }
}

/// The key of the menu panel (for tests and captures).
pub(crate) const KEY: &str = "menus";

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, _window: &WindowView) {
    let Some(menu) = &s.menu else { return };
    ui.row(KEY, |ui| {
        let place = match menu.anchor {
            MenuAnchor::Point(p) => MenuPlacement::At([p.x, p.y]),
            MenuAnchor::Below(r) => {
                // An invisible stand-in for the control the menu belongs to.
                let anchor =
                    ui.element("anchor").at([r.origin.x, r.origin.y]).width(r.size.x).height(r.size.y).id();
                MenuPlacement::Below(anchor)
            }
        };
        let mut open = true;
        ui.menu(("menu", menu.serial), &mut open, place, |m| rows(m, &menu.items));
        if !open {
            ui.send(ScreenMsg::Menu(Msg::Closed(menu.serial)));
        }
    })
    .at([0.0, 0.0])
    .width(0.0)
    .height(0.0);
}

/// The rows of a menu or submenu.
fn rows(m: &mut KitMenu<'_, ScreenMsg>, items: &[MenuItem]) {
    for (i, item) in items.iter().enumerate() {
        if let Some(caption) = &item.caption {
            if i > 0 {
                m.separator();
            }
            m.header(caption);
        } else if item.separated && i > 0 {
            m.separator();
        }
        if !item.submenu.is_empty() {
            let sub = &item.submenu;
            drop(m.submenu(&item.label, move |m| rows(m, sub)).enabled(!item.disabled));
            continue;
        }
        let mut row = m.item(&item.label).checked(item.checked).enabled(!item.disabled);
        if let Some(chord) = &item.shortcut {
            row = row.chord(chord);
        } else if let Some(detail) = &item.detail {
            row = row.shortcut(detail);
        }
        drop(row.on_click(ScreenMsg::Menu(Msg::Chose(item.action))));
    }
}

impl Browser {
    pub(super) fn menus_message(&mut self, msg: Msg) {
        match msg {
            Msg::Chose(action) => self.menu_action(action),
            Msg::Closed(serial) => {
                self.context_menus.closed(serial);
                self.idle_redraw_at = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Keymap};
    use axion_kit::controls::window_buttons::WindowButtonColors;
    use axion_kit::{FrameInfo, InputEvent, KitTheme, PointerButton};
    use glam::Vec2;

    use super::*;
    use crate::context_menu::{TabMenuInfo, tab_items};
    use crate::menu::{ContextMenus, MenuOwner};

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

    /// A tab's menu opens at the pointer with its rows; choosing one sends its action, and the
    /// menu reports closing after its blink.
    #[test]
    fn a_context_menu_opens_at_the_pointer_and_sends_the_chosen_row() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let mut menus = ContextMenus::default();
        let info_ = TabMenuInfo { can_bookmark: true, ..TabMenuInfo::default() };
        menus.open(
            MenuAnchor::Point(Vec2::new(200.0, 150.0)),
            tab_items(info_, &[], &Keymap::default()),
            MenuOwner::Chrome,
        );
        let s = State { menu: menus.shown().cloned() };
        let w = window(&config);
        for t in [0.0, 0.05, 0.1] {
            ui.frame(info(t), |ui| view(ui, &s, &w));
        }
        let panel = ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{KEY}/menu-1"))).expect("laid out");
        assert!((panel.x - 200.0).abs() < 1.0 && (panel.y - 150.0).abs() < 1.0, "{panel:?}");
        // The rows: Reload … Bookmark, a separator, Close Tab with its shortcut.
        let paths = ui.key_paths();
        assert!(paths.iter().any(|p| p == &format!("{KEY}/menu-1/separator-0")), "{paths:?}");
        assert!(paths.iter().any(|p| p == &format!("{KEY}/menu-1/row-5/highlight/shortcut")), "{paths:?}");
        // The first row (Reload): a click chooses it.
        let r = ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{KEY}/menu-1/row-0"))).expect("row");
        let p = [r.x + r.w / 2.0, r.y + r.h / 2.0];
        ui.push_input(InputEvent::PointerMoved(p));
        ui.frame(info(0.2), |ui| view(ui, &s, &w));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
        ui.frame(info(0.25), |ui| view(ui, &s, &w));
        let mut messages: Vec<_> = ui.drain_messages().collect();
        for t in [0.4, 0.6, 0.8] {
            ui.frame(info(t), |ui| view(ui, &s, &w));
            messages.extend(ui.drain_messages());
        }
        let reload = ScreenMsg::Menu(Msg::Chose(MenuAction::Tab(crate::context_menu::TabCommand::Reload)));
        assert!(messages.contains(&reload), "{messages:?}");
        let serial = s.menu.as_ref().map(|m| m.serial).unwrap_or_default();
        assert!(messages.contains(&ScreenMsg::Menu(Msg::Closed(serial))), "{messages:?}");
    }

    /// A menu anchored below a control (the sidebar's account row) stays open: its anchor is
    /// built in the menu's own first frame, so its later first layout is not an anchor move.
    #[test]
    fn a_menu_below_an_anchor_stays_open() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let mut menus = ContextMenus::default();
        let anchor = axion_compositor::Rect::new(10.0, 640.0, 250.0, 30.0);
        let items = vec![
            crate::menu::MenuItem::new(
                axion_compositor::Icon::Person,
                "Henrik",
                MenuAction::SwitchAccount(0),
            ),
            crate::menu::MenuItem::new(
                axion_compositor::Icon::PersonAdd,
                "Add Account",
                MenuAction::AddAccount,
            ),
        ];
        menus.open(MenuAnchor::Below(anchor), items, MenuOwner::Account);
        let s = State { menu: menus.shown().cloned() };
        let w = window(&config);
        let mut messages = Vec::new();
        for t in [0.0, 0.05, 0.1, 0.2, 0.4] {
            ui.frame(info(t), |ui| view(ui, &s, &w));
            messages.extend(ui.drain_messages());
        }
        let serial = s.menu.as_ref().map(|m| m.serial).unwrap_or_default();
        assert!(!messages.contains(&ScreenMsg::Menu(Msg::Closed(serial))), "{messages:?}");
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{KEY}/menu-{serial}/row-0"))).is_some());
    }
}

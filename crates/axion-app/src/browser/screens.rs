//! The browser's kit screens: the seam Phase E migrates the chrome through, one area at a time
//! (docs/macos plan §9, E1–E4). The host under it (`crate::kit_host`) composes the kit into the
//! same frame as the remaining `axion-ui` screens and routes input; this module connects it to
//! the browser.
//!
//! # Writing a screen
//!
//! Each area has its own file below `browser/screens/` and owns everything in it, so areas are
//! written in parallel without touching shared code:
//!
//! | Area | File | Package |
//! |---|---|---|
//! | toolbar edit mode (Customize Toolbar: draggable items, the tray) | `toolbar_edit.rs` | - |
//! | toolbar (window buttons, sidebar and tab group menu, back/forward, Shields, the address field and its suggestions, the buttons, the overflow menu; the compact tabs) | `toolbar.rs` | E1 |
//! | separate tab bar, and the compact bar's tabs (`tab_bar::compact`) | `tab_bar.rs` | E2 |
//! | sidebar (header, tab sets, Saved, account row; slides with `motion.layout`) | `sidebar.rs` | E3 |
//! | tab overview | `overview.rs` | E4 |
//! | downloads popover and sheet | `downloads.rs` | E5 |
//! | every context menu (page, tabs, registry, account, start page, Playlist) | `menus.rs` | E8 |
//! | Passwords: the same kind of panel (`crate::passwords_panel` builds it) | `passwords.rs` | - |
//! | Settings: one large modal panel centred in the window (`crate::settings` builds it) | `settings.rs` | - |
//! | fullscreen media player (clear glass controls over the video, captions, cover) | `player.rs` | E9 |
//! | the sidebar's Now Playing card (in the old sidebar's footer room) | `now_playing.rs` | E9 |
//! | the Playlist page (flat grouped list and the player area) | `playlist_page.rs` | E9 |
//!
//! An area file has four parts:
//!
//! - `pub struct State`: plain data the view shows (`Clone + PartialEq`). It is gathered fresh
//!   for every kit frame; when it differs from the last one, the kit builds again. Nothing
//!   else makes an idle kit build, so put everything the view reads in here.
//! - `pub fn state(b: &Browser) -> State`: gathers it (a child module of `browser` sees the
//!   browser's fields). Read only; no side effects.
//! - `pub fn view(ui: &mut Ui<Msg>, s: &State, w: &WindowView)`: the builder code (docs/macos
//!   plan §3). Place the area with [`area`] in a slot the old UI leaves for it (see below), or
//!   anywhere in the window for floating things. Clicks send [`Msg`]s: `Msg::Run(action)` for
//!   anything the keymap can do (handled by `Browser::run`, so keyboard and button behave the
//!   same), or the area's own `Msg::<Area>(..)`.
//! - `pub enum Msg` and `impl Browser { pub(super) fn <area>_message(&mut self, msg: Msg) }`:
//!   the area's own messages and what they do.
//!
//! Keys of an area start with its name (`toolbar/…`): they are the widgets' ids for tests and
//! debugging (`Ui::key_for("toolbar/nav/back")`) and must stay unique.
//!
//! # Sharing the window with the old UI
//!
//! - **Slots.** While an area's neighbours are still `axion-ui`, the old layout keeps room for
//!   it: an empty node in its tree (`Chrome::kit_slot`). The area builds at the slot's frame;
//!   an area whose width comes from its content reports it back (`Chrome::set_kit_slot_width`,
//!   see [`Browser::kit_frame`]) and the old layout makes that much room in the same frame.
//!   Remove the slot when the neighbours move to the kit too.
//! - **Layer order.** Page cards, then the old planes up to the *anchors*
//!   (`Chrome::kit_anchor_planes`: the bars and the sidebar), then every kit layer (content,
//!   glass, overlays), then the remaining old planes (menus, popovers, sheets, the overview,
//!   tooltips). Kit glass samples the page and the old chrome under it.
//! - **Pointer.** The old planes above the kit win, then the kit, then the anchors and the page.
//!   Free space in a kit area that should move the window goes into `FrameState::drag_regions`.
//! - **Keyboard.** Kit widgets get keys while they have keyboard focus the user can see (Tab)
//!   or a text input is focused; keys they do not use go through the keymap. A click on the old
//!   UI or the page takes the kit's focus away. The kit's text inputs get the IME and the
//!   clipboard.
//! - **Frames.** The kit builds only when input arrived, an animation runs, a timer is due, the
//!   theme changed or a `State` changed; an unchanged kit adds no frames.

pub(crate) mod account;
pub(crate) mod alerts;
pub(crate) mod autofill;
pub(crate) mod circuit;
pub(crate) mod dialogs;
pub(crate) mod downloads;
pub(crate) mod everything;
pub(crate) mod find;
pub(crate) mod group;
pub(crate) mod history;
pub(crate) mod lock;
pub(crate) mod media_text;
pub(crate) mod menus;
pub(crate) mod now_playing;
pub(crate) mod onboarding;
pub(crate) mod overview;
pub(crate) mod palette;
pub(crate) mod passkey_prompt;
pub(crate) mod passwords;
pub(crate) mod passwords_prompt;
pub(crate) mod permission;
pub(crate) mod player;
pub(crate) mod playlist_page;
pub(crate) mod popovers;
pub(crate) mod print;
pub(crate) mod responsive;
pub(crate) mod results;
pub(crate) mod settings;
pub(crate) mod sheet_list;
pub(in crate::browser) mod sidebar;
pub(crate) mod start_page;
pub(crate) mod start_widgets;
pub(crate) mod tab_bar;
pub(crate) mod toolbar;
pub(crate) mod toolbar_edit;
#[cfg(test)]
mod tooltip_lint;

pub(crate) use tab_bar::Dragging;
pub(crate) use toolbar::ToolbarUi;

use axion_compositor::Rect as Frame;
use axion_config::Action;
use axion_kit::controls::window_buttons::WindowButtonColors;
use axion_kit::{Align, Chord, Ui};
use glam::Vec2;

use super::*;
use axion_compositor::glyphon;

use crate::kit_host::{Damage, KitHost, pointer_button};

/// What kit widgets send.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// Runs a keymap action (`Browser::run`).
    Run(Action),
    // An area's own messages (its `Msg` has no variants until the area needs one).
    Toolbar(toolbar::Msg),
    ToolbarEdit(toolbar_edit::Msg),
    TabBar(tab_bar::Msg),
    Sidebar(sidebar::Msg),
    Popover(popovers::Msg),
    Downloads(downloads::Msg),
    Overview(overview::Msg),
    Menu(menus::Msg),
    Find(find::Msg),
    Responsive(responsive::Msg),
    Circuit(circuit::Msg),
    Palette(palette::Msg),
    Everything(everything::Msg),
    Account(account::Msg),
    Alert(alerts::Msg),
    Group(group::Msg),
    History(history::Msg),
    Lock(lock::Msg),
    Print(print::Msg),
    Dialog(dialogs::Msg),
    Permission(permission::Msg),
    PasswordsPrompt(passwords_prompt::Msg),
    Autofill(autofill::Msg),
    PasskeyPrompt(passkey_prompt::Msg),
    Player(player::Msg),
    NowPlaying(now_playing::Msg),
    Playlist(playlist_page::Msg),
    Start(start_page::Msg),
}

/// A plain Escape.
fn escape() -> Chord {
    Chord { modifiers: Default::default(), key: axion_config::Key::Named("Escape".into()) }
}

/// The window, as every area may need it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WindowView {
    /// Logical size (pt).
    pub size: Vec2,
    /// Fullscreen (F11, a page's or the player's) or maximized (the window fills the screen):
    /// the zoom button shows its "restore" glyph, the arrows pointing inwards.
    pub fullscreen: bool,
    /// The window buttons' colours (`[window]`).
    pub button_colors: WindowButtonColors,
}

/// Everything the kit screens show, gathered before each kit frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    pub window: WindowView,
    pub toolbar: toolbar::State,
    pub tab_bar: tab_bar::State,
    pub sidebar: sidebar::State,
    pub overview: overview::State,
    pub popovers: popovers::State,
    pub downloads: downloads::State,
    pub menus: menus::State,
    pub find: find::State,
    pub responsive: responsive::State,
    pub circuit: circuit::State,
    pub palette: palette::State,
    pub everything: everything::State,
    pub account: account::State,
    pub alert: alerts::State,
    pub group: group::State,
    pub history: history::State,
    pub lock: lock::State,
    pub print: print::State,
    pub permission: permission::State,
    pub passwords_prompt: passwords_prompt::State,
    pub autofill: autofill::State,
    pub passkey_prompt: passkey_prompt::State,
    pub dialog: dialogs::State,
    pub player: player::State,
    pub now_playing: now_playing::State,
    pub settings: settings::State,
    pub passwords: passwords::State,
    pub onboarding: onboarding::State,
    pub playlist: playlist_page::State,
    pub start: start_page::State,
    /// `Favicons::generation`: the site icons the screens show changed.
    pub icons: u64,
}

/// Which prompts want the place under the address field.
#[derive(Clone, Copy, Debug, Default)]
struct Pending {
    passkey: bool,
    permission: bool,
    passwords: bool,
    autofill: bool,
}

/// The prompts that hang from the address field, in the order they win it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AddressPrompt {
    Passkey,
    Permission,
    Passwords,
    Autofill,
}

impl AddressPrompt {
    /// The one prompt to draw: a passkey request (an explicit flow) first, then a permission
    /// request, then the password prompt, then the AutoFill prompt.
    fn winner(p: Pending) -> Option<Self> {
        [
            (p.passkey, Self::Passkey),
            (p.permission, Self::Permission),
            (p.passwords, Self::Passwords),
            (p.autofill, Self::Autofill),
        ]
        .into_iter()
        .find_map(|(wants, which)| wants.then_some(which))
    }
}

/// Hides every prompt of the four that lost the place under the address field (see
/// `AddressPrompt::winner`); the passkey prompt is never hidden, nothing outranks it.
fn one_address_prompt(
    passkey: bool,
    permission: &mut permission::State,
    passwords: &mut passwords_prompt::State,
    autofill: &mut autofill::State,
) {
    let shown = AddressPrompt::winner(Pending {
        passkey,
        permission: permission.prompt.is_some(),
        passwords: passwords.content.is_some(),
        autofill: autofill.prompt.is_some(),
    });
    if shown != Some(AddressPrompt::Permission) {
        permission.prompt = None;
    }
    if shown != Some(AddressPrompt::Passwords) {
        *passwords = passwords_prompt::State::default();
    }
    if shown != Some(AddressPrompt::Autofill) {
        autofill.prompt = None;
        autofill.password.clear();
        autofill.focus = false;
    }
}

impl View {
    fn gather(b: &Browser) -> Self {
        let mut view = Self::gather_all(b);
        view.one_address_prompt();
        view
    }

    /// The prompts that hang from the address field share one place: only the most important
    /// is drawn (a passkey request, an explicit flow, then a permission request, then the
    /// password and AutoFill prompts); the others stay pending in their own state machines and
    /// come up once the one in front is answered. Without this they are drawn over each other.
    fn one_address_prompt(&mut self) {
        one_address_prompt(
            self.passkey_prompt.content.is_some(),
            &mut self.permission,
            &mut self.passwords_prompt,
            &mut self.autofill,
        );
    }

    fn gather_all(b: &Browser) -> Self {
        Self {
            window: WindowView {
                size: b.logical_size(),
                fullscreen: b.window_fullscreen() || b.window_maximized(),
                button_colors: WindowButtonColors::from_config(&b.config.window),
            },
            toolbar: toolbar::state(b),
            tab_bar: tab_bar::state(b),
            sidebar: sidebar::state(b),
            overview: overview::state(b),
            popovers: popovers::state(b),
            downloads: downloads::state(b),
            menus: menus::state(b),
            find: find::state(b),
            responsive: responsive::state(b),
            circuit: circuit::state(b),
            palette: palette::state(b),
            everything: everything::state(b),
            account: account::state(b),
            alert: alerts::state(b),
            group: group::state(b),
            history: history::state(b),
            lock: lock::state(b),
            print: print::state(b),
            permission: permission::state(b),
            passwords_prompt: passwords_prompt::state(b),
            autofill: autofill::state(b),
            passkey_prompt: passkey_prompt::state(b),
            dialog: dialogs::state(b),
            player: player::state(b),
            now_playing: now_playing::state(b),
            settings: settings::state(b),
            passwords: passwords::state(b),
            onboarding: onboarding::state(b),
            playlist: playlist_page::state(b),
            start: b.start_view_state(),
            icons: b.favicons.generation(),
        }
    }
}

/// Builds every kit screen. The toolbar's address field edits `view.toolbar.address.text`
/// (the browser takes it back after the frame); Settings edits the config in `settings`.
/// What the modal panels (Settings, Passwords) build with: they edit the browser's state.
pub(crate) struct Modals<'a> {
    pub settings: &'a mut crate::settings::SettingsPanel,
    /// Passwords and the vault it shows (tests may leave it out).
    pub passwords: Option<(&'a mut crate::passwords_panel::PasswordsPanel, &'a crate::passwords::Passwords)>,
    /// The welcome tour (tests may leave it out).
    pub onboarding: Option<&'a mut crate::onboarding::Tour>,
    pub config: &'a mut Config,
}

fn build(ui: &mut Ui<Msg>, view: &mut View, modals: Option<Modals<'_>>) {
    // The start page in the page's place, under everything else of the kit.
    start_page::view(ui, &mut view.start, &view.window);
    // First: the lock screen's cover over a locked page, under the bars and the sidebar.
    lock::cover(ui, &view.lock, &view.window);
    // Then the fullscreen player over the page, under everything else of the kit.
    player::view(ui, &view.player, &view.window);
    // The Playlist page under the toolbar's window and sidebar buttons and the sidebar.
    playlist_page::view(ui, &mut view.playlist, &view.window);
    // Responsive Design Mode's toolbar in the page area, under the bars' popovers and menus.
    responsive::view(ui, &mut view.responsive, &view.window);
    toolbar::view(ui, &mut view.toolbar, &view.tab_bar, &view.window);
    tab_bar::view(ui, &view.tab_bar, &view.window);
    let modal_panel = view.settings.open || view.passwords.open || view.onboarding.open;
    sidebar::view(ui, &view.sidebar, &view.window, modal_panel);
    now_playing::view(ui, &view.now_playing, &view.window);
    overview::view(ui, &mut view.overview, &view.window);
    // After the toolbar: the popovers grow out of its buttons. Settings and Passwords cover the
    // toolbar: they wait under them (they float above its card) until it closes.
    if !view.settings.open && !view.passwords.open && !view.onboarding.open {
        popovers::view(ui, &view.popovers, &view.window);
        downloads::view(ui, &view.downloads, &view.window);
    }
    dialogs::view(ui, &mut view.dialog, &view.window);
    permission::view(ui, &view.permission, &view.window);
    // Like the popovers, it waits under the modal panels.
    if !view.settings.open && !view.passwords.open && !view.onboarding.open {
        passwords_prompt::view(ui, &mut view.passwords_prompt, &view.window);
        autofill::prompt_view(ui, &mut view.autofill, &view.window);
        passkey_prompt::view(ui, &mut view.passkey_prompt, &view.window);
    }
    autofill::popup_view(ui, &view.autofill, &view.window);
    print::view(ui, &view.print, &view.window);
    lock::view(ui, &mut view.lock, &view.window);
    history::view(ui, &mut view.history, &view.window);
    group::view(ui, &mut view.group, &view.window);
    account::view(ui, &mut view.account, &view.window);
    palette::view(ui, &mut view.palette, &view.window);
    everything::view(ui, &mut view.everything, &view.window);
    if !view.settings.open && !view.passwords.open && !view.onboarding.open {
        circuit::view(ui, &view.circuit, &view.window);
    }
    find::view(ui, &mut view.find, &view.window);
    // Settings covers the window (its card lies in the chrome's layer, so the browser's alerts
    // and sheets still show above it).
    if let Some(Modals { settings, passwords, onboarding, config }) = modals {
        settings::view(ui, &view.settings, settings, config, &view.window);
        if let Some((panel, vault)) = passwords {
            passwords::view(ui, &view.passwords, panel, vault, config, &view.window);
        }
        if let Some(tour) = onboarding {
            onboarding::view(ui, &view.onboarding, tour, config, &view.window);
        }
    }
    // The browser's alerts (the restart notice, confirmations) after the modal panels: the
    // topmost layer, so a press on their buttons is theirs and never dismisses a panel under
    // them.
    alerts::view(ui, &view.alert, &view.window);
    // Last: menus open over everything, sheets included.
    menus::view(ui, &view.menus, &view.window);
}

/// A row placed at `slot` (pt), its children centred vertically: the root of an area that
/// fills a slot of the old UI. `width`: the slot's width, or `None` to size to the content
/// (put the content in one child row and read its width back for the slot).
pub(crate) fn area(
    ui: &mut Ui<Msg>,
    key: &'static str,
    slot: Frame,
    width: Option<f32>,
    children: impl FnOnce(&mut Ui<Msg>),
) {
    // A bar beside the page: its glass samples only the bar (the page is never behind it).
    let row = ui
        .row(key, children)
        .at([slot.origin.x, slot.origin.y])
        .height(slot.size.y)
        .align(Align::Center)
        .backdrop_clip();
    if let Some(width) = width {
        row.width(width);
    }
}

/// The fade of the buttons that swap places with the sidebar's slide (the sidebar header's
/// New Tab Group and toggle, and the toolbar's toggle capsule): `target` 1 shows them, 0 hides
/// them. A quick spring (`motion.sidebar_chrome`), a linear cross-fade under Reduce Motion.
pub(crate) fn sidebar_chrome_fade(ui: &mut Ui<Msg>, key: &'static str, target: f32) -> f32 {
    let fade = if ui.theme().motion.moves() {
        ui.animated(key, target, axion_kit::MotionToken::SidebarChrome)
    } else {
        let crossfade = ui.theme().motion.reduce.crossfade;
        ui.animated_exact(key, target, axion_kit::Motion::linear(crossfade))
    };
    fade.clamp(0.0, 1.0)
}

/// The window's close, minimize and zoom buttons (custom decorations), in the row being built.
pub(crate) fn window_buttons(ui: &mut Ui<Msg>, window: &WindowView, pinned: bool) {
    let buttons = ui
        .window_buttons("lights")
        .a11y_labels(tr("Close"), tr("Minimize"), tr("Zoom"))
        .colors(window.button_colors)
        .fullscreen(window.fullscreen)
        .on_close(Msg::Run(Action::CloseWindow))
        .on_minimize(Msg::Run(Action::MinimizeWindow))
        .on_zoom(Msg::Run(Action::ToggleMaximize));
    // Pinned: at the window's corner, outside the row they are built in (see `pinned`).
    // On the chrome's glass level, above the glass of the buttons that slide under them.
    if pinned {
        buttons.pinned().layer(axion_kit::Level::CHROME);
    }
}

/// The kit image id of a site's icon (one per site, as `Favicons` keeps them).
fn favicon_image_id(url: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let site = if crate::favicons::is_internal(url) { "axion:" } else { url };
    crate::url::display_host(site).hash(&mut h);
    "favicon".hash(&mut h);
    h.finish()
}

/// The kit's rectangle type from the compositor's (both physical px).
fn kit_rect(r: Rect) -> axion_kit::Rect {
    axion_kit::Rect::new(r.origin.x, r.origin.y, r.size.x, r.size.y)
}

/// Where an old layer draws (physical px), or `None` when that is not known (text without
/// bounds): then everything counts as changed.
fn layer_bounds(layer: &Layer<'_>) -> Option<Rect> {
    fn union(a: Option<Rect>, b: Rect) -> Option<Rect> {
        Some(match a {
            None => b,
            Some(a) => {
                let min = a.origin.min(b.origin);
                let max = (a.origin + a.size).max(b.origin + b.size);
                Rect { origin: min, size: max - min }
            }
        })
    }
    let empty = Rect::new(0.0, 0.0, 0.0, 0.0);
    let content = match layer {
        Layer::Image(image) => return Some(image.rect),
        Layer::Content(content) => content,
    };
    let mut bounds = None;
    for quad in &content.quads {
        // A shadow reaches its blur beyond its rectangle.
        bounds = union(bounds, quad.rect.inset(-quad.softness.max(0.0) * 2.0));
    }
    for image in &content.images {
        bounds = union(bounds, image.rect);
    }
    for icon in &content.icons {
        bounds = union(bounds, icon.rect);
    }
    for text in &content.text {
        let b = text.bounds;
        if b.left == i32::MIN || b.top == i32::MIN || b.right == i32::MAX || b.bottom == i32::MAX {
            return None;
        }
        let r = Rect::new(b.left as f32, b.top as f32, (b.right - b.left) as f32, (b.bottom - b.top) as f32);
        bounds = union(bounds, r);
    }
    // A clipped layer draws only inside its clip.
    match (bounds, content.clip) {
        (Some(b), Some(clip)) => {
            let min = b.origin.max(clip.origin);
            let max = (b.origin + b.size).min(clip.origin + clip.size);
            Some(Rect { origin: min, size: (max - min).max(Vec2::ZERO) })
        }
        (bounds, _) => Some(bounds.unwrap_or(empty)),
    }
}

/// Frames the kit may build again in one window frame (slot widths and messages settle).
const SETTLE_PASSES: usize = 3;

impl Browser {
    pub(super) fn new_kit_host(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        config: &Config,
        dark: bool,
    ) -> KitHost<Msg> {
        KitHost::new(device, queue, config, dark)
    }

    /// Runs the kit for this window frame (after the old UI's layout): builds when wanted, sizes
    /// the slots, handles the messages and keys it produced. Lays the old UI out again when a
    /// slot or a message changed it.
    pub(super) fn kit_frame(&mut self) {
        let active = self.window_in_front();
        if self.kit_window_active != Some(active) {
            self.kit_window_active = Some(active);
            self.kit.window_focused(active);
        }
        self.kit_capture_pointer();
        #[cfg(windows)]
        self.sync_snap_button();
        self.sync_now_playing_art();
        self.passwords_before_kit();
        self.sync_overview_images();
        self.sync_playlist_images();
        for _ in 0..SETTLE_PASSES {
            let mut view = View::gather(self);
            if self.kit_view.as_ref() != Some(&view) {
                self.kit.invalidate();
                self.sync_kit_images(&view);
            }
            let (size, scale) = (self.logical_size(), self.scale());
            let passwords = self.passwords.borrow();
            let host = Modals {
                settings: &mut self.settings,
                passwords: Some((&mut self.passwords_panel, &passwords)),
                onboarding: Some(&mut self.onboarding),
                config: &mut self.config,
            };
            let (messages, keys) = self.kit.frame(size, scale, |ui| build(ui, &mut view, Some(host)));
            drop(passwords);
            let text = view.toolbar.address.text.clone();
            let query = view.overview.query.clone();
            self.dialog_after_kit(&view.dialog);
            self.lock_after_kit(&view.lock);
            self.passwords_prompt_after_kit(&view.passwords_prompt);
            self.autofill_after_kit(&view.autofill);
            self.passkey_prompt_after_kit(&view.passkey_prompt);
            self.history_after_kit(&view.history);
            self.playlist_page_after_kit(&view.playlist);
            self.group_after_kit(&view.group);
            self.account_after_kit(&view.account);
            self.palette_after_kit(&view.palette);
            self.everything_after_kit(&view.everything);
            self.find_after_kit(&view.find);
            self.responsive_after_kit(&view.responsive);
            self.start_after_kit(&view.start);
            self.kit_view = Some(view);
            let typed = text != self.toolbar_ui.address;
            self.address_changed(text);
            let searched = self.overview_query_changed(query);
            // The zoom back into the page ends the overview; its field and scroll settle.
            let zoomed = self.overview_after_kit();
            // The sidebar's spring moves the old layout (laid out again inside).
            let slid = self.sidebar_after_kit() | self.tab_bar_after_kit();
            let set = self.settings_after_kit() | self.passwords_after_kit() | self.onboarding_after_kit();
            let handled = !messages.is_empty() || !keys.is_empty() || typed || searched || zoomed || set;
            for msg in messages {
                self.kit_message(msg);
            }
            self.kit_keys(keys);
            self.address_focus();
            self.kit_focus_built();
            if !handled && !slid {
                break;
            }
            self.ui.layout();
            self.kit.invalidate();
        }
        self.access_after_kit();
        if self.kit.wants_frame() {
            // An animation runs: the next frame comes at once.
            self.idle_redraw_at = None;
        }
    }

    /// F6 (`Action::CycleFocus`): from the page to the controls (the focus ring on the toolbar's
    /// first control, then Tab and Shift+Tab move through toolbar, tabs and sidebar), and from
    /// the controls back to the page.
    pub(super) fn cycle_focus(&mut self) {
        let in_controls = self.kit.wants_keys();
        if in_controls {
            self.kit.blur();
            if let Some(view) = self.key_view() {
                self.engine.set_focus(view, true);
            }
        } else if self.kit.focus_first(&["toolbar/", "tabbar/", "sidebar"])
            && let Some(view) = self.key_view()
        {
            self.engine.set_focus(view, false);
        }
        self.idle_redraw_at = None;
    }

    /// F10 (`Action::FocusToolbar`): the keyboard goes to the toolbar's first control (the page
    /// gives up the focus); Tab and Shift+Tab move along it.
    pub(super) fn focus_toolbar(&mut self) {
        if self.kit.focus_first(&["toolbar/"])
            && let Some(view) = self.key_view()
        {
            self.engine.set_focus(view, false);
        }
        self.idle_redraw_at = None;
    }

    /// Screen readers (`crate::a11y`): their requests become kit input for the next frame, the
    /// tree of the build that just ran goes to them, and a finished download is announced.
    fn access_after_kit(&mut self) {
        self.page_access_follow();
        let page_rect = self.page_access.is_some().then(|| self.page_rect());
        let Some(access) = &mut self.access else { return };
        let actions = access.take_actions();
        if !actions.is_empty() {
            for request in &actions {
                if let Some(page) = self.page_access.as_mut() {
                    let view = page.view;
                    let engine = &mut self.engine;
                    if page.action(&mut |m: &str, p: &str| engine.devtools_call(view, m, p), request) {
                        if request.action != accesskit::Action::ScrollIntoView {
                            // The page takes the keyboard (a focus, a click, new text).
                            self.kit.blur();
                            self.engine.set_focus(view, true);
                        }
                        continue;
                    }
                }
                if !self.kit.ui().accessibility_action(request) {
                    tracing::debug!(action = ?request.action, "accessibility request not taken");
                }
            }
            self.kit.invalidate();
            self.idle_redraw_at = None;
        }
        if self.config.preferences.accessibility.announce_downloads {
            let downloads = &self.downloads;
            let seq = downloads.borrow().finished_count();
            access.announce_download(seq, || downloads.borrow().last_finished_text());
        }
        // Nothing below runs (or allocates) unless a screen reader listens or a dump is wanted.
        let page = self.page_access.as_mut().filter(|p| p.enabled).zip(page_rect).map(|(page, r)| {
            crate::a11y::PageGraft { page, rect: [r.origin.x, r.origin.y, r.size.x, r.size.y] }
        });
        let tabs = &self.tabs;
        access.sync(
            self.kit.ui_ref(),
            self.kit.builds(),
            || match tabs.active().map(|t| t.title.as_str()).filter(|t| !t.is_empty()) {
                Some(title) => tr_fmt!("{title} - Axion", title = title),
                None => tr("Axion").to_owned(),
            },
            page,
        );
    }

    fn kit_message(&mut self, msg: Msg) {
        match msg {
            Msg::Run(action) => self.run(action),
            Msg::Toolbar(m) => self.toolbar_message(m),
            Msg::ToolbarEdit(m) => self.toolbar_edit_message(m),
            Msg::TabBar(m) => self.tab_bar_message(m),
            Msg::Sidebar(m) => self.sidebar_message(m),
            Msg::Overview(m) => self.overview_message(m),
            Msg::Popover(m) => self.popover_message(m),
            Msg::Downloads(m) => self.downloads_message(m),
            Msg::Menu(m) => self.menus_message(m),
            Msg::Find(m) => self.find_message(m),
            Msg::Responsive(m) => self.responsive_message(m),
            Msg::Circuit(m) => self.circuit_message(m),
            Msg::Palette(m) => self.palette_message(m),
            Msg::Everything(m) => self.everything_message(m),
            Msg::Account(m) => self.account_message(m),
            Msg::Alert(m) => self.alert_message(m),
            Msg::Group(m) => self.group_message(m),
            Msg::History(m) => self.history_message(m),
            Msg::Lock(m) => self.lock_message(m),
            Msg::Print(m) => self.print_message(m),
            Msg::Permission(m) => self.permission_message(m),
            Msg::PasswordsPrompt(m) => self.passwords_prompt_message(m),
            Msg::Autofill(m) => self.autofill_ui_message(m),
            Msg::PasskeyPrompt(m) => self.passkey_prompt_message(m),
            Msg::Dialog(m) => self.dialog_message(m),
            Msg::Player(m) => self.player_message(m),
            Msg::NowPlaying(m) => self.now_playing_message(m),
            Msg::Playlist(m) => self.playlist_page_message(m),
            Msg::Start(m) => self.start_page_message(m),
        }
    }

    /// Gives the keyboard to the widget that waited to be built (`kit_focus_after_build`).
    fn kit_focus_built(&mut self) {
        let Some(path) = &self.kit_focus_after_build else { return };
        let key = Ui::<Msg>::key_for(path);
        if self.kit.ui_ref().rect_of(key).is_some() {
            self.kit.set_focus(Some(key));
            self.kit_focus_after_build = None;
        }
    }

    /// Keys no kit widget used go through the keymap, like keys anywhere else (↑/↓ in the
    /// address field move its suggestions' highlight).
    fn kit_keys(&mut self, keys: Vec<Chord>) {
        for chord in keys {
            if self.city_key(&chord) {
                continue;
            }
            if self.settings_key(&chord) || self.passwords_key(&chord) || self.onboarding_key(&chord) {
                continue;
            }
            if self.search_panel_key(&chord) {
                continue;
            }
            if self.address_key_pressed(&chord) {
                continue;
            }
            if chord == escape() && self.overview_escape() {
                continue;
            }
            if chord == escape() && self.playlist_escape() {
                continue;
            }
            if self.list_sheet_chord(&chord) {
                continue;
            }
            if self.start_kit_key(&chord) {
                continue;
            }
            if self.find.is_open()
                && chord.modifiers == Default::default()
                && let axion_config::Key::Named(name) = &chord.key
                && (name == "Up" || name == "Down")
            {
                self.find.step(&mut self.engine, name == "Down");
                continue;
            }
            if self.palette.is_open()
                && chord.modifiers == Default::default()
                && let axion_config::Key::Named(name) = &chord.key
                && (name == "Up" || name == "Down")
            {
                self.palette.move_selection(if name == "Up" { -1 } else { 1 });
                self.kit.invalidate();
                continue;
            }
            if let Some(action) = self.keymap.action_for(&chord) {
                if action == Action::Quit {
                    self.quit_app = true;
                    self.quit_at = Some(Instant::now());
                } else {
                    self.run(action);
                }
            }
        }
    }

    /// The old planes the kit lies on (see the module docs).
    fn kit_anchors(&self) -> [axion_ui::taffy::NodeId; 4] {
        self.chrome.kit_anchor_planes()
    }

    /// Whether the pointer at `p` belongs to the kit (see the module docs).
    pub(super) fn kit_takes_pointer(&self, p: Vec2) -> bool {
        let anchors = self.kit_anchors();
        self.kit.takes_pointer(p, self.ui.covers_above(&anchors, p))
    }

    /// The pointer moved: the kit takes it where it lies on top. Returns whether it did (then
    /// neither the old UI nor the page see the move).
    pub(super) fn kit_pointer_moved(&mut self, p: Vec2) -> bool {
        let taken = self.kit_takes_pointer(p);
        self.kit.pointer_moved(p, taken)
    }

    /// A button press or release: the kit takes it where it lies on top or holds the press.
    /// A press elsewhere takes the kit's keyboard focus away.
    pub(super) fn kit_button(&mut self, button: winit::event::MouseButton, pressed: bool, p: Vec2) -> bool {
        let Some(button) = pointer_button(button) else { return false };
        let taken = self.kit_takes_pointer(p);
        let took = self.kit.button(button, pressed, p, taken);
        if pressed && !took && self.kit.press_outside(p) {
            // It closed an open popover or menu of the kit, and does nothing else.
            self.idle_redraw_at = None;
            return true;
        }
        if took {
            self.idle_redraw_at = None;
            // A press on the kit takes the keyboard from the old UI's fields, as a press on an
            // old button does.
            if pressed && self.ui.focused().is_some() {
                let events = self.ui.blur();
                self.handle_ui_events(events);
            }
        }
        took
    }

    /// Wheel and touchpad scrolling over the kit (`None`: the fingers left the touchpad).
    pub(super) fn kit_scroll(&mut self, delta: Option<Vec2>) -> bool {
        if !self.pointer.is_some_and(|p| self.kit_takes_pointer(p)) {
            return false;
        }
        // The page scrolls down for a positive y; the kit's content moves up for one.
        self.kit.scroll(delta.map(|d| -d));
        true
    }

    /// A key, when the kit has the keyboard (see the module docs). Returns whether it took it.
    pub(super) fn kit_keyboard(&mut self, event: &winit::event::KeyEvent) -> bool {
        if !self.kit.wants_keys() && !self.kit_modal() {
            return false;
        }
        let Some(chord) = input::chord(event, self.modifiers) else { return false };
        if event.state.is_pressed() && self.address_prekey(&chord) {
            return true;
        }
        let text = (!self.modifiers.ctrl && !self.modifiers.logo).then_some(event.text.as_deref()).flatten();
        self.kit.key(chord, event.state.is_pressed(), text);
        true
    }

    /// Whether a kit menu, sheet or alert is up: it has the keyboard (arrows, Return, Esc, type
    /// select), whatever had it before.
    pub(super) fn kit_modal(&self) -> bool {
        self.context_menus.is_open()
            || self.dialogs.is_open()
            || self.print_dialog.is_open()
            || self.lock_screen.is_alert_open()
            || self.history_sheet.is_open()
            || self.group_sheet.is_open()
            || self.update_alert.is_open()
            || self.add_account.is_open()
            || self.settings.is_open()
            || self.passwords_panel.is_open()
            || self.onboarding.is_open()
    }

    /// Input method events go to a focused kit text input, else to the focused field of the page.
    pub(super) fn kit_ime(&mut self, event: &winit::event::Ime) {
        if self.kit.ime_area().is_some() {
            self.kit.ime(event);
        } else {
            self.page_ime_event(event);
        }
    }

    /// The IME follows the kit's focused text input, else the page's (a text field with the
    /// focus): on or off, and its candidate window at the caret.
    pub(super) fn kit_sync_ime(&mut self) {
        let wish = match self.kit.ime_area() {
            Some(r) => {
                self.page_ime_cancel();
                Some((glam::Vec2::new(r.x, r.y), glam::Vec2::new(r.w, r.h)))
            }
            None => self.page_ime_wish(),
        };
        if wish.is_some() != self.kit_ime_allowed {
            self.kit_ime_allowed = wish.is_some();
            self.window.set_ime_allowed(self.kit_ime_allowed);
        }
        if let Some((pos, size)) = wish
            && self.ime_area != wish
        {
            self.ime_area = wish;
            tracing::debug!(?pos, ?size, "IME candidate area");
            self.window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(f64::from(pos.x), f64::from(pos.y)),
                winit::dpi::LogicalSize::new(f64::from(size.x), f64::from(size.y)),
            );
        } else if wish.is_none() {
            self.ime_area = None;
        }
    }

    /// The kit's cursor while it has the pointer.
    pub(super) fn kit_cursor(&self) -> Option<winit::window::CursorIcon> {
        self.kit.cursor()
    }

    /// The frame (pt) a kit widget was laid out at last (capture aids anchor menus to it).
    pub(super) fn kit_rect_of(&self, path: &str) -> axion_kit::Rect {
        self.kit.ui_ref().rect_of(Ui::<Msg>::key_for(path)).unwrap_or_default()
    }

    /// The kit image of `url`'s site icon, when one is known (`sync_kit_images` registers it).
    pub(super) fn kit_favicon(&self, url: &str) -> Option<u64> {
        self.favicons.get(url).map(|_| favicon_image_id(url))
    }

    /// Registers the site icons `view` shows with the kit's compositor (again when the icons
    /// changed).
    fn sync_kit_images(&mut self, view: &View) {
        let generation = self.favicons.generation();
        if generation != self.kit_images.0 {
            self.kit_images = (generation, std::collections::HashSet::new());
        }
        let urls: Vec<String> = view
            .tab_bar
            .tabs
            .iter()
            .filter(|t| t.favicon.is_some())
            .filter_map(|t| find_tab(&self.tabs, &self.parked, t.view).map(|t| t.url.clone()))
            .chain(view.toolbar.address.rows.iter().filter(|r| r.favicon.is_some()).map(|r| r.url.clone()))
            .chain(self.tabs.active().map(|t| t.url.clone()))
            .chain(self.toolbar_ui.icon_override.clone().flatten())
            .chain(view.history.lines.iter().filter_map(|(_, line)| match line {
                history::Line::Row(row) => Some(row.url.clone()),
                history::Line::Header { .. } => None,
            }))
            .collect();
        if view.popovers.open.is_some() {
            popovers::register_images(self);
        }
        if view.downloads.popover || view.downloads.sheet {
            let kinds: Vec<_> = view.downloads.rows.entries().iter().map(|e| e.kind).collect();
            self.file_icons.ensure(kinds, &self.device, &self.queue, &mut self.kit);
        }
        if view.account.photo.is_some() {
            account::register_images(self);
        }
        if view.permission.prompt.as_ref().is_some_and(|p| p.picker.is_some()) {
            permission::register_images(self);
        }
        for url in urls {
            let id = favicon_image_id(&url);
            if self.kit_images.1.contains(&id) {
                continue;
            }
            if let Some((texture, _)) = self.favicons.get(&url) {
                self.kit.set_image(id, texture, false);
                self.kit_images.1.insert(id);
            }
        }
    }

    /// Windows: tells the frame hook where the zoom button is (as last laid out, physical px),
    /// so resting
    /// the pointer on it shows Windows 11's snap layouts.
    #[cfg(windows)]
    fn sync_snap_button(&mut self) {
        let shown = crate::window_frame::lights_wanted(&self.config, self.window_fullscreen());
        let scale = self.scale();
        let ui = self.kit.ui();
        let rect = ["toolbar/content/lights/zoom", "sidebar/lights/zoom"]
            .into_iter()
            .map(Ui::<Msg>::key_for)
            .filter(|_| shown)
            .filter(|&key| ui.key_path(key).is_some())
            .find_map(|key| ui.rect_of(key))
            .filter(|r| r.w > 0.0 && r.h > 0.0)
            // The kit lays out in points; Windows hit-tests in physical pixels.
            .map(|r| {
                let s = scale;
                (
                    (r.x * s) as i32,
                    (r.y * s) as i32,
                    ((r.x + r.w) * s).ceil() as i32,
                    ((r.y + r.h) * s).ceil() as i32,
                )
            });
        crate::platform::windows::set_zoom_button(&self.window, rect);
    }

    /// Capture aids (`lights-hover`, `lights-press-*`): the pointer rests on (or holds) a window
    /// button, wherever the buttons are now.
    fn kit_capture_pointer(&mut self) {
        let Some(light) = self.frame.hover_override else { return };
        let ui = self.kit.ui();
        let rect = ["toolbar/content/lights", "sidebar/lights"]
            .into_iter()
            .map(|group| format!("{group}/{}", light.key()))
            .map(|path| Ui::<Msg>::key_for(&path))
            .filter(|&key| ui.key_path(key).is_some())
            .find_map(|key| ui.rect_of(key));
        let Some(rect) = rect else {
            // Not built yet: the next frame looks again.
            self.kit.invalidate();
            return;
        };
        let p = Vec2::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        if self.kit.ui().pointer() != Some([p.x, p.y]) {
            self.kit.pointer_moved(p, true);
            if self.frame.press_override == Some(light) {
                self.kit.button(axion_kit::PointerButton::Primary, true, p, true);
            }
        }
    }
}

/// The old UI's layers under the kit as last drawn: what tells the kit which part of its
/// backdrop changed.
#[derive(Default)]
pub(crate) struct UnderTracker {
    /// Fingerprints and bounds (physical px) of the layers.
    layers: Vec<(u64, Option<Rect>)>,
    /// The fingerprint of the clear colour.
    clear: u64,
    /// `engine.counters().page_frames` then.
    page_frames: u64,
}

impl UnderTracker {
    /// What changed since the last drawn frame: `scene` is this frame's, `page` the page card
    /// (which changes its content with every page frame, counted by `page_frames`).
    pub(crate) fn damage(&mut self, scene: &Scene<'_>, page: Rect, page_frames: u64) -> Damage {
        let prints = scene.layer_fingerprints();
        let layers: Vec<(u64, Option<Rect>)> = prints
            .iter()
            .skip(1)
            .zip(&scene.layers)
            .map(|(&print, layer)| (print, layer_bounds(layer)))
            .collect();
        let clear = prints.first().copied().unwrap_or_default();
        let mut damage = Damage::default();
        if layers.len() != self.layers.len() || self.clear != clear {
            damage = Damage::ALL;
        } else {
            for (new, old) in layers.iter().zip(&self.layers) {
                if new.0 == old.0 {
                    continue;
                }
                for bounds in [new.1, old.1] {
                    match bounds {
                        Some(r) => damage = damage.chrome(kit_rect(r)),
                        None => damage.all = true,
                    }
                }
            }
        }
        if page_frames != self.page_frames {
            damage = damage.page(kit_rect(page));
        }
        self.page_frames = page_frames;
        self.layers = layers;
        self.clear = clear;
        damage
    }
}

/// Draws the kit over the old compositor's target and presents the frame on `output` (see
/// `crate::kit_host`): `over` are the old planes above the kit, `damage` what changed in the
/// target since the last frame.
pub(crate) fn present(
    compositor: &mut Compositor,
    kit: &mut KitHost<Msg>,
    fonts: &mut glyphon::FontSystem,
    over: &[Layer<'_>],
    output: &wgpu::TextureView,
    damage: Damage,
) {
    let Some((base, base_view)) = compositor.target().map(|(t, v)| (t.clone(), v.clone())) else {
        return;
    };
    kit.compose(&base, damage);
    let (texture, view) = if over.is_empty() {
        (base, base_view)
    } else {
        compositor.draw_over(&base, over, fonts).unwrap_or((base, base_view))
    };
    compositor.present(&texture, &view, output);
}

#[cfg(test)]
mod address_prompt_tests {
    use super::*;

    fn pending(passkey: bool, permission: bool, passwords: bool, autofill: bool) -> Pending {
        Pending { passkey, permission, passwords, autofill }
    }

    /// Only one prompt is drawn under the address field, and a passkey request wins over the
    /// vault's unlock prompt (the bug: both were drawn over each other).
    #[test]
    fn one_prompt_wins_the_address_field() {
        use AddressPrompt::*;
        assert_eq!(AddressPrompt::winner(Pending::default()), None);
        assert_eq!(AddressPrompt::winner(pending(true, true, true, true)), Some(Passkey));
        assert_eq!(AddressPrompt::winner(pending(true, false, true, false)), Some(Passkey));
        assert_eq!(AddressPrompt::winner(pending(false, true, true, true)), Some(Permission));
        assert_eq!(AddressPrompt::winner(pending(false, false, true, true)), Some(Passwords));
        assert_eq!(AddressPrompt::winner(pending(false, false, false, true)), Some(Autofill));
    }

    /// The unlock prompt is hidden while a passkey prompt is open (it stays pending in the
    /// vault's state and is drawn again afterwards); the passkey prompt is kept.
    #[test]
    fn the_unlock_prompt_waits_while_a_passkey_prompt_is_open() {
        let unlock = || {
            let content = crate::passwords::PromptView::Unlock {
                host: "google.com".into(),
                error: None,
                revealed: false,
            };
            passwords_prompt::State { content: Some(content), password: "typed".into(), focus: true }
        };
        let mut permission = permission::State::default();
        let mut passwords = unlock();
        let mut autofill = autofill::State {
            prompt: Some(crate::autofill::PromptView::Verify {
                host: "shop.example".into(),
                line: String::new(),
                error: None,
                revealed: false,
            }),
            password: "x".into(),
            focus: true,
            ..Default::default()
        };
        one_address_prompt(true, &mut permission, &mut passwords, &mut autofill);
        assert_eq!(passwords, passwords_prompt::State::default());
        assert_eq!(autofill, autofill::State::default());
        // Answered: the pending unlock prompt is drawn again, the AutoFill one still waits.
        let mut passwords = unlock();
        let mut autofill = autofill::State {
            prompt: Some(crate::autofill::PromptView::Verify {
                host: "shop.example".into(),
                line: String::new(),
                error: None,
                revealed: false,
            }),
            ..Default::default()
        };
        one_address_prompt(false, &mut permission, &mut passwords, &mut autofill);
        assert_eq!(passwords, unlock());
        assert!(autofill.prompt.is_none());
    }
}

#[cfg(test)]
mod tests {
    //! The host end to end without a window: the old chrome and a fake page drawn by the old
    //! compositor, the kit's screens over them, an old popover above both, on a headless GPU
    //! (`AXION_GPU=high|low`; skipped without one). `AXION_KIT_HOST_CAPTURE=DIR` writes the
    //! frames as PNGs; `AXION_KIT_HOST_BENCH=N` times N frames of a playing page with and without
    //! the kit (run with `--ignored --nocapture`, see `bench_page_frames`).

    use std::time::Instant;

    use axion_compositor::headless::HeadlessGpu;
    use axion_compositor::{Content, ImageDraw, Quad};

    use super::*;
    use crate::chrome::{Chrome, KitSlot};

    const OUTPUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    struct Rig {
        gpu: HeadlessGpu,
        config: Config,
        ui: axion_ui::Ui,
        chrome: Chrome,
        kit: KitHost<Msg>,
        compositor: Compositor,
        under: UnderTracker,
        page: wgpu::Texture,
        page_view: wgpu::TextureView,
        output: wgpu::Texture,
        output_view: wgpu::TextureView,
        window: Vec2,
        scale: f32,
        page_frames: u64,
        history: (bool, bool),
        /// An old popover above the kit, over the toolbar's left end (pt).
        popover: Option<Frame>,
        /// The tab overview's state (shown when `shown`).
        overview: overview::State,
        /// The fullscreen player's state (shown when `on`).
        player: player::State,
        /// The Now Playing card (the mini player), shown when it has a frame.
        now_playing: now_playing::State,
        /// Settings (shown when open).
        settings: crate::settings::SettingsPanel,
    }

    impl Rig {
        fn new(dark: bool, sidebar: bool, window: Vec2, scale: f32) -> Option<Self> {
            let gpu = HeadlessGpu::new()?;
            let mut config = Config::default();
            config.layout.sidebar_visible = sidebar;
            config.appearance.theme =
                if dark { axion_config::ThemeMode::Dark } else { axion_config::ThemeMode::Light };
            let mut ui = axion_ui::Ui::new(axion_ui::Theme::new(&config, dark), scale);
            let chrome = Chrome::build(&mut ui, &config);
            let compositor = Compositor::new(&gpu.device, &gpu.queue, OUTPUT, &mut ui.fonts());
            let kit = KitHost::new(&gpu.device, &gpu.queue, &config, dark);
            let px = ((window.x * scale) as u32, (window.y * scale) as u32);
            let texture = |label, format, usage| {
                gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: px.0, height: px.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
            };
            let page = texture(
                "fake page",
                wgpu::TextureFormat::Rgba8Unorm,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            );
            let output = texture("fake surface", OUTPUT, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let (page_view, output_view) =
                (page.create_view(&Default::default()), output.create_view(&Default::default()));
            let mut rig = Self {
                gpu,
                config,
                ui,
                chrome,
                kit,
                compositor,
                under: UnderTracker::default(),
                page,
                page_view,
                output,
                output_view,
                window,
                scale,
                page_frames: 0,
                history: (true, false),
                popover: None,
                overview: overview::State::default(),
                player: player::State::default(),
                now_playing: now_playing::State::default(),
                settings: crate::settings::SettingsPanel::new(),
            };
            rig.paint_page(0);
            Some(rig)
        }

        /// A new page frame: warm and cool bands under the toolbar, moving with `n`.
        fn paint_page(&mut self, n: u32) {
            let (w, h) = (self.page.width(), self.page.height());
            let mut pixels = Vec::with_capacity((4 * w * h) as usize);
            for y in 0..h {
                for x in 0..w {
                    let band = ((x + 3 * n) / (w / 8).max(1)) % 3;
                    let rgb = match (y < h / 5, band) {
                        (true, 0) => [0xFF, 0x8D, 0x28],
                        (true, 1) => [0x00, 0x88, 0xFF],
                        (true, _) => [0xAF, 0x52, 0xDE],
                        (false, _) if (x / 40 + y / 40) % 2 == 0 => [0xF4, 0xF4, 0xF6],
                        _ => [0xFF, 0xFF, 0xFF],
                    };
                    pixels.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 0xFF]);
                }
            }
            self.gpu.queue.write_texture(
                self.page.as_image_copy(),
                &pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * w),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            self.page_frames += 1;
        }

        fn view(&self) -> View {
            View {
                window: WindowView {
                    size: self.window,
                    fullscreen: false,
                    button_colors: WindowButtonColors::from_config(&self.config.window),
                },
                toolbar: toolbar::State::new(&self.chrome, &self.ui, &self.config, self.history),
                tab_bar: tab_bar::State::default(),
                sidebar: sidebar::State::new(&self.chrome, &self.ui, &self.config),
                overview: self.overview.clone(),
                popovers: popovers::State::default(),
                downloads: downloads::State::default(),
                menus: menus::State::default(),
                find: find::State::default(),
                responsive: responsive::State::default(),
                circuit: circuit::State::default(),
                palette: palette::State::default(),
                everything: everything::State::default(),
                account: account::State::default(),
                alert: alerts::State::default(),
                group: group::State::default(),
                history: history::State::default(),
                lock: lock::State::default(),
                print: print::State::default(),
                permission: permission::State::default(),
                passwords_prompt: passwords_prompt::State::default(),
                autofill: autofill::State::default(),
                passkey_prompt: passkey_prompt::State::default(),
                dialog: dialogs::State::default(),
                player: self.player.clone(),
                now_playing: self.now_playing.clone(),
                settings: settings::State { open: self.settings.is_open(), version: self.settings.version() },
                passwords: passwords::State::default(),
                onboarding: onboarding::State::default(),
                playlist: playlist_page::State::default(),
                start: start_page::State::default(),
                icons: 0,
            }
        }

        /// Lays out the old chrome and runs the kit like `Browser::kit_frame`; returns the
        /// kit's messages.
        fn layout(&mut self) -> Vec<Msg> {
            self.ui.set_viewport(self.window, self.scale);
            let mut out = Vec::new();
            for _ in 0..SETTLE_PASSES {
                self.chrome.update(&mut self.ui);
                self.chrome.apply_layout(&mut self.ui, &self.config, self.window);
                self.ui.layout();
                let mut view = self.view();
                self.kit.invalidate();
                let host = Modals {
                    settings: &mut self.settings,
                    passwords: None,
                    onboarding: None,
                    config: &mut self.config,
                };
                let (messages, _) =
                    self.kit.frame(self.window, self.scale, |ui| build(ui, &mut view, Some(host)));
                out.extend(messages);
            }
            out
        }

        /// Composes and presents one frame (the old UI, the kit, the popover).
        fn draw(&mut self) {
            let px = (self.output.width(), self.output.height());
            let page = self.chrome.page_rect(&self.config, self.window);
            let page_px = Rect { origin: page.origin * self.scale, size: page.size * self.scale };
            let mut under = vec![Layer::Image(ImageDraw::new(&self.page_view, page_px))];
            let mut over = Vec::new();
            self.ui.paint_split(&self.chrome.kit_anchor_planes(), &mut under, &mut over);
            if let Some(p) = self.popover {
                let rect = Rect { origin: p.origin * self.scale, size: p.size * self.scale };
                over.push(Layer::Content(Content {
                    quads: vec![Quad::fill(rect, 12.0 * self.scale, [0.2, 0.75, 0.35, 1.0])],
                    ..Default::default()
                }));
            }
            let scene = Scene { clear: [0.9, 0.9, 0.9, 1.0], layers: under };
            self.compositor.render_offscreen(&scene, &mut self.ui.fonts(), px);
            let damage = self.under.damage(&scene, page_px, self.page_frames);
            present(
                &mut self.compositor,
                &mut self.kit,
                &mut self.ui.fonts(),
                &over,
                &self.output_view,
                damage,
            );
        }

        fn pixels(&self) -> (u32, u32, Vec<u8>) {
            let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            self.compositor.read_back().expect("read back")
        }

        fn pixel(&self, p: Vec2) -> [u8; 4] {
            let (w, _, px) = self.pixels();
            let (x, y) = ((p.x * self.scale) as u32, (p.y * self.scale) as u32);
            let i = (4 * (y * w + x)) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        }

        /// The centre of a kit widget (pt).
        fn centre(&mut self, path: &str) -> Vec2 {
            let key = Ui::<Msg>::key_for(path);
            let r = self.kit.ui().rect_of(key).unwrap_or_else(|| panic!("no {path}"));
            Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
        }

        fn save(&self, name: &str) {
            let Some(dir) = std::env::var_os("AXION_KIT_HOST_CAPTURE") else { return };
            let (w, h, px) = self.pixels();
            let path = std::path::Path::new(&dir).join(name);
            image::RgbaImage::from_raw(w, h, px).expect("frame size").save(&path).expect("png");
            eprintln!("wrote {} on {}", path.display(), self.gpu.name());
        }
    }

    /// The kit draws over the old chrome and the page, an old popover over the kit; a click on
    /// a kit button sends its message; an idle kit adds no work.
    #[test]
    fn the_kit_lies_between_the_bars_and_the_popovers() {
        for (dark, sidebar) in [(false, false), (true, false), (false, true), (true, true)] {
            let Some(mut rig) = Rig::new(dark, sidebar, Vec2::new(1280.0, 800.0), 2.0) else {
                eprintln!("no GPU: skipped");
                return;
            };
            rig.layout();
            rig.draw();
            let scheme = if dark { "dark" } else { "light" };
            let side = if sidebar { "sidebar" } else { "toolbar" };
            rig.save(&format!("kit-host-{scheme}-{side}.png"));

            // The close button is red where the old chrome is grey.
            let lights = if sidebar { "sidebar/lights/close" } else { "toolbar/content/lights/close" };
            let close = rig.centre(lights);
            let [r, g, b, _] = rig.pixel(close);
            assert!(r > 200 && g < 140 && b < 140, "{scheme} {side}: close button is red, got {r} {g} {b}");
            if sidebar {
                assert!(rig.chrome.kit_slot(&rig.ui, KitSlot::SidebarHeader).is_some());
            }

            // A click on Back goes back (through the keymap's action).
            let back = rig.centre("toolbar/content/nav/back");
            rig.kit.pointer_moved(back, rig.kit.takes_pointer(back, false));
            assert!(rig.kit.button(axion_kit::PointerButton::Primary, true, back, true));
            assert!(rig.kit.button(axion_kit::PointerButton::Primary, false, back, false));
            let messages = rig.layout();
            assert!(messages.contains(&Msg::Run(Action::Back)), "{messages:?}");
            assert!(!rig.kit.takes_pointer(back, true), "an old plane above the kit takes it");

            // An old popover over the window buttons covers them.
            rig.popover = Some(Frame::new(close.x - 30.0, close.y - 20.0, 120.0, 60.0));
            rig.draw();
            let [r, g, b, _] = rig.pixel(close);
            assert!(g > r && g > b, "{scheme} {side}: the popover lies above the kit, got {r} {g} {b}");
            rig.save(&format!("kit-host-{scheme}-{side}-popover.png"));
            rig.popover = None;

            // Idle: once the pointer left and the hover faded, the kit builds nothing new.
            rig.kit.pointer_left();
            let settle = Instant::now();
            while rig.kit.wants_frame() && settle.elapsed().as_secs_f32() < 3.0 {
                let mut view = rig.view();
                rig.kit.frame(rig.window, rig.scale, |ui| build(ui, &mut view, None));
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
            assert!(!rig.kit.wants_frame(), "the kit settles");
            rig.draw();
            let version = rig.kit.version();
            for _ in 0..3 {
                let (messages, keys) =
                    rig.kit.frame(rig.window, rig.scale, |_| unreachable!("an idle kit builds"));
                assert!(messages.is_empty() && keys.is_empty());
            }
            assert_eq!(rig.kit.version(), version);
        }
    }

    /// An overview of `tabs` cards over the page's place: every third without a picture (the
    /// placeholder), the fake page's frame as the others' thumbnails.
    fn overview_rig(rig: &mut Rig, tabs: usize, dark_query: Option<&str>) {
        const THUMB: u64 = 0x7E57;
        rig.kit.set_image(THUMB, rig.page_view.clone(), false);
        let area = rig.chrome.page_rect(&rig.config, rig.window);
        let cards = (0..tabs)
            .map(|i| overview::Card {
                view: axion_engine::ViewId(i as u32 + 1),
                title: format!("Tab {} - a page with a fairly long title", i + 1),
                icon: None,
                fallback: axion_kit::Icon::Globe,
                image: (i % 3 != 2).then_some(THUMB),
                cover: None,
                color: None,
                blank: i % 7 == 6,
                active: i == 0,
            })
            .collect();
        rig.overview = overview::State {
            shown: true,
            open: true,
            area,
            title: format!("{tabs} Tabs"),
            icon: None,
            private: false,
            private_window: false,
            query: dark_query.unwrap_or_default().to_owned(),
            cards,
            others: Vec::new(),
            focus: Some(axion_engine::ViewId(1)),
            from_plus: false,
            aspect: area.size.x / area.size.y,
            middle_click_closes: true,
        };
    }

    /// Runs the kit until its animations settle (at most 3 s).
    fn settle(rig: &mut Rig) {
        let start = Instant::now();
        loop {
            let mut view = rig.view();
            let host = Modals {
                settings: &mut rig.settings,
                passwords: None,
                onboarding: None,
                config: &mut rig.config,
            };
            rig.kit.frame(rig.window, rig.scale, |ui| build(ui, &mut view, Some(host)));
            if !rig.kit.wants_frame() || start.elapsed().as_secs_f32() > 3.0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }

    /// Settings: the panel centred over the dimmed window, its close button in its top left
    /// corner (light and dark; `AXION_KIT_HOST_CAPTURE=DIR` keeps the frames).
    #[test]
    fn settings_is_a_panel_over_the_dimmed_window() {
        for dark in [false, true] {
            let Some(mut rig) = Rig::new(dark, true, Vec2::new(1440.0, 900.0), 1.0) else {
                eprintln!("no GPU: skipped");
                return;
            };
            rig.layout();
            settle(&mut rig);
            rig.layout();
            rig.draw();
            let corner = Vec2::new(rig.window.x - 6.0, rig.window.y - 6.0);
            let before = rig.pixel(corner);
            rig.settings.open();
            rig.settings.select(crate::settings::PaneId::Tabs);
            rig.layout();
            settle(&mut rig);
            rig.layout();
            rig.draw();
            let scheme = if dark { "dark" } else { "light" };
            rig.save(&format!("settings-{scheme}.png"));
            let after = rig.pixel(corner);
            assert!(after[1] + 10 < before[1], "{scheme}: the window dims, {before:?} -> {after:?}");
            let panel = rig.kit.ui().rect_of(Ui::<Msg>::key_for(crate::settings::PANEL)).expect("panel");
            let centre = Vec2::new(panel.x + panel.w / 2.0, panel.y + panel.h / 2.0);
            assert!((centre - rig.window / 2.0).length() < 1.0, "{panel:?}");
            let close =
                rig.kit.ui().key_paths().into_iter().find(|p| p.ends_with("/top/close")).expect("close");
            let at = rig.centre(&close);
            rig.kit.pointer_moved(at, true);
            assert!(rig.kit.button(axion_kit::PointerButton::Primary, true, at, true));
            assert!(rig.kit.button(axion_kit::PointerButton::Primary, false, at, true));
            rig.layout();
            let messages = rig.settings.take_posted();
            assert!(messages.iter().any(|m| matches!(m, crate::settings::Msg::Close)));
        }
    }

    /// The overview fills the page's place with cards (3, 8 and 40 tabs, light and dark;
    /// `AXION_KIT_HOST_CAPTURE=DIR` keeps the frames); a click on a card selects its tab, on
    /// the "+" tile makes a new one.
    #[test]
    fn the_overview_shows_cards_and_selects_them() {
        for dark in [false, true] {
            for tabs in [3usize, 8, 40] {
                let Some(mut rig) = Rig::new(dark, false, Vec2::new(1440.0, 900.0), 2.0) else {
                    eprintln!("no GPU: skipped");
                    return;
                };
                overview_rig(&mut rig, tabs, None);
                rig.layout();
                settle(&mut rig);
                rig.layout();
                rig.draw();
                let scheme = if dark { "dark" } else { "light" };
                rig.save(&format!("overview-{tabs}-{scheme}.png"));
                // The ground is the window's colour, not the page's bands.
                let area = rig.overview.area;
                let [r, g, b, _] = rig.pixel(area.origin + Vec2::new(4.0, area.size.y - 4.0));
                assert!(r.abs_diff(g) < 8 && g.abs_diff(b) < 8, "{scheme}: grey ground, got {r} {g} {b}");
                let paths = rig.kit.ui().key_paths();
                let card = paths
                    .iter()
                    .find(|p| p.ends_with("/card-1"))
                    .unwrap_or_else(|| panic!("no card in {paths:?}"))
                    .clone();
                let at = rig.centre(&card);
                rig.kit.pointer_moved(at, true);
                assert!(rig.kit.button(axion_kit::PointerButton::Primary, true, at, true));
                assert!(rig.kit.button(axion_kit::PointerButton::Primary, false, at, true));
                let messages = rig.layout();
                assert!(
                    messages.contains(&Msg::Overview(overview::Msg::Select(axion_engine::ViewId(1)))),
                    "{messages:?}"
                );
                if tabs == 3 {
                    // The close button is always there, in the thumbnail's corner.
                    settle(&mut rig);
                    rig.layout();
                    rig.draw();
                    rig.save(&format!("overview-hover-{scheme}.png"));
                    let close = format!("{card}/thumb/close");
                    let at = rig.centre(&close);
                    rig.kit.pointer_moved(at, true);
                    assert!(rig.kit.button(axion_kit::PointerButton::Primary, true, at, true));
                    assert!(rig.kit.button(axion_kit::PointerButton::Primary, false, at, true));
                    let messages = rig.layout();
                    let closed = Msg::Overview(overview::Msg::Close(axion_engine::ViewId(1)));
                    assert!(messages.contains(&closed), "{messages:?}");
                    let plus = paths
                        .iter()
                        .find(|p| p.starts_with("overview/") && p.ends_with("/new-tab"))
                        .expect("a + button")
                        .clone();
                    let at = rig.centre(&plus);
                    rig.kit.pointer_moved(at, true);
                    assert!(rig.kit.button(axion_kit::PointerButton::Primary, true, at, true));
                    assert!(rig.kit.button(axion_kit::PointerButton::Primary, false, at, true));
                    let messages = rig.layout();
                    assert!(messages.contains(&Msg::Overview(overview::Msg::NewTab)), "{messages:?}");
                    let done = paths
                        .iter()
                        .find(|p| p.starts_with("overview/") && p.ends_with("/done"))
                        .expect("a Done button")
                        .clone();
                    let at = rig.centre(&done);
                    rig.kit.pointer_moved(at, true);
                    assert!(rig.kit.button(axion_kit::PointerButton::Primary, true, at, true));
                    assert!(rig.kit.button(axion_kit::PointerButton::Primary, false, at, true));
                    let messages = rig.layout();
                    assert!(messages.contains(&Msg::Overview(overview::Msg::Done)), "{messages:?}");
                    // The pill's other segment switches to the private tabs.
                    let pill = paths.iter().find(|p| p.ends_with("/sets")).expect("the set pill").clone();
                    let mut at = rig.centre(&pill);
                    at.x = rig.kit.ui().rect_of(Ui::<Msg>::key_for(&pill)).expect("pill").x + 12.0;
                    rig.kit.pointer_moved(at, true);
                    assert!(rig.kit.button(axion_kit::PointerButton::Primary, true, at, true));
                    assert!(rig.kit.button(axion_kit::PointerButton::Primary, false, at, true));
                    let messages = rig.layout();
                    assert!(
                        messages.contains(&Msg::Overview(overview::Msg::ShowPrivate(true))),
                        "{messages:?}"
                    );
                }
            }
        }
    }

    /// The overview's zoom with 24 tabs (plan §8 scene 4): the page shrinking into its card and
    /// growing back, frame after frame. `AXION_GPU=low cargo test -p axion-app --release
    /// bench_overview_zoom -- --ignored --nocapture`.
    #[test]
    #[ignore = "a bench"]
    fn bench_overview_zoom() {
        let frames: u32 =
            std::env::var("AXION_KIT_HOST_BENCH").ok().and_then(|n| n.parse().ok()).unwrap_or(240);
        let Some(mut rig) = Rig::new(false, true, Vec2::new(1280.0, 720.0), 2.0) else {
            eprintln!("no GPU: skipped");
            return;
        };
        // `AXION_BENCH_VARIANT=noshadow|noradius|flat|nopictures|12tabs` takes one cost away, to
        // see what a frame spends its time on.
        let variant = std::env::var("AXION_BENCH_VARIANT").unwrap_or_default();
        let mut config = rig.config.clone();
        match variant.as_str() {
            "noshadow" => config.controls.overview.card_shadow.opacity = 0.0,
            "noradius" => config.controls.overview.card_radius = 0.0,
            "flat" => config.glass.style = axion_config::GlassStyle::Flat,
            _ => {}
        }
        rig.kit = KitHost::new(&rig.gpu.device, &rig.gpu.queue, &config, false);
        rig.config = config;
        let tabs = if variant == "12tabs" { 12 } else { 24 };
        overview_rig(&mut rig, tabs, None);
        if variant == "nopictures" {
            for card in &mut rig.overview.cards {
                card.image = None;
            }
        }
        rig.overview.open = false;
        rig.layout();
        rig.draw();
        let mut ms = Vec::with_capacity(frames as usize);
        // The parts of a frame: the kit's build + layout (CPU), recording the draws (CPU), and
        // what the GPU still needs after that.
        let (mut build_ms, mut record_ms, mut gpu_ms) = (Vec::new(), Vec::new(), Vec::new());
        let mut zooming = 0;
        for _ in 0..frames {
            if !rig.kit.wants_frame() {
                rig.overview.open = !rig.overview.open;
                rig.kit.invalidate();
            }
            let _ = rig.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            let started = Instant::now();
            let mut view = rig.view();
            rig.kit.frame(rig.window, rig.scale, |ui| build(ui, &mut view, None));
            let built = Instant::now();
            rig.draw();
            let recorded = Instant::now();
            let _ = rig.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            let done = Instant::now();
            ms.push((done - started).as_secs_f64() * 1e3);
            build_ms.push((built - started).as_secs_f64() * 1e3);
            record_ms.push((recorded - built).as_secs_f64() * 1e3);
            gpu_ms.push((done - recorded).as_secs_f64() * 1e3);
            zooming += usize::from(rig.kit.wants_frame());
        }
        let p50 = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        println!(
            "  parts (p50): build + layout {:.3} ms, record {:.3} ms, GPU after recording {:.3} ms",
            p50(&mut build_ms),
            p50(&mut record_ms),
            p50(&mut gpu_ms)
        );
        ms.sort_by(f64::total_cmp);
        println!(
            "overview zoom, 24 tabs, at {}x{} px on {}: p50 {:.3} ms p99 {:.3} ms ({zooming} of {} frames \
             mid-zoom; build + layout + compose + present, waited per frame)",
            rig.output.width(),
            rig.output.height(),
            rig.gpu.name(),
            ms[ms.len() / 2],
            ms[(ms.len() - 1) * 99 / 100],
            ms.len()
        );
    }

    /// Times frames of a playing page: the old compositor alone (as before the kit) against the
    /// old UI + kit + present. `AXION_KIT_HOST_BENCH=N AXION_GPU=low cargo test -p axion-app
    /// --release bench_page_frames -- --ignored --nocapture`.
    #[test]
    #[ignore = "a bench"]
    fn bench_page_frames() {
        let frames: u32 =
            std::env::var("AXION_KIT_HOST_BENCH").ok().and_then(|n| n.parse().ok()).unwrap_or(120);
        let Some(mut rig) = Rig::new(false, true, Vec2::new(1280.0, 720.0), 2.0) else {
            eprintln!("no GPU: skipped");
            return;
        };
        rig.layout();
        rig.draw();
        let wait = |rig: &Rig| {
            let _ = rig.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        };
        let time = |rig: &mut Rig, with_kit: bool| -> (f64, f64) {
            let mut ms = Vec::with_capacity(frames as usize);
            for n in 0..frames {
                rig.paint_page(n);
                wait(rig);
                let started = Instant::now();
                if with_kit {
                    rig.draw();
                } else {
                    let px = (rig.output.width(), rig.output.height());
                    let page = rig.chrome.page_rect(&rig.config, rig.window);
                    let page_px = Rect { origin: page.origin * rig.scale, size: page.size * rig.scale };
                    let mut layers = vec![Layer::Image(ImageDraw::new(&rig.page_view, page_px))];
                    rig.ui.paint(&mut layers);
                    let scene = Scene { clear: [0.9, 0.9, 0.9, 1.0], layers };
                    rig.compositor.render(&scene, &mut rig.ui.fonts(), &rig.output_view, px);
                }
                wait(rig);
                ms.push(started.elapsed().as_secs_f64() * 1e3);
            }
            ms.sort_by(f64::total_cmp);
            (ms[ms.len() / 2], ms[(ms.len() - 1) * 99 / 100])
        };
        let before = time(&mut rig, false);
        let after = time(&mut rig, true);
        println!(
            "page frames at {}x{} px on {}: old compositor alone p50 {:.3} ms p99 {:.3} ms; \
             with the kit p50 {:.3} ms p99 {:.3} ms (CPU encode + GPU, waited per frame)",
            rig.output.width(),
            rig.output.height(),
            rig.gpu.name(),
            before.0,
            before.1,
            after.0,
            after.1
        );
    }

    /// The fullscreen player over a video filling the window: its controls (`shown`), the
    /// captions.
    fn player_rig(rig: &mut Rig, shown: bool) {
        // Below the toolbar, which the rig draws as well.
        let top = 100.0;
        let area = Frame::new(0.0, top, rig.window.x, rig.window.y - top);
        let controls = player::Controls {
            playing: true,
            loading: false,
            silent: false,
            volume: 0.6,
            timeline: 0.35,
            elapsed: "12:04".into(),
            remaining: "−22:31".into(),
            seekable: true,
            heading: Some("Big Buck Bunny - Blender Foundation - example.com".into()),
            offers: [false, true, true, true],
            menu: None,
            playlist: Some(false),
            skip: "10".into(),
        };
        rig.player = player::State {
            on: true,
            area: Some(area),
            controls: shown.then_some(controls),
            cue: "A caption line under the picture".into(),
            cover: None,
            captions: Some(crate::captions::CaptionStyle {
                size: 26.0,
                max_width: area.size.x * 0.8,
                bottom: 40.0,
                opacity: 0.6,
                max_lines: 3,
            }),
            progress: [6.0, 28.0],
        };
    }

    /// The player's states, light and dark (`AXION_KIT_HOST_CAPTURE=DIR` keeps the frames): the
    /// controls are glass that follows the appearance (white glyphs on dark glass, dark glyphs on
    /// light glass); a click on play sends its control; the volume pill opens on hover;
    /// hidden controls build nothing more once they faded out.
    #[test]
    fn the_player_shows_its_controls_and_hides_them_for_free() {
        use crate::player::{Control, MenuKind, MenuRow};
        for dark in [false, true] {
            let Some(mut rig) = Rig::new(dark, false, Vec2::new(1280.0, 720.0), 2.0) else {
                eprintln!("no GPU: skipped");
                return;
            };
            let scheme = if dark { "dark" } else { "light" };
            player_rig(&mut rig, true);
            rig.layout();
            settle(&mut rig);
            rig.layout();
            rig.draw();
            rig.save(&format!("player-{scheme}.png"));
            // The play glyph is white on dark glass and dark on light glass.
            let play = rig.centre("player-centre/play");
            let [r, g, b, _] = rig.pixel(play + Vec2::new(-4.0, 0.0));
            if dark {
                assert!(r > 200 && g > 200 && b > 200, "{scheme}: white glyph, got {r} {g} {b}");
            } else {
                assert!(r < 120 && g < 120 && b < 120, "{scheme}: dark glyph, got {r} {g} {b}");
            }
            // The timeline sits in a glass capsule of its own (the mini player's has none):
            // the glass shows beside the elapsed time, unlike the page just above the bar.
            let bar = rig.kit.ui().rect_of(Ui::<Msg>::key_for("player-bar")).expect("timeline capsule");
            assert_eq!(bar.h, 30.0, "{scheme}: the capsule is as tall as the bar");
            let inside = rig.pixel(Vec2::new(bar.x + 9.0, bar.y + bar.h / 2.0));
            let above = rig.pixel(Vec2::new(bar.x + 9.0, bar.y - 12.0));
            assert_ne!(inside, above, "{scheme}: glass behind the timeline");
            // The volume: hovering the round button opens the pill and leaves the size alone.
            let key = Ui::<Msg>::key_for("player-volume/mute");
            let before = rig.kit.ui().rect_of(key).expect("volume button");
            assert_eq!((before.w, before.h), (30.0, 30.0));
            assert!(rig.kit.ui().rect_of(Ui::<Msg>::key_for("player-volume-pill")).is_none());
            let volume = rig.centre("player-volume/mute");
            rig.kit.pointer_moved(volume, true);
            rig.layout();
            settle(&mut rig);
            rig.layout();
            rig.draw();
            rig.save(&format!("player-volume-{scheme}.png"));
            let after = rig.kit.ui().rect_of(key).expect("volume button");
            assert_eq!((after.w, after.h), (30.0, 30.0), "{scheme}: no growth on hover");
            assert!(
                rig.kit.ui().rect_of(Ui::<Msg>::key_for("player-volume-pill")).is_some(),
                "{scheme}: the slider pill is open"
            );
            rig.kit.pointer_left();
            rig.layout();
            settle(&mut rig);
            rig.layout();
            rig.kit.pointer_moved(play, true);
            assert!(rig.kit.button(axion_kit::PointerButton::Primary, true, play, true));
            assert!(rig.kit.button(axion_kit::PointerButton::Primary, false, play, true));
            let messages = rig.layout();
            assert!(
                messages.contains(&Msg::Player(player::Msg::Control(Control::PlayPause))),
                "{messages:?}"
            );

            // The speed menu open.
            if let Some(c) = &mut rig.player.controls {
                c.menu = Some((
                    MenuKind::Speed,
                    ["2×", "1.5×", "1.25×", "1×", "0.75×", "0.5×"]
                        .iter()
                        .map(|l| MenuRow {
                            label: (*l).into(),
                            checked: *l == "1×",
                            action: axion_media::Action::Toggle,
                        })
                        .collect(),
                ));
            }
            rig.kit.pointer_left();
            rig.layout();
            settle(&mut rig);
            rig.layout();
            rig.draw();
            rig.save(&format!("player-menu-{scheme}.png"));

            // Loading: the spinner takes the play button's place; the sound off.
            if let Some(c) = &mut rig.player.controls {
                c.menu = None;
                c.loading = true;
                c.silent = true;
                c.volume = 0.0;
            }
            rig.layout();
            settle(&mut rig);
            rig.layout();
            rig.draw();
            rig.save(&format!("player-loading-{scheme}.png"));

            // Hidden: the controls fade out, the captions stay and drop to the bottom.
            player_rig(&mut rig, false);
            rig.kit.invalidate();
            settle(&mut rig);
            rig.layout();
            rig.draw();
            rig.save(&format!("player-hidden-{scheme}.png"));
            assert!(!rig.kit.wants_frame(), "{scheme}: the fade ended");
            let version = rig.kit.version();
            for n in 0..5 {
                rig.paint_page(n);
                let (messages, _) =
                    rig.kit.frame(rig.window, rig.scale, |_| unreachable!("hidden controls build"));
                assert!(messages.is_empty());
                rig.draw();
            }
            assert_eq!(rig.kit.version(), version, "{scheme}: page frames cost the hidden player nothing");
        }
    }

    /// The mini player (the sidebar's Now Playing card) is glass that follows the appearance,
    /// with a thin line for its timeline (`AXION_KIT_HOST_CAPTURE=DIR` keeps the frames).
    #[test]
    fn the_mini_player_is_appearance_glass_with_a_thin_timeline() {
        for dark in [false, true] {
            let Some(mut rig) = Rig::new(dark, true, Vec2::new(1280.0, 720.0), 2.0) else {
                eprintln!("no GPU: skipped");
                return;
            };
            let scheme = if dark { "dark" } else { "light" };
            rig.now_playing = now_playing::State {
                frame: Some(Frame::new(500.0, 520.0, 260.0, 150.0)),
                title: "Big Buck Bunny".into(),
                subtitle: "Blender Foundation".into(),
                playing: true,
                timeline: 0.4,
                elapsed: "3:12".into(),
                remaining: "\u{2212}5:40".into(),
                seekable: true,
                can_next: true,
                tile: now_playing::Tile::Glyph,
                art: 0,
                art_side: 56.0,
                compact: false,
                floating: false,
            };
            rig.layout();
            settle(&mut rig);
            rig.layout();
            rig.draw();
            rig.save(&format!("mini-{scheme}.png"));
        }
    }

    /// Page frames of a playing video while the player's controls fade in and out (the done
    /// criterion of E9: no frame over a video frame's budget while they animate).
    /// `AXION_GPU=low cargo test -p axion-app --release bench_player_fades -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore = "a bench"]
    fn bench_player_fades() {
        let frames: u32 =
            std::env::var("AXION_KIT_HOST_BENCH").ok().and_then(|n| n.parse().ok()).unwrap_or(360);
        let Some(mut rig) = Rig::new(false, false, Vec2::new(1280.0, 720.0), 2.0) else {
            eprintln!("no GPU: skipped");
            return;
        };
        player_rig(&mut rig, true);
        rig.layout();
        rig.draw();
        let wait = |rig: &Rig| {
            let _ = rig.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        };
        let (mut fading, mut hidden, mut shown) = (Vec::new(), Vec::new(), Vec::new());
        let mut on = true;
        let mut since = 0;
        let mut toggles = 0;
        for n in 0..frames {
            // Toggle a few frames after the last fade ended.
            if !rig.kit.wants_frame() {
                since += 1;
                if since > 20 {
                    on = !on;
                    toggles += 1;
                    player_rig(&mut rig, on);
                    rig.kit.invalidate();
                    since = 0;
                }
            }
            rig.paint_page(n);
            wait(&rig);
            let started = Instant::now();
            let animating = rig.kit.wants_frame();
            let mut view = rig.view();
            rig.kit.frame(rig.window, rig.scale, |ui| build(ui, &mut view, None));
            rig.draw();
            wait(&rig);
            let ms = started.elapsed().as_secs_f64() * 1e3;
            match (animating, on) {
                (true, _) => fading.push(ms),
                (false, true) => shown.push(ms),
                (false, false) => hidden.push(ms),
            }
            // The kit's clock runs on wall time: pace at 60 Hz so the fades take their time.
            let budget = std::time::Duration::from_micros(16_667);
            std::thread::sleep(budget.saturating_sub(started.elapsed()));
        }
        let stats = |v: &mut Vec<f64>| {
            if v.is_empty() {
                return (0, 0.0, 0.0, 0.0);
            }
            v.sort_by(f64::total_cmp);
            (v.len(), v[v.len() / 2], v[(v.len() - 1) * 99 / 100], v[v.len() - 1])
        };
        let (f, s, h) = (stats(&mut fading), stats(&mut shown), stats(&mut hidden));
        println!(
            "player page frames at {}x{} px on {}, {toggles} show/hide fades: fading {} frames p50 {:.3} \
             p99 {:.3} max {:.3} ms; shown {} p50 {:.3} p99 {:.3} max {:.3}; hidden {} p50 {:.3} p99 \
             {:.3} max {:.3} (build + compose + present, waited per frame)",
            rig.output.width(),
            rig.output.height(),
            rig.gpu.name(),
            f.0,
            f.1,
            f.2,
            f.3,
            s.0,
            s.1,
            s.2,
            s.3,
            h.0,
            h.1,
            h.2,
            h.3
        );
    }
}

//! The toolbar's kit part (E1 grows it into the whole toolbar, spec §4.1): the window buttons
//! (while the sidebar is closed), the sidebar toggle and the back/forward glass group, in the
//! slot at the toolbar's left end (`Chrome::kit_slot(KitSlot::Toolbar)`), which is as wide as
//! this content ([`content_width`]).

use axion_compositor::Rect as Frame;
use axion_config::{Action, Config};
use axion_i18n::tr;
use axion_kit::{Icon, Ui};

use super::{Browser, Msg as ScreenMsg, WindowView, area, window_buttons};
use crate::chrome::{Chrome, KitSlot};

/// The toolbar's own messages (none yet: its buttons run keymap actions).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {}

/// What the toolbar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The slot (pt), while the toolbar shows one.
    pub slot: Option<Frame>,
    pub lights: bool,
    pub sidebar_toggle: bool,
    pub back: bool,
    pub forward: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// The capsules' gap and the room after the window buttons (`[layout]`).
    pub gap: f32,
    pub lights_margin: f32,
    /// Room before the window buttons, so the first one's centre sits at
    /// `layout.traffic_light_center_x` from the window's left edge.
    pub lights_lead: f32,
}

pub(crate) fn state(b: &Browser) -> State {
    let tab = b.tabs.active();
    let history = (tab.is_some_and(|t| t.can_go_back), tab.is_some_and(|t| t.can_go_forward));
    State::new(&b.chrome, &b.ui, &b.config, history)
}

impl State {
    /// From the old chrome's layout and the shown tab's history (`can go back, forward`).
    pub(crate) fn new(chrome: &Chrome, ui: &axion_ui::Ui, config: &Config, history: (bool, bool)) -> Self {
        let bar = chrome.kit_bar();
        let layout = &config.layout;
        // A floating sidebar lies over the toolbar's left end.
        let slot = chrome.kit_slot(ui, KitSlot::Toolbar).filter(|_| !bar.sidebar_floating);
        let first_left = layout.traffic_light_center_x - layout.traffic_light_size / 2.0;
        Self {
            slot,
            lights_lead: slot.map_or(0.0, |s| (first_left - s.origin.x).max(0.0)),
            lights: bar.lights,
            sidebar_toggle: bar.sidebar_toggle,
            back: bar.back,
            forward: bar.forward,
            can_go_back: history.0,
            can_go_forward: history.1,
            gap: layout.capsule_gap,
            lights_margin: layout.traffic_light_margin,
        }
    }
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView) {
    let Some(slot) = s.slot else { return };
    area(ui, "toolbar", slot, None, |ui| {
        ui.row("content", |ui| {
            if s.lights {
                // The first button's centre sits `traffic_light_center_x` from the window's edge.
                // (The row's gap follows the spacer.)
                if s.lights_lead > s.gap {
                    ui.element("lights-lead").width(s.lights_lead - s.gap).height(0.0);
                }
                window_buttons(ui, window);
                // The window buttons keep a little more room to the controls after them.
                ui.element("lights-gap").width((s.lights_margin - s.gap).max(0.0)).height(0.0);
            }
            if s.sidebar_toggle {
                ui.toolbar_button("sidebar", Icon::Sidebar)
                    .tooltip(tr("Show Sidebar"))
                    .on_click(ScreenMsg::Run(Action::ToggleSidebar));
            }
            if s.back {
                ui.glass_group("nav", |ui| {
                    ui.toolbar_button("back", Icon::ChevronLeft)
                        .enabled(s.can_go_back)
                        .tooltip(tr("Back"))
                        .on_click(ScreenMsg::Run(Action::Back));
                    if s.forward {
                        ui.toolbar_button("forward", Icon::ChevronRight)
                            .enabled(s.can_go_forward)
                            .tooltip(tr("Forward"))
                            .on_click(ScreenMsg::Run(Action::Forward));
                    }
                })
                .dividers();
            }
        })
        .gap(s.gap)
        .align(axion_kit::Align::Center);
    });
}

/// How wide the toolbar's content was laid out (pt): the slot's width (0 while hidden).
pub(crate) fn content_width(ui: &Ui<ScreenMsg>) -> f32 {
    let key = Ui::<ScreenMsg>::key_for("toolbar/content");
    if ui.key_path(key).is_none() {
        return 0.0;
    }
    ui.rect_of(key).map_or(0.0, |r| r.w)
}

impl Browser {
    pub(super) fn toolbar_message(&mut self, msg: Msg) {
        match msg {}
    }
}

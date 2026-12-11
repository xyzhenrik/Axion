//! The sidebar's kit part (E3 grows it into the whole sidebar, spec §4.4): today its header,
//! with the window buttons (custom decorations) at the left and the sidebar toggle at the
//! right, in the header's slot (`Chrome::kit_slot(KitSlot::SidebarHeader)`).

use axion_compositor::Rect as Frame;
use axion_config::{Action, Config};
use axion_i18n::tr;
use axion_kit::{Icon, Ui};

use super::{Browser, Msg as ScreenMsg, WindowView, area, window_buttons};
use crate::chrome::{Chrome, KitSlot};

/// The sidebar's own messages (none yet: its toggle runs a keymap action).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {}

/// What the sidebar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The header's slot (pt), while the sidebar is shown.
    pub header: Option<Frame>,
    pub lights: bool,
    /// Room before the window buttons (see `toolbar::State::lights_lead`).
    pub lights_lead: f32,
}

pub(crate) fn state(b: &Browser) -> State {
    State::new(&b.chrome, &b.ui, &b.config)
}

impl State {
    /// From the old chrome's layout.
    pub(crate) fn new(chrome: &Chrome, ui: &axion_ui::Ui, config: &Config) -> Self {
        let header = chrome.kit_slot(ui, KitSlot::SidebarHeader);
        let layout = &config.layout;
        let first_left = layout.traffic_light_center_x - layout.traffic_light_size / 2.0;
        Self {
            header,
            lights: chrome.kit_bar().sidebar_lights,
            lights_lead: header.map_or(0.0, |h| (first_left - h.origin.x).max(0.0)),
        }
    }
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &State, window: &WindowView) {
    let Some(header) = s.header else { return };
    area(ui, "sidebar", header, Some(header.size.x), |ui| {
        if s.lights {
            if s.lights_lead > 0.0 {
                ui.element("lights-lead").width(s.lights_lead).height(0.0);
            }
            window_buttons(ui, window);
        }
        ui.spacer();
        ui.toolbar_button("toggle", Icon::Sidebar)
            .tooltip(tr("Hide Sidebar"))
            .on_click(ScreenMsg::Run(Action::ToggleSidebar));
    });
}

impl Browser {
    pub(super) fn sidebar_message(&mut self, msg: Msg) {
        match msg {}
    }
}

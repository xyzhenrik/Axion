//! Responsive Design Mode's toolbar on the kit: a strip along the top of the page area with
//! the device menu, the width and height fields, rotate, the scale and pixel ratio menus,
//! touch, the user agent, network and CPU throttling menus, the device frame toggle and close;
//! and the size label under the device. See `crate::responsive` and `browser/responsive.rs`.

use axion_compositor::Rect as Frame;
use axion_i18n::tr;
use axion_kit::{Align, ColorRole, ControlSize, Icon, Justify, TextRole, Ui};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::responsive::{self, AgentChoice, CPU_RATES, DEVICES, DPRS, NETWORKS, Network, SCALES, Scale};

/// What the toolbar sends (its menus are read back after the frame).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    Rotate,
    ToggleTouch,
    ToggleFrame,
    Close,
    /// Return in the width, height or user agent field.
    Submit,
}

/// The toolbar as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub open: bool,
    pub bar: Option<Frame>,
    pub label_rect: Frame,
    pub label: String,
    /// Index into the device menu (the last entry, "Custom", for a typed size).
    pub device: usize,
    pub width: String,
    pub height: String,
    pub dpr: usize,
    pub dpr_options: Vec<String>,
    pub scale: usize,
    pub touch: bool,
    pub agent: usize,
    pub custom_agent: String,
    pub network: usize,
    pub cpu: usize,
    pub frame: bool,
    /// The fields that have the keyboard (set while building).
    pub editing: [bool; 3],
}

/// The pixel ratios offered: the usual ones and the device's own if it is another.
pub(crate) fn dpr_values(current: f32) -> Vec<f32> {
    let mut values = DPRS.to_vec();
    if !values.iter().any(|v| (v - current).abs() < 1e-3) {
        values.push(current);
        values.sort_by(f32::total_cmp);
    }
    values
}

fn dpr_text(v: f32) -> String {
    let text = format!("{v:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}×")
}

pub(crate) fn state(b: &Browser) -> State {
    let Some(view) = b.display_view() else { return State::default() };
    let (Some(r), Some(p)) = (b.responsive_of(view), b.responsive_placement()) else {
        return State::default();
    };
    let (w, h) = r.size();
    let edits = &b.responsive_edits;
    let own = edits.view == Some(view);
    let dprs = dpr_values(r.dpr);
    State {
        open: true,
        bar: (p.bar.size.y > 0.0).then_some(p.bar),
        label_rect: p.label,
        label: responsive::size_label(r, p.scale),
        device: r.preset.unwrap_or(DEVICES.len()),
        width: if own { edits.width.clone() } else { w.to_string() },
        height: if own { edits.height.clone() } else { h.to_string() },
        dpr: dprs.iter().position(|v| (v - r.dpr).abs() < 1e-3).unwrap_or(0),
        dpr_options: dprs.iter().map(|v| dpr_text(*v)).collect(),
        scale: SCALES.iter().position(|s| *s == r.scale).unwrap_or(0),
        touch: r.touch,
        agent: match r.agent {
            AgentChoice::Device => 0,
            AgentChoice::Desktop => 1,
            AgentChoice::Custom => 2,
        },
        custom_agent: if own { edits.agent.clone() } else { r.custom_agent.clone() },
        network: NETWORKS.iter().position(|n| *n == r.network).unwrap_or(0),
        cpu: CPU_RATES.iter().position(|c| *c == r.cpu_rate).unwrap_or(0),
        frame: r.frame,
        editing: [false; 3],
    }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Responsive(msg)
}

/// The toolbar's key and its fields' paths.
pub(crate) const KEY: &str = "responsive-bar";
const LABEL: &str = "responsive-label";
const FIELDS: [&str; 3] = ["responsive-bar/width", "responsive-bar/height", "responsive-bar/agent"];

fn network_name(n: Network) -> &'static str {
    match n {
        Network::Online => tr("No Throttling"),
        Network::Fast4G => tr("Fast 4G"),
        Network::Slow4G => tr("Slow 4G"),
        Network::ThreeG => tr("3G"),
        Network::Offline => tr("Offline"),
    }
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    if !s.open {
        return;
    }
    for (i, path) in FIELDS.iter().enumerate() {
        s.editing[i] = ui.focused() == Some(Ui::<ScreenMsg>::key_for(path));
    }
    // The size label under the device.
    let label = s.label.clone();
    ui.row(LABEL, |ui| {
        ui.label(&label).text_role(TextRole::Footnote).secondary();
    })
    .at([s.label_rect.origin.x, s.label_rect.origin.y])
    .width(s.label_rect.size.x)
    .height(s.label_rect.size.y)
    .justify(Justify::Center)
    .align(Align::Center);
    let Some(bar) = s.bar else { return };

    let mut devices: Vec<String> = DEVICES.iter().map(|d| d.name.to_owned()).collect();
    devices.push(tr("Custom").to_owned());
    let scales: Vec<String> = SCALES
        .iter()
        .map(|s| match s {
            Scale::Fit => tr("Fit").to_owned(),
            Scale::Percent(p) => format!("{p} %"),
        })
        .collect();
    let agents =
        [tr("Device User Agent"), tr("Desktop User Agent"), tr("Custom User Agent…")].map(str::to_owned);
    let networks: Vec<String> = NETWORKS.iter().map(|n| network_name(*n).to_owned()).collect();
    let cpus: Vec<String> = CPU_RATES
        .iter()
        .map(|r| {
            if *r == 1 { tr("No CPU Throttling").to_owned() } else { format!("{r}× {}", tr("CPU Slowdown")) }
        })
        .collect();
    let dpr_options = s.dpr_options.clone();
    let (devices, scales, agents_r, networks, cpus, dprs) =
        (refs(&devices), refs(&scales), refs(&agents), refs(&networks), refs(&cpus), refs(&dpr_options));
    let digits = ui.measure_text("00000", TextRole::Body, false, None)[0];
    let gap = ui.theme().layout.capsule_gap;
    let (touch, frame, custom) = (s.touch, s.frame, s.agent == 2);
    let ink = |on: bool| if on { ColorRole::Accent } else { ColorRole::Label };
    ui.row(KEY, |ui| {
        let small = ControlSize::Small;
        ui.popup("device", &mut s.device, &devices).size(small).tooltip(tr("Device"));
        ui.text_field("width", &mut s.width).control_size(small).on_submit(send(Msg::Submit)).width(digits);
        ui.label("×").text_role(TextRole::Subheadline).secondary();
        ui.text_field("height", &mut s.height).control_size(small).on_submit(send(Msg::Submit)).width(digits);
        ui.toolbar_button("rotate", Icon::DeviceRotate).tooltip(tr("Rotate")).on_click(send(Msg::Rotate));
        ui.popup("scale", &mut s.scale, &scales).size(small).tooltip(tr("Scale"));
        ui.popup("dpr", &mut s.dpr, &dprs).size(small).tooltip(tr("Device Pixel Ratio"));
        ui.toolbar_button("touch", Icon::Hand)
            .ink(ink(touch))
            .tooltip(tr("Touch Events"))
            .on_click(send(Msg::ToggleTouch));
        ui.popup("agent-menu", &mut s.agent, &agents_r).size(small).tooltip(tr("User Agent"));
        if custom {
            ui.text_field("agent", &mut s.custom_agent)
                .control_size(small)
                .placeholder(tr("User Agent"))
                .on_submit(send(Msg::Submit))
                .grow(1.0);
        }
        ui.popup("network", &mut s.network, &networks).size(small).tooltip(tr("Network Throttling"));
        ui.popup("cpu", &mut s.cpu, &cpus).size(small).tooltip(tr("CPU Throttling"));
        ui.toolbar_button("frame", Icon::DevicePhone)
            .ink(ink(frame))
            .tooltip(tr("Show Device Frame"))
            .on_click(send(Msg::ToggleFrame));
        ui.spacer();
        ui.toolbar_button("close", Icon::X)
            .tooltip(tr("Exit Responsive Design Mode"))
            .on_click(send(Msg::Close));
    })
    .at([bar.origin.x, bar.origin.y])
    .width(bar.size.x)
    .height(bar.size.y)
    .gap(gap)
    .padding_x(gap)
    .align(Align::Center)
    .backdrop_clip();
}

impl Browser {
    /// The fields and menus after a kit frame: a menu's choice applies at once, a field's text
    /// once Return is pressed or the field is left.
    pub(super) fn responsive_after_kit(&mut self, s: &State) {
        let Some(view) = self.display_view() else { return };
        if !s.open || self.responsive_of(view).is_none() {
            return;
        }
        let editing = s.editing.iter().any(|e| *e);
        let edits = &mut self.responsive_edits;
        if editing {
            edits.view = Some(view);
            s.width.clone_into(&mut edits.width);
            s.height.clone_into(&mut edits.height);
            s.custom_agent.clone_into(&mut edits.agent);
        } else if edits.view == Some(view) {
            // Left the field: what it holds counts.
            self.responsive_commit();
        }
        let dprs = dpr_values(self.responsive_of(view).map_or(1.0, |r| r.dpr));
        let (device, scale, dpr, agent, network, cpu) = (s.device, s.scale, s.dpr, s.agent, s.network, s.cpu);
        self.responsive_edit(|r| {
            r.scale = SCALES.get(scale).copied().unwrap_or(r.scale);
            r.network = NETWORKS.get(network).copied().unwrap_or(r.network);
            r.cpu_rate = CPU_RATES.get(cpu).copied().unwrap_or(r.cpu_rate);
            if device < DEVICES.len() && r.preset != Some(device) {
                // A new device brings its own ratio and user agent.
                r.set_device(device);
                return;
            }
            if let Some(v) = dprs.get(dpr) {
                r.dpr = *v;
            }
            r.agent = match agent {
                1 => AgentChoice::Desktop,
                2 => AgentChoice::Custom,
                _ => AgentChoice::Device,
            };
        });
    }

    /// Applies the fields' text (a size that does not parse is dropped).
    fn responsive_commit(&mut self) {
        let edits = std::mem::take(&mut self.responsive_edits);
        let (w, h) = (edits.width.trim().parse::<u32>(), edits.height.trim().parse::<u32>());
        self.responsive_edit(|r| {
            let (cw, ch) = r.size();
            r.set_size(w.unwrap_or(cw), h.unwrap_or(ch));
            r.custom_agent = edits.agent.trim().to_owned();
        });
        self.kit.invalidate();
    }

    pub(super) fn responsive_message(&mut self, msg: Msg) {
        match msg {
            Msg::Rotate => self.responsive_edit(|r| r.rotate()),
            Msg::ToggleTouch => self.responsive_edit(|r| r.touch = !r.touch),
            Msg::ToggleFrame => self.responsive_edit(|r| r.frame = !r.frame),
            Msg::Close => {
                if let Some(view) = self.display_view() {
                    self.close_responsive(view);
                }
            }
            Msg::Submit => {
                self.responsive_commit();
                self.kit.blur();
            }
        }
        self.kit.invalidate();
    }
}

/// The options of a menu as the pop-up button takes them.
fn refs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

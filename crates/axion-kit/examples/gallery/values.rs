//! Gallery page `values` (WP-C2): switches, sliders, check boxes, radio buttons, steppers,
//! progress bars and spinners.
//!
//! Variants (`--variant`): `switch` holds the large switch pressed and drags its lens knob a
//! third of the way; `switch-hold` presses the regular switch that is on and holds it still;
//! `form-hold` presses the first settings row's switch (on) and holds it; `slider` drags the
//! volume slider's knob and holds it; `slider-stops` drags the quality
//! slider's knob 0.6 of the way to the next stop (smoothly, between the stops) and holds it;
//! `cycle` (for `--capture-sequence --frames 160`) presses the regular switch that is off,
//! holds it, drags it 60 % across, holds again and lets go (frames 5, 40-70, 110); `keys` tabs
//! to the first switch and steps the controls from the keyboard.

use axion_kit::{ColorRole, ControlSize, InputEvent, PointerButton, TextRole, Ui};

use super::{Msg, State};

/// What this page binds its controls to (`state.values`).
#[derive(Debug)]
pub struct PageState {
    pub mini: [bool; 2],
    pub regular: [bool; 2],
    pub large: [bool; 2],
    pub volume: f32,
    pub balance: f32,
    pub quality: f32,
    pub zoom: f32,
    pub checks: [bool; 3],
    pub radio: u8,
    pub count: f32,
    /// The settings rows (an inset form like iPadOS Settings' Safari > Tabs).
    pub rows: [bool; 3],
}

impl Default for PageState {
    fn default() -> Self {
        Self {
            mini: [false, true],
            regular: [false, true],
            large: [false, true],
            volume: 0.6,
            balance: 0.25,
            quality: 2.0,
            zoom: 0.4,
            checks: [false, true, false],
            radio: 1,
            count: 3.0,
            rows: [true; 3],
        }
    }
}

fn heading(ui: &mut Ui<Msg>, text: &str) {
    ui.label(text).text_role(TextRole::Headline);
}

pub fn page(ui: &mut Ui<Msg>, state: &mut State) {
    let v = &mut state.values;
    ui.column("page", |ui| {
        heading(ui, "Switches");
        ui.row("switches", |ui| {
            for (size, name, values) in [
                (ControlSize::Mini, "mini", &mut v.mini),
                (ControlSize::Medium, "regular", &mut v.regular),
                (ControlSize::Large, "large", &mut v.large),
            ] {
                let [off, on] = values;
                ui.switch((name, 0u32), off).control_size(size);
                ui.switch((name, 1u32), on).control_size(size);
            }
            let mut disabled = true;
            ui.switch("disabled", &mut disabled).enabled(false);
        })
        .gap(16.0);

        heading(ui, "Sliders");
        ui.row("sliders-1", |ui| {
            ui.slider("volume", &mut v.volume, 0.0..=1.0).width(240.0);
            ui.slider("balance", &mut v.balance, -1.0..=1.0).neutral(0.0).width(240.0);
        })
        .gap(32.0);
        ui.row("sliders-2", |ui| {
            ui.slider("quality", &mut v.quality, 0.0..=4.0).ticks(5).width(240.0);
            ui.slider("zoom", &mut v.zoom, 0.0..=1.0).unfilled().width(110.0);
            let mut fixed = 0.7;
            ui.slider("disabled", &mut fixed, 0.0..=1.0).enabled(false).width(110.0);
        })
        .gap(16.0);

        heading(ui, "Check boxes and radio buttons");
        ui.row("choices", |ui| {
            ui.column("checks", |ui| {
                let [a, b, c] = &mut v.checks;
                ui.checkbox("ads", a, "Block ads");
                ui.checkbox("trackers", b, "Block trackers");
                let mixed = *a != *b;
                ui.checkbox("all", c, "Everything").mixed(mixed);
                let mut off = false;
                ui.checkbox("disabled", &mut off, "Unavailable").enabled(false);
            })
            .gap(8.0);
            ui.radio_group("appearance", &mut v.radio, &[(0, "Light"), (1, "Dark"), (2, "Automatic")]);
        })
        .gap(48.0)
        .align(axion_kit::Align::Start);

        heading(ui, "Settings rows");
        ui.inset_form("form", |ui| {
            ui.form_section("tabs", |ui| {
                let [a, b, c] = &mut v.rows;
                ui.form_switch("color", "Show Colour in Tab Bar", a);
                ui.form_switch("hide", "Hide Tab Bar While Scrolling", b);
                ui.form_switch("background", "Open New Tabs in Background", c);
            });
        })
        .width(560.0);

        heading(ui, "Steppers and progress");
        ui.row("progress", |ui| {
            ui.stepper("count", &mut v.count, 1.0..=5.0, 1.0);
            let text = match v.count as u32 {
                1 => "1 tab",
                2 => "2 tabs",
                3 => "3 tabs",
                4 => "4 tabs",
                _ => "5 tabs",
            };
            ui.label(text);
            ui.progress("bar", Some(0.35)).width(180.0);
            ui.progress("busy", None).width(120.0);
            ui.spinner("spinner");
        })
        .gap(16.0);
    })
    .padding(24.0)
    .gap(14.0)
    .grow(1.0)
    .fill(ColorRole::WindowBackground);
}

/// The centre of the key at `path` (last frame), if it was built.
fn center(ui: &Ui<Msg>, path: &str) -> Option<[f32; 2]> {
    ui.rect_of(Ui::<Msg>::key_for(path)).filter(|r| r.w > 0.0).map(|r| r.center())
}

fn chord(s: &str) -> InputEvent {
    InputEvent::Key { chord: s.parse().expect("chord"), pressed: true }
}

/// Presses at `from` on frame `start`, then drags `dx` over 30 frames and keeps holding.
fn press_and_drag(ui: &mut Ui<Msg>, from: [f32; 2], dx: f32, start: usize, frame: usize) {
    if frame == start {
        ui.push_input(InputEvent::PointerMoved(from));
        ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
    } else if frame > start && frame <= start + 30 {
        let t = (frame - start) as f32 / 30.0;
        ui.push_input(InputEvent::PointerMoved([from[0] + dx * t, from[1]]));
    }
}

/// The centre of the knob of the slider at `path` with `share` of its range (last frame).
fn slider_knob(ui: &Ui<Msg>, path: &str, share: f32) -> Option<[f32; 2]> {
    let r = ui.rect_of(Ui::<Msg>::key_for(path)).filter(|r| r.w > 0.0)?;
    let kw = ui.theme().theme.controls.switch.regular.knob_width;
    Some([r.x + 0.5 * kw + share * (r.w - kw), r.center()[1]])
}

pub fn script(ui: &mut Ui<Msg>, state: &mut State, frame: usize) {
    match state.variant.as_str() {
        "switch" => {
            // The knob of the large switch that is off: grab it and pull it half way.
            if let Some(r) = ui.rect_of(Ui::<Msg>::key_for("page/switches/large-0")) {
                let knob = [r.x + r.h * 0.5 + 6.0, r.y + r.h * 0.5];
                if r.w > 0.0 {
                    press_and_drag(ui, knob, r.w * 0.3, 5, frame);
                }
            }
        }
        "form-hold" => {
            if frame == 5
                && let Some(p) = center(ui, "page/form/tabs/box/color/controls/switch/knob")
            {
                ui.push_input(InputEvent::PointerMoved(p));
                ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
            }
        }
        "switch-hold" => {
            if frame == 5
                && let Some(p) = center(ui, "page/switches/regular-1/knob")
            {
                ui.push_input(InputEvent::PointerMoved(p));
                ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
            }
        }
        "cycle" => {
            if let Some(r) = ui.rect_of(Ui::<Msg>::key_for("page/switches/regular-0")).filter(|r| r.w > 0.0) {
                let size = ui.theme().theme.controls.switch.regular;
                let travel = size.width - size.knob_width - 2.0 * size.margin();
                let knob = [r.x + size.margin() + 0.5 * size.knob_width, r.center()[1]];
                if frame == 5 {
                    ui.push_input(InputEvent::PointerMoved(knob));
                    ui.push_input(InputEvent::PointerButton {
                        button: PointerButton::Primary,
                        pressed: true,
                    });
                } else if (40..=70).contains(&frame) {
                    let t = (frame - 40) as f32 / 30.0;
                    ui.push_input(InputEvent::PointerMoved([knob[0] + 0.6 * travel * t, knob[1]]));
                } else if frame == 110 {
                    ui.push_input(InputEvent::PointerButton {
                        button: PointerButton::Primary,
                        pressed: false,
                    });
                }
            }
        }
        "slider" => {
            if let Some(knob) = slider_knob(ui, "page/sliders-1/volume", 0.6) {
                press_and_drag(ui, knob, -60.0, 5, frame);
            }
        }
        "slider-stops" => {
            if let Some(knob) = slider_knob(ui, "page/sliders-2/quality", 0.5) {
                let r = ui.rect_of(Ui::<Msg>::key_for("page/sliders-2/quality")).unwrap_or_default();
                let stop = 0.25 * (r.w - ui.theme().theme.controls.switch.regular.knob_width);
                press_and_drag(ui, knob, 0.6 * stop, 5, frame);
            }
        }
        "keys" => match frame {
            2 => ui.push_input(chord("Tab")),
            3 => ui.push_input(chord("Space")),
            4 => ui.push_input(chord("Tab")),
            5 => ui.push_input(chord("Left")),
            _ => {}
        },
        _ => {}
    }
}

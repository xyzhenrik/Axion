//! WP-C2: switches, sliders, check boxes, radio buttons, steppers, progress (spec §3.3, §3.4).
//! Metrics are read from the layout and the draw list; one test renders on the GPU and measures
//! the pixels.

use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::{ControlSize, FrameInfo, InputEvent, KitTheme, Level, PointerButton, Prim, Rect, Ui};

const SCALE: f32 = 2.0;
const DT: f32 = 1.0 / 120.0;

// The regular switch, measured on iPadOS 26 Settings relative to the 17 pt row title (spec
// §3.3) as a 65 x 28.5 pt track with a 38 x 24.5 pt knob, then scaled by 30 / 24.5 on purpose:
// USER DECISION, the pill (knob) of switch and slider is as tall as the Settings panel's round
// X button (`controls.settings.x_size` = 30 pt). So: a 79.59 x 34.9 pt track, a 46.53 x 30 pt
// knob 2.45 pt inside it; pressed, the knob grows 1.63 x 1.66 into the lens and leans 0.21 of
// its width toward the end it rests at.
const TRACK: [f32; 2] = [79.59, 34.9];
const KNOB: [f32; 2] = [46.53, 30.0];
const MARGIN: f32 = 2.45;
const SLIDER_TRACK: f32 = 7.35;
const PRESS: [f32; 2] = [1.63, 1.66];
const LEAN: f32 = 0.21 * KNOB[0];
const LENS: [f32; 2] = [KNOB[0] * PRESS[0], KNOB[1] * PRESS[1]];

#[derive(Default)]
struct Model {
    on: bool,
    large: bool,
    level: f32,
    stepped: f32,
    ticks: f32,
    check: bool,
    choice: u8,
    count: f32,
}

struct Harness {
    ui: Ui<()>,
    model: Model,
    time: f32,
}

fn theme(flat: bool) -> KitTheme {
    let mut config = Config::default();
    if flat {
        config.glass.style = GlassStyle::Flat;
    }
    KitTheme::from_config(&config, Scheme::Light)
}

fn reduced_motion() -> KitTheme {
    let mut config = Config::default();
    config.preferences.accessibility.reduce_motion = true;
    KitTheme::from_config(&config, Scheme::Light)
}

impl Harness {
    fn new(flat: bool) -> Self {
        let model = Model { level: 0.5, stepped: 2.0, ticks: 1.0, count: 3.0, ..Model::default() };
        let mut h = Self { ui: Ui::new(theme(flat)), model, time: 0.0 };
        h.frames(2);
        h
    }

    fn frame(&mut self) {
        let m = &mut self.model;
        let info = FrameInfo { viewport: [600.0, 400.0], scale: SCALE, time: self.time };
        self.ui.frame(info, |ui| {
            ui.column("page", |ui| {
                ui.row("switches", |ui| {
                    ui.switch("regular", &mut m.on);
                    ui.switch("large", &mut m.large).control_size(ControlSize::Large);
                })
                .gap(20.0);
                ui.slider("level", &mut m.level, 0.0..=1.0).width(200.0);
                ui.slider("stepped", &mut m.stepped, 0.0..=10.0).step(1.0).width(200.0);
                ui.slider("ticks", &mut m.ticks, 0.0..=4.0).ticks(5).width(200.0);
                ui.checkbox("check", &mut m.check, "Check me");
                ui.radio_group("radio", &mut m.choice, &[(0, "A"), (1, "B"), (2, "C")]);
                ui.stepper("count", &mut m.count, 1.0..=5.0, 1.0);
                ui.progress("bar", Some(0.25)).width(200.0);
            })
            .padding(20.0)
            .gap(12.0);
        });
        self.time += DT;
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    fn rect(&self, path: &str) -> Rect {
        self.ui.rect_of(Ui::<()>::key_for(path)).unwrap_or_else(|| panic!("{path} was not built"))
    }

    fn moved(&mut self, p: [f32; 2]) {
        self.ui.push_input(InputEvent::PointerMoved(p));
    }

    fn button(&mut self, pressed: bool) {
        self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
    }

    fn click(&mut self, p: [f32; 2]) {
        self.moved(p);
        self.button(true);
        self.frame();
        self.button(false);
        self.frames(60);
    }

    fn key(&mut self, chord: &str) {
        self.ui.push_input(InputEvent::Key { chord: chord.parse().expect("chord"), pressed: true });
        self.frames(60);
    }

    /// Glass shapes of the chrome level, in pt.
    fn glass(&self) -> Vec<Rect> {
        let layer = self.ui.draw_list().layer(Level::CHROME);
        layer.glass.shapes.iter().map(|s| pt(s.rect)).collect()
    }
}

fn pt(r: Rect) -> Rect {
    Rect::new(r.x / SCALE, r.y / SCALE, r.w / SCALE, r.h / SCALE)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

fn assert_size(r: Rect, w: f32, h: f32, what: &str) {
    assert!(close(r.w, w) && close(r.h, h), "{what}: {} × {}, expected {w} × {h}", r.w, r.h);
}

#[test]
fn switch_metrics_follow_spec() {
    let h = Harness::new(false);
    let track = h.rect("page/switches/regular");
    let knob = h.rect("page/switches/regular/knob");
    assert_size(track, TRACK[0], TRACK[1], "regular track");
    assert_size(knob, KNOB[0], KNOB[1], "regular knob");
    assert!(
        close(knob.x - track.x, MARGIN) && close(knob.y - track.y, MARGIN),
        "margin 2: {knob:?} in {track:?}"
    );
    // The large one keeps the shape, scaled the same: 91.84 x 40.41, knob 53.88 x 34.9.
    let large = h.rect("page/switches/large");
    assert_size(large, 91.84, 40.41, "large track");
    assert_size(h.rect("page/switches/large/knob"), 53.88, 34.9, "large knob");
    assert!(h.glass().is_empty(), "no glass at rest");
}

/// The user wants the pill as tall as the Settings panel's X button; slider and switch share it.
#[test]
fn the_knob_keeps_the_pill_height() {
    let c = Config::default();
    let t = &c.controls;
    // The X button grew to 34 pt with the pane list (settings balance); the switches keep the
    // 30 pt pill until their own rework, so the pin is the old size.
    let pill = 30.0;
    assert!(close(t.switch.regular.knob_height, pill), "regular knob height");
    let h = Harness::new(false);
    let switch_knob = h.rect("page/switches/regular/knob");
    let slider_knob = h.rect("page/level/rail/knob");
    assert!(close(switch_knob.h, pill), "{switch_knob:?}");
    assert_size(slider_knob, switch_knob.w, switch_knob.h, "slider knob equals switch knob");
}

#[test]
fn a_pressed_switch_knob_grows_into_the_clear_lens() {
    let mut h = Harness::new(false);
    let track = h.rect("page/switches/regular");
    let knob = h.rect("page/switches/regular/knob");
    h.moved(knob.center());
    h.button(true);
    h.frames(90);
    let glass = h.glass();
    assert_eq!(glass.len(), 1, "one glass knob: {glass:?}");
    let lens = h.ui.draw_list().layer(Level::CHROME).glass.shapes[0].variant;
    assert_eq!(lens, axion_glass::Variant::Lens, "the pressed knob is the clear lens");
    assert_size(glass[0], LENS[0], LENS[1], "pressed knob");
    let [cx, cy] = glass[0].center();
    assert!(
        close(cx, knob.center()[0] - LEAN) && close(cy, track.center()[1]),
        "swells about its centre, leaning toward the off end: {cx}"
    );

    // Dragging moves it at the same size: the glass never stretches.
    let travel = TRAVEL;
    for step in 1..=10 {
        h.moved([knob.center()[0] + travel * step as f32 / 10.0, knob.center()[1]]);
        h.frame();
        let g = h.glass();
        assert_size(g[0], LENS[0], LENS[1], "dragged knob");
    }
    let end = h.glass()[0].center()[0];
    assert!(close(end, knob.center()[0] + travel + LEAN), "the knob followed the pointer to the end: {end}");
    h.button(false);
    h.frames(120);
    assert!(h.model.on, "dragged across, it is on");
    assert!(h.glass().is_empty(), "back to the white knob");
    let rest = h.rect("page/switches/regular/knob");
    assert_size(rest, KNOB[0], KNOB[1], "settled knob");
    assert!(close(rest.right(), track.right() - MARGIN), "settled on the right");
}

/// The regular switch knob's travel: track width - knob width - 2 x margin.
const TRAVEL: f32 = TRACK[0] - KNOB[0] - 2.0 * MARGIN;

impl Harness {
    /// Drags the regular switch's knob by `share` of its travel and lets go.
    fn drag_switch(&mut self, share: f32) {
        let knob = self.rect("page/switches/regular/knob");
        self.moved(knob.center());
        self.button(true);
        self.frame();
        self.moved([knob.center()[0] + share * TRAVEL, knob.center()[1]]);
        self.frame();
        self.button(false);
        self.frames(90);
    }
}

#[test]
fn a_released_switch_drag_flips_from_half_way() {
    let mut h = Harness::new(false);
    // Short of half way the knob springs back.
    h.drag_switch(0.45);
    assert!(!h.model.on, "45 % springs back");
    let rest = h.rect("page/switches/regular/knob");
    assert!(close(rest.x - h.rect("page/switches/regular").x, MARGIN), "back on the left: {rest:?}");
    // Half way flips.
    h.drag_switch(0.5);
    assert!(h.model.on, "50 % flips on");
    // The same rule from the other side.
    h.drag_switch(-0.45);
    assert!(h.model.on, "45 % back stays on");
    h.drag_switch(-0.55);
    assert!(!h.model.on, "55 % back flips off");
}

#[test]
fn flat_mode_keeps_a_white_swollen_knob() {
    let mut h = Harness::new(true);
    let knob = h.rect("page/switches/regular/knob");
    h.moved(knob.center());
    h.button(true);
    h.frames(90);
    assert!(h.ui.draw_list().layers().iter().all(|l| l.glass.shapes.is_empty()), "no glass in Flat mode");
    assert_size(h.rect("page/switches/regular/knob"), LENS[0], LENS[1], "flat pressed knob");
    let white = h.ui.draw_list().prims().any(|p| match p {
        Prim::Rect { rect, color, .. } => close(pt(*rect).w, LENS[0]) && *color == [1.0, 1.0, 1.0, 1.0],
        _ => false,
    });
    assert!(white, "the swollen knob is drawn white");
}

#[test]
fn reduce_motion_turns_the_material_without_a_swell() {
    let mut h = Harness::new(false);
    h.ui.set_theme(reduced_motion());
    h.frames(2);
    let knob = h.rect("page/switches/regular/knob");
    h.moved(knob.center());
    h.button(true);
    h.frames(90);
    let glass = h.glass();
    assert_eq!(glass.len(), 1, "still turns into glass");
    assert_size(glass[0], KNOB[0], KNOB[1], "no swell");
}

#[test]
fn switches_toggle_by_click_and_keyboard() {
    let mut h = Harness::new(false);
    let track = h.rect("page/switches/regular");
    h.click(track.center());
    assert!(h.model.on, "a click turns it on");
    h.click(track.center());
    assert!(!h.model.on);
    // Tab focuses the first switch; Space toggles, Left/Right set it.
    h.ui.set_focus(None);
    h.key("Tab");
    assert_eq!(h.ui.focused(), Some(Ui::<()>::key_for("page/switches/regular")));
    h.key("Space");
    assert!(h.model.on);
    h.key("Left");
    assert!(!h.model.on);
    h.key("Right");
    assert!(h.model.on);
}

#[test]
fn slider_metrics_press_and_drag() {
    let mut h = Harness::new(false);
    let slider = h.rect("page/level");
    let knob = h.rect("page/level/rail/knob");
    assert_size(knob, KNOB[0], KNOB[1], "slider knob: the switch's knob");
    let track = h.rect("page/level/track");
    assert!(
        close(track.h, SLIDER_TRACK) && close(track.w, 200.0),
        "track 7.35 pt high, full width: {track:?}"
    );
    // Value 0.5: the knob centre halfway along the rail (inset by half the knob).
    assert!(close(knob.center()[0], slider.x + 0.5 * KNOB[0] + 0.5 * RAIL), "{knob:?}");

    // Press on the knob: it keeps the grab offset, turns into the lens and grows like the
    // switch's.
    let grab = [knob.center()[0] + 4.0, knob.center()[1]];
    h.moved(grab);
    h.button(true);
    h.frames(90);
    assert!(close(h.model.level, 0.5), "a press on the knob does not jump: {}", h.model.level);
    let glass = h.glass();
    assert_eq!(glass.len(), 1);
    assert_size(glass[0], LENS[0], LENS[1], "pressed slider knob");
    // Drag by a quarter of the rail.
    for step in 1..=8 {
        h.moved([grab[0] + 0.25 * RAIL * step as f32 / 8.0, grab[1]]);
        h.frame();
        assert_size(h.glass()[0], LENS[0], LENS[1], "dragged slider knob");
    }
    assert!(close(h.model.level, 0.75), "dragged to 0.75: {}", h.model.level);
    h.button(false);
    h.frames(90);
    assert!(h.glass().is_empty());

    // A press on the track moves there, animated.
    h.moved([slider.x + 0.5 * KNOB[0] + 0.1 * RAIL, slider.center()[1]]);
    h.button(true);
    h.frame();
    h.button(false);
    h.frames(2);
    assert!(close(h.model.level, 0.1), "moved to 0.1: {}", h.model.level);
    let moving = h.rect("page/level/rail/knob").center()[0];
    assert!(moving > slider.x + 0.5 * KNOB[0] + 0.1 * RAIL + 1.0, "the knob is still on its way: {moving}");
    h.frames(90);
    let settled = h.rect("page/level/rail/knob").center()[0];
    assert!(close(settled, slider.x + 0.5 * KNOB[0] + 0.1 * RAIL), "and settles there: {settled}");
}

/// The slider's rail (where the knob's centre runs): 200 pt minus the knob width.
const RAIL: f32 = 200.0 - KNOB[0];

/// A slider with stops is dragged smoothly; on release it goes to the stop nearest to where it
/// was let go, counted from the stop the drag began on (short of half way: back; from half way:
/// the next one). Without stops it stays where it was let go.
#[test]
fn slider_drags_smoothly_and_snaps_on_release() {
    let mut h = Harness::new(false);
    let s = h.rect("page/ticks");
    let stop = 0.25 * RAIL;
    for (moved, want) in [(0.4, 1.0), (0.5, 2.0), (-0.45, 2.0), (1.6, 4.0), (-2.5, 1.0)] {
        let knob = h.rect("page/ticks/rail/knob").center();
        h.moved(knob);
        h.button(true);
        h.frame();
        let to = [knob[0] + moved * stop, knob[1]];
        h.moved(to);
        h.frames(30);
        let held = h.rect("page/ticks/rail/knob").center()[0];
        let want_x = to[0].clamp(s.x + 0.5 * KNOB[0], s.x + 0.5 * KNOB[0] + RAIL);
        assert!(close(held, want_x), "the knob follows smoothly: {held}, expected {want_x}");
        h.button(false);
        h.frames(90);
        assert_eq!(h.model.ticks, want, "moved {moved} stops");
        let at = h.rect("page/ticks/rail/knob").center()[0];
        assert!(close(at, s.x + 0.5 * KNOB[0] + want * stop), "settled on the stop: {at}");
    }
    // Without stops: stays where it was let go.
    let knob = h.rect("page/level/rail/knob").center();
    h.moved(knob);
    h.button(true);
    h.frame();
    h.moved([knob[0] + 0.13 * RAIL, knob[1]]);
    h.frame();
    h.button(false);
    h.frames(90);
    assert!(close(h.model.level, 0.63), "stays: {}", h.model.level);
    assert!(close(h.rect("page/level/rail/knob").center()[0], knob[0] + 0.13 * RAIL));
}

#[test]
fn slider_keys_step_and_snap() {
    let mut h = Harness::new(false);
    // Focus order: two switches, then the sliders.
    for _ in 0..4 {
        h.key("Tab");
    }
    assert_eq!(h.ui.focused(), Some(Ui::<()>::key_for("page/stepped")));
    h.key("Right");
    assert_eq!(h.model.stepped, 3.0);
    h.key("Left");
    h.key("Left");
    assert_eq!(h.model.stepped, 1.0);
    h.key("End");
    assert_eq!(h.model.stepped, 10.0);
    h.key("Home");
    assert_eq!(h.model.stepped, 0.0);
    h.key("Tab");
    h.key("Up");
    assert_eq!(h.model.ticks, 2.0, "a key moves one tick");
    // Dragging snaps to the ticks.
    let s = h.rect("page/ticks");
    h.click([s.x + 0.5 * KNOB[0] + 0.8 * RAIL, s.center()[1]]);
    assert_eq!(h.model.ticks, 3.0, "0.8 of the way snaps to tick 3");
    let dots =
        (0..5).filter(|i| h.ui.rect_of(Ui::<()>::key_for(&format!("page/ticks/rail/tick-{i}"))).is_some());
    assert_eq!(dots.count(), 5);
}

#[test]
fn checkbox_and_radio() {
    let mut h = Harness::new(false);
    let row = h.rect("page/check");
    let label = h.rect("page/check/label");
    assert_size(h.rect("page/check/box"), 14.0, 14.0, "check box");
    h.click(label.center());
    assert!(h.model.check, "the label toggles too");
    h.click(h.rect("page/check/box").center());
    assert!(!h.model.check);
    assert!(row.w > label.w);

    h.click(h.rect("page/radio/option-2/label").center());
    assert_eq!(h.model.choice, 2);
    let dot = h.rect("page/radio/option-2/box/dot");
    assert!(close(dot.w, 14.0 * 0.4), "radio dot {dot:?}");
    // Arrow keys move the selection and the focus within the group (wrapping).
    h.ui.set_focus(Some(Ui::<()>::key_for("page/radio/option-2/box")));
    h.key("Down");
    assert_eq!(h.model.choice, 0);
    assert_eq!(h.ui.focused(), Some(Ui::<()>::key_for("page/radio/option-0/box")));
    h.key("Up");
    assert_eq!(h.model.choice, 2);
}

#[test]
fn stepper_steps_repeats_and_stops_at_the_ends() {
    let mut h = Harness::new(false);
    let up = h.rect("page/count/up");
    let down = h.rect("page/count/down");
    h.click(up.center());
    assert_eq!(h.model.count, 4.0);
    h.click(down.center());
    assert_eq!(h.model.count, 3.0);
    // Held: one step at once, then repeats after the delay until the end of the range.
    h.moved(up.center());
    h.button(true);
    h.frames(120);
    assert_eq!(h.model.count, 5.0, "repeated up to the maximum");
    h.button(false);
    h.frames(10);
    h.click(up.center());
    assert_eq!(h.model.count, 5.0, "the up half is disabled at the maximum");
}

#[test]
fn progress_fill_is_a_share_of_the_bar() {
    let h = Harness::new(false);
    let bar = h.rect("page/bar");
    let fill = h.rect("page/bar/fill");
    assert!(close(bar.w, 200.0) && close(bar.h, 6.0), "{bar:?}");
    assert!(close(fill.w, 50.0) && close(fill.x, bar.x), "{fill:?}");
}

/// Renders a switch that is on and a slider on the GPU and measures them in the pixels: the
/// accent track is 79.59 x 34.9 pt (`controls.switch.regular`).
#[test]
fn pixels_of_an_on_switch() {
    use axion_compositor::headless::HeadlessGpu;
    use axion_compositor::kit::{KitCompositor, KitFrame};
    use axion_compositor::kit_glass::glass_params;
    use axion_kit::{SharedText, TextEngine};

    let Some(gpu) = HeadlessGpu::new() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let theme = theme(false);
    let accent = theme.color(axion_kit::ColorRole::Accent);
    let text = SharedText::new(TextEngine::new());
    text.borrow_mut().set_theme(&theme);
    let mut ui: Ui<()> = Ui::new(theme);
    ui.set_text_measure(Box::new(text.clone()));
    let mut on = true;
    let mut level = 1.0;
    for frame in 0..3 {
        let info = FrameInfo { viewport: [200.0, 140.0], scale: SCALE, time: frame as f32 * DT };
        ui.frame(info, |ui| {
            ui.column("page", |ui| {
                ui.switch("s", &mut on);
                ui.slider("l", &mut level, 0.0..=1.0).width(100.0);
            })
            .padding(20.0)
            .gap(20.0);
        });
    }
    let mut compositor = KitCompositor::new(&gpu.device, &gpu.queue);
    let list = ui.draw_list();
    let params = glass_params(ui.theme(), list.scale);
    compositor.render(
        KitFrame { list, pages: &[], pages_changed: false, glass: Some(&params) },
        &mut text.borrow_mut(),
    );
    let (w, h, rgba) = compositor.read_back().expect("read back");
    let is_accent = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        (0..3).all(|c| (f32::from(rgba[i + c]) / 255.0 - accent[c]).abs() < 0.06)
    };
    // Switch: at pt (20, 20); its middle row, left of the knob, is accent from the left edge.
    let y = ((20.0 + 0.5 * TRACK[1]) * SCALE) as u32;
    let row: Vec<u32> = (0..w).filter(|&x| is_accent(x, y)).collect();
    let (first, last) = (row[0], *row.last().expect("accent pixels"));
    assert!((first as f32 - 20.0 * SCALE).abs() <= 2.0, "track starts at 20 pt: {first} px");
    // The knob covers the right part: the track's height is measured on a column near the left.
    // Past the rounded end (radius 14.25), before the knob.
    let x = ((20.0 + 0.5 * TRACK[1] + 0.5) * SCALE) as u32;
    let below_switch = ((20.0 + TRACK[1] + 10.0) * SCALE) as u32;
    let col: Vec<u32> = (0..h.min(below_switch)).filter(|&y| is_accent(x, y)).collect();
    let height = col.len() as f32 / SCALE;
    assert!((height - TRACK[1]).abs() <= 1.5, "track 34.9 pt high: {height}");
    // The knob's right edge plus the margin is the track's right edge (65 pt).
    let right = (first..w).rev().find(|&x| is_accent(x, ((20.0 + 1.0) * SCALE) as u32));
    let right = right.map_or(last, |r| r.max(last));
    let width = (right + 1 - first) as f32 / SCALE;
    assert!((width - TRACK[0]).abs() <= 1.5, "track 65 pt wide: {width}");
}

/// A held switch at the end of its travel, in a settings row (the form's box clips its rows):
/// the grown lens reaches past the track and is drawn whole, never cut at the track's end or
/// the box (the report: the lens cut off at the right).
#[test]
fn the_lens_is_not_clipped_at_the_end_of_travel() {
    let mut ui: Ui<()> = Ui::new(theme(false));
    let mut on = true;
    let mut time = 0.0;
    let mut frame = |ui: &mut Ui<()>, on: &mut bool| {
        let info = FrameInfo { viewport: [400.0, 200.0], scale: SCALE, time };
        ui.frame(info, |ui| {
            ui.inset_form("form", |ui| {
                ui.form_section("section", |ui| {
                    ui.form_switch("row", "Title", on);
                });
            });
        });
        time += DT;
    };
    frame(&mut ui, &mut on);
    frame(&mut ui, &mut on);
    let path = "form/section/box/row/controls/switch";
    let track = ui.rect_of(Ui::<()>::key_for(path)).expect("switch");
    let row = ui.rect_of(Ui::<()>::key_for("form/section/box/row")).expect("row");
    let knob = ui.rect_of(Ui::<()>::key_for(&format!("{path}/knob"))).expect("knob");
    // iPadOS: the track is about half the row's height (28.5 of 54 pt).
    assert!(track.h >= 0.5 * row.h, "the switch fills half the row: {track:?} in {row:?}");
    ui.push_input(InputEvent::PointerMoved(knob.center()));
    ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
    for _ in 0..90 {
        frame(&mut ui, &mut on);
    }
    let shapes = &ui.draw_list().layer(Level::CHROME).glass.shapes;
    assert_eq!(shapes.len(), 1, "the held knob is the lens");
    let lens = pt(shapes[0].rect);
    assert_size(lens, knob.w * PRESS[0], knob.h * PRESS[1], "the whole grown lens");
    assert!(lens.right() > track.right(), "the lens reaches past the track's end: {lens:?} {track:?}");
    assert!(lens.y < track.y && lens.bottom() > track.bottom(), "and past its top and bottom");
}

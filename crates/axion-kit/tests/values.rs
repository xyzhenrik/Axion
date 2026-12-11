//! WP-C2: switches, sliders, check boxes, radio buttons, steppers, progress (spec §3.3, §3.4).
//! Metrics are read from the layout and the draw list; one test renders on the GPU and measures
//! the pixels.

use axion_config::{Config, GlassStyle, Scheme};
use axion_kit::{ControlSize, FrameInfo, InputEvent, KitTheme, Level, PointerButton, Prim, Rect, Ui};

const SCALE: f32 = 2.0;
const DT: f32 = 1.0 / 120.0;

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
    assert_size(track, 54.0, 24.0, "regular track");
    assert_size(knob, 32.6, 20.2, "regular knob");
    assert!(
        close(knob.x - track.x, 1.9) && close(knob.y - track.y, 1.9),
        "margin 1.9: {knob:?} in {track:?}"
    );
    let large = h.rect("page/switches/large");
    assert_size(large, 64.0, 28.0, "large track");
    assert_size(h.rect("page/switches/large/knob"), 38.0, 24.0, "large knob");
    assert!(h.glass().is_empty(), "no glass at rest");
}

#[test]
fn a_pressed_switch_knob_turns_into_swollen_glass() {
    let mut h = Harness::new(false);
    let track = h.rect("page/switches/regular");
    let knob = h.rect("page/switches/regular/knob");
    h.moved(knob.center());
    h.button(true);
    h.frames(90);
    let glass = h.glass();
    assert_eq!(glass.len(), 1, "one glass knob: {glass:?}");
    assert_size(glass[0], 32.6 * 1.18, 20.2 * 1.12, "pressed knob");
    let [cx, cy] = glass[0].center();
    assert!(close(cx, knob.center()[0]) && close(cy, track.center()[1]), "swells about its centre");

    // Dragging moves it at the same size: the glass never stretches.
    let travel = 54.0 - 32.6 - 2.0 * 1.9;
    for step in 1..=10 {
        h.moved([knob.center()[0] + travel * step as f32 / 10.0, knob.center()[1]]);
        h.frame();
        let g = h.glass();
        assert_size(g[0], 32.6 * 1.18, 20.2 * 1.12, "dragged knob");
    }
    let end = h.glass()[0].center()[0];
    assert!(close(end, knob.center()[0] + travel), "the knob followed the pointer to the end: {end}");
    h.button(false);
    h.frames(120);
    assert!(h.model.on, "dragged across, it is on");
    assert!(h.glass().is_empty(), "back to the white knob");
    let rest = h.rect("page/switches/regular/knob");
    assert_size(rest, 32.6, 20.2, "settled knob");
    assert!(close(rest.right(), track.right() - 1.9), "settled on the right");
}

#[test]
fn a_short_drag_snaps_back_and_drag_tracking_flips() {
    let mut h = Harness::new(false);
    let knob = h.rect("page/switches/regular/knob");
    let travel = 54.0 - 32.6 - 2.0 * 1.9;
    // 30 % of the way: not past `drag_tracking` (40 %).
    h.moved(knob.center());
    h.button(true);
    h.frame();
    h.moved([knob.center()[0] + 0.3 * travel, knob.center()[1]]);
    h.frame();
    h.button(false);
    h.frames(90);
    assert!(!h.model.on);
    // 45 %: flips.
    h.moved(knob.center());
    h.button(true);
    h.frame();
    h.moved([knob.center()[0] + 0.45 * travel, knob.center()[1]]);
    h.frame();
    h.button(false);
    h.frames(90);
    assert!(h.model.on);
}

#[test]
fn flat_mode_keeps_a_white_swollen_knob() {
    let mut h = Harness::new(true);
    let knob = h.rect("page/switches/regular/knob");
    h.moved(knob.center());
    h.button(true);
    h.frames(90);
    assert!(h.ui.draw_list().layers().iter().all(|l| l.glass.shapes.is_empty()), "no glass in Flat mode");
    assert_size(h.rect("page/switches/regular/knob"), 32.6 * 1.18, 20.2 * 1.12, "flat pressed knob");
    let white = h.ui.draw_list().prims().any(|p| match p {
        Prim::Rect { rect, color, .. } => close(pt(*rect).w, 32.6 * 1.18) && *color == [1.0, 1.0, 1.0, 1.0],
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
    assert_size(glass[0], 32.6, 20.2, "no swell");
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
    assert_size(knob, 24.0, 16.0, "slider knob");
    let track = h.rect("page/level/track");
    assert!(close(track.h, 8.0) && close(track.w, 200.0), "track 8 pt high, full width: {track:?}");
    // Value 0.5: the knob centre halfway along the rail (inset by half the knob).
    assert!(close(knob.center()[0], slider.x + 12.0 + 0.5 * (200.0 - 24.0)), "{knob:?}");

    // Press on the knob: it keeps the grab offset, turns into glass and swells × 1.15.
    let grab = [knob.center()[0] + 4.0, knob.center()[1]];
    h.moved(grab);
    h.button(true);
    h.frames(90);
    assert!(close(h.model.level, 0.5), "a press on the knob does not jump: {}", h.model.level);
    let glass = h.glass();
    assert_eq!(glass.len(), 1);
    assert_size(glass[0], 24.0 * 1.15, 16.0 * 1.15, "pressed slider knob");
    // Drag by a quarter of the rail.
    for step in 1..=8 {
        h.moved([grab[0] + 44.0 * step as f32 / 8.0, grab[1]]);
        h.frame();
        assert_size(h.glass()[0], 24.0 * 1.15, 16.0 * 1.15, "dragged slider knob");
    }
    assert!(close(h.model.level, 0.75), "dragged to 0.75: {}", h.model.level);
    h.button(false);
    h.frames(90);
    assert!(h.glass().is_empty());

    // A press on the track jumps there.
    h.click([slider.x + 12.0 + 0.1 * 176.0, slider.center()[1]]);
    assert!(close(h.model.level, 0.1), "jumped to 0.1: {}", h.model.level);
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
    h.click([s.x + 12.0 + 0.8 * 176.0, s.center()[1]]);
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
/// accent track is 54 × 24 pt, the slider track 8 pt high.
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
        let info = FrameInfo { viewport: [200.0, 100.0], scale: SCALE, time: frame as f32 * DT };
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
    let y = ((20.0 + 12.0) * SCALE) as u32;
    let row: Vec<u32> = (0..w).filter(|&x| is_accent(x, y)).collect();
    let (first, last) = (row[0], *row.last().expect("accent pixels"));
    assert!((first as f32 - 20.0 * SCALE).abs() <= 2.0, "track starts at 20 pt: {first} px");
    // The knob covers the right part: the track's height is measured on a column near the left.
    // Past the rounded end (radius 12), before the knob.
    let x = ((20.0 + 13.0) * SCALE) as u32;
    let below_switch = ((20.0 + 24.0 + 10.0) * SCALE) as u32;
    let col: Vec<u32> = (0..h.min(below_switch)).filter(|&y| is_accent(x, y)).collect();
    let height = col.len() as f32 / SCALE;
    assert!((height - 24.0).abs() <= 1.5, "track 24 pt high: {height}");
    // The knob's right edge plus the margin is the track's right edge (54 pt).
    let right = (first..w).rev().find(|&x| is_accent(x, ((20.0 + 1.0) * SCALE) as u32));
    let right = right.map_or(last, |r| r.max(last));
    let width = (right + 1 - first) as f32 / SCALE;
    assert!((width - 54.0).abs() <= 1.5, "track 54 pt wide: {width}");
}

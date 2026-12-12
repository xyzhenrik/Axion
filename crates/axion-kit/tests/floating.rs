//! Floating controls (WP-C5): the popover's quick appearance timed on rendered frames, the
//! Reduce Motion fade, sheets, alerts, tooltips and the toast. The GPU test passes
//! (skipped) without a GPU adapter.

use axion_compositor::headless::HeadlessGpu;
use axion_compositor::kit::{KitCompositor, KitFrame};
use axion_compositor::kit_glass::glass_params;
use axion_config::GlassStyle;
use axion_config::{Config, Scheme};
use axion_kit::controls::toast::ToastMessage;
use axion_kit::{
    Arrow, ArrowEdge, CalloutPaint, ColorRole, FrameInfo, InputEvent, KeyId, KitTheme, Level, PaintOp,
    PointerButton, Prim, Rect, Response, Sense, SharedText, TextEngine, Ui,
};

const SCALE: f32 = 2.0;
const VIEW: [f32; 2] = [600.0, 400.0];
const DT: f32 = 1.0 / 120.0;
/// The backdrop under the popover: glass over it is much lighter.
const BLUE: [f32; 4] = [0.0, 0.25, 0.9, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Msg {
    Canvas,
    Primary,
    Cancel,
    Show,
}

#[derive(Default)]
struct World {
    popover: bool,
    sheet: bool,
    alert: bool,
    toast: Option<ToastMessage<Msg>>,
    /// Space before the anchor in its bar (pt).
    lead: f32,
    /// The bar at the window's bottom (the popover opens above).
    bottom: bool,
}

fn key(path: &str) -> KeyId {
    Ui::<Msg>::key_for(path)
}

/// Two glass buttons in a toolbar row over a blue canvas, and every floating control.
fn screen(ui: &mut Ui<Msg>, w: &mut World) {
    let canvas = |ui: &mut Ui<Msg>| {
        let canvas = ui.element("canvas").grow(1.0).on_click(Msg::Canvas).node();
        ui.paint(canvas, PaintOp::Fill { color: BLUE.into(), inset: 0.0 });
    };
    if w.bottom {
        canvas(ui);
    }
    let mut anchor = Response::default();
    let lead = w.lead;
    ui.row("bar", |ui| {
        ui.element("lead").width(lead).height(36.0).shrink(0.0);
        anchor = ui
            .element("anchor")
            .width(36.0)
            .height(36.0)
            .circle()
            .glass(Level::CHROME)
            .sense(Sense::CLICK)
            .tooltip("Downloads")
            .response();
        ui.element("space").width(8.0).height(36.0).shrink(0.0);
        ui.element("other").width(36.0).height(36.0).circle().glass(Level::CHROME).tooltip("Share");
    })
    .padding(8.0)
    .gap(0.0);
    if !w.bottom {
        canvas(ui);
    }
    if anchor.clicked() {
        w.popover = true;
    }
    ui.popover("pop", &mut w.popover, &anchor, |ui| {
        ui.element("body").width(260.0).height(180.0).children(|ui| {
            // Black content: what fades in.
            let n = ui.element("ink").width(60.0).height(60.0).node();
            ui.paint(n, PaintOp::Fill { color: [0.0, 0.0, 0.0, 1.0].into(), inset: 0.0 });
        });
    });
    ui.sheet("sheet", &mut w.sheet, |ui| {
        ui.element("body").width(300.0).height(120.0);
    });
    ui.alert("alert", &mut w.alert, |a| {
        a.title("Delete?");
        a.message("It cannot be undone.");
        a.button("Delete").on_click(Msg::Primary);
        a.button("Cancel").cancel().on_click(Msg::Cancel);
    });
    ui.toast("toast", &mut w.toast);
}

struct Run {
    ui: Ui<Msg>,
    world: World,
    t: f32,
    sent: Vec<Msg>,
}

impl Run {
    fn new(config: &Config) -> Self {
        Self::with(config, World::default())
    }

    fn with(config: &Config, world: World) -> Self {
        let theme = KitTheme::from_config(config, Scheme::Light);
        let mut run = Run { ui: Ui::new(theme), world, t: 0.0, sent: Vec::new() };
        run.frames(2);
        run
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    fn frame(&mut self) {
        let world = &mut self.world;
        self.ui.frame(FrameInfo { viewport: VIEW, scale: SCALE, time: self.t }, |ui| screen(ui, world));
        self.sent.extend(self.ui.drain_messages());
        self.t += DT;
    }

    fn rect(&self, path: &str) -> Rect {
        self.ui.rect_of(key(path)).unwrap_or_default()
    }

    fn move_to(&mut self, p: [f32; 2]) {
        self.ui.push_input(InputEvent::PointerMoved(p));
    }

    fn click(&mut self, p: [f32; 2]) {
        self.move_to(p);
        self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
        self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
    }

    fn key(&mut self, name: &str) {
        self.ui.push_input(InputEvent::Key { chord: name.parse().expect("chord"), pressed: true });
    }

    fn tooltip(&self, owner: &str) -> Option<String> {
        self.ui.state(key(owner).child(&"#tooltip"))?;
        let list = self.ui.draw_list();
        list.layer(Level::FLOATING_TOP).prims.iter().find_map(|p| match p {
            Prim::Text { text, .. } => Some(list.text(*text).to_owned()),
            _ => None,
        })
    }

    fn alive(&self, path: &str) -> bool {
        self.ui.state(key(path)).is_some()
    }

    /// The floating glass (pt) and its lensing.
    fn floating_glass(&self) -> Vec<(Rect, f32)> {
        let list = self.ui.draw_list();
        let s = list.scale;
        list.layer(Level::FLOATING)
            .glass
            .shapes
            .iter()
            .map(|g| (Rect::new(g.rect.x / s, g.rect.y / s, g.rect.w / s, g.rect.h / s), g.lensing))
            .collect()
    }

    /// The arrow of the floating glass (pt), and the glass's rect (pt).
    fn glass_arrow(&self) -> Option<(Arrow, Rect)> {
        let list = self.ui.draw_list();
        let s = list.scale;
        let g = list.layer(Level::FLOATING).glass.shapes.first()?;
        let r = Rect::new(g.rect.x / s, g.rect.y / s, g.rect.w / s, g.rect.h / s);
        Some((g.arrow?.to_scale(1.0 / s), r))
    }

    /// Opens the popover and lets it settle.
    fn open_popover(&mut self) {
        self.click(self.rect("bar/anchor").center());
        self.frames(120);
    }
}

#[test]
fn tooltips_wait_then_move_on_at_once() {
    let mut run = Run::new(&Config::default());
    let delay = run.ui.theme().theme.motion.tooltip.delay;
    let a = run.rect("bar/anchor").center();
    run.move_to(a);
    let start = run.t;
    run.frames(1);
    while run.t < start + delay - 0.05 {
        run.frames(1);
    }
    assert_eq!(run.tooltip("bar/anchor"), None, "not before the delay");
    assert!(run.ui.next_wake().is_some(), "a timer brings it");
    run.frames(12);
    assert_eq!(run.tooltip("bar/anchor").as_deref(), Some("Downloads"));
    let tip = run.rect("bar/anchor/#tooltip");
    let offset = run.ui.theme().theme.controls.tooltip.offset_y;
    let anchor = run.rect("bar/anchor");
    assert_eq!(tip.y, anchor.bottom() + offset, "below the widget, never over it");
    let glass = &run.ui.draw_list().layer(Level::FLOATING_TOP).glass.shapes;
    assert_eq!(glass.len(), 1, "a glass capsule");
    assert_eq!(glass[0].kind, axion_glass::ShapeKind::Capsule);

    // Moving on to the next button: at once.
    let b = run.rect("bar/other").center();
    run.move_to(b);
    run.frames(2);
    assert!(run.alive("bar/other/#tooltip"), "the next one shows at once");

    // Away, then back after a while: the delay again.
    run.move_to([300.0, 300.0]);
    run.frames(120);
    run.move_to(a);
    run.frames(10);
    assert!(!run.alive("bar/anchor/#tooltip"), "cold again");

    // A click hides it until the pointer leaves (the popover it opened grows over it).
    run.frames(120);
    assert!(run.alive("bar/anchor/#tooltip"));
    run.click(a);
    run.frames(60);
    assert!(!run.alive("bar/anchor/#tooltip"), "gone after the click");
    run.key("Escape");
    run.frames(200);
    assert!(!run.alive("bar/anchor/#tooltip"), "and stays gone while the pointer rests there");
}

/// Tooltip capsules in the draw list right now.
fn tooltip_count(run: &Run) -> usize {
    run.ui.draw_list().layer(Level::FLOATING_TOP).glass.shapes.len()
}

#[test]
fn only_one_tooltip_exists_at_any_frame_and_none_covers_its_anchor() {
    let mut run = Run::new(&Config::default());
    let a = run.rect("bar/anchor");
    let b = run.rect("bar/other");
    let delay = run.ui.theme().theme.motion.tooltip.delay;
    run.move_to(a.center());
    let mut seen = [false; 2];
    // Rest on A, hop to B and back with varying pauses: every frame has <= 1 tooltip.
    let plan: [([f32; 2], f32); 6] = [
        (a.center(), delay + 0.4),
        (b.center(), 0.05),
        (a.center(), 0.02),
        (b.center(), delay + 0.4),
        ([300.0, 300.0], 0.1),
        (a.center(), delay + 0.4),
    ];
    for (p, dur) in plan {
        run.move_to(p);
        let end = run.t + dur;
        while run.t < end {
            run.frames(1);
            assert!(tooltip_count(&run) <= 1, "two tooltips at t={}", run.t);
            for (i, name) in ["bar/anchor", "bar/other"].iter().enumerate() {
                let tip = run.rect(&format!("{name}/#tooltip"));
                if run.alive(&format!("{name}/#tooltip")) && tip.w > 0.0 {
                    seen[i] = true;
                    let anchor = run.rect(name);
                    let overlap = tip.x < anchor.right()
                        && anchor.x < tip.right()
                        && tip.y < anchor.bottom()
                        && anchor.y < tip.bottom();
                    assert!(!overlap, "tooltip {tip:?} covers its anchor {anchor:?}");
                }
            }
        }
    }
    assert!(seen[0] && seen[1], "both tooltips were shown at some point");
    // Leaving the widget removes it at once (no fade-out).
    run.move_to([300.0, 300.0]);
    run.frames(1);
    assert_eq!(tooltip_count(&run), 0);
}

#[test]
fn tooltips_flip_above_at_the_window_bottom_and_hide_on_scroll() {
    let mut run = Run::with(&Config::default(), World { bottom: true, ..World::default() });
    let a = run.rect("bar/anchor");
    run.move_to(a.center());
    run.frames(150);
    assert!(run.alive("bar/anchor/#tooltip"));
    let tip = run.rect("bar/anchor/#tooltip");
    assert!(tip.bottom() <= a.y, "above the widget: {tip:?} vs {a:?}");
    run.ui.push_input(InputEvent::Scroll([0.0, 10.0]));
    run.frames(1);
    assert!(!run.alive("bar/anchor/#tooltip"), "scrolling hides it");
    assert_eq!(tooltip_count(&run), 0);
}

#[test]
fn popovers_open_under_their_anchor_and_are_not_draggable() {
    let mut run = Run::new(&Config::default());
    run.click(run.rect("bar/anchor").center());
    run.frames(90);
    let anchor = run.rect("bar/anchor");
    let pop = run.rect("pop");
    let p = run.ui.theme().theme.controls.popover.clone();
    assert_eq!(pop.w, 260.0 + 2.0 * p.padding);
    assert_eq!(pop.y, anchor.bottom() + p.arrow_gap + p.arrow_height, "under the anchor, room for the arrow");
    assert_eq!(pop.x, run.ui.theme().layout.margin, "centred, kept inside the window");
    let glass = run.floating_glass();
    assert_eq!(glass.len(), 1);
    let r = glass[0].0;
    let near = |a: f32, b: f32| (a - b).abs() < 0.1;
    assert!(
        near(r.x, pop.x) && near(r.y, pop.y) && near(r.w, pop.w) && near(r.h, pop.h),
        "settled on its rect"
    );
    // Dragging it does nothing.
    let grab = [pop.x + 4.0, pop.y + 4.0];
    run.move_to(grab);
    run.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: true });
    run.frames(1);
    for i in 1..20 {
        run.move_to([grab[0] + 6.0 * i as f32, grab[1] + 4.0 * i as f32]);
        run.frames(1);
    }
    run.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: false });
    run.frames(30);
    let moved = run.rect("pop");
    assert_eq!((moved.x, moved.y), (pop.x, pop.y), "panels are not draggable");
    assert!(run.world.popover);
    // A click outside closes it, and does nothing else.
    run.click([500.0, 300.0]);
    run.frames(60);
    assert!(!run.world.popover);
    assert!(run.sent.is_empty(), "{:?}", run.sent);
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn the_arrow_points_at_the_anchor() {
    let mut run = Run::with(&Config::default(), World { lead: 200.0, ..World::default() });
    run.open_popover();
    let p = run.ui.theme().theme.controls.popover.clone();
    let anchor = run.rect("bar/anchor");
    let pop = run.rect("pop");
    let (arrow, glass) = run.glass_arrow().expect("an arrow");
    assert_eq!(arrow.edge, ArrowEdge::Top);
    assert!(
        near(arrow.x, anchor.center()[0]),
        "tip x {} on the anchor's centre {}",
        arrow.x,
        anchor.center()[0]
    );
    assert!(near(pop.center()[0], anchor.center()[0]), "centred under it");
    let tip = arrow.tip(glass);
    assert!(near(tip[1], anchor.bottom() + p.arrow_gap), "tip {} pt under the anchor", p.arrow_gap);
    assert!(near(arrow.width, p.arrow_width) && near(arrow.height, p.arrow_height));
    // On the straight part of the top edge.
    let b = arrow.bounds(glass);
    assert!(b.x >= glass.x + p.radius && b.right() <= glass.right() - p.radius, "{b:?} in {glass:?}");
    assert!(near(b.bottom(), glass.y));
}

#[test]
fn the_arrow_stays_on_the_edge_when_the_panel_is_pushed_inside() {
    // The anchor near the right edge: the panel stops at the margin, the arrow still points.
    let lead = VIEW[0] - 16.0 - 36.0 - 8.0 - 36.0 - 30.0;
    let mut run = Run::with(&Config::default(), World { lead, ..World::default() });
    run.open_popover();
    let p = run.ui.theme().theme.controls.popover.clone();
    let margin = run.ui.theme().layout.margin;
    let anchor = run.rect("bar/anchor");
    let pop = run.rect("pop");
    assert!(near(pop.right(), VIEW[0] - margin), "kept inside: {pop:?}");
    let (arrow, _) = run.glass_arrow().expect("an arrow");
    assert!(near(arrow.x, anchor.center()[0]), "still points at the anchor");
    // At the far left the corner wins: the tip is clamped to the straight edge.
    let mut run = Run::new(&Config::default());
    run.open_popover();
    let anchor = run.rect("bar/anchor");
    let (arrow, glass_left) = run.glass_arrow().expect("an arrow");
    let inset = p.radius + p.arrow_base_radius + 0.5 * p.arrow_width;
    assert!(anchor.center()[0] < glass_left.x + inset, "the test's anchor lies past the corner");
    assert!(near(arrow.x, glass_left.x + inset), "clamped: {} vs {}", arrow.x, glass_left.x + inset);
}

#[test]
fn the_arrow_flips_with_the_popover() {
    let mut run = Run::with(&Config::default(), World { lead: 200.0, bottom: true, ..World::default() });
    run.open_popover();
    let p = run.ui.theme().theme.controls.popover.clone();
    let anchor = run.rect("bar/anchor");
    let pop = run.rect("pop");
    assert!(near(pop.bottom(), anchor.y - p.arrow_gap - p.arrow_height), "above the anchor: {pop:?}");
    let (arrow, glass) = run.glass_arrow().expect("an arrow");
    assert_eq!(arrow.edge, ArrowEdge::Bottom);
    assert!(near(arrow.x, anchor.center()[0]));
    assert!(near(arrow.tip(glass)[1], anchor.y - p.arrow_gap));
    assert!(near(arrow.bounds(glass).y, glass.bottom()));
}

#[test]
fn flat_popovers_draw_the_arrow_with_the_card() {
    let mut config = Config::default();
    config.glass.style = GlassStyle::Flat;
    let mut run = Run::with(&config, World { lead: 200.0, ..World::default() });
    run.open_popover();
    let anchor = run.rect("bar/anchor");
    let list = run.ui.draw_list();
    let mut paints = Vec::new();
    for prim in list.prims() {
        if let Prim::Callout { arrow, paint, .. } = prim {
            assert!((arrow.x / SCALE - anchor.center()[0]).abs() < 0.01);
            paints.push(std::mem::discriminant(paint));
        }
    }
    for kind in [CalloutPaint::Shadow { offset_y: 0.0, blur: 0.0 }, CalloutPaint::Fill] {
        assert!(paints.contains(&std::mem::discriminant(&kind)), "{kind:?} with the arrow");
    }
    assert!(list.layers().iter().all(|l| l.glass.shapes.is_empty()), "no glass in Flat mode");
}

#[test]
fn sheets_and_alerts_have_no_arrow() {
    let mut run = Run::new(&Config::default());
    run.world.sheet = true;
    run.frames(90);
    run.world.alert = true;
    run.frames(90);
    let list = run.ui.draw_list();
    assert!(list.layers().iter().flat_map(|l| l.glass.shapes.iter()).all(|g| g.arrow.is_none()));
    assert!(!list.prims().any(|p| matches!(p, Prim::Callout { .. })));
}

#[test]
fn reduce_motion_fades_the_popover_in_place() {
    let mut config = Config::default();
    config.preferences.accessibility.reduce_motion = true;
    let mut run = Run::new(&config);
    run.click(run.rect("bar/anchor").center());
    run.frames(1);
    let mut seen = Vec::new();
    for _ in 0..30 {
        run.frames(1);
        let pop = run.rect("pop");
        if let Some(&(rect, lensing)) = run.floating_glass().first() {
            assert_eq!(rect, pop, "no scale: the panel stays in place");
            seen.push(lensing);
        }
    }
    assert!(seen.windows(2).all(|w| w[1] >= w[0]), "fades in: {seen:?}");
    assert!(seen.first().is_some_and(|&l| l < 0.5), "starts faint: {seen:?}");
    // `motion.popover_in`, critically damped and shortened (`motion.reduce_duration_scale`).
    let done = seen.iter().position(|&l| l >= 0.99).map(|i| i as f32 * DT);
    assert!(done.is_some_and(|t| t <= 0.15), "done quickly: {seen:?}");
}

#[test]
fn sheets_dim_the_window_and_drop_from_the_top() {
    let mut run = Run::new(&Config::default());
    run.world.sheet = true;
    run.frames(3);
    let early = run.rect("sheet");
    run.frames(90);
    let s = run.ui.theme().theme.controls.sheet.clone();
    let sheet = run.rect("sheet");
    assert!(early.y < sheet.y, "drops in from above: {early:?} → {sheet:?}");
    assert_eq!(sheet.y, s.inset, "rests {} below the window's top", s.inset);
    assert_eq!(sheet.center()[0], 0.5 * VIEW[0], "centred");
    // The window behind dims to black at `motion.sheet_dim`, under the sheet's glass.
    let dim = run.ui.theme().theme.motion.sheet_dim;
    let shade = run.ui.draw_list().layer(Level::CHROME).prims.iter().any(|p| {
        matches!(p, Prim::Rect { rect, color, .. }
            if rect.w == VIEW[0] * SCALE && rect.h == VIEW[1] * SCALE && color[..3] == [0.0; 3]
                && (color[3] - dim).abs() < 1e-4)
    });
    assert!(shade, "dimmed");
    // A press on the dim closes it and does not reach the window.
    run.click([300.0, 350.0]);
    run.frames(2);
    assert!(run.sent.is_empty(), "{:?}", run.sent);
    assert!(!run.world.sheet, "dismissed by a press outside");
    run.world.sheet = true;
    run.frames(60);
    // Esc closes it too and it goes back up.
    run.key("Escape");
    run.frames(3);
    assert!(!run.world.sheet);
    let leaving = run.rect("sheet");
    assert!(leaving.y < sheet.y, "goes back up");
    run.frames(90);
    assert!(!run.alive("sheet"));
    run.click([300.0, 350.0]);
    run.frames(2);
    assert_eq!(run.sent, [Msg::Canvas], "the window takes clicks again");
}

#[test]
fn alerts_stack_full_width_buttons_with_the_primary_on_top() {
    let mut run = Run::new(&Config::default());
    run.world.alert = true;
    run.frames(60);
    let a = run.ui.theme().theme.controls.alert.clone();
    let panel = run.rect("alert");
    assert_eq!(panel.w, a.width);
    let first = run.rect("alert/buttons/button-0");
    let second = run.rect("alert/buttons/button-1");
    assert_eq!(first.h, a.button_height);
    assert_eq!(first.w, a.width - 2.0 * a.button_inset, "full width");
    assert_eq!(first.x - panel.x, a.button_inset);
    assert_eq!(second.y - first.bottom(), a.button_gap, "stacked");
    assert_eq!(panel.bottom() - second.bottom(), a.button_inset);
    // The primary one is the accent.
    let accent = run.ui.theme().color(ColorRole::Accent);
    let filled = run.ui.draw_list().prims().any(|p| {
        matches!(p, Prim::Rect { rect, color, .. }
            if (rect.y - first.y * SCALE).abs() < 0.5 && color[..3] == accent[..3])
    });
    assert!(filled, "accent primary button");
    // Return chooses it and closes the alert.
    run.key("Enter");
    run.frames(2);
    assert_eq!(run.sent, [Msg::Primary]);
    assert!(!run.world.alert);
    // Esc chooses Cancel.
    run.frames(60);
    run.world.alert = true;
    run.frames(30);
    run.key("Escape");
    run.frames(2);
    assert_eq!(run.sent, [Msg::Primary, Msg::Cancel]);
    assert!(!run.world.alert);
}

#[test]
fn toasts_leave_on_their_own_unless_the_pointer_rests_on_them() {
    let mut run = Run::new(&Config::default());
    let t = run.ui.theme().theme.controls.toast.clone();
    run.world.toast = Some(ToastMessage::new("Download finished").action("Show", Msg::Show));
    run.frames(30);
    let toast = run.rect("toast");
    assert_eq!(toast.bottom(), VIEW[1] - t.margin);
    assert_eq!(toast.center()[0], 0.5 * VIEW[0]);
    // Resting on it holds it.
    run.move_to(toast.center());
    run.frames((t.duration / DT) as usize + 30);
    assert!(run.world.toast.is_some(), "paused while hovered");
    run.move_to([10.0, 300.0]);
    run.frames((t.duration / DT) as usize);
    assert!(run.world.toast.is_none(), "gone after its time");
    // The action sends its message and closes it.
    run.world.toast = Some(ToastMessage::new("Download finished").action("Show", Msg::Show));
    run.frames(30);
    run.click(run.rect("toast/action").center());
    run.frames(2);
    assert_eq!(run.sent, [Msg::Show]);
    assert!(run.world.toast.is_none());
}

// ---------------------------------------------------------------------------------------------
// The morph on rendered frames.

/// Renders a run's frames headless.
struct Camera {
    gpu: HeadlessGpu,
    compositor: KitCompositor,
    text: SharedText,
}

impl Camera {
    fn new(run: &mut Run) -> Option<Self> {
        let gpu = HeadlessGpu::new()?;
        let text = SharedText::new(TextEngine::bundled());
        text.borrow_mut().set_theme(run.ui.theme());
        run.ui.set_text_measure(Box::new(text.clone()));
        let compositor = KitCompositor::new(&gpu.device, &gpu.queue);
        Some(Self { gpu, compositor, text })
    }

    /// The last frame as (width, rgba).
    fn shoot(&mut self, ui: &Ui<Msg>) -> (u32, Vec<u8>) {
        let params = glass_params(ui.theme(), SCALE);
        let frame = KitFrame { list: ui.draw_list(), pages: &[], pages_changed: false, glass: Some(&params) };
        self.compositor.invalidate();
        self.compositor.render(frame, &mut self.text.borrow_mut());
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let _ = self.compositor.poll();
        let (w, _, rgba) = self.compositor.read_back().expect("read back");
        (w, rgba)
    }
}

fn px(w: u32, rgba: &[u8], x: f32, y: f32) -> [f32; 3] {
    let (x, y) = ((x * SCALE) as u32, (y * SCALE) as u32);
    let i = (4 * (y * w + x)) as usize;
    [rgba[i] as f32, rgba[i + 1] as f32, rgba[i + 2] as f32]
}

/// What one frame shows: the panel's bottom edge (pt; scanning up the column `x` from the
/// window's bottom to `top`, the first pixel much redder than the blue backdrop is glass), and
/// the content's grey value at `ink`.
fn sample(w: u32, rgba: &[u8], x: f32, top: f32, ink: [f32; 2]) -> (Option<f32>, f32) {
    let backdrop = 255.0 * BLUE[0];
    let rows = ((VIEW[1] - top) * SCALE) as u32;
    let edge = (0..rows)
        .map(|i| VIEW[1] - (i as f32 + 0.5) / SCALE)
        .find(|&y| px(w, rgba, x, y)[0] > backdrop + 60.0);
    let c = px(w, rgba, ink[0], ink[1]);
    (edge, (c[0] + c[1] + c[2]) / 3.0)
}

/// Popovers appear like on macOS: almost at once and "out of nothing", never grown out of
/// their button. On rendered frames at 120 Hz: the panel is at its place (within its tiny
/// scale, `motion.popover_scale_from`) from the first frame it shows, its glass never joins
/// the toolbar's, its content shows with it (no blob phase first), it has settled within
/// ≈ 0.2 s (`motion.popover_in`) and it is gone ≈ 0.1 s after Esc (`motion.popover_out`).
#[test]
fn popovers_appear_quickly_out_of_nothing() {
    // Grey glass (no colour transmission): the edge scan below finds it by its red channel
    // standing out from the blue canvas, which blue-tinted glass would not do.
    let mut config = Config::default();
    config.glass.colour_transmission = 0.0;
    let mut run = Run::new(&config);
    let Some(mut camera) = Camera::new(&mut run) else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    // Where the popover ends up (a first open, settled), then closed again.
    run.click(run.rect("bar/anchor").center());
    run.frames(120);
    let pop = run.rect("pop");
    let ink = run.rect("pop/body/ink").center();
    let anchor = run.rect("bar/anchor");
    run.key("Escape");
    run.frames(120);
    assert!(!run.alive("pop"));
    let column = pop.center()[0];
    // Below the toolbar row: the blue canvas.
    let top = run.rect("bar").bottom() + 1.0;

    // Open: frame i shows the state i/120 s after the click.
    run.click(anchor.center());
    let mut open = Vec::new();
    for _ in 0..60 {
        run.frame();
        let chrome = run.ui.draw_list().layer(Level::CHROME).glass.shapes.len();
        let (w, rgba) = camera.shoot(&run.ui);
        let (edge, ink_value) = sample(w, &rgba, column, top, ink);
        open.push((edge, ink_value, chrome));
    }
    let time = |i: usize| i as f32 * DT;
    let (final_edge, final_ink, chrome) = open[open.len() - 1];
    let final_edge = final_edge.expect("the open panel");
    assert!(open.iter().all(|o| o.2 == chrome), "its glass never joins the toolbar's");
    let blank = open[0].1;
    let share = |v: f32| (v - blank) / (final_ink - blank);
    // Wherever it shows, its edge is (nearly) where it ends up: it does not grow out of the
    // anchor, only scales from 0.97 about the arrow's tip.
    let height = final_edge - anchor.bottom();
    for (i, o) in open.iter().enumerate() {
        if let Some(e) = o.0 {
            assert!((e - final_edge).abs() <= 0.04 * height + 1.0, "frame {i}: edge {e} vs {final_edge}");
        }
    }
    // The content fades in with the panel, not after it (its grey value first follows the
    // glass lighting up behind it).
    let early = (0.1 / DT) as usize;
    assert!(share(open[early].1) > 0.5, "content shows with the panel: {:.2}", share(open[early].1));
    let legible = open.iter().position(|o| share(o.1) >= 0.95).map(time).expect("legible");
    let settled = open
        .iter()
        .rposition(|o| o.0.is_none_or(|e| (e - final_edge).abs() > 0.5) || (share(o.1) - 1.0).abs() > 0.01)
        .map_or(0.0, |i| time(i + 1));

    // Close: a quicker fade, in place.
    run.key("Escape");
    let mut close = Vec::new();
    for _ in 0..40 {
        run.frame();
        let glass = run.floating_glass();
        if let Some(&(rect, _)) = glass.first() {
            assert!(rect.y >= pop.y - 0.04 * pop.h - 1.0, "fades in place, never into the anchor: {rect:?}");
        }
        close.push(glass.first().map_or(0.0, |g| g.1));
    }
    let closed = close.iter().position(|&l| l <= 0.01).map(time).expect("closes");

    eprintln!("popover: legible {legible:.3} s, settled {settled:.3} s, closed {closed:.3} s");
    assert!(legible <= 0.2, "legible at {legible:.3} s");
    assert!(settled <= 0.25, "settled at {settled:.3} s");
    assert!(closed <= 0.12, "closed at {closed:.3} s");
}

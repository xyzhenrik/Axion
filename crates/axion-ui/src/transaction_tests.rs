//! Transactions, implicit animation and the effect stack.

use axion_motion::Animation;

use super::*;
use crate::motion::Anim;

fn ui_with(edit: impl FnOnce(&mut axion_config::Config)) -> Ui {
    let mut config = axion_config::Config::default();
    edit(&mut config);
    let mut ui = Ui::new(Theme::new(&config, false), 1.0);
    ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
    ui
}

fn ui() -> Ui {
    ui_with(|_| {})
}

fn boxed(w: f32, h: f32) -> Style {
    Style { size: Size { width: length(w), height: length(h) }, ..Default::default() }
}

fn run(ui: &mut Ui, frames: usize) {
    for _ in 0..frames {
        ui.animate(1.0 / 120.0);
    }
}

fn opacity(ui: &Ui, node: NodeId) -> f32 {
    ui.shown_effects(node).expect("node").0
}

#[test]
fn a_change_outside_a_transaction_lands_at_once() {
    let mut ui = ui();
    let root = ui.root();
    let node = ui.add(root, Widget::container().animates(), boxed(50.0, 50.0));
    ui.layout();
    ui.set_opacity(node, 0.0);
    assert_eq!(opacity(&ui, node), 0.0);
    assert!(!ui.is_animating());
}

#[test]
fn with_animation_animates_the_change_and_it_settles() {
    let mut ui = ui();
    let root = ui.root();
    let node = ui.add(root, Widget::container().animates(), boxed(50.0, 50.0));
    ui.layout();
    ui.with_animation(Animation::smooth(), |ui| ui.set_opacity(node, 0.0));
    assert_eq!(opacity(&ui, node), 1.0, "starts where it was");
    assert!(ui.is_animating());
    run(&mut ui, 12);
    let mid = opacity(&ui, node);
    assert!(mid > 0.0 && mid < 1.0, "in flight: {mid}");
    run(&mut ui, 240);
    assert_eq!(opacity(&ui, node), 0.0);
    assert!(!ui.is_animating(), "settled");
}

#[test]
fn a_node_that_does_not_take_part_just_lands() {
    let mut ui = ui();
    let root = ui.root();
    let node = ui.add(root, Widget::container(), boxed(50.0, 50.0));
    ui.with_animation(Animation::smooth(), |ui| ui.set_opacity(node, 0.25));
    // It had no effect record, but an animation was asked for: it now takes part and animates.
    run(&mut ui, 240);
    assert_eq!(opacity(&ui, node), 0.25);
    let plain = ui.add(root, Widget::container(), boxed(10.0, 10.0));
    ui.set_opacity(plain, 0.5);
    assert!(!ui.has_state(plain), "a plain change costs no state");
    assert_eq!(opacity(&ui, plain), 0.5);
}

#[test]
fn retargeting_in_flight_keeps_value_and_velocity() {
    let mut ui = ui();
    let root = ui.root();
    let node = ui.add(root, Widget::container().animates(), boxed(50.0, 50.0));
    ui.layout();
    ui.with_animation(Animation::smooth(), |ui| ui.set_opacity(node, 0.0));
    run(&mut ui, 15);
    let (value, velocity) = {
        let fx = ui.fx(node).expect("record");
        (fx.opacity.value(), fx.opacity.velocity())
    };
    assert!(velocity < 0.0, "falling: {velocity}");
    ui.with_animation(Animation::snappy(), |ui| ui.set_opacity(node, 1.0));
    let fx = ui.fx(node).expect("record");
    assert_eq!(fx.opacity.value(), value, "no jump");
    assert_eq!(fx.opacity.velocity(), velocity, "the speed it had carries into the new animation");
    run(&mut ui, 400);
    assert_eq!(opacity(&ui, node), 1.0);
}

#[test]
fn an_implicit_animation_runs_when_its_value_changes_and_not_otherwise() {
    let mut ui = ui();
    let root = ui.root();
    let build = |ui: &mut Ui, open: bool, opacity: f32| {
        let page = ui.add(root, Widget::container(), Style::default());
        let node = ui.add(
            page,
            Widget::container().id("panel").with_opacity(opacity).animation(Animation::smooth(), open),
            boxed(50.0, 50.0),
        );
        ui.layout();
        (page, node)
    };
    let (page, node) = build(&mut ui, false, 1.0);
    assert_eq!(opacity(&ui, node), 1.0);
    // The value did not change: the opacity lands at once.
    ui.remove(page);
    let (page, node) = build(&mut ui, false, 0.5);
    assert_eq!(opacity(&ui, node), 0.5, "no value change, no animation");
    // The value changed: the opacity animates, on a rebuilt node with the same id.
    ui.remove(page);
    let (page, node) = build(&mut ui, true, 0.0);
    assert_eq!(opacity(&ui, node), 0.5, "still where it was");
    run(&mut ui, 12);
    let mid = opacity(&ui, node);
    assert!(mid > 0.0 && mid < 0.5, "animating: {mid}");
    // Rebuilt again mid-flight with the same value: the spring runs on undisturbed.
    ui.remove(page);
    let (_, node) = build(&mut ui, true, 0.0);
    assert!((opacity(&ui, node) - mid).abs() < 1e-3, "found its running state again");
    run(&mut ui, 400);
    assert_eq!(opacity(&ui, node), 0.0);
}

#[test]
fn an_implicit_animation_reaches_the_participants_of_its_subtree() {
    let mut ui = ui();
    let root = ui.root();
    let build = |ui: &mut Ui, on: bool| {
        let page =
            ui.add(root, Widget::container().id("page").animation(Animation::smooth(), on), Style::default());
        let child = ui.add(
            page,
            Widget::container().animates().with_offset_effect(Vec2::new(if on { 100.0 } else { 0.0 }, 0.0)),
            boxed(20.0, 20.0),
        );
        ui.layout();
        (page, child)
    };
    let (page, child) = build(&mut ui, false);
    ui.remove(page);
    let (_, child2) = build(&mut ui, true);
    assert_ne!(child, child2);
    let (_, _, offset, _) = ui.shown_effects(child2).expect("child");
    assert_eq!(offset.x, 0.0, "the child starts from its old offset");
    run(&mut ui, 12);
    let (_, _, offset, _) = ui.shown_effects(child2).expect("child");
    assert!(offset.x > 0.0 && offset.x < 100.0, "and moves on its parent's animation: {offset}");
}

#[test]
fn an_animated_frame_slides_the_subtree_from_where_it_was() {
    let mut ui = ui();
    let root = ui.root();
    let build = |ui: &mut Ui, right: bool| {
        let page = ui.add(
            root,
            Widget::container().id("row").animation(Animation::smooth(), right),
            Style {
                size: Size { width: length(400.0), height: length(60.0) },
                justify_content: if right { JustifyContent::END } else { JustifyContent::START },
                ..Default::default()
            },
        );
        let node = ui.add(
            page,
            Widget::container().id("box").animates().with_background(Background::Fill(Paint::Accent, 1.0)),
            boxed(40.0, 40.0),
        );
        ui.layout();
        (page, node)
    };
    let (page, node) = build(&mut ui, false);
    ui.remove(page);
    let (_, node) = {
        let _ = node;
        build(&mut ui, true)
    };
    let widget = ui.widget(node).expect("box");
    let target_x = widget.frame.origin.x;
    assert!(target_x > 300.0, "laid out at the right end: {target_x}");
    let shown = ui.fx(node).and_then(|f| f.frame.as_ref()).map(|f| f.value().x).expect("frame");
    assert!(shown < 1.0, "drawn at the old place first: {shown}");
    let xf = ui
        .effect_xf(node, ui.widget(node).expect("box"), ui.frame(node), ui.frame(node), false)
        .expect("a transform");
    assert!(xf.offset.x < -300.0, "the subtree is carried back to where it was: {}", xf.offset.x);
    run(&mut ui, 400);
    let shown = ui.fx(node).and_then(|f| f.frame.as_ref()).map(|f| f.value().x).expect("frame");
    assert!((shown - target_x).abs() < 0.01);
    assert!(
        ui.effect_xf(node, ui.widget(node).expect("box"), ui.frame(node), ui.frame(node), false).is_none(),
        "at rest: no transform"
    );
}

#[test]
fn the_background_tint_crossfades_in_oklab() {
    let mut ui = ui();
    let root = ui.root();
    let build = |ui: &mut Ui, paint: Paint, on: bool| {
        let page = ui.add(root, Widget::container(), Style::default());
        let node = ui.add(
            page,
            Widget::container()
                .id("chip")
                .with_background(Background::Fill(paint, 1.0))
                .animation(Animation::smooth(), on),
            boxed(30.0, 30.0),
        );
        ui.layout();
        (page, node)
    };
    let (page, node) = build(&mut ui, Paint::Label, false);
    let start = ui.shown_tint(node, ui.widget(node).expect("chip"), [0.0; 4]);
    ui.remove(page);
    let (_, node) = build(&mut ui, Paint::Accent, true);
    let target = ui.theme().color(Paint::Accent);
    let now = ui.shown_tint(node, ui.widget(node).expect("chip"), target);
    assert!((now[0] - start[0]).abs() < 1e-3, "still the old colour");
    assert!((now[0] - target[0]).abs() > 1e-2 || (now[1] - target[1]).abs() > 1e-2);
    run(&mut ui, 400);
    let end = ui.shown_tint(node, ui.widget(node).expect("chip"), target);
    for i in 0..3 {
        assert!((end[i] - target[i]).abs() < 2e-3, "arrived: {end:?} vs {target:?}");
    }
}

#[test]
fn reduce_motion_lands_movement_and_crossfades_opacity() {
    let mut ui = ui_with(|c| c.glass.reduce_motion = true);
    let root = ui.root();
    let node = ui.add(root, Widget::container().animates(), boxed(50.0, 50.0));
    ui.layout();
    ui.with_animation(Animation::bouncy(), |ui| {
        ui.set_offset_effect(node, Vec2::new(40.0, 0.0));
        ui.set_scale_effect(node, 2.0);
        ui.set_opacity(node, 0.0);
    });
    let (o, k, offset, _) = ui.shown_effects(node).expect("node");
    assert_eq!((k, offset.x), (2.0, 40.0), "movement and scale land at once");
    assert_eq!(o, 1.0, "the fade does not");
    run(&mut ui, 6);
    let mid = opacity(&ui, node);
    assert!(mid > 0.0 && mid < 1.0, "crossfading: {mid}");
    let speed = ui.animation(Anim::Crossfade);
    assert!(matches!(speed, Animation::Spring(_)));
    run(&mut ui, 200);
    assert_eq!(opacity(&ui, node), 0.0);
}

#[test]
fn disabled_transactions_and_flat_mode() {
    let mut ui = ui();
    let root = ui.root();
    let node = ui.add(root, Widget::container().animates(), boxed(50.0, 50.0));
    ui.layout();
    ui.with_animation(Animation::smooth(), |ui| ui.without_animation(|ui| ui.set_opacity(node, 0.0)));
    assert_eq!(opacity(&ui, node), 0.0, "disablesAnimations wins");
    let mut flat = ui_with(|c| c.glass.style = axion_config::GlassStyle::Flat);
    let root = flat.root();
    let node = flat.add(root, Widget::container().animates(), boxed(50.0, 50.0));
    flat.layout();
    flat.with_animation(Animation::bouncy(), |ui| ui.set_scale_effect(node, 2.0));
    let mut peak: f32 = 0.0;
    for _ in 0..240 {
        flat.animate(1.0 / 120.0);
        peak = peak.max(flat.shown_effects(node).expect("node").1);
    }
    assert!(peak <= 2.0 + 1e-3, "flat mode never overshoots: {peak}");
    assert_eq!(flat.shown_effects(node).expect("node").1, 2.0);
}

#[test]
fn a_scale_effect_carries_the_whole_subtree_when_painted() {
    let mut ui = ui();
    let root = ui.root();
    let page = ui.add(root, Widget::container().animates().with_scale_effect(2.0), boxed(100.0, 100.0));
    ui.add(
        page,
        Widget::container().with_background(Background::Fill(Paint::Accent, 1.0)),
        boxed(100.0, 100.0),
    );
    ui.layout();
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    let widest = layers
        .iter()
        .filter_map(|l| if let Layer::Content(c) = l { Some(c) } else { None })
        .flat_map(|c| c.quads.iter().map(|q| q.rect.size.x))
        .fold(0.0_f32, f32::max);
    assert!((widest - 200.0).abs() < 1.0, "the child is painted at twice its size: {widest}");
}

#[test]
fn a_faded_effect_fades_the_subtree_when_painted() {
    let mut ui = ui();
    let root = ui.root();
    let page = ui.add(root, Widget::container().animates().with_opacity(0.5), boxed(100.0, 100.0));
    ui.add(
        page,
        Widget::container().with_background(Background::Fill(Paint::Accent, 1.0)),
        boxed(100.0, 100.0),
    );
    ui.layout();
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    let alpha = layers
        .iter()
        .filter_map(|l| if let Layer::Content(c) = l { Some(c) } else { None })
        .flat_map(|c| c.quads.iter().map(|q| q.color[3]))
        .fold(0.0_f32, f32::max);
    assert!((alpha - 0.5).abs() < 0.01, "half transparent: {alpha}");
}

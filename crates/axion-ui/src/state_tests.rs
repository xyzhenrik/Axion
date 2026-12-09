//! State identity across rebuilds of the tree.

use super::*;

fn ui() -> Ui {
    let mut ui = Ui::new(Theme::new(&axion_config::Config::default(), false), 1.0);
    ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
    ui
}

/// A page of glass buttons in a row; `ids` gives each an explicit identity.
fn button_page(ui: &mut Ui, order: &[u32], ids: bool) -> (NodeId, Vec<NodeId>) {
    let root = ui.root();
    let page =
        ui.add(root, Widget::container(), Style { flex_direction: FlexDirection::Row, ..Default::default() });
    let nodes = order
        .iter()
        .map(|&n| {
            let mut w = Widget::container()
                .with_background(Background::Glass(GlassLevel::Regular))
                .with_action(ActionId(n))
                .with_radius(CAPSULE);
            if ids {
                w = w.id(n);
            }
            let style =
                Style { size: Size { width: length(40.0), height: length(40.0) }, ..Default::default() };
            ui.add(page, w, style)
        })
        .collect();
    ui.layout();
    (page, nodes)
}

fn hold(ui: &mut Ui, node: NodeId) {
    ui.handle(UiInput::PointerMove(ui.frame(node).center()));
    ui.handle(UiInput::PointerDown);
    for _ in 0..4 {
        ui.animate(1.0 / 120.0);
    }
}

#[test]
fn a_rebuilt_page_keeps_the_press_of_a_node_with_the_same_place() {
    let mut ui = ui();
    let (page, nodes) = button_page(&mut ui, &[1, 2, 3], false);
    hold(&mut ui, nodes[1]);
    let before = ui.press_get(nodes[1]).expect("held").scale.value;
    assert!(before > 1.0);
    // The page is rebuilt from scratch (all node ids are new).
    ui.remove(page);
    let (_, rebuilt) = button_page(&mut ui, &[1, 2, 3], false);
    assert_ne!(rebuilt[1], nodes[1]);
    assert_eq!(ui.press_get(rebuilt[1]).map(|p| p.scale.value), Some(before), "the swell carries on");
    assert!(ui.press_get(rebuilt[0]).is_none() && ui.press_get(rebuilt[2]).is_none());
    ui.animate(1.0 / 120.0);
    assert!(ui.press_get(rebuilt[1]).expect("still held").scale.value >= before);
}

#[test]
fn explicit_ids_follow_their_node_when_siblings_are_reordered() {
    let mut ui = ui();
    let (page, nodes) = button_page(&mut ui, &[1, 2, 3], true);
    hold(&mut ui, nodes[0]);
    assert!(ui.press_get(nodes[0]).is_some());
    let key = ui.state_key(nodes[0]).expect("key");
    ui.remove(page);
    // Same buttons, other order: id 1 is now last.
    let (_, rebuilt) = button_page(&mut ui, &[3, 2, 1], true);
    assert_eq!(ui.state_key(rebuilt[2]), Some(key), "a key does not depend on the position");
    assert!(ui.press_get(rebuilt[2]).is_some(), "the state followed the id");
    assert!(ui.press_get(rebuilt[0]).is_none(), "not the position");
}

#[test]
fn without_ids_keys_are_structural_not_tied_to_node_ids() {
    let mut first = ui();
    let (_, nodes) = button_page(&mut first, &[1, 2, 3], false);
    let keys: Vec<_> = nodes.iter().map(|&n| first.state_key(n).expect("key")).collect();
    assert!(keys[0] != keys[1] && keys[1] != keys[2] && keys[0] != keys[2]);
    let mut second = ui();
    let (_, nodes2) = button_page(&mut second, &[1, 2, 3], false);
    let keys2: Vec<_> = nodes2.iter().map(|&n| second.state_key(n).expect("key")).collect();
    assert_eq!(keys, keys2);
}

#[test]
fn state_of_a_vanished_node_nobody_takes_over_is_dropped() {
    let mut ui = ui();
    let (page, nodes) = button_page(&mut ui, &[1, 2, 3], false);
    hold(&mut ui, nodes[1]);
    ui.remove(page);
    for _ in 0..4 {
        ui.animate(1.0 / 120.0);
    }
    assert!(ui.state.is_empty(), "no leaked entries");
}

#[test]
fn scroll_offsets_and_springs_outlive_a_rebuild() {
    let mut ui = ui();
    let (page, nodes) = button_page(&mut ui, &[1, 2], false);
    ui.set_scroll_offset(nodes[0], Vec2::new(0.0, 120.0));
    ui.state_entry(nodes[1]).springs.insert("x", Animated::new(3.0, KitSpring::new(0.3, 0.0)));
    ui.remove(page);
    let (_, rebuilt) = button_page(&mut ui, &[1, 2], false);
    assert_eq!(ui.scroll_offset(rebuilt[0]), Vec2::new(0.0, 120.0));
    assert_eq!(ui.spring_value(rebuilt[1], "x"), Some(3.0));
}

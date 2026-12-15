use super::*;

fn ui() -> Ui {
    let mut ui = Ui::new(Theme::new(&axion_config::Config::default(), false), 1.0);
    ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
    ui
}

// Line breaks depend on the fonts installed on the machine (CI runners have other ones than a
// desktop), so this runs locally only: `cargo test -p axion-ui -- --ignored`.
#[test]
#[ignore = "depends on the installed system fonts"]
fn long_labels_wrap_and_clipped_ones_are_reported() {
    let mut ui = ui();
    let root = ui.root();
    let column = ui.add(
        root,
        Widget::container(),
        Style {
            flex_direction: FlexDirection::Column,
            size: Size { width: length(120.0), height: auto() },
            ..Default::default()
        },
    );
    let text = "Zwischenablage nach dem Kopieren leeren";
    let wrapping = ui.add_label(column, text, TextStyle::Body, Style::default());
    ui.set_label_lines(wrapping, 3);
    let _single = ui.add_label(column, text, TextStyle::Body, Style::default());
    ui.layout();
    let line = ui.widget(wrapping).unwrap().frame().size.y;
    assert!(line > 30.0, "the wrapping label grows taller: {line}");
    let WidgetKind::Label(l) = &ui.widget(wrapping).unwrap().kind else { unreachable!() };
    let lines: Vec<String> =
        l.buffer.layout_runs().map(|r| r.glyphs.iter().map(|g| &r.text[g.start..g.end]).collect()).collect();
    assert_eq!(lines, ["Zwischenablage", "nach dem", "Kopieren leeren"]);
    assert!(ui.clipped_texts().iter().any(|(t, ..)| t == text), "the one-line copy is clipped");
    assert_eq!(ui.clipped_texts().len(), 1, "the wrapping one is not");
}

/// Linear-light relative luminance of an sRGB colour (WCAG).
fn row(ui: &mut Ui) -> (NodeId, NodeId, NodeId) {
    let root = ui.root();
    let bar = ui.add(
        root,
        Widget::container().with_background(Background::Surface(SurfaceLevel::Thin)).with_radius(CAPSULE),
        Style {
            size: Size { width: length(400.0), height: length(56.0) },
            padding: taffy::Rect {
                left: length(6.0),
                right: length(6.0),
                top: length(6.0),
                bottom: length(6.0),
            },
            gap: Size { width: length(4.0), height: length(0.0) },
            ..Default::default()
        },
    );
    let button = ui.add(
        bar,
        Widget::container().with_action(ActionId(7)).with_radius(CAPSULE),
        Style { size: Size { width: length(44.0), height: length(44.0) }, ..Default::default() },
    );
    let field = ui.add_text_field(
        bar,
        "Search or enter website",
        TextStyle::Body,
        Style { flex_grow: 1.0, ..Default::default() },
    );
    ui.layout();
    (bar, button, field)
}

#[test]
fn field_edit_menu_helpers() {
    let mut ui = ui();
    let (_, button, field) = row(&mut ui);
    assert_eq!(ui.text_field_at(Vec2::new(200.0, 28.0)), Some(field));
    assert_eq!(ui.text_field_at(Vec2::new(28.0, 28.0)), None);
    assert_ne!(Some(button), ui.text_field_at(Vec2::new(200.0, 28.0)));
    ui.set_field_text(field, "hello world");
    let state = ui.field_edit_state(field).unwrap();
    assert!(!state.empty && !state.has_selection && !state.secure);
    assert_eq!(ui.field_cut(field), None);
    ui.field_select_all(field);
    assert!(ui.field_edit_state(field).unwrap().has_selection);
    assert_eq!(ui.field_selected_text(field).as_deref(), Some("hello world"));
    ui.field_insert(field, "x");
    assert_eq!(ui.field_text(field), Some("x"));
    ui.field_select_all(field);
    assert_eq!(ui.field_cut(field).as_deref(), Some("x"));
    assert!(ui.field_edit_state(field).unwrap().empty);
    ui.set_secure(field, true);
    ui.set_field_text(field, "pw");
    ui.field_select_all(field);
    assert_eq!(ui.field_selected_text(field), None);
    assert_eq!(ui.field_cut(field), None);
}

#[test]
fn lays_out_and_hits() {
    let mut ui = ui();
    let (bar, button, field) = row(&mut ui);
    assert_eq!(ui.frame(bar).size, Vec2::new(400.0, 56.0));
    assert_eq!(ui.frame(button).origin, Vec2::new(6.0, 6.0));
    assert_eq!(ui.frame(field).origin.x, 54.0);
    assert_eq!(ui.hit(Vec2::new(28.0, 28.0)), Some(button));
    assert_eq!(ui.hit(Vec2::new(200.0, 28.0)), Some(field));
    assert_eq!(ui.hit(Vec2::new(600.0, 300.0)), None);
    // Rounded corners don't catch clicks.
    assert_eq!(ui.hit(Vec2::new(1.0, 1.0)), None);
}

#[test]
fn click_and_type() {
    let mut ui = ui();
    let (_, button, field) = row(&mut ui);
    ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
    ui.handle(UiInput::PointerDown);
    let (_, events) = ui.handle(UiInput::PointerUp);
    assert_eq!(events, vec![UiEvent::Clicked { action: ActionId(7), node: button }]);

    ui.handle(UiInput::PointerMove(Vec2::new(200.0, 28.0)));
    let (_, events) = ui.handle(UiInput::PointerDown);
    assert_eq!(events, vec![UiEvent::FocusChanged { node: Some(field) }]);
    ui.handle(UiInput::Text("rust".into()));
    let (consumed, events) =
        ui.handle(UiInput::Key { key: Key::Named("Enter".into()), modifiers: Modifiers::default() });
    assert!(consumed);
    assert_eq!(events, vec![UiEvent::Submitted { node: field, text: "rust".into() }]);
}

#[test]
fn typing_dirties_the_layout_and_the_next_frame_has_every_letter() {
    let mut ui = ui();
    let (_, _, field) = row(&mut ui);
    ui.set_secure(field, true);
    ui.focus(field);
    ui.layout();
    assert!(!ui.needs_layout);
    for (i, letter) in "hunter2".chars().enumerate() {
        ui.handle(UiInput::Text(letter.to_string()));
        // Each keystroke asks for a layout, and the text shown after it is complete.
        assert!(ui.needs_layout, "typing {letter:?} must dirty the layout");
        ui.layout();
        let Some(Widget { kind: WidgetKind::TextField(f), .. }) = ui.widget(field) else {
            panic!("no field");
        };
        assert_eq!(f.display_text().chars().count(), i + 1);
    }
    assert_eq!(ui.field_text(field), Some("hunter2"));
}

#[test]
fn secure_fields_hide_and_keep_their_text() {
    let mut ui = ui();
    let (_, _, field) = row(&mut ui);
    ui.set_secure(field, true);
    ui.focus(field);
    ui.handle(UiInput::Text("pässwort".into()));
    assert_eq!(ui.field_text(field), Some("pässwort"));
    let ctrl = Modifiers { ctrl: true, ..Default::default() };
    ui.handle(UiInput::Key { key: Key::Char('a'), modifiers: ctrl });
    let (_, events) = ui.handle(UiInput::Key { key: Key::Char('c'), modifiers: ctrl });
    assert!(events.is_empty(), "copying a password must do nothing");
    // Caret positions map between "ä" (2 bytes) and "•" (3 bytes).
    if let Some(Widget { kind: WidgetKind::TextField(f), .. }) = ui.widget(field) {
        assert_eq!(f.display_text().chars().count(), 8);
        // "pä" is 3 bytes; shown as two bullets, 6 bytes.
        assert_eq!(f.display_index(3), 6);
        assert_eq!(f.real_index(6), 3);
    }
    ui.layout();
    let mut layers = Vec::new();
    ui.paint(&mut layers);
}

#[test]
fn segmented_taps_and_slides() {
    let mut ui = ui();
    let root = ui.root();
    let seg = ui.add(
        root,
        Widget::segmented(1),
        Style { flex_direction: FlexDirection::Row, ..Default::default() },
    );
    let cell = || Style { size: Size { width: length(100.0), height: length(30.0) }, ..Default::default() };
    let a = ui.add(seg, Widget::container(), cell());
    let b = ui.add(seg, Widget::container(), cell());
    ui.layout();
    // A tap on the other segment selects it when let go.
    ui.handle(UiInput::PointerMove(ui.frame(a).center()));
    ui.handle(UiInput::PointerDown);
    let (_, events) = ui.handle(UiInput::PointerUp);
    assert_eq!(events, vec![UiEvent::ValueChanged { node: seg, value: 0.0 }]);
    // Holding the pill and sliding it most of the way across snaps to that segment.
    ui.handle(UiInput::PointerMove(ui.frame(a).center()));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(ui.frame(a).center() + Vec2::new(70.0, 0.0)));
    let (_, events) = ui.handle(UiInput::PointerUp);
    assert_eq!(events, vec![UiEvent::ValueChanged { node: seg, value: 1.0 }]);
    // A short slide snaps back: nothing changes.
    ui.handle(UiInput::PointerMove(ui.frame(b).center()));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(ui.frame(b).center() - Vec2::new(20.0, 0.0)));
    let (_, events) = ui.handle(UiInput::PointerUp);
    assert!(events.is_empty(), "{events:?}");
}

/// The selection pill is the selected segment's real frame, whatever the segments' widths
/// (translated labels make them unequal), and in between it moves and grows from one
/// segment's frame to the next one's.
#[test]
fn segmented_pill_matches_unequal_segments() {
    let mut ui = ui();
    let root = ui.root();
    let seg = ui.add(
        root,
        Widget::segmented(0),
        Style { flex_direction: FlexDirection::Row, ..Default::default() },
    );
    let widths = [60.0_f32, 140.0, 90.0];
    let cells: Vec<NodeId> = widths
        .iter()
        .map(|&w| {
            ui.add(
                seg,
                Widget::container(),
                Style { size: Size { width: length(w), height: length(30.0) }, ..Default::default() },
            )
        })
        .collect();
    ui.layout();
    for (i, &cell) in cells.iter().enumerate() {
        let pill = ui.segment_pill(seg, ui.segment_pos(seg, i)).expect("pill");
        let frame = ui.frame(cell);
        assert!(
            (pill.origin - frame.origin).abs().max_element() < 0.01
                && (pill.size - frame.size).abs().max_element() < 0.01,
            "segment {i}: pill {pill:?} vs frame {frame:?}"
        );
    }
    // Half way between segments 0 and 1: the mean of both frames.
    let half = ui.segment_pill(seg, 0.25).expect("pill");
    let (a, b) = (ui.frame(cells[0]), ui.frame(cells[1]));
    assert!((half.size.x - (a.size.x + b.size.x) / 2.0).abs() < 0.01);
    assert!((half.center().x - (a.center().x + b.center().x) / 2.0).abs() < 0.01);
    // After the labels change width the pill follows the new frames at once.
    ui.set_style(
        cells[1],
        Style { size: Size { width: length(40.0), height: length(30.0) }, ..Default::default() },
    );
    ui.layout();
    let pill = ui.segment_pill(seg, ui.segment_pos(seg, 1)).expect("pill");
    assert!((pill.size.x - 40.0).abs() < 0.01 && (pill.origin.x - ui.frame(cells[1]).origin.x).abs() < 0.01);
}

#[test]
fn toggles_and_sliders() {
    let mut ui = ui();
    let root = ui.root();
    let toggle = ui.add(root, Widget::toggle(false), Style::default());
    let slider = ui.add(
        root,
        Widget::slider(0.0),
        Style { size: Size { width: length(224.0), height: auto() }, ..Default::default() },
    );
    ui.layout();
    let t = ui.frame(toggle);
    ui.handle(UiInput::PointerMove(t.center()));
    // A switch flips when let go (a held knob is a lens that can still be dragged back).
    let (_, events) = ui.handle(UiInput::PointerDown);
    assert!(events.iter().all(|e| !matches!(e, UiEvent::ValueChanged { .. })));
    let (_, events) = ui.handle(UiInput::PointerUp);
    assert!(events.contains(&UiEvent::ValueChanged { node: toggle, value: 1.0 }));
    // Dragging the knob back to the start and letting go turns it off again.
    ui.handle(UiInput::PointerMove(t.center()));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(t.center() - Vec2::new(40.0, 0.0)));
    let (_, events) = ui.handle(UiInput::PointerUp);
    assert!(events.contains(&UiEvent::ValueChanged { node: toggle, value: 0.0 }));

    let f = ui.frame(slider);
    ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 12.0, f.center().y)));
    ui.handle(UiInput::PointerDown);
    // Drag to the middle of the track (the knob is inset 12 px on each side).
    let (_, events) = ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 112.0, f.center().y)));
    assert_eq!(events, vec![UiEvent::ValueChanged { node: slider, value: 0.5 }]);
    ui.handle(UiInput::PointerUp);
    let (_, events) = ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 200.0, f.center().y)));
    assert!(events.is_empty(), "no drag after release");
}

#[test]
fn drag_ends_on_release_outside_focus_loss_or_hiding() {
    let mut ui = ui();
    let root = ui.root();
    let slider = ui.add(
        root,
        Widget::slider(0.0),
        Style { size: Size { width: length(224.0), height: auto() }, ..Default::default() },
    );
    let button = ui.add(
        root,
        Widget::container().with_action(ActionId(3)),
        Style { size: Size { width: length(44.0), height: length(44.0) }, ..Default::default() },
    );
    ui.layout();
    let f = ui.frame(slider);
    let grab = |ui: &mut Ui| {
        ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 12.0, f.center().y)));
        ui.handle(UiInput::PointerDown);
        assert_eq!(ui.dragging(), Some(slider));
    };
    // Press, move far outside the control, release there: the drag ends.
    grab(&mut ui);
    ui.handle(UiInput::PointerMove(Vec2::new(700.0, 500.0)));
    assert_eq!(ui.dragging(), Some(slider));
    ui.handle(UiInput::PointerUp);
    assert!(!ui.is_holding());
    // The button-up never arrives (focus lost, Esc, pointer outside): explicit end.
    grab(&mut ui);
    assert!(ui.is_holding());
    ui.end_interaction();
    assert!(!ui.is_holding());
    let (_, events) = ui.handle(UiInput::PointerMove(Vec2::new(f.origin.x + 200.0, f.center().y)));
    assert!(events.is_empty(), "no drag after the forced end");
    // A held button lets go without a click.
    let b = ui.frame(button);
    ui.handle(UiInput::PointerMove(b.center()));
    ui.handle(UiInput::PointerDown);
    assert!(ui.is_holding());
    let events = ui.end_interaction();
    assert!(events.is_empty() && !ui.is_holding());
    let (_, events) = ui.handle(UiInput::PointerUp);
    assert!(events.iter().all(|e| !matches!(e, UiEvent::Clicked { .. })));
    // Hiding or removing the held control ends the drag too.
    grab(&mut ui);
    ui.set_visible(slider, false);
    assert!(!ui.is_holding());
    ui.set_visible(slider, true);
    grab(&mut ui);
    ui.remove(slider);
    assert!(!ui.is_holding());
}

#[test]
fn removing_the_last_child_of_a_block_with_absolute_boxes_does_not_break_the_next_layout() {
    // The separate tab strip: every tab has an absolute hairline; switching to the compact
    // bar removes all tabs, and the empty strip (laid out as a leaf) kept the hairlines in
    // its list of absolute boxes, shown or hidden.
    for hide in [false, true] {
        let mut ui = ui();
        let root = ui.root();
        let strip = ui.add(
            root,
            Widget::container(),
            Style {
                position: Position::Absolute,
                size: Size { width: length(400.0), height: length(40.0) },
                ..Default::default()
            },
        );
        let mut tabs = Vec::new();
        for _ in 0..3 {
            let tab = ui.add(
                strip,
                Widget::container(),
                Style { size: Size { width: length(100.0), height: length(30.0) }, ..Default::default() },
            );
            ui.add(
                tab,
                Widget::container(),
                Style {
                    position: Position::Absolute,
                    size: Size { width: length(1.0), height: length(16.0) },
                    ..Default::default()
                },
            );
            tabs.push(tab);
        }
        ui.layout();
        ui.set_visible(strip, !hide);
        for tab in tabs {
            ui.remove(tab);
        }
        ui.layout();
        assert!(ui.children(strip).is_empty(), "the stand-in child is gone again");
        ui.set_visible(strip, true);
        ui.layout();
        assert_eq!(ui.frame(strip).size.x, 400.0);
    }
}

#[test]
fn removing_an_absolute_box_below_a_hidden_block_does_not_break_the_next_layout() {
    // The Playlist page: an absolute badge in a list row; the page is hidden (fullscreen
    // player) and its rows are rebuilt meanwhile. Taffy kept the removed badge in the
    // page's list of absolute boxes and panicked in the next layout.
    let mut ui = ui();
    let root = ui.root();
    let page = ui.add(
        root,
        Widget::container(),
        Style {
            position: Position::Absolute,
            size: Size { width: length(400.0), height: length(300.0) },
            ..Default::default()
        },
    );
    let list = ui.add(page, Widget::container(), Style::default());
    let row = |ui: &mut Ui, list: NodeId| {
        let thumb = ui.add(
            list,
            Widget::container(),
            Style { size: Size { width: length(40.0), height: length(30.0) }, ..Default::default() },
        );
        ui.add(
            thumb,
            Widget::container(),
            Style {
                position: Position::Absolute,
                size: Size { width: length(10.0), height: length(8.0) },
                ..Default::default()
            },
        )
    };
    row(&mut ui, list);
    ui.layout();
    for hidden_ancestor in [page, root] {
        // Hidden (itself or higher up), rows rebuilt, laid out again.
        let was = ui.is_visible(hidden_ancestor);
        ui.set_visible(hidden_ancestor, false);
        ui.clear_children(list);
        row(&mut ui, list);
        ui.layout();
        ui.set_visible(hidden_ancestor, was);
        ui.layout();
        // Still consistent when shown: the new badge is laid out.
        let badge = *ui.children(*ui.children(list).last().unwrap()).first().unwrap();
        assert!(ui.frame(badge).size.x > 0.0);
    }
}

#[test]
fn a_line_slider_covers_the_pointer_and_maps_x_to_its_value() {
    let mut ui = ui();
    let root = ui.root();
    let bar = ui.add(
        root,
        Widget::container(),
        Style { size: Size { width: length(400.0), height: length(40.0) }, ..Default::default() },
    );
    let slider = ui.add(
        bar,
        Widget::line_slider(0.0).with_track(8.0),
        Style {
            flex_grow: 1.0,
            min_size: Size { width: length(40.0), height: length(28.0) },
            ..Default::default()
        },
    );
    ui.layout();
    let f = ui.frame(slider);
    assert!(f.size.y >= 24.0, "the grab area is tall: {f:?}");
    let at = |t: f32| Vec2::new(f.origin.x + f.size.x * t, f.center().y);
    // It takes the pointer but is no button: `hit_action` misses it, `covers` doesn't (the
    // fullscreen Playlist player let sliders' presses fall through because of that).
    assert!(ui.covers(at(0.5)));
    assert!(ui.hit_action(at(0.5)).is_none());
    // A click seeks to where it lands, a drag follows.
    ui.handle(UiInput::PointerMove(at(0.25)));
    let (consumed, events) = ui.handle(UiInput::PointerDown);
    assert!(consumed);
    let value = |events: &[UiEvent]| match events.last() {
        Some(UiEvent::ValueChanged { value, .. }) => *value,
        other => panic!("no value change: {other:?}"),
    };
    assert!((value(&events) - 0.25).abs() < 1e-3);
    let (_, events) = ui.handle(UiInput::PointerMove(at(0.8)));
    assert!((value(&events) - 0.8).abs() < 1e-3);
    ui.handle(UiInput::PointerUp);
    assert!(!ui.is_holding());
}

fn quad_count(ui: &Ui) -> usize {
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    layers.iter().map(|l| if let Layer::Content(c) = l { c.quads.len() } else { 0 }).sum()
}

#[test]
fn a_long_clipped_list_paints_only_rows_near_its_visible_part() {
    let mut ui = ui();
    let root = ui.root();
    let boxed = ui.add(
        root,
        Widget::container().with_clip(),
        Style { size: Size { width: length(200.0), height: length(100.0) }, ..Default::default() },
    );
    let list = ui.add(
        boxed,
        Widget::container(),
        Style { flex_direction: FlexDirection::Column, flex_shrink: 0.0, ..Default::default() },
    );
    let rows: Vec<NodeId> = (0..200)
        .map(|_| {
            ui.add(
                list,
                Widget::container().with_background(Background::Fill(Paint::Accent, 1.0)),
                Style {
                    size: Size { width: length(200.0), height: length(20.0) },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
            )
        })
        .collect();
    ui.layout();
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    let quads: usize = layers.iter().map(|l| if let Layer::Content(c) = l { c.quads.len() } else { 0 }).sum();
    // 5 rows show; those within the clip's own height of it are kept (a margin for shadows), the other ~185 are left out.
    assert!((5..=20).contains(&quads), "{quads} rows painted");
    assert!(ui.frame(rows[199]).origin.y > 3000.0);
}

#[test]
fn a_switch_with_an_action_has_no_highlight_plate() {
    let mut ui = ui();
    let (_, parent, _) = row(&mut ui);
    let toggle = ui.add(parent, Widget::toggle(true).with_action(ActionId(7)), Style::default());
    ui.layout();
    let rest = quad_count(&ui);
    let c = ui.frame(toggle).center();
    ui.handle(UiInput::PointerMove(c));
    assert_eq!(quad_count(&ui), rest, "hover adds no fill");
    ui.handle(UiInput::PointerDown);
    assert!(quad_count(&ui) <= rest, "pressed adds no fill");
}

#[test]
fn hover_and_press_change_nothing_on_screen() {
    let mut ui = ui();
    let (_, button, _) = row(&mut ui);
    let rest = quad_count(&ui);
    let c = ui.frame(button).center();
    ui.handle(UiInput::PointerMove(c));
    assert_eq!(quad_count(&ui), rest);
    ui.handle(UiInput::PointerDown);
    assert_eq!(quad_count(&ui), rest);
}

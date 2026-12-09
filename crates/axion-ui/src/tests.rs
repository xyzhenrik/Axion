use super::*;

fn ui() -> Ui {
    let mut ui = Ui::new(Theme::new(&axion_config::Config::default(), false), 1.0);
    ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
    ui
}

#[test]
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
fn luminance(c: [f32; 3]) -> f32 {
    let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn over(top: [f32; 4], alpha: f32, below: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| top[i] * alpha + below[i] * (1.0 - alpha))
}

/// Text and icons stay legible on every hover / selected / pressed surface, in both themes
/// and with Reduce Transparency on or off (text 4.5:1, icons 3:1).
#[test]
fn feedback_surfaces_keep_contrast() {
    for dark in [false, true] {
        for reduce in [false, true] {
            let mut config = axion_config::Config::default();
            config.glass.reduce_transparency = reduce;
            let theme = Theme::new(&config, dark);
            let label = theme.color(Paint::Label);
            let secondary = theme.color(Paint::Secondary);
            let surface = theme.color(Paint::Surface);
            let ground = theme.color(Paint::Ground);
            // What a row lies on: the sidebar/bar glass (near-opaque tint over the ground).
            let glass = theme.glass(GlassLevel::Regular, 1.0);
            let _ = glass;
            let panel = [ground[0], ground[1], ground[2]];
            let mut surfaces = vec![
                ("rest", panel),
                ("hover", over(label, HOVER_ALPHA, panel)),
                ("pressed", over(label, PRESS_ALPHA, panel)),
                ("selected", over(surface, 0.7, panel)),
                ("selected+hover", over(label, HOVER_ALPHA, over(surface, 0.7, panel))),
            ];
            if reduce {
                let tint =
                    theme.glass(GlassLevel::Lens, 1.0).material.tint.expect("a reduced lens is tinted");
                let lens = [tint.r, tint.g, tint.b, tint.a];
                // A see-through highlight over the label it lies on: the label's own colour
                // must stay legible on it (the lens never hides what it lies over).
                assert!(lens[3] < 0.5, "a see-through lens");
                surfaces.push(("lens", over(lens, lens[3], panel)));
            }
            for (name, bg) in surfaces {
                for (what, fg, min) in
                    [("label", label, 4.5), ("secondary", secondary, 4.5), ("icon", label, 3.0)]
                {
                    let c = contrast([fg[0], fg[1], fg[2]], bg);
                    assert!(c >= min, "{what} on {name} (dark {dark}, reduce {reduce}): {c:.2} < {min}");
                }
            }
        }
    }
}

#[test]
fn glass_buttons_are_clear_glass_not_a_plate() {
    let theme = Theme::new(&axion_config::Config::default(), false);
    let panel = Widget::container().with_background(Background::Glass(GlassLevel::Thin));
    let button =
        Widget::container().with_action(ActionId(1)).with_background(Background::Glass(GlassLevel::Thin));
    let primary = Widget::container()
        .with_action(ActionId(1))
        .with_background(Background::TintedGlass(GlassLevel::Thin, Paint::Accent));
    // Plain glass of every level is the kit's untinted material: no colour, no fill. Only the
    // primary button is stained glass, and no button casts a shadow plate around itself.
    for level in [GlassLevel::Thin, GlassLevel::Regular, GlassLevel::Thick] {
        assert_eq!(theme.glass(level, 1.0).material.tint, None);
    }
    assert_eq!(glass_shadow(&panel, &theme), 1.0);
    assert_eq!(glass_shadow(&button, &theme), 0.0);
    assert_eq!(glass_shadow(&primary, &theme), 0.0);
    for w in [&button, &primary] {
        assert!(matches!(w.background, Background::Glass(_) | Background::TintedGlass(..)));
    }
}

fn row(ui: &mut Ui) -> (NodeId, NodeId, NodeId) {
    let root = ui.root();
    let bar = ui.add(
        root,
        Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(CAPSULE),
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

/// Glass in a clipped (scrolling) box cannot be cut to it: wholly outside it is not drawn
/// (a scrolled-out tinted button used to float below its page), straddling the edge it is a
/// clipped flat card, wholly inside it stays glass.
#[test]
fn glass_in_a_clipped_box_never_leaves_it() {
    let mut ui = ui();
    let root = ui.root();
    let boxed = ui.add(
        root,
        Widget::container().with_clip(),
        Style { size: Size { width: length(200.0), height: length(100.0) }, ..Default::default() },
    );
    let tall = ui.add(
        boxed,
        Widget::container(),
        Style {
            size: Size { width: length(200.0), height: length(400.0) },
            flex_direction: FlexDirection::Column,
            justify_content: taffy::JustifyContent::SPACE_BETWEEN,
            flex_shrink: 0.0,
            ..Default::default()
        },
    );
    let button = |ui: &mut Ui| {
        ui.add(
            tall,
            Widget::container()
                .with_radius(10.0)
                .with_background(Background::TintedGlass(GlassLevel::Thin, Paint::Accent)),
            Style { size: Size { width: length(80.0), height: length(30.0) }, ..Default::default() },
        )
    };
    let inside = button(&mut ui);
    let outside = button(&mut ui);
    ui.layout();
    assert!(ui.frame(inside).origin.y + 30.0 <= 100.0 && ui.frame(outside).origin.y >= 100.0);
    let glass_shapes = |ui: &Ui| {
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        layers
            .iter()
            .map(|l| if let Layer::Glass { shapes, .. } = l { shapes.len() } else { 0 })
            .sum::<usize>()
    };
    assert_eq!(glass_shapes(&ui), 1, "the visible button is glass, the scrolled-out one is not drawn");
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
    // 5 rows show; those within the clip's own height of it are kept (a margin for shadows
    // and lenses), the other ~185 are left out.
    assert!((5..=20).contains(&quads), "{quads} rows painted");
    assert!(ui.frame(rows[199]).origin.y > 3000.0);
}

fn flat_ui() -> Ui {
    let mut config = axion_config::Config::default();
    config.glass.style = axion_config::GlassStyle::Flat;
    let mut ui = Ui::new(Theme::new(&config, false), 1.0);
    ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
    ui
}

#[test]
fn flat_mode_paints_no_glass_layers_at_all() {
    let mut ui = flat_ui();
    row(&mut ui);
    ui.layout();
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    assert!(layers.iter().all(|l| !matches!(l, Layer::Glass { .. })), "flat mode skips glass passes");
    // The bar became a card: a shadow, a fill and a one-px ring.
    let quads: Vec<&Quad> = layers
        .iter()
        .filter_map(|l| if let Layer::Content(c) = l { Some(c.quads.iter()) } else { None })
        .flatten()
        .collect();
    assert!(quads.iter().any(|q| q.softness > 0.0 && !q.knockout), "a shadow");
    assert!(quads.iter().any(|q| q.ring >= 1.0), "a border");
    assert!(quads.iter().any(|q| q.ring == 0.0 && q.softness == 0.0 && q.color[3] > 0.9), "a solid fill");
}

/// Every kind of glass surface the app uses, painted in flat mode in both schemes, at rest,
/// hovered, held and with a held knob: nothing is glass (no pass) and nothing imitates it (no
/// rim, no knocked-out or heavy shadow, no lens). `flat_violations` is also the audit the
/// `flat-audit` capture aid runs on the real windows.
#[test]
fn flat_mode_draws_no_glass_and_no_glass_lookalikes() {
    for dark in [false, true] {
        let mut config = axion_config::Config::default();
        config.glass.style = axion_config::GlassStyle::Flat;
        let mut ui = Ui::new(Theme::new(&config, dark), 2.0);
        ui.set_viewport(Vec2::new(900.0, 700.0), 2.0);
        let (_, button, _) = row(&mut ui);
        let root = ui.root();
        let cell = |w: f32, h: f32| Style {
            size: Size { width: length(w), height: length(h) },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            ..Default::default()
        };
        let mut buttons = Vec::new();
        // A text button of each tint (accent, destructive) and of each level, a player disc
        // over video (thick glass with an icon), a hover highlight (lens level) and a card
        // with a nested card on it.
        let backgrounds = [
            Background::TintedGlass(GlassLevel::Thin, Paint::Accent),
            Background::TintedGlass(GlassLevel::Thin, Paint::Fixed(axion_config::Color::rgb(0xD0362B))),
            Background::Glass(GlassLevel::Thin),
            Background::Glass(GlassLevel::Regular),
            Background::Glass(GlassLevel::Thick),
            Background::Glass(GlassLevel::Lens),
            Background::Soft(Paint::Surface, 0.6, 8.0),
        ];
        for background in backgrounds {
            let b = ui.add(
                root,
                Widget::container().with_action(ActionId(9)).with_radius(CAPSULE).with_background(background),
                cell(120.0, 40.0),
            );
            ui.add(b, Widget::icon(axion_compositor::Icon::Close, 14.0), Style::default());
            ui.add_label(b, "Import", TextStyle::Callout, Style::default());
            buttons.push(b);
        }
        let card = ui.add(
            root,
            Widget::container().with_background(Background::Glass(GlassLevel::Thick)).with_radius(18.0),
            cell(200.0, 80.0),
        );
        ui.add(
            card,
            Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(CAPSULE),
            cell(80.0, 30.0),
        );
        let seg = ui.add(root, Widget::segmented(0), Style::default());
        ui.add(seg, Widget::container(), cell(100.0, 30.0));
        ui.add(seg, Widget::container(), cell(100.0, 30.0));
        let toggle = ui.add(root, Widget::toggle(true), Style::default());
        let slider = ui.add(
            root,
            Widget::slider(0.4),
            Style { size: Size { width: length(224.0), height: auto() }, ..Default::default() },
        );
        ui.layout();

        let audit = |ui: &mut Ui, when: &str| {
            let mut layers = Vec::new();
            ui.paint(&mut layers);
            let violations = flat_violations(&layers, 2.0);
            assert!(violations.is_empty(), "flat, dark {dark}, {when}: {violations:#?}");
        };
        audit(&mut ui, "at rest");
        for target in buttons.iter().copied().chain([button, toggle, slider, seg]) {
            ui.handle(UiInput::PointerMove(ui.frame(target).center()));
            audit(&mut ui, "hovered");
            ui.handle(UiInput::PointerDown);
            audit(&mut ui, "held");
            ui.handle(UiInput::PointerMove(ui.frame(target).center() + Vec2::new(30.0, 6.0)));
            audit(&mut ui, "dragged");
            ui.handle(UiInput::PointerUp);
        }
    }
}

/// The audit does catch what it is about (so the test above means something).
#[test]
fn flat_audit_flags_glass_rims_and_knockouts() {
    let rect = Rect::new(0.0, 0.0, 40.0, 40.0);
    let mut content = Content::default();
    content.quads.push(Quad::ring(rect, 20.0, 6.0, [1.0; 4]));
    content.quads.push(Quad::card_shadow(rect, 20.0, 2.0, 10.0, [0.0, 0.0, 0.0, 0.1]));
    content.quads.push(Quad::shadow(rect, 20.0, 8.0, 60.0, [0.0, 0.0, 0.0, 0.5]));
    content.quads.push(Quad::ring(rect, 20.0, 2.0, [1.0; 4]));
    let layers = vec![
        Layer::Glass { shapes: vec![GlassShape::circle(Vec2::ZERO, 10.0)], params: Default::default() },
        Layer::Content(content),
    ];
    assert_eq!(flat_violations(&layers, 2.0).len(), 4);
}

#[test]
fn liquid_mode_still_paints_glass() {
    let mut ui = ui();
    row(&mut ui);
    ui.layout();
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    assert!(layers.iter().any(|l| matches!(l, Layer::Glass { .. })));
}

#[test]
fn flat_mode_stops_presses_stretch_and_merging() {
    let mut ui = flat_ui();
    let (_, button, _) = row(&mut ui);
    ui.layout();
    assert!(ui.press_target(button).is_none(), "no lens, no swell");
    assert_eq!(ui.theme().config().glass.squash(), 0.0);
    assert_eq!(ui.theme().config().glass.group_fillet(), 0.0);
}

#[test]
fn paint_orders_glass_before_its_content() {
    let mut ui = ui();
    row(&mut ui);
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    let kinds: Vec<&str> = layers
        .iter()
        .map(|l| match l {
            Layer::Glass { .. } => "glass",
            Layer::Content(_) => "content",
            Layer::Image(_) => "image",
        })
        .collect();
    assert_eq!(kinds, vec!["glass", "content"]);
}

/// Every icon is drawn after all the glass that could cover it: in the same stack's content
/// layer, which follows its glass, and no later glass layer reaches over it. So the glass'
/// blur, refraction and dispersion never touch an icon's pixels.
fn assert_icons_above_glass(layers: &[Layer<'_>]) {
    let mut icon_layers = 0;
    for (i, layer) in layers.iter().enumerate() {
        let Layer::Content(c) = layer else { continue };
        for icon in &c.icons {
            icon_layers += 1;
            for later in &layers[i + 1..] {
                let Layer::Glass { shapes, .. } = later else { continue };
                for shape in shapes {
                    let reach = shape.half_size * shape.stretch.max_element().max(1.0) + Vec2::splat(1.0);
                    let covers =
                        (icon.rect.center() - shape.center).abs().cmple(reach + icon.rect.size / 2.0);
                    assert!(
                        !covers.all(),
                        "glass {:?} lies over the icon {:?} drawn before it",
                        (shape.center, shape.half_size),
                        icon.rect
                    );
                }
            }
        }
    }
    assert!(icon_layers > 0, "the scene has icons");
}

#[test]
fn icons_are_drawn_above_every_glass_that_could_cover_them() {
    // A bar (glass) holding a glass button with an icon, a glass card with its own button
    // and icon (glass nested in glass), and a plain icon button, at rest and held.
    let mut ui = ui();
    let bar = ui.add(
        ui.root(),
        Widget::container().with_background(Background::Glass(GlassLevel::Regular)).with_radius(CAPSULE),
        Style {
            size: Size { width: length(300.0), height: length(56.0) },
            align_items: AlignItems::CENTER,
            gap: Size { width: length(12.0), height: length(0.0) },
            padding: taffy::Rect {
                left: length(6.0),
                right: length(6.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            ..Default::default()
        },
    );
    let button = |ui: &mut Ui, parent: NodeId, id: u32, glass: bool| {
        let mut widget = Widget::container().with_action(ActionId(id)).with_radius(CAPSULE);
        if glass {
            widget = widget.with_background(Background::Glass(GlassLevel::Thin));
        }
        let b = ui.add(
            parent,
            widget,
            Style {
                size: Size { width: length(44.0), height: length(44.0) },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        ui.add(b, Widget::icon(axion_compositor::Icon::Plus, 20.0), Style::default());
    };
    button(&mut ui, bar, 1, false);
    button(&mut ui, bar, 2, true);
    let card = ui.add(
        bar,
        Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(CAPSULE),
        Style {
            size: Size { width: length(100.0), height: length(48.0) },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
    );
    button(&mut ui, card, 3, false);
    ui.layout();
    for held in [false, true] {
        if held {
            ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
            ui.handle(UiInput::PointerDown);
            ui.handle(UiInput::PointerMove(Vec2::new(40.0, 36.0)));
            for _ in 0..30 {
                ui.animate(1.0 / 60.0);
            }
        }
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        assert_icons_above_glass(&layers);
    }
}

#[test]
fn a_held_button_stretches_its_icon_with_its_glass() {
    let mut ui = ui();
    let (_, button, _) = row(&mut ui);
    ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
    let mut style = ui.style(button);
    style.justify_content = JustifyContent::CENTER;
    style.align_items = AlignItems::CENTER;
    ui.set_style(button, style);
    ui.layout();
    ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(Vec2::new(60.0, 28.0)));
    for _ in 0..40 {
        ui.animate(1.0 / 60.0);
    }
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    assert_icons_above_glass(&layers);
    let lens = layers
        .iter()
        .filter_map(|l| if let Layer::Glass { shapes, .. } = l { shapes.last().copied() } else { None })
        .next_back()
        .expect("the lens");
    let icon = layers
        .iter()
        .filter_map(|l| if let Layer::Content(c) = l { c.icons.first().copied() } else { None })
        .next_back()
        .expect("the icon");
    // Same transform as the glass: scaled by the same amount and carried along with the
    // lens as it follows the pointer a little.
    assert!((icon.rect.center() - lens.center).length() < 0.01);
    assert!(lens.center.x > 28.5);
    assert!(icon.rect.size.x > 20.0 * 1.2, "scaled with the lens: {:?}", icon.rect.size);
    // Stretched along the pull (x) and narrower across it, like the glass.
    assert!(icon.rect.size.x / icon.rect.size.y > 1.0 + 1e-3, "{:?}", icon.rect.size);
    assert!(lens.stretch.x > 1.0 && lens.stretch.y < 1.0);
}

fn glass_and_icons(ui: &Ui) -> (Vec<GlassShape>, Vec<Rect>, usize) {
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    let mut shapes = Vec::new();
    let mut icons = Vec::new();
    let mut quads = 0;
    for layer in &layers {
        match layer {
            Layer::Glass { shapes: s, .. } => shapes.extend(s.iter().copied()),
            Layer::Content(c) => {
                icons.extend(c.icons.iter().map(|i| i.rect));
                quads += c.quads.len();
            }
            Layer::Image(_) => {}
        }
    }
    (shapes, icons, quads)
}

/// The stretch of a held button at a pointer distance: (icon size ratio x/y, glass stretch).
fn pulled(distance: f32) -> (f32, f32) {
    let mut ui = ui();
    let (_, button, _) = row(&mut ui);
    ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
    let mut style = ui.style(button);
    style.justify_content = JustifyContent::CENTER;
    style.align_items = AlignItems::CENTER;
    ui.set_style(button, style);
    ui.layout();
    ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(Vec2::new(28.0 + distance, 28.0)));
    for _ in 0..200 {
        ui.animate(1.0 / 60.0);
    }
    let (shapes, icons, _) = glass_and_icons(&ui);
    (icons[0].size.x / icons[0].size.y, shapes[1].stretch.x)
}

#[test]
fn the_drag_stretch_grows_with_distance_but_saturates_at_the_maximum() {
    let max = 1.0 + axion_config::Config::default().glass.drag_stretch_max;
    let (_, near) = pulled(5.0);
    let (_, mid) = pulled(30.0);
    let (_, far) = pulled(150.0);
    let (icon_far, huge) = pulled(1.0e6);
    assert!(near > 1.0 && near < mid && mid < far && far <= huge, "{near} {mid} {far} {huge}");
    // Resistance: the second 25 px add less than the first 25.
    assert!((mid - near) / 25.0 < (near - 1.0) / 5.0, "per-px gain falls");
    assert!((huge - max).abs() < 0.002, "asymptote {huge} vs {max}");
    // The icon is deformed by the same amount (its aspect, not just its place).
    assert!(icon_far > 1.0 + (max - 1.0) * 0.8, "{icon_far}");
}

#[test]
fn small_buttons_need_a_long_pull_to_approach_the_maximum() {
    let max = axion_config::Config::default().glass.drag_stretch_max;
    let (_, at_80) = pulled(80.0);
    let (_, at_300) = pulled(300.0);
    let (_, at_5000) = pulled(1.0e6);
    // 44 px buttons use the 24 px minimum range (a thumb's pull): 80 px is well on the way
    // (the real glass stretches up to x1.6 within a finger's travel), 300 px nearly there.
    assert!((at_80 - 1.0) > max * 0.5, "{at_80}");
    assert!((at_300 - 1.0) < max * 0.95 && at_300 > at_80, "{at_300}");
    assert!((at_5000 - 1.0) > max * 0.95, "{at_5000}");
}

/// Half extents of a glass shape's bounding box as drawn (the shader's stretch about the
/// centre along `stretch_angle`).
fn shape_half_extents(shape: &GlassShape) -> Vec2 {
    let (c, s) = (shape.stretch_angle.cos(), shape.stretch_angle.sin());
    let (a, b) = (shape.stretch.x, shape.stretch.y);
    let m00 = a * c * c + b * s * s;
    let m11 = a * s * s + b * c * c;
    let m01 = (a - b) * c * s;
    Vec2::new(
        shape.half_size.x * m00.abs() + shape.half_size.y * m01.abs(),
        shape.half_size.x * m01.abs() + shape.half_size.y * m11.abs(),
    )
}

/// Pointer pulls of the numerical checks: along x and along y, at several distances.
const PULLS: [f32; 6] = [0.0, 6.0, 25.0, 80.0, 300.0, 600.0];

#[test]
fn a_held_buttons_icon_deforms_exactly_like_its_glass() {
    for axis in [Vec2::X, Vec2::Y] {
        let mut rest: Option<(Vec2, Vec2)> = None;
        for distance in PULLS {
            let mut ui = ui();
            let (_, button, _) = row(&mut ui);
            ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
            let mut style = ui.style(button);
            style.justify_content = JustifyContent::CENTER;
            style.align_items = AlignItems::CENTER;
            ui.set_style(button, style);
            ui.layout();
            let start = Vec2::new(28.0, 28.0);
            ui.handle(UiInput::PointerMove(start));
            ui.handle(UiInput::PointerDown);
            ui.handle(UiInput::PointerMove(start + axis * distance));
            for _ in 0..240 {
                ui.animate(1.0 / 120.0);
            }
            let (shapes, icons, _) = glass_and_icons(&ui);
            let (glass, icon) = (shape_half_extents(&shapes[1]) * 2.0, icons[0]);
            // The held glass is bigger than at rest by its swell; compare against the
            // unpressed 44 px lens and 20 px icon.
            let (gw, gh) = (glass.x / 44.0, glass.y / 44.0);
            let (iw, ih) = (icon.size.x / 20.0, icon.size.y / 20.0);
            println!("{axis:?} pull {distance:>4}: glass {gw:.4} x {gh:.4}, icon {iw:.4} x {ih:.4}");
            assert!((gw - iw).abs() < 0.01 * gw, "width ratio: glass {gw} icon {iw}");
            assert!((gh - ih).abs() < 0.01 * gh, "height ratio: glass {gh} icon {ih}");
            // Where it sits inside the glass is where it sits at rest: still centred.
            assert!((icon.center() - shapes[1].center).length() < 0.01);
            if distance == 0.0 {
                rest = Some((glass, icon.size));
            } else if let Some((g0, i0)) = rest {
                // It really changes with the pull: the glass's growth is the icon's.
                assert!(glass.x != g0.x || glass.y != g0.y);
                assert!(icon.size.x != i0.x || icon.size.y != i0.y);
            }
        }
    }
}

/// A glass capsule of three icon buttons (`press_whole`, like the toolbar's nav group).
fn group(ui: &mut Ui) -> Vec<NodeId> {
    let root = ui.root();
    let group = ui.add(
        root,
        Widget::container()
            .with_background(Background::Glass(GlassLevel::Thin))
            .with_radius(CAPSULE)
            .pressed_whole(),
        Style {
            size: Size { width: length(148.0), height: length(44.0) },
            padding: taffy::Rect {
                left: length(4.0),
                right: length(4.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            gap: Size { width: length(2.0), height: length(0.0) },
            ..Default::default()
        },
    );
    (0..3)
        .map(|i| {
            let button = ui.add(
                group,
                Widget::container().with_action(ActionId(10 + i)).with_radius(CAPSULE),
                Style {
                    size: Size { width: length(44.0), height: length(44.0) },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
            );
            ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
            button
        })
        .collect()
}

#[test]
fn every_icon_of_a_pulled_glass_group_deforms_with_the_group() {
    let mut rest_icons: Vec<Rect> = Vec::new();
    let mut rest_glass = Vec2::ZERO;
    for axis in [Vec2::X, Vec2::Y] {
        for distance in PULLS {
            let mut ui = ui();
            group(&mut ui);
            ui.layout();
            let start = Vec2::new(72.0, 22.0);
            if distance == 0.0 && axis == Vec2::X {
                // The unpressed group.
                let (shapes, icons, _) = glass_and_icons(&ui);
                rest_glass = shape_half_extents(&shapes[0]) * 2.0;
                rest_icons = icons;
            }
            ui.handle(UiInput::PointerMove(start));
            ui.handle(UiInput::PointerDown);
            ui.handle(UiInput::PointerMove(start + axis * distance));
            for _ in 0..240 {
                ui.animate(1.0 / 120.0);
            }
            let (shapes, icons, _) = glass_and_icons(&ui);
            assert_eq!(shapes.len(), 1, "one glass for the whole group");
            let glass = &shapes[0];
            let g = shape_half_extents(glass) * 2.0 / rest_glass;
            assert_eq!(icons.len(), 3);
            for (rest, held) in rest_icons.iter().zip(&icons) {
                // Each icon keeps its place inside the glass, scaled by the glass's own
                // stretch about the group's centre.
                let rest_off = rest.center() - Vec2::new(74.0, 22.0);
                let want = glass.center + rest_off * g;
                let (iw, ih) = (held.size.x / rest.size.x, held.size.y / rest.size.y);
                println!(
                    "{axis:?} pull {distance:>4}: glass {:.4} x {:.4}, icon size {iw:.4} x {ih:.4}, \
                     offset err {:.3} px",
                    g.x,
                    g.y,
                    (held.center() - want).length()
                );
                assert!((iw - g.x).abs() < 0.01 * g.x && (ih - g.y).abs() < 0.01 * g.y);
                assert!((held.center() - want).length() < 0.6, "{:?} vs {want:?}", held.center());
            }
        }
    }
}

#[test]
fn glass_nested_in_a_pulled_group_is_deformed_with_it() {
    let mut ui = ui();
    let buttons = group(&mut ui);
    // A small glass pill inside the group's last button slot.
    let pill = ui.add(
        buttons[2],
        Widget::container().with_background(Background::Glass(GlassLevel::Thin)).with_radius(CAPSULE),
        Style {
            position: Position::Absolute,
            inset: taffy::Rect { left: length(4.0), top: length(10.0), right: auto(), bottom: auto() },
            size: Size { width: length(36.0), height: length(24.0) },
            ..Default::default()
        },
    );
    ui.layout();
    let at_rest = ui.frame(pill).center();
    let (rest_shapes, _, _) = glass_and_icons(&ui);
    let start = Vec2::new(72.0, 22.0);
    ui.handle(UiInput::PointerMove(start));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(start + Vec2::new(600.0, 0.0)));
    for _ in 0..240 {
        ui.animate(1.0 / 120.0);
    }
    let (shapes, _, _) = glass_and_icons(&ui);
    assert_eq!(shapes.len(), rest_shapes.len());
    let group = shapes.iter().max_by(|a, b| a.half_size.x.total_cmp(&b.half_size.x)).expect("group");
    let inner = shapes.iter().min_by(|a, b| a.half_size.x.total_cmp(&b.half_size.x)).expect("pill");
    let g = shape_half_extents(group) / (Vec2::new(148.0, 44.0) / 2.0);
    let want = group.center + (at_rest - Vec2::new(74.0, 22.0)) * g;
    assert!((inner.center - want).length() < 0.6, "{:?} vs {want:?}", inner.center);
    assert!((inner.half_size.x / 18.0 - g.x).abs() < 0.01, "{} vs {}", inner.half_size.x / 18.0, g.x);
}

/// A popover opening: its glass buttons (and glass nested in them) follow the popover's
/// animated frame exactly like its content: same scale, offset and overshoot.
#[test]
fn glass_nested_in_an_opening_popover_follows_its_visual_frame() {
    for flat in [false, true] {
        let mut config = axion_config::Config::default();
        if flat {
            config.glass.style = axion_config::GlassStyle::Flat;
        }
        let mut ui = Ui::new(Theme::new(&config, false), 1.0);
        ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
        let root = ui.root();
        let popover = ui.add(
            root,
            Widget::container().with_background(Background::Glass(GlassLevel::Regular)).with_radius(24.0),
            Style {
                position: Position::Absolute,
                inset: taffy::Rect { left: length(300.0), top: length(100.0), right: auto(), bottom: auto() },
                size: Size { width: length(200.0), height: length(160.0) },
                ..Default::default()
            },
        );
        let button = ui.add(
            popover,
            Widget::container()
                .with_background(Background::Glass(GlassLevel::Thin))
                .with_action(ActionId(77))
                .with_radius(CAPSULE),
            Style {
                position: Position::Absolute,
                inset: taffy::Rect { left: length(140.0), top: length(100.0), right: auto(), bottom: auto() },
                size: Size { width: length(44.0), height: length(44.0) },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
        ui.layout();
        let layout = ui.frame(popover);
        let inner = ui.frame(button);
        // Growing from a small drop, overshooting past the final size, settled.
        // (From just past `motion.content_reveal_from`: below it the content is hidden.)
        let steps = [(0.86, 0.85), (0.9, 0.9), (1.0, 1.0), (1.12, 1.08), (0.97, 0.98)];
        for (kx, ky) in steps {
            let size = layout.size * Vec2::new(kx, ky);
            let origin = layout.origin + Vec2::new(10.0, -6.0) * (1.0 - kx) + (layout.size - size) / 2.0;
            ui.set_visual_frame(popover, Some(Rect { origin, size }));
            let mut layers = Vec::new();
            ui.paint(&mut layers);
            // The expected rect of the button: the layout rect mapped like the content.
            let ratio = size / layout.size;
            let centre = origin + size / 2.0 + (inner.center() - layout.center()) * ratio;
            let want = Rect { origin: centre - inner.size * ratio / 2.0, size: inner.size * ratio };
            let icon = layers
                .iter()
                .filter_map(|l| if let Layer::Content(c) = l { c.icons.first().copied() } else { None })
                .next_back()
                .expect("the icon");
            assert!(
                (icon.rect.center() - want.center()).length() < 0.01,
                "flat {flat} {kx}: icon {:?} vs {want:?}",
                icon.rect
            );
            if flat {
                assert!(layers.iter().all(|l| !matches!(l, Layer::Glass { .. })));
                continue;
            }
            let thin =
                layers
                    .iter()
                    .filter_map(|l| {
                        if let Layer::Glass { shapes, .. } = l { shapes.last().copied() } else { None }
                    })
                    .next_back()
                    .expect("the button's glass");
            assert!(
                (thin.center - want.center()).length() < 0.01,
                "{kx}: glass centre {:?} vs {:?}",
                thin.center,
                want.center()
            );
            assert!((thin.half_size - want.size / 2.0).length() < 0.01, "{kx}: {:?}", thin.half_size);
            assert!((thin.center - icon.rect.center()).length() < 0.01);
        }
    }
}

#[test]
fn no_drag_stretch_in_flat_mode() {
    let mut config = axion_config::Config::default();
    config.glass.style = axion_config::GlassStyle::Flat;
    let mut ui = Ui::new(Theme::new(&config, false), 1.0);
    ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
    let (_, button, _) = row(&mut ui);
    ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
    ui.layout();
    ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(Vec2::new(280.0, 28.0)));
    for _ in 0..120 {
        ui.animate(1.0 / 60.0);
    }
    let (shapes, _, _) = glass_and_icons(&ui);
    assert!(shapes.iter().all(|s| (s.stretch.x - 1.0).abs() < 1e-5), "{:?}", shapes);
}

#[test]
fn a_switch_with_an_action_has_no_highlight_plate() {
    let mut ui = ui();
    let (_, parent, _) = row(&mut ui);
    let toggle = ui.add(parent, Widget::toggle(true).with_action(ActionId(7)), Style::default());
    ui.layout();
    let rest = glass_and_icons(&ui).2;
    let c = ui.frame(toggle).center();
    ui.handle(UiInput::PointerMove(c));
    assert_eq!(glass_and_icons(&ui).2, rest, "hover adds no fill");
    ui.handle(UiInput::PointerDown);
    assert!(glass_and_icons(&ui).2 <= rest, "pressed adds no fill");
}

#[test]
fn a_pressed_button_is_a_lens_carrying_its_icon() {
    let mut ui = ui();
    let (_, button, _) = row(&mut ui);
    ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
    let mut style = ui.style(button);
    style.justify_content = JustifyContent::CENTER;
    style.align_items = AlignItems::CENTER;
    ui.set_style(button, style);
    ui.layout();
    let (rest_shapes, rest_icons, _) = glass_and_icons(&ui);
    assert_eq!(rest_shapes.len(), 1);
    ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(Vec2::new(48.0, 28.0)));
    for _ in 0..60 {
        ui.animate(1.0 / 60.0);
    }
    let (shapes, icons, quads) = glass_and_icons(&ui);
    // The bar's glass and the button's lens, in one pass, so they flow together.
    assert_eq!(shapes.len(), 2);
    let lens = shapes[1];
    assert!(lens.half_size.x > 22.0 * 1.3, "it swells");
    assert!(lens.center.x > 28.5, "it follows the pointer");
    assert!(lens.glow > 0.0, "it is lighter");
    // No plain highlight: the lens is the feedback.
    assert_eq!(quads, 0);
    // The icon grows and stretches with the glass and moves with it.
    let (rest, held) = (rest_icons[0], icons[0]);
    assert!((rest.center() - Vec2::splat(28.0)).length() < 1.0);
    assert!((held.center() - lens.center).length() < 0.01, "rides: {:?}", held.center());
    assert!(held.size.x > rest.size.x * 1.3);
    // Released, it springs back into the bar.
    ui.handle(UiInput::PointerUp);
    for _ in 0..120 {
        ui.animate(1.0 / 60.0);
    }
    assert_eq!(glass_and_icons(&ui).0.len(), 1);
}

#[test]
fn glass_pressed_whole_is_one_lens_carrying_all_its_buttons() {
    let mut ui = ui();
    // A capsule of three buttons (the toolbar's nav group), one element.
    let capsule = ui.add(
        ui.root(),
        Widget::container()
            .with_background(Background::Glass(GlassLevel::Thin))
            .with_radius(CAPSULE)
            .pressed_whole(),
        Style {
            size: Size { width: length(140.0), height: length(44.0) },
            padding: taffy::Rect {
                left: length(4.0),
                right: length(4.0),
                top: length(0.0),
                bottom: length(0.0),
            },
            ..Default::default()
        },
    );
    for id in 1..=3 {
        let button = ui.add(
            capsule,
            Widget::container().with_action(ActionId(id)).with_radius(CAPSULE),
            Style {
                size: Size { width: length(44.0), height: length(44.0) },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
        );
        ui.add(button, Widget::icon(axion_compositor::Icon::Back, 20.0), Style::default());
    }
    ui.layout();
    let (_, rest_icons, _) = glass_and_icons(&ui);
    ui.handle(UiInput::PointerMove(Vec2::new(26.0, 22.0)));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(Vec2::new(46.0, 22.0)));
    for _ in 0..60 {
        ui.animate(1.0 / 60.0);
    }
    let (shapes, icons, quads) = glass_and_icons(&ui);
    // One shape: the whole capsule is the lens, no lens of the button inside it.
    assert_eq!(shapes.len(), 1);
    let lens = shapes[0];
    assert!(lens.half_size.x > 70.0, "it swells");
    assert!(lens.center.x > 70.5, "it follows the pointer");
    assert!(lens.glow > 0.0, "it is lighter");
    assert_eq!(quads, 0, "no plain highlight on the pressed button");
    // Every icon keeps its place inside the glass: scaled about the capsule's centre with
    // the glass and moving with it.
    for (rest, held) in rest_icons.iter().zip(&icons) {
        let expected = lens.center.x + (rest.center().x - 70.0) * (lens.half_size.x / 70.0);
        assert!((held.center().x - expected).abs() < 3.0, "{rest:?} → {held:?}");
        assert!((held.center().y - rest.center().y).abs() < 0.5);
    }
    ui.handle(UiInput::PointerUp);
    for _ in 0..120 {
        ui.animate(1.0 / 60.0);
    }
    let (shapes, icons, _) = glass_and_icons(&ui);
    assert!((shapes[0].half_size.x - 70.0).abs() < 0.5);
    assert!((icons[0].center() - rest_icons[0].center()).length() < 0.5);
}

#[test]
fn joining_glass_is_neither_hit_nor_a_surface() {
    let mut ui = ui();
    let (bar, _, _) = row(&mut ui);
    let join = ui.add(
        ui.root(),
        Widget::container().with_background(Background::Glass(GlassLevel::Thin)).as_bridge(),
        Style {
            position: Position::Absolute,
            size: Size { width: length(100.0), height: length(100.0) },
            ..Default::default()
        },
    );
    ui.layout();
    let p = Vec2::new(200.0, 28.0);
    assert_ne!(ui.hit(Vec2::new(50.0, 80.0)), Some(join));
    assert_eq!(ui.glass_at(ui.root(), p, &[]).map(|g| g.0), Some(ui.frame(bar)));
    assert!(ui.glass_at(ui.root(), Vec2::new(50.0, 80.0), &[]).is_none());
}

/// A segmented control with three 100 x 30 segments at the top left.
fn segmented_three(ui: &mut Ui, selected: usize) -> (NodeId, Vec<NodeId>) {
    let root = ui.root();
    let seg = ui.add(
        root,
        Widget::segmented(selected),
        Style { flex_direction: FlexDirection::Row, ..Default::default() },
    );
    let cell = || Style { size: Size { width: length(100.0), height: length(30.0) }, ..Default::default() };
    let cells = (0..3).map(|_| ui.add(seg, Widget::container(), cell())).collect();
    ui.layout();
    (seg, cells)
}

/// A plain click (press and release, no movement) on a segment makes the pill travel there
/// on a spring: it starts where it was, is in between a few frames later and settles.
#[test]
fn a_click_on_a_segment_animates_the_pill() {
    let mut ui = ui();
    let (seg, cells) = segmented_three(&mut ui, 0);
    ui.handle(UiInput::PointerMove(ui.frame(cells[2]).center()));
    ui.handle(UiInput::PointerDown);
    let (_, events) = ui.handle(UiInput::PointerUp);
    assert_eq!(events, vec![UiEvent::ValueChanged { node: seg, value: 2.0 }]);
    let pos = |ui: &Ui| ui.knobs.get(&seg).map(|k| k.pos.value);
    assert_eq!(pos(&ui), Some(0.0), "the knob starts at the old segment");
    let mut seen = Vec::new();
    for _ in 0..8 {
        ui.animate(1.0 / 120.0);
        seen.push(pos(&ui).expect("still animating"));
    }
    assert!(seen.windows(2).all(|w| w[1] > w[0]), "moving right every frame: {seen:?}");
    assert!(seen[7] > 0.05 && seen[7] < 0.95, "in between after 8 frames: {seen:?}");
    for _ in 0..240 {
        ui.animate(1.0 / 120.0);
    }
    assert!(!ui.knobs.contains_key(&seg), "settled: the knob is gone");
    assert_eq!(ui.segment_pos(seg, 2), 1.0);
}

/// Settings rebuilds its page after every change: the rebuilt control takes the moving knob
/// over, so the pill still travels instead of jumping.
#[test]
fn a_rebuilt_segmented_control_continues_the_pills_motion() {
    let mut ui = ui();
    let root = ui.root();
    let page = ui.add(root, Widget::container(), Style::default());
    let row_style = || Style { flex_direction: FlexDirection::Row, ..Default::default() };
    let cell = || Style { size: Size { width: length(100.0), height: length(30.0) }, ..Default::default() };
    let seg = ui.add(page, Widget::segmented(0), row_style());
    let cells: Vec<NodeId> = (0..3).map(|_| ui.add(seg, Widget::container(), cell())).collect();
    ui.layout();
    ui.handle(UiInput::PointerMove(ui.frame(cells[2]).center()));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerUp);
    for _ in 0..6 {
        ui.animate(1.0 / 120.0);
    }
    let before = ui.knobs.get(&seg).expect("moving").pos.value;
    assert!(before > 0.0 && before < 0.9);
    // The page is rebuilt with the new selection.
    ui.clear_children(page);
    let seg2 = ui.add(page, Widget::segmented(2), row_style());
    for _ in 0..3 {
        ui.add(seg2, Widget::container(), cell());
    }
    ui.layout();
    let adopted = ui.knobs.get(&seg2).expect("the rebuilt control took the knob over");
    assert!((adopted.pos.value - before).abs() < 1e-6, "continues from where it was");
    assert_eq!(adopted.pos.target, 1.0);
    ui.animate(1.0 / 120.0);
    let after = ui.knobs.get(&seg2).expect("still moving").pos.value;
    assert!(after > before && after < 1.0, "{before} -> {after}");
    assert!(ui.retired_knobs.is_empty());
}

/// A click on a slider's track makes the knob spring to that place (the value is set at
/// once); dragging keeps it under the pointer.
#[test]
fn a_click_on_a_slider_track_animates_the_knob() {
    let mut ui = ui();
    let root = ui.root();
    let slider = ui.add(
        root,
        Widget::slider(0.0),
        Style { size: Size { width: length(200.0), height: length(24.0) }, ..Default::default() },
    );
    ui.layout();
    let frame = ui.frame(slider);
    let at = |x: f32| Vec2::new(frame.origin.x + x, frame.center().y);
    ui.handle(UiInput::PointerMove(at(188.0)));
    let (_, events) = ui.handle(UiInput::PointerDown);
    assert!(matches!(events[..], [UiEvent::ValueChanged { value, .. }] if value > 0.9));
    ui.handle(UiInput::PointerUp);
    assert_eq!(ui.knobs.get(&slider).map(|k| k.pos.value), Some(0.0), "starts at the old value");
    let mut seen = Vec::new();
    for _ in 0..6 {
        ui.animate(1.0 / 120.0);
        seen.push(ui.knobs.get(&slider).expect("moving").pos.value);
    }
    assert!(seen.windows(2).all(|w| w[1] > w[0]) && seen[5] < 0.9, "{seen:?}");
    for _ in 0..240 {
        ui.animate(1.0 / 120.0);
    }
    assert!(!ui.knobs.contains_key(&slider), "settled");
    // Dragging: the knob is where the pointer is, at once.
    ui.handle(UiInput::PointerMove(at(100.0)));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(at(40.0)));
    let value = ui.slider_value(slider).expect("slider");
    assert_eq!(ui.knobs.get(&slider).map(|k| k.pos.value), Some(value));
}

/// A tap that is over within one frame (touchpad tap) still shows the press swell for
/// `motion.tap_hold` before it springs back.
#[test]
fn a_tap_shows_its_press_swell_before_springing_back() {
    let mut ui = ui();
    let (_, button, _) = row(&mut ui);
    ui.layout();
    ui.handle(UiInput::PointerMove(Vec2::new(28.0, 28.0)));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerUp);
    let size = |ui: &Ui| ui.press_scale.get(&button).map(|p| p.scale.value);
    for _ in 0..4 {
        ui.animate(1.0 / 120.0);
    }
    assert!(size(&ui).is_some_and(|s| s > 1.0), "still swelling after 33 ms: {:?}", size(&ui));
    for _ in 0..240 {
        ui.animate(1.0 / 120.0);
    }
    assert!(size(&ui).is_none(), "sprung back and settled");
}

// ---- glass sheets under popups ----

/// A glass sheet (with a glass button on it) and a popup glass over it, plus a toast of glass.
struct SheetScene {
    ui: Ui,
    sheet: NodeId,
    menu: NodeId,
}

fn sheet_scene(config: &axion_config::Config) -> SheetScene {
    let mut ui = Ui::new(Theme::new(config, false), 1.0);
    ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
    let root = ui.root();
    let abs = |x: f32, y: f32, w: f32, h: f32| Style {
        position: Position::Absolute,
        inset: taffy::Rect { left: length(x), right: auto(), top: length(y), bottom: auto() },
        size: Size { width: length(w), height: length(h) },
        ..Default::default()
    };
    let plane = ui.add(root, Widget::container(), abs(0.0, 0.0, 800.0, 600.0));
    let sheet = ui.add(
        plane,
        Widget::container()
            .with_background(Background::Glass(GlassLevel::Thick))
            .with_popup_cover()
            .with_radius(20.0),
        abs(100.0, 100.0, 500.0, 400.0),
    );
    ui.add(
        sheet,
        Widget::container()
            .with_background(Background::Glass(GlassLevel::Thin))
            .with_action(ActionId(1))
            .with_radius(CAPSULE),
        abs(20.0, 20.0, 80.0, 30.0),
    );
    let overlay = ui.add(root, Widget::container(), abs(0.0, 0.0, 800.0, 600.0));
    let menu = ui.add(
        overlay,
        Widget::container()
            .with_background(Background::Glass(GlassLevel::Regular))
            .as_popup()
            .with_radius(14.0),
        abs(300.0, 200.0, 200.0, 150.0),
    );
    // A toast: glass over the sheet that is no popup.
    ui.add(
        overlay,
        Widget::container().with_background(Background::Glass(GlassLevel::Regular)).with_radius(14.0),
        abs(300.0, 520.0, 200.0, 40.0),
    );
    ui.set_visible(menu, false);
    ui.layout();
    SheetScene { ui, sheet, menu }
}

fn solid_config() -> axion_config::Config {
    let mut config = axion_config::Config::default();
    config.glass.sheet_under_popup = axion_config::SheetUnderPopup::Solid;
    config
}

fn settle_covers(ui: &mut Ui) {
    for _ in 0..120 {
        ui.animate(1.0 / 60.0);
    }
}

fn glass_count(ui: &Ui) -> usize {
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    layers.iter().map(|l| if let Layer::Glass { shapes, .. } = l { shapes.len() } else { 0 }).sum()
}

#[test]
fn an_open_popup_turns_the_sheet_under_it_solid_and_closing_it_brings_the_glass_back() {
    let mut scene = sheet_scene(&solid_config());
    // Sheet, its button, and the toast: three live glass shapes.
    settle_covers(&mut scene.ui);
    assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0, "a toast is no popup");
    assert_eq!(glass_count(&scene.ui), 3);
    scene.ui.set_visible(scene.menu, true);
    scene.ui.set_popup(scene.menu, Popup::Open);
    scene.ui.layout();
    scene.ui.animate(1.0 / 60.0);
    let first = scene.ui.sheet_cover(scene.sheet);
    assert!(first > 0.0 && first < 1.0, "it starts turning: {first}");
    settle_covers(&mut scene.ui);
    assert!(scene.ui.sheet_cover(scene.sheet) > 0.99);
    // Only the popup and the toast are glass now; the sheet and its button are cards.
    assert_eq!(glass_count(&scene.ui), 2);
    // Closing: the sheet turns back while the popup is still shown.
    scene.ui.set_popup(scene.menu, Popup::Closing);
    scene.ui.animate(1.0 / 60.0);
    assert!(scene.ui.sheet_cover(scene.sheet) < 0.999);
    settle_covers(&mut scene.ui);
    assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0);
    assert_eq!(glass_count(&scene.ui), 4, "sheet, button, the (closing) popup and the toast");
    assert!(!scene.ui.covers_moving());
}

#[test]
fn halfway_the_sheet_is_glass_and_card_at_once_without_a_jump() {
    let mut scene = sheet_scene(&solid_config());
    scene.ui.set_visible(scene.menu, true);
    scene.ui.layout();
    let cards = |ui: &Ui| {
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        layers
            .iter()
            .filter_map(|l| if let Layer::Content(c) = l { Some(c.quads.iter()) } else { None })
            .flatten()
            .map(|q| q.color[3])
            .fold(0.0_f32, f32::max)
    };
    let before = cards(&scene.ui);
    let mut last = before;
    for _ in 0..40 {
        scene.ui.animate(1.0 / 120.0);
        let now = cards(&scene.ui);
        assert!((now - last).abs() < 0.2, "the card comes in smoothly: {last} -> {now}");
        last = now;
    }
    assert!(last > before, "a card is there now");
}

#[test]
fn keep_flat_and_a_popup_that_is_not_over_the_sheet_change_nothing() {
    let mut keep = axion_config::Config::default();
    keep.glass.sheet_under_popup = axion_config::SheetUnderPopup::Keep;
    let mut scene = sheet_scene(&keep);
    scene.ui.set_visible(scene.menu, true);
    scene.ui.layout();
    settle_covers(&mut scene.ui);
    assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0);
    assert_eq!(glass_count(&scene.ui), 4);

    let mut scene = sheet_scene(&solid_config());
    scene.ui.set_visible(scene.menu, true);
    // A menu far from the sheet (and not over it).
    scene.ui.set_style(
        scene.menu,
        Style {
            position: Position::Absolute,
            inset: taffy::Rect { left: length(650.0), right: auto(), top: length(10.0), bottom: auto() },
            size: Size { width: length(100.0), height: length(60.0) },
            ..Default::default()
        },
    );
    scene.ui.layout();
    settle_covers(&mut scene.ui);
    assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0);

    let mut flat = axion_config::Config::default();
    flat.glass.style = axion_config::GlassStyle::Flat;
    let mut scene = sheet_scene(&flat);
    scene.ui.set_visible(scene.menu, true);
    scene.ui.layout();
    settle_covers(&mut scene.ui);
    assert_eq!(glass_count(&scene.ui), 0, "flat mode has no glass, covered or not");
}

#[test]
fn dim_keeps_the_glass_and_puts_a_veil_over_it() {
    let mut dim = axion_config::Config::default();
    dim.glass.sheet_under_popup = axion_config::SheetUnderPopup::Dim;
    let mut scene = sheet_scene(&dim);
    scene.ui.set_visible(scene.menu, true);
    scene.ui.layout();
    settle_covers(&mut scene.ui);
    assert_eq!(glass_count(&scene.ui), 4, "the sheet stays glass");
    let mut layers = Vec::new();
    scene.ui.paint(&mut layers);
    let veil = layers.iter().any(|l| {
        matches!(l, Layer::Content(c) if c.quads.iter().any(|q| q.color[..3] == [0.0, 0.0, 0.0] && q.color[3] > 0.2))
    });
    assert!(veil, "a veil lies over the sheet");
}

#[test]
fn reduce_motion_turns_the_sheet_at_once_and_a_hidden_sheet_forgets_it() {
    let mut config = solid_config();
    config.glass.reduce_motion = true;
    let mut scene = sheet_scene(&config);
    scene.ui.set_visible(scene.menu, true);
    scene.ui.layout();
    scene.ui.animate(1.0 / 60.0);
    assert_eq!(scene.ui.sheet_cover(scene.sheet), 1.0);
    scene.ui.set_visible(scene.sheet, false);
    scene.ui.animate(1.0 / 60.0);
    assert_eq!(scene.ui.sheet_cover(scene.sheet), 0.0, "closed sheets reopen as glass");
}

/// A glass button with a backing card at (100, 100), 120 x 48.
fn backed_button(ui: &mut Ui) -> NodeId {
    let node = ui.add(
        ui.root(),
        Widget::container()
            .with_background(Background::Glass(GlassLevel::Regular))
            .with_backing(Backing::Card { paint: Paint::Surface, opacity: 0.8 })
            .with_action(ActionId(3))
            .with_radius(CAPSULE),
        Style {
            position: Position::Absolute,
            inset: taffy::Rect { left: length(100.0), top: length(100.0), right: auto(), bottom: auto() },
            size: Size { width: length(120.0), height: length(48.0) },
            ..Default::default()
        },
    );
    ui.layout();
    node
}

fn backing_quads(layers: &[Layer<'_>]) -> Vec<Rect> {
    layers
        .iter()
        .filter_map(|l| match l {
            Layer::Content(c) => Some(c.quads.iter().filter(|q| q.backing).map(|q| q.rect)),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn a_backing_plate_moves_with_its_glass_when_pressed_and_dragged() {
    let mut ui = ui();
    backed_button(&mut ui);
    let at_rest = {
        let mut layers = Vec::new();
        ui.paint(&mut layers);
        assert!(backing_violations(&layers, 1.0).is_empty());
        backing_quads(&layers)
    };
    assert_eq!(at_rest.len(), 1, "the plate is painted with the glass");
    ui.handle(UiInput::PointerMove(Vec2::new(160.0, 124.0)));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(Vec2::new(160.0 + 90.0, 124.0 + 30.0)));
    for _ in 0..90 {
        ui.animate(1.0 / 60.0);
    }
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    let (shapes, _, _) = glass_and_icons(&ui);
    let plates = backing_quads(&layers);
    assert_eq!(plates.len(), 1);
    // The glass has swollen and been pulled toward the pointer; the plate did the same.
    let glass = &shapes[0];
    assert!((plates[0].center() - glass.center).length() < 1.0, "{:?} vs {:?}", plates[0], glass.center);
    assert!(plates[0].size.x > at_rest[0].size.x, "the plate swells with the glass");
    assert!((glass.center - Vec2::new(160.0, 124.0)).length() > 1.0, "the glass followed the pointer");
    let bad = backing_violations(&layers, 1.0);
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn backing_violations_finds_a_plate_left_behind() {
    use axion_compositor::Content;
    let glass = GlassShape::rounded_rect(Vec2::new(300.0, 200.0), Vec2::new(60.0, 24.0), 24.0);
    let mut content = Content::default();
    // The plate stayed where the glass was before it moved 120 px.
    content.quads.push(
        Quad::fill(Rect { origin: Vec2::new(120.0, 176.0), size: Vec2::new(120.0, 48.0) }, 24.0, [1.0; 4])
            .as_backing(),
    );
    let layers =
        vec![Layer::Glass { shapes: vec![glass], params: Default::default() }, Layer::Content(content)];
    assert_eq!(backing_violations(&layers, 1.0).len(), 1);
}

#[test]
fn merge_violations_finds_a_group_split_over_passes() {
    let group = Some(axion_compositor::MergeGroup { id: 4, fillet: 10.0 });
    let shape = |x: f32| GlassShape { group, ..GlassShape::circle(Vec2::new(x, 50.0), 20.0) };
    let glass = |shapes: Vec<GlassShape>| Layer::Glass { shapes, params: Default::default() };
    let together = vec![glass(vec![shape(10.0), shape(60.0)])];
    assert!(merge_violations(&together).is_empty());
    let split = vec![glass(vec![shape(10.0)]), glass(vec![shape(60.0)])];
    assert_eq!(merge_violations(&split).len(), 1);
}

#[test]
fn plain_neighbours_carry_no_group_and_declared_ones_the_configs_fillet() {
    let mut ui = ui();
    let a = backed_button(&mut ui);
    let (shapes, _, _) = glass_and_icons(&ui);
    assert!(shapes.iter().all(|s| s.group.is_none()));
    let group = ui.new_merge_group(Fillet::Group);
    ui.set_merge_group(a, Some(group));
    let (shapes, _, _) = glass_and_icons(&ui);
    let fillet = ui.theme().config().glass.group_fillet();
    assert_eq!(shapes[0].group.map(|g| (g.id, g.fillet)), Some((group.id, fillet)));
}

/// A glass button at (100, 100), `w` x 40, with an action.
fn glass_button(ui: &mut Ui, w: f32, in_place: bool) -> NodeId {
    let mut widget = Widget::container()
        .with_background(Background::Glass(GlassLevel::Regular))
        .with_action(ActionId(5))
        .with_radius(CAPSULE);
    if in_place {
        widget = widget.pressing_in_place();
    }
    let node = ui.add(
        ui.root(),
        widget,
        Style {
            position: Position::Absolute,
            inset: taffy::Rect { left: length(100.0), top: length(100.0), right: auto(), bottom: auto() },
            size: Size { width: length(w), height: length(40.0) },
            ..Default::default()
        },
    );
    ui.layout();
    node
}

#[test]
fn a_round_button_grows_on_hover_and_swells_on_press_without_overshooting_on_the_way_in() {
    let feel = axion_config::Config::default().motion.feel;
    let mut ui = ui();
    glass_button(&mut ui, 40.0, false);
    ui.handle(UiInput::PointerMove(Vec2::new(120.0, 120.0)));
    for _ in 0..60 {
        ui.animate(1.0 / 120.0);
    }
    let hover = glass_and_icons(&ui).0[0].half_size.x / 20.0;
    assert!((hover - feel.hover_scale).abs() < 0.02, "hover {hover}");
    let glow = glass_and_icons(&ui).0[0].glow;
    assert!(glow > 0.0, "the glass brightens on hover");
    ui.handle(UiInput::PointerDown);
    let mut peak: f32 = 0.0;
    let mut at_down = 0.0;
    // The kit's `PRESS_DOWN` lasts `press_down.duration`: the swell has arrived by then.
    let down_frame = (feel.press_down.duration * 120.0).ceil() as usize;
    for i in 1..=120 {
        ui.animate(1.0 / 120.0);
        let scale = glass_and_icons(&ui).0[0].half_size.x / 20.0;
        peak = peak.max(scale);
        if i == down_frame {
            at_down = scale;
        }
    }
    // x1.38 within the press-down time, never past it (no bounce on the way in).
    assert!(peak <= feel.press_round_scale + 0.005, "overshoot: {peak}");
    assert!(at_down > 1.0 + (feel.press_round_scale - 1.0) * 0.9, "{at_down}");
    ui.handle(UiInput::PointerUp);
    for _ in 0..120 {
        ui.animate(1.0 / 120.0);
    }
    let _ = ui.handle(UiInput::PointerMove(Vec2::new(600.0, 500.0)));
    for _ in 0..120 {
        ui.animate(1.0 / 120.0);
    }
    let rest = glass_and_icons(&ui).0[0].half_size.x / 20.0;
    assert!((rest - 1.0).abs() < 0.01, "back to rest: {rest}");
}

#[test]
fn a_long_pill_pressed_in_place_grows_but_neither_follows_nor_stretches() {
    let mut ui = ui();
    glass_button(&mut ui, 300.0, true);
    ui.handle(UiInput::PointerMove(Vec2::new(250.0, 120.0)));
    ui.handle(UiInput::PointerDown);
    ui.handle(UiInput::PointerMove(Vec2::new(250.0 + 90.0, 120.0 + 40.0)));
    for _ in 0..240 {
        ui.animate(1.0 / 120.0);
    }
    let shape = glass_and_icons(&ui).0[0];
    assert!((shape.center - Vec2::new(250.0, 120.0)).length() < 0.01, "stays put: {:?}", shape.center);
    assert_eq!(shape.stretch, Vec2::ONE, "no stretch");
    let grown = shape.half_size.x / 150.0;
    assert!(grown > 1.04 && grown <= axion_config::Config::default().motion.feel.press_pill_scale + 0.005);
}

/// Whether the glass button's layer is painted in the dark scheme.
fn button_is_dark(theme_dark: bool, adapt: bool, backdrop: Option<f32>) -> bool {
    let mut config = axion_config::Config::default();
    config.glass.adapt_to_content = adapt;
    let mut ui = Ui::new(Theme::new(&config, theme_dark), 1.0);
    ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
    glass_button(&mut ui, 40.0, false);
    let grid = backdrop.map(|v| vec![v; 32 * 32]);
    ui.set_backdrop(grid.as_deref());
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    layers
        .iter()
        .find_map(|l| if let Layer::Glass { params, .. } = l { Some(params.dark) } else { None })
        .expect("a glass layer")
}

#[test]
fn small_glass_paints_its_labels_in_the_scheme_of_the_face_it_shows() {
    // Dark content under a light chrome: the glass shows its dark face, so its labels and
    // icons are painted dark-scheme (light); the other way round likewise.
    assert!(button_is_dark(false, true, Some(0.05)));
    assert!(!button_is_dark(false, true, Some(0.9)));
    assert!(!button_is_dark(true, true, Some(0.9)));
    assert!(button_is_dark(true, true, Some(0.05)));
    // Without a measurement, or when adapting is off, the scheme is the theme's.
    for dark in [false, true] {
        assert_eq!(button_is_dark(dark, true, None), dark);
        assert_eq!(button_is_dark(dark, false, Some(0.05)), dark);
        assert_eq!(button_is_dark(dark, false, Some(0.9)), dark);
    }
}

#[test]
fn a_new_measurement_asks_for_a_repaint_only_when_it_differs() {
    let mut ui = ui();
    let flat = vec![0.5; 32 * 32];
    assert!(ui.set_backdrop(Some(&flat)));
    assert!(!ui.set_backdrop(Some(&flat)));
    let mut nearly = flat.clone();
    nearly[0] += 0.001;
    assert!(!ui.set_backdrop(Some(&nearly)), "below one 8-bit step");
    nearly[0] += 0.2;
    assert!(ui.set_backdrop(Some(&nearly)));
    assert!(ui.set_backdrop(None));
}

/// The blend of every content layer that holds an icon, in drawing order.
fn icon_blends(
    mut config: axion_config::Config,
    dark: bool,
    tweak: impl Fn(&mut axion_config::Config),
) -> Vec<Blend> {
    tweak(&mut config);
    let mut ui = Ui::new(Theme::new(&config, dark), 1.0);
    ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
    let button = glass_button(&mut ui, 60.0, false);
    ui.add(button, Widget::icon(axion_compositor::Icon::Plus, 20.0), Style::default());
    ui.layout();
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    layers
        .iter()
        .filter_map(|l| if let Layer::Content(c) = l { Some(c) } else { None })
        .filter(|c| !c.icons.is_empty())
        .map(|c| c.blend)
        .collect()
}

#[test]
fn icons_on_glass_blend_with_it_in_the_ink_of_their_scheme() {
    let config = axion_config::Config::default;
    assert_eq!(icon_blends(config(), false, |_| {}), [Blend::PlusDarker], "dark ink multiplies");
    assert_eq!(icon_blends(config(), true, |_| {}), [Blend::PlusLighter], "light ink adds");
    // Off: the ordinary blend. Flat mode has no glass to blend with.
    assert_eq!(icon_blends(config(), false, |c| c.glass.vibrancy = false), [Blend::Normal]);
    assert_eq!(
        icon_blends(config(), true, |c| c.glass.style = axion_config::GlassStyle::Flat),
        [Blend::Normal]
    );
}

#[test]
fn a_label_off_glass_is_painted_normally() {
    let mut ui = ui();
    let root = ui.root();
    ui.add_label(root, "plain", TextStyle::Body, Style::default());
    ui.layout();
    let mut layers = Vec::new();
    ui.paint(&mut layers);
    assert!(layers.iter().all(|l| !matches!(l, Layer::Content(c) if c.blend != Blend::Normal)));
}

#[test]
fn a_face_does_not_flicker_while_the_backdrop_hovers_around_the_flip_point() {
    let faces = |hysteresis: f32, lumas: &[f32]| -> Vec<bool> {
        let mut config = axion_config::Config::default();
        config.glass.face_hysteresis = hysteresis;
        let mut ui = Ui::new(Theme::new(&config, false), 1.0);
        ui.set_viewport(Vec2::new(800.0, 600.0), 1.0);
        glass_button(&mut ui, 40.0, false);
        lumas
            .iter()
            .map(|&luma| {
                ui.set_backdrop(Some(&vec![luma; 32 * 32]));
                let mut layers = Vec::new();
                ui.paint(&mut layers);
                layers
                    .iter()
                    .find_map(|l| if let Layer::Glass { params, .. } = l { Some(params.dark) } else { None })
                    .expect("a glass layer")
            })
            .collect()
    };
    // Video hovering either side of the flip point (0.36).
    let video = [0.33, 0.39, 0.33, 0.39, 0.34, 0.38];
    let without = faces(0.0, &video);
    assert!(without.windows(2).any(|w| w[0] != w[1]), "flickers without hysteresis: {without:?}");
    let with = faces(axion_config::Config::default().glass.face_hysteresis, &video);
    assert!(with.windows(2).all(|w| w[0] == w[1]), "steady with it: {with:?}");
    // A real change of content still flips it, both ways.
    let flips = faces(axion_config::Config::default().glass.face_hysteresis, &[0.05, 0.9, 0.05]);
    assert_eq!(flips, [true, false, true]);
}

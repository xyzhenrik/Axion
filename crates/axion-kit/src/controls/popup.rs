//! Pop-up button (spec §3.1, §3.6): shows the chosen option; a press opens a menu of all
//! options with the chosen one checked and lying exactly over the button, like macOS.
//!
//! ```ignore
//! // In a form (the button is as wide as its widest option).
//! ui.popup("engine", &mut state.engine, &["Google", "DuckDuckGo", "Kagi"]);
//!
//! // In the toolbar: a glass capsule; the menu grows out of it, below.
//! ui.popup("zoom", &mut state.zoom, &["75 %", "100 %", "125 %"]).toolbar();
//! ```
//!
//! Like macOS: the menu opens on press, so press–drag–release picks an option in one go; a
//! click leaves it open. With keyboard focus, Space, Return, Up or Down open it, and typing
//! picks the first option starting with what was typed without opening it (type-select).
//! `.size(ControlSize::Small)` and the other sizes work as for buttons.

use axion_icons::{Icon, Weight};
use taffy::{Dimension, LengthPercentage};

use crate::controls::common::{glass_feedback, interaction, shine};
use crate::controls::menu::{MenuPlacement, MenuSpec, run_menu};
use crate::controls::segmented::{inside, named};
use crate::draw::Level;
use crate::key::IntoKey;
use crate::node::{Corner, Ink, NodeId, PaintOp, Role, Sense, Shine, TextAlign};
use crate::response::{Builder, Label, Response, Widget};
use crate::rgba;
use crate::theme::{ColorRole, ControlSize, TextRole};
use crate::ui::Ui;

// Slots of the button's state.
const OPEN: usize = 0;
/// Opened from the keyboard: focus comes back to the button when the menu closes.
const BY_KEYBOARD: usize = 1;
const TS_LEN: usize = 2;
const TS_TIME: usize = 3;

/// A pop-up button bound to the index of the chosen option (see the module docs).
pub struct Popup<'a> {
    value: &'a mut usize,
    options: &'a [&'a str],
    /// iOS rows: the value as grey text in this role with a grey chevron, no button.
    plain: Option<TextRole>,
}

impl<M> Ui<M> {
    /// A pop-up button: `value` is the chosen entry of `options`. Form style; `.toolbar()` for
    /// the toolbar.
    pub fn popup<'a>(
        &mut self,
        key: impl IntoKey,
        value: &'a mut usize,
        options: &'a [&'a str],
    ) -> Builder<'_, M, Popup<'a>> {
        let node = self.add_node(&key);
        self.node_mut(node).role = Role::Button;
        self.node_mut(node).sense |= Sense::CLICK | Sense::FOCUS;
        Builder::new(self, node, Popup { value, options, plain: None }).size(ControlSize::Medium)
    }
}

impl<M> Builder<'_, M, Popup<'_>> {
    /// The toolbar look: a glass capsule as tall as the toolbar's button groups.
    pub fn toolbar(mut self) -> Self {
        let height = self.ui().theme().layout.capsule_height;
        self.glass(Level::CHROME).bounce().capsule().height(height)
    }

    /// The iOS row look: no button, the chosen option as grey `role` text and a grey up-down
    /// chevron (the menu still opens over it).
    pub fn plain(mut self, role: TextRole) -> Self {
        self.widget_mut().plain = Some(role);
        self
    }
}

/// Case-insensitive: does `text` start with `prefix`?
fn starts_with(text: &str, prefix: &str) -> bool {
    let mut chars = text.chars().flat_map(char::to_lowercase);
    prefix.chars().flat_map(char::to_lowercase).all(|p| chars.next() == Some(p))
}

impl<M> Widget<M> for Popup<'_> {
    fn finish(&mut self, ui: &mut Ui<M>, node: NodeId, response: &mut Response) {
        let count = self.options.len();
        if count == 0 {
            return;
        }
        *self.value = (*self.value).min(count - 1);
        if let Some(label) = self.options.get(*self.value) {
            ui.set_a11y_value(node, label);
        }
        let theme = ui.theme();
        let body = theme.text_style(TextRole::Body);
        let medium = theme.size(ControlSize::Medium);
        let raised = rgba(theme.theme.colors.segment_selection);
        let contact = theme.theme.controls.switch.contact_shadow;
        let glyph = if self.plain.is_some() {
            theme.theme.controls.form.chevron_size
        } else {
            theme.text_style(TextRole::Footnote).size
        };
        let toolbar = ui.node(node).glass.is_some();
        let height = ui.style_mut(node).size.height.into_option().unwrap_or(medium.height);
        let radius = match ui.node(node).corner {
            Corner::Radius(r) => r,
            Corner::Square => medium.radius,
            _ => 0.5 * height,
        };
        let plain = self.plain;
        let role = plain.unwrap_or(TextRole::Body);
        let pad = if plain.is_some() { 0.0 } else { 0.5 * radius + 0.5 * (height - body.leading).max(0.0) };
        let gap = if plain.is_some() { 0.5 * glyph } else { 0.5 * pad };

        // As wide as the widest option, so choosing never moves anything.
        let widest =
            self.options.iter().map(|o| ui.measure_text(o, role, false, None)[0]).fold(0.0f32, f32::max);
        let style = ui.style_mut(node);
        if style.size.width.is_auto() {
            style.size.width = Dimension::length(pad + widest + gap + glyph + pad);
        }
        style.flex_shrink = 0.0;
        style.flex_direction = taffy::FlexDirection::Row;
        style.align_items = taffy::AlignItems::CENTER;
        style.padding.left = LengthPercentage::length(pad);
        style.padding.right = LengthPercentage::length(pad);
        style.gap.width = LengthPercentage::length(gap);

        // Opening.
        let key = response.key;
        let mut slots = ui.node_state(node).slots;
        let mut open = slots[OPEN] > 0.5;
        let mut keyboard = false;
        if !open && response.enabled {
            let mut used = Vec::new();
            for chord in &response.events.keys {
                if named(chord, "Up") || named(chord, "Down") {
                    keyboard = true;
                    used.push(chord.clone());
                }
            }
            for chord in &used {
                ui.consume_key(chord);
            }
            keyboard |= response.events.activated;
            if response.events.pressed || keyboard {
                open = true;
                slots[BY_KEYBOARD] = if keyboard { 1.0 } else { 0.0 };
            }
            // Type-select without opening.
            let now = ui.time();
            if !response.events.text.is_empty() && !open {
                let pause = ui.theme().theme.controls.menu.type_select_pause;
                let mut len = if now - slots[TS_TIME] < pause { slots[TS_LEN] as usize } else { 0 };
                for c in response.events.text.chars().filter(|c| !c.is_control()) {
                    if len == 0 && c.is_whitespace() {
                        continue;
                    }
                    let current: String = self.options[*self.value].chars().take(len).chain([c]).collect();
                    if let Some(i) = self.options.iter().position(|o| starts_with(o, &current)) {
                        if i != *self.value {
                            *self.value = i;
                            ui.mark_changed();
                        }
                        len += 1;
                    }
                }
                slots[TS_LEN] = len as f32;
                slots[TS_TIME] = now;
            }
        }

        // The button.
        let state = interaction(ui, node);
        if toolbar {
            glass_feedback(ui, node, state);
        } else if plain.is_some() {
            let _ = state;
        } else {
            let color = Ink::Rgba([0.0, 0.0, 0.0, contact.opacity]);
            ui.paint(node, PaintOp::Shadow { offset_y: contact.offset_y, blur: contact.blur, color });
            ui.paint(node, PaintOp::Fill { color: Ink::Rgba(raised), inset: 0.0 });
            shine(ui, node, Shine::Own);
        }
        let title = self.options[*self.value];
        let range = ui.push_text(title);
        ui.with_parent(node, |ui| {
            let label = ui.add_node(&"title");
            ui.style_mut(label).flex_grow = 1.0;
            Builder::new(
                ui,
                label,
                Label {
                    text: range,
                    role,
                    color: if plain.is_some() { ColorRole::SecondaryLabel } else { ColorRole::Label },
                    emphasized: false,
                    align: if plain.is_some() { TextAlign::End } else { TextAlign::Start },
                    ink: None,
                },
            );
            let chevron = ui.add_node(&"chevron");
            let style = ui.style_mut(chevron);
            style.size = taffy::Size::from_lengths(glyph, glyph);
            style.flex_shrink = 0.0;
            let icon = if toolbar { Icon::CaretDown } else { Icon::CaretUpDown };
            let color = if plain.is_some() { ColorRole::TertiaryLabel } else { ColorRole::Label }.into();
            ui.paint(chevron, PaintOp::Icon { icon, weight: Weight::Bold, size: glyph, color });
        });

        // The menu.
        if open {
            let place = if toolbar {
                MenuPlacement::Below(key)
            } else {
                MenuPlacement::Over { anchor: key, row: *self.value, text_x: pad, end: plain.is_some() }
            };
            let mut spec = MenuSpec::new(place);
            spec.highlight = *self.value as i32;
            spec.keyboard = keyboard || slots[BY_KEYBOARD] > 0.5;
            // Releasing the opening press over an option picks it; released elsewhere after
            // dragging away, the menu closes.
            let pointer = ui.pointer();
            let start = ui.node_state(node).press_point();
            let threshold = ui.tuning().drag_threshold;
            let dragged = pointer.is_some_and(|p| (p[0] - start[0]).hypot(p[1] - start[1]) > threshold);
            spec.release_activates = response.events.released && dragged;
            let menu_key = key.child(&"menu");
            let outside = pointer.is_some_and(|p| {
                !ui.visual_rect_of(key).is_some_and(|r| inside(r, p))
                    && !ui.rect_of(menu_key).is_some_and(|r| inside(r, p))
            });
            if response.events.released && dragged && outside {
                open = false;
            }
            let options = self.options;
            let value = &mut *self.value;
            let mut chosen = None;
            ui.with_parent(node, |ui| {
                run_menu(ui, &"menu", &mut open, spec, |m| {
                    for (i, option) in options.iter().enumerate() {
                        if m.item(option).checked(i == *value).clicked() {
                            chosen = Some(i);
                        }
                    }
                });
            });
            if let Some(i) = chosen
                && i != *self.value
            {
                *self.value = i;
                ui.mark_changed();
            }
            if !open {
                // Focus comes back to the button (the menu had it).
                ui.set_focus(Some(key));
            }
        }
        slots[OPEN] = if open { 1.0 } else { 0.0 };
        ui.node_state(node).slots = slots;
    }
}

#[cfg(test)]
mod tests {
    use axion_config::{Config, Scheme};

    use crate::input::{InputEvent, PointerButton};
    use crate::theme::KitTheme;
    use crate::ui::FrameInfo;

    use super::*;
    use crate::controls::menu::MenuMetrics;

    const OPTIONS: &[&str] = &["Google", "DuckDuckGo", "Kagi", "Ecosia"];

    struct Run {
        ui: Ui<()>,
        value: usize,
        t: f32,
    }

    impl Run {
        fn new() -> Self {
            let ui = Ui::new(KitTheme::from_config(&Config::default(), Scheme::Light));
            let mut run = Run { ui, value: 1, t: 0.0 };
            run.frames(1);
            run
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                let value = &mut self.value;
                let info = FrameInfo { viewport: [800.0, 600.0], scale: 2.0, time: self.t };
                self.ui.frame(info, |ui| {
                    ui.column("form", |ui| {
                        ui.popup("engine", value, OPTIONS);
                    })
                    .padding(200.0);
                });
                self.t += 1.0 / 120.0;
            }
        }

        fn rect(&self, path: &str) -> axion_glass::Rect {
            self.ui.rect_of(Ui::<()>::key_for(path)).unwrap_or_default()
        }

        fn press(&mut self, p: [f32; 2], down: bool) {
            self.ui.push_input(InputEvent::PointerMoved(p));
            self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed: down });
            self.frames(1);
        }

        fn key(&mut self, name: &str) {
            let chord = name.parse().expect("chord");
            self.ui.push_input(InputEvent::Key { chord, pressed: true });
            self.frames(2);
        }

        fn open(&self) -> bool {
            self.ui.state(Ui::<()>::key_for("form/engine/menu")).is_some_and(|s| s.ghost.is_none())
        }
    }

    #[test]
    fn the_chosen_option_opens_over_the_button() {
        let mut run = Run::new();
        let button = run.rect("form/engine");
        run.press(button.center(), true);
        run.press(button.center(), false);
        run.frames(60);
        assert!(run.open(), "a click opens it and leaves it open");
        let row = run.rect("form/engine/menu/row-1");
        assert_eq!(row.center()[1], button.center()[1], "DuckDuckGo lies over the button");
        let title = run.rect("form/engine/menu/row-1/highlight/title");
        let own = run.rect("form/engine/title");
        assert_eq!(title.x, own.x, "titles line up");
        let menu = run.rect("form/engine/menu");
        assert!(menu.right() >= button.right(), "covers the button");
        let highlight = run.ui.state(Ui::<()>::key_for("form/engine/menu")).map(|s| s.slots[0]);
        assert_eq!(highlight, Some(1.0), "the chosen option is highlighted");
        // Choosing another.
        let kagi = run.rect("form/engine/menu/row-2").center();
        run.press(kagi, true);
        run.press(kagi, false);
        assert_eq!(run.value, 2);
        assert!(run.ui.take_changed());
        run.frames(60);
        assert!(!run.open());
        assert_eq!(run.ui.focused(), Some(Ui::<()>::key_for("form/engine")), "focus back on the button");
    }

    #[test]
    fn press_drag_release_picks_in_one_go() {
        let mut run = Run::new();
        let button = run.rect("form/engine");
        run.press(button.center(), true);
        run.frames(30);
        let ecosia = run.rect("form/engine/menu/row-3").center();
        run.ui.push_input(InputEvent::PointerMoved(ecosia));
        run.frames(1);
        run.press(ecosia, false);
        assert_eq!(run.value, 3);
    }

    #[test]
    fn the_keyboard_opens_chooses_and_type_selects() {
        let mut run = Run::new();
        run.key("Tab");
        assert_eq!(run.ui.focused(), Some(Ui::<()>::key_for("form/engine")));
        // Typing on the closed button picks without opening.
        run.ui.push_input(InputEvent::Text("k".into()));
        run.frames(2);
        assert_eq!(run.value, 2);
        assert!(!run.open());
        run.t += 2.0;
        run.key("Space");
        run.frames(30);
        assert!(run.open());
        run.key("Down");
        run.key("Enter");
        run.frames(30);
        assert_eq!(run.value, 3);
        assert!(!run.open());
        assert_eq!(run.ui.focused(), Some(Ui::<()>::key_for("form/engine")));
        run.key("Down");
        assert!(run.open(), "Down opens it too");
        run.key("Escape");
        run.frames(30);
        assert!(!run.open());
        assert_eq!(run.value, 3, "Esc changes nothing");
    }

    #[test]
    fn it_is_as_wide_as_its_widest_option() {
        let mut run = Run::new();
        let before = run.rect("form/engine").w;
        run.value = 2;
        run.frames(2);
        assert_eq!(run.rect("form/engine").w, before);
        assert_eq!(run.rect("form/engine").h, 24.0, "medium size");
    }

    /// A Settings-like list: a scroll view of rows, each a label and a pop-up button.
    struct Rows {
        ui: Ui<()>,
        values: Vec<usize>,
        view: [f32; 2],
        plain: bool,
        t: f32,
    }

    const OPTS: &[&str] = &["Ask", "Allow", "Block"];
    const SCROLL: &str = "s/viewport/content/list";

    impl Rows {
        fn new(view: [f32; 2], text_scale: f32) -> Self {
            let mut config = Config::default();
            config.appearance.text_scale = text_scale;
            let ui = Ui::new(KitTheme::from_config(&config, Scheme::Light));
            let mut rows = Rows { ui, values: vec![1; 30], view, plain: false, t: 0.0 };
            rows.frames(2);
            rows
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                let values = &mut self.values;
                let plain = self.plain;
                let info = FrameInfo { viewport: self.view, scale: 2.0, time: self.t };
                self.ui.frame(info, |ui| {
                    ui.scroll_view("s", |ui| {
                        ui.column("list", |ui| {
                            for (k, v) in values.iter_mut().enumerate() {
                                ui.row(("row", k), |ui| {
                                    ui.label("Setting");
                                    let popup = ui.popup("pop", v, OPTS);
                                    if plain {
                                        popup.plain(TextRole::Body);
                                    }
                                });
                            }
                        });
                    })
                    .width(self.view[0])
                    .height(self.view[1]);
                });
                self.t += 1.0 / 120.0;
            }
        }

        fn button(&self, k: usize) -> axion_glass::Rect {
            self.ui.visual_rect_of(Ui::<()>::key_for(&format!("{SCROLL}/row-{k}/pop"))).unwrap_or_default()
        }

        fn menu_row(&self, k: usize, i: usize) -> axion_glass::Rect {
            let path = format!("{SCROLL}/row-{k}/pop/menu/row-{i}");
            self.ui.rect_of(Ui::<()>::key_for(&path)).unwrap_or_default()
        }

        fn menu(&self, k: usize) -> Option<axion_glass::Rect> {
            let key = Ui::<()>::key_for(&format!("{SCROLL}/row-{k}/pop/menu"));
            self.ui.state(key).filter(|s| s.ghost.is_none()).map(|_| self.ui.rect_of(key).unwrap_or_default())
        }

        fn scroll(&mut self, by: f32) {
            self.ui.push_input(InputEvent::PointerMoved([5.0, 5.0]));
            self.ui.push_input(InputEvent::Scroll([0.0, by]));
            self.frames(1);
            self.ui.push_input(InputEvent::ScrollEnd);
            self.frames(120);
        }

        fn click(&mut self, p: [f32; 2]) {
            for pressed in [true, false] {
                self.ui.push_input(InputEvent::PointerMoved(p));
                self.ui.push_input(InputEvent::PointerButton { button: PointerButton::Primary, pressed });
                self.frames(1);
            }
            self.frames(60);
        }

        /// Opens the pop-up of the visible row `k` and checks it lies over its button (or at
        /// least inside the window when clamped). Returns (button, chosen row, menu).
        fn open_and_check(&mut self, k: usize) -> (axion_glass::Rect, axion_glass::Rect, axion_glass::Rect) {
            let button = self.button(k);
            assert!(button.y >= 0.0 && button.bottom() <= self.view[1], "row {k} is visible: {button:?}");
            self.click(button.center());
            let menu = self.menu(k).unwrap_or_else(|| panic!("row {k} opens a menu"));
            let chosen = self.menu_row(k, 1);
            let margin = self.ui.theme().layout.margin;
            assert!(
                menu.x >= margin - 0.01
                    && menu.y >= margin - 0.01
                    && menu.right() <= self.view[0] - margin + 0.01
                    && menu.bottom() <= self.view[1] - margin + 0.01,
                "menu inside the window: {menu:?}"
            );
            (button, chosen, menu)
        }
    }

    fn assert_over(button: axion_glass::Rect, chosen: axion_glass::Rect) {
        let (b, c) = (button.center(), chosen.center());
        assert!((b[1] - c[1]).abs() <= 1.0, "selected row over the button: {b:?} vs {c:?}");
    }

    #[test]
    fn it_opens_over_its_button_in_a_scrolled_list() {
        for (scale, by) in [(1.0, 0.0), (1.0, 130.0), (1.0, 347.0), (1.5, 0.0), (1.5, 210.0), (0.8, 90.0)] {
            let mut rows = Rows::new([640.0, 480.0], scale);
            rows.scroll(by);
            // A row in the middle of the view.
            let k = (0..30).find(|&k| rows.button(k).y > 200.0).expect("a row");
            let (button, chosen, _) = rows.open_and_check(k);
            assert_over(button, chosen);
        }
    }

    #[test]
    fn a_right_aligned_value_opens_right_aligned() {
        let mut rows = Rows::new([640.0, 480.0], 1.0);
        rows.plain = true;
        rows.frames(2);
        rows.scroll(100.0);
        let k = (0..30).find(|&k| rows.button(k).y > 200.0).expect("a row");
        let (button, chosen, menu) = rows.open_and_check(k);
        assert_over(button, chosen);
        let m = MenuMetrics::new(rows.ui.theme());
        let want = button.right() + m.inset + m.trail;
        assert!((menu.right() - want).abs() <= 1.0, "{menu:?} vs value right {want}");
    }

    #[test]
    fn it_stays_inside_the_window_near_the_bottom() {
        for scale in [1.0, 1.5] {
            let mut rows = Rows::new([640.0, 480.0], scale);
            rows.scroll(60.0);
            let k = (0..30).rev().find(|&k| rows.button(k).bottom() <= 480.0).expect("a row");
            let (button, _, menu) = rows.open_and_check(k);
            assert!(menu.bottom() >= button.y, "still next to the button");
        }
    }

    #[test]
    fn scrolling_closes_the_menu() {
        let mut rows = Rows::new([640.0, 480.0], 1.0);
        let k = (0..30).find(|&k| rows.button(k).y > 200.0).expect("a row");
        rows.open_and_check(k);
        rows.ui.push_input(InputEvent::PointerMoved([5.0, 5.0]));
        rows.ui.push_input(InputEvent::Scroll([0.0, 40.0]));
        rows.frames(60);
        assert!(rows.menu(k).is_none(), "closed by scrolling");
    }
}

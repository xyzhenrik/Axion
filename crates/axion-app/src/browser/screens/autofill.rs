//! AutoFill on the kit: the suggestions under a web page's address or card field (a glass
//! popover hanging from the field, drawn by us, never by the page), and the prompts under the
//! address field that ask for the account password before a card goes into a page or offer to
//! save a submitted address or card. The logic is `crate::autofill`; this is what it looks like
//! and what its rows and buttons send.
//!
//! The suggestions never take the keyboard (typing goes on into the page): ↓ ↑ Return and Esc
//! reach them first in `Browser::autofill_key`. Rows are clicked; a click outside is the page's.

use axion_i18n::tr;
use axion_kit::{Align, ColorRole, ControlSize, Icon, Ink, PaintOp, Response, TextRole, Ui, Weight};
use axion_vault::formfill::Category;

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::autofill::{Note, PromptView, Row};

/// What the suggestions and prompts send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Msg {
    /// Entry `i` of the suggestions (the last one is "Manage…" or "Unlock").
    Choose(usize),
    /// The save prompt's "Save" / "Update".
    Save,
    /// "Not Now", the close button, Esc.
    NotNow,
    /// "Never for This Site".
    Never,
    /// Return in the password field.
    Verify,
    /// The eye of the password field.
    Reveal,
}

/// The suggestions as shown: the field's box in window px.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PopupView {
    pub anchor: [f32; 4],
    pub category: Category,
    pub rows: Vec<Row>,
    pub selected: Option<usize>,
    pub note: Option<Note>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub popup: Option<PopupView>,
    pub prompt: Option<PromptView>,
    /// What is typed in the password field (the browser takes it back after the frame).
    pub password: String,
    /// The password field has yet to take the keyboard.
    pub focus: bool,
}

/// The keys of the suggestions' panel and the prompt (tests and captures).
pub(crate) const POPUP: &str = "autofill-popup";
pub(crate) const PROMPT: &str = "autofill-prompt";
const FIELD: &str = "autofill-prompt/content/field/password";

pub(crate) fn state(b: &Browser) -> State {
    let prompt = b.autofill_prompt_view();
    let verify = matches!(prompt, Some(PromptView::Verify { .. }));
    State {
        popup: b.autofill_popup_view(),
        password: if verify { b.autofill.password().to_owned() } else { String::new() },
        focus: verify && b.autofill.wants_focus(),
        prompt,
    }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Autofill(msg)
}

fn glyph(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, size: f32, ink: Ink) {
    let n = ui.element(key).width(size).height(size).shrink(0.0).node();
    ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color: ink });
}

fn category_icon(category: Category) -> Icon {
    match category {
        Category::Address => Icon::Home,
        Category::Card => Icon::Card,
    }
}

// --- The suggestions -----------------------------------------------------------------------

pub(crate) fn popup_view(ui: &mut Ui<ScreenMsg>, s: &State, _window: &WindowView) {
    let Some(p) = &s.popup else { return };
    // The panel hangs from an invisible stand-in for the page's field.
    ui.row(POPUP, |ui| {
        let [x, y, w, h] = p.anchor;
        let anchor = ui.element("anchor").at([x, y]).width(w.max(1.0)).height(h.max(1.0)).id();
        let anchor = Response { key: anchor, ..Response::default() };
        let mut open = true;
        let width = w.clamp(260.0, 420.0);
        ui.popover_sticky("panel", &mut open, &anchor, |ui| popup_body(ui, p, width)).arrowless();
        if !open {
            ui.send(send(Msg::NotNow));
        }
    })
    .at([0.0, 0.0])
    .width(0.0)
    .height(0.0);
}

fn popup_body(ui: &mut Ui<ScreenMsg>, p: &PopupView, width: f32) {
    let d = ui.theme().theme.controls.dialogs.clone();
    ui.column("content", |ui| {
        if !p.rows.is_empty() {
            ui.list("rows", |ui| {
                for (i, row) in p.rows.iter().enumerate() {
                    ui.list_row(("row", i), |ui| {
                        glyph(
                            ui,
                            "symbol",
                            category_icon(p.category),
                            d.kind_glyph,
                            ColorRole::SecondaryLabel.into(),
                        );
                        ui.column("text", |ui| {
                            ui.label(&row.title).shrink(1.0);
                            if !row.subtitle.is_empty() {
                                ui.label(&row.subtitle)
                                    .text_role(TextRole::Subheadline)
                                    .secondary()
                                    .shrink(1.0);
                            }
                        })
                        .grow(1.0)
                        .shrink(1.0)
                        .min_width(0.0);
                    })
                    .selected(p.selected == Some(i))
                    .on_click(send(Msg::Choose(i)));
                }
            });
        }
        if let Some(note) = p.note {
            let text = match note {
                Note::Locked => None,
                Note::Insecure => Some(tr("AutoFill is off here: the page is not secure")),
                Note::Frame => Some(tr("Can't fill here (separate payment frame)")),
            };
            if let Some(text) = text {
                ui.label(text).text_role(TextRole::Subheadline).secondary().shrink(1.0);
            }
        }
        if p.note != Some(Note::Insecure) {
            let last = p.rows.len();
            let text = match (p.note, p.category) {
                (Some(Note::Locked), _) => tr("Unlock to AutoFill…"),
                (_, Category::Address) => tr("Manage Addresses…"),
                (_, Category::Card) => tr("Manage Cards…"),
            };
            ui.list("last", |ui| {
                ui.list_row("manage", |ui| {
                    glyph(
                        ui,
                        "symbol",
                        if p.note == Some(Note::Locked) { Icon::Lock } else { Icon::Gear },
                        d.kind_glyph,
                        ColorRole::SecondaryLabel.into(),
                    );
                    ui.label(text).shrink(1.0);
                })
                .selected(p.selected == Some(last))
                .on_click(send(Msg::Choose(last)));
            });
        }
    })
    .width(width)
    .gap(d.gap)
    .align(Align::Stretch);
}

// --- The prompts under the address field -----------------------------------------------------

fn head(ui: &mut Ui<ScreenMsg>, icon: Icon, title: &str, line: &str) {
    let d = ui.theme().theme.controls.dialogs.clone();
    ui.row("head", |ui| {
        glyph(ui, "symbol", icon, d.prompt_glyph, ColorRole::Accent.into());
        ui.column("titles", |ui| {
            ui.label(title).text_role(TextRole::Headline).shrink(1.0);
            ui.label(line).text_role(TextRole::Subheadline).secondary().shrink(1.0);
        })
        .grow(1.0)
        .shrink(1.0)
        .min_width(0.0);
        ui.button("close")
            .icon(Icon::Close)
            .size(ControlSize::Small)
            .tooltip(tr("Close"))
            .on_click(send(Msg::NotNow));
    })
    .gap(d.line_gap * 2.0)
    .align(Align::Center);
}

pub(crate) fn prompt_view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    let Some(content) = s.prompt.clone() else { return };
    let anchor = Ui::<ScreenMsg>::key_for(super::toolbar::ADDRESS);
    if ui.rect_of(anchor).is_none() {
        return;
    }
    let anchor = Response { key: anchor, ..Response::default() };
    let mut open = true;
    let password = &mut s.password;
    ui.popover_sticky(PROMPT, &mut open, &anchor, |ui| prompt_body(ui, &content, password));
    if !open {
        ui.send(send(Msg::NotNow));
    }
    if s.focus && matches!(content, PromptView::Verify { .. }) {
        let field = Ui::<ScreenMsg>::key_for(FIELD);
        if ui.rect_of(field).is_some() {
            ui.set_focus(Some(field));
            s.focus = false;
        }
    }
}

fn prompt_body(ui: &mut Ui<ScreenMsg>, content: &PromptView, password: &mut String) {
    let d = ui.theme().theme.controls.dialogs.clone();
    ui.column("content", |ui| match content {
        PromptView::Save { host, card, title, line, update } => {
            let line = if line.is_empty() { host.clone() } else { format!("{line} · {host}") };
            head(ui, if *card { Icon::Card } else { Icon::Home }, title, &line);
            ui.row("buttons", |ui| {
                ui.spacer();
                ui.button("not-now").label(tr("Not Now")).on_click(send(Msg::NotNow));
                ui.button("save")
                    .label(if *update { tr("Update") } else { tr("Save") })
                    .default_button()
                    .on_click(send(Msg::Save));
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
            ui.row("never-row", |ui| {
                ui.button("never").label(tr("Never for This Site")).borderless().on_click(send(Msg::Never));
                ui.spacer();
            })
            .align(Align::Center);
        }
        PromptView::Verify { host, line, error, revealed } => {
            head(
                ui,
                Icon::Card,
                tr("Enter your password to fill the card"),
                &if line.is_empty() { host.clone() } else { format!("{line} · {host}") },
            );
            ui.row("field", |ui| {
                if *revealed {
                    ui.text_field("password", password)
                        .placeholder(tr("Account password"))
                        .on_submit(send(Msg::Verify))
                        .grow(1.0);
                } else {
                    ui.secure_field("password", password)
                        .placeholder(tr("Account password"))
                        .on_submit(send(Msg::Verify))
                        .grow(1.0);
                }
                let (icon, tip) =
                    if *revealed { (Icon::EyeOff, tr("Hide")) } else { (Icon::Eye, tr("Show")) };
                ui.button("reveal").icon(icon).borderless().tooltip(tip).on_click(send(Msg::Reveal));
                ui.button("fill").label(tr("Fill")).default_button().on_click(send(Msg::Verify));
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
            if let Some(error) = error {
                ui.label(error).text_role(TextRole::Subheadline).color(ColorRole::Destructive);
            }
        }
    })
    .width(d.prompt_width)
    .gap(d.gap)
    .align(Align::Stretch);
}

impl Browser {
    /// The password field after a kit frame: what was typed, and that it took the keyboard.
    pub(super) fn autofill_after_kit(&mut self, s: &State) {
        if matches!(s.prompt, Some(PromptView::Verify { .. })) {
            self.autofill.set_password(&s.password);
            if !s.focus {
                self.autofill.focused();
            }
        }
    }

    pub(super) fn autofill_ui_message(&mut self, msg: Msg) {
        match msg {
            Msg::Choose(i) => self.autofill_choose(i),
            Msg::Save => self.autofill_save(),
            Msg::NotNow => self.autofill_dismiss(),
            Msg::Never => self.autofill_never(),
            Msg::Verify => self.autofill_verify(),
            Msg::Reveal => self.autofill.toggle_reveal(),
        }
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }
}

#[cfg(test)]
mod tests {
    use axion_config::Config;
    use axion_kit::controls::window_buttons::WindowButtonColors;
    use axion_kit::{FrameInfo, InputEvent, KitTheme};
    use glam::Vec2;

    use super::*;

    fn window(config: &Config) -> WindowView {
        WindowView {
            size: Vec2::new(1000.0, 700.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&config.window),
        }
    }

    fn rows() -> Vec<Row> {
        vec![
            Row { id: "a".into(), title: "Test User".into(), subtitle: "1 Example Street, Testville".into() },
            Row { id: "b".into(), title: "Other Tester".into(), subtitle: "2 Example Road".into() },
        ]
    }

    fn popups() -> Vec<PopupView> {
        let base = PopupView {
            anchor: [300.0, 200.0, 240.0, 30.0],
            category: Category::Address,
            rows: rows(),
            selected: None,
            note: None,
        };
        vec![
            base.clone(),
            PopupView { selected: Some(1), ..base.clone() },
            PopupView { category: Category::Card, selected: Some(2), ..base.clone() },
            PopupView {
                rows: Vec::new(),
                note: Some(Note::Locked),
                category: Category::Card,
                ..base.clone()
            },
            PopupView {
                rows: Vec::new(),
                note: Some(Note::Insecure),
                category: Category::Card,
                ..base.clone()
            },
            PopupView { rows: Vec::new(), note: Some(Note::Frame), category: Category::Card, ..base.clone() },
            // A narrow field near the window's right edge.
            PopupView { anchor: [900.0, 600.0, 80.0, 24.0], ..base },
        ]
    }

    fn prompts() -> Vec<PromptView> {
        let host = || "shop.example".to_owned();
        vec![
            PromptView::Save {
                host: host(),
                card: false,
                title: "Save address?".into(),
                line: "Test User".into(),
                update: false,
            },
            PromptView::Save {
                host: host(),
                card: true,
                title: "Update card?".into(),
                line: "Visa •••• 4242".into(),
                update: true,
            },
            PromptView::Verify { host: host(), line: "Test Visa".into(), error: None, revealed: false },
            PromptView::Verify {
                host: host(),
                line: String::new(),
                error: Some("Wrong password".into()),
                revealed: true,
            },
        ]
    }

    fn build(ui: &mut Ui<ScreenMsg>, s: &mut State, w: &WindowView) {
        ui.row("toolbar", |ui| {
            ui.row("content", |ui| {
                ui.element("address").width(400.0).height(32.0);
            })
            .padding(20.0);
        });
        popup_view(ui, s, w);
        prompt_view(ui, s, w);
    }

    fn frames(ui: &mut Ui<ScreenMsg>, s: &mut State, w: &WindowView, from: f32, count: usize) {
        for i in 0..count {
            let info = FrameInfo { viewport: [1000.0, 700.0], scale: 1.0, time: from + i as f32 * 0.05 };
            ui.frame(info, |ui| build(ui, s, w));
        }
    }

    fn messages(ui: &mut Ui<ScreenMsg>) -> Vec<Msg> {
        ui.drain_messages()
            .filter_map(|m| match m {
                ScreenMsg::Autofill(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    /// Every variant builds in light and dark, Liquid Glass and Flat (strict mode turns a layout
    /// or glass rule violation into a panic); the suggestions hang under their field and stay in
    /// the window.
    #[test]
    fn every_popup_and_prompt_builds() {
        let mut flat = Config::default();
        flat.glass.style = axion_config::GlassStyle::Flat;
        for config in [Config::default(), flat] {
            for scheme in [axion_config::Scheme::Light, axion_config::Scheme::Dark] {
                let w = window(&config);
                for popup in popups() {
                    let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, scheme));
                    let mut s = State { popup: Some(popup.clone()), ..State::default() };
                    frames(&mut ui, &mut s, &w, 0.0, 8);
                    let panel =
                        ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{POPUP}/panel"))).expect("laid out");
                    let [x, y, fw, fh] = popup.anchor;
                    assert!(panel.w > 200.0 && panel.x >= 0.0 && panel.x + panel.w <= 1000.0, "{panel:?}");
                    let under = panel.y >= y + fh - 0.5;
                    let above = panel.y + panel.h <= y + 0.5;
                    assert!(under || above, "{panel:?} against the field at {x},{y} {fw}x{fh}");
                }
                for prompt in prompts() {
                    let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, scheme));
                    let mut s = State { prompt: Some(prompt.clone()), ..State::default() };
                    frames(&mut ui, &mut s, &w, 0.0, 8);
                    let panel = ui.rect_of(Ui::<ScreenMsg>::key_for(PROMPT)).expect("laid out");
                    assert!(panel.w > 200.0 && panel.x + panel.w <= 1000.0, "{prompt:?}: {panel:?}");
                }
            }
        }
    }

    fn click(content: State, suffix: &str, want: Msg) {
        let config = Config::default();
        let w = window(&config);
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let mut s = content;
        frames(&mut ui, &mut s, &w, 0.0, 6);
        let path = ui.key_paths().into_iter().find(|p| p.ends_with(suffix));
        let path = path.unwrap_or_else(|| panic!("no {suffix} in {:?}", ui.key_paths()));
        let rect = ui.rect_of(Ui::<ScreenMsg>::key_for(&path)).expect("laid out");
        let _ = messages(&mut ui);
        ui.push_input(InputEvent::PointerMoved(rect.center()));
        for pressed in [true, false] {
            ui.push_input(InputEvent::PointerButton { button: axion_kit::PointerButton::Primary, pressed });
            frames(&mut ui, &mut s, &w, 1.0, 2);
        }
        assert!(messages(&mut ui).contains(&want), "{suffix}: wanted {want:?}");
    }

    #[test]
    fn rows_and_buttons_send_their_messages() {
        let popup = || State { popup: popups().into_iter().next(), ..State::default() };
        click(popup(), "row-1", Msg::Choose(1));
        click(popup(), "manage", Msg::Choose(2));
        let all = prompts();
        let prompt = |i: usize| State { prompt: Some(all[i].clone()), ..State::default() };
        click(prompt(0), "save", Msg::Save);
        click(prompt(0), "not-now", Msg::NotNow);
        click(prompt(0), "never", Msg::Never);
        click(prompt(0), "close", Msg::NotNow);
        click(prompt(2), "fill", Msg::Verify);
        click(prompt(2), "reveal", Msg::Reveal);
    }

    /// The verify prompt's field takes the keyboard; Return in it verifies.
    #[test]
    fn the_password_field_has_the_keyboard_and_return_verifies() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let w = window(&config);
        let mut s = State { prompt: Some(prompts()[2].clone()), focus: true, ..State::default() };
        frames(&mut ui, &mut s, &w, 0.0, 6);
        assert_eq!(ui.focused(), Some(Ui::<ScreenMsg>::key_for(FIELD)), "{:?}", ui.key_paths());
        assert!(!s.focus);
        ui.push_input(InputEvent::Text("hunter22".into()));
        frames(&mut ui, &mut s, &w, 1.0, 2);
        assert_eq!(s.password, "hunter22");
        let _ = messages(&mut ui);
        for pressed in [true, false] {
            ui.push_input(InputEvent::Key { chord: "Enter".parse().expect("chord"), pressed });
        }
        frames(&mut ui, &mut s, &w, 2.0, 2);
        assert!(messages(&mut ui).contains(&Msg::Verify));
    }
}

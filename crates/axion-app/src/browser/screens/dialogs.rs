//! The page's dialogs on the kit (E8, design spec §3.8): JavaScript alert / confirm / prompt,
//! "Leave site?", HTTP logins, HTTPS-only's "no HTTPS" question and the certificate error as
//! **alerts** (a narrow card in the middle of the dimmed window, the default button on top in
//! the accent colour, the others grey below it, the fields and the check row in between); the
//! certificate's details and the client certificate picker as **sheets** (they list things).
//!
//! What each dialog says is `crate::dialogs::SheetView`, built by `browser/dialogs.rs`; this view
//! draws it and reports the button (by its index in the view), the chosen list row, Return and
//! Esc. The text fields and the check row edit the browser's copies (taken back after the frame,
//! like the address field's text).

use axion_kit::{Align, ColorRole, Icon, PaintOp, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::dialogs::{SheetAction, SheetView, Tone};

/// What the dialog sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// A button, by its index in [`SheetView::buttons`].
    Button(usize),
    /// A row of the list to pick from.
    Choice(usize),
    /// Return in a field.
    Primary,
    /// Esc.
    Escape,
}

/// The dialog as shown, and what its fields and check row hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub view: Option<SheetView>,
    pub fields: Vec<String>,
    pub toggled: bool,
}

pub(crate) fn state(b: &Browser) -> State {
    match &b.dialogs.view {
        Some(view) => {
            State { view: Some(view.clone()), fields: b.dialogs.fields.clone(), toggled: b.dialogs.toggled }
        }
        None => State::default(),
    }
}

/// The dialog's key.
pub(crate) const KEY: &str = "page-dialog";

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Dialog(msg)
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, window: &WindowView) {
    let Some(view) = s.view.clone() else { return };
    if view.is_sheet() {
        sheet(ui, s, &view, window);
    } else {
        alert(ui, s, &view);
    }
}

/// An alert: icon, title, message, fields and check row, the buttons stacked (the primary first).
fn alert(ui: &mut Ui<ScreenMsg>, s: &mut State, view: &SheetView) {
    let a = ui.theme().theme.controls.alert.clone();
    let field_width = a.width - 2.0 * a.text_inset;
    let primary = view.primary();
    let mut open = true;
    let mut chosen = None;
    let (fields, toggled) = (&mut s.fields, &mut s.toggled);
    ui.alert(KEY, &mut open, |al| {
        if let Some(icon) = view.icon {
            al.icon_colored(icon, if view.warning { ColorRole::Destructive } else { ColorRole::Label });
        }
        al.title(&view.title);
        let message = view.lines.iter().filter(|l| !l.is_empty()).cloned().collect::<Vec<_>>().join("\n\n");
        if !message.is_empty() {
            al.message(&message);
        }
        if !view.fields.is_empty() || view.toggle.is_some() {
            al.accessory(|ui| {
                ui.column("accessory", |ui| {
                    form_fields(ui, view, fields);
                    if let Some((label, _)) = &view.toggle {
                        ui.checkbox("toggle", toggled, label);
                    }
                })
                .width(field_width)
                .gap(a.text_gap);
            });
        }
        // The primary button first (on top, accent), the others in their order.
        let order = std::iter::once(primary).chain((0..view.buttons.len()).filter(|&i| i != primary));
        for i in order {
            let Some(spec) = view.buttons.get(i) else { continue };
            let mut button = al.button(&spec.text);
            if spec.tone == Tone::Destructive {
                button = button.destructive();
            }
            if button.clicked() {
                chosen = Some(i);
            }
        }
    });
    match chosen {
        Some(i) => ui.send(send(Msg::Button(i))),
        None if !open => ui.send(send(Msg::Escape)),
        None => {}
    }
}

/// The text fields of `view`, editing `fields`.
fn form_fields(ui: &mut Ui<ScreenMsg>, view: &SheetView, fields: &mut [String]) {
    for (i, (spec, text)) in view.fields.iter().zip(fields.iter_mut()).enumerate() {
        let field =
            if spec.secret { ui.secure_field(("field", i), text) } else { ui.text_field(("field", i), text) };
        field.placeholder(&spec.placeholder).on_submit(send(Msg::Primary)).fill_width();
    }
}

/// A sheet: the head, the message, the details or the list, the buttons at the bottom right.
fn sheet(ui: &mut Ui<ScreenMsg>, s: &mut State, view: &SheetView, window: &WindowView) {
    let d = ui.theme().theme.controls.dialogs.clone();
    let sh = ui.theme().theme.controls.sheet.clone();
    let wanted = if view.wide { d.wide_width } else { d.sheet_width };
    let width = wanted.min(window.size.x - 2.0 * (sh.inset + sh.padding)).max(0.0);
    let mut open = true;
    let (fields, toggled) = (&mut s.fields, &mut s.toggled);
    ui.sheet(KEY, &mut open, |ui| {
        ui.column("body", |ui| {
            ui.row("head", |ui| {
                if let Some(icon) = view.icon {
                    let color = if view.warning { ColorRole::Destructive } else { ColorRole::SecondaryLabel };
                    let size = d.icon_size;
                    let n = ui.element("icon").width(size).height(size).shrink(0.0).node();
                    ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color: color.into() });
                }
                ui.label(&view.title).text_role(TextRole::Headline).shrink(1.0);
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
            if !view.lines.is_empty() {
                ui.column("message", |ui| {
                    for line in &view.lines {
                        ui.label(line).shrink(1.0);
                    }
                })
                .gap(d.line_gap)
                .align(Align::Stretch);
            }
            if !view.details.is_empty() {
                ui.column("details", |ui| {
                    for (i, (name, value)) in view.details.iter().enumerate() {
                        ui.row(("detail", i), |ui| {
                            ui.row("name", |ui| {
                                ui.label(name).text_role(TextRole::Subheadline).secondary();
                            })
                            .width(d.detail_name_width)
                            .shrink(0.0);
                            ui.label(value).text_role(TextRole::Subheadline).shrink(1.0);
                        })
                        .gap(d.line_gap);
                    }
                })
                .gap(d.line_gap);
            }
            if !view.choices.is_empty() {
                ui.list("choices", |ui| {
                    for (i, choice) in view.choices.iter().enumerate() {
                        ui.list_row(("choice", i), |ui| {
                            let glyph = ui.theme().theme.controls.dialogs.kind_glyph;
                            let n = ui.element("glyph").width(glyph).height(glyph).shrink(0.0).node();
                            let ink = ColorRole::SecondaryLabel.into();
                            ui.paint(
                                n,
                                PaintOp::Icon {
                                    icon: Icon::Key,
                                    weight: Weight::Regular,
                                    size: glyph,
                                    color: ink,
                                },
                            );
                            ui.column("text", |ui| {
                                ui.label(&choice.title).shrink(1.0);
                                if !choice.subtitle.is_empty() {
                                    ui.label(&choice.subtitle)
                                        .text_role(TextRole::Subheadline)
                                        .secondary()
                                        .shrink(1.0);
                                }
                            })
                            .shrink(1.0);
                        })
                        .min_height(d.choice_height)
                        .selected(view.selected == Some(i))
                        .on_double_click(send(Msg::Primary))
                        .on_click(send(Msg::Choice(i)));
                    }
                });
            }
            if !view.fields.is_empty() {
                ui.column("fields", |ui| form_fields(ui, view, fields)).gap(d.line_gap);
            }
            if let Some((label, _)) = &view.toggle {
                ui.checkbox("toggle", toggled, label);
            }
            let primary = view.primary();
            let buttons = |ui: &mut Ui<ScreenMsg>| {
                for (i, spec) in view.buttons.iter().enumerate() {
                    let mut b = ui.button(("button", i)).label(&spec.text);
                    if i == primary {
                        b = b.default_button();
                    }
                    if spec.tone == Tone::Destructive {
                        b = b.destructive();
                    }
                    b.on_click(send(Msg::Button(i)));
                }
            };
            if view.stacked {
                ui.column("buttons", buttons).gap(d.line_gap).align(Align::End);
            } else {
                ui.row("buttons", |ui| {
                    ui.spacer();
                    buttons(ui);
                })
                .gap(d.line_gap * 2.0)
                .align(Align::Center);
            }
        })
        .width(width)
        .gap(d.gap)
        .align(Align::Stretch);
    });
    if !open {
        ui.send(send(Msg::Escape));
    }
}

impl Browser {
    /// The fields and the check row after a kit frame (the kit edited the view's copies).
    pub(super) fn dialog_after_kit(&mut self, s: &State) {
        if self.dialogs.view.is_some() && s.view.is_some() {
            self.dialogs.fields.clone_from(&s.fields);
            self.dialogs.toggled = s.toggled;
        }
    }

    pub(super) fn dialog_message(&mut self, msg: Msg) {
        match msg {
            Msg::Button(i) => self.dialog_clicked(SheetAction::Button(i)),
            Msg::Choice(i) => self.dialog_clicked(SheetAction::Choice(i)),
            Msg::Primary => self.dialog_primary(),
            Msg::Escape => self.dialog_escape(),
        }
        self.kit.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use axion_config::Config;
    use axion_kit::controls::window_buttons::WindowButtonColors;
    use axion_kit::{FrameInfo, InputEvent, KitTheme};
    use glam::Vec2;

    use super::*;
    use crate::dialogs::{ButtonSpec, FieldSpec};

    fn window(config: &Config) -> WindowView {
        WindowView {
            size: Vec2::new(1000.0, 700.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&config.window),
        }
    }

    fn info(t: f32) -> FrameInfo {
        FrameInfo { viewport: [1000.0, 700.0], scale: 1.0, time: t }
    }

    fn prompt() -> State {
        let view = SheetView {
            icon: Some(Icon::Globe),
            title: "example.com says".into(),
            lines: vec!["What is your name?".into()],
            fields: vec![FieldSpec { placeholder: String::new(), secret: false, text: "Ada".into() }],
            buttons: vec![ButtonSpec::new("Cancel", Tone::Plain), ButtonSpec::new("OK", Tone::Accent)],
            ..SheetView::default()
        };
        State { fields: vec!["Ada".into()], view: Some(view), toggled: false }
    }

    /// A prompt is an alert: the field holds the default text, Return sends the primary
    /// button, Esc the escape.
    #[test]
    fn a_prompt_is_an_alert_with_its_field_return_and_escape() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let w = window(&config);
        let mut s = prompt();
        for t in [0.0, 0.1, 0.2] {
            ui.frame(info(t), |ui| view(ui, &mut s, &w));
        }
        let paths = ui.key_paths();
        assert!(paths.iter().any(|p| p.starts_with(KEY) && p.ends_with("field-0")), "{paths:?}");
        let alert = ui.rect_of(Ui::<ScreenMsg>::key_for(KEY)).expect("laid out");
        assert!((alert.x + alert.w / 2.0 - 500.0).abs() < 1.0, "centred: {alert:?}");
        for pressed in [true, false] {
            ui.push_input(InputEvent::Key { chord: "Escape".parse().expect("chord"), pressed });
        }
        ui.frame(info(0.3), |ui| view(ui, &mut s, &w));
        let messages: Vec<_> = ui.drain_messages().collect();
        assert!(messages.contains(&send(Msg::Escape)), "{messages:?}");
    }

    /// The client certificate picker is a sheet whose rows choose.
    #[test]
    fn a_list_to_pick_from_is_a_sheet() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Dark));
        let w = window(&config);
        let mut s = prompt();
        if let Some(v) = &mut s.view {
            v.fields.clear();
            v.choices = vec![
                crate::dialogs::ChoiceSpec { title: "CN=Ada".into(), subtitle: "Issued by CA".into() },
                crate::dialogs::ChoiceSpec { title: "CN=Work".into(), subtitle: String::new() },
            ];
            v.selected = Some(0);
        }
        s.fields.clear();
        for t in [0.0, 0.2, 0.5, 1.0] {
            ui.frame(info(t), |ui| view(ui, &mut s, &w));
        }
        let paths = ui.key_paths();
        assert!(paths.iter().any(|p| p.ends_with("choices/choice-1")), "{paths:?}");
        assert!(paths.iter().any(|p| p.ends_with("buttons/button-1")), "{paths:?}");
    }
}

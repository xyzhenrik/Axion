//! The passkey prompt on the kit: a glass popover under the address field (like the password
//! prompt) that asks before a site creates a passkey or signs in with one, with the account
//! password as user verification. The state machine is `crate::passkeys`; this is only what
//! it looks like and what its buttons send.
//!
//! The popover stays until it is answered; Esc and the round close button are "Cancel".
//! Return in the password field confirms.

use axion_i18n::{tr, tr_fmt};
use axion_kit::{Align, ColorRole, ControlSize, Icon, Ink, PaintOp, Response, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::passkeys::{PromptAction, PromptView};

/// The row a button without a row of its own confirms (the first one).
const DEFAULT_ROW: usize = 0;

/// What the prompt sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Msg {
    Cancel,
    /// Create / Continue / Save Anyway, or the passkey at this row.
    Confirm(usize),
}

/// The prompt as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub content: Option<PromptView>,
    /// What is typed in the password field (the browser takes it back after the frame).
    pub password: String,
    /// The password field has yet to take the keyboard.
    pub focus: bool,
}

pub(crate) fn state(b: &Browser) -> State {
    let content = b
        .tabs
        .active()
        .and_then(|t| b.passkeys.borrow().prompt_view(&b.config, &b.passwords.borrow(), t.view));
    let asks = content.as_ref().is_some_and(asks_password);
    State {
        password: if asks { b.passkeys.borrow().prompt_password().to_owned() } else { String::new() },
        focus: asks && b.passkeys.borrow().prompt_wants_focus(),
        content,
    }
}

fn asks_password(content: &PromptView) -> bool {
    matches!(content, PromptView::Create { password: true, .. } | PromptView::SignIn { password: true, .. })
}

/// The prompt's key; the password field is `PROMPT/content/field/password`.
pub(crate) const PROMPT: &str = "passkey-prompt";
const FIELD: &str = "passkey-prompt/content/field/password";

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::PasskeyPrompt(msg)
}

fn glyph(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, size: f32, ink: Ink) {
    let n = ui.element(key).width(size).height(size).shrink(0.0).node();
    ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color: ink });
}

fn head(ui: &mut Ui<ScreenMsg>, title: &str, line: &str) {
    let d = ui.theme().theme.controls.dialogs.clone();
    ui.row("head", |ui| {
        glyph(ui, "symbol", Icon::Person, d.prompt_glyph, ColorRole::Accent.into());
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
            .tooltip(tr("Cancel"))
            .on_click(send(Msg::Cancel));
    })
    .gap(d.line_gap * 2.0)
    .align(Align::Center);
}

pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    let Some(content) = s.content.clone() else { return };
    let anchor = Ui::<ScreenMsg>::key_for(super::toolbar::ADDRESS);
    if ui.rect_of(anchor).is_none() {
        return;
    }
    let anchor = Response { key: anchor, ..Response::default() };
    let mut open = true;
    let password = &mut s.password;
    ui.popover_sticky(PROMPT, &mut open, &anchor, |ui| body(ui, &content, password));
    if !open {
        ui.send(send(Msg::Cancel));
    }
    if s.focus && asks_password(&content) {
        let field = Ui::<ScreenMsg>::key_for(FIELD);
        if ui.rect_of(field).is_some() {
            ui.set_focus(Some(field));
            s.focus = false;
        }
    }
}

fn password_field(ui: &mut Ui<ScreenMsg>, password: &mut String, error: Option<&String>) {
    let d = ui.theme().theme.controls.dialogs.clone();
    ui.row("field", |ui| {
        ui.secure_field("password", password)
            .placeholder(tr("Account password"))
            .on_submit(send(Msg::Confirm(DEFAULT_ROW)))
            .grow(1.0);
    })
    .gap(d.line_gap * 2.0)
    .align(Align::Center);
    if let Some(error) = error {
        ui.label(error).text_role(TextRole::Subheadline).color(ColorRole::Destructive);
    }
}

fn body(ui: &mut Ui<ScreenMsg>, content: &PromptView, password: &mut String) {
    let d = ui.theme().theme.controls.dialogs.clone();
    ui.column("content", |ui| match content {
        PromptView::Create { rp, user, private, password: asks, error } => {
            let line = if user.is_empty() { rp.clone() } else { format!("{user} · {rp}") };
            head(ui, tr("Create a passkey?"), &line);
            ui.label(tr("A passkey signs you in to this site without a site password. It is saved in Passwords on this device."))
                .text_role(TextRole::Subheadline)
                .secondary();
            if *private {
                ui.label(tr("This is a private window: the passkey would stay after the window closes."))
                    .text_role(TextRole::Subheadline)
                    .color(ColorRole::Destructive);
            }
            if *asks {
                password_field(ui, password, error.as_ref());
            }
            ui.row("buttons", |ui| {
                ui.spacer();
                if *private {
                    ui.button("cancel").label(tr("Not Now")).default_button().on_click(send(Msg::Cancel));
                    ui.button("create").label(tr("Save Anyway")).on_click(send(Msg::Confirm(DEFAULT_ROW)));
                } else {
                    ui.button("cancel").label(tr("Cancel")).on_click(send(Msg::Cancel));
                    ui.button("create").label(tr("Create")).default_button().on_click(send(Msg::Confirm(DEFAULT_ROW)));
                }
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
        }
        PromptView::SignIn { rp, accounts, password: asks, error } => {
            head(ui, &tr_fmt!("Sign in to {site} with a passkey?", site = rp), rp);
            if *asks {
                password_field(ui, password, error.as_ref());
            }
            if accounts.is_empty() {
                ui.row("buttons", |ui| {
                    ui.spacer();
                    ui.button("cancel").label(tr("Cancel")).on_click(send(Msg::Cancel));
                    ui.button("continue").label(tr("Continue")).default_button().on_click(send(Msg::Confirm(DEFAULT_ROW)));
                })
                .gap(d.line_gap * 2.0)
                .align(Align::Center);
            } else {
                ui.list("passkeys", |ui| {
                    for (i, name) in accounts.iter().enumerate() {
                        let name = if name.is_empty() { tr("No user name") } else { name.as_str() };
                        ui.list_row(("passkey", i), |ui| {
                            glyph(ui, "symbol", Icon::Person, d.kind_glyph, ColorRole::SecondaryLabel.into());
                            ui.label(name).shrink(1.0);
                        })
                        .on_click(send(Msg::Confirm(i)));
                    }
                });
            }
        }
        PromptView::NoPasskey { rp } => {
            head(ui, tr("No passkey for this site"), rp);
            ui.label(tr("Passwords has no passkey for this site. Security keys are not supported yet."))
                .text_role(TextRole::Subheadline)
                .secondary();
            ui.row("buttons", |ui| {
                ui.spacer();
                ui.button("cancel").label(tr("OK")).default_button().on_click(send(Msg::Cancel));
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
        }
    })
    .width(d.prompt_width)
    .gap(d.gap)
    .align(Align::Stretch);
}

impl Browser {
    /// The password field after a kit frame: what was typed, and that it took the keyboard.
    pub(super) fn passkey_prompt_after_kit(&mut self, s: &State) {
        if s.content.as_ref().is_some_and(asks_password) {
            self.passkeys.borrow_mut().set_prompt_password(&s.password);
            if !s.focus {
                self.passkeys.borrow_mut().prompt_focused();
            }
        }
    }

    pub(super) fn passkey_prompt_message(&mut self, msg: Msg) {
        let action = match msg {
            Msg::Cancel => PromptAction::Cancel,
            Msg::Confirm(i) => PromptAction::Confirm(i),
        };
        self.passkeys_prompt_action(action);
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

    fn contents() -> Vec<PromptView> {
        let rp = || "example.com".to_owned();
        vec![
            PromptView::Create { rp: rp(), user: "ada".into(), private: false, password: true, error: None },
            PromptView::Create {
                rp: rp(),
                user: String::new(),
                private: true,
                password: true,
                error: Some("Wrong password".into()),
            },
            PromptView::SignIn {
                rp: rp(),
                accounts: vec!["ada".into(), String::new()],
                password: true,
                error: None,
            },
            PromptView::SignIn { rp: rp(), accounts: vec![], password: true, error: None },
            PromptView::SignIn { rp: rp(), accounts: vec!["ada".into()], password: false, error: None },
            PromptView::NoPasskey { rp: rp() },
        ]
    }

    fn build(ui: &mut Ui<ScreenMsg>, s: &mut State, w: &WindowView) {
        ui.row("toolbar", |ui| {
            ui.row("content", |ui| {
                ui.element("address").width(400.0).height(32.0);
            })
            .padding(20.0);
        });
        view(ui, s, w);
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
                ScreenMsg::PasskeyPrompt(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn key(ui: &mut Ui<ScreenMsg>, name: &str) {
        for pressed in [true, false] {
            ui.push_input(InputEvent::Key { chord: name.parse().expect("chord"), pressed });
        }
    }

    /// Every variant builds in light and dark, Liquid Glass and Flat (strict mode panics on a
    /// layout or glass rule violation), as a popover under the address field; Esc cancels.
    #[test]
    fn every_prompt_builds_under_the_address_field_and_escape_cancels() {
        let mut flat = Config::default();
        flat.glass.style = axion_config::GlassStyle::Flat;
        for config in [Config::default(), flat] {
            for scheme in [axion_config::Scheme::Light, axion_config::Scheme::Dark] {
                for content in contents() {
                    let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, scheme));
                    let w = window(&config);
                    let mut s = State { content: Some(content.clone()), ..State::default() };
                    frames(&mut ui, &mut s, &w, 0.0, 8);
                    let panel = ui.rect_of(Ui::<ScreenMsg>::key_for(PROMPT)).expect("laid out");
                    let address = ui.rect_of(Ui::<ScreenMsg>::key_for(super::super::toolbar::ADDRESS));
                    let address = address.expect("the address field");
                    assert!(panel.y >= address.y + address.h, "{content:?}: {panel:?} under {address:?}");
                    assert!(panel.w > 200.0 && panel.x >= 0.0 && panel.x + panel.w <= 1000.0, "{panel:?}");
                    let _ = messages(&mut ui);
                    key(&mut ui, "Escape");
                    frames(&mut ui, &mut s, &w, 1.0, 2);
                    assert!(messages(&mut ui).contains(&Msg::Cancel), "{content:?}");
                }
            }
        }
    }

    /// The password field takes the keyboard; Return in it confirms.
    #[test]
    fn the_password_field_has_the_keyboard_and_return_confirms() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let w = window(&config);
        let mut s = State { content: Some(contents()[0].clone()), focus: true, ..State::default() };
        frames(&mut ui, &mut s, &w, 0.0, 6);
        assert_eq!(ui.focused(), Some(Ui::<ScreenMsg>::key_for(FIELD)), "{:?}", ui.key_paths());
        assert!(!s.focus);
        ui.push_input(InputEvent::Text("hunter22".into()));
        frames(&mut ui, &mut s, &w, 1.0, 2);
        assert_eq!(s.password, "hunter22");
        let _ = messages(&mut ui);
        key(&mut ui, "Enter");
        frames(&mut ui, &mut s, &w, 2.0, 2);
        assert!(messages(&mut ui).contains(&Msg::Confirm(0)));
    }

    /// The buttons and rows send their messages.
    #[test]
    fn the_buttons_and_rows_send_their_messages() {
        let config = Config::default();
        let w = window(&config);
        let click = |content: PromptView, suffix: &str, want: Msg| {
            let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
            let mut s = State { content: Some(content), ..State::default() };
            frames(&mut ui, &mut s, &w, 0.0, 6);
            let path = ui.key_paths().into_iter().find(|p| p.ends_with(suffix));
            let path = path.unwrap_or_else(|| panic!("no {suffix} in {:?}", ui.key_paths()));
            let rect = ui.rect_of(Ui::<ScreenMsg>::key_for(&path)).expect("laid out");
            let _ = messages(&mut ui);
            ui.push_input(InputEvent::PointerMoved(rect.center()));
            for pressed in [true, false] {
                ui.push_input(InputEvent::PointerButton {
                    button: axion_kit::PointerButton::Primary,
                    pressed,
                });
                frames(&mut ui, &mut s, &w, 1.0, 2);
            }
            assert!(messages(&mut ui).contains(&want), "{suffix}: wanted {want:?}");
        };
        let all = contents();
        click(all[0].clone(), "create", Msg::Confirm(0));
        click(all[0].clone(), "cancel", Msg::Cancel);
        click(all[1].clone(), "create", Msg::Confirm(0));
        click(all[2].clone(), "passkey-1", Msg::Confirm(1));
        click(all[3].clone(), "continue", Msg::Confirm(0));
        click(all[5].clone(), "close", Msg::Cancel);
    }
}

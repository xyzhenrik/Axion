//! The password prompts on the kit: a glass popover under the address field (arrow on it, like
//! the permission prompt) that offers to fill a saved login, asks for the account password to
//! unlock the vault first, or offers to save or update the login just used. The state machine
//! is `crate::passwords`; this is only what it looks like and what its buttons send.
//!
//! The popover stays until it is answered (a click on the page leaves it open); Esc and the
//! round close button are "Not Now". Return in the password field unlocks.

use axion_i18n::tr;
use axion_kit::{Align, ColorRole, ControlSize, Icon, Ink, PaintOp, Response, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};
use crate::passwords::{HIDDEN, PromptAction, PromptView};

/// What the prompt sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Msg {
    /// The close button, Esc, "Not Now".
    Close,
    Save,
    Unlock,
    /// The saved login at this row.
    Fill(usize),
    /// The eye of the password field.
    Reveal,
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
    let content = b.passwords.borrow().prompt_view();
    let unlock = matches!(content, Some(PromptView::Unlock { .. }));
    State {
        password: if unlock { b.passwords.borrow().prompt_password().to_owned() } else { String::new() },
        focus: unlock && b.passwords.borrow().prompt_wants_focus(),
        content,
    }
}

/// The prompt's key; the password field is `PROMPT/content/field/password`.
pub(crate) const PROMPT: &str = "passwords-prompt";
const FIELD: &str = "passwords-prompt/content/field/password";

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::PasswordsPrompt(msg)
}

/// A symbol of `size` pt in `ink`.
fn glyph(ui: &mut Ui<ScreenMsg>, key: &'static str, icon: Icon, size: f32, ink: Ink) {
    let n = ui.element(key).width(size).height(size).shrink(0.0).node();
    ui.paint(n, PaintOp::Icon { icon, weight: Weight::Regular, size, color: ink });
}

/// The head: the key, a title, a line under it, and the round close button.
fn head(ui: &mut Ui<ScreenMsg>, title: &str, line: &str) {
    let d = ui.theme().theme.controls.dialogs.clone();
    ui.row("head", |ui| {
        glyph(ui, "symbol", Icon::Key, d.prompt_glyph, ColorRole::Accent.into());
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
            .on_click(send(Msg::Close));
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
        ui.send(send(Msg::Close));
    }
    // The password field takes the keyboard when the prompt comes up.
    if s.focus && matches!(content, PromptView::Unlock { .. }) {
        let field = Ui::<ScreenMsg>::key_for(FIELD);
        if ui.rect_of(field).is_some() {
            ui.set_focus(Some(field));
            s.focus = false;
        }
    }
}

fn body(ui: &mut Ui<ScreenMsg>, content: &PromptView, password: &mut String) {
    let d = ui.theme().theme.controls.dialogs.clone();
    ui.column("content", |ui| match content {
        PromptView::Fill { host, users } => {
            head(ui, tr("Fill with Axion"), host);
            ui.list("logins", |ui| {
                for (i, name) in users.iter().enumerate() {
                    let name = if name.is_empty() { tr("No user name") } else { name.as_str() };
                    ui.list_row(("login", i), |ui| {
                        glyph(ui, "symbol", Icon::Key, d.kind_glyph, ColorRole::SecondaryLabel.into());
                        ui.label(name).shrink(1.0);
                        ui.spacer();
                        ui.label(HIDDEN).secondary().shrink(0.0);
                    })
                    .on_click(send(Msg::Fill(i)));
                }
            });
        }
        PromptView::Unlock { host, error, revealed } => {
            head(ui, tr("Unlock to fill"), host);
            ui.row("field", |ui| {
                if *revealed {
                    ui.text_field("password", password)
                        .placeholder(tr("Account password"))
                        .on_submit(send(Msg::Unlock))
                        .grow(1.0);
                } else {
                    ui.secure_field("password", password)
                        .placeholder(tr("Account password"))
                        .on_submit(send(Msg::Unlock))
                        .grow(1.0);
                }
                let (icon, tip) =
                    if *revealed { (Icon::EyeOff, tr("Hide")) } else { (Icon::Eye, tr("Show")) };
                ui.button("reveal").icon(icon).borderless().tooltip(tip).on_click(send(Msg::Reveal));
                ui.button("unlock").label(tr("Unlock")).default_button().on_click(send(Msg::Unlock));
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
            if let Some(error) = error {
                ui.label(error).text_role(TextRole::Subheadline).color(ColorRole::Destructive);
            }
        }
        PromptView::Save { host, username, update, unlocked } => {
            let title = if *update { tr("Change Password?") } else { tr("Save password?") };
            let who = if username.is_empty() { host.clone() } else { format!("{username} · {host}") };
            head(ui, title, &who);
            let save = match (*unlocked, *update) {
                (true, true) => tr("Update"),
                (true, false) => tr("Save"),
                (false, _) => tr("Save…"),
            };
            ui.row("buttons", |ui| {
                ui.spacer();
                ui.button("not-now").label(tr("Not Now")).on_click(send(Msg::Close));
                ui.button("save").label(save).default_button().on_click(send(Msg::Save));
            })
            .gap(d.line_gap * 2.0)
            .align(Align::Center);
        }
    })
    .width(d.prompt_width)
    .gap(d.gap)
    .align(Align::Stretch);
}

/// Esc and the kit's other keys are the popover's own; the browser's side is here.
impl Browser {
    /// The password field after a kit frame: what was typed, and that it took the keyboard.
    pub(super) fn passwords_prompt_after_kit(&mut self, s: &State) {
        if matches!(s.content, Some(PromptView::Unlock { .. })) {
            self.passwords.borrow_mut().set_prompt_password(&s.password);
            if !s.focus {
                self.passwords.borrow_mut().prompt_focused();
            }
        }
    }

    pub(super) fn passwords_prompt_message(&mut self, msg: Msg) {
        match msg {
            Msg::Reveal => self.passwords.borrow_mut().toggle_prompt_reveal(),
            Msg::Close => self.passwords_prompt_action(PromptAction::Close),
            Msg::Save => self.passwords_prompt_action(PromptAction::Save),
            Msg::Unlock => self.passwords_prompt_action(PromptAction::Unlock),
            Msg::Fill(i) => self.passwords_prompt_action(PromptAction::Fill(i)),
        }
        self.kit.invalidate();
        self.idle_redraw_at = None;
    }

    fn passwords_prompt_action(&mut self, action: PromptAction) {
        let outcome = self.passwords.borrow_mut().prompt_action(&self.config, action);
        self.passwords_outcome(outcome);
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
        let host = || "aniworld.to".to_owned();
        vec![
            PromptView::Fill { host: host(), users: vec!["ada".into(), String::new()] },
            PromptView::Unlock { host: host(), error: None, revealed: false },
            PromptView::Unlock { host: host(), error: Some("Wrong password".into()), revealed: true },
            PromptView::Save { host: host(), username: "ada".into(), update: false, unlocked: true },
            PromptView::Save { host: host(), username: "ada".into(), update: true, unlocked: true },
            PromptView::Save { host: host(), username: String::new(), update: false, unlocked: false },
        ]
    }

    /// A toolbar with the address field the prompt hangs from, then the prompt.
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
                ScreenMsg::PasswordsPrompt(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn key(ui: &mut Ui<ScreenMsg>, name: &str) {
        for pressed in [true, false] {
            ui.push_input(InputEvent::Key { chord: name.parse().expect("chord"), pressed });
        }
    }

    /// Every variant builds in light and dark, in Liquid Glass and Flat (strict mode turns a
    /// layout or glass rule violation into a panic), as a popover under the address field.
    #[test]
    fn every_prompt_builds_as_a_popover_under_the_address_field() {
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
                }
            }
        }
    }

    /// The unlock prompt's field takes the keyboard when it comes up; Return in it unlocks.
    #[test]
    fn the_password_field_has_the_keyboard_and_return_unlocks() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let w = window(&config);
        let content = PromptView::Unlock { host: "aniworld.to".into(), error: None, revealed: false };
        let mut s = State { content: Some(content), focus: true, ..State::default() };
        frames(&mut ui, &mut s, &w, 0.0, 6);
        let field = Ui::<ScreenMsg>::key_for(FIELD);
        assert_eq!(ui.focused(), Some(field), "{:?}", ui.key_paths());
        assert!(!s.focus, "the prompt knows the field took the keyboard");
        ui.push_input(InputEvent::Text("hunter22".into()));
        frames(&mut ui, &mut s, &w, 1.0, 2);
        assert_eq!(s.password, "hunter22");
        let _ = messages(&mut ui);
        key(&mut ui, "Enter");
        frames(&mut ui, &mut s, &w, 2.0, 2);
        assert!(messages(&mut ui).contains(&Msg::Unlock));
    }

    /// Esc closes any prompt like the close button ("Not Now").
    #[test]
    fn escape_closes_every_prompt() {
        let config = Config::default();
        for content in contents() {
            let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Dark));
            let w = window(&config);
            let mut s = State { content: Some(content.clone()), ..State::default() };
            frames(&mut ui, &mut s, &w, 0.0, 6);
            let _ = messages(&mut ui);
            key(&mut ui, "Escape");
            frames(&mut ui, &mut s, &w, 1.0, 2);
            assert!(messages(&mut ui).contains(&Msg::Close), "{content:?}");
        }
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
        click(all[0].clone(), "login-0", Msg::Fill(0));
        click(all[0].clone(), "close", Msg::Close);
        click(all[1].clone(), "unlock", Msg::Unlock);
        click(all[1].clone(), "reveal", Msg::Reveal);
        click(all[3].clone(), "save", Msg::Save);
        click(all[3].clone(), "not-now", Msg::Close);
    }
}

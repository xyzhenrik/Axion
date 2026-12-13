//! The lock screen on the kit (E8): the cover over a locked private page (a grey padlock,
//! “Private Browsing” is locked, Unlock) and the password alert (the account's password, the
//! reason the last try failed, Unlock / Cancel). See `crate::lockscreen`.

use axion_compositor::Rect as Frame;
use axion_i18n::{tr, tr_fmt};
use axion_kit::{Align, ColorRole, Icon, PaintOp, Sense, TextRole, Ui, Weight};

use super::{Browser, Msg as ScreenMsg, WindowView};

/// What the lock screen sends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Msg {
    /// The cover's Unlock: the password alert.
    ShowAlert,
    Unlock,
    Cancel,
}

/// The lock screen as shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    /// The cover's place and corner radius.
    pub cover: Option<(Frame, f32)>,
    pub alert: bool,
    pub account: String,
    pub password: String,
    pub error: Option<String>,
}

pub(crate) fn state(b: &Browser) -> State {
    let l = &b.lock_screen;
    State {
        cover: l.cover().map(|f| (f, b.config.layout.page_corner_radius)),
        alert: l.is_alert_open(),
        account: l.account().to_owned(),
        password: if l.is_alert_open() { l.password().to_owned() } else { String::new() },
        error: l.error().map(str::to_owned),
    }
}

fn send(msg: Msg) -> ScreenMsg {
    ScreenMsg::Lock(msg)
}

/// The cover's and the alert's keys.
pub(crate) const COVER: &str = "lock-cover";
pub(crate) const ALERT: &str = "lock-alert";

/// The cover (built under the other kit areas, so the sidebar stays above it): a centred padlock,
/// the title and Unlock; empty while the alert is open.
pub(crate) fn cover(ui: &mut Ui<ScreenMsg>, s: &State, _window: &WindowView) {
    let Some((page, radius)) = s.cover else { return };
    let d = ui.theme().theme.controls.dialogs.clone();
    // While the password alert is up it is the one lock UI: the glass card refracts what lies
    // behind it, so the cover's glyph, title and button would peek out at its edges.
    let show_content = !s.alert;
    ui.column(COVER, |ui| {
        if !show_content {
            return;
        }
        ui.spacer();
        let size = d.lock_glyph;
        let n = ui.element("lock").width(size).height(size).node();
        let ink = ColorRole::TertiaryLabel.into();
        ui.paint(n, PaintOp::Icon { icon: Icon::Lock, weight: Weight::Regular, size, color: ink });
        ui.label(tr("“Private Browsing” is locked")).text_role(TextRole::Title2).secondary();
        ui.button("unlock").label(tr("Unlock")).prominent().on_click(send(Msg::ShowAlert));
        ui.spacer();
    })
    .at([page.origin.x, page.origin.y])
    .width(page.size.x)
    .height(page.size.y)
    .gap(d.gap)
    .align(Align::Center)
    .corner(axion_kit::Corner::Radius(radius))
    .fill(ColorRole::WindowBackground)
    .sense(Sense::CLICK);
}

/// The password alert.
pub(crate) fn view(ui: &mut Ui<ScreenMsg>, s: &mut State, _window: &WindowView) {
    if !s.alert {
        return;
    }
    let a = ui.theme().theme.controls.alert.clone();
    let width = a.width - 2.0 * a.text_inset;
    let mut open = true;
    let mut unlock = false;
    let password = &mut s.password;
    ui.alert(ALERT, &mut open, |al| {
        al.icon_colored(Icon::Lock, ColorRole::Accent);
        al.title(tr("Unlock “Private Browsing”"));
        al.message(&tr_fmt!("Enter the password of “{name}”.", name = s.account));
        al.accessory(|ui| {
            ui.column("accessory", |ui| {
                ui.secure_field("password", password)
                    .placeholder(tr("Password"))
                    .on_submit(send(Msg::Unlock))
                    .fill_width();
                if let Some(error) = &s.error {
                    ui.label(error).text_role(TextRole::Subheadline).color(ColorRole::Destructive);
                }
            })
            .width(width)
            .gap(a.text_gap);
        });
        unlock = al.button(tr("Unlock")).clicked();
        al.button(tr("Cancel")).cancel();
    });
    if unlock {
        ui.send(send(Msg::Unlock));
    } else if !open {
        ui.send(send(Msg::Cancel));
    }
    // The field takes the keyboard when the alert comes up.
    let field = Ui::<ScreenMsg>::key_for(&format!("{ALERT}/text/accessory/password"));
    if ui.focused().is_none() && ui.rect_of(field).is_some() {
        ui.set_focus(Some(field));
    }
}

impl Browser {
    /// The password field after a kit frame.
    pub(super) fn lock_after_kit(&mut self, s: &State) {
        if s.alert && self.lock_screen.is_alert_open() {
            self.lock_screen.set_password(&s.password);
        }
    }

    pub(super) fn lock_message(&mut self, msg: Msg) {
        match msg {
            Msg::ShowAlert => self.show_unlock_alert(),
            Msg::Unlock => self.try_unlock(),
            Msg::Cancel => {
                // A tab waiting to move into the private ones stays where it is.
                self.pending_move = None;
                self.lock_screen.close_alert();
            }
        }
        self.kit.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use axion_config::Config;
    use axion_kit::controls::window_buttons::WindowButtonColors;
    use axion_kit::{FrameInfo, KitTheme};
    use glam::Vec2;

    use super::*;

    /// The cover fills the page; the alert's password field takes the keyboard.
    #[test]
    fn the_cover_fills_the_page_and_the_alert_focuses_its_field() {
        let config = Config::default();
        let mut ui: Ui<ScreenMsg> = Ui::new(KitTheme::from_config(&config, axion_config::Scheme::Light));
        let w = WindowView {
            size: Vec2::new(1000.0, 700.0),
            fullscreen: false,
            button_colors: WindowButtonColors::from_config(&config.window),
        };
        let page = Frame::new(0.0, 52.0, 1000.0, 648.0);
        let mut s =
            State { cover: Some((page, 0.0)), alert: true, account: "Ada".into(), ..State::default() };
        for t in [0.0, 0.2, 0.5] {
            ui.frame(FrameInfo { viewport: [1000.0, 700.0], scale: 1.0, time: t }, |ui| {
                cover(ui, &s, &w);
                view(ui, &mut s, &w);
            });
        }
        let r = ui.rect_of(Ui::<ScreenMsg>::key_for(COVER)).expect("cover");
        assert_eq!((r.y, r.h), (52.0, 648.0));
        // With the alert up, nothing of the cover can peek out from behind the glass card.
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{COVER}/unlock"))).is_none());
        assert!(ui.rect_of(Ui::<ScreenMsg>::key_for(&format!("{COVER}/lock"))).is_none());
        let field = Ui::<ScreenMsg>::key_for(&format!("{ALERT}/text/accessory/password"));
        assert_eq!(ui.focused(), Some(field), "{:?}", ui.key_paths());
    }
}

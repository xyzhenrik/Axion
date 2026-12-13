//! Settings › Account (the row on top of the sidebar, docs/macos plan §6.2): the current
//! account's name, photo and colour, its password, the accounts on this computer (switch,
//! add) and deleting it. Everything here is the browser's state, not `config.toml`: the rows
//! hand it an [`Outcome`].

use axion_config::{ACCENT_SWATCHES, Color};
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::controls::picker::{Hue, Swatch};
use axion_kit::{Align, ColorRole, Icon, Ink, Justify, PaintOp, Role, Sense, TextRole, Ui, Weight, rgba};
use axion_ui::taffy::{LengthPercentageAuto, Position};
use zeroize::Zeroizing;

use super::schema::{Ctx, Pane, PaneId, custom, row_link, section, value_label};
use super::{Msg, Outcome};
use crate::passwords::MIN_MASTER_LENGTH;

/// One account as the list shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountEntry {
    pub id: String,
    pub name: String,
    pub initials: String,
    pub color: Color,
    /// The account this window belongs to.
    pub current: bool,
}

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Account,
        tr_mark("Account"),
        Icon::Person,
        Hue::Blue,
        vec![
            section(
                "profile",
                "",
                vec![
                    custom("account-header", "", header).words("photo picture avatar bild foto"),
                    custom("account-name", tr_mark("Name"), name).words("rename konto"),
                    custom("account-color", tr_mark("Colour"), colour).words("color farbe"),
                ],
            )
            .note(tr_mark("Each account has its own tabs, history, passwords and settings.")),
            section(
                "password",
                tr_mark("Password"),
                vec![custom("account-password", "", password).words("password lock passwort")],
            )
            .note(tr_mark("Unlocks Passwords and private tabs. It can't be recovered if you forget it.")),
            section(
                "accounts",
                tr_mark("Accounts on This Computer"),
                vec![custom("account-list", "", list).words("switch add accounts profile wechseln")],
            )
            .note(tr_mark("Switching opens Axion again in that account.")),
            super::sync::section_rows(),
            section("delete", "", vec![custom("account-delete", "", delete).words("remove account löschen")]),
        ],
    )
}

/// The colours an account can have, with their names.
const COLOURS: [&str; 8] = [
    tr_mark("Blue"),
    tr_mark("Purple"),
    tr_mark("Pink"),
    tr_mark("Red"),
    tr_mark("Orange"),
    tr_mark("Yellow"),
    tr_mark("Green"),
    tr_mark("Graphite"),
];

/// A round avatar: the initials on the account's colour.
fn avatar(ui: &mut Ui<Msg>, key: &'static str, initials: &str, color: Color, side: f32, role: TextRole) {
    let node = ui
        .row(key, |ui| {
            ui.label(initials).text_role(role).color(ColorRole::OnAccent).emphasized();
        })
        .width(side)
        .height(side)
        .shrink(0.0)
        .circle()
        .align(Align::Center)
        .justify(Justify::Center)
        .node();
    ui.paint(node, PaintOp::Fill { color: Ink::Rgba(rgba(color)), inset: 0.0 });
}

/// The account's avatar with its name under it, centred (iOS). Hovering the avatar shows a
/// pencil on a dark veil: a click picks a photo (the file chooser), a right click offers to
/// remove the photo there is.
fn header(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let account = &ctx.data.account;
    let tokens = ui.theme().theme.controls.settings.clone();
    let form = ui.theme().theme.controls.form.clone();
    let name = if account.name.is_empty() { tr("Account") } else { account.name.as_str() };
    let has_photo = account.picture.is_some();
    ui.column("header", |ui| {
        let side = tokens.profile_avatar;
        let key = ui.parent_key().child(&"avatar-button");
        let hovered = ui.state(key).is_some_and(|s| s.is_hovered());
        let button = ui
            .element("avatar-button")
            .width(side)
            .height(side)
            .shrink(0.0)
            .circle()
            .clip()
            .sense(Sense::CLICK | Sense::HOVER | Sense::FOCUS)
            .role(Role::Button)
            .tooltip(tr("Choose Photo…"))
            .children(|ui| {
                if has_photo {
                    let photo = ui.element("photo").width(side).height(side).shrink(0.0).circle().node();
                    ui.paint(photo, PaintOp::Image { id: super::ACCOUNT_PHOTO_IMAGE, opacity: 1.0 });
                } else {
                    avatar(ui, "avatar", &account.initials, account.color, side, TextRole::Title1);
                }
                if hovered {
                    let veil = ui.element("edit").width(side).height(side).circle().node();
                    let style = ui.style_mut(veil);
                    style.position = Position::Absolute;
                    style.inset.left = LengthPercentageAuto::length(0.0);
                    style.inset.top = LengthPercentageAuto::length(0.0);
                    let dark = Ink::Rgba([0.0, 0.0, 0.0, tokens.avatar_edit_veil]);
                    ui.paint(veil, PaintOp::Fill { color: dark, inset: 0.0 });
                    let white = Ink::Rgba([1.0, 1.0, 1.0, 1.0]);
                    let size = side * tokens.avatar_edit_glyph;
                    ui.paint(
                        veil,
                        PaintOp::Icon { icon: Icon::Pencil, weight: Weight::Regular, size, color: white },
                    );
                }
            })
            .on_click(Msg::Run(Outcome::ChooseAccountPhoto));
        let response = button.response();
        ui.context_menu("avatar-menu", &response, |m| {
            if has_photo {
                m.item(tr("Remove Photo")).on_click(Msg::Run(Outcome::RemoveAccountPhoto));
            } else {
                m.item(tr("Choose Photo…")).on_click(Msg::Run(Outcome::ChooseAccountPhoto));
            }
        });
        ui.label(name).text_role(TextRole::Title1).emphasized();
        if let Some(status) = &ctx.data.photo_status {
            ui.label(status).secondary();
        }
    })
    .align(Align::Center)
    .gap(form.header_gap)
    .padding_x(form.row_padding_x)
    .padding_y(form.row_padding_y);
}

const NAME_DRAFT: &str = "account-name";

fn name(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let field_width = ui.theme().theme.controls.settings.field_width;
    let current = ctx.data.account.name.clone();
    let draft = ctx.drafts.entry(NAME_DRAFT).or_insert_with(|| current.clone());
    let mut save = false;
    ui.text_field("field", draft).width(field_width).on_submit(Msg::Submit(NAME_DRAFT));
    if draft.trim() != current {
        save = row_link(ui, "save", tr("Rename"));
    }
    if (save || ctx.submitted == Some(NAME_DRAFT)) && !draft.trim().is_empty() && draft.trim() != current {
        let name = draft.trim().to_owned();
        ctx.drafts.remove(NAME_DRAFT);
        ui.send(Msg::Run(Outcome::RenameAccount(name)));
    }
}

fn colour(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let before = ACCENT_SWATCHES.iter().position(|c| *c == ctx.data.account.color).unwrap_or(usize::MAX);
    let mut i = before;
    // The chosen colour's name is the row's grey value text, left of the dots (as in
    // Appearance): the row keeps its height and the dots stay right-aligned.
    if let Some(label) = COLOURS.get(before) {
        ui.label(tr(label)).text_role(TextRole::FormValue).secondary().shrink(1.0);
    }
    let mut dots = ui.accent_dots("dots", &mut i).captions(false);
    for (n, (color, label)) in ACCENT_SWATCHES.iter().zip(COLOURS).enumerate() {
        dots = dots.dot(n, Swatch::Color(*color), tr(label));
    }
    drop(dots);
    if i != before
        && let Some(&color) = ACCENT_SWATCHES.get(i)
    {
        ui.send(Msg::Run(Outcome::AccountColor(color)));
    }
}

/// The password fields' drafts.
const CURRENT: &str = "account-password-current";
const NEW: &str = "account-password-new";
const REPEAT: &str = "account-password-repeat";
/// What was wrong with the last try (shown until the next one).
const PROBLEM: &str = "account-password-problem";

/// Set the password (or change it): the fields, the button and the last result.
fn password(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let field_width = ui.theme().theme.controls.settings.field_width;
    let has_password = ctx.data.account.has_password;
    let field = |ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, key: &'static str, label: &str, hint: &str| {
        let text = ctx.drafts.entry(key).or_default();
        ui.form_row(key, label, |ui| {
            ui.secure_field("field", text).placeholder(hint).width(field_width);
        });
    };
    if has_password {
        field(ui, ctx, CURRENT, tr("Current password"), tr("Required"));
    }
    let hint = tr_fmt!("At least {count} characters", count = MIN_MASTER_LENGTH);
    field(ui, ctx, NEW, tr("New password"), &hint);
    field(ui, ctx, REPEAT, tr("Repeat new password"), tr("Repeat it"));
    let status = ctx.drafts.get(PROBLEM).cloned().or_else(|| ctx.data.account_status.clone());
    if let Some(status) = &status {
        ui.form_row("status", "", |ui| value_label(ui, status));
    }
    let title = if has_password { tr("Change Password") } else { tr("Set Password") };
    let set = ui.form_action_row("set", title).clicked();
    if !set {
        return;
    }
    let take = |ctx: &mut Ctx<'_>, key| Zeroizing::new(ctx.drafts.remove(key).unwrap_or_default());
    let current = has_password.then(|| take(ctx, CURRENT));
    let (new, repeat) = (take(ctx, NEW), take(ctx, REPEAT));
    let problem = password_problem(current.as_deref().map(String::as_str), &new, &repeat);
    match problem {
        Some(problem) => {
            ctx.drafts.insert(PROBLEM, problem);
        }
        None => {
            ctx.drafts.remove(PROBLEM);
            ui.send(Msg::Run(Outcome::SetAccountPassword { current, new }));
        }
    }
    ui.invalidate();
}

/// What is wrong with a new password (`current`: `None` when there is none yet).
fn password_problem(current: Option<&str>, new: &str, repeat: &str) -> Option<String> {
    if current.is_some_and(str::is_empty) {
        Some(tr("Enter the current password first.").to_owned())
    } else if new.chars().count() < MIN_MASTER_LENGTH {
        Some(tr_fmt!("Use at least {count} characters.", count = MIN_MASTER_LENGTH))
    } else if new != repeat {
        Some(tr("The new passwords don't match.").to_owned())
    } else {
        None
    }
}

const ADD_DRAFT: &str = "account-add";

/// Every account (this one marked, the others with Switch), then a row to add one.
fn list(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let tokens = ui.theme().theme.controls.settings.clone();
    let form = ui.theme().theme.controls.form.clone();
    for (i, account) in ctx.data.accounts.iter().enumerate() {
        ui.row(("account", i), |ui| {
            avatar(ui, "avatar", &account.initials, account.color, tokens.list_avatar, TextRole::Footnote);
            ui.label(&account.name).text_role(TextRole::FormTitle).grow(1.0).shrink(1.0);
            if account.current {
                value_label(ui, tr("This account"));
            } else if row_link(ui, "switch", tr("Switch")) {
                ui.send(Msg::Run(Outcome::SwitchAccount(account.id.clone())));
            }
        })
        .align(Align::Center)
        .min_height(form.row_height)
        .padding_x(form.row_padding_x)
        .padding_y(form.row_padding_y)
        .gap(form.control_gap);
    }
    let draft = ctx.drafts.entry(ADD_DRAFT).or_default();
    let mut add = false;
    ui.form_row("add", tr("New account"), |ui| {
        ui.text_field("field", draft)
            .placeholder(tr("Name"))
            .width(tokens.field_width)
            .on_submit(Msg::Submit(ADD_DRAFT));
        add = row_link(ui, "add", tr("Add"));
    });
    if (add || ctx.submitted == Some(ADD_DRAFT)) && !draft.trim().is_empty() {
        let name = draft.trim().to_owned();
        ctx.drafts.remove(ADD_DRAFT);
        ui.send(Msg::Run(Outcome::AddAccount(name)));
    }
}

const DELETE_DRAFT: &str = "account-delete";

/// Delete this account (asks first); the only one can't be.
fn delete(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    if ctx.data.account.count <= 1 {
        ui.form_row("only", tr("The only account can't be deleted."), |_| {});
        return;
    }
    let mut ask = ctx.drafts.contains_key(DELETE_DRAFT);
    if ui.form_destructive_row("delete", tr("Delete Account…")).clicked() {
        ask = true;
    }
    let mut confirmed = false;
    let name = ctx.data.account.name.clone();
    ui.alert("confirm-delete", &mut ask, |alert| {
        alert.icon(Icon::Warning);
        alert.title(&tr_fmt!("Delete “{name}”?", name = name.as_str()));
        alert.message(tr(
            "Its tabs, history, bookmarks, passwords, website data and settings are removed. Axion then opens another account.",
        ));
        if alert.button(tr("Delete")).destructive().clicked() {
            confirmed = true;
        }
        alert.button(tr("Cancel")).cancel();
    });
    if confirmed {
        ask = false;
        ui.send(Msg::Run(Outcome::DeleteAccount));
    }
    if ask {
        ctx.drafts.insert(DELETE_DRAFT, String::new());
    } else {
        ctx.drafts.remove(DELETE_DRAFT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_problems() {
        assert!(password_problem(Some(""), "longenough", "longenough").is_some());
        assert!(password_problem(None, "short", "short").is_some());
        assert!(password_problem(None, "longenough", "different").is_some());
        assert!(password_problem(None, "longenough", "longenough").is_none());
        assert!(password_problem(Some("old"), "longenough", "longenough").is_none());
    }

    #[test]
    fn every_colour_has_a_name() {
        assert_eq!(COLOURS.len(), ACCENT_SWATCHES.len());
    }
}

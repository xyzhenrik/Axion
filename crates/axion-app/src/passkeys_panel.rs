//! The Passkeys category of the Passwords panel (`passwords_panel.rs`): the vault's passkeys,
//! searched, shown and deleted. Nothing secret is ever shown or copied (a passkey's private key
//! only goes to the authenticator, for a sign-in the user confirmed), and passkeys are not
//! exported: they stay on this device.

use axion_i18n::tr;
use axion_kit::controls::picker::Hue;
use axion_kit::{ColorRole, Corner, Icon, Ink, Justify, PaintOp, TextAlign, TextRole, Ui};
use axion_vault::{PasskeyEntry, Vault};

use crate::passwords_panel::Msg;

/// The passkeys matching the search, by site and account (empty while locked).
pub fn list<'a>(vault: Option<&'a Vault>, query: &str) -> Vec<&'a PasskeyEntry> {
    vault
        .filter(|v| v.is_unlocked())
        .map(|v| v.passkeys().iter().filter(|p| p.data.matches(query)).collect())
        .unwrap_or_default()
}

pub fn count(vault: Option<&Vault>) -> usize {
    vault.filter(|v| v.is_unlocked()).map_or(0, |v| v.passkeys().len())
}

pub fn get<'a>(vault: Option<&'a Vault>, id: &str) -> Option<&'a PasskeyEntry> {
    vault.filter(|v| v.is_unlocked())?.passkey(id)
}

/// The tile in front of a row: the passkey glyph on a steady colour.
fn icon(ui: &mut Ui<Msg>, side: f32) {
    let radius = side * ui.theme().theme.controls.passwords.icon_radius_share;
    let colors = ui.theme().theme.colors;
    let node = ui
        .element("icon")
        .width(side)
        .height(side)
        .corner(Corner::Radius(radius))
        .justify(Justify::Center)
        .node();
    ui.paint(
        node,
        PaintOp::Fill { color: Ink::Rgba(axion_kit::rgba(Hue::Indigo.color(&colors))), inset: 0.0 },
    );
    let size = side * ui.theme().theme.controls.sidebar.icon_glyph_share;
    let white = Ink::Rgba(axion_kit::rgba(colors.on_accent));
    ui.paint(node, PaintOp::Icon { icon: Icon::Person, weight: axion_kit::Weight::Fill, size, color: white });
}

/// The list's rows.
pub fn rows(
    ui: &mut Ui<Msg>,
    list: &[&PasskeyEntry],
    selected: Option<&str>,
    t: &axion_config::PasswordsWindow,
) {
    for (i, entry) in list.iter().enumerate() {
        let on = selected == Some(entry.id.as_str());
        if i > 0 {
            let width = ui.theme().theme.controls.form.separator_width;
            let after_selected = selected == Some(list[i - 1].id.as_str());
            ui.row(("sep", i as u64), |ui| {
                ui.element("inset").width(t.row_padding + t.row_icon + t.row_gap);
                if !on && !after_selected {
                    ui.element("line").height(width).grow(1.0).fill(ColorRole::Separator);
                }
            })
            .height(width);
        }
        let (text, secondary) = if on {
            (ColorRole::OnAccent, ColorRole::OnAccent)
        } else {
            (ColorRole::Label, ColorRole::SecondaryLabel)
        };
        let mut b = ui
            .row(format!("passkey-{}", entry.id), |ui| {
                icon(ui, t.row_icon);
                ui.column("texts", |ui| {
                    ui.label(&entry.data.rp_id).emphasized().color(text);
                    let subtitle = entry.data.subtitle();
                    if !subtitle.is_empty() {
                        ui.label(&subtitle).text_role(TextRole::Subheadline).color(secondary);
                    }
                })
                .grow(1.0);
            })
            .height(t.row_height)
            .padding_x(t.row_padding)
            .gap(t.row_gap)
            .corner(Corner::Radius(t.row_radius))
            .on_click(Msg::Select(entry.id.clone()));
        if on {
            b = b.fill(ColorRole::Accent);
        }
        let node = b.node();
        drop(b);
        if !on {
            axion_kit::controls::common::shine(ui, node, axion_kit::Shine::Own);
        }
    }
}

fn date(seconds: i64) -> String {
    if seconds <= 0 {
        return tr("Never").to_owned();
    }
    jiff::Timestamp::from_second(seconds)
        .map(|t| t.strftime("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

/// The details of one passkey: site, account, dates, and Delete.
pub fn detail(ui: &mut Ui<Msg>, entry: &PasskeyEntry, t: &axion_config::PasswordsWindow) {
    ui.row("heading", |ui| {
        icon(ui, t.detail_icon);
        ui.label(&entry.data.rp_id).text_role(TextRole::Title1).emphasized().shrink(1.0);
    })
    .gap(t.detail_gap);
    ui.form_section("fields", |ui| {
        ui.form_row("site", tr("Website"), |ui| {
            ui.label(&entry.data.rp_id).secondary().align_text(TextAlign::End).shrink(1.0);
        });
        if !entry.data.user_name.is_empty() {
            ui.form_row("user", tr("User Name"), |ui| {
                ui.label(&entry.data.user_name).secondary().align_text(TextAlign::End).shrink(1.0);
            });
        }
        if !entry.data.user_display_name.is_empty() && entry.data.user_display_name != entry.data.user_name {
            ui.form_row("display", tr("Name"), |ui| {
                ui.label(&entry.data.user_display_name).secondary().align_text(TextAlign::End).shrink(1.0);
            });
        }
        ui.form_row("created", tr("Created"), |ui| {
            ui.label(&date(entry.created)).secondary();
        });
        ui.form_row("used", tr("Last Used"), |ui| {
            ui.label(&date(entry.data.last_used)).secondary();
        });
    })
    .note(tr("The passkey's key never leaves Axion and is not exported. Signing in with it asks first."));
    ui.row("delete-row", |ui| {
        ui.button("delete").label(tr("Delete…")).destructive().on_click(Msg::AskDelete);
    });
}

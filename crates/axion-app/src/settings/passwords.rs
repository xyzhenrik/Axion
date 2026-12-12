//! Settings › Passwords (docs/macos plan §6.2): offering to save and filling in, and the way to
//! the Passwords panel. The saved passwords, import and export live in that panel (Apple
//! Passwords style), not here: "Open Passwords…" hands the browser [`Outcome::OpenPasswords`].

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use super::Outcome;
use super::schema::{Pane, PaneId, bind, button, section, switch};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Passwords,
        tr_mark("Passwords"),
        Icon::Key,
        Hue::Graphite,
        vec![
            section(
                "open",
                "",
                vec![
                    button(
                        "open-passwords",
                        tr_mark("Saved passwords"),
                        tr_mark("Open Passwords…"),
                        || Outcome::OpenPasswords,
                    )
                    .words("passwörter kennwörter logins import export vault"),
                ],
            ),
            section(
                "fill",
                "",
                vec![
                    switch(tr_mark("Offer to save passwords"), bind!(passwords.offer_to_save))
                        .words("speichern save login"),
                    switch(tr_mark("Fill in passwords"), bind!(passwords.autofill))
                        .words("autofill ausfüllen automatisch"),
                ],
            ),
        ],
    )
}

//! Settings › Account › Sync: optional encrypted sync through a folder you choose (the
//! `axion-sync` crate). The folder, the passphrase (kept in memory only), what is synced, the
//! status and Sync Now / Stop Syncing. The state itself lives in the browser; these rows hand
//! it a [`SyncRequest`] and show a [`SyncView`].

use axion_i18n::{tr, tr_mark};
use axion_kit::{Align, ColorRole, TextRole, Ui};
use zeroize::Zeroizing;

use super::schema::{Ctx, Section, bind, button, custom, row_link, section, switch, value_label};
use super::{Msg, Outcome};

/// What a row asks of the browser.
pub enum SyncRequest {
    /// Pick the sync folder with the desktop's chooser.
    ChooseFolder,
    /// The passphrase typed in (never stored).
    SetPassphrase(Zeroizing<String>),
    SyncNow,
    /// Forget the folder and the passphrase; the files stay where they are.
    Stop,
}

/// The status line under the switches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncView {
    pub text: String,
    pub error: bool,
    /// The passphrase is known (in memory) in this run.
    pub passphrase_set: bool,
    /// This device has not synced before: the passphrase is asked twice.
    pub first_time: bool,
}

pub fn section_rows() -> Section {
    section(
        "sync",
        tr_mark("Sync"),
        vec![
            custom("sync.folder", tr_mark("Sync folder"), folder)
                .words("sync folder syncthing nextcloud usb ordner"),
            custom("sync.passphrase", "", passphrase).when(|c, _| !c.sync.folder.is_empty()),
            switch(tr_mark("Bookmarks"), bind!(sync.bookmarks)).when(|c, _| !c.sync.folder.is_empty()),
            switch(tr_mark("History"), bind!(sync.history)).when(|c, _| !c.sync.folder.is_empty()),
            switch(tr_mark("Settings"), bind!(sync.settings)).when(|c, _| !c.sync.folder.is_empty()),
            custom("sync.status", "", status)
                .when(|c, d| !c.sync.folder.is_empty() && !d.sync.text.is_empty()),
            button("sync.now", tr_mark("Sync Now"), tr_mark("Sync Now"), || {
                Outcome::Sync(SyncRequest::SyncNow)
            })
            .when(|c, d| !c.sync.folder.is_empty() && d.sync.passphrase_set),
            custom("sync.stop", "", stop).when(|c, _| !c.sync.folder.is_empty()),
        ],
    )
    .note(tr_mark("Files are encrypted with your passphrase, which is never stored. No server, no account."))
}

/// The folder's path (or "None") and the link that chooses one.
fn folder(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let path = ctx.config.sync.folder.clone();
    if path.is_empty() {
        value_label(ui, tr("None"));
    } else {
        ui.label(&path).text_role(TextRole::Subheadline).secondary().shrink(1.0);
    }
    if row_link(ui, "choose", tr("Choose…")) {
        ui.send(Msg::Run(Outcome::Sync(SyncRequest::ChooseFolder)));
    }
}

const PASS: &str = "sync-passphrase";
const REPEAT: &str = "sync-passphrase-repeat";
const PROBLEM: &str = "sync-passphrase-problem";

/// The passphrase fields, until it is known in this run.
fn passphrase(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    if ctx.data.sync.passphrase_set {
        ui.form_row("known", tr("Passphrase"), |ui| value_label(ui, tr("Entered for this session")));
        return;
    }
    let field_width = ui.theme().theme.controls.settings.field_width;
    let first = ctx.data.sync.first_time;
    let field = |ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>, key: &'static str, label: &str, hint: &str| {
        let text = ctx.drafts.entry(key).or_default();
        ui.form_row(key, label, |ui| {
            ui.secure_field("field", text).placeholder(hint).width(field_width).on_submit(Msg::Submit(PASS));
        });
    };
    field(ui, ctx, PASS, tr("Passphrase"), tr("Sync passphrase"));
    if first {
        field(ui, ctx, REPEAT, tr("Repeat passphrase"), tr("Repeat it"));
    }
    if let Some(problem) = ctx.drafts.get(PROBLEM).cloned() {
        ui.form_row("problem", "", |ui| {
            ui.label(&problem).text_role(super::schema::VALUE_ROLE).color(ColorRole::Destructive);
        });
    }
    let go = ui.form_action_row("set", tr("Use Passphrase")).clicked() || ctx.submitted == Some(PASS);
    if !go {
        return;
    }
    let pass = Zeroizing::new(ctx.drafts.remove(PASS).unwrap_or_default());
    let repeat = Zeroizing::new(ctx.drafts.remove(REPEAT).unwrap_or_default());
    match passphrase_problem(&pass, &repeat, first) {
        Some(problem) => {
            ctx.drafts.insert(PROBLEM, problem);
        }
        None => {
            ctx.drafts.remove(PROBLEM);
            ui.send(Msg::Run(Outcome::Sync(SyncRequest::SetPassphrase(pass))));
        }
    }
    ui.invalidate();
}

/// The shortest passphrase accepted.
pub const MIN_PASSPHRASE: usize = 8;

/// What is wrong with a passphrase typed in (`first`: it is asked twice).
pub fn passphrase_problem(pass: &str, repeat: &str, first: bool) -> Option<String> {
    if pass.chars().count() < MIN_PASSPHRASE {
        Some(axion_i18n::tr_fmt!("Use at least {count} characters.", count = MIN_PASSPHRASE))
    } else if first && pass != repeat {
        Some(tr("The passphrases don't match.").to_owned())
    } else {
        None
    }
}

fn status(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let view = ctx.data.sync.clone();
    ui.form_row("status", tr("Status"), |ui| {
        if view.error {
            ui.label(&view.text)
                .text_role(super::schema::VALUE_ROLE)
                .color(ColorRole::Destructive)
                .shrink(1.0);
        } else {
            value_label(ui, &view.text);
        }
    })
    .align(Align::Center);
}

fn stop(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    if ui.form_destructive_row("stop", tr("Stop Syncing")).clicked() {
        ui.send(Msg::Run(Outcome::Sync(SyncRequest::Stop)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passphrases_must_be_long_and_match_the_first_time() {
        assert!(passphrase_problem("short", "short", false).is_some());
        assert!(passphrase_problem("long enough", "different", true).is_some());
        assert!(passphrase_problem("long enough", "long enough", true).is_none());
        assert!(passphrase_problem("long enough", "", false).is_none());
    }
}

//! Settings › About Axion (docs/macos plan §6.2): the version, Software Update (state, the
//! running install, release notes and its buttons), the update preferences, the welcome tour
//! and a Licences sub-page. The update source (`updates.repository`) is config-only.

use axion_config::UpdateChannel;
use axion_i18n::{tr, tr_fmt, tr_mark};
use axion_kit::controls::picker::Hue;
use axion_kit::{Align, Icon, PaintOp, TextRole, Ui};

use super::schema::{
    Ctx, Pane, PaneId, bind, button, custom, icon_tile, page, popup, section, switch, value_label,
};
use super::{Msg, Outcome};
use crate::update::{AboutInfo, AboutState, InstallMode, Phase, Rollback, RunInfo};

/// The Licences sub-page's key.
pub const LICENCES: &str = "licences";

/// Axion's own licence and the notices of code it ported (shown on the Licences page).
const LICENSE: &str = include_str!("../../../../LICENSE");
const THIRD_PARTY: &str = include_str!("../../../../THIRD_PARTY_LICENSES");

pub fn pane() -> Pane {
    Pane::new(
        PaneId::About,
        tr_mark("About Axion"),
        Icon::Info,
        Hue::Graphite,
        vec![
            section("version", "", vec![custom("about-version", "", version).words("version build about")]),
            section(
                "software-update",
                tr_mark("Software Update"),
                vec![custom("update-status", "", software_update).words("update upgrade release notes")],
            ),
            section(
                "updates",
                "",
                vec![
                    switch(tr_mark("Check for updates automatically"), bind!(updates.auto_check_on_start)),
                    popup(
                        tr_mark("Update channel"),
                        bind!(updates.channel),
                        vec![
                            (UpdateChannel::Stable, tr_mark("Releases")),
                            (UpdateChannel::Prerelease, tr_mark("Releases and Pre-releases")),
                        ],
                    )
                    .words("beta prerelease"),
                    switch(tr_mark("Require signed updates"), bind!(updates.require_signature))
                        .words("signature signed verify ed25519 security"),
                    switch(tr_mark("Require checksums for updates"), bind!(updates.require_checksum))
                        .words("checksum sha256 verify security"),
                ],
            )
            .note(tr_mark("Checking sends only a request for the newest release.")),
            section(
                "tour",
                "",
                vec![button("welcome-tour", tr_mark("Welcome tour"), tr_mark("Show Welcome Tour"), || {
                    Outcome::ShowWelcomeTour
                })],
            ),
            section(
                "logs",
                "",
                vec![
                    button("show-logs", tr_mark("Log files"), tr_mark("Show Logs"), || Outcome::ShowLogs)
                        .words("log logs diagnostics crash troubleshooting support"),
                    button("copy-diagnostics", tr_mark("Diagnostics"), tr_mark("Copy Diagnostics"), || {
                        Outcome::CopyDiagnostics
                    })
                    .words("log logs diagnostics gpu support copy"),
                ],
            )
            .note(tr_mark("The logs stay on this computer. Axion never sends them anywhere.")),
            section(
                "licences",
                "",
                vec![custom("licence-texts", "", licences).words("license licence lizenz")],
            )
            .page(LICENCES),
        ],
    )
    .pages(vec![page(LICENCES, tr_mark("Licences"))])
}

/// The app's icon, name, version and how it is installed.
fn version(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let fallback = AboutInfo::default();
    let about = ctx.data.about.as_ref().unwrap_or(&fallback);
    let tokens = ui.theme().theme.controls.settings.clone();
    let form = ui.theme().theme.controls.form.clone();
    let version = if about.build.is_empty() {
        tr_fmt!("Version {version}", version = about.version.as_str())
    } else {
        tr_fmt!("Version {version} ({build})", version = about.version.as_str(), build = about.build.as_str())
    };
    ui.column("about", |ui| {
        let side = tokens.about_icon;
        if about.icon.is_some() {
            // The logo stands free, with its own glow: no plate behind it.
            let icon = ui.element("logo").width(side).height(side).shrink(0.0).node();
            ui.paint(icon, PaintOp::Image { id: super::ABOUT_ICON_IMAGE, opacity: 1.0 });
        } else {
            icon_tile(ui, "icon", Icon::Globe, Hue::Blue, side, tokens.header_icon_radius);
        }
        ui.label("Axion").text_role(TextRole::Title1).emphasized();
        ui.label(&version).text_role(TextRole::FormValue).secondary();
        if let Some(newer) = &about.pending_restart {
            ui.label(&tr_fmt!(
                "Axion {version} is installed. Restart Axion to finish the update.",
                version = newer.as_str()
            ))
            .secondary();
        }
    })
    .align(Align::Center)
    .gap(form.label_gap)
    .padding_x(form.row_padding_x)
    .padding_y(form.row_padding_y);
}

/// What the updater says, and what can be done about it.
fn status_text(state: &AboutState) -> String {
    match state {
        AboutState::NoSource => tr("No update source is set").to_owned(),
        AboutState::NeverChecked => tr("Not checked yet").to_owned(),
        AboutState::Checking => tr("Checking for updates…").to_owned(),
        AboutState::UpToDate => tr("Axion is up to date").to_owned(),
        AboutState::Available { version, prerelease: false } => {
            tr_fmt!("Axion {version} is available", version = version.as_str())
        }
        AboutState::Available { version, prerelease: true } => {
            tr_fmt!("Axion {version} (pre-release) is available", version = version.as_str())
        }
        AboutState::Installed { version } => {
            tr_fmt!("Axion {version} is installed. Restart to use it.", version = version.as_str())
        }
        AboutState::Error(message) => message.clone(),
    }
}

fn software_update(ui: &mut Ui<Msg>, ctx: &mut Ctx<'_>) {
    let fallback = AboutInfo::default();
    let about = ctx.data.about.as_ref().unwrap_or(&fallback);
    // The running install's newest progress (the browser pushes it), else the last state.
    let run = match (&ctx.data.update_run, &about.run) {
        (Some((live, _)), Some(_)) if live.phase == Phase::Running => Some(live),
        (_, Some(run)) if !run.collapsed => Some(run),
        _ => None,
    };
    if let Some(run) = run {
        run_rows(ui, run);
        return;
    }
    let last =
        if about.last_checked.is_empty() { tr("Never").to_owned() } else { about.last_checked.clone() };
    let row = ui.form_row("status", &status_text(&about.state), |ui| match &about.state {
        AboutState::Checking => {
            ui.spinner("spinner");
        }
        AboutState::NoSource | AboutState::NeverChecked => {}
        _ => value_label(ui, &last),
    });
    if matches!(about.state, AboutState::NoSource) {
        drop(row.subtitle(tr("Set updates.repository in the config file to look for updates.")));
    } else {
        drop(row);
    }
    match &about.state {
        AboutState::Checking | AboutState::NoSource => {}
        AboutState::Installed { .. } => {
            ui.form_action_row("restart", tr("Restart Axion")).on_click(Msg::Run(Outcome::RelaunchNow));
        }
        _ if about.busy => {}
        _ => {
            ui.form_action_row("check", tr("Check Now")).on_click(Msg::Run(Outcome::CheckForUpdates));
        }
    }
    if let Some(path) = &about.read_only {
        ui.form_row("read-only", "", |_| {}).subtitle(&tr_fmt!(
            "Axion is installed in {path}, which it can't write to. Download the new version from the release page.",
            path = path.as_str()
        ));
    }
    if !matches!(about.state, AboutState::Installed { .. }) {
        rollback_rows(ui, about);
    }
    if !matches!(about.state, AboutState::Available { .. }) {
        return;
    }
    if !about.notes.is_empty() {
        ui.form_row("notes", "", |ui| {
            ui.label(&about.notes).text_role(TextRole::Subheadline).shrink(1.0);
        })
        .align_top();
    }
    if about.busy {
        return;
    }
    let (text, outcome) = match about.mode {
        InstallMode::AppImage | InstallMode::Tarball => (tr("Update Now"), Outcome::InstallUpdate),
        InstallMode::Source => (tr("Update from Git"), Outcome::InstallUpdate),
        InstallMode::Other => (tr("Open Release Page"), Outcome::OpenReleasePage),
    };
    ui.form_action_row("update", text).on_click(Msg::Run(outcome));
    if about.mode != InstallMode::Other {
        ui.form_action_row("page", tr("Release Page")).on_click(Msg::Run(Outcome::OpenReleasePage));
    }
    if !about.skipped {
        ui.form_action_row("later", tr("Remind Me Later")).on_click(Msg::Run(Outcome::RemindLater));
        ui.form_action_row("skip", tr("Skip This Version")).on_click(Msg::Run(Outcome::SkipUpdate));
    }
}

/// "Restore Previous Version": the version the last update replaced is still on disk.
fn rollback_rows(ui: &mut Ui<Msg>, about: &AboutInfo) {
    match &about.rollback {
        Rollback::Unavailable => {}
        Rollback::Restored => {
            ui.form_row("rollback", tr("Previous version restored. Restart Axion to use it."), |_| {});
            ui.form_action_row("rollback-restart", tr("Restart Axion"))
                .on_click(Msg::Run(Outcome::RelaunchNow));
        }
        Rollback::Available | Rollback::Failed(_) if about.busy => {}
        Rollback::Available => {
            ui.form_action_row("rollback", tr("Restore Previous Version"))
                .on_click(Msg::Run(Outcome::RollbackUpdate));
        }
        Rollback::Failed(message) => {
            ui.form_row("rollback-failed", "", |_| {})
                .subtitle(&tr_fmt!("Going back failed: {error}", error = message.as_str()));
            ui.form_action_row("rollback", tr("Restore Previous Version"))
                .on_click(Msg::Run(Outcome::RollbackUpdate));
        }
    }
}

/// The install that is running (a bar, the step and the newest output line) or has just ended.
fn run_rows(ui: &mut Ui<Msg>, run: &RunInfo) {
    match run.phase {
        Phase::Running => {
            ui.form_row("run", &run.title, |ui| {
                if run.cancellable {
                    ui.link("cancel", tr("Cancel"))
                        .text_role(super::schema::VALUE_ROLE)
                        .on_click(Msg::Run(Outcome::CancelUpdate));
                }
            });
            ui.form_row("progress", "", |ui| {
                ui.progress("bar", run.progress).grow(1.0);
            })
            .subtitle(&run.status);
            if !run.detail.is_empty() {
                ui.form_row("detail", "", |_| {}).subtitle(&run.detail);
            }
        }
        Phase::Done => {
            ui.form_row("run", &run.title, |ui| {
                ui.link("later", tr("Later"))
                    .text_role(super::schema::VALUE_ROLE)
                    .on_click(Msg::Run(Outcome::DismissUpdate));
                ui.link("restart", tr("Restart Axion"))
                    .text_role(super::schema::VALUE_ROLE)
                    .on_click(Msg::Run(Outcome::RelaunchNow));
            })
            .subtitle(&run.status);
        }
        Phase::Failed => {
            ui.form_row("run", &run.title, |ui| {
                ui.link("close", tr("Close"))
                    .text_role(super::schema::VALUE_ROLE)
                    .on_click(Msg::Run(Outcome::DismissUpdate));
                if run.release_page {
                    ui.link("page", tr("Open Release Page"))
                        .text_role(super::schema::VALUE_ROLE)
                        .on_click(Msg::Run(Outcome::OpenReleasePage));
                }
                ui.link("retry", tr("Try Again"))
                    .text_role(super::schema::VALUE_ROLE)
                    .on_click(Msg::Run(Outcome::RetryUpdate));
            });
            for (i, line) in run.lines.iter().chain(&run.log).enumerate() {
                ui.form_row(("line", i), "", |_| {}).subtitle(line);
            }
        }
        Phase::Idle | Phase::Confirm => {}
    }
}

/// The licence texts, a box each: headings for titled parts, paragraphs as running text.
fn licences(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    let form = ui.theme().theme.controls.form.clone();
    for (n, (title, body)) in [("Axion", LICENSE), ("", THIRD_PARTY)].into_iter().enumerate() {
        ui.column(("licence", n), |ui| {
            if !title.is_empty() {
                ui.label(title).text_role(TextRole::Headline);
            }
            for block in blocks(body) {
                match block {
                    Block::Heading(h) => drop(ui.label(&h).text_role(TextRole::Headline)),
                    Block::Text(t) => drop(ui.label(&t).text_role(TextRole::Subheadline).shrink(1.0)),
                }
            }
        })
        .gap(form.section_gap)
        .padding_x(form.row_padding_x)
        .padding_y(form.row_padding_y);
    }
}

#[derive(Debug, PartialEq)]
enum Block {
    Heading(String),
    Text(String),
}

/// Splits a plain-text licence into headings (a line underlined with `===` or `---`) and
/// paragraphs (their lines joined; indented list items keep their own line).
fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    for para in text.split("\n\n") {
        let lines: Vec<&str> = para.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        let underline = |l: &str| l.len() > 2 && l.trim().chars().all(|c| c == '=' || c == '-');
        let mut text = String::new();
        let mut i = 0;
        while i < lines.len() {
            if lines.get(i + 1).is_some_and(|l| underline(l)) {
                if !text.is_empty() {
                    out.push(Block::Text(std::mem::take(&mut text)));
                }
                out.push(Block::Heading(lines[i].trim().to_owned()));
                i += 2;
                continue;
            }
            let line = lines[i].trim();
            if !text.is_empty() {
                // A list item starts a line of its own.
                text.push(if line.starts_with('*') { '\n' } else { ' ' });
            }
            text.push_str(line);
            i += 1;
        }
        if !text.is_empty() {
            out.push(Block::Text(text));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licence_texts_split_into_headings_and_paragraphs() {
        let b = blocks("Title\n=====\n\nOne\ntwo.\n\nList:\n   * a\n   * b\n");
        assert_eq!(
            b,
            vec![
                Block::Heading("Title".into()),
                Block::Text("One two.".into()),
                Block::Text("List:\n* a\n* b".into())
            ]
        );
        assert!(!blocks(THIRD_PARTY).is_empty());
        assert!(blocks(LICENSE).iter().any(|b| matches!(b, Block::Text(t) if t.contains("MIT"))));
    }

    #[test]
    fn every_state_has_words() {
        for state in [
            AboutState::NoSource,
            AboutState::NeverChecked,
            AboutState::Checking,
            AboutState::UpToDate,
            AboutState::Available { version: "1.0".into(), prerelease: true },
            AboutState::Installed { version: "1.0".into() },
            AboutState::Error("x".into()),
        ] {
            assert!(!status_text(&state).is_empty());
        }
    }
}

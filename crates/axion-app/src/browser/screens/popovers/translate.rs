//! Translate, from its button in the address field: offers the translation, asks before
//! anything is downloaded, shows progress, and restores the original.

use axion_i18n::{tr, tr_fmt};
use axion_kit::{Align, ColorRole, Icon, Ui};

use super::{Msg, ScreenMsg, content, header, note};

const WIDTH: f32 = 360.0;

/// What the popover shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Content {
    /// "Translate this page from German to English?"
    Offer {
        from: String,
        to: String,
        pick: Pick,
    },
    /// Looking up what the translation needs.
    Planning,
    /// Asking for the download of `bytes`.
    Consent {
        from: String,
        to: String,
        bytes: u64,
    },
    Downloading {
        done: u64,
        total: u64,
    },
    Translating {
        from: String,
        percent: u32,
        /// Pieces of text translated of those requested so far (the visible part and what
        /// scrolling has brought within reach).
        done: u32,
        total: u32,
    },
    Translated {
        from: String,
        to: String,
        pick: Pick,
    },
    Failed {
        reason: String,
    },
}

/// The language pair picker: indexes into `axion_translate::lang::LANGUAGES`, and whether the
/// site translates this pair by itself (`None`: nothing to remember it in).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pick {
    pub from: usize,
    pub to: usize,
    pub always: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    PickFrom(usize),
    PickTo(usize),
    /// Translate this pair on the site by itself.
    AlwaysThisSite(bool),
    Translate,
    Download,
    Cancel,
    ShowOriginal,
    NeverThisSite,
    OpenSettings,
}

/// A popover's title, note paragraphs, progress and buttons (action, label, primary).
struct Sections {
    title: String,
    notes: Vec<String>,
    progress: Option<f32>,
    buttons: Vec<(Action, &'static str, bool)>,
}

fn sections(content: &Content) -> Sections {
    let (title, notes, progress, buttons) = match content {
        Content::Offer { .. } => (
            tr("Translate this page?"),
            Vec::new(),
            None,
            vec![
                (Action::NeverThisSite, tr("Never for this site"), false),
                (Action::Translate, tr("Translate this page"), true),
            ],
        ),
        Content::Planning => (
            tr("Getting ready…"),
            vec![tr("Looking up the language data.").to_owned()],
            Some(0.0),
            vec![(Action::Cancel, tr("Cancel"), false)],
        ),
        Content::Consent { from, to, bytes } => (
            tr("Download language data?"),
            vec![
                tr_fmt!(
                    "Translating {from} to {to} needs {size} MB, downloaded once from Mozilla and kept on this computer.",
                    from = from,
                    to = to,
                    size = (bytes / 1_000_000).max(1)
                ),
                tr("The pages you translate never leave it.").to_owned(),
            ],
            None,
            vec![
                (Action::Cancel, tr("Not Now"), false),
                (Action::Download, tr("Download and Translate"), true),
            ],
        ),
        Content::Downloading { done, total } => (
            tr("Downloading language data…"),
            vec![megabytes(*done, *total)],
            Some(fraction(*done, *total)),
            vec![(Action::Cancel, tr("Cancel"), false)],
        ),
        Content::Translating { from, percent, done, total } => (
            tr("Translating…"),
            vec![translating_note(from, *done, *total, *percent)],
            Some(*percent as f32 / 100.0),
            vec![(Action::ShowOriginal, tr("Show Original"), false)],
        ),
        Content::Translated { .. } => (
            tr("Page translated"),
            Vec::new(),
            None,
            vec![
                (Action::NeverThisSite, tr("Never for this site"), false),
                (Action::ShowOriginal, tr("Show Original"), true),
            ],
        ),
        Content::Failed { reason } => (
            tr("Couldn’t translate"),
            vec![reason.clone()],
            None,
            vec![(Action::OpenSettings, tr("Settings"), false), (Action::Translate, tr("Try Again"), true)],
        ),
    };
    Sections { title: title.to_owned(), notes, progress, buttons }
}

pub(super) fn view(ui: &mut Ui<ScreenMsg>, c: &Content) {
    let s = sections(c);
    content(ui, WIDTH, |ui| {
        header(ui, Icon::Translate, ColorRole::Accent.into(), &s.title, None);
        if let Content::Offer { pick, .. } | Content::Translated { pick, .. } = c {
            pair_rows(ui, pick);
        }
        for text in &s.notes {
            note(ui, text);
        }
        if let Some(value) = s.progress {
            ui.progress("progress", Some(value)).fill_width();
        }
        // The buttons at the right, the primary one last (macOS).
        ui.row("buttons", |ui| {
            ui.spacer();
            for (action, label, primary) in &s.buttons {
                let b = ui.button(*label).label(label);
                let b = if *primary { b.default_button() } else { b };
                b.on_click(ScreenMsg::Popover(Msg::Translate(*action)));
            }
        })
        .gap(8.0);
    });
}

fn translating_note(from: &str, done: u32, total: u32, percent: u32) -> String {
    tr_fmt!(
        "From {from}: {done} of {total} ({percent}%)",
        from = from,
        done = done,
        total = total,
        percent = percent
    )
}

/// From and To pickers, and "Always translate" for the site.
fn pair_rows(ui: &mut Ui<ScreenMsg>, pick: &Pick) {
    let names: Vec<&str> = axion_translate::lang::LANGUAGES.iter().map(|(_, n)| tr(n)).collect();
    for (key, label, value, make) in [
        ("from", tr("From"), pick.from, Action::PickFrom as fn(usize) -> Action),
        ("to", tr("To"), pick.to, Action::PickTo as fn(usize) -> Action),
    ] {
        ui.row(key, |ui| {
            ui.label(label).shrink(0.0);
            ui.spacer();
            let mut i = value;
            ui.popup("popup", &mut i, &names);
            if i != value {
                ui.send(ScreenMsg::Popover(Msg::Translate(make(i))));
            }
        })
        .gap(8.0)
        .align(Align::Center);
    }
    if let Some(always) = pick.always {
        ui.row("always", |ui| {
            ui.label(tr("Always translate on this site")).shrink(1.0);
            ui.spacer();
            let mut on = always;
            ui.switch("switch", &mut on).compact();
            if on != always {
                ui.send(ScreenMsg::Popover(Msg::Translate(Action::AlwaysThisSite(on))));
            }
        })
        .gap(8.0)
        .align(Align::Center);
    }
}

fn fraction(done: u64, total: u64) -> f32 {
    if total == 0 { 0.0 } else { (done as f32 / total as f32).clamp(0.0, 1.0) }
}

/// "12 / 40 MB".
fn megabytes(done: u64, total: u64) -> String {
    format!("{} / {} MB", done / 1_000_000, (total / 1_000_000).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_in_megabytes() {
        assert_eq!(megabytes(12_000_000, 40_300_000), "12 / 40 MB");
        assert_eq!(fraction(5, 0), 0.0);
        assert_eq!(fraction(50, 100), 0.5);
    }

    #[test]
    fn the_primary_button_comes_last() {
        let pick = Pick { from: 0, to: 1, always: None };
        let offer = Content::Offer { from: "German".into(), to: "English".into(), pick };
        let s = sections(&offer);
        assert_eq!(s.buttons.last().map(|b| (b.0, b.2)), Some((Action::Translate, true)));
        assert!(sections(&Content::Planning).progress.is_some());
    }
}

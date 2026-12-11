//! Translate, from its button in the address field: offers the translation, asks before
//! anything is downloaded, shows progress, and restores the original.

use axion_i18n::{tr, tr_fmt};
use axion_kit::{ColorRole, Icon, Ui};

use super::{Msg, ScreenMsg, content, header, note};

const WIDTH: f32 = 300.0;

/// What the popover shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Content {
    /// "Translate this page from German to English?"
    Offer {
        from: String,
        to: String,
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
    },
    Failed {
        reason: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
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
    let from_to = |from: &str, to: &str| tr_fmt!("From {from} to {to}.", from = from, to = to);
    let (title, notes, progress, buttons) = match content {
        Content::Offer { from, to } => (
            tr("Translate this page?"),
            vec![from_to(from, to)],
            None,
            vec![
                (Action::NeverThisSite, tr("Never for this site"), false),
                (Action::Translate, tr("Translate"), true),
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
            vec![translating_note(from, *done, *total)],
            Some(*percent as f32 / 100.0),
            vec![(Action::ShowOriginal, tr("Show Original"), false)],
        ),
        Content::Translated { from, to } => (
            tr("Page translated"),
            vec![from_to(from, to)],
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

fn translating_note(from: &str, done: u32, total: u32) -> String {
    tr_fmt!("From {from}: {done} of {total}", from = from, done = done, total = total)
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
        let offer = Content::Offer { from: "German".into(), to: "English".into() };
        let s = sections(&offer);
        assert_eq!(s.buttons.last().map(|b| (b.0, b.2)), Some((Action::Translate, true)));
        assert!(sections(&Content::Planning).progress.is_some());
    }
}

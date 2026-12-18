//! The browser's side of voice search: the microphone buttons of the address field and the start
//! page, the alerts (the download question, its progress, the problems) and putting the words
//! into the field. The state machine is `crate::voice`, the recognition `axion-voice`.

use axion_compositor::Icon;
use axion_i18n::{tr, tr_fmt};
use axion_voice::model::DownloadState;

use super::screens::start_page::Msg as StartMsg;
use super::{AlertAction, AlertView, Browser, Tone};
use crate::voice::{Problem, Settings, Target, Update};

/// Which question or message the shown alert is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AlertKind {
    /// "Download the speech model?"
    Consent,
    /// The download's progress (Cancel).
    Progress,
    /// A problem (OK).
    Problem,
}

/// Megabytes as the alerts say them.
fn megabytes(bytes: u64) -> u64 {
    (bytes as f64 / 1_000_000.0).round() as u64
}

impl Browser {
    /// The microphone buttons are offered (`address.voice_input`, not while locked).
    pub(super) fn voice_shown(&self) -> bool {
        self.config.address.voice_input && !self.is_locked()
    }

    /// The listening state the shown field draws (`Some(listening)`; `None`: no button).
    pub(super) fn voice_button(&self, target: Target) -> Option<bool> {
        self.voice_shown().then(|| self.voice.listening() == Some(target))
    }

    fn voice_settings(&self) -> Settings {
        let language = axion_i18n::language().translation_code();
        Settings::of(&self.config, self.profile_dir.join("voice"), language)
    }

    /// A microphone button, or the `voice_search` key: starts or stops listening for `target`.
    pub(super) fn voice_toggle(&mut self, target: Target) {
        if !self.voice_shown() {
            return;
        }
        let settings = self.voice_settings();
        if let Some(update) = self.voice.toggle(target, &settings) {
            self.voice_apply(update);
        }
        self.kit.invalidate();
    }

    /// The keymap's `voice_search`: listens for the page that is shown (the start page's search
    /// field, else the address field).
    pub(super) fn voice_search_action(&mut self) {
        let target = if self.start_ui.open { Target::Start } else { Target::Address };
        self.voice_toggle(target);
    }

    /// Once per frame while voice input is busy: the words and the state.
    pub(super) fn voice_tick(&mut self) {
        if !self.voice.busy() {
            return;
        }
        let settings = self.voice_settings();
        for update in self.voice.poll(&settings) {
            self.voice_apply(update);
        }
        if self.voice.busy() {
            self.kit.invalidate();
        }
    }

    /// The address field lost the focus (Escape, a click elsewhere) while listening to it: the
    /// user does not want the words any more.
    pub(super) fn voice_address_left(&mut self) {
        if self.voice.listening() == Some(Target::Address) {
            self.voice.cancel();
            self.kit.invalidate();
        }
    }

    fn voice_apply(&mut self, update: Update) {
        match update {
            Update::NeedConsent { bytes } => self.voice_show_consent(bytes),
            Update::Listening(target) => {
                self.close_voice_alert();
                self.voice_put(target, "");
            }
            Update::Partial(target, text) => self.voice_put(target, &text),
            Update::Final(target, text) => {
                self.voice_put(target, &text);
                match target {
                    Target::Address => self.navigate_from_address(&text),
                    Target::Start => self.start_message(StartMsg::Search),
                }
            }
            Update::NoSpeech(target) => {
                if target == Target::Address && self.toolbar_ui.address.is_empty() {
                    self.end_address_editing();
                }
            }
            Update::Downloading(state) => self.voice_show_progress(&state),
            Update::Failed(problem) => self.voice_show_problem(&problem),
        }
        self.kit.invalidate();
    }

    /// Shows `text` in the field `target` (the address field starts editing if it is not).
    fn voice_put(&mut self, target: Target, text: &str) {
        match target {
            Target::Address => {
                if !self.address_editing() {
                    self.edit_address();
                }
                self.set_address_text(text);
            }
            Target::Start => self.start_ui.query = text.to_owned(),
        }
    }

    fn close_voice_alert(&mut self) {
        if self.voice_alert.take().is_some() {
            self.update_alert.close();
        }
    }

    fn voice_show_consent(&mut self, bytes: u64) {
        self.voice_alert = Some(AlertKind::Consent);
        let size = megabytes(bytes);
        self.update_alert.show(AlertView {
            icon: Some(Icon::Microphone),
            title: tr("Download the speech model?").to_owned(),
            lines: vec![
                tr_fmt!(
                    "Voice search runs on this computer: what you say is never sent anywhere. It needs a \
                     speech model ({size} MB) that Axion downloads once from huggingface.co, the official \
                     host of the whisper.cpp models.",
                    size = size
                ),
                tr("The download can be cancelled at any time.").to_owned(),
            ],
            primary: Some((tr("Download").to_owned(), Tone::Accent)),
            secondary: Some(tr("Cancel").to_owned()),
            dismissable: true,
            ..Default::default()
        });
    }

    fn voice_show_progress(&mut self, state: &DownloadState) {
        if matches!(state, DownloadState::Finished) {
            self.close_voice_alert();
            return;
        }
        let spec = crate::voice::model_kind(self.config.voice.model).spec();
        let (progress, status) = match state {
            DownloadState::Downloading { done, total } => (
                state.fraction(),
                Some(tr_fmt!("{done} of {total} MB", done = megabytes(*done), total = megabytes(*total))),
            ),
            DownloadState::Verifying => (Some(1.0), Some(tr("Checking the download…").to_owned())),
            _ => (None, Some(tr_fmt!("Connecting… ({size} MB)", size = megabytes(spec.size)))),
        };
        self.voice_alert = Some(AlertKind::Progress);
        self.update_alert.show(AlertView {
            icon: Some(Icon::Microphone),
            title: tr("Downloading the speech model").to_owned(),
            lines: vec![tr("Voice search starts when it is ready.").to_owned()],
            progress,
            status,
            secondary: Some(tr("Cancel").to_owned()),
            dismissable: true,
            ..Default::default()
        });
    }

    fn voice_show_problem(&mut self, problem: &Problem) {
        let (title, line) = match problem {
            Problem::NoMicrophone => (
                tr("No microphone found"),
                tr("Connect a microphone and try again. Voice search listens to the default input device."),
            ),
            Problem::PermissionDenied => (
                tr("Microphone access denied"),
                tr(
                    "Axion is not allowed to use the microphone. Allow it in your system's sound or privacy settings.",
                ),
            ),
            Problem::DeviceBusy => (
                tr("The microphone is busy"),
                tr("Another program is using the microphone. Close it and try again."),
            ),
            Problem::ModelLoad => (
                tr("The speech model could not be loaded"),
                tr(
                    "Delete the file in the voice folder of your profile; Axion downloads it again next time.",
                ),
            ),
            Problem::Recognition => (
                tr("Voice search stopped"),
                tr("The speech recogniser or the microphone stopped working. Try again."),
            ),
            Problem::NoRecognizer => {
                (tr("Voice search is not available"), tr("This build of Axion has no speech recognition."))
            }
            Problem::DownloadFailed => (
                tr("The download failed"),
                tr("The speech model could not be downloaded. Check your internet connection and try again."),
            ),
            Problem::Damaged => (
                tr("The download was damaged"),
                tr("The speech model did not match its checksum and was deleted. Try again."),
            ),
        };
        self.voice_alert = Some(AlertKind::Problem);
        self.update_alert.show(AlertView {
            icon: Some(Icon::Microphone),
            title: title.to_owned(),
            lines: vec![line.to_owned()],
            primary: Some((tr("OK").to_owned(), Tone::Accent)),
            dismissable: true,
            error: true,
            ..Default::default()
        });
        self.end_address_editing_if_empty();
    }

    fn end_address_editing_if_empty(&mut self) {
        if self.toolbar_ui.address.is_empty() {
            self.end_address_editing();
        }
    }

    /// A button of the voice alert.
    pub(super) fn voice_alert_answered(&mut self, action: AlertAction) {
        let kind = self.voice_alert.take();
        self.update_alert.close();
        match kind {
            Some(AlertKind::Consent) => {
                let settings = self.voice_settings();
                self.voice.consent(action == AlertAction::Primary, &settings);
                if self.voice.downloading() {
                    self.voice_show_progress(&DownloadState::Starting);
                }
            }
            Some(AlertKind::Progress) => self.voice.cancel(),
            Some(AlertKind::Problem) | None => {}
        }
        self.kit.invalidate();
    }
}

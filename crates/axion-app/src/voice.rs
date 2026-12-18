//! Voice search: the microphone button of the address field and the start page's search field.
//!
//! Tap the microphone, speak, the words appear in the field while you talk, and a pause (or a
//! second tap) ends it and searches. Everything runs on this computer (`axion-voice`: Whisper on
//! a model that is downloaded once, after an explicit yes). This module is the small state
//! machine between the button and `axion-voice`; `browser/voice.rs` wires it to the fields and
//! the alerts.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axion_config::{Config, VoiceModel};
use axion_voice::model::{Download, DownloadState, ModelKind};
use axion_voice::session::{Event, Session, SessionParams};
use axion_voice::vad::VadConfig;

/// The field voice input goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// The toolbar's address field.
    Address,
    /// The start page's search field.
    Start,
}

/// What the settings say about voice input, gathered when the button is pressed.
#[derive(Clone, Debug)]
pub(crate) struct Settings {
    pub kind: ModelKind,
    /// Where the models live.
    pub dir: PathBuf,
    pub params: SessionParams,
    pub download_timeout: Duration,
}

/// The model file kind a setting names.
pub(crate) fn model_kind(model: VoiceModel) -> ModelKind {
    match model {
        VoiceModel::Tiny => ModelKind::Tiny,
        VoiceModel::Base => ModelKind::Base,
    }
}

/// The recognition language: `auto`, an ISO 639-1 code, or the interface language.
pub(crate) fn language_code(setting: &str, interface: &'static str) -> Option<String> {
    let setting = setting.trim();
    match setting {
        "" | "follow_ui" => Some(interface.to_owned()),
        "auto" => None,
        code => Some(code.to_ascii_lowercase()),
    }
}

impl Settings {
    /// The settings for one listening session.
    pub(crate) fn of(config: &Config, dir: PathBuf, interface_language: &'static str) -> Self {
        let v = &config.voice;
        let kind = model_kind(v.model);
        Self {
            kind,
            params: SessionParams {
                model_path: kind.path_in(&dir),
                language: language_code(&v.language, interface_language),
                threads: v.threads.max(1),
                partial_interval: Duration::from_millis(u64::from(v.partial_interval_ms.max(200))),
                max_seconds: v.max_seconds,
                vad: VadConfig {
                    margin_db: v.vad_margin_db,
                    min_level_db: v.vad_min_level_db,
                    min_speech_ms: v.vad_min_speech_ms,
                    silence_seconds: config.address.voice_silence_seconds.max(0.2),
                    start_timeout_seconds: config.address.voice_start_timeout_seconds.max(0.5),
                },
            },
            dir,
            download_timeout: Duration::from_secs(u64::from(v.download_timeout_seconds.max(5))),
        }
    }
}

/// Why voice input could not run (the alert says it in words).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    NoMicrophone,
    PermissionDenied,
    DeviceBusy,
    /// The model file could not be loaded.
    ModelLoad,
    Recognition,
    /// This build has no speech recogniser.
    NoRecognizer,
    DownloadFailed,
    /// The downloaded file was not the model.
    Damaged,
}

impl Problem {
    fn of(error: &axion_voice::Error) -> Self {
        use axion_voice::Error as E;
        match error {
            E::NoMicrophone => Self::NoMicrophone,
            E::PermissionDenied => Self::PermissionDenied,
            E::DeviceBusy => Self::DeviceBusy,
            E::ModelMissing(_) | E::ModelLoad(_) => Self::ModelLoad,
            E::NoRecognizer => Self::NoRecognizer,
            E::Download(_) | E::Cancelled | E::Io(_) => Self::DownloadFailed,
            E::Checksum => Self::Damaged,
            E::Audio(_) | E::Recognition(_) => Self::Recognition,
        }
    }
}

/// What happened since the last look.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Update {
    /// The model is missing: ask whether to download it (`bytes` large).
    NeedConsent { bytes: u64 },
    /// Listening began: the microphone is open.
    Listening(Target),
    /// The words so far.
    Partial(Target, String),
    /// Done: search for this.
    Final(Target, String),
    /// Done, nothing was said.
    NoSpeech(Target),
    /// The model download moved on.
    Downloading(DownloadState),
    /// Voice input stopped because of this.
    Failed(Problem),
}

enum Phase {
    Idle,
    /// Waiting for the user's yes to the download.
    Consent(Target),
    Downloading {
        download: Download,
        target: Target,
    },
    Listening {
        session: Session,
        target: Target,
    },
}

/// Voice input state.
pub(crate) struct Voice {
    phase: Phase,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Voice {
    pub(crate) fn new(wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        Self { phase: Phase::Idle, wake }
    }

    fn waker(&self) -> impl Fn() + Send + 'static + use<> {
        let wake = self.wake.clone();
        move || {
            if let Some(wake) = &wake {
                wake();
            }
        }
    }

    /// The microphone is open.
    pub(crate) fn listening(&self) -> Option<Target> {
        match self.phase {
            Phase::Listening { target, .. } => Some(target),
            _ => None,
        }
    }

    /// Whether anything is going on (listening, asking, downloading).
    pub(crate) fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    /// Whether the user is being asked about the download.
    #[cfg(test)]
    pub(crate) fn awaiting_consent(&self) -> bool {
        matches!(self.phase, Phase::Consent(_))
    }

    /// Whether the model is downloading.
    pub(crate) fn downloading(&self) -> bool {
        matches!(self.phase, Phase::Downloading { .. })
    }

    /// The microphone button or the keymap action. Idle: starts listening (or asks for the
    /// model first). Listening: stops, and the text so far becomes final.
    pub(crate) fn toggle(&mut self, target: Target, settings: &Settings) -> Option<Update> {
        match &self.phase {
            Phase::Listening { session, .. } => {
                session.stop();
                None
            }
            Phase::Consent(_) | Phase::Downloading { .. } => None,
            Phase::Idle => {
                if !axion_voice::recognizer_available() {
                    return Some(Update::Failed(Problem::NoRecognizer));
                }
                if !settings.kind.is_installed(&settings.dir) {
                    self.phase = Phase::Consent(target);
                    return Some(Update::NeedConsent { bytes: settings.kind.spec().size });
                }
                Some(self.start_listening(target, settings))
            }
        }
    }

    fn start_listening(&mut self, target: Target, settings: &Settings) -> Update {
        let session = Session::start(settings.params.clone(), self.waker());
        self.phase = Phase::Listening { session, target };
        Update::Listening(target)
    }

    /// The answer to the download question.
    pub(crate) fn consent(&mut self, yes: bool, settings: &Settings) {
        let Phase::Consent(target) = self.phase else { return };
        if !yes {
            self.phase = Phase::Idle;
            return;
        }
        let download =
            Download::start(settings.kind, settings.dir.clone(), settings.download_timeout, self.waker());
        self.phase = Phase::Downloading { download, target };
    }

    /// Cancels whatever is going on (the user closed the alert, switched tabs, pressed Escape).
    /// No result arrives.
    pub(crate) fn cancel(&mut self) {
        if let Phase::Downloading { download, .. } = &self.phase {
            download.cancel();
        }
        // Dropping the session cancels it.
        self.phase = Phase::Idle;
    }

    /// Collects what happened since the last call.
    pub(crate) fn poll(&mut self, settings: &Settings) -> Vec<Update> {
        let mut updates = Vec::new();
        match &self.phase {
            Phase::Listening { session, target } => {
                let target = *target;
                let mut ended = false;
                while let Some(event) = session.try_event() {
                    match event {
                        Event::Listening | Event::SpeechStarted => {}
                        Event::Partial(text) => updates.push(Update::Partial(target, text)),
                        Event::Final(text) => {
                            updates.push(Update::Final(target, text));
                            ended = true;
                        }
                        Event::NoSpeech => {
                            updates.push(Update::NoSpeech(target));
                            ended = true;
                        }
                        Event::Failed(error) => {
                            tracing::warn!("voice input failed: {error}");
                            updates.push(Update::Failed(Problem::of(&error)));
                            ended = true;
                        }
                    }
                }
                if ended {
                    self.phase = Phase::Idle;
                }
            }
            Phase::Downloading { download, target } => {
                let (state, target) = (download.state(), *target);
                match &state {
                    DownloadState::Finished => {
                        updates.push(Update::Downloading(state));
                        updates.push(self.start_listening(target, settings));
                    }
                    DownloadState::Failed(message) => {
                        let problem = if message.contains("checksum") {
                            Problem::Damaged
                        } else {
                            Problem::DownloadFailed
                        };
                        updates.push(Update::Failed(problem));
                        self.phase = Phase::Idle;
                    }
                    DownloadState::Cancelled => self.phase = Phase::Idle,
                    _ => updates.push(Update::Downloading(state)),
                }
            }
            Phase::Idle | Phase::Consent(_) => {}
        }
        updates
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(dir: &std::path::Path) -> Settings {
        Settings::of(&Config::default(), dir.to_path_buf(), "de")
    }

    #[test]
    fn settings_follow_the_config() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.address.voice_silence_seconds = 2.5;
        config.address.voice_start_timeout_seconds = 9.0;
        config.voice.model = VoiceModel::Tiny;
        config.voice.threads = 3;
        config.voice.language = "auto".into();
        let s = Settings::of(&config, dir.path().to_path_buf(), "de");
        assert_eq!(s.kind, ModelKind::Tiny);
        assert_eq!(s.params.threads, 3);
        assert_eq!(s.params.language, None);
        assert_eq!(s.params.vad.silence_seconds, 2.5);
        assert_eq!(s.params.vad.start_timeout_seconds, 9.0);
        assert_eq!(s.params.model_path, dir.path().join("ggml-tiny.bin"));
    }

    #[test]
    fn the_language_setting_resolves() {
        assert_eq!(language_code("follow_ui", "de").as_deref(), Some("de"));
        assert_eq!(language_code("", "fr").as_deref(), Some("fr"));
        assert_eq!(language_code("auto", "de"), None);
        assert_eq!(language_code("EN", "de").as_deref(), Some("en"));
    }

    #[test]
    fn a_missing_model_asks_first_and_declining_goes_back_to_idle() {
        let dir = tempfile::tempdir().unwrap();
        let s = settings(dir.path());
        let mut voice = Voice::new(None);
        let update = voice.toggle(Target::Address, &s);
        assert_eq!(update, Some(Update::NeedConsent { bytes: ModelKind::Base.spec().size }));
        assert!(voice.awaiting_consent() && voice.busy());
        // A second tap while the question is up does nothing.
        assert_eq!(voice.toggle(Target::Address, &s), None);
        voice.consent(false, &s);
        assert!(!voice.busy());
        assert!(voice.poll(&s).is_empty());
    }

    #[test]
    fn cancel_returns_to_idle_from_every_phase() {
        let dir = tempfile::tempdir().unwrap();
        let s = settings(dir.path());
        let mut voice = Voice::new(None);
        voice.toggle(Target::Start, &s);
        voice.cancel();
        assert!(!voice.busy());
    }

    #[test]
    fn problems_map_from_errors() {
        use axion_voice::Error as E;
        assert_eq!(Problem::of(&E::NoMicrophone), Problem::NoMicrophone);
        assert_eq!(Problem::of(&E::Checksum), Problem::Damaged);
        assert_eq!(Problem::of(&E::Download("x".into())), Problem::DownloadFailed);
        assert_eq!(Problem::of(&E::ModelLoad("x".into())), Problem::ModelLoad);
    }
}

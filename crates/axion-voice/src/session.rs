//! One listening session: microphone, speech detector and recogniser on a background thread.
//!
//! Tap the mic: [`Session::start`] begins recording at once and loads the model meanwhile (the
//! audio is kept). While the user talks, a [`Event::Partial`] with the text so far arrives about
//! every `partial_interval`. Listening ends on silence (`silence_seconds` after the last
//! words), on [`Session::stop`] (the second tap), when nothing is said for
//! `start_timeout_seconds`, or after `max_seconds`; the result is one [`Event::Final`] (or
//! [`Event::NoSpeech`], or [`Event::Failed`]). Exactly one of those ends every session, except a
//! [`Session::cancel`], which ends it silently.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use crate::Error;
use crate::capture::Capture;
use crate::recognizer::Recognizer;
use crate::resample::TARGET_RATE;
use crate::transcript::for_field;
use crate::vad::{FRAME_LEN, Vad, VadConfig, VadEvent};

/// What a session reports.
#[derive(Debug)]
pub enum Event {
    /// The microphone is open: the user can talk.
    Listening,
    /// Speech was detected (the UI can show that it hears).
    SpeechStarted,
    /// The words so far (the whole text each time, not a delta).
    Partial(String),
    /// Listening is over; this is the text. Never empty.
    Final(String),
    /// Listening is over and nothing intelligible was said.
    NoSpeech,
    /// Listening failed (no microphone, model missing, ...).
    Failed(Error),
}

/// Everything a session needs, taken from the settings.
#[derive(Clone, Debug)]
pub struct SessionParams {
    /// The Whisper model file.
    pub model_path: PathBuf,
    /// ISO 639-1 code, or `None` for automatic detection.
    pub language: Option<String>,
    /// Threads for the recogniser.
    pub threads: u32,
    /// How often partial text is produced while speaking.
    pub partial_interval: Duration,
    /// Listening ends after this many seconds in any case.
    pub max_seconds: f32,
    /// The speech detector's settings (silence and start timeout included).
    pub vad: VadConfig,
}

/// The flags the owner of a session sets.
#[derive(Debug, Default)]
pub struct Control {
    stop: AtomicBool,
    cancel: AtomicBool,
}

/// A source of 16 kHz mono audio (the microphone, or a fake in tests).
pub trait AudioSource {
    /// Appends what was recorded since the last call.
    fn drain(&mut self, out: &mut Vec<f32>) -> Result<(), Error>;
}

impl AudioSource for Capture {
    fn drain(&mut self, out: &mut Vec<f32>) -> Result<(), Error> {
        Capture::drain(self, out)
    }
}

/// Something that turns audio into text.
pub trait Transcriber {
    /// Text for `audio`; `partial` allows a faster, rougher pass.
    fn transcribe(&mut self, audio: &[f32], partial: bool) -> Result<String, Error>;
}

impl Transcriber for Recognizer {
    fn transcribe(&mut self, audio: &[f32], partial: bool) -> Result<String, Error> {
        Recognizer::transcribe(self, audio, partial)
    }
}

/// A running session. Dropping it cancels it.
pub struct Session {
    events: Receiver<Event>,
    control: Arc<Control>,
}

impl Session {
    /// Starts listening. `wake` is called (from the session thread) after each event, so the
    /// app can poll [`Session::try_event`] on its own thread.
    pub fn start(params: SessionParams, wake: impl Fn() + Send + 'static) -> Self {
        let (tx, events) = channel();
        let control = Arc::new(Control::default());
        let thread_control = Arc::clone(&control);
        let failed_tx = tx.clone();
        let spawned = std::thread::Builder::new().name("voice-session".into()).spawn(move || {
            crate::priority::lower_current_thread();
            run_real(&params, &thread_control, &tx, &wake);
        });
        if let Err(e) = spawned {
            let _ = failed_tx.send(Event::Failed(Error::Io(e)));
        }
        Self { events, control }
    }

    /// The next event, if there is one.
    pub fn try_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// Ends listening as if the user had stopped talking: the final text still arrives.
    pub fn stop(&self) {
        self.control.stop.store(true, Ordering::Relaxed);
    }

    /// Ends listening and drops everything; no more events come.
    pub fn cancel(&self) {
        self.control.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn run_real(params: &SessionParams, control: &Control, tx: &Sender<Event>, wake: &dyn Fn()) {
    let mut emit = |event: Event| {
        let _ = tx.send(event);
        wake();
    };
    if !crate::recognizer_available() {
        emit(Event::Failed(Error::NoRecognizer));
        return;
    }
    if !params.model_path.exists() {
        emit(Event::Failed(Error::ModelMissing(params.model_path.clone())));
        return;
    }
    let mut capture = match Capture::open() {
        Ok(c) => c,
        Err(e) => {
            emit(Event::Failed(e));
            return;
        }
    };
    let load = || Recognizer::load(&params.model_path, params.threads, params.language.as_deref());
    run(params, &mut capture, load, control, &mut emit);
}

/// The listening loop. `emit` receives the events; the audio comes from `source`.
pub fn run<S: AudioSource, T: Transcriber>(
    params: &SessionParams,
    source: &mut S,
    load: impl FnOnce() -> Result<T, Error>,
    control: &Control,
    emit: &mut dyn FnMut(Event),
) {
    emit(Event::Listening);
    // The source records while the model loads; nothing is lost.
    let mut transcriber = match load() {
        Ok(t) => t,
        Err(e) => {
            emit(Event::Failed(e));
            return;
        }
    };
    let rate = TARGET_RATE as usize;
    let max_samples = (params.max_seconds.max(1.0) * rate as f32) as usize;
    let interval_samples = (params.partial_interval.as_secs_f32().max(0.2) * rate as f32) as usize;
    let mut vad = Vad::new(params.vad);
    let mut pcm: Vec<f32> = Vec::new();
    let mut framed = 0usize; // samples already given to the detector
    let mut announced = false;
    let mut last_partial_len = 0usize;
    let mut last_partial_text = String::new();
    let mut end: Option<VadEvent> = None;
    loop {
        if control.cancel.load(Ordering::Relaxed) {
            return;
        }
        let before = pcm.len();
        if let Err(e) = source.drain(&mut pcm) {
            emit(Event::Failed(e));
            return;
        }
        let stopped = control.stop.load(Ordering::Relaxed);
        while pcm.len() >= framed + FRAME_LEN && end.is_none() {
            let event = vad.push_frame(&pcm[framed..framed + FRAME_LEN]);
            framed += FRAME_LEN;
            match event {
                VadEvent::None => {}
                VadEvent::SpeechStarted => {
                    announced = true;
                    emit(Event::SpeechStarted);
                }
                VadEvent::SpeechEnded | VadEvent::TimedOut => end = Some(event),
            }
        }
        let too_long = pcm.len() >= max_samples;
        if end.is_some() || stopped || too_long {
            if end == Some(VadEvent::TimedOut) || !announced {
                emit(Event::NoSpeech);
                return;
            }
            let audio = speech_audio(&pcm, &vad, true);
            if audio.is_empty() {
                emit(Event::NoSpeech);
                return;
            }
            if control.cancel.load(Ordering::Relaxed) {
                return;
            }
            match transcriber.transcribe(audio, false) {
                Ok(text) => {
                    let text = for_field(&text);
                    emit(if text.is_empty() { Event::NoSpeech } else { Event::Final(text) });
                }
                Err(e) => emit(Event::Failed(e)),
            }
            return;
        }
        if vad.in_speech() && pcm.len() >= last_partial_len + interval_samples {
            last_partial_len = pcm.len();
            let audio = speech_audio(&pcm, &vad, false);
            if !audio.is_empty() {
                match transcriber.transcribe(audio, true) {
                    Ok(text) => {
                        let text = for_field(&text);
                        if !text.is_empty() && text != last_partial_text {
                            last_partial_text.clone_from(&text);
                            emit(Event::Partial(text));
                        }
                    }
                    Err(e) => {
                        emit(Event::Failed(e));
                        return;
                    }
                }
            }
            continue;
        }
        if pcm.len() == before {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The part of `pcm` worth recognising: from a little before the speech started to a little
/// after the last voiced frame (`trim_tail`), or to the end while still talking.
fn speech_audio<'a>(pcm: &'a [f32], vad: &Vad, trim_tail: bool) -> &'a [f32] {
    const PRE_ROLL: usize = TARGET_RATE as usize * 3 / 10;
    const POST_ROLL: usize = TARGET_RATE as usize * 4 / 10;
    let Some((start, end)) = vad.speech_span() else { return &[] };
    let from = (start * FRAME_LEN).saturating_sub(PRE_ROLL);
    let to = if trim_tail { (end * FRAME_LEN + POST_ROLL).min(pcm.len()) } else { pcm.len() };
    &pcm[from.min(to)..to]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Delivers a canned recording a few frames per call, like a microphone.
    struct Fake {
        audio: Vec<f32>,
        at: usize,
        /// Samples per drain call.
        chunk: usize,
        /// After the recording runs out: silence forever (an open microphone).
        fail_at: Option<usize>,
    }

    impl AudioSource for Fake {
        fn drain(&mut self, out: &mut Vec<f32>) -> Result<(), Error> {
            if self.fail_at.is_some_and(|f| self.at >= f) {
                return Err(Error::NoMicrophone);
            }
            for _ in 0..self.chunk {
                out.push(self.audio.get(self.at).copied().unwrap_or(0.0));
                self.at += 1;
            }
            Ok(())
        }
    }

    /// Reports how long the audio it was given is.
    #[derive(Default)]
    struct Echo {
        calls: Arc<Mutex<Vec<(usize, bool)>>>,
        text: String,
    }

    impl Transcriber for Echo {
        fn transcribe(&mut self, audio: &[f32], partial: bool) -> Result<String, Error> {
            self.calls.lock().unwrap().push((audio.len(), partial));
            Ok(format!("{}{}", self.text, if partial { " ..." } else { "." }))
        }
    }

    fn tone(seconds: f32) -> Vec<f32> {
        (0..(seconds * 16_000.0) as usize).map(|i| (i as f32 * 0.3).sin() * 0.3).collect()
    }

    /// A tone whose loudness rises and falls like syllables (3 per second).
    fn speechlike(seconds: f32) -> Vec<f32> {
        (0..(seconds * 16_000.0) as usize)
            .map(|i| {
                let t = i as f32 / 16_000.0;
                (i as f32 * 0.3).sin() * 0.3 * (0.5 + 0.5 * (t * 6.0 * std::f32::consts::PI).sin())
            })
            .collect()
    }

    fn quiet(seconds: f32) -> Vec<f32> {
        vec![0.0005; (seconds * 16_000.0) as usize]
    }

    fn params() -> SessionParams {
        SessionParams {
            model_path: PathBuf::new(),
            language: None,
            threads: 1,
            partial_interval: Duration::from_secs(1),
            max_seconds: 28.0,
            vad: VadConfig { silence_seconds: 1.0, start_timeout_seconds: 3.0, ..VadConfig::default() },
        }
    }

    fn run_with(
        audio: Vec<f32>,
        control: &Control,
        fail_at: Option<usize>,
    ) -> (Vec<String>, Vec<(usize, bool)>) {
        let mut source = Fake { audio, at: 0, chunk: 320, fail_at };
        let echo = Echo { text: "hello world".into(), ..Echo::default() };
        let calls = Arc::clone(&echo.calls);
        let mut events = Vec::new();
        run(&params(), &mut source, || Ok(echo), control, &mut |e| events.push(format!("{e:?}")));
        let calls = calls.lock().unwrap().clone();
        (events, calls)
    }

    #[test]
    fn speech_then_silence_gives_partials_and_one_final() {
        let mut audio = quiet(0.5);
        audio.extend(tone(3.2));
        audio.extend(quiet(2.0));
        let (events, calls) = run_with(audio, &Control::default(), None);
        assert_eq!(events[0], "Listening");
        assert_eq!(events[1], "SpeechStarted");
        assert!(events.iter().any(|e| e == "Partial(\"hello world\")"), "{events:?}");
        assert_eq!(
            events.iter().filter(|e| e.starts_with("Partial")).count(),
            1,
            "same text twice is sent once"
        );
        assert_eq!(events.last().unwrap(), "Final(\"hello world\")");
        // 2 to 3 partial passes at 1 s steps, then the final pass over the speech only.
        let (final_len, partial) = *calls.last().unwrap();
        assert!(!partial);
        let seconds = final_len as f32 / 16_000.0;
        assert!((3.2..4.5).contains(&seconds), "{seconds}");
        assert!(calls.iter().filter(|(_, p)| *p).count() >= 2);
    }

    #[test]
    fn silence_only_times_out_without_asking_the_recogniser() {
        let (events, calls) = run_with(quiet(5.0), &Control::default(), None);
        assert_eq!(events, vec!["Listening", "NoSpeech"]);
        assert!(calls.is_empty());
    }

    #[test]
    fn a_second_tap_finishes_with_the_text_so_far() {
        let control = Control::default();
        control.stop.store(true, Ordering::Relaxed);
        let mut audio = quiet(0.5);
        audio.extend(tone(1.0));
        let (events, _) = run_with(audio, &control, None);
        // Stopped at once: the first drain has only 20 ms, nothing was said yet.
        assert_eq!(events.last().unwrap(), "NoSpeech", "{events:?}");
    }

    #[test]
    fn stop_after_speech_returns_the_text() {
        let control = Arc::new(Control::default());
        let stopper = Arc::clone(&control);
        let mut audio = quiet(0.4);
        audio.extend(tone(5.0));
        let mut source = Fake { audio, at: 0, chunk: 320, fail_at: None };
        let echo = Echo { text: "wetter".into(), ..Echo::default() };
        let mut events = Vec::new();
        run(&params(), &mut source, || Ok(echo), &control, &mut |e| {
            if matches!(e, Event::Partial(_)) {
                stopper.stop.store(true, Ordering::Relaxed);
            }
            events.push(format!("{e:?}"));
        });
        assert_eq!(events.last().unwrap(), "Final(\"wetter\")", "{events:?}");
    }

    #[test]
    fn cancel_is_silent() {
        let control = Control::default();
        control.cancel.store(true, Ordering::Relaxed);
        let (events, calls) = run_with(tone(2.0), &control, None);
        assert_eq!(events, vec!["Listening"]);
        assert!(calls.is_empty());
    }

    #[test]
    fn a_dead_microphone_fails() {
        let (events, _) = run_with(quiet(1.0), &Control::default(), Some(16_000));
        assert_eq!(events.last().unwrap(), "Failed(NoMicrophone)");
    }

    #[test]
    fn a_model_that_will_not_load_fails() {
        let mut source = Fake { audio: tone(1.0), at: 0, chunk: 320, fail_at: None };
        let mut events = Vec::new();
        run::<_, Echo>(
            &params(),
            &mut source,
            || Err(Error::ModelLoad("bad".into())),
            &Control::default(),
            &mut |e| events.push(format!("{e:?}")),
        );
        assert_eq!(events, vec!["Listening", "Failed(ModelLoad(\"bad\"))"]);
    }

    #[test]
    fn very_long_speech_is_cut_at_max_seconds() {
        let mut p = params();
        p.max_seconds = 4.0;
        let mut source = Fake { audio: speechlike(30.0), at: 0, chunk: 320, fail_at: None };
        let echo = Echo { text: "long".into(), ..Echo::default() };
        let mut events = Vec::new();
        run(&p, &mut source, || Ok(echo), &Control::default(), &mut |e| events.push(format!("{e:?}")));
        assert_eq!(events.last().unwrap(), "Final(\"long\")");
        assert!(source.at < 16_000 * 6, "stopped reading at {}", source.at);
    }

    #[test]
    fn an_empty_transcript_is_no_speech() {
        struct Blank;
        impl Transcriber for Blank {
            fn transcribe(&mut self, _: &[f32], _: bool) -> Result<String, Error> {
                Ok(String::new())
            }
        }
        let mut audio = quiet(0.5);
        audio.extend(tone(1.0));
        audio.extend(quiet(2.0));
        let mut source = Fake { audio, at: 0, chunk: 320, fail_at: None };
        let mut events = Vec::new();
        run(&params(), &mut source, || Ok(Blank), &Control::default(), &mut |e| {
            events.push(format!("{e:?}"))
        });
        assert_eq!(events.last().unwrap(), "NoSpeech");
    }
}

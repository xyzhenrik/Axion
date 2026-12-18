//! Axion's offline voice input: the microphone button of the address field and the start page.
//!
//! Everything runs on this computer and nothing is sent anywhere:
//!
//! * [`capture`] reads the default microphone with `cpal` (PipeWire/PulseAudio/ALSA on Linux,
//!   WASAPI on Windows),
//! * [`resample`] turns it into 16 kHz mono, what Whisper wants,
//! * [`vad`] is a small energy-based speech detector that decides when the user has started and
//!   stopped talking,
//! * [`transcript`] cleans up Whisper's text for a search field,
//! * [`session`] ties them together on a low-priority thread and reports [`session::Event`]s
//!   (partial text about every second, then the final text),
//! * [`model`] downloads the Whisper model once (with the user's consent, resumable, SHA-256
//!   checked). The model is not bundled.
//!
//! The speech-to-text itself is whisper.cpp through `whisper-rs` (feature `whisper`, on by
//! default). Without the feature everything but recognition still works and
//! [`session::Session::start`] reports [`Error::NoRecognizer`].
//!
//! The crate has no UI dependencies and no configuration dependency: the app maps its
//! `voice.*` and `address.voice_*` settings onto [`session::SessionParams`].

pub mod capture;
pub mod model;
mod priority;
pub mod resample;
pub mod session;
pub mod transcript;
pub mod vad;

mod error;
mod recognizer;

pub use error::Error;
pub use recognizer::{Recognizer, recognizer_available};

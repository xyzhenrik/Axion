//! What can go wrong with voice input. The app turns each into a message for the user.

use std::path::PathBuf;

/// A voice input failure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// There is no audio input device (or no sound server to ask).
    #[error("no microphone was found")]
    NoMicrophone,
    /// The system refused access to the microphone.
    #[error("access to the microphone was denied")]
    PermissionDenied,
    /// Another program holds the microphone exclusively.
    #[error("the microphone is busy")]
    DeviceBusy,
    /// The audio system failed in some other way.
    #[error("audio input failed: {0}")]
    Audio(String),
    /// The speech model has not been downloaded.
    #[error("the speech model {} is missing", .0.display())]
    ModelMissing(PathBuf),
    /// The model file exists but whisper.cpp could not load it.
    #[error("the speech model could not be loaded: {0}")]
    ModelLoad(String),
    /// Recognition itself failed.
    #[error("speech recognition failed: {0}")]
    Recognition(String),
    /// This build has no speech recogniser (built without the `whisper` feature).
    #[error("this build has no speech recogniser")]
    NoRecognizer,
    /// A model download failed (network, server).
    #[error("downloading the speech model failed: {0}")]
    Download(String),
    /// The downloaded file is not the expected model.
    #[error("the downloaded speech model does not match its checksum")]
    Checksum,
    /// The user cancelled the download.
    #[error("cancelled")]
    Cancelled,
    /// A file could not be read or written.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl Error {
    /// Whether the user has to fix something outside Axion (plug in or allow a microphone), as
    /// opposed to a failure Axion could retry.
    pub fn is_device_problem(&self) -> bool {
        matches!(self, Self::NoMicrophone | Self::PermissionDenied | Self::DeviceBusy)
    }
}

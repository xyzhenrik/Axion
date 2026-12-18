//! Reading the default microphone with `cpal`.
//!
//! A [`Capture`] owns the stream (which must stay on the thread that made it) and hands out
//! what arrived as 16 kHz mono through [`Capture::drain`].

use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample as _, SampleFormat, SizedSample};

use crate::Error;
use crate::resample::Resampler;

#[derive(Default)]
struct Shared {
    /// Interleaved samples as the device delivered them (converted to f32).
    raw: Mutex<Vec<f32>>,
    error: Mutex<Option<Error>>,
}

/// An open microphone.
pub struct Capture {
    // Dropping the stream stops it.
    _stream: cpal::Stream,
    shared: Arc<Shared>,
    resampler: Resampler,
    scratch: Vec<f32>,
}

/// Maps a cpal error to what the user should hear.
pub fn map_error(e: &cpal::Error) -> Error {
    use cpal::ErrorKind;
    match e.kind() {
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => Error::NoMicrophone,
        ErrorKind::PermissionDenied => Error::PermissionDenied,
        ErrorKind::DeviceBusy => Error::DeviceBusy,
        _ => Error::Audio(e.to_string()),
    }
}

impl Capture {
    /// Opens the default input device and starts recording.
    pub fn open() -> Result<Self, Error> {
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or(Error::NoMicrophone)?;
        let supported = device.default_input_config().map_err(|e| map_error(&e))?;
        let config = supported.config();
        let shared = Arc::new(Shared::default());
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, &config, &shared)?,
            SampleFormat::I16 => build::<i16>(&device, &config, &shared)?,
            SampleFormat::U16 => build::<u16>(&device, &config, &shared)?,
            SampleFormat::I32 => build::<i32>(&device, &config, &shared)?,
            SampleFormat::I8 => build::<i8>(&device, &config, &shared)?,
            SampleFormat::U8 => build::<u8>(&device, &config, &shared)?,
            other => return Err(Error::Audio(format!("unsupported sample format {other:?}"))),
        };
        stream.play().map_err(|e| map_error(&e))?;
        tracing::debug!(rate = config.sample_rate, channels = config.channels, "microphone open");
        Ok(Self {
            _stream: stream,
            shared,
            resampler: Resampler::new(config.sample_rate, config.channels),
            scratch: Vec::new(),
        })
    }

    /// Appends everything recorded since the last call to `out`, as 16 kHz mono. Returns the
    /// stream's error if it broke (the microphone was unplugged).
    pub fn drain(&mut self, out: &mut Vec<f32>) -> Result<(), Error> {
        self.scratch.clear();
        if let Ok(mut raw) = self.shared.raw.lock() {
            std::mem::swap(&mut *raw, &mut self.scratch);
        }
        self.resampler.push(&self.scratch, out);
        if let Ok(mut error) = self.shared.error.lock()
            && let Some(e) = error.take()
        {
            return Err(e);
        }
        Ok(())
    }
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    shared: &Arc<Shared>,
) -> Result<cpal::Stream, Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let data_shared = Arc::clone(shared);
    let error_shared = Arc::clone(shared);
    device
        .build_input_stream::<T, _, _>(
            *config,
            move |data: &[T], _| {
                if let Ok(mut raw) = data_shared.raw.lock() {
                    raw.extend(data.iter().map(|s| f32::from_sample(*s)));
                }
            },
            move |e| {
                tracing::warn!("microphone stream error: {e}");
                if let Ok(mut error) = error_shared.error.lock() {
                    *error = Some(map_error(&e));
                }
            },
            None,
        )
        .map_err(|e| map_error(&e))
}

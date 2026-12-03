#![forbid(unsafe_code)]

//! Clip playback through the standard audio output.

use std::io::{self, Cursor};

use kira::{AudioManager, AudioManagerSettings, Frame, sound::static_sound::StaticSoundData};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A decoded clip. Copies share the audio samples.
#[derive(Clone)]
pub struct Clip(StaticSoundData);

impl Clip {
    /// Decodes a nonempty mono or stereo WAV from memory.
    pub fn from_wav(bytes: &[u8]) -> io::Result<Self> {
        let mut reader = hound::WavReader::new(Cursor::new(bytes)).map_err(invalid_wav)?;
        let spec = reader.spec();
        let channels = usize::from(spec.channels);
        if !matches!(channels, 1 | 2) || spec.sample_rate == 0 {
            return Err(invalid_wav(
                "expected mono or stereo with a positive sample rate",
            ));
        }
        if reader.len() as usize > bytes.len() {
            return Err(invalid_wav("truncated sample data"));
        }
        let samples: Result<Vec<_>, hound::Error> = match spec.sample_format {
            hound::SampleFormat::Float => reader.samples::<f32>().collect(),
            hound::SampleFormat::Int if (1..=32).contains(&spec.bits_per_sample) => {
                let scale = (1_u32 << (spec.bits_per_sample - 1)) as f32;
                reader
                    .samples::<i32>()
                    .map(|sample| sample.map(|sample| sample as f32 / scale))
                    .collect()
            }
            _ => return Err(invalid_wav("unsupported PCM sample size")),
        };
        let samples = samples.map_err(invalid_wav)?;
        if samples.is_empty() || !samples.iter().all(|sample| sample.is_finite()) {
            return Err(invalid_wav("expected nonempty, finite samples"));
        }
        let frames = samples
            .chunks_exact(channels)
            .map(|samples| Frame::new(samples[0], samples[channels - 1]))
            .collect();
        Ok(Self(StaticSoundData {
            sample_rate: spec.sample_rate,
            frames,
            settings: Default::default(),
            slice: None,
        }))
    }
}

fn invalid_wav(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("invalid WAV: {error}"))
}

/// Owns the output stream and active voices for one game session.
pub struct Audio(AudioManager);

impl Audio {
    /// Opens the default audio output.
    pub fn open() -> io::Result<Self> {
        AudioManager::new(AudioManagerSettings::default())
            .map(Self)
            .map_err(|error| io::Error::other(format!("opening audio output: {error}")))
    }

    /// Queues one voice per clip. An error leaves earlier voices queued.
    pub fn play(&mut self, clips: &[&Clip]) -> io::Result<()> {
        for clip in clips {
            self.0
                .play(clip.0.clone())
                .map_err(|error| io::Error::other(format!("queuing audio: {error:?}")))?;
        }
        Ok(())
    }
}

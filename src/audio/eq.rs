//! Ten band equalizer with the frequencies of Winamp.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use biquad::{Biquad, Coefficients, DirectForm1, ToHertz, Type};
use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use serde::{Deserialize, Serialize};

pub const BANDS: usize = 10;
pub const FREQUENCIES: [u32; BANDS] = [
    60, 170, 310, 600, 1_000, 3_000, 6_000, 12_000, 14_000, 16_000,
];
/// Largest boost or cut in dB.
pub const RANGE: f32 = 12.0;
const Q: f32 = 1.4;

pub const PRESETS: [(&str, [f32; BANDS]); 5] = [
    ("Flat", [0.0; BANDS]),
    (
        "Rock",
        [5.0, 3.0, -2.0, -3.0, -1.0, 2.0, 4.0, 5.0, 5.0, 5.0],
    ),
    (
        "Electronic",
        [6.0, 4.0, 1.0, -2.0, -3.0, 0.0, 2.0, 4.0, 5.0, 5.0],
    ),
    ("Bass", [7.0, 6.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    (
        "Vocal",
        [-3.0, -2.0, 0.0, 3.0, 4.0, 4.0, 2.0, 0.0, -1.0, -2.0],
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqSettings {
    pub enabled: bool,
    /// Gain in dB before the bands, to make room for boosts.
    pub preamp: f32,
    pub bands: [f32; BANDS],
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            preamp: 0.0,
            bands: [0.0; BANDS],
        }
    }
}

impl EqSettings {
    /// Whether the audio is passed through unchanged.
    fn is_neutral(&self) -> bool {
        !self.enabled || (self.preamp == 0.0 && self.bands == [0.0; BANDS])
    }

    fn clamped(mut self) -> Self {
        self.preamp = limit(self.preamp);
        self.bands = self.bands.map(limit);
        self
    }
}

/// A usable gain for a value that may come from a damaged session file.
fn limit(gain: f32) -> f32 {
    if gain.is_finite() {
        // Adding zero turns -0.0 into 0.0, which would be shown as "-0".
        gain.clamp(-RANGE, RANGE) + 0.0
    } else {
        0.0
    }
}

#[derive(Default)]
struct Shared {
    settings: Mutex<EqSettings>,
    /// Counts changes, so the audio thread only locks when there is one.
    revision: AtomicU64,
}

/// The settings, shared with the audio thread.
#[derive(Clone, Default)]
pub struct Equalizer(Arc<Shared>);

impl Equalizer {
    pub fn settings(&self) -> EqSettings {
        *self.0.settings.lock().unwrap()
    }

    pub fn set(&self, settings: EqSettings) {
        *self.0.settings.lock().unwrap() = settings.clamped();
        self.0.revision.fetch_add(1, Ordering::Release);
    }
}

/// One channel's filters, `None` for bands above the Nyquist frequency.
type Filters = [Option<DirectForm1<f32>>; BANDS];

pub(super) struct Equalized<S> {
    inner: S,
    equalizer: Equalizer,
    /// The revision the filters were built for.
    revision: Option<u64>,
    /// Empty while the audio is passed through.
    channels: Vec<Filters>,
    preamp: f32,
    channel: usize,
}

impl<S: Source> Equalized<S> {
    pub(super) fn new(inner: S, equalizer: Equalizer) -> Self {
        Self {
            inner,
            equalizer,
            revision: None,
            channels: Vec::new(),
            preamp: 1.0,
            channel: 0,
        }
    }

    /// Takes over changed settings, keeping the filter states to avoid clicks.
    fn update(&mut self) {
        let revision = self.equalizer.0.revision.load(Ordering::Acquire);
        if self.revision == Some(revision) {
            return;
        }
        // Never block the audio thread, the next frame will try again.
        let Ok(settings) = self.equalizer.0.settings.try_lock().map(|s| *s) else {
            return;
        };
        self.revision = Some(revision);
        if settings.is_neutral() {
            self.channels.clear();
            return;
        }
        self.preamp = 10f32.powf(settings.preamp / 20.0);
        let sample_rate = self.inner.sample_rate().get() as f32;
        self.channels
            .resize_with(usize::from(self.inner.channels().get()), Filters::default);
        for filters in &mut self.channels {
            for ((filter, gain), frequency) in
                filters.iter_mut().zip(settings.bands).zip(FREQUENCIES)
            {
                let coefficients = Coefficients::<f32>::from_params(
                    Type::PeakingEQ(gain),
                    sample_rate.hz(),
                    (frequency as f32).hz(),
                    Q,
                );
                match (coefficients, filter.as_mut()) {
                    (Ok(new), Some(filter)) => filter.update_coefficients(new),
                    (Ok(new), None) => *filter = Some(DirectForm1::<f32>::new(new)),
                    (Err(_), _) => *filter = None,
                }
            }
        }
    }
}

impl<S: Source> Iterator for Equalized<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.channel == 0 {
            self.update();
        }
        let sample = self.inner.next()?;
        let channel = self.channel;
        self.channel = (channel + 1) % usize::from(self.inner.channels().get());
        let Some(filters) = self.channels.get_mut(channel) else {
            return Some(sample);
        };
        let filtered = filters
            .iter_mut()
            .flatten()
            .fold(sample * self.preamp, |s, filter| filter.run(s));
        Some(filtered.clamp(-1.0, 1.0))
    }
}

impl<S: Source> Source for Equalized<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(position)?;
        for filter in self.channels.iter_mut().flatten().flatten() {
            filter.reset_state();
        }
        self.channel = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use rodio::buffer::SamplesBuffer;

    use super::*;

    /// A stereo sine of amplitude 0.1.
    fn sine(frequency: f32, sample_rate: u32) -> Vec<f32> {
        (0..sample_rate)
            .flat_map(|i| {
                let s = (TAU * frequency * i as f32 / sample_rate as f32).sin() * 0.1;
                [s, s]
            })
            .collect()
    }

    /// The peak after the filters have settled.
    fn peak(settings: EqSettings, frequency: f32, sample_rate: u32) -> f32 {
        let equalizer = Equalizer::default();
        equalizer.set(settings);
        let source = SamplesBuffer::new(
            ChannelCount::new(2).unwrap(),
            SampleRate::new(sample_rate).unwrap(),
            sine(frequency, sample_rate),
        );
        Equalized::new(source, equalizer)
            .skip(sample_rate as usize)
            .fold(0.0, |peak, s| peak.max(s.abs()))
    }

    fn boost(band: usize) -> EqSettings {
        let mut settings = EqSettings::default();
        settings.bands[band] = 12.0;
        settings
    }

    #[test]
    fn boosts_only_around_the_band() {
        let boosted = peak(boost(4), 1_000.0, 44_100);
        assert!((0.37..0.43).contains(&boosted), "{boosted}");
        let far_off = peak(boost(4), 60.0, 44_100);
        assert!((0.09..0.11).contains(&far_off), "{far_off}");
    }

    #[test]
    fn applies_the_preamp_unless_disabled() {
        let mut settings = EqSettings {
            preamp: -6.0,
            ..EqSettings::default()
        };
        assert!((peak(settings, 1_000.0, 44_100) - 0.05).abs() < 0.001);
        settings.enabled = false;
        assert!((peak(settings, 1_000.0, 44_100) - 0.1).abs() < 0.001);
    }

    #[test]
    fn leaves_out_bands_above_the_nyquist_frequency() {
        let level = peak(boost(9), 1_000.0, 22_050);
        assert!((0.09..0.11).contains(&level), "{level}");
    }

    #[test]
    fn limits_stored_gains() {
        let equalizer = Equalizer::default();
        let mut settings = boost(0);
        settings.bands[0] = 99.0;
        settings.preamp = f32::NAN;
        equalizer.set(settings);
        assert_eq!(equalizer.settings().bands[0], RANGE);
        assert_eq!(equalizer.settings().preamp, 0.0);
    }
}

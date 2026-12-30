//! Copies the audio that is being played, for the visualiser.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

use super::spectrum::FFT_SIZE;

#[derive(Default)]
struct Buffer {
    mono: VecDeque<f32>,
    sample_rate: u32,
}

/// The most recently played mono samples.
#[derive(Clone, Default)]
pub struct Samples(Arc<Mutex<Buffer>>);

impl Samples {
    /// Returns the latest samples and their sample rate.
    pub fn latest(&self) -> (Vec<f32>, u32) {
        let buffer = self.0.lock().unwrap();
        (buffer.mono.iter().copied().collect(), buffer.sample_rate)
    }

    pub(super) fn clear(&self) {
        self.0.lock().unwrap().mono.clear();
    }

    fn push(&self, chunk: &[f32], sample_rate: u32) {
        // Never block the audio thread; a dropped chunk is not noticeable.
        let Ok(mut buffer) = self.0.try_lock() else {
            return;
        };
        buffer.sample_rate = sample_rate;
        buffer.mono.extend(chunk);
        let excess = buffer.mono.len().saturating_sub(FFT_SIZE);
        buffer.mono.drain(..excess);
    }
}

const CHUNK: usize = 256;

pub(super) struct Tap<S> {
    inner: S,
    samples: Samples,
    chunk: Vec<f32>,
    frame_sum: f32,
    frame_len: u16,
}

impl<S: Source> Tap<S> {
    pub(super) fn new(inner: S, samples: Samples) -> Self {
        Self {
            inner,
            samples,
            chunk: Vec::with_capacity(CHUNK),
            frame_sum: 0.0,
            frame_len: 0,
        }
    }
}

impl<S: Source> Iterator for Tap<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let sample = self.inner.next()?;
        self.frame_sum += sample;
        self.frame_len += 1;
        let channels = self.inner.channels().get();
        if self.frame_len >= channels {
            self.chunk.push(self.frame_sum / f32::from(self.frame_len));
            self.frame_sum = 0.0;
            self.frame_len = 0;
            if self.chunk.len() == CHUNK {
                let rate = self.inner.sample_rate().get();
                self.samples.push(&self.chunk, rate);
                self.chunk.clear();
            }
        }
        Some(sample)
    }
}

impl<S: Source> Source for Tap<S> {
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
        self.chunk.clear();
        self.frame_sum = 0.0;
        self.frame_len = 0;
        Ok(())
    }
}

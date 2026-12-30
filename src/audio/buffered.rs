//! Decouples decoding from the audio thread.
//!
//! Reading a network stream can block for a long time. The decoder therefore
//! runs on its own thread, and the audio thread plays silence while no data
//! is available.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::Duration;

use rodio::{ChannelCount, Sample, SampleRate, Source};

const CHUNK: usize = 2048;
const CHUNKS: usize = 16;

pub(super) struct Buffered {
    chunks: Receiver<Vec<Sample>>,
    chunk: std::vec::IntoIter<Sample>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    silence_left: u16,
    silent: Arc<AtomicUsize>,
}

/// The decoding side of a [`Buffered`] source.
pub(super) struct Pump {
    chunks: SyncSender<Vec<Sample>>,
}

/// Tells how long a [`Buffered`] source has been waiting for data.
#[derive(Clone)]
pub(super) struct Starvation {
    silent: Arc<AtomicUsize>,
    samples_per_second: usize,
}

impl Starvation {
    pub(super) fn duration(&self) -> Duration {
        let silent = self.silent.load(Ordering::Relaxed);
        Duration::from_secs_f64(silent as f64 / self.samples_per_second as f64)
    }
}

pub(super) fn buffered(channels: ChannelCount, sample_rate: SampleRate) -> (Pump, Buffered) {
    let (sender, receiver) = sync_channel(CHUNKS);
    let source = Buffered {
        chunks: receiver,
        chunk: Vec::new().into_iter(),
        channels,
        sample_rate,
        silence_left: 0,
        silent: Arc::default(),
    };
    (Pump { chunks: sender }, source)
}

impl Pump {
    /// Feeds the source until `decoded` ends or the source is dropped.
    pub(super) fn run(self, mut decoded: impl Iterator<Item = Sample>) {
        loop {
            let chunk: Vec<_> = decoded.by_ref().take(CHUNK).collect();
            if chunk.is_empty() || self.chunks.send(chunk).is_err() {
                return;
            }
        }
    }
}

impl Buffered {
    pub(super) fn starvation(&self) -> Starvation {
        Starvation {
            silent: self.silent.clone(),
            samples_per_second: self.sample_rate.get() as usize * self.channels.get() as usize,
        }
    }
}

impl Iterator for Buffered {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        loop {
            // Silence is inserted in whole frames to keep channels aligned.
            if self.silence_left > 0 {
                self.silence_left -= 1;
                self.silent.fetch_add(1, Ordering::Relaxed);
                return Some(0.0);
            }
            if let Some(sample) = self.chunk.next() {
                return Some(sample);
            }
            match self.chunks.try_recv() {
                Ok(chunk) => {
                    self.chunk = chunk.into_iter();
                    self.silent.store(0, Ordering::Relaxed);
                }
                Err(TryRecvError::Empty) => self.silence_left = self.channels.get(),
                Err(TryRecvError::Disconnected) => return None,
            }
        }
    }
}

impl Source for Buffered {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_silence_until_data_arrives_and_ends_with_the_pump() {
        let (pump, mut source) = buffered(2.try_into().unwrap(), 10.try_into().unwrap());
        let starvation = source.starvation();
        assert_eq!(source.by_ref().take(20).collect::<Vec<_>>(), [0.0; 20]);
        assert_eq!(starvation.duration(), Duration::from_secs(1));

        pump.run([0.5, -0.5].into_iter());
        assert_eq!(source.collect::<Vec<_>>(), [0.5, -0.5]);
        assert_eq!(starvation.duration(), Duration::ZERO);
    }
}

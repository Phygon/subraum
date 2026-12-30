//! The source waiting to follow the current one without a gap.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

/// Shared between the engine and the queued source.
#[derive(Clone, Default)]
pub(super) struct Ticket {
    cancelled: Arc<AtomicBool>,
    started: Arc<AtomicBool>,
}

impl Ticket {
    /// Has no effect once the source has started.
    pub(super) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub(super) fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub(super) fn started(&self) -> bool {
        self.started.load(Ordering::Relaxed)
    }
}

/// Plays nothing if it has been cancelled before its turn.
pub(super) struct Queued<S> {
    source: S,
    ticket: Ticket,
}

impl<S> Queued<S> {
    pub(super) fn new(source: S, ticket: Ticket) -> Self {
        Self { source, ticket }
    }
}

impl<S: Source> Iterator for Queued<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if !self.ticket.started() {
            if self.ticket.cancelled() {
                return None;
            }
            self.ticket.started.store(true, Ordering::Relaxed);
        }
        self.source.next()
    }
}

impl<S: Source> Source for Queued<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.source.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.source.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.source.try_seek(position)
    }
}

#[cfg(test)]
mod tests {
    use rodio::buffer::SamplesBuffer;

    use super::*;

    fn source(ticket: &Ticket) -> Queued<SamplesBuffer> {
        let one = std::num::NonZero::new(1).unwrap();
        let rate = std::num::NonZero::new(8000).unwrap();
        Queued::new(
            SamplesBuffer::new(one, rate, vec![0.5, 0.5]),
            ticket.clone(),
        )
    }

    #[test]
    fn can_be_cancelled_until_it_has_started() {
        let ticket = Ticket::default();
        ticket.cancel();
        assert_eq!(source(&ticket).count(), 0);
        assert!(!ticket.started());

        let ticket = Ticket::default();
        let mut playing = source(&ticket);
        playing.next();
        assert!(ticket.started());
        ticket.cancel();
        assert_eq!(playing.count(), 1);
    }
}

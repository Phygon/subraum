//! Playback of files and web radio.

mod aac;
mod buffered;
pub mod eq;
mod hls;
mod ogg;
mod opus;
mod queued;
mod record;
mod source;
pub mod spectrum;
mod tap;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use rodio::mixer::Mixer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player, Source};

use crate::playlist::Track;
use buffered::{Starvation, buffered};
use eq::{EqSettings, Equalized, Equalizer};
use queued::{Queued, Ticket};
pub use record::default_folder as recordings_folder;
pub use tap::Samples;
use tap::Tap;

/// A stream without data for this long is reconnected.
const STALL_LIMIT: Duration = Duration::from_secs(8);
/// A connection that lasted this long resets the retry delay.
const STABLE: Duration = Duration::from_secs(30);

#[derive(Clone, Default, PartialEq)]
pub enum State {
    #[default]
    Stopped,
    Connecting,
    /// The connection to a stream was lost and is being restored.
    Reconnecting,
    Playing,
    Paused,
    /// The track or stream came to its end.
    Ended,
    Error(String),
}

/// What the UI shows about playback.
#[derive(Clone, Default)]
pub struct Status {
    pub state: State,
    /// Name of the station, empty for files.
    pub station: String,
    pub title: String,
    pub position: Duration,
    /// Length of a file, unknown for streams.
    pub duration: Option<Duration>,
    pub recording: bool,
}

#[derive(Default)]
struct Shared {
    /// Counts track changes, so that late loaders and callbacks can tell
    /// that they are obsolete.
    generation: u64,
    player: Option<Player>,
    starvation: Option<Starvation>,
    status: Status,
    /// The folder to record into, while recording.
    record: Option<PathBuf>,
    record_error: Option<String>,
    /// The file name extension of the stream, if it can be recorded.
    format: Option<&'static str>,
    /// The file which follows without a gap, and its ticket.
    next: Option<(Track, Ticket)>,
    /// Set when playback has moved on to it.
    advanced: bool,
}

/// A stream the user wants to hear, which survives reconnects.
struct Live {
    track: Track,
    /// Set once it has played, only then is it worth retrying.
    connected: bool,
    attempts: u32,
    retry_at: Option<Instant>,
}

pub struct Engine {
    output: Result<MixerDeviceSink, String>,
    shared: Arc<Mutex<Shared>>,
    samples: Samples,
    equalizer: Equalizer,
    volume: u8,
    live: Option<Live>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        Self {
            output: DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string()),
            shared: Arc::default(),
            samples: Samples::default(),
            equalizer: Equalizer::default(),
            volume: 80,
            live: None,
        }
    }

    /// Starts `track` in the background, replacing what is playing.
    pub fn play(&mut self, track: Track) {
        self.lock().record = None;
        self.live = matches!(track, Track::Stream { .. }).then(|| Live {
            track: track.clone(),
            connected: false,
            attempts: 0,
            retry_at: None,
        });
        let title = match track {
            Track::File { .. } => track.name(),
            Track::Stream { .. } => String::new(),
        };
        self.reset(Status {
            state: State::Connecting,
            title,
            duration: track.duration(),
            ..Status::default()
        });
        self.start(track);
    }

    pub fn stop(&mut self) {
        self.live = None;
        self.lock().record = None;
        let status = self.lock().status.clone();
        self.reset(Status {
            state: State::Stopped,
            position: Duration::ZERO,
            ..status
        });
    }

    /// Stops and forgets the track.
    pub fn close(&mut self) {
        self.live = None;
        self.lock().record = None;
        self.reset(Status::default());
    }

    pub fn is_recording(&self) -> bool {
        self.lock().record.is_some()
    }

    /// Records the running stream into `folder`, or stops recording.
    pub fn record(&mut self, folder: Option<PathBuf>) -> Result<(), String> {
        let mut shared = self.lock();
        if folder.is_some() {
            if self.live.is_none() || shared.player.is_none() {
                return Err("only playing web radio can be recorded".into());
            }
            if shared.format.is_none() {
                return Err("this stream format cannot be recorded yet".into());
            }
        }
        shared.record = folder;
        Ok(())
    }

    /// Loads the file to play right after the current one, replacing what was
    /// prepared before. Call this while the current one is still playing.
    pub fn prepare(&mut self, track: Option<Track>) {
        let mut shared = self.lock();
        if shared.next.as_ref().map(|(track, _)| track) == track.as_ref() {
            return;
        }
        if let Some((_, ticket)) = shared.next.take() {
            ticket.cancel();
        }
        let Some(track @ Track::File { .. }) = track else {
            return;
        };
        let ticket = Ticket::default();
        shared.next = Some((track.clone(), ticket.clone()));
        let generation = shared.generation;
        drop(shared);
        let shared = self.shared.clone();
        let samples = self.samples.clone();
        let equalizer = self.equalizer.clone();
        thread::spawn(move || {
            // A file which cannot be opened is reported when its turn comes.
            if let Ok((source, _)) = source::open(&track, generation, &shared) {
                source::update(&shared, generation, |s| {
                    if let Some(player) = &s.player
                        && !ticket.cancelled()
                    {
                        let source = Tap::new(Equalized::new(source, equalizer), samples);
                        player.append(Queued::new(source, ticket));
                    }
                });
            }
        });
    }

    /// Whether the prepared file has started since the last call.
    pub fn take_advanced(&mut self) -> bool {
        std::mem::take(&mut self.lock().advanced)
    }

    /// Why recording has stopped by itself, reported once.
    pub fn take_record_error(&mut self) -> Option<String> {
        self.lock().record_error.take()
    }

    pub fn pause(&mut self) {
        let mut shared = self.lock();
        if let Some(player) = &shared.player {
            player.pause();
            shared.status.state = State::Paused;
        }
    }

    pub fn resume(&mut self) {
        let mut shared = self.lock();
        if let Some(player) = &shared.player {
            player.play();
            shared.status.state = State::Playing;
        }
    }

    /// Jumps to a position in a file. Does nothing for streams.
    pub fn seek(&mut self, position: Duration) {
        if self.live.is_some() {
            return;
        }
        let mut shared = self.lock();
        let Some(duration) = shared.status.duration else {
            return;
        };
        // Stay short of the end, decoders reject seeking past it.
        let position = position.min(duration.saturating_sub(Duration::from_millis(500)));
        if let Some(player) = &shared.player
            && !player.empty()
            && player.try_seek(position).is_ok()
        {
            shared.status.position = position;
        }
    }

    /// Volume in percent.
    pub fn volume(&self) -> u8 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: u8) {
        self.volume = volume.min(100);
        if let Some(player) = &self.lock().player {
            player.set_volume(gain(self.volume));
        }
    }

    pub fn eq(&self) -> EqSettings {
        self.equalizer.settings()
    }

    pub fn set_eq(&mut self, settings: EqSettings) {
        self.equalizer.set(settings);
    }

    pub fn status(&self) -> Status {
        let mut status = self.raw_status();
        let retrying = self.live.as_ref().is_some_and(|live| live.connected);
        if retrying
            && matches!(
                status.state,
                State::Connecting | State::Ended | State::Error(_)
            )
        {
            status.state = State::Reconnecting;
        }
        status
    }

    /// Restores lost streams. Call this regularly.
    pub fn tick(&mut self) {
        let state = self.raw_status().state;
        let (position, stalled) = {
            let shared = self.lock();
            let stalled = shared
                .starvation
                .as_ref()
                .is_some_and(|s| s.duration() > STALL_LIMIT);
            (shared.status.position, stalled)
        };
        let Some(live) = &mut self.live else {
            return;
        };

        let lost = match state {
            State::Playing => {
                live.connected = true;
                if position > STABLE {
                    live.attempts = 0;
                }
                stalled
            }
            State::Ended | State::Error(_) => live.connected,
            _ => false,
        };
        if !lost {
            return;
        }

        match live.retry_at {
            None => {
                live.retry_at = Some(Instant::now() + retry_delay(live.attempts));
                live.attempts += 1;
                let status = self.lock().status.clone();
                self.reset(Status {
                    state: State::Ended,
                    ..status
                });
            }
            Some(at) if Instant::now() >= at => {
                live.retry_at = None;
                let track = live.track.clone();
                let status = self.lock().status.clone();
                self.reset(Status {
                    state: State::Connecting,
                    ..status
                });
                self.start(track);
            }
            Some(_) => {}
        }
    }

    pub fn samples(&self) -> &Samples {
        &self.samples
    }

    fn raw_status(&self) -> Status {
        let mut shared = self.lock();
        if let Some((track, _)) = shared.next.take_if(|(_, ticket)| ticket.started()) {
            shared.status = Status {
                state: shared.status.state.clone(),
                title: track.name(),
                duration: track.duration(),
                ..Status::default()
            };
            shared.advanced = true;
        }
        if let Some(player) = &shared.player {
            let ended = player.empty();
            let position = player.get_pos();
            if ended {
                shared.status.state = State::Ended;
                shared.player = None;
            } else {
                shared.status.position = position;
            }
        }
        let mut status = shared.status.clone();
        status.recording = shared.record.is_some();
        status
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    /// Drops the current player and replaces the status.
    fn reset(&mut self, status: Status) {
        self.samples.clear();
        let mut shared = self.lock();
        shared.generation += 1;
        shared.player = None;
        shared.starvation = None;
        shared.format = None;
        if let Some((_, ticket)) = shared.next.take() {
            ticket.cancel();
        }
        shared.advanced = false;
        shared.status = status;
    }

    /// Loads `track` for the current generation.
    fn start(&mut self, track: Track) {
        let mixer = match &self.output {
            Ok(output) => output.mixer().clone(),
            Err(error) => {
                self.lock().status.state = State::Error(error.clone());
                return;
            }
        };
        let generation = self.lock().generation;
        let shared = self.shared.clone();
        let samples = self.samples.clone();
        let volume = gain(self.volume);
        let equalizer = self.equalizer.clone();
        thread::spawn(move || load(track, generation, mixer, shared, samples, equalizer, volume));
    }
}

fn retry_delay(attempts: u32) -> Duration {
    Duration::from_secs(1 << attempts.min(5)).min(STABLE)
}

/// Maps the volume setting to an amplitude that sounds roughly linear.
fn gain(volume: u8) -> f32 {
    (f32::from(volume) / 100.0).powi(2)
}

fn load(
    track: Track,
    generation: u64,
    mixer: Mixer,
    shared: Arc<Mutex<Shared>>,
    samples: Samples,
    equalizer: Equalizer,
    volume: f32,
) {
    let opened = source::open(&track, generation, &shared);
    let (source, runtime) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            source::update(&shared, generation, |s| {
                s.status.state = State::Error(error.to_string());
            });
            return;
        }
    };

    let start = |source: Box<dyn Source + Send>, starvation: Option<Starvation>| {
        source::update(&shared, generation, |s| {
            let player = Player::connect_new(&mixer);
            player.set_volume(volume);
            s.status.duration = s.status.duration.or(source.total_duration());
            // After the buffer, so that changes are heard at once.
            player.append(Tap::new(Equalized::new(source, equalizer), samples));
            s.player = Some(player);
            s.starvation = starvation;
            s.status.state = State::Playing;
        });
    };

    match runtime {
        None => start(source, None),
        // Network streams are decoded here, not on the audio thread.
        Some(_runtime) => {
            let (pump, buffer) = buffered(source.channels(), source.sample_rate());
            let starvation = buffer.starvation();
            start(Box::new(buffer), Some(starvation));
            pump.run(source);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delay_grows_up_to_a_limit() {
        let seconds: Vec<_> = (0..7).map(|n| retry_delay(n).as_secs()).collect();
        assert_eq!(seconds, [1, 2, 4, 8, 16, 30, 30]);
    }
}

//! Media keys and the desktop's media controls (MPRIS on Linux, the system
//! media transport controls on Windows).

use std::ffi::c_void;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

pub use souvlaki::{MediaControlEvent, SeekDirection};
use souvlaki::{MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};

/// What the desktop is told about the player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    /// The station of a stream.
    pub artist: String,
    pub duration: Option<Duration>,
    /// Whole seconds, so that it does not change on every update.
    pub position: Duration,
    pub playing: bool,
    pub paused: bool,
    /// Volume in percent.
    pub volume: u8,
}

pub struct Media {
    controls: MediaControls,
    events: Receiver<MediaControlEvent>,
    published: Option<NowPlaying>,
}

impl Media {
    /// `hwnd` is the window handle, which Windows requires.
    pub fn new(hwnd: Option<*mut c_void>) -> Result<Self, souvlaki::Error> {
        // MPRIS asks for a unique name per instance.
        let name = format!("subraum.instance{}", std::process::id());
        let mut controls = MediaControls::new(PlatformConfig {
            display_name: "Subraum",
            dbus_name: &name,
            hwnd,
        })?;
        let (sender, events) = channel();
        controls.attach(move |event| {
            sender.send(event).ok();
        })?;
        Ok(Self {
            controls,
            events,
            published: None,
        })
    }

    /// The commands received since the last call.
    pub fn events(&self) -> Vec<MediaControlEvent> {
        self.events.try_iter().collect()
    }

    /// Tells the desktop what has changed.
    pub fn publish(&mut self, now: NowPlaying) -> Result<(), souvlaki::Error> {
        let old = self.published.as_ref();
        if old == Some(&now) {
            return Ok(());
        }
        if old.is_none_or(|old| {
            (&old.title, &old.artist, old.duration) != (&now.title, &now.artist, now.duration)
        }) {
            self.controls.set_metadata(MediaMetadata {
                title: Some(&now.title),
                artist: (!now.artist.is_empty()).then_some(&now.artist),
                duration: now.duration,
                ..MediaMetadata::default()
            })?;
        }
        let progress = Some(MediaPosition(now.position));
        self.controls.set_playback(if now.playing {
            MediaPlayback::Playing { progress }
        } else if now.paused {
            MediaPlayback::Paused { progress }
        } else {
            MediaPlayback::Stopped
        })?;
        #[cfg(target_os = "linux")]
        self.controls.set_volume(f64::from(now.volume) / 100.0)?;
        self.published = Some(now);
        Ok(())
    }
}

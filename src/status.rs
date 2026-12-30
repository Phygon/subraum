//! A summary of the playback, as shown by the window and `subraum status`.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::audio;
use crate::playlist::Repeat;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Stopped,
    Connecting,
    Reconnecting,
    Playing,
    Paused,
    Ended,
    Error,
}

/// A line of `subraum list`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    /// Counted from 1.
    pub index: usize,
    pub current: bool,
    pub name: String,
    /// Path or address.
    pub target: String,
    /// Seconds, unknown for streams.
    pub duration: Option<u64>,
}

impl fmt::Display for Listed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mark = if self.current { '>' } else { ' ' };
        write!(f, "{mark} {:>3}  {}", self.index, self.name)?;
        if let Some(seconds) = self.duration {
            write!(f, "  {}", clock(Duration::from_secs(seconds)))?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub state: State,
    /// What went wrong, if the state is `Error`.
    pub error: Option<String>,
    /// Empty for files.
    pub station: String,
    pub title: String,
    /// Seconds.
    pub position: u64,
    /// Length of a file in seconds, unknown for streams.
    pub duration: Option<u64>,
    /// Percent.
    pub volume: u8,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub recording: bool,
}

/// Formats as minutes and seconds.
pub fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Status {
    pub fn new(status: &audio::Status, volume: u8) -> Self {
        let (state, error) = match &status.state {
            audio::State::Stopped => (State::Stopped, None),
            audio::State::Connecting => (State::Connecting, None),
            audio::State::Reconnecting => (State::Reconnecting, None),
            audio::State::Playing => (State::Playing, None),
            audio::State::Paused => (State::Paused, None),
            audio::State::Ended => (State::Ended, None),
            audio::State::Error(error) => (State::Error, Some(error.clone())),
        };
        Self {
            state,
            error,
            station: status.station.clone(),
            title: status.title.clone(),
            position: status.position.as_secs(),
            duration: status.duration.map(|duration| duration.as_secs()),
            volume,
            shuffle: false,
            repeat: Repeat::Off,
            recording: status.recording,
        }
    }

    /// State and, for streams, the station.
    pub fn headline(&self) -> String {
        let state = match self.state {
            State::Stopped => "Stopped".to_owned(),
            State::Connecting => "Connecting".to_owned(),
            State::Reconnecting => "Reconnecting".to_owned(),
            State::Playing if self.station.is_empty() => "Playing".to_owned(),
            State::Playing => "Live".to_owned(),
            State::Paused => "Paused".to_owned(),
            State::Ended => "Ended".to_owned(),
            State::Error => format!("Error: {}", self.error.as_deref().unwrap_or("unknown")),
        };
        let mark = if self.recording { "● REC " } else { "" };
        if self.station.is_empty() {
            format!("{mark}{state}")
        } else {
            format!("{mark}{state} · {}", self.station)
        }
    }

    /// One line without the parts that keep changing.
    pub fn line(&self) -> String {
        if self.title.is_empty() {
            self.headline()
        } else {
            format!("{} — {}", self.headline(), self.title)
        }
    }

    /// Whether anything but the position differs.
    pub fn differs(&self, other: &Self) -> bool {
        Self {
            position: other.position,
            ..self.clone()
        } != *other
    }

    /// Position and, for files, the length.
    pub fn time(&self) -> String {
        let position = clock(Duration::from_secs(self.position));
        match self.duration {
            Some(duration) => {
                format!("{position} / {}", clock(Duration::from_secs(duration)))
            }
            None => position,
        }
    }
}

/// The lines printed by `subraum status`.
impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}\n{}\n{}  volume {}%",
            self.headline(),
            self.title,
            self.time(),
            self.volume
        )?;
        if self.shuffle {
            f.write_str("  shuffle")?;
        }
        if self.repeat != Repeat::Off {
            write!(f, "  repeat {}", self.repeat.name())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_a_stream() {
        let status = Status::new(
            &audio::Status {
                state: audio::State::Playing,
                station: "SWR3".into(),
                title: "Song".into(),
                position: Duration::from_millis(62_900),
                duration: None,
                recording: false,
            },
            80,
        );
        assert_eq!(status.to_string(), "Live · SWR3\nSong\n1:02  volume 80%");
        assert_eq!(status.line(), "Live · SWR3 — Song");
        let later = Status {
            position: 99,
            ..status.clone()
        };
        assert!(!status.differs(&later));
        assert!(status.differs(&Status { volume: 1, ..later }));
        assert_eq!(
            serde_json::to_string(&status).unwrap(),
            r#"{"state":"playing","error":null,"station":"SWR3","title":"Song","position":62,"duration":null,"volume":80,"shuffle":false,"repeat":"off","recording":false}"#
        );
    }
}

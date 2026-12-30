//! What is restored at the next start.

use serde::{Deserialize, Serialize};

use crate::audio::eq::EqSettings;
use crate::playlist::{Repeat, Track};

pub const FILE: &str = "session.json";

/// How much of the player is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum ViewSize {
    #[default]
    Full,
    Mini,
    Strip,
}

impl ViewSize {
    pub fn next(self) -> Self {
        match self {
            Self::Full => Self::Mini,
            Self::Mini => Self::Strip,
            Self::Strip => Self::Full,
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub tracks: Vec<Track>,
    pub current: Option<usize>,
    pub volume: u8,
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub size: ViewSize,
    #[serde(default)]
    pub eq: EqSettings,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub repeat: Repeat,
    /// Without the title bar of the system.
    #[serde(default)]
    pub frameless: bool,
}

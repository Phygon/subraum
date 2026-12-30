//! The list of files and streams to play.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;
use serde::{Deserialize, Serialize};

const EXTENSIONS: &[&str] = &[
    "aac", "flac", "m4a", "mp3", "mp4", "oga", "ogg", "opus", "wav",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Track {
    File {
        path: PathBuf,
        /// "Artist – Title" from the tags, if the file has a title.
        label: Option<String>,
        seconds: Option<u64>,
    },
    Stream {
        url: String,
        name: String,
    },
}

impl Track {
    /// A file, described by its tags as far as they can be read.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let tagged = lofty::read_from_path(&path).ok();
        let tag = tagged
            .as_ref()
            .and_then(|f| f.primary_tag().or_else(|| f.first_tag()));
        let label = tag.and_then(|tag| {
            let title = tag.title().filter(|t| !t.trim().is_empty())?;
            Some(match tag.artist().filter(|a| !a.trim().is_empty()) {
                Some(artist) => format!("{artist} – {title}"),
                None => title.into_owned(),
            })
        });
        let seconds = tagged
            .map(|f| f.properties().duration().as_secs())
            .filter(|&s| s > 0);
        Self::File {
            path,
            label,
            seconds,
        }
    }

    pub fn duration(&self) -> Option<Duration> {
        match self {
            Self::File { seconds, .. } => seconds.map(Duration::from_secs),
            Self::Stream { .. } => None,
        }
    }

    /// A stream that is only known by its address.
    pub fn url(url: impl Into<String>) -> Self {
        let url = url.into();
        Self::Stream {
            name: url.clone(),
            url,
        }
    }

    /// Interprets a command line argument or a dropped item.
    pub fn is_url(text: &str) -> bool {
        text.starts_with("http://") || text.starts_with("https://")
    }

    pub fn name(&self) -> String {
        match self {
            Self::File {
                label: Some(label), ..
            } => label.clone(),
            Self::File { path, .. } => path
                .file_stem()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            Self::Stream { name, .. } => name.clone(),
        }
    }
}

/// Returns the audio files at `path`, descending into directories, in name order.
pub fn audio_files(path: &Path) -> Vec<Track> {
    let mut found = Vec::new();
    collect(path, &mut found);
    found.into_iter().map(Track::file).collect()
}

fn collect(path: &Path, found: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        let mut children: Vec<_> = entries.flatten().collect();
        children.sort_by_key(|entry| entry.file_name());
        for entry in children {
            // Do not follow links to directories, they can form cycles.
            let linked_dir =
                entry.file_type().is_ok_and(|t| t.is_symlink()) && entry.path().is_dir();
            if !linked_dir {
                collect(&entry.path(), found);
            }
        }
    } else if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|known| e.eq_ignore_ascii_case(known)))
    {
        found.push(path.to_owned());
    }
}

/// What happens at the end of a track and of the playlist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::All => "all",
            Self::One => "one",
        }
    }
}

/// Small xorshift generator, shuffling needs no more.
struct Random(u64);

impl Default for Random {
    fn default() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos() as u64);
        // Zero would stay zero.
        Self(seed | 1)
    }
}

impl Random {
    /// A number below `limit`, which must not be zero.
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

/// Tracks with a current (playing) entry.
#[derive(Default)]
pub struct Playlist {
    tracks: Vec<Track>,
    current: Option<usize>,
    revision: u64,
    pub repeat: Repeat,
    /// The indices of the tracks in the order they are played, empty unless
    /// shuffled.
    order: Vec<usize>,
    shuffle: bool,
    random: Random,
}

impl Playlist {
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// Changes whenever tracks are added or removed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    /// Switches the random order on, starting with the current track, or off.
    pub fn set_shuffle(&mut self, shuffle: bool) {
        if shuffle == self.shuffle {
            return;
        }
        self.shuffle = shuffle;
        self.order.clear();
        if shuffle {
            let current = self.current;
            self.order.extend(current);
            self.mix_in((0..self.tracks.len()).filter(|&i| Some(i) != current));
        }
    }

    /// Puts tracks at random places of the order, after the current one.
    fn mix_in(&mut self, indices: impl Iterator<Item = usize>) {
        for index in indices {
            let first = self.place().map_or(0, |place| place + 1);
            let place = first + self.random.below(self.order.len() - first + 1);
            self.order.insert(place, index);
        }
    }

    /// Where the current track is in the random order.
    fn place(&self) -> Option<usize> {
        let current = self.current?;
        self.order.iter().position(|&i| i == current)
    }

    pub fn extend(&mut self, tracks: impl IntoIterator<Item = Track>) {
        let first = self.tracks.len();
        self.tracks.extend(tracks);
        if self.shuffle {
            self.mix_in(first..self.tracks.len());
        }
        self.revision += 1;
    }

    /// The position of the stream with this address.
    pub fn find_stream(&self, wanted: &str) -> Option<usize> {
        self.tracks
            .iter()
            .position(|t| matches!(t, Track::Stream { url, .. } if url == wanted))
    }

    /// Makes `index` the current track and returns it.
    pub fn select(&mut self, index: usize) -> Option<&Track> {
        if index >= self.tracks.len() {
            return None;
        }
        // A track picked by hand is played now, the others keep their turn.
        if self.shuffle
            && self.current != Some(index)
            && self.next_index() != Some(index)
            && self.previous_index() != Some(index)
        {
            self.order.retain(|&i| i != index);
            let place = self.place().map_or(0, |place| place + 1);
            self.order.insert(place, index);
        }
        self.current = Some(index);
        self.tracks.get(index)
    }

    /// The track to skip to, if there is one.
    pub fn next_index(&self) -> Option<usize> {
        let place = if self.shuffle {
            self.place()
        } else {
            self.current
        };
        let mut next = place.map_or(0, |place| place + 1);
        if next >= self.tracks.len() {
            if self.repeat != Repeat::All || self.tracks.is_empty() {
                return None;
            }
            next = 0;
        }
        Some(if self.shuffle { self.order[next] } else { next })
    }

    pub fn previous_index(&self) -> Option<usize> {
        let place = if self.shuffle {
            self.place()?
        } else {
            self.current?
        };
        let previous = match place.checked_sub(1) {
            Some(previous) => previous,
            None if self.repeat == Repeat::All => self.tracks.len() - 1,
            None => return None,
        };
        Some(if self.shuffle {
            self.order[previous]
        } else {
            previous
        })
    }

    /// The track to play when the current one has ended.
    pub fn following_index(&self) -> Option<usize> {
        match self.repeat {
            Repeat::One => self.current,
            Repeat::Off | Repeat::All => self.next_index(),
        }
    }

    pub fn clear(&mut self) {
        self.tracks.clear();
        self.order.clear();
        self.current = None;
        self.revision += 1;
    }

    /// Removes a track. Returns true if it was the current one.
    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.tracks.len() {
            return false;
        }
        self.tracks.remove(index);
        self.order.retain(|&i| i != index);
        for i in &mut self.order {
            *i -= usize::from(*i > index);
        }
        self.revision += 1;
        match self.current {
            Some(current) if current == index => {
                self.current = None;
                true
            }
            Some(current) if current > index => {
                self.current = Some(current - 1);
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Playlist {
        let mut list = Playlist::default();
        list.extend(["a", "b", "c"].map(Track::url));
        list
    }

    #[test]
    fn next_and_previous_stop_at_the_ends() {
        let mut list = list();
        assert_eq!(list.previous_index(), None);
        assert_eq!(list.next_index(), Some(0));
        list.select(2);
        assert_eq!(list.next_index(), None);
        assert_eq!(list.previous_index(), Some(1));
    }

    #[test]
    fn removing_keeps_the_current_track() {
        let mut list = list();
        list.select(1);
        assert!(!list.remove(0));
        assert_eq!(list.current(), Some(0));
        assert!(list.remove(0));
        assert_eq!(list.current(), None);
        assert!(!list.remove(9));
    }

    #[test]
    fn repeating_wraps_around() {
        let mut list = list();
        list.select(2);
        list.repeat = Repeat::All;
        assert_eq!(list.next_index(), Some(0));
        assert_eq!(list.following_index(), Some(0));
        list.repeat = Repeat::One;
        assert_eq!(list.next_index(), None);
        assert_eq!(list.following_index(), Some(2));
    }

    #[test]
    fn shuffling_plays_every_track_once() {
        let mut list = list();
        list.select(1);
        list.set_shuffle(true);
        list.extend(["d", "e"].map(Track::url));
        list.remove(0);
        let mut played = vec![list.current().unwrap()];
        while let Some(next) = list.next_index() {
            list.select(next);
            played.push(next);
        }
        assert_eq!(played[0], 0);
        assert_eq!(list.previous_index(), Some(played[2]));
        played.sort();
        assert_eq!(played, [0, 1, 2, 3]);
    }

    #[test]
    fn a_picked_track_does_not_skip_others() {
        let mut list = list();
        list.set_shuffle(true);
        let order = list.order.clone();
        list.select(order[0]);
        list.select(order[2]);
        assert_eq!(list.previous_index(), Some(order[0]));
        assert_eq!(list.next_index(), Some(order[1]));
    }

    #[test]
    fn finds_audio_files_in_name_order() {
        let root = std::env::temp_dir().join(format!("subraum-test-{}", std::process::id()));
        fs::create_dir_all(root.join("b")).unwrap();
        for name in ["c.MP3", "a.flac", "cover.jpg", "b/d.ogg"] {
            fs::write(root.join(name), "").unwrap();
        }
        let names: Vec<_> = audio_files(&root).iter().map(Track::name).collect();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(names, ["a", "d", "c"]);
    }
}

//! Records web radio: writes the stream as it is received into one file per
//! title.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::Shared;

/// Where recordings are kept, one folder per station.
pub fn default_folder() -> Option<PathBuf> {
    dirs::audio_dir()
        .or_else(dirs::home_dir)
        .map(|dir| dir.join("Subraum"))
}

/// Makes a text usable as a file name, on Windows too.
fn file_name(text: &str) -> String {
    let name: String = text
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        // Leaves room for the extension within the usual 255 bytes.
        .scan(0, |length, c| {
            *length += c.len_utf8();
            (*length <= 180).then_some(c)
        })
        .collect();
    name.trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned()
}

/// The folder of a station: its name, or the server of an unnamed one.
fn station_folder(station: &str) -> String {
    let name = match station.split_once("://") {
        Some((_, address)) => address.split(['/', '?', '#']).next().unwrap_or(address),
        None => station,
    };
    let name = file_name(name);
    if name.is_empty() {
        "Radio".to_owned()
    } else {
        name
    }
}

/// Creates a new file, never overwriting one.
fn create(folder: &Path, name: &str, extension: &str) -> io::Result<File> {
    fs::create_dir_all(folder)?;
    let mut number = 1;
    loop {
        let suffix = if number == 1 {
            String::new()
        } else {
            format!(" ({number})")
        };
        let path = folder.join(format!("{name}{suffix}.{extension}"));
        match File::create_new(path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            result => return result,
        }
    }
}

/// Passes a stream through to its decoder and, while recording is on, writes
/// it to disk.
pub(super) struct Tee<R> {
    reader: R,
    extension: &'static str,
    shared: Arc<Mutex<Shared>>,
    generation: u64,
    /// Where the reader is, and how far it has ever been. Decoders go back
    /// while probing, which must not be recorded twice.
    position: u64,
    seen: u64,
    /// The open file and the title it belongs to.
    file: Option<(File, String)>,
}

impl<R> Tee<R> {
    pub(super) fn new(
        reader: R,
        extension: &'static str,
        shared: Arc<Mutex<Shared>>,
        generation: u64,
    ) -> Self {
        Self {
            reader,
            extension,
            shared,
            generation,
            position: 0,
            seen: 0,
            file: None,
        }
    }

    fn record(&mut self, data: &[u8]) {
        let (folder, station, title) = {
            let shared = self.shared.lock().unwrap();
            match &shared.record {
                Some(folder) if shared.generation == self.generation => (
                    folder.clone(),
                    shared.status.station.clone(),
                    shared.status.title.clone(),
                ),
                _ => {
                    self.file = None;
                    return;
                }
            }
        };
        if let Err(error) = self.write(&folder, &station, title, data) {
            self.file = None;
            let mut shared = self.shared.lock().unwrap();
            if shared.generation == self.generation {
                shared.record = None;
                shared.record_error = Some(error.to_string());
            }
        }
    }

    fn write(
        &mut self,
        folder: &Path,
        station: &str,
        title: String,
        data: &[u8],
    ) -> io::Result<()> {
        if self.file.as_ref().is_none_or(|(_, of)| *of != title) {
            let mut name = file_name(&title);
            if name.is_empty() {
                name = chrono::Local::now().format("%Y-%m-%d %H-%M-%S").to_string();
            }
            let station = folder.join(station_folder(station));
            let file = create(&station, &name, self.extension)?;
            self.file = Some((file, title));
        }
        match &mut self.file {
            Some((file, _)) => file.write_all(data),
            None => Ok(()),
        }
    }
}

impl<R: Read> Read for Tee<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.reader.read(buffer)?;
        let start = self.position;
        self.position += read as u64;
        if self.position > self.seen {
            let old = self.seen.saturating_sub(start) as usize;
            self.seen = self.position;
            self.record(&buffer[old..read]);
        }
        Ok(read)
    }
}

impl<R: Seek> Seek for Tee<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.position = self.reader.seek(to)?;
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn names_are_safe() {
        assert_eq!(file_name("AC/DC: T.N.T?"), "AC_DC_ T.N.T_");
        assert_eq!(file_name(" .. "), "");
        assert_eq!(
            station_folder("https://a.example:80/x.m3u8"),
            "a.example_80"
        );
        assert!(file_name(&"ä".repeat(300)).len() <= 180);
    }

    #[test]
    fn writes_one_file_per_title_and_nothing_twice() {
        let root = std::env::temp_dir().join(format!("subraum-rec-{}", std::process::id()));
        let shared = Arc::new(Mutex::new(Shared::default()));
        {
            let mut shared = shared.lock().unwrap();
            shared.record = Some(root.clone());
            shared.status.station = "FM".into();
            shared.status.title = "One".into();
        }
        let mut tee = Tee::new(Cursor::new(*b"abcdefgh"), "mp3", shared.clone(), 0);
        let mut block = [0; 4];
        tee.read_exact(&mut block).unwrap();
        tee.seek(SeekFrom::Start(2)).unwrap();
        tee.read_exact(&mut block).unwrap();
        shared.lock().unwrap().status.title = "Two".into();
        tee.read_exact(&mut block[..2]).unwrap();
        shared.lock().unwrap().record = None;
        assert_eq!(fs::read(root.join("FM/One.mp3")).unwrap(), b"abcdef");
        assert_eq!(fs::read(root.join("FM/Two.mp3")).unwrap(), b"gh");
        create(&root.join("FM"), "One", "mp3").unwrap();
        assert!(root.join("FM/One (2).mp3").exists());
        fs::remove_dir_all(root).unwrap();
    }
}

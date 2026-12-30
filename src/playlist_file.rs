//! M3U and PLS playlists.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::playlist::Track;

/// One line of a playlist: an address or a path, and its name if it has one.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub target: String,
    pub name: Option<String>,
}

fn extension(path: &str) -> Option<String> {
    let extension = Path::new(path).extension()?.to_str()?;
    Some(extension.to_ascii_lowercase())
}

pub fn is_playlist(path: &Path) -> bool {
    path.to_str()
        .and_then(extension)
        .is_some_and(|e| ["m3u", "m3u8", "pls"].contains(&e.as_str()))
}

/// Whether an address leads to a playlist rather than to audio. `.m3u8` is
/// left out, it usually means HLS.
pub fn is_station_link(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    extension(path).is_some_and(|e| e == "m3u" || e == "pls")
}

/// Reads the text of either format. HLS is not a playlist of tracks and
/// yields nothing.
pub fn parse(text: &str) -> Vec<Entry> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines = || text.lines().map(str::trim).filter(|line| !line.is_empty());
    if lines().any(|line| line.starts_with("#EXT-X-")) {
        return Vec::new();
    }
    if lines()
        .next()
        .is_some_and(|line| line.eq_ignore_ascii_case("[playlist]"))
    {
        parse_pls(lines())
    } else {
        parse_m3u(lines())
    }
}

fn parse_m3u<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut name = None;
    for line in lines {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            name = info
                .split_once(',')
                .map(|(_, name)| name.trim().to_owned())
                .filter(|name| !name.is_empty());
        } else if !line.starts_with('#') {
            entries.push(Entry {
                target: line.to_owned(),
                name: name.take(),
            });
        }
    }
    entries
}

fn parse_pls<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<Entry> {
    let mut files = std::collections::BTreeMap::new();
    let mut titles = std::collections::HashMap::new();
    for (key, value) in lines.filter_map(|line| line.split_once('=')) {
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        if let Some(number) = key.strip_prefix("file").and_then(|n| n.parse::<u32>().ok()) {
            files.insert(number, value.to_owned());
        } else if let Some(number) = key
            .strip_prefix("title")
            .and_then(|n| n.parse::<u32>().ok())
        {
            titles.insert(number, value.to_owned());
        }
    }
    files
        .into_iter()
        .map(|(number, target)| Entry {
            target,
            name: titles.remove(&number),
        })
        .collect()
}

/// Old playlists are often Latin-1.
pub fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect())
}

fn unescape(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let code = (first == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match code {
            Some(byte) => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            None => {
                bytes.push(first);
                rest = tail;
            }
        }
    }
    decode(bytes)
}

/// Finds the file an entry means, relative to the folder of the playlist.
fn locate(target: &str, folder: &Path) -> Option<PathBuf> {
    let path = match target.strip_prefix("file://") {
        Some(uri) => PathBuf::from(unescape(uri)),
        None => folder.join(target),
    };
    if path.is_file() {
        return Some(path);
    }
    // Written on Windows.
    let path = folder.join(target.replace('\\', "/"));
    path.is_file().then_some(path)
}

/// The tracks of a playlist file. Entries that are missing are left out, as
/// are playlists inside of playlists.
pub fn load(path: &Path) -> io::Result<Vec<Track>> {
    let text = decode(fs::read(path)?);
    let folder = path.parent().unwrap_or(Path::new(""));
    Ok(parse(&text)
        .into_iter()
        .filter_map(|entry| {
            if Track::is_url(&entry.target) {
                let name = entry.name.unwrap_or_else(|| entry.target.clone());
                return Some(Track::Stream {
                    url: entry.target,
                    name,
                });
            }
            let file = locate(&entry.target, folder).filter(|file| !is_playlist(file))?;
            let mut track = Track::file(file);
            // A name that is just the file name says nothing new.
            let file_name = track.name();
            if let Track::File { label, .. } = &mut track
                && label.is_none()
                && entry.name.as_ref() != Some(&file_name)
            {
                *label = entry.name;
            }
            Some(track)
        })
        .collect())
}

/// Writes an extended M3U file. Files below its folder are written relative
/// to it, so that both can be moved together.
pub fn save(path: &Path, tracks: &[Track]) -> io::Result<()> {
    if !extension(&path.to_string_lossy()).is_some_and(|e| e == "m3u" || e == "m3u8") {
        return Err(io::Error::other("the name must end in .m3u or .m3u8"));
    }
    let folder = path.parent().unwrap_or(Path::new(""));
    let mut text = String::from("#EXTM3U\n");
    for track in tracks {
        let seconds = track.duration().map_or(-1, |d| d.as_secs() as i64);
        let name = track.name().replace(['\r', '\n'], " ");
        let target = match track {
            Track::Stream { url, .. } => url.clone(),
            Track::File { path, .. } => {
                let path = path.strip_prefix(folder).unwrap_or(path);
                let target = path
                    .to_str()
                    .filter(|p| !p.contains(['\r', '\n']))
                    .ok_or_else(|| {
                        io::Error::other(format!("cannot write the path {}", path.display()))
                    })?;
                // Would be read as a comment.
                if target.starts_with('#') {
                    format!("./{target}")
                } else {
                    target.to_owned()
                }
            }
        };
        text.push_str(&format!("#EXTINF:{seconds},{name}\n{target}\n"));
    }
    fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(target: &str, name: Option<&str>) -> Entry {
        Entry {
            target: target.into(),
            name: name.map(Into::into),
        }
    }

    #[test]
    fn reads_both_formats() {
        let m3u = "\u{feff}#EXTM3U\r\n#EXTINF:-1,One\r\nhttp://a\r\n\r\nb.mp3\r\n";
        assert_eq!(
            parse(m3u),
            [entry("http://a", Some("One")), entry("b.mp3", None)]
        );
        let pls = "[playlist]\nFile2=http://b\nFile1=http://a\nTitle1=One\nNumberOfEntries=2";
        assert_eq!(
            parse(pls),
            [entry("http://a", Some("One")), entry("http://b", None)]
        );
        assert!(parse("#EXTM3U\n#EXT-X-VERSION:3\nsegment.ts").is_empty());
    }

    #[test]
    fn recognises_station_links() {
        assert!(is_station_link("http://a/listen.PLS?sid=1"));
        assert!(is_station_link("http://a/x.m3u"));
        assert!(!is_station_link("http://a/x.m3u8"));
        assert!(!is_station_link("http://a/stream;"));
    }

    #[test]
    fn saved_playlists_can_be_loaded() {
        let root = std::env::temp_dir().join(format!("subraum-m3u-{}", std::process::id()));
        fs::create_dir_all(root.join("album")).unwrap();
        for name in ["album/a b.mp3", "#1.mp3"] {
            fs::write(root.join(name), "").unwrap();
        }
        let tracks = [
            Track::file(root.join("album/a b.mp3")),
            Track::file(root.join("#1.mp3")),
            Track::Stream {
                url: "http://a".into(),
                name: "A".into(),
            },
        ];
        let list = root.join("list.m3u8");
        save(&list, &tracks).unwrap();
        let text = fs::read_to_string(&list).unwrap();
        assert!(text.contains("\nalbum/a b.mp3\n"));
        let loaded = load(&list).unwrap();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[0], tracks[0]);
        assert_eq!(loaded[2], tracks[2]);

        let uri = format!("file://{}/album/a%20b.mp3\nmissing.mp3\n", root.display());
        fs::write(&list, uri).unwrap();
        assert_eq!(load(&list).unwrap(), tracks[..1]);
        assert!(save(&root.join("list.txt"), &tracks).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}

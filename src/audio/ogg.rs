//! Splits an Ogg stream for recording. Web radio starts a new logical stream
//! for every title, and each file needs the header pages of its stream.

const HEADER: usize = 27;
/// Header pages of a stream are small, cover art in the comments aside.
const MAX_HEADERS: usize = 1024 * 1024;

pub(super) struct Page<'a> {
    pub bytes: &'a [u8],
    body: usize,
    /// Begins a logical stream.
    first: bool,
    /// Ends no packet with audio in it: its position is zero or unset.
    header: bool,
}

/// The page at the start of `data` and whether all of it is there, or the
/// number of bytes to drop to find the next one.
fn page(data: &[u8]) -> Result<Option<Page<'_>>, usize> {
    if data.len() < HEADER {
        return Ok(None);
    }
    if &data[..4] != b"OggS" {
        let next = data[1..].iter().position(|&b| b == b'O');
        return Err(next.map_or(data.len(), |at| at + 1));
    }
    let body = HEADER + usize::from(data[26]);
    let Some(segments) = data.get(HEADER..body) else {
        return Ok(None);
    };
    let length = body + segments.iter().map(|&s| usize::from(s)).sum::<usize>();
    let Some(bytes) = data.get(..length) else {
        return Ok(None);
    };
    let position = position(data);
    Ok(Some(Page {
        bytes,
        body,
        first: data[5] & 2 != 0,
        header: position == 0 || position == -1,
    }))
}

/// Where in its stream the audio of a page ends, -1 if it ends none.
fn position(page: &[u8]) -> i64 {
    i64::from_le_bytes(page[6..14].try_into().unwrap_or_default())
}

fn checksum(data: &[u8]) -> u32 {
    data.iter().fold(0, |sum, &byte| {
        (0..8).fold(sum ^ (u32::from(byte) << 24), |sum, _| {
            (sum << 1)
                ^ if sum & 0x8000_0000 != 0 {
                    0x04c1_1db7
                } else {
                    0
                }
        })
    })
}

/// The page as it belongs into a file which starts at `start` of its stream:
/// with its position counted from there and numbered without a gap. Players
/// would otherwise take the time since the station started as the length.
pub(super) fn rebased(page: &[u8], start: i64, number: u32) -> Vec<u8> {
    let mut page = page.to_vec();
    let end = position(&page);
    if end != -1 {
        page[6..14].copy_from_slice(&end.saturating_sub(start).max(0).to_le_bytes());
    }
    page[18..22].copy_from_slice(&number.to_le_bytes());
    page[22..26].fill(0);
    let sum = checksum(&page);
    page[22..26].copy_from_slice(&sum.to_le_bytes());
    page
}

/// What a page means for the recording.
pub(super) enum Event<'a> {
    /// A new title begins.
    NewStream,
    /// A page with audio, with the headers a file has to begin with and the
    /// position its audio starts at.
    Audio {
        headers: &'a [u8],
        header_pages: u32,
        page: &'a [u8],
        start: i64,
    },
}

#[derive(Default)]
pub(super) struct Splitter {
    pending: Vec<u8>,
    headers: Vec<u8>,
    /// The bodies of the header pages, where the comments are.
    packets: Vec<u8>,
    in_headers: bool,
    header_pages: u32,
    /// Where the audio of the last page ended.
    position: i64,
}

impl Splitter {
    pub(super) fn push(&mut self, data: &[u8], mut each: impl FnMut(Event<'_>, &Comments)) {
        self.pending.extend_from_slice(data);
        let mut start = 0;
        loop {
            let found = match page(&self.pending[start..]) {
                Ok(Some(found)) => found,
                Ok(None) => break,
                Err(skip) => {
                    start += skip;
                    continue;
                }
            };
            start += found.bytes.len();
            if found.first {
                // Several streams may begin side by side.
                if !self.in_headers {
                    self.headers.clear();
                    self.packets.clear();
                    self.in_headers = true;
                    self.header_pages = 0;
                    self.position = 0;
                    each(Event::NewStream, &Comments(&self.packets));
                }
            } else if !found.header {
                self.in_headers = false;
            }
            if self.in_headers {
                if self.headers.len() < MAX_HEADERS {
                    self.header_pages += 1;
                    self.headers.extend_from_slice(found.bytes);
                    self.packets.extend_from_slice(&found.bytes[found.body..]);
                }
            } else if !self.headers.is_empty() {
                let event = Event::Audio {
                    headers: &self.headers,
                    header_pages: self.header_pages,
                    page: found.bytes,
                    start: self.position,
                };
                each(event, &Comments(&self.packets));
                let end = position(found.bytes);
                if end != -1 {
                    self.position = end;
                }
            }
        }
        self.pending.drain(..start);
    }
}

/// The header packets of a stream.
pub(super) struct Comments<'a>(&'a [u8]);

impl Comments<'_> {
    pub(super) fn extension(&self) -> &'static str {
        if self.0.starts_with(b"OpusHead") {
            "opus"
        } else {
            "ogg"
        }
    }

    /// "Artist - Title", if the stream names one.
    pub(super) fn title(&self) -> Option<String> {
        let data = self.0;
        let after = |marker: &[u8]| {
            let at = data.windows(marker.len()).position(|w| w == marker)?;
            Some(&data[at + marker.len()..])
        };
        let mut rest = after(b"OpusTags").or_else(|| after(b"\x03vorbis"))?;
        let mut take = |length: usize| {
            let (part, tail) = rest.split_at_checked(length)?;
            rest = tail;
            Some(part)
        };
        let number = |bytes: &[u8]| Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize);
        let vendor = number(take(4)?)?;
        take(vendor)?;
        let count = number(take(4)?)?;
        let (mut artist, mut title) = (None, None);
        for _ in 0..count {
            let length = number(take(4)?)?;
            let comment = String::from_utf8_lossy(take(length)?);
            if let Some((key, value)) = comment.split_once('=')
                && !value.trim().is_empty()
            {
                if key.eq_ignore_ascii_case("artist") {
                    artist = Some(value.to_owned());
                } else if key.eq_ignore_ascii_case("title") {
                    title = Some(value.to_owned());
                }
            }
        }
        let title = title?;
        Some(match artist {
            Some(artist) => format!("{artist} - {title}"),
            None => title,
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::audio) fn make_page(kind: u8, position: i64, body: &[u8]) -> Vec<u8> {
        let mut page = b"OggS\0".to_vec();
        page.push(kind);
        page.extend(position.to_le_bytes());
        page.extend([0; 12]);
        page.push(1);
        page.push(body.len() as u8);
        page.extend(body);
        page
    }

    fn comments(title: &str) -> Vec<u8> {
        let comment = format!("TITLE={title}");
        let mut body = b"OpusTags\0\0\0\0\x01\0\0\0".to_vec();
        body.extend((comment.len() as u32).to_le_bytes());
        body.extend(comment.bytes());
        body
    }

    #[test]
    fn counts_a_late_file_from_its_start() {
        let page = rebased(&make_page(0, 5000, b"audio"), 4000, 2);
        assert_eq!(position(&page), 1000);
        assert_eq!(page[18], 2);
        // The check value of this CRC for "123456789".
        assert_eq!(checksum(b"123456789"), 0x89a1_897f);
    }

    #[test]
    fn splits_at_new_streams_and_keeps_the_headers() {
        let mut stream = b"junk".to_vec();
        for title in ["One", "Two"] {
            stream.extend(make_page(2, 0, b"OpusHead"));
            stream.extend(make_page(0, 0, &comments(title)));
            stream.extend(make_page(0, 960, b"audio"));
        }
        let mut splitter = Splitter::default();
        let mut seen = Vec::new();
        // In small pieces, as a network delivers them.
        for piece in stream.chunks(7) {
            splitter.push(piece, |event, comments| match event {
                Event::NewStream => seen.push("new".to_owned()),
                Event::Audio { headers, page, .. } => {
                    assert!(headers.starts_with(b"OggS") && page.ends_with(b"audio"));
                    assert_eq!(comments.extension(), "opus");
                    seen.push(comments.title().unwrap());
                }
            });
        }
        assert_eq!(seen, ["new", "One", "new", "Two"]);
    }
}

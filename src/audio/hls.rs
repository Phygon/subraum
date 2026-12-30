//! HLS radio: follows the playlist, fetches the segments and hands on their
//! audio as one continuous stream of MP3 or AAC (ADTS).
//!
//! Segments in fragmented MP4 and encrypted ones are not supported.

use std::error::Error;
use std::io::{Cursor, Read};
use std::time::Duration;

use id3::TagLike;
use m3u8_rs::{KeyMethod, MasterPlaylist, MediaPlaylist, MediaSegment, Playlist};
use mpeg2ts::es::StreamType;
use mpeg2ts::ts::{Pid, ReadTsPacket, TsPacket, TsPacketReader, TsPayload};
use stream_download::http::reqwest::{Client, Url};
use tokio::io::{AsyncWriteExt, DuplexStream};
use tokio::sync::oneshot;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Codec {
    Aac,
    Mp3,
}

/// How many segments before the live end playback starts.
const BACKLOG: usize = 3;
/// Failed requests in a row before the stream counts as lost.
const RETRIES: u32 = 4;
const MAX_SEGMENT: usize = 8 * 1024 * 1024;

/// What a segment holds.
struct Audio {
    codec: Codec,
    data: Vec<u8>,
    /// "Artist - Title" from ID3 metadata.
    title: Option<String>,
}

/// Starts fetching the stream at `url`. Returns once its first audio is known,
/// with the codec and the end to read it from. The fetching stops when that
/// end is dropped.
pub(super) async fn open(
    client: Client,
    url: &str,
    on_title: impl Fn(String) + Send + 'static,
) -> Result<(Codec, DuplexStream)> {
    let (writer, reader) = tokio::io::duplex(64 * 1024);
    let (ready, codec) = oneshot::channel();
    let url = Url::parse(url)?;
    tokio::spawn(async move {
        let mut ready = Some(ready);
        if let Err(error) = feed(&client, url, writer, &mut ready, on_title).await {
            match ready.take() {
                Some(ready) => drop(ready.send(Err(error))),
                None => eprintln!("HLS stream lost: {error}"),
            }
        }
    });
    let codec = codec.await.map_err(|_| "the stream has no audio")??;
    Ok((codec, reader))
}

async fn get(client: &Client, url: Url, limit: usize) -> Result<(Url, Vec<u8>)> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(10))
        .send()
        .await?
        .error_for_status()?;
    // Relative addresses count from where redirects have led.
    let url = response.url().clone();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() > limit {
            return Err("the server sends too much data".into());
        }
    }
    Ok((url, body))
}

async fn playlist(client: &Client, url: Url) -> Result<(Url, Playlist)> {
    let (url, body) = get(client, url, 1024 * 1024).await?;
    let playlist = m3u8_rs::parse_playlist_res(&body).map_err(|_| "not an HLS playlist")?;
    Ok((url, playlist))
}

/// The best audio-only variant, or else the smallest one with video.
fn variant(master: &MasterPlaylist) -> Option<&str> {
    let playable = || master.variants.iter().filter(|v| !v.is_i_frame);
    playable()
        .filter(|v| v.resolution.is_none())
        .max_by_key(|v| v.bandwidth)
        .or_else(|| playable().min_by_key(|v| v.bandwidth))
        .map(|v| v.uri.as_str())
}

/// The segments which have not been played yet, with their numbers.
fn fresh(media: &MediaPlaylist, next: Option<u64>) -> Vec<(u64, &MediaSegment)> {
    let first = media.media_sequence;
    let count = media.segments.len() as u64;
    let start = match next {
        // The server has restarted its numbering, or we fell far behind.
        Some(next) if next > first + count + BACKLOG as u64 || next < first => None,
        next => next,
    };
    let start = start.unwrap_or(if media.end_list {
        first
    } else {
        first + count.saturating_sub(BACKLOG as u64)
    });
    (first..)
        .zip(&media.segments)
        .filter(|(number, _)| *number >= start)
        .collect()
}

async fn feed(
    client: &Client,
    url: Url,
    mut out: DuplexStream,
    ready: &mut Option<oneshot::Sender<Result<Codec>>>,
    on_title: impl Fn(String),
) -> Result<()> {
    let (mut url, mut list) = playlist(client, url).await?;
    if let Playlist::MasterPlaylist(master) = &list {
        let chosen = variant(master).ok_or("the stream has no variant to play")?;
        (url, list) = playlist(client, url.join(chosen)?).await?;
    }
    let mut next = None;
    let mut codec = None;
    let mut failures = 0;
    loop {
        let Playlist::MediaPlaylist(media) = &list else {
            return Err("nested HLS playlists are not supported".into());
        };
        let mut fetched = false;
        for (number, segment) in fresh(media, next) {
            if segment.map.is_some() {
                return Err("fragmented MP4 streams are not supported".into());
            }
            if segment
                .key
                .as_ref()
                .is_some_and(|key| key.method != KeyMethod::None)
            {
                return Err("encrypted streams are not supported".into());
            }
            let address = url.join(&segment.uri)?;
            let body = match get(client, address, MAX_SEGMENT).await {
                Ok((_, body)) => body,
                // A single missing segment is only a gap.
                Err(error) if failures < RETRIES && codec.is_some() => {
                    eprintln!("Skipped an HLS segment: {error}");
                    failures += 1;
                    next = Some(number + 1);
                    continue;
                }
                Err(error) => return Err(error),
            };
            failures = 0;
            next = Some(number + 1);
            fetched = true;
            let audio = unpack(&body)?;
            if *codec.get_or_insert(audio.codec) != audio.codec {
                return Err("the stream changed its format".into());
            }
            if let Some(ready) = ready.take() {
                let _ = ready.send(Ok(audio.codec));
            }
            if let Some(title) = audio.title {
                on_title(title);
            }
            // Fails once the player is gone.
            if out.write_all(&audio.data).await.is_err() {
                return Ok(());
            }
        }
        if media.end_list {
            return Ok(());
        }
        let pause = Duration::from_secs(media.target_duration.clamp(2, 20)) / 2;
        if !fetched {
            tokio::time::sleep(pause).await;
        }
        match playlist(client, url.clone()).await {
            Ok((_, fresh)) => list = fresh,
            Err(error) if failures < RETRIES => {
                eprintln!("Could not reload the HLS playlist: {error}");
                failures += 1;
                tokio::time::sleep(pause).await;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Takes the audio out of a segment.
fn unpack(segment: &[u8]) -> Result<Audio> {
    if segment.first() == Some(&TsPacket::SYNC_BYTE) {
        return demux(segment);
    }
    // Packed audio: ID3 tags, then plain frames.
    let mut rest = segment;
    let mut title = None;
    while let Some(length) = id3_length(rest) {
        let (tag, tail) = rest.split_at(length.min(rest.len()));
        title = title.or_else(|| id3_title(tag));
        rest = tail;
    }
    let codec = match rest {
        [0xff, second, ..] if second & 0xf6 == 0xf0 => Codec::Aac,
        [0xff, second, ..] if second & 0xe0 == 0xe0 => Codec::Mp3,
        _ => return Err("unsupported audio format in the stream".into()),
    };
    Ok(Audio {
        codec,
        data: rest.to_vec(),
        title,
    })
}

/// Size of the ID3v2 tag at the start of `data`, if there is one.
fn id3_length(data: &[u8]) -> Option<usize> {
    let header = data.get(..10)?;
    if &header[..3] != b"ID3" {
        return None;
    }
    let size = header[6..]
        .iter()
        .fold(0, |size, &byte| (size << 7) | usize::from(byte & 0x7f));
    let footer = if header[5] & 0x10 != 0 { 10 } else { 0 };
    Some(10 + size + footer)
}

fn id3_title(tag: &[u8]) -> Option<String> {
    let tag = id3::Tag::read_from2(Cursor::new(tag)).ok()?;
    let title = tag.title().filter(|t| !t.trim().is_empty())?;
    Some(match tag.artist().filter(|a| !a.trim().is_empty()) {
        Some(artist) => format!("{artist} - {title}"),
        None => title.to_owned(),
    })
}

/// The id of the table a transport packet starts, if it starts one.
fn table_id(packet: &[u8]) -> Option<u8> {
    let starts = packet.get(1)? & 0x40 != 0;
    let adaptation = if packet.get(3)? & 0x20 != 0 {
        1 + usize::from(*packet.get(4)?)
    } else {
        0
    };
    // The payload of a table begins with the distance to it.
    let pointer = 4 + adaptation;
    let table = pointer + 1 + usize::from(*packet.get(pointer)?);
    packet.get(table).copied().filter(|_| starts)
}

/// The packets which tell what the others are. Some servers send data before
/// them, which the parser cannot read without.
fn tables(segment: &[u8]) -> Vec<u8> {
    const PAT: u8 = 0;
    const PMT: u8 = 2;
    let packets = || segment.as_chunks::<{ TsPacket::SIZE }>().0.iter();
    let pat = packets().find(|p| p[1] & 0x1f == 0 && p[2] == 0 && table_id(*p) == Some(PAT));
    let pmt = packets().find(|p| table_id(*p) == Some(PMT));
    [pat, pmt]
        .into_iter()
        .flatten()
        .flatten()
        .copied()
        .collect()
}

/// Collects the first audio track and the ID3 metadata of an MPEG transport
/// stream.
fn demux(segment: &[u8]) -> Result<Audio> {
    let tables = tables(segment);
    let mut reader = TsPacketReader::new(tables.as_slice().chain(segment));
    let mut track: Option<(Pid, Codec)> = None;
    let mut metadata_pid = None;
    let mut data = Vec::new();
    let mut metadata = Vec::new();
    // Reading stops at the first damaged packet.
    while let Ok(Some(packet)) = reader.read_ts_packet() {
        let pid = packet.header.pid;
        let audio = track.is_some_and(|(audio, _)| audio == pid);
        match packet.payload {
            Some(TsPayload::Pmt(pmt)) => {
                for stream in &pmt.es_info {
                    let codec = match stream.stream_type {
                        StreamType::AdtsAac => Codec::Aac,
                        StreamType::Mpeg1Audio | StreamType::Mpeg2HalvedSampleRateAudio => {
                            Codec::Mp3
                        }
                        StreamType::PacketizedMetadata => {
                            metadata_pid = Some(stream.elementary_pid);
                            continue;
                        }
                        _ => continue,
                    };
                    track.get_or_insert((stream.elementary_pid, codec));
                }
            }
            Some(TsPayload::PesStart(pes)) if audio => data.extend_from_slice(&pes.data),
            Some(TsPayload::PesContinuation(bytes)) if audio => data.extend_from_slice(&bytes),
            Some(TsPayload::PesStart(pes)) if Some(pid) == metadata_pid => {
                metadata.extend_from_slice(&pes.data);
            }
            Some(TsPayload::PesContinuation(bytes)) if Some(pid) == metadata_pid => {
                metadata.extend_from_slice(&bytes);
            }
            _ => {}
        }
    }
    let (_, codec) = track.ok_or("no MP3 or AAC audio in the stream")?;
    // Several tags may have been collected, the last one is the newest.
    let title = (0..metadata.len())
        .rev()
        .filter(|&at| metadata[at..].starts_with(b"ID3"))
        .find_map(|at| id3_title(&metadata[at..]));
    Ok(Audio { codec, data, title })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(sequence: u64, count: usize, end: &str) -> MediaPlaylist {
        let segments: String = (0..count)
            .map(|i| format!("#EXTINF:6,\n{i}.ts\n"))
            .collect();
        let text = format!(
            "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXT-X-MEDIA-SEQUENCE:{sequence}\n{segments}{end}"
        );
        m3u8_rs::parse_media_playlist_res(text.as_bytes()).unwrap()
    }

    fn numbers(list: &MediaPlaylist, next: Option<u64>) -> Vec<u64> {
        fresh(list, next).iter().map(|(n, _)| *n).collect()
    }

    #[test]
    fn follows_the_live_edge() {
        let list = media(100, 6, "");
        assert_eq!(numbers(&list, None), [103, 104, 105]);
        assert_eq!(numbers(&list, Some(105)), [105]);
        assert!(numbers(&list, Some(106)).is_empty());
        // Fallen behind, or numbered anew.
        assert_eq!(numbers(&list, Some(50)), [103, 104, 105]);
        assert_eq!(numbers(&list, Some(5000)), [103, 104, 105]);
        assert_eq!(numbers(&media(0, 5, "#EXT-X-ENDLIST\n"), None).len(), 5);
    }

    #[test]
    fn unpacks_tagged_audio() {
        let mut tag = id3::Tag::new();
        tag.set_title("Song");
        tag.set_artist("Band");
        let mut segment = Vec::new();
        tag.write_to(&mut segment, id3::Version::Id3v24).unwrap();
        segment.extend([0xff, 0xf1, 1, 2]);
        let audio = unpack(&segment).unwrap();
        assert_eq!(audio.codec, Codec::Aac);
        assert_eq!(audio.data, [0xff, 0xf1, 1, 2]);
        assert_eq!(audio.title.as_deref(), Some("Band - Song"));
        assert_eq!(unpack(&[0xff, 0xfb, 0]).unwrap().codec, Codec::Mp3);
        assert!(unpack(b"\0\0\0\x20ftyp").is_err());
    }
}

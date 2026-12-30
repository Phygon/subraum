//! Opus in Ogg, which Symphonia cannot decode.

use std::error::Error;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::time::Duration;

use opus_pure::{OggOpusReader, OggPacket, OpusDecoder};
use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

/// Opus always decodes at 48 kHz here, and Ogg counts positions in it.
const RATE: u32 = 48_000;
/// The longest packet lasts 120 ms.
const MAX_FRAMES: usize = 5760;
/// Decoded and dropped before a seek target, so the decoder has settled.
const PRE_ROLL: u64 = 3840;
/// Give up after this many damaged pages or packets in a row.
const PATIENCE: u32 = 32;

type BoxError = Box<dyn Error + Send + Sync>;
/// Called with "Artist - Title" when a section of the stream has tags.
type OnTitle = Box<dyn FnMut(String) + Send>;

/// Whether the input is Ogg Opus. Leaves it at the start.
pub(super) fn is_opus(reader: &mut (impl Read + Seek)) -> io::Result<bool> {
    let mut start = [0; 36];
    let read = reader.read_exact(&mut start);
    reader.seek(SeekFrom::Start(0))?;
    match read {
        Ok(()) => Ok(&start[..4] == b"OggS" && &start[28..] == b"OpusHead"),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(error),
    }
}

/// How many samples per channel a packet holds, from its first bytes
/// (RFC 6716, section 3.1).
fn packet_frames(packet: &[u8]) -> u64 {
    let Some(&toc) = packet.first() else {
        return 0;
    };
    let config = usize::from(toc >> 3);
    let size = match config {
        0..12 => [480, 960, 1920, 2880][config % 4],
        12..16 => [480, 960][config % 2],
        _ => [120, 240, 480, 960][config % 4],
    };
    let count = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(0, |b| u64::from(b & 0x3f)),
    };
    size * count
}

pub(super) struct OpusSource<R: Read> {
    /// `None` once the input is exhausted.
    reader: Option<OggOpusReader<R>>,
    decoder: OpusDecoder,
    channels: ChannelCount,
    packet: OggPacket,
    buffer: Vec<f32>,
    /// Next and end index of the undelivered samples in `buffer`.
    next: usize,
    end: usize,
    /// Samples per channel decoded in this section, including the skipped.
    decoded: u64,
    /// Samples per channel still to drop.
    skip: u64,
    gain: f32,
    on_title: OnTitle,
}

impl<R: Read> OpusSource<R> {
    pub(super) fn new(input: R, on_title: OnTitle) -> Result<Self, BoxError> {
        let reader = OggOpusReader::new(input)?;
        let channels = reader.head().channel_count;
        if !(1..=2).contains(&channels) {
            return Err("only mono and stereo Opus are supported".into());
        }
        let mut source = Self {
            reader: Some(reader),
            decoder: OpusDecoder::new(RATE as i32, channels.into())?,
            channels: ChannelCount::new(channels.into()).ok_or("no channels")?,
            packet: OggPacket::default(),
            buffer: vec![0.0; MAX_FRAMES * usize::from(channels)],
            next: 0,
            end: 0,
            decoded: 0,
            skip: 0,
            gain: 1.0,
            on_title,
        };
        source.start_section();
        Ok(source)
    }

    /// Applies the headers of the current section.
    fn start_section(&mut self) {
        let Some(reader) = &self.reader else {
            return;
        };
        // Only fails for an invalid decoder, which `new` has ruled out.
        let _ = self.decoder.reset_state();
        self.decoded = 0;
        self.skip = reader.head().pre_skip.into();
        self.gain = 10f32.powf(f32::from(reader.head().output_gain_q8) / 256.0 / 20.0);
        let tag = |name: &str| {
            reader.tags().comments.iter().find_map(|comment| {
                let (key, value) = comment.split_once('=')?;
                (key.eq_ignore_ascii_case(name) && !value.is_empty()).then_some(value)
            })
        };
        if let Some(title) = tag("title") {
            (self.on_title)(match tag("artist") {
                Some(artist) => format!("{artist} - {title}"),
                None => title.to_owned(),
            });
        }
    }

    /// Icecast starts a new section for each title. Returns false if there
    /// is none, or it cannot be played on the same output.
    fn next_section(&mut self) -> bool {
        let Some(reader) = self.reader.take() else {
            return false;
        };
        match OggOpusReader::new(reader.into_inner()) {
            Ok(reader) if u16::from(reader.head().channel_count) == self.channels.get() => {
                self.reader = Some(reader);
                self.start_section();
                true
            }
            _ => false,
        }
    }

    /// Reads the next packet of the current section, false at its end.
    fn read_packet(&mut self) -> bool {
        let Some(reader) = &mut self.reader else {
            return false;
        };
        // A live stream is joined in the middle, which the reader reports
        // once before it carries on.
        for _ in 0..PATIENCE {
            match reader.read_packet_into(&mut self.packet) {
                Ok(more) => return more,
                Err(opus_pure::Error::Io(_)) => return false,
                Err(_) => {}
            }
        }
        false
    }

    /// Fills the buffer, false at the end of the input.
    fn decode_more(&mut self) -> bool {
        let mut failures = 0;
        while failures < PATIENCE {
            if !self.read_packet() {
                if !self.next_section() {
                    return false;
                }
                failures += 1;
                continue;
            }
            let Ok(mut frames) =
                self.decoder
                    .decode(&self.packet.data, MAX_FRAMES, &mut self.buffer)
            else {
                failures += 1;
                continue;
            };
            // The last page tells how much of the final packet is padding.
            if self.packet.end_of_stream
                && let Ok(total) = u64::try_from(self.packet.page_granule)
            {
                frames = frames.min(total.saturating_sub(self.decoded) as usize);
            }
            self.decoded += frames as u64;
            let skipped = self.skip.min(frames as u64);
            self.skip -= skipped;
            let channels = usize::from(self.channels.get());
            self.next = skipped as usize * channels;
            self.end = frames * channels;
            if self.next < self.end {
                return true;
            }
        }
        false
    }
}

impl<R: Read + Seek> OpusSource<R> {
    /// Goes to a position of a file. Packets before it are only counted.
    fn seek_to(&mut self, position: Duration) -> Result<(), BoxError> {
        let reader = self.reader.as_mut().ok_or("end of file")?;
        reader.rewind()?;
        let pre_skip = u64::from(reader.head().pre_skip);
        // Only fails for an invalid decoder, which `new` has ruled out.
        let _ = self.decoder.reset_state();
        let target = (position.as_secs_f64() * f64::from(RATE)) as u64 + pre_skip;
        let start = target.saturating_sub(PRE_ROLL);
        self.decoded = 0;
        (self.next, self.end) = (0, 0);
        while self.decoded < start && self.read_packet() {
            self.decoded += packet_frames(&self.packet.data);
        }
        self.skip = target.saturating_sub(self.decoded);
        Ok(())
    }
}

impl<R: Read> Iterator for OpusSource<R> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.next == self.end && !self.decode_more() {
            return None;
        }
        let sample = self.buffer[self.next] * self.gain;
        self.next += 1;
        Some(sample)
    }
}

impl<R: Read + Seek> Source for OpusSource<R> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap_or(SampleRate::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.seek_to(position)
            .map_err(|error| SeekError::Other(Arc::from(error)))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use opus_pure::{Application, OggOpusWriter, OpusEncoder, OpusHead, OpusTags};

    use super::*;

    /// A second of a tone, quiet in the first half and loud in the second.
    fn file(title: &str) -> Vec<u8> {
        let mut encoder = OpusEncoder::new(48_000, 1, Application::Audio).unwrap();
        let mut tags = OpusTags::new();
        tags.comments.push(format!("TITLE={title}"));
        let mut writer =
            OggOpusWriter::with_tags(Vec::new(), OpusHead::new(1, 0).unwrap(), tags).unwrap();
        for n in 0..50 {
            let level = if n < 25 { 0.05 } else { 0.8 };
            let pcm: Vec<f32> = (0..960)
                .map(|i| ((n * 960 + i) as f32 * 0.05).sin() * level)
                .collect();
            let mut packet = [0; 1500];
            let length = encoder.encode(&pcm, 960, &mut packet).unwrap();
            writer.write_packet(&packet[..length]).unwrap();
        }
        writer.finish().unwrap()
    }

    fn open(
        data: Vec<u8>,
    ) -> (
        OpusSource<Cursor<Vec<u8>>>,
        std::sync::mpsc::Receiver<String>,
    ) {
        let (sender, titles) = std::sync::mpsc::channel();
        let source = OpusSource::new(
            Cursor::new(data),
            Box::new(move |title| sender.send(title).unwrap()),
        );
        (source.unwrap(), titles)
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |peak, s| peak.max(s.abs()))
    }

    #[test]
    fn recognises_opus_and_rewinds() {
        let mut opus = Cursor::new(file("a"));
        assert!(is_opus(&mut opus).unwrap());
        assert_eq!(opus.position(), 0);
        assert!(!is_opus(&mut Cursor::new(b"ID3 short".to_vec())).unwrap());
    }

    #[test]
    fn plays_chained_sections_and_reports_their_titles() {
        let mut data = file("first");
        data.extend(file("second"));
        let (source, titles) = open(data);
        let samples = source.count();
        // Two seconds less the pre-skip of each section.
        assert!((95_000..=96_000).contains(&samples), "{samples}");
        assert_eq!(titles.try_iter().collect::<Vec<_>>(), ["first", "second"]);
    }

    #[test]
    fn seeks_in_a_file() {
        let (mut source, _titles) = open(file("a"));
        assert!(peak(&source.by_ref().take(4800).collect::<Vec<_>>()) < 0.2);
        source.try_seek(Duration::from_millis(700)).unwrap();
        let rest: Vec<_> = source.by_ref().collect();
        assert!(peak(&rest[..4800]) > 0.5);
        assert!((13_000..=14_500).contains(&rest.len()), "{}", rest.len());
        source.try_seek(Duration::ZERO).unwrap_err();
    }
}

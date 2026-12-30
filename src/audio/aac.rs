//! AAC streams in ADTS framing, including HE-AAC.
//!
//! Symphonia only decodes the AAC-LC core of HE-AAC, which halves the sample
//! rate and loses the upper frequencies.

use std::io::{self, Read};
use std::time::Duration;

use rodio::{ChannelCount, Sample, SampleRate, Source};
use rusty_aac::{AacDecoder, parse_adts};

const HEADER: usize = 7;
/// Give up after this many bytes without a decodable frame.
const PATIENCE: usize = 64 * 1024;

/// Whether a stream of this content type should be decoded here.
pub(super) fn handles(content_type: &str, subtype: &str) -> bool {
    content_type == "audio" && matches!(subtype, "aac" | "aacp" | "aac+" | "x-aac")
}

pub(super) struct AdtsSource<R> {
    reader: R,
    /// Bytes read but not yet decoded.
    pending: Vec<u8>,
    decoder: AacDecoder,
    samples: std::vec::IntoIter<f32>,
    channels: ChannelCount,
    sample_rate: SampleRate,
}

impl<R: Read> AdtsSource<R> {
    /// Reads up to the first frame to learn the format.
    pub(super) fn new(reader: R) -> io::Result<Self> {
        let mut source = Self {
            reader,
            pending: Vec::new(),
            decoder: AacDecoder::new(),
            samples: Vec::new().into_iter(),
            channels: ChannelCount::MIN,
            sample_rate: SampleRate::MIN,
        };
        let (samples, channels, sample_rate) = source
            .frame()?
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no AAC audio found"))?;
        source.samples = samples.into_iter();
        source.channels = channels;
        source.sample_rate = sample_rate;
        Ok(source)
    }

    /// Reads until `length` bytes are pending, false at the end of the input.
    fn fill(&mut self, length: usize) -> io::Result<bool> {
        let mut block = [0; 4096];
        while self.pending.len() < length {
            match self.reader.read(&mut block) {
                Ok(0) => return Ok(false),
                Ok(read) => self.pending.extend_from_slice(&block[..read]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(true)
    }

    /// Decodes the next frame that yields audio. A stream may start in the
    /// middle of a frame or contain damaged ones, those are skipped.
    fn frame(&mut self) -> io::Result<Option<(Vec<f32>, ChannelCount, SampleRate)>> {
        let mut skipped = 0;
        while skipped < PATIENCE {
            if !self.fill(HEADER)? {
                return Ok(None);
            }
            let Ok(header) = parse_adts(&self.pending) else {
                self.pending.remove(0);
                skipped += 1;
                continue;
            };
            let length = header.frame_length.max(HEADER);
            if !self.fill(length)? {
                return Ok(None);
            }
            match self.decoder.decode(&self.pending[..length], None) {
                Ok(frame) => {
                    self.pending.drain(..length);
                    if let Some(channels) = ChannelCount::new(frame.channels)
                        && let Some(sample_rate) = SampleRate::new(frame.sample_rate)
                        && !frame.samples.is_empty()
                    {
                        return Ok(Some((frame.samples, channels, sample_rate)));
                    }
                }
                // Probably a false sync word: search on from the next byte.
                Err(_) => {
                    self.pending.remove(0);
                    skipped += 1;
                }
            }
        }
        Ok(None)
    }
}

impl<R: Read> Iterator for AdtsSource<R> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        loop {
            if let Some(sample) = self.samples.next() {
                return Some(sample);
            }
            let (samples, channels, sample_rate) = self.frame().ok()??;
            // The output cannot change its format midway, so end here and let
            // the stream be reconnected.
            if channels != self.channels || sample_rate != self.sample_rate {
                return None;
            }
            self.samples = samples.into_iter();
        }
    }
}

impl<R: Read> Source for AdtsSource<R> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use rusty_aac::{AacEncoder, AacEncoderConfig, AdtsHeader, write_adts_header};

    use super::*;

    /// One second of a stereo tone as AAC-LC in ADTS.
    fn tone() -> Vec<u8> {
        let pcm: Vec<f32> = (0..44_100)
            .flat_map(|i| {
                let s = (i as f32 * 0.0627).sin() * 0.5;
                [s, s]
            })
            .collect();
        let mut encoder = AacEncoder::new(AacEncoderConfig {
            bitrate_bps: 128_000,
            ..AacEncoderConfig::default()
        });
        encoder.push_pcm(&pcm, 2, 44_100).unwrap();
        encoder.finish();
        let mut adts = Vec::new();
        while let Ok(packet) = encoder.next_packet() {
            adts.extend(write_adts_header(&AdtsHeader {
                object_type: 2,
                sample_rate: 44_100,
                channels: 2,
                frame_length: packet.data.len() + HEADER,
                header_len: HEADER,
            }));
            adts.extend(packet.data);
        }
        adts
    }

    #[test]
    fn decodes_a_stream_joined_in_the_middle() {
        let mut data = tone().split_off(100);
        data.splice(0..0, [0xff, 0xf1, 0x00, 0x12]);
        let source = AdtsSource::new(data.as_slice()).unwrap();
        assert_eq!(source.channels().get(), 2);
        assert_eq!(source.sample_rate().get(), 44_100);
        let samples: Vec<_> = source.collect();
        assert!(samples.len() > 80_000, "{}", samples.len());
        assert!(samples.iter().any(|s| s.abs() > 0.3));
    }

    #[test]
    fn rejects_other_data() {
        assert!(AdtsSource::new([0x55; 100_000].as_slice()).is_err());
    }
}

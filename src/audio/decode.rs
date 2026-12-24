//! A song's sound, decoded: frames of two channels side by side at the file's own rate, as many
//! as there are, none of the silence an encoder put before or after them. Symphonia reads every
//! file and decodes all but Opus, which it does not have; Opus is decoded by libopus, its own
//! reference decoder, from the packets Symphonia reads out of the Ogg file.

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, Timestamp};

/// A song being decoded.
pub struct Decoding {
    reader: Box<dyn FormatReader>,
    track: u32,
    inner: Inner,
    /// Its frames a second.
    pub rate: u32,
    /// The channels the file has: one is played on both, more than two folded into two.
    channels: usize,
    samples: Vec<f32>,
    /// Frames still to be thrown away before the next one is given: an Opus file's pre-skip at
    /// its start, and after a seek what lies between where the file could go and where it was
    /// asked to.
    skip: u64,
    /// Frames still to be given before the song ends, where the file says (an Opus file's last
    /// granule position): what is decoded past it is the encoder's padding.
    left: Option<u64>,
    /// Its timestamps count its frames, so that a place in it can be named to the frame.
    frame_stamps: bool,
}

enum Inner {
    Symphonia(Box<dyn AudioDecoder>),
    /// libopus, with the frames the encoder put before the song (its pre-skip) and the song's
    /// length in frames from the file's last granule position, where it is known. Symphonia's
    /// Ogg reader marks neither on the packets (a file decoded 312 frames long), so they
    /// are taken off here, as RFC 7845 says a player does.
    Opus { decoder: opus::Decoder, pre_skip: u64, frames: Option<u64> },
}

/// Opus is always decoded at this rate, whatever it was made from.
const OPUS_RATE: u32 = 48_000;
/// The most frames an Opus packet holds: 120 ms.
const OPUS_MOST: usize = 5_760;
/// How long before the place of a seek the decoder is started, to settle: Opus asks 80 ms.
const PRE_ROLL: f64 = 0.1;

impl Decoding {
    pub fn open(path: &Path) -> Result<Decoding, String> {
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(extension);
        }
        let reader = symphonia::default::get_probe()
            .probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let track = reader.first_track(TrackType::Audio).ok_or_else(|| format!("{}: no sound in it", path.display()))?;
        let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
            return Err(format!("{}: no sound in it", path.display()));
        };
        let id = track.id;
        let time_base = track.time_base;
        let channels = params.channels.as_ref().map_or(2, |c| c.count()).max(1);
        let (inner, rate) = if params.codec == CODEC_ID_OPUS {
            let layout = if channels == 1 { opus::Channels::Mono } else { opus::Channels::Stereo };
            let decoder = opus::Decoder::new(OPUS_RATE, layout).map_err(|e| format!("{}: {e}", path.display()))?;
            // The pre-skip as the reader has it, or from the Opus header itself (bytes 10–11).
            let header = params.extra_data.as_deref().filter(|h| h.len() >= 12 && h.starts_with(b"OpusHead"));
            let pre_skip = track
                .delay
                .map(u64::from)
                .or_else(|| header.map(|h| u64::from(u16::from_le_bytes([h[10], h[11]]))))
                .unwrap_or(0);
            // The last granule position counts the pre-skip too.
            let frames = track.num_frames.map(|n| n.saturating_sub(pre_skip));
            (Inner::Opus { decoder, pre_skip, frames }, OPUS_RATE)
        } else {
            let options = AudioDecoderOptions::default().gapless(true);
            let decoder = symphonia::default::get_codecs()
                .make_audio_decoder(&params, &options)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            (Inner::Symphonia(decoder), params.sample_rate.unwrap_or(44_100))
        };
        // libopus gives at most two channels; a file with more is folded by it.
        let (channels, skip, left) = match &inner {
            Inner::Opus { pre_skip, frames, .. } => (channels.min(2), *pre_skip, *frames),
            Inner::Symphonia(_) => (channels, 0, None),
        };
        let frame_stamps = time_base.is_some_and(|base| base.numer.get() == 1 && base.denom.get() == rate);
        Ok(Decoding { reader, track: id, inner, rate, channels, samples: Vec::new(), skip, left, frame_stamps })
    }

    /// Adds the next frames to [out], two channels side by side; false when there are no more.
    pub fn next(&mut self, out: &mut Vec<f32>) -> bool {
        loop {
            if self.left == Some(0) {
                return false;
            }
            let packet = match self.reader.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) | Err(_) => return false,
            };
            if packet.track_id != self.track {
                continue;
            }
            self.samples.clear();
            let decoded = match &mut self.inner {
                Inner::Symphonia(decoder) => match decoder.decode(&packet) {
                    Ok(buffer) => {
                        buffer.copy_to_vec_interleaved(&mut self.samples);
                        true
                    }
                    // A damaged packet: on to the next, as players do.
                    Err(_) => false,
                },
                Inner::Opus { decoder, .. } => {
                    self.samples.resize(OPUS_MOST * self.channels, 0.);
                    match decoder.decode_float(&packet.data, &mut self.samples, false) {
                        Ok(frames) => {
                            // What a reader marks on the packet itself, should one do so.
                            let start = (packet.trim_start.get() as usize).min(frames);
                            let end = frames.saturating_sub(packet.trim_end.get() as usize).max(start);
                            self.samples.truncate(end * self.channels);
                            self.samples.drain(..start * self.channels);
                            true
                        }
                        Err(_) => false,
                    }
                }
            };
            if !decoded {
                continue;
            }
            let frames = (self.samples.len() / self.channels) as u64;
            let thrown = self.skip.min(frames);
            self.skip -= thrown;
            let mut kept = frames - thrown;
            if let Some(left) = self.left.as_mut() {
                kept = kept.min(*left);
                *left -= kept;
            }
            if kept > 0 {
                let from = thrown as usize * self.channels;
                stereo(&self.samples[from..from + kept as usize * self.channels], self.channels, out);
                return true;
            }
        }
    }

    /// Goes to [seconds] into the song, to the frame; false where it cannot.
    pub fn seek(&mut self, seconds: f64) -> bool {
        let seconds = seconds.max(0.);
        // The decoder is started a little before the place, as RFC 7845 asks of Opus and an
        // AAC decoder needs too (its first frame after a reset is only half made: a seek in an
        // M4A was a quarter of full scale off for 1024 frames); what it decodes there is
        // thrown away.
        let early = (seconds.min(PRE_ROLL) * f64::from(self.rate)).round() as i64;
        let place = (seconds * f64::from(self.rate)).round() as i64;
        let (to, target) = match &self.inner {
            // An Opus file's timestamps count its pre-skip: the song's frame 0 is at pre_skip.
            Inner::Opus { pre_skip, .. } => {
                let target = place + *pre_skip as i64;
                (SeekTo::Timestamp { ts: Timestamp::new(target - early), track_id: self.track }, Some(target))
            }
            Inner::Symphonia(_) if self.frame_stamps => {
                (SeekTo::Timestamp { ts: Timestamp::new(place - early), track_id: self.track }, Some(place))
            }
            Inner::Symphonia(_) => {
                let Some(time) = Time::try_from_secs_f64(seconds) else { return false };
                (SeekTo::Time { time, track_id: Some(self.track) }, None)
            }
        };
        let seeked = self.reader.seek(SeekMode::Accurate, to);
        match &mut self.inner {
            Inner::Symphonia(decoder) => decoder.reset(),
            Inner::Opus { decoder, .. } => {
                let _ = decoder.reset_state();
            }
        }
        let Ok(seeked) = seeked else { return false };
        // The reader goes to the packet the place is in, or before it; what lies between is
        // decoded and thrown away, so that the song carries on from the frame asked for.
        let target = target.unwrap_or(seeked.required_ts.get());
        self.skip = (target - seeked.actual_ts.get()).max(0) as u64;
        if let Inner::Opus { pre_skip, frames: Some(frames), .. } = &self.inner {
            let from = (target - *pre_skip as i64).max(0) as u64;
            self.left = Some(frames.saturating_sub(from));
        }
        true
    }
}

/// [samples] of [channels] side by side, as two: one played on both, the rest folded onto the
/// first two (left the odd ones, right the even), each at its share so that nothing is louder.
fn stereo(samples: &[f32], channels: usize, out: &mut Vec<f32>) {
    match channels {
        2 => out.extend_from_slice(samples),
        1 => out.extend(samples.iter().flat_map(|&s| [s, s])),
        _ => {
            for frame in samples.chunks_exact(channels) {
                let (mut left, mut right, mut lefts, mut rights) = (0., 0., 0., 0.);
                for (at, &s) in frame.iter().enumerate() {
                    if at % 2 == 0 {
                        left += s;
                        lefts += 1.;
                    } else {
                        right += s;
                        rights += 1.;
                    }
                }
                out.push(left / lefts);
                out.push(right / f32::max(rights, 1.));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_all(path: &Path) -> (Vec<f32>, u32) {
        let mut decoding = Decoding::open(path).unwrap();
        let mut out = Vec::new();
        while decoding.next(&mut out) {}
        (out, decoding.rate)
    }

    /// Every kind of file in the music folder decodes, to as long as its tags say: Opus, FLAC
    /// and AAC to the millisecond (an Opus file's pre-skip and padding taken off), MP3 within
    /// the two frames its tags guess at (lofty counts the encoder's delay and padding where a
    /// LAME header does not say them). On a machine with the library only:
    /// `cargo test --release -- --ignored`.
    #[test]
    #[ignore = "the library, in a release build: cargo test --release -- --ignored"]
    fn decodes_the_library_to_its_length() {
        let root = crate::places::home().join("Music/Jukebox");
        let mut checked = std::collections::HashMap::<String, usize>::new();
        for entry in walkdir::WalkDir::new(&root).into_iter().filter_map(Result::ok) {
            let path = entry.path();
            let Some(kind) = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase) else { continue };
            if !["mp3", "opus", "flac", "m4a"].contains(&kind.as_str()) || checked.get(&kind).copied().unwrap_or(0) >= 3 {
                continue;
            }
            let tagged = lofty::read_from_path(path).map(|f| {
                use lofty::prelude::AudioFile;
                f.properties().duration().as_secs_f64()
            });
            let Ok(tagged) = tagged else { continue };
            let (out, rate) = decode_all(path);
            let decoded = (out.len() / 2) as f64 / f64::from(rate);
            println!("{kind}: {:.4} s decoded, {:.4} s tagged, {}", decoded, tagged, path.display());
            let within = if kind == "mp3" { 0.06 } else { 0.0015 };
            assert!((decoded - tagged).abs() < within, "{}: {decoded} against {tagged}", path.display());
            *checked.entry(kind).or_default() += 1;
        }
        assert!(checked.len() >= 3, "only {checked:?}");
    }

    /// A seek goes to the frame asked for: what is decoded from there is what the whole song
    /// has there, sample for sample in FLAC, MP3 and AAC (the decoder started a little before
    /// the place, the rest thrown away), and in Opus within what libopus differs by after a
    /// reset (0.0036 at most); the song ends where it did.
    #[test]
    #[ignore = "the library, in a release build: cargo test --release -- --ignored"]
    fn seeks_to_the_frame() {
        let root = crate::places::home().join("Music/Jukebox");
        let mut checked = 0;
        for kind in ["opus", "flac", "mp3", "m4a"] {
            let Some(path) = walkdir::WalkDir::new(&root)
                .into_iter()
                .filter_map(Result::ok)
                .map(|e| e.into_path())
                .find(|p| p.extension().and_then(|e| e.to_str()) == Some(kind))
            else {
                continue;
            };
            let (whole, rate) = decode_all(&path);
            let at = 37.25;
            let mut decoding = Decoding::open(&path).unwrap();
            assert!(decoding.seek(at));
            let mut out = Vec::new();
            while out.len() < rate as usize * 2 * 4 && decoding.next(&mut out) {}
            let from = (at * f64::from(rate)).round() as usize;
            let ours = &out[..rate as usize * 2 * 3];
            let theirs = &whole[from * 2..(from + rate as usize * 3) * 2];
            let largest = ours.iter().zip(theirs).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            println!("{kind}: after a seek, largest difference {largest}");
            assert!(largest < if kind == "opus" { 1e-2 } else { 1e-6 }, "{}", path.display());
            // The end is where it was without the seek.
            while decoding.next(&mut out) {}
            assert_eq!(out.len(), whole.len() - from * 2, "{}", path.display());
            checked += 1;
        }
        assert!(checked > 0);
    }
}

//! A fetched stream made the file the phone saves (yt-dlp's `-x` and its FFmpeg on the phone):
//! "Original audio" keeps the sound untouched, YouTube's Opus taken out of its WebM into an Ogg
//! file (`.opus`), as FFmpeg copies it, and AAC left as the M4A it came as; "MP3" decodes it and
//! encodes it with LAME at its best variable quality, as `--audio-format mp3 --audio-quality 0`
//! has FFmpeg do (VBR, quality 0, at the stream's own rate), with the LAME tag that tells a
//! player its length written over the first frame as FFmpeg writes it.

use std::borrow::Cow;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use mp3lame_encoder::{Builder, FlushNoGap, InterleavedPcm, Quality, VbrMode};
use ogg::writing::{PacketWriteEndInfo, PacketWriter};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use super::failure::{Failure, Trouble};

fn broken(why: impl std::fmt::Display) -> Trouble {
    Trouble::with(Failure::NoAudio, why.to_string())
}

/// The OpusHead a WebM's track carries, or one made from what it says where it carries none.
fn opus_head(extra: Option<&[u8]>, channels: u8, pre_skip: u16) -> Vec<u8> {
    if let Some(head) = extra.filter(|h| h.len() >= 19 && h.starts_with(b"OpusHead")) {
        return head.to_vec();
    }
    let mut head = b"OpusHead".to_vec();
    head.push(1);
    head.push(channels);
    head.extend_from_slice(&pre_skip.to_le_bytes());
    head.extend_from_slice(&48_000u32.to_le_bytes());
    head.extend_from_slice(&0i16.to_le_bytes());
    head.push(0);
    head
}

/// The comment header with nothing in it yet: the tags are written after (`tags`).
fn opus_tags() -> Vec<u8> {
    let vendor = b"Jukebox";
    let mut tags = b"OpusTags".to_vec();
    tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor);
    tags.extend_from_slice(&0u32.to_le_bytes());
    tags
}

/// YouTube's WebM with Opus in it, as an Ogg Opus file: the same packets, each page's granule
/// counted as RFC 7845 counts it (the pre-skip in it), the last trimmed by what the WebM says
/// was padding.
pub fn webm_to_opus(from: &Path, to: &Path) -> Result<(), Trouble> {
    let file = std::fs::File::open(from).map_err(broken)?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("webm");
    let mut reader = symphonia::default::get_probe().probe(&hint, stream, FormatOptions::default(), MetadataOptions::default()).map_err(broken)?;
    let track = reader.first_track(TrackType::Audio).ok_or_else(|| broken("no sound in it"))?;
    let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else { return Err(broken("no sound in it")) };
    let id = track.id;
    let channels = params.channels.as_ref().map_or(2, |c| c.count()).clamp(1, 255) as u8;
    let pre_skip = track.delay.unwrap_or(312).min(u32::from(u16::MAX)) as u16;
    let head = opus_head(params.extra_data.as_deref(), channels, pre_skip);
    let pre_skip = u64::from(u16::from_le_bytes([head[10], head[11]]));

    let out = std::fs::File::create(to).map_err(broken)?;
    let mut writer = PacketWriter::new(std::io::BufWriter::new(out));
    let serial = 0x4a75_6b65;
    writer.write_packet(head, serial, PacketWriteEndInfo::EndPage, 0).map_err(broken)?;
    writer.write_packet(opus_tags(), serial, PacketWriteEndInfo::EndPage, 0).map_err(broken)?;

    let mut granule = 0u64;
    let mut held: Option<(Vec<u8>, u64)> = None;
    loop {
        let packet = match reader.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) | Err(_) => break,
        };
        if packet.track_id != id {
            continue;
        }
        let samples = opus::packet::get_nb_samples(&packet.data, 48_000).map_err(broken)? as u64;
        granule += samples;
        let trimmed = granule.saturating_sub(u64::from(packet.trim_end.get())).max(pre_skip.min(granule));
        // Each packet is written once the next is known, so that the last ends the stream.
        if let Some((data, at)) = held.take() {
            writer.write_packet(Cow::Owned(data), serial, PacketWriteEndInfo::NormalPacket, at).map_err(broken)?;
        }
        held = Some((packet.data.to_vec(), trimmed));
    }
    let Some((data, at)) = held else { return Err(broken("no packets")) };
    writer.write_packet(Cow::Owned(data), serial, PacketWriteEndInfo::EndStream, at).map_err(broken)?;
    writer.into_inner().flush().map_err(broken)?;
    Ok(())
}

/// [from], any file the app's decoder reads, encoded as an MP3 into [to] as the phone's FFmpeg
/// encodes one for yt-dlp's `--audio-quality 0`.
pub fn to_mp3(from: &Path, to: &Path, cancelled: &AtomicBool) -> Result<(), Trouble> {
    let mut decoding = crate::audio::decode::Decoding::open(from).map_err(broken)?;
    let mut builder = Builder::new().ok_or_else(|| broken("LAME would not start"))?;
    builder.set_num_channels(2).map_err(broken)?;
    builder.set_sample_rate(decoding.rate).map_err(broken)?;
    builder.set_vbr_mode(VbrMode::Mtrh).map_err(broken)?;
    builder.set_vbr_quality(Quality::Best).map_err(broken)?;
    builder.set_to_write_vbr_tag(true).map_err(broken)?;
    let mut encoder = builder.build().map_err(broken)?;

    let mut out = Vec::new();
    let mut frames = Vec::new();
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return Err(Trouble::with(Failure::Failed, "Cancelled"));
        }
        frames.clear();
        if !decoding.next(&mut frames) {
            break;
        }
        out.reserve(mp3lame_encoder::max_required_buffer_size(frames.len() / 2));
        encoder.encode_to_vec(InterleavedPcm(frames.as_slice()), &mut out).map_err(broken)?;
    }
    out.reserve(7200);
    encoder.flush_to_vec::<FlushNoGap>(&mut out).map_err(broken)?;
    // The LAME tag over the empty frame LAME left at the start for it.
    let mut tag: Vec<u8> = Vec::with_capacity(encoder.lame_tag_size());
    if encoder.lame_tag_encode_to_vec(&mut tag).is_some() && tag.len() <= out.len() {
        out[..tag.len()].copy_from_slice(&tag);
    }
    std::fs::write(to, out).map_err(broken)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of a tone, as an Ogg Opus file made with libopus here, encoded to an MP3 that
    /// reads back as long as it was.
    #[test]
    fn an_mp3_is_as_long_as_what_it_was_made_from() {
        let folder = std::env::temp_dir().join(format!("jukebox-convert-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let wav = folder.join("tone.wav");
        write_wav(&wav, 48_000, 48_000);
        let mp3 = folder.join("tone.mp3");
        to_mp3(&wav, &mp3, &AtomicBool::new(false)).unwrap();
        let mut decoded = crate::audio::decode::Decoding::open(&mp3).unwrap();
        let mut all = Vec::new();
        while decoded.next(&mut all) {}
        let seconds = all.len() as f64 / 2. / f64::from(decoded.rate);
        assert!((seconds - 1.).abs() < 0.06, "{seconds}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn write_wav(path: &Path, rate: u32, frames: u32) {
        let mut bytes = Vec::new();
        let data = frames * 4;
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 4).to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        for n in 0..frames {
            let sample = ((n as f32 * 440. * std::f32::consts::TAU / rate as f32).sin() * 8000.) as i16;
            bytes.extend_from_slice(&sample.to_le_bytes());
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }
}

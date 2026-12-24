//! Finding out a file's gain: what its tags say (ReplayGainTags.kt), and failing that how loud
//! it is (Measure.kt), measured by the `ebur128` crate, the port of libebur128 whose K filter
//! and gates the phone's own LoudnessMeter.kt matches, over the app's own decoding. Blocking,
//! for the normaliser's thread.

use std::path::Path;

use ebur128::{EbuR128, Mode};
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::ItemKey;

use super::{FileGain, REFERENCE_LUFS};
use crate::audio::decode::Decoding;

/// How much of a file is listened to: every song fits, an hour's set is judged by its first
/// twelve minutes and then has no known peak, so it can be turned down but never up.
const MOST_SECONDS: u64 = 12 * 60;

/// What Opus measures against, the broadcasters' level: its gains are brought to music's.
const R128_LUFS: f64 = -23.;

/// The number a field opens with: "-6.48 dB", "+1.2", "0,988".
fn number(text: &str) -> Option<f32> {
    let text = text.trim_start();
    let end = text
        .char_indices()
        .find(|&(at, c)| !(c.is_ascii_digit() || c == '.' || c == ',' || (at == 0 && (c == '+' || c == '-'))))
        .map_or(text.len(), |(at, _)| at);
    let found = &text[..end];
    // One separator, the decimal one, and at least a digit before it.
    if found.matches(['.', ',']).count() > 1 || !found.trim_start_matches(['+', '-']).starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    found.trim_end_matches(['.', ',']).replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite())
}

/// The gains in a set of tags, by name and value, or none where there are none worth having
/// (ReplayGainTags.read): names without case, the first of each, an Opus gain in 256ths of a
/// decibel against -23, a peak of nought a field written without measuring.
pub fn read_tags(pairs: &[(String, String)]) -> Option<FileGain> {
    let mut fields = std::collections::HashMap::new();
    for (name, value) in pairs {
        fields.entry(name.trim().to_uppercase()).or_insert(value.as_str());
    }
    let plain = |name: &str| fields.get(name).and_then(|v| number(v));
    let r128 = |name: &str| fields.get(name).and_then(|v| v.trim().parse::<i32>().ok()).map(|v| (f64::from(v) / 256. + (REFERENCE_LUFS - R128_LUFS)) as f32);
    let peak = |name: &str| plain(name).filter(|p| *p > 0.);
    let track = plain("REPLAYGAIN_TRACK_GAIN").or_else(|| r128("R128_TRACK_GAIN"));
    let album = plain("REPLAYGAIN_ALBUM_GAIN").or_else(|| r128("R128_ALBUM_GAIN"));
    let own = track.or(album)?;
    Some(FileGain { track_db: own, track_peak: peak("REPLAYGAIN_TRACK_PEAK"), album_db: album, album_peak: peak("REPLAYGAIN_ALBUM_PEAK"), measured: false })
}

/// The ReplayGain fields of the file at [path], by their names, whatever the format spells them.
fn tag_pairs(path: &Path) -> Vec<(String, String)> {
    const KEYS: [(ItemKey, &str); 6] = [
        (ItemKey::ReplayGainTrackGain, "REPLAYGAIN_TRACK_GAIN"),
        (ItemKey::ReplayGainTrackPeak, "REPLAYGAIN_TRACK_PEAK"),
        (ItemKey::ReplayGainAlbumGain, "REPLAYGAIN_ALBUM_GAIN"),
        (ItemKey::ReplayGainAlbumPeak, "REPLAYGAIN_ALBUM_PEAK"),
        (ItemKey::R128TrackGain, "R128_TRACK_GAIN"),
        (ItemKey::R128AlbumGain, "R128_ALBUM_GAIN"),
    ];
    let Ok(tagged) = Probe::open(path).and_then(|probe| probe.read()) else { return Vec::new() };
    let mut pairs = Vec::new();
    for tag in tagged.tags() {
        for (key, name) in KEYS {
            if let Some(value) = tag.get_string(key) {
                pairs.push((name.to_owned(), value.to_owned()));
            }
        }
    }
    pairs
}

/// What the file's own tags say, if anything.
pub fn tags(path: &Path) -> Option<FileGain> {
    read_tags(&tag_pairs(path))
}

/// Decodes the file and measures it as it will be played, its two channels as they come out of
/// the speakers (a one-channel file is played on both and reads three decibels up for it, as
/// on the phone); none where it cannot be decoded or [cancelled] says to stop.
pub fn file(path: &Path, cancelled: impl Fn() -> bool) -> Option<FileGain> {
    let mut decoding = Decoding::open(path).map_err(|error| eprintln!("could not measure {}: {error}", path.display())).ok()?;
    let rate = decoding.rate;
    let mut meter = EbuR128::new(2, rate, Mode::I | Mode::SAMPLE_PEAK).ok()?;
    let most = u64::from(rate) * MOST_SECONDS;
    let (mut frames, mut cut) = (0u64, false);
    let mut chunk = Vec::new();
    loop {
        if cancelled() {
            return None;
        }
        chunk.clear();
        if !decoding.next(&mut chunk) {
            break;
        }
        meter.add_frames_f32(&chunk).ok()?;
        frames += (chunk.len() / 2) as u64;
        if frames >= most {
            cut = true;
            break;
        }
    }
    Some(gain_of(&meter, cut))
}

/// The gain the meter's reading comes to: silence all the way through is a gain of nothing,
/// remembered so that it is not decoded again.
pub fn gain_of(meter: &EbuR128, cut: bool) -> FileGain {
    let lufs = meter.loudness_global().unwrap_or(f64::NEG_INFINITY);
    let gain = if lufs.is_finite() { (REFERENCE_LUFS - lufs) as f32 } else { 0. };
    let peak = (0..2).filter_map(|channel| meter.sample_peak(channel).ok()).fold(0., f64::max) as f32;
    FileGain { track_db: gain, track_peak: (!cut).then_some(peak), album_db: None, album_peak: None, measured: true }
}

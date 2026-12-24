//! How loud the music is at each pitch, the line of it and how loud it is as a whole, for what
//! moves with it in the player (src/spectrum) to draw as it is heard: the phone's
//! SpectrumAnalyzer.kt and its `Spectrum`, ported. The phone is fed by its audio renderer with
//! what the decoder hands it; the desktop takes what is heard from its own chain after the
//! equalizer and the effects, as the player hands it to the ring before the sound card ([Tap], on
//! the player's thread, never the card's), and looks at it as the phone does: the last 2,048
//! samples folded to one channel, Hann-windowed, through an FFT (`realfft`, rubato's own) some
//! eighty-six times a second, into forty bands evenly by octave from 40 Hz to 16 kHz. Each look is
//! kept with the frame of the ring's count it is heard at and handed to the window through a
//! lock-free ring ([Hearing]), which finds the one being heard now from where the sound card says
//! it is, less what it holds and has not played: what is drawn is what comes out of the speaker,
//! not what is decoded ahead of it.
//!
//! Nothing is looked at unless the window is watching (`Hearing::watch`): with no choice on, the
//! player closed or the decoration held still, the samples are not even read.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

/// How many samples are looked at at a time: about a twentieth of a second.
pub const SIZE: usize = 2048;
/// A place in the ring brought round within it: [SIZE] is a power of two.
const RING: usize = SIZE - 1;
/// How many come in between looks at [BASE_RATE], as many more as the rate is higher.
pub const HOP: usize = 512;
pub const BASE_RATE: u32 = 44_100;
/// How many pitches are drawn.
pub const BANDS: usize = 40;
/// How many points the line of the sound is drawn through, and how many samples apart.
pub const WAVE: usize = 128;
const WAVE_STEP: usize = 3;
/// How far before the middle a rise through nought is looked for, to start the line at.
const WAVE_SPAN: usize = 256;
/// How many samples about the middle the loudness of the sound as a whole is taken over.
const LEVEL_SPAN: usize = 1024;
/// How loud is nothing, and how loud is all, of the sound as a whole.
const QUIET_DB: f32 = -42.;
const LOUD_DB: f32 = -8.;
/// How many looks are kept: some four and a half seconds, more than is ever decoded ahead.
pub const KEPT: usize = 384;
/// A look older than this is not what is being heard: nothing is, for now (STALE_US).
const STALE_S: f64 = 0.15;
/// The lowest and highest pitches drawn, how quiet is nothing, and how much each octave up is
/// lifted, in decibels.
const LOWEST_HZ: f64 = 40.;
const HIGHEST_HZ: f64 = 16_000.;
const FLOOR_DB: f32 = -56.;
const RANGE_DB: f32 = 54.;
const LIFT_DB: f32 = 1.5;
/// How long a frame drawn now takes to be on the screen, so that what is seen is what is heard
/// when it is seen: the phone's TO_SCREEN_US is forty thousandths, a refresh or two of its
/// sixty a second through Android's deeper queue of frames; a desktop's compositor shows a frame
/// at its next refresh, a sixtieth of a second at the slowest screen it runs on.
const TO_SCREEN_S: f64 = 1. / 60.;
/// How many looks may wait between the player's thread and the window's: three seconds of them,
/// more than a window that draws at all lets wait.
const WAITING: usize = 256;

/// The window for each look (Hann), as the phone's WINDOW is made.
static HANN: LazyLock<Vec<f32>> =
    LazyLock::new(|| (0..SIZE).map(|i| (0.5 - 0.5 * (2. * std::f64::consts::PI * i as f64 / (SIZE - 1) as f64).cos()) as f32).collect());
/// The edges of the bands, evenly by octave (EDGES).
static EDGES: LazyLock<Vec<f64>> = LazyLock::new(|| (0..=BANDS).map(|i| LOWEST_HZ * (HIGHEST_HZ / LOWEST_HZ).powf(i as f64 / BANDS as f64)).collect());

/// What is heard at a moment: how loud at each pitch, the line of the sound, and how loud as a
/// whole (the phone's `Heard`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub bands: [f32; BANDS],
    pub wave: [f32; WAVE],
    pub level: f32,
}

impl Default for Heard {
    fn default() -> Heard {
        Heard { bands: [0.; BANDS], wave: [0.; WAVE], level: 0. }
    }
}

/// One look: what was heard about frame [at] of the ring's count of [generation] (the count
/// begins again at every song, seek and speed, and so does its generation).
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub at: i64,
    pub generation: u64,
    pub heard: Heard,
}

/// The looking itself (SpectrumAnalyzer's `feed`, `look`, `shapeOf`): what was fed folded to
/// one channel into a ring, and a look at the last [SIZE] of it every hop.
pub struct Analyzer {
    rate: u32,
    ring: Vec<f32>,
    at: usize,
    filled: usize,
    since_look: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl Analyzer {
    pub fn new(rate: u32) -> Analyzer {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(SIZE);
        let spectrum = fft.make_output_vec();
        let scratch = fft.make_scratch_vec();
        Analyzer { rate: rate.max(1), ring: vec![0.; SIZE], at: 0, filled: 0, since_look: 0, fft, input: vec![0.; SIZE], spectrum, scratch }
    }

    /// Forgotten, as after a seek: what was found is no longer what will be heard.
    pub fn reset(&mut self) {
        self.at = 0;
        self.filled = 0;
        self.since_look = 0;
    }

    /// Frames of [channels] interleaved, the first of them frame [first] of the ring's count;
    /// [found] is given each look as it is made.
    pub fn feed(&mut self, frames: &[f32], channels: usize, first: u64, mut found: impl FnMut(i64, &Heard)) {
        let channels = channels.max(1);
        // As many looks a second whatever the rate (the phone's hop counted in samples looked a
        // file at 96 kHz over twice as often as one at 44.1, for nothing anybody could see).
        let hop = HOP.max((HOP as u64 * u64::from(self.rate) / u64::from(BASE_RATE)) as usize);
        let mut heard = Heard::default();
        for (n, frame) in frames.chunks_exact(channels).enumerate() {
            self.ring[self.at] = frame.iter().sum::<f32>() / channels as f32;
            self.at = (self.at + 1) & RING;
            self.filled = (self.filled + 1).min(SIZE);
            self.since_look += 1;
            if self.since_look >= hop && self.filled == SIZE {
                self.since_look = 0;
                self.look(&mut heard);
                // Heard at the middle of what was looked at.
                found(first as i64 + n as i64 + 1 - (SIZE / 2) as i64, &heard);
            }
        }
    }

    fn look(&mut self, heard: &mut Heard) {
        heard.level = self.shape_of(&mut heard.wave);
        for (i, sample) in self.input.iter_mut().enumerate() {
            *sample = self.ring[(self.at + i) & RING] * HANN[i];
        }
        let _ = self.fft.process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch);
        bands_of(&self.spectrum, self.rate, &mut heard.bands);
    }

    /// The middle of what is being looked at, into [into], as a line to draw: from where it
    /// goes up through nought, so that one look's line lies where the last one's did and a
    /// steady note stands still. And how loud it is, nought for quieter than music gets and one
    /// for as loud.
    fn shape_of(&self, into: &mut [f32; WAVE]) -> f32 {
        let sample = |i: usize| self.ring[(self.at + i) & RING];
        let middle = SIZE / 2;
        let from = (middle - WAVE_SPAN..middle - 1).find(|&i| sample(i) <= 0. && sample(i + 1) > 0.).map_or(middle - WAVE_SPAN, |i| i + 1);
        for (point, out) in into.iter_mut().enumerate() {
            *out = sample(from + point * WAVE_STEP);
        }
        let power: f64 = (middle - LEVEL_SPAN / 2..middle + LEVEL_SPAN / 2).map(|i| f64::from(sample(i) * sample(i))).sum();
        let decibels = 10. * (power / LEVEL_SPAN as f64).max(1e-12).log10();
        ((decibels as f32 - QUIET_DB) / (LOUD_DB - QUIET_DB)).clamp(0., 1.)
    }
}

/// Each band's loudness, nought for silence and one for as loud as music gets, from the
/// frequencies the FFT found in samples at [rate] (bandsOf): the loudest frequency in a band is
/// its loudness; the higher bands, where music has less in it, are lifted a little, so that
/// cymbals show as well as drums.
pub fn bands_of(spectrum: &[Complex<f32>], rate: u32, out: &mut [f32; BANDS]) {
    let bin_hz = f64::from(rate) / SIZE as f64;
    // A full sine through the window comes out a quarter of the size across.
    let full = SIZE as f32 / 4.;
    let octaves = (HIGHEST_HZ / LOWEST_HZ).log2() as f32;
    for (band, value) in out.iter_mut().enumerate() {
        let from = ((EDGES[band] / bin_hz) as usize).max(1);
        let to = ((EDGES[band + 1] / bin_hz) as usize).min(SIZE / 2 - 1).max(from);
        let loudest = spectrum[from..=to].iter().map(|bin| bin.re * bin.re + bin.im * bin.im).fold(0f32, f32::max);
        let decibels = 10. * (loudest.max(1e-12) / (full * full)).log10();
        // A decibel and a half an octave up, from the bottom.
        let lift = LIFT_DB * (band as f32 / BANDS as f32) * octaves;
        *value = ((decibels + lift - FLOOR_DB) / RANGE_DB).clamp(0., 1.);
    }
}

/// Where the sound card is: its rate, and what it is heard at now as the generation of the
/// ring's count and the frame of it (fractional, carried on from the card's last call by the
/// time since), none while the count is being begun again.
pub trait Clock: Send + Sync {
    fn rate(&self) -> u32;
    fn heard(&self) -> Option<(u64, f64)>;
}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Nanoseconds of the one clock the card's thread and the window's read: when the card last
/// called, against now.
pub fn now_ns() -> u64 {
    START.elapsed().as_nanos() as u64
}

/// The player's side: what it hands the ring is looked at here while the window watches.
pub struct Tap {
    watched: Arc<AtomicBool>,
    looked: bool,
    analyzer: Option<Analyzer>,
    looks: HeapProd<Look>,
}

impl Tap {
    /// A tap for the card's [rate] and the window's side of it.
    pub fn new(clock: Arc<dyn Clock>) -> (Tap, Hearing) {
        let watched = Arc::new(AtomicBool::new(false));
        let (looks, taken) = HeapRb::<Look>::new(WAITING).split();
        let tap = Tap { watched: watched.clone(), looked: false, analyzer: None, looks };
        let hearing = Hearing { watched, clock, looks: taken, kept: VecDeque::new(), generation: u64::MAX };
        (tap, hearing)
    }

    /// Stereo frames handed to the ring, the first of them frame [first] of its count of
    /// [generation]: looked at only while watched, nothing done otherwise but the one read.
    pub fn take(&mut self, frames: &[f32], first: u64, generation: u64, rate: u32) {
        if !self.watched.load(Ordering::Relaxed) {
            self.looked = false;
            return;
        }
        let analyzer = self.analyzer.get_or_insert_with(|| Analyzer::new(rate));
        // Begun clean when watched again: what is in its ring is of another time.
        if !self.looked {
            self.looked = true;
            analyzer.reset();
        }
        let looks = &mut self.looks;
        analyzer.feed(frames, 2, first, |at, heard| {
            // None waits when the window has stopped taking them: it is not drawing.
            let _ = looks.try_push(Look { at, generation, heard: *heard });
        });
    }

    /// What was looked at forgotten: the ring is emptied, its count begun again.
    pub fn reset(&mut self) {
        if let Some(analyzer) = self.analyzer.as_mut() {
            analyzer.reset();
        }
    }
}

/// The window's side: the looks as they come, and the one heard now.
pub struct Hearing {
    watched: Arc<AtomicBool>,
    clock: Arc<dyn Clock>,
    looks: HeapCons<Look>,
    kept: VecDeque<Look>,
    generation: u64,
}

impl Hearing {
    /// Whether the samples are to be looked at.
    pub fn watch(&mut self, on: bool) {
        self.watched.store(on, Ordering::Relaxed);
        if !on {
            self.kept.clear();
        }
    }

    /// What is being heard now (heardNow): between the look heard just before and the one after
    /// it, as far as the time is between them; false when nothing is known for now.
    pub fn heard_now(&mut self, out: &mut Heard) -> bool {
        let Some((generation, frame)) = self.clock.heard() else { return false };
        let rate = f64::from(self.clock.rate());
        while let Some(look) = self.looks.try_pop() {
            if look.generation != self.generation {
                self.kept.clear();
                self.generation = look.generation;
            }
            if self.kept.len() == KEPT {
                self.kept.pop_front();
            }
            self.kept.push_back(look);
        }
        if self.generation != generation {
            return false;
        }
        let heard = frame + TO_SCREEN_S * rate;
        look_at(&self.kept, heard, rate, out)
    }
}

/// The look heard at frame [heard] of [kept], as heardNow finds it.
fn look_at(kept: &VecDeque<Look>, heard: f64, rate: f64, out: &mut Heard) -> bool {
    let Some(place) = kept.iter().rposition(|look| look.at as f64 <= heard) else { return false };
    let then = &kept[place];
    if heard - then.at as f64 > STALE_S * rate {
        return false;
    }
    let (next, share) = match kept.get(place + 1) {
        Some(next) => (next, ((heard - then.at as f64) / (next.at - then.at) as f64).clamp(0., 1.) as f32),
        None => (then, 0.),
    };
    for ((band, a), b) in out.bands.iter_mut().zip(&then.heard.bands).zip(&next.heard.bands) {
        *band = a + (b - a) * share;
    }
    out.level = then.heard.level + (next.heard.level - then.heard.level) * share;
    out.wave = if share < 0.5 { then.heard.wave } else { next.heard.wave };
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    use serde::Deserialize;

    #[derive(Deserialize)]
    struct PhoneLook {
        bands: Vec<f32>,
        wave: Vec<f32>,
        level: f32,
    }

    #[derive(Deserialize)]
    struct Outputs {
        looks: Vec<PhoneLook>,
    }

    #[derive(Deserialize)]
    struct Data {
        analyzer: std::collections::HashMap<String, f64>,
    }

    fn data() -> Data {
        serde_json::from_str(include_str!("../../data/spectrum.json")).expect("data/spectrum.json is the phone's")
    }

    fn outputs() -> Outputs {
        serde_json::from_str(include_str!("../../data/spectrum-outputs.json")).expect("data/spectrum-outputs.json is the phone's")
    }

    /// A triangle [period] samples long, from -[height] to [height]: whole numbers, as the
    /// phone's run makes it (scripts/spectrum/SpectrumOutputs.kt).
    fn triangle(frame: i32, period: i32, height: i32) -> i32 {
        let at = frame % period;
        let half = period / 2;
        if at < half { -height + 2 * height * at / half } else { height - 2 * height * (at - half) / (period - half) }
    }

    /// The made-up music of the phone's run, as the sixteen-bit samples it feeds, read as floats.
    fn music() -> Vec<f32> {
        let mut out = Vec::new();
        let mut seed: i64 = 20_261_206;
        for frame in 0..26_460 {
            seed = (seed * 1_664_525 + 1_013_904_223) & 0xFFFF_FFFF;
            let low = if (frame / 11_025) % 2 == 0 { triangle(frame, 401, 9000) } else { 0 };
            let left = triangle(frame, 44, 12_000) + low;
            let right = left * 3 / 4 + ((seed as u64 >> 20) % 512) as i32 - 256;
            out.push(f32::from(left as i16) / 32768.);
            out.push(f32::from(right as i16) / 32768.);
        }
        out
    }

    /// Every number the looking works with is the phone's.
    #[test]
    fn looks_with_the_phones_numbers() {
        let d = data().analyzer;
        let ours: &[(&str, f64)] = &[
            ("SIZE", SIZE as f64),
            ("HOP", HOP as f64),
            ("BASE_RATE", f64::from(BASE_RATE)),
            ("BANDS", BANDS as f64),
            ("WAVE", WAVE as f64),
            ("WAVE_STEP", WAVE_STEP as f64),
            ("WAVE_SPAN", WAVE_SPAN as f64),
            ("LEVEL_SPAN", LEVEL_SPAN as f64),
            ("QUIET_DB", f64::from(QUIET_DB)),
            ("LOUD_DB", f64::from(LOUD_DB)),
            ("KEPT", KEPT as f64),
            ("STALE_US", STALE_S * 1e6),
            ("LOWEST_HZ", LOWEST_HZ),
            ("HIGHEST_HZ", HIGHEST_HZ),
            ("FLOOR_DB", f64::from(FLOOR_DB)),
            ("RANGE_DB", f64::from(RANGE_DB)),
            ("LIFT_DB", f64::from(LIFT_DB)),
        ];
        for (name, value) in ours {
            assert_eq!(d.get(*name), Some(value), "{name}");
        }
    }

    /// The made-up music looked at as the phone's own SpectrumAnalyzer looks at it, look for look:
    /// the bands (another FFT, so not to the last bit), the line and the loudness.
    #[test]
    fn looks_as_the_phone_does() {
        let phone = outputs().looks;
        let mut analyzer = Analyzer::new(44_100);
        let mut ours = Vec::new();
        analyzer.feed(&music(), 2, 0, |at, heard| ours.push((at, *heard)));
        assert_eq!(ours.len(), phone.len(), "as many looks");
        for (k, ((at, heard), look)) in ours.iter().zip(&phone).enumerate() {
            assert_eq!(*at, 1024 + 512 * k as i64, "look {k} heard at the middle of it");
            for (band, (a, b)) in heard.bands.iter().zip(&look.bands).enumerate() {
                assert!((a - b).abs() < 2e-4, "look {k} band {band}: {a}, the phone's {b}");
            }
            assert_eq!(heard.wave.as_slice(), look.wave.as_slice(), "look {k}'s line");
            assert!((heard.level - look.level).abs() < 1e-6, "look {k}'s loudness: {}, the phone's {}", heard.level, look.level);
        }
    }

    /// The band a tone of a pitch is in, by the edges.
    fn band_of(hz: f64) -> usize {
        EDGES.windows(2).position(|edge| edge[0] <= hz && hz < edge[1]).unwrap()
    }

    /// A sine of 1 kHz lights its own band, near the top, and little else; one of 100 Hz its.
    #[test]
    fn a_tone_lights_its_band() {
        for (hz, rate) in [(1000., 48_000), (1000., 44_100), (100., 48_000), (5000., 96_000)] {
            let frames: Vec<f32> = (0..SIZE * 3).flat_map(|n| {
                let s = (0.5 * (2. * std::f64::consts::PI * hz * n as f64 / f64::from(rate)).sin()) as f32;
                [s, s]
            }).collect();
            let mut analyzer = Analyzer::new(rate);
            let mut last = Heard::default();
            analyzer.feed(&frames, 2, 0, |_, heard| last = *heard);
            let lit = band_of(hz);
            let loudest = (0..BANDS).max_by(|a, b| last.bands[*a].total_cmp(&last.bands[*b])).unwrap();
            // Low down a band is narrower than one of the FFT's steps and its neighbours read the
            // same step, the higher lifted a little more: the loudest is the tone's or the next.
            assert!(loudest.abs_diff(lit) <= 1, "{hz} Hz at {rate} lights band {loudest}, its own is {lit}: {:?}", last.bands);
            assert!(last.bands[lit] > 0.8, "{hz} Hz lights its band: {}", last.bands[lit]);
            let far: Vec<usize> = (0..BANDS).filter(|band| band.abs_diff(lit) > 5).collect();
            assert!(far.iter().all(|&band| last.bands[band] < 0.35), "{hz} Hz leaves the far bands dark: {:?}", last.bands);
            // A sine half the full scale is -9 dB, near the loud end of -42 to -8.
            assert!((0.96..=0.98).contains(&last.level), "{hz} Hz's loudness {}", last.level);
        }
    }

    /// A clock that says what it is told.
    struct Told {
        generation: AtomicU64,
        frame: AtomicU64,
    }

    impl Clock for Told {
        fn rate(&self) -> u32 {
            48_000
        }
        fn heard(&self) -> Option<(u64, f64)> {
            Some((self.generation.load(Ordering::Relaxed), self.frame.load(Ordering::Relaxed) as f64))
        }
    }

    /// Unwatched, the tap reads one flag and nothing more; watched, the window finds the look
    /// heard now, by the card's place and not by how far ahead the player has decoded, and none
    /// of another song's count.
    #[test]
    fn the_tap_costs_nothing_unwatched_and_hands_what_is_heard() {
        let told = Arc::new(Told { generation: AtomicU64::new(3), frame: AtomicU64::new(0) });
        let (mut tap, mut hearing) = Tap::new(told.clone());
        let quiet = vec![0.25f32; 48_000 * 2];
        tap.take(&quiet, 0, 3, 48_000);
        assert!(tap.analyzer.is_none(), "nothing made, nothing looked at, while unwatched");
        let mut out = Heard::default();
        assert!(!hearing.heard_now(&mut out), "nothing heard");

        hearing.watch(true);
        // A second of 1 kHz handed ahead of the card, which has played the first half of it.
        let tone: Vec<f32> = (0..48_000).flat_map(|n| {
            let s = (0.5 * (2. * std::f64::consts::PI * 1000. * f64::from(n) / 48_000.).sin()) as f32;
            [s, s]
        }).collect();
        tap.take(&tone, 0, 3, 48_000);
        told.frame.store(24_000, Ordering::Relaxed);
        assert!(hearing.heard_now(&mut out));
        assert!(out.bands[band_of(1000.)] > 0.8);
        // The look found is the one about the card's place, a sixtieth of a second on.
        let at = hearing.kept.iter().rposition(|look| look.at as f64 <= 24_800.).unwrap();
        assert!((24_800. - hearing.kept[at].at as f64) < 558.);

        // Another song begun: the count's generation moves on, the old looks are not heard.
        told.generation.store(4, Ordering::Relaxed);
        assert!(!hearing.heard_now(&mut out), "none of the song before");
        hearing.watch(false);
        tap.take(&tone, 0, 4, 48_000);
        assert!(!hearing.heard_now(&mut out));
    }
}

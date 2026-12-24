//! The app's own equalizer, as the phone has it (equalizer/Parametric.kt, Response.kt,
//! EqualizerProcessor.kt, ParametricSettings.kt): up to twelve bands, each a peak or a shelf
//! with a frequency, a gain and a width, every one a biquad from Robert Bristow-Johnson's Audio
//! EQ Cookbook (the formulas Equalizer APO uses and AutoEQ fits its corrections against), with a
//! preamp that is worked out from the curve where nobody set one. In the chain after the songs
//! are levelled and mixed into each other and before the effects, as on the phone; a change of
//! curve is a fiftieth of a second's crossfade from the old filters to the new, never a step.
//!
//! What is in force is one record for the whole player, swapped whole (`publish`), as the phone's
//! volatile reference is: whichever the player's thread reads, it reads all of it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

/// As many bands as anybody has a use for: AutoEQ's ten and two of one's own.
pub const MAX_BANDS: usize = 12;
/// The range of hearing, near enough, and of every published correction.
pub const MIN_HZ: f64 = 20.;
pub const MAX_HZ: f64 = 20_000.;
/// What AutoEQ allows its own filters, so that any file of its can be taken whole.
pub const MAX_GAIN_DB: f64 = 20.;
/// From three octaves wide to a notch a semitone across.
pub const MIN_Q: f64 = 0.1;
pub const MAX_Q: f64 = 10.;
/// Wide enough for the preamp any curve inside the limits asks for.
pub const MIN_PREAMP_DB: f64 = -30.;
pub const MAX_PREAMP_DB: f64 = 12.;
/// The rate the curve is worked out at where no stream says (the screen draws at it).
pub const REFERENCE_RATE: u32 = 48_000;
/// How close to half the sample rate a band may sit and still be a filter.
const NYQUIST_SHARE: f64 = 0.49;
/// How finely the range is walked when looking for the loudest point.
const STEPS_PER_OCTAVE: f64 = 24.;
/// How long one curve takes to give way to another: no edge to the join, and a slider still
/// feels connected to what is heard.
const FADE_MS: u32 = 20;
/// Three hundred decibels under a sixteen-bit count: what is smaller than this is silence.
const SILENCE: f64 = 1e-15;

/// The three shapes a correction is made of; low- and high-pass are left out, as on the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Peak,
    LowShelf,
    HighShelf,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Peak, Kind::LowShelf, Kind::HighShelf];

    pub fn key(self) -> &'static str {
        match self {
            Kind::Peak => "peak",
            Kind::LowShelf => "lowShelf",
            Kind::HighShelf => "highShelf",
        }
    }

    /// The kind a key names; a peak for anything else.
    pub fn of(key: &str) -> Kind {
        Kind::ALL.into_iter().find(|kind| kind.key() == key).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub kind: Kind,
    pub hz: f64,
    pub gain_db: f64,
    pub q: f64,
}

impl Default for Band {
    fn default() -> Band {
        Band { kind: Kind::Peak, hz: 1_000., gain_db: 0., q: 1. }
    }
}

fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

impl Band {
    /// The same band with every number somewhere a filter can be made from it.
    pub fn held(self) -> Band {
        Band {
            kind: self.kind,
            hz: finite_or(self.hz, 1_000.).clamp(MIN_HZ, MAX_HZ),
            gain_db: finite_or(self.gain_db, 0.).clamp(-MAX_GAIN_DB, MAX_GAIN_DB),
            q: finite_or(self.q, 1.).clamp(MIN_Q, MAX_Q),
        }
    }

    fn of_json(entry: &Value) -> Band {
        let number = |key: &str, or: f64| entry.get(key).and_then(Value::as_f64).unwrap_or(or);
        Band {
            kind: Kind::of(entry.get("type").and_then(Value::as_str).unwrap_or("")),
            hz: number("frequencyHz", 1_000.),
            gain_db: number("gainDb", 0.),
            q: number("q", 1.),
        }
        .held()
    }

    fn json(&self) -> Value {
        json!({ "type": self.kind.key(), "frequencyHz": self.hz, "gainDb": self.gain_db, "q": self.q })
    }
}

/// What the player is shown: whether it is on, the bands, and the preamp, none for the one
/// worked out from the bands.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Curve {
    pub enabled: bool,
    pub bands: Vec<Band>,
    pub preamp_db: Option<f64>,
}

impl Curve {
    /// Whether there is nothing to do: off, or every band flat with no preamp set.
    pub fn idle(&self) -> bool {
        !self.enabled || (self.bands.iter().all(|band| band.gain_db == 0.) && self.preamp_db.unwrap_or(0.) == 0.)
    }
}

/// One band as five coefficients, b0, b1, b2, a1, a2 over a0, for a stream at [rate]; none
/// where the band does nothing, or would be a filter that rings for ever (Response.section).
pub fn section(band: Band, rate: u32) -> Option<[f64; 5]> {
    let held = band.held();
    if held.gain_db == 0. || rate == 0 {
        return None;
    }
    let rate = f64::from(rate);
    if held.hz >= rate * NYQUIST_SHARE {
        // Above everything the stream holds: a low shelf is lifting all of it, the others nothing.
        return (held.kind == Kind::LowShelf).then(|| [10f64.powf(held.gain_db / 20.), 0., 0., 0., 0.]);
    }
    // The cookbook's amplitude: the square root of the gain, applied on the way up and down.
    let a = 10f64.powf(held.gain_db / 40.);
    let w0 = 2. * std::f64::consts::PI * held.hz / rate;
    let cosine = w0.cos();
    let alpha = w0.sin() / (2. * held.q);
    let edge = 2. * a.sqrt() * alpha;
    let (b0, b1, b2, a0, a1, a2) = match held.kind {
        Kind::Peak => (1. + alpha * a, -2. * cosine, 1. - alpha * a, 1. + alpha / a, -2. * cosine, 1. - alpha / a),
        Kind::LowShelf => (
            a * ((a + 1.) - (a - 1.) * cosine + edge),
            2. * a * ((a - 1.) - (a + 1.) * cosine),
            a * ((a + 1.) - (a - 1.) * cosine - edge),
            (a + 1.) + (a - 1.) * cosine + edge,
            -2. * ((a - 1.) + (a + 1.) * cosine),
            (a + 1.) + (a - 1.) * cosine - edge,
        ),
        Kind::HighShelf => (
            a * ((a + 1.) + (a - 1.) * cosine + edge),
            -2. * a * ((a - 1.) + (a + 1.) * cosine),
            a * ((a + 1.) + (a - 1.) * cosine - edge),
            (a + 1.) - (a - 1.) * cosine + edge,
            2. * ((a - 1.) - (a + 1.) * cosine),
            (a + 1.) - (a - 1.) * cosine - edge,
        ),
    };
    let made = [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0];
    // Its poles inside the unit circle, checked rather than trusted: a narrow band at twenty
    // hertz in a fast stream sits within a hair of it.
    let stable = made.iter().all(|c| c.is_finite()) && made[4].abs() < 1. && made[3].abs() < 1. + made[4];
    stable.then_some(made)
}

/// What one filter does to a tone at [hz], as a ratio of power.
fn power(section: &[f64; 5], hz: f64, rate: u32) -> f64 {
    let w = 2. * std::f64::consts::PI * hz / f64::from(rate);
    let (once, twice) = (w.cos(), (2. * w).cos());
    let [b0, b1, b2, a1, a2] = *section;
    let above = b0 * b0 + b1 * b1 + b2 * b2 + 2. * (b0 * b1 + b1 * b2) * once + 2. * b0 * b2 * twice;
    let below = 1. + a1 * a1 + a2 * a2 + 2. * (a1 + a1 * a2) * once + 2. * a2 * twice;
    if below > 0. { above / below } else { 1. }
}

fn sections(bands: &[Band], rate: u32) -> Vec<[f64; 5]> {
    bands.iter().filter_map(|band| section(*band, rate)).collect()
}

fn gain_of(sections: &[[f64; 5]], hz: f64, rate: u32) -> f64 {
    sections.iter().map(|section| 10. * power(section, hz, rate).max(1e-30).log10()).sum()
}

/// How many decibels [bands] together turn a tone at [hz] up or down, without the preamp.
pub fn gain_db(bands: &[Band], hz: f64, rate: u32) -> f64 {
    gain_of(&sections(bands, rate), hz, rate)
}

/// The most [bands] turn anything up across what can be heard: walked a twenty-fourth of an
/// octave at a time and at every band's own frequency, where a narrow peak's top is.
pub fn peak_db(bands: &[Band], rate: u32) -> f64 {
    let made = sections(bands, rate);
    let top = MAX_HZ.min(f64::from(rate) * NYQUIST_SHARE);
    let ratio = 2f64.powf(1. / STEPS_PER_OCTAVE);
    let mut highest = f64::NEG_INFINITY;
    let mut hz = MIN_HZ;
    while hz <= top {
        highest = highest.max(gain_of(&made, hz, rate));
        hz *= ratio;
    }
    for band in bands {
        let at = band.held().hz;
        if at <= top {
            highest = highest.max(gain_of(&made, at, rate));
        }
    }
    if highest.is_finite() { highest } else { 0. }
}

/// The preamp that makes room for [bands] where nobody chose one: down by as much as the curve's
/// highest point goes up, never up.
pub fn auto_preamp_db(bands: &[Band], rate: u32) -> f64 {
    let peak = peak_db(bands, rate);
    if peak > 0. { -peak } else { 0. }
}

/// The curve as [count] points evenly along a log axis from 20 Hz to 20 kHz, in decibels, at
/// the reference rate (responseCurve): what the page draws.
pub fn response(bands: &[Band], count: usize) -> Vec<f64> {
    let made = sections(bands, REFERENCE_RATE);
    (0..count)
        .map(|index| {
            let along = if count <= 1 { 0. } else { index as f64 / (count - 1) as f64 };
            gain_of(&made, hz_at(along), REFERENCE_RATE)
        })
        .collect()
}

/// How far along a log axis from 20 Hz to 20 kHz a frequency sits, nought to one, and back.
pub fn position_of_hz(hz: f64) -> f64 {
    ((hz / MIN_HZ).ln() / (MAX_HZ / MIN_HZ).ln()).clamp(0., 1.)
}

pub fn hz_at(position: f64) -> f64 {
    MIN_HZ * (MAX_HZ / MIN_HZ).powf(position.clamp(0., 1.))
}

/// A curve's filters one after the other, with what each remembers per channel, in double
/// precision and in the plain form, so that a filter whose band has moved can pick up where
/// the old one was (Chain in EqualizerProcessor.kt).
struct Chain {
    gain: f64,
    coefficients: Vec<[f64; 5]>,
    /// Which band each filter was made from, and its kind.
    origin: Vec<(usize, Kind)>,
    /// x1, x2, y1, y2 for each filter and each of the two channels.
    memory: Vec<[f64; 4]>,
    identity: bool,
}

impl Chain {
    fn new(curve: &Curve, rate: u32) -> Chain {
        let mut coefficients = Vec::new();
        let mut origin = Vec::new();
        if !curve.idle() {
            for (index, band) in curve.bands.iter().take(MAX_BANDS).enumerate() {
                if let Some(made) = section(*band, rate) {
                    coefficients.push(made);
                    origin.push((index, band.kind));
                }
            }
        }
        let preamp = if curve.idle() {
            0.
        } else {
            curve.preamp_db.unwrap_or_else(|| auto_preamp_db(&curve.bands, rate)).clamp(MIN_PREAMP_DB, MAX_PREAMP_DB)
        };
        let gain = if preamp == 0. { 1. } else { 10f64.powf(preamp / 20.) };
        let identity = coefficients.is_empty() && gain == 1.;
        Chain { gain, memory: vec![[0.; 4]; coefficients.len() * 2], coefficients, origin, identity }
    }

    /// Starts from what [other] remembers wherever the two have the same band of the same kind:
    /// a filter started from nothing takes a while to arrive, and one restarted on every step of
    /// a drag would never arrive at all.
    fn adopt(&mut self, other: &Chain) {
        for (mine, origin) in self.origin.iter().enumerate() {
            if let Some(theirs) = other.origin.iter().position(|o| o == origin) {
                self.memory[mine * 2] = other.memory[theirs * 2];
                self.memory[mine * 2 + 1] = other.memory[theirs * 2 + 1];
            }
        }
    }

    /// One sample of one channel through every filter, and the preamp.
    fn step(&mut self, channel: usize, input: f64) -> f64 {
        let mut value = input;
        for (index, c) in self.coefficients.iter().enumerate() {
            let m = &mut self.memory[index * 2 + channel];
            let out = c[0] * value + c[1] * m[0] + c[2] * m[1] - c[3] * m[2] - c[4] * m[3];
            *m = [value, m[0], out, m[2]];
            value = out;
        }
        value * self.gain
    }

    /// Between buffers: what is too small to be sound is silence, and a memory that has stopped
    /// being finite is thrown away rather than fed back for ever.
    fn settle(&mut self) {
        let broken = self.memory.iter().flatten().any(|v| !v.is_finite());
        for value in self.memory.iter_mut().flatten() {
            if broken || value.abs() < SILENCE {
                *value = 0.;
            }
        }
    }
}

/// The equalizer as a stage of the player: a change of curve is walked to over [FADE_MS], the
/// new filters run beside the old and the output moved from one to the other (one mechanism
/// for every change: a band dragged, a preset, the switch).
pub struct Equalizer {
    rate: u32,
    applied: Option<Curve>,
    chain: Option<Chain>,
    incoming: Option<Chain>,
    fade_frames: u32,
    fade_done: u32,
}

impl Equalizer {
    pub fn new(rate: u32) -> Equalizer {
        Equalizer { rate, applied: None, chain: None, incoming: None, fade_frames: 1, fade_done: 0 }
    }

    /// The next sample follows nothing (a song begun, a seek): the filters made again, empty.
    pub fn flush(&mut self) {
        self.applied = None;
        self.chain = None;
        self.incoming = None;
    }

    /// [frames], two channels side by side, through the curve [wanted].
    pub fn process(&mut self, frames: &mut [f32], wanted: &Curve) {
        let rate = self.rate;
        let mut now = match self.chain.take() {
            Some(chain) => {
                // Compared by what it says: a drag publishes the same curve many times over. One
                // arriving during a walk waits for the end of it.
                if self.incoming.is_none() && self.applied.as_ref() != Some(wanted) {
                    let mut next = Chain::new(wanted, rate);
                    next.adopt(&chain);
                    self.incoming = Some(next);
                    self.fade_frames = (rate * FADE_MS / 1000).max(1);
                    self.fade_done = 0;
                    self.applied = Some(wanted.clone());
                }
                chain
            }
            None => {
                self.applied = Some(wanted.clone());
                Chain::new(wanted, rate)
            }
        };
        if self.incoming.is_none() && now.identity {
            self.chain = Some(now);
            return;
        }
        for frame in frames.chunks_exact_mut(2) {
            let share = f64::from(self.fade_done + 1) / f64::from(self.fade_frames);
            for (channel, sample) in frame.iter_mut().enumerate() {
                let input = f64::from(*sample);
                let mut value = now.step(channel, input);
                if let Some(next) = self.incoming.as_mut() {
                    value += (next.step(channel, input) - value) * share;
                }
                // Float has room above full scale and is left it: what clips is the card, once.
                *sample = value as f32;
            }
            if self.incoming.is_some() {
                self.fade_done += 1;
                if self.fade_done >= self.fade_frames
                    && let Some(next) = self.incoming.take()
                {
                    now = next;
                }
            }
        }
        now.settle();
        if let Some(next) = self.incoming.as_mut() {
            next.settle();
        }
        self.chain = Some(now);
    }
}

/// A curve kept under a name.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub name: String,
    pub preamp_db: Option<f64>,
    pub bands: Vec<Band>,
}

/// Everything about the equalizer that is written down, as the phone keeps it under
/// `parametric` in effects.json (ParametricSettings): the bands and preamp in force and the
/// curves kept under names. Whether it is on is the switch beside it, kept with the tone.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Parametric {
    pub bands: Vec<Band>,
    pub preamp_db: Option<f64>,
    pub presets: Vec<Preset>,
    /// Something to say once about the phone's own equalizer this one took over from.
    pub notice: Option<String>,
}

use super::presets::{MAX_NAME, MAX_PRESETS};

fn preamp_of(json: &Value) -> Option<f64> {
    json.get("preampDb").and_then(Value::as_f64).filter(|v| v.is_finite()).map(|v| v.clamp(MIN_PREAMP_DB, MAX_PREAMP_DB))
}

fn bands_of(listed: Option<&Value>) -> Vec<Band> {
    listed.and_then(Value::as_array).map_or_else(Vec::new, |all| {
        all.iter().filter(|entry| entry.is_object()).take(MAX_BANDS).map(Band::of_json).collect()
    })
}

impl Parametric {
    pub fn curve(&self, enabled: bool) -> Curve {
        Curve { enabled, bands: self.bands.clone(), preamp_db: self.preamp_db }
    }

    /// Read from the file or a backup, the same shape, everything held inside its limits on the
    /// way in; two presets of one name are one (ParametricSettings.fromJson).
    pub fn of_json(json: &Value) -> Parametric {
        let mut names = std::collections::HashSet::new();
        let mut presets = Vec::new();
        for entry in json.get("presets").and_then(Value::as_array).into_iter().flatten() {
            if !entry.is_object() {
                continue;
            }
            let name: String = entry.get("name").and_then(Value::as_str).unwrap_or("").trim().chars().take(MAX_NAME).collect();
            if name.is_empty() || !names.insert(name.to_lowercase()) {
                continue;
            }
            presets.push(Preset { name, preamp_db: preamp_of(entry), bands: bands_of(entry.get("bands")) });
        }
        let skip = presets.len().saturating_sub(MAX_PRESETS);
        let notice = json.get("notice").and_then(Value::as_str).filter(|n| *n == "carried" || *n == "lost").map(str::to_owned);
        Parametric { bands: bands_of(json.get("bands")), preamp_db: preamp_of(json), presets: presets.split_off(skip), notice }
    }

    pub fn json(&self) -> Value {
        let preamp = |p: Option<f64>| p.map_or(Value::Null, Value::from);
        json!({
            "bands": self.bands.iter().map(Band::json).collect::<Vec<_>>(),
            "preampDb": preamp(self.preamp_db),
            "presets": self.presets.iter().map(|p| json!({
                "name": p.name,
                "preampDb": preamp(p.preamp_db),
                "bands": p.bands.iter().map(Band::json).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "notice": self.notice.as_deref().map_or(Value::Null, Value::from),
        })
    }
}

/// The curves that come with the app (presets.ts BUILT_IN), each two bands at most and each
/// with the automatic preamp; named in English wherever kept or compared.
pub fn built_in() -> Vec<Preset> {
    let shelf = |kind, hz, gain_db| Band { kind, hz, gain_db, q: 0.7 };
    let peak = |hz, gain_db| Band { kind: Kind::Peak, hz, gain_db, q: 1. };
    let preset = |name: &str, bands: Vec<Band>| Preset { name: name.into(), preamp_db: None, bands };
    vec![
        preset("Flat", vec![]),
        preset("More bass", vec![shelf(Kind::LowShelf, 100., 5.)]),
        preset("Less boom", vec![peak(160., -4.)]),
        preset("Warm", vec![shelf(Kind::LowShelf, 180., 3.), shelf(Kind::HighShelf, 6_000., -3.)]),
        preset("Voices forward", vec![shelf(Kind::LowShelf, 120., -2.), peak(2_500., 3.)]),
        preset("More air", vec![shelf(Kind::HighShelf, 8_000., 4.)]),
        preset("Quiet listening", vec![shelf(Kind::LowShelf, 90., 6.), shelf(Kind::HighShelf, 9_000., 3.)]),
    ]
}

/// The name of the preset the bands and preamp are exactly, if any (presets.ts matching).
pub fn matching<'a>(bands: &[Band], preamp_db: Option<f64>, presets: impl IntoIterator<Item = &'a Preset>) -> Option<&'a str> {
    presets.into_iter().find(|p| p.preamp_db == preamp_db && p.bands == bands).map(|p| p.name.as_str())
}

/// Where a new band starts out: in the middle of the widest stretch with no band in it
/// (bands.ts nextBandHz).
pub fn next_band_hz(bands: &[Band]) -> f64 {
    let mut taken: Vec<f64> = [0., 1.].into_iter().chain(bands.iter().map(|b| position_of_hz(b.hz))).collect();
    taken.sort_by(f64::total_cmp);
    let (mut at, mut widest) = (0.5, -1.);
    for pair in taken.windows(2) {
        let gap = pair[1] - pair[0];
        if gap > widest + 1e-9 {
            widest = gap;
            at = (pair[1] + pair[0]) / 2.;
        }
    }
    rounded_hz(hz_at(at))
}

/// JavaScript's Math.round: halves up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// A frequency to the precision a slider can honestly be placed at (roundedHz).
pub fn rounded_hz(hz: f64) -> f64 {
    let step = if hz < 100. { 1. } else if hz < 1_000. { 5. } else if hz < 10_000. { 50. } else { 100. };
    (js_round(hz / step) * step).clamp(MIN_HZ, MAX_HZ)
}

/// A width to two figures (roundedQ).
pub fn rounded_q(q: f64) -> f64 {
    let held = q.clamp(MIN_Q, MAX_Q);
    let step = if held < 1. { 0.01 } else { 0.1 };
    let made = js_round(held / step) * step;
    ((made * 100.).round() / 100.).clamp(MIN_Q, MAX_Q)
}

static CURVE: Mutex<Option<Arc<Curve>>> = Mutex::new(None);
/// A tape is playing: none of the music's curve, only the clearer voice it may ask for.
static TAPE: AtomicBool = AtomicBool::new(false);
/// The tape asks for its voice to be made clearer (Tapes.kt VOICE_CLARITY).
static VOICE: AtomicBool = AtomicBool::new(false);

/// What clearer speech is laid over the curve with: the rumble under it let down and the part
/// words are told apart by lifted a little.
fn voice_bands() -> [Band; 2] {
    [Band { kind: Kind::LowShelf, hz: 150., gain_db: -5., q: 0.7 }, Band { kind: Kind::Peak, hz: 3_000., gain_db: 4., q: 0.9 }]
}

/// Puts [curve] in force, from the player's next chunk on.
pub fn publish(curve: Curve) {
    *CURVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(curve));
}

/// Whether a tape is what plays (the phone's Tapes.playing): heard as recorded, the music's
/// curve and effects put aside and kept for after; and whether its voice is made clearer.
pub fn tape_playing(tape: bool, clearer_voice: bool) {
    TAPE.store(tape, Ordering::Release);
    VOICE.store(tape && clearer_voice, Ordering::Release);
}

pub fn tape_is_playing() -> bool {
    TAPE.load(Ordering::Acquire)
}

/// The curve the player shapes with now (Parametric.curve).
pub fn curve() -> Curve {
    let kept = CURVE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    heard(kept.as_deref(), TAPE.load(Ordering::Acquire), VOICE.load(Ordering::Acquire))
}

/// The curve [kept] comes to: none of it under a tape, the clearer voice laid over whatever is
/// heard where it is asked for.
fn heard(kept: Option<&Curve>, tape: bool, voice: bool) -> Curve {
    let now = if tape { Curve::default() } else { kept.cloned().unwrap_or_default() };
    if !voice {
        return now;
    }
    let mut bands = if now.enabled { now.bands } else { Vec::new() };
    bands.extend(voice_bands());
    Curve { enabled: true, bands, preamp_db: if now.enabled { now.preamp_db } else { None } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, rate: u32, seconds: f64, level: f32) -> Vec<f32> {
        let frames = (f64::from(rate) * seconds) as usize;
        (0..frames)
            .flat_map(|i| {
                let v = (2. * std::f64::consts::PI * hz * i as f64 / f64::from(rate)).sin() as f32 * level;
                [v, v]
            })
            .collect()
    }

    /// What one filter does to a tone at [hz], in decibels, from its transfer function on the
    /// unit circle in complex numbers: the cookbook's own definition, without the expanded
    /// power formula's cancellation near nought hertz.
    fn exact_db(band: Band, hz: f64, rate: u32) -> f64 {
        let [b0, b1, b2, a1, a2] = section(band, rate).unwrap();
        let w = 2. * std::f64::consts::PI * hz / f64::from(rate);
        let at = |c0: f64, c1: f64, c2: f64| {
            let re = c0 + c1 * w.cos() + c2 * (2. * w).cos();
            let im = -c1 * w.sin() - c2 * (2. * w).sin();
            re * re + im * im
        };
        10. * (at(b0, b1, b2) / at(1., a1, a2)).log10()
    }

    fn rms(samples: &[f32]) -> f64 {
        (samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
    }

    /// At its own frequency a peak turns a tone up or down by its gain, and a shelf by its gain
    /// far into the side it shelves and by half of it at its corner, as the cookbook designs
    /// them; and a tone rendered through the chain comes out that much louder.
    #[test]
    fn bands_do_what_their_formulas_say() {
        let rate = 48_000;
        for gain in [-12., -3., 4.5, 12.] {
            for q in [0.3, 1., 4.] {
                for hz in [50., 1_000., 10_000.] {
                    let peak = Band { kind: Kind::Peak, hz, gain_db: gain, q };
                    assert!((exact_db(peak, hz, rate) - gain).abs() < 1e-9, "peak {hz} {gain} {q}: {}", exact_db(peak, hz, rate));
                    // The page's and the preamp's own sum, near enough to draw and to make room by.
                    assert!((gain_db(&[peak], hz, rate) - gain).abs() < 1e-3);
                }
            }
            let low = Band { kind: Kind::LowShelf, hz: 200., gain_db: gain, q: 0.7 };
            let high = Band { kind: Kind::HighShelf, hz: 2_000., gain_db: gain, q: 0.7 };
            assert!((exact_db(low, 200., rate) - gain / 2.).abs() < 1e-9);
            assert!((exact_db(high, 2_000., rate) - gain / 2.).abs() < 1e-9);
            assert!((exact_db(low, 20., rate) - gain).abs() < 0.05);
            assert!((exact_db(high, 20_000., rate) - gain).abs() < 0.3);
        }
        let band = Band { kind: Kind::Peak, hz: 1_000., gain_db: 6., q: 1.41 };
        let curve = Curve { enabled: true, bands: vec![band], preamp_db: Some(0.) };
        let mut eq = Equalizer::new(rate);
        let mut tone = sine(1_000., rate, 2., 0.1);
        let before = rms(&tone[rate as usize..]);
        eq.process(&mut tone, &curve);
        let heard = 20. * (rms(&tone[rate as usize..]) / before).log10();
        assert!((heard - 6.).abs() < 0.01, "heard {heard} dB");
    }

    /// The automatic preamp is as far down as the curve's highest point goes up; a curve that
    /// only cuts gets none, and the stage is a straight copy when idle.
    #[test]
    fn makes_room_for_what_it_boosts() {
        let warm = &built_in()[3].bands;
        assert!((auto_preamp_db(warm, 48_000) + peak_db(warm, 48_000)).abs() < 1e-12);
        assert!(peak_db(warm, 48_000) > 2.9 && peak_db(warm, 48_000) <= 3.);
        assert_eq!(auto_preamp_db(&built_in()[2].bands, 48_000), 0.);
        let mut eq = Equalizer::new(44_100);
        let mut tone = sine(440., 44_100, 0.1, 0.5);
        let kept = tone.clone();
        eq.process(&mut tone, &Curve { enabled: false, bands: warm.clone(), preamp_db: None });
        assert_eq!(tone, kept);
    }

    /// A curve changed while playing is walked to: switched on with ten decibels at the tone's
    /// own frequency, the tone never jumps from one sample to the next by more than it moves on
    /// its own plus the slope of the twenty milliseconds' walk.
    #[test]
    fn changes_without_a_step() {
        let rate = 48_000;
        let hz = 100.;
        let level = 0.3f32;
        let mut tone = sine(hz, rate, 1., level);
        let mut eq = Equalizer::new(rate);
        let half = tone.len() / 2;
        let (first, second) = tone.split_at_mut(half);
        let flat = Curve::default();
        let boosted = Curve { enabled: true, bands: vec![Band { kind: Kind::Peak, hz, gain_db: 10., q: 1. }], preamp_db: Some(0.) };
        for chunk in first.chunks_mut(2048) {
            eq.process(chunk, &flat);
        }
        for chunk in second.chunks_mut(2048) {
            eq.process(chunk, &boosted);
        }
        // A sine's own steepest step, at the loudest it comes to.
        let own = 2. * std::f32::consts::PI * hz as f32 / rate as f32 * level * 10f32.powf(0.5);
        let steepest = tone.chunks_exact(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
        assert!(steepest < own * 1.2, "a step of {steepest} where the tone moves {own}");
        let end = rms(&tone[tone.len() - 9_600..]);
        assert!((20. * (end / (f64::from(level) / 2f64.sqrt())).log10() - 10.).abs() < 0.1);
    }

    /// A tape hears no curve, only its clearer voice when it asks for one.
    #[test]
    fn a_tape_hears_only_its_own_voice() {
        let music = Curve { enabled: true, bands: built_in()[1].bands.clone(), preamp_db: Some(-2.) };
        assert_eq!(heard(Some(&music), false, false), music);
        assert!(heard(Some(&music), true, false).idle());
        assert_eq!(heard(Some(&music), true, true).bands, voice_bands().to_vec());
        let both = heard(Some(&music), false, true);
        assert_eq!((both.bands.len(), both.preamp_db), (3, Some(-2.)));
    }

    /// The document reads as the phone's fromJson does: bands held inside their limits, twelve
    /// at most, presets of one name one, an unknown notice none.
    #[test]
    fn reads_what_the_phone_wrote() {
        let read = Parametric::of_json(&json!({
            "bands": [{ "type": "lowShelf", "frequencyHz": 5, "gainDb": 30, "q": 0.7 }, { "type": "odd" }],
            "preampDb": -40,
            "presets": [{ "name": " Car ", "bands": [] }, { "name": "car", "bands": [] }, { "name": "" }],
            "notice": "elsewhere",
        }));
        assert_eq!(read.bands[0], Band { kind: Kind::LowShelf, hz: 20., gain_db: 20., q: 0.7 });
        assert_eq!(read.bands[1], Band::default());
        assert_eq!(read.preamp_db, Some(-30.));
        assert_eq!(read.presets.len(), 1);
        assert_eq!(read.presets[0].name, "Car");
        assert_eq!(read.notice, None);
        assert_eq!(Parametric::of_json(&read.json()), read);
    }
}

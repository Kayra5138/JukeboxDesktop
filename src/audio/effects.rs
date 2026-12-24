//! The music's effects, as the phone makes them in its own chain (effects/Effects.kt,
//! EffectsProcessor.kt, Reverb.kt, Voices.kt): a level trim, the stereo image's width, balance
//! and the channels swapped, crossfeed for headphones, the image turning round the head (8D), a
//! large room (Jezar's Freeverb) and five treatments of the record (robot, vintage, swirl and
//! two chipmunks). All of them the phone's own arithmetic, so they sound the same here; the
//! bass boost, surround and loudness beside the phone's equalizer are Android's own effects,
//! black boxes in its audio framework with nothing published of how they work, and are not
//! made here. The music's speed and pitch (Nightcore, Slowed) are the player's, not these.
//!
//! On the end of the chain, after the equalizer, as on the phone; one record for the whole
//! player, swapped whole, and kept in audio-effects.json as the phone keeps it.

use std::f64::consts::PI;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use serde_json::{Value, json};

pub const OFF: &str = "off";
pub const ROBOT: &str = "robot";
pub const VINTAGE: &str = "vintage";
pub const SWIRL: &str = "swirl";
pub const CHIPMUNK: &str = "chipmunk";
pub const SQUEAK: &str = "squeak";
/// Every voice; anything else is none (a file can name the vocoder's old characters).
pub const VOICES: [&str; 6] = [OFF, ROBOT, VINTAGE, SWIRL, CHIPMUNK, SQUEAK];

/// What the effects are set to (Effects.Settings), the phone's defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct Effects {
    /// Level trim, in decibels.
    pub preamp_db: f32,
    /// Nought folds the image to mono, one leaves it, above one pushes the sides out.
    pub width: f32,
    /// Negative is left, positive right.
    pub balance: f32,
    pub swap: bool,
    /// How much of each channel reaches the far ear, late and dulled.
    pub crossfeed: f32,
    /// How far the image swings round, and how long a turn takes.
    pub rotate: f32,
    pub rotate_seconds: f32,
    pub voice: String,
    /// How much of the treated sound is heard against the record.
    pub voice_mix: f32,
    /// How much of a large room, nought to one.
    pub reverb: f32,
}

impl Default for Effects {
    fn default() -> Effects {
        Effects {
            preamp_db: 0.,
            width: 1.,
            balance: 0.,
            swap: false,
            crossfeed: 0.,
            rotate: 0.,
            rotate_seconds: 12.,
            voice: OFF.into(),
            voice_mix: 1.,
            reverb: 0.,
        }
    }
}

/// How much of each voice was heard when it was chosen: only the robot wanted the record
/// under it, and the swirl is already a mix of the sound with itself.
pub fn judged_mix(voice: &str) -> f32 {
    match voice {
        ROBOT => 0.85,
        SWIRL => 0.9,
        _ => 1.,
    }
}

impl Effects {
    /// Whether nothing at all is being done.
    pub fn idle(&self) -> bool {
        self.preamp_db == 0.
            && self.width == 1.
            && self.balance == 0.
            && !self.swap
            && self.crossfeed == 0.
            && self.rotate == 0.
            && self.voice == OFF
            && self.reverb == 0.
    }

    /// From what the screen or a backup sends, every number held inside its range
    /// (Effects.fromMap).
    pub fn of(body: &Value) -> Effects {
        let number = |key: &str, or: f32| body.get(key).and_then(Value::as_f64).map_or(or, |v| v as f32);
        let voice = body.get("voice").and_then(Value::as_str).filter(|v| VOICES.contains(v)).unwrap_or(OFF).to_owned();
        Effects {
            preamp_db: number("preampDb", 0.).clamp(-12., 6.),
            width: number("width", 1.).clamp(0., 2.),
            balance: number("balance", 0.).clamp(-1., 1.),
            swap: body.get("swap").and_then(Value::as_bool).unwrap_or(false),
            crossfeed: number("crossfeed", 0.).clamp(0., 1.),
            rotate: number("rotate", 0.).clamp(0., 1.),
            rotate_seconds: number("rotateSeconds", 12.).clamp(2., 40.),
            voice_mix: number("voiceMix", judged_mix(&voice)).clamp(0., 1.),
            voice,
            reverb: number("reverb", 0.).clamp(0., 1.),
        }
    }

    /// As the file has them (Effects.read): a voice that is no longer one is dropped with its
    /// amount.
    fn read(body: &Value) -> Effects {
        let number = |key: &str, or: f32| body.get(key).and_then(Value::as_f64).map_or(or, |v| v as f32);
        let voice = body.get("voice").and_then(Value::as_str).filter(|v| VOICES.contains(v)).unwrap_or(OFF).to_owned();
        Effects {
            preamp_db: number("preampDb", 0.),
            width: number("width", 1.),
            balance: number("balance", 0.),
            swap: body.get("swap").and_then(Value::as_bool).unwrap_or(false),
            crossfeed: number("crossfeed", 0.),
            rotate: number("rotate", 0.),
            rotate_seconds: number("rotateSeconds", 12.),
            voice_mix: if voice == OFF { 1. } else { number("voiceMix", judged_mix(&voice)).clamp(0., 1.) },
            voice,
            reverb: number("reverb", 0.).clamp(0., 1.),
        }
    }

    pub fn json(&self) -> Value {
        json!({
            "preampDb": self.preamp_db, "width": self.width, "balance": self.balance, "swap": self.swap,
            "crossfeed": self.crossfeed, "rotate": self.rotate, "rotateSeconds": self.rotate_seconds,
            "voice": self.voice, "voiceMix": self.voice_mix, "reverb": self.reverb,
        })
    }

    /// What is kept at [path]; the defaults where there is nothing.
    pub fn load(path: &Path) -> Effects {
        std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).map_or_else(Effects::default, |body| Effects::read(&body))
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        crate::places::write_whole(path, &self.json().to_string())
    }
}

/// The ready-made stereo shapes, in the order the page offers them (player/effects.ts PRESETS):
/// each says only the stereo half, the voice left as it was.
pub const PRESETS: [&str; 6] = ["off", "mono", "wide", "headphones", "8d", "karaoke"];

/// What preset [id] sets the stereo half to, every field of it, from the blank one.
pub fn shape_of(id: &str, voice: &Effects) -> Effects {
    let blank = Effects { voice: voice.voice.clone(), voice_mix: voice.voice_mix, reverb: voice.reverb, ..Effects::default() };
    match id {
        "mono" => Effects { width: 0., ..blank },
        "wide" => Effects { width: 1.5, ..blank },
        "headphones" => Effects { crossfeed: 0.6, ..blank },
        "8d" => Effects { rotate: 0.9, rotate_seconds: 12., crossfeed: 0.4, ..blank },
        "karaoke" => Effects { width: 2., preamp_db: -3., ..blank },
        _ => blank,
    }
}

impl Effects {
    /// The stereo half: the fields a preset speaks for (SHAPE_KEYS).
    fn shape(&self) -> [f32; 7] {
        [self.preamp_db, self.width, self.balance, f32::from(u8::from(self.swap)), self.crossfeed, self.rotate, self.rotate_seconds]
    }

    /// Which preset the stereo half is on, the voice and the room aside; numbers compared with
    /// room to spare, as they come back from the player as single floats (shapePresetFor).
    pub fn shape_preset(&self) -> Option<&'static str> {
        PRESETS.into_iter().find(|id| self.shape().iter().zip(shape_of(id, self).shape()).all(|(a, b)| (a - b).abs() < 0.001))
    }

    /// Nothing on at all (isBlank).
    pub fn blank(&self) -> bool {
        self.shape_preset() == Some("off") && self.voice == OFF && (self.voice_mix - 1.).abs() < 0.001 && self.reverb.abs() < 0.001
    }
}

static CURRENT: Mutex<Option<Effects>> = Mutex::new(None);

/// Puts [effects] in force, from the player's next chunk on.
pub fn publish(effects: Effects) {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(effects);
}

/// What the player treats with now: nothing while a tape plays (Effects.settings).
pub fn settings() -> Effects {
    if super::equalizer::tape_is_playing() {
        return Effects::default();
    }
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// A room: Freeverb's eight combs and four all-passes per ear, the right ear's lines a little
/// longer, their lengths for 44.1 kHz scaled to the rate (Reverb.kt).
struct Reverb {
    combs: [Vec<Comb>; 2],
    passes: [Vec<AllPass>; 2],
}

const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const PASSES: [usize; 4] = [556, 441, 341, 225];
const SPREAD: usize = 23;
const FEEDBACK: f32 = 0.84 * 0.28 + 0.7;
const DAMP: f32 = 0.35;
const INPUT_GAIN: f32 = 0.015;

struct Comb {
    line: Vec<f32>,
    at: usize,
    kept: f32,
}

impl Comb {
    fn step(&mut self, input: f32) -> f32 {
        let output = self.line[self.at];
        self.kept = output * (1. - DAMP) + self.kept * DAMP;
        self.line[self.at] = input + self.kept * FEEDBACK;
        self.at = if self.at + 1 == self.line.len() { 0 } else { self.at + 1 };
        output
    }
}

struct AllPass {
    line: Vec<f32>,
    at: usize,
}

impl AllPass {
    fn step(&mut self, input: f32) -> f32 {
        let held = self.line[self.at];
        self.line[self.at] = input + held * 0.5;
        self.at = if self.at + 1 == self.line.len() { 0 } else { self.at + 1 };
        held - input
    }
}

impl Reverb {
    fn new(rate: u32) -> Reverb {
        let scale = rate as f32 / 44_100.;
        let length = |samples: usize| ((samples as f32 * scale) as usize).max(1);
        let combs = |spread| COMBS.iter().map(|n| Comb { line: vec![0.; length(n + spread)], at: 0, kept: 0. }).collect();
        let passes = |spread| PASSES.iter().map(|n| AllPass { line: vec![0.; length(n + spread)], at: 0 }).collect();
        Reverb { combs: [combs(0), combs(SPREAD)], passes: [passes(0), passes(SPREAD)] }
    }

    fn reset(&mut self) {
        for comb in self.combs.iter_mut().flatten() {
            comb.line.fill(0.);
            comb.kept = 0.;
        }
        for pass in self.passes.iter_mut().flatten() {
            pass.line.fill(0.);
        }
    }

    /// The room's sound for one frame, not the music it was fed.
    fn step(&mut self, left: f32, right: f32) -> [f32; 2] {
        let fed = (left + right) * INPUT_GAIN;
        let mut out = [0.; 2];
        for ear in 0..2 {
            let mut wet: f32 = self.combs[ear].iter_mut().map(|c| c.step(fed)).sum();
            for pass in &mut self.passes[ear] {
                wet = pass.step(wet);
            }
            out[ear] = wet;
        }
        out
    }
}

/// The voices' numbers, chosen by listening on the phone and not to be moved without it.
const ROBOT_CARRIER_HZ: f64 = 50.;
const VINTAGE_BITS: u32 = 5;
const VINTAGE_HOLD_HZ: u32 = 9_000;
const VINTAGE_CUT_HZ: f64 = 3_000.;
const SWIRL_SWEEP_HZ: f64 = 0.35;
const SWIRL_DEPTH_MS: f64 = 6.;
const CHIPMUNK_SEMITONES: f64 = 7.;
const SQUEAK_SEMITONES: f64 = 12.;

/// One channel's worth of every voice, built once for a stream: everything a voice remembers
/// carries over from one chunk to the next (VoiceChain).
struct VoiceChain {
    ring_phase: f64,
    ring_advance: f64,
    crush_levels: f32,
    crush_every: u32,
    crush_since: u32,
    crush_held: f32,
    top_cut: f32,
    top_held: f32,
    comb: Swirl,
    pitch: PitchUp,
    pitch_more: PitchUp,
}

impl VoiceChain {
    fn new(rate: u32) -> VoiceChain {
        let rate = rate.max(8_000);
        VoiceChain {
            ring_phase: 0.,
            ring_advance: ROBOT_CARRIER_HZ / f64::from(rate),
            crush_levels: (1u32 << (VINTAGE_BITS - 1)) as f32,
            crush_every: (rate / VINTAGE_HOLD_HZ).max(1),
            crush_since: 0,
            crush_held: 0.,
            top_cut: ((2. * PI * VINTAGE_CUT_HZ / f64::from(rate)) as f32).clamp(0.001, 0.95),
            top_held: 0.,
            comb: Swirl::new(rate),
            pitch: PitchUp::new(rate, CHIPMUNK_SEMITONES),
            pitch_more: PitchUp::new(rate, SQUEAK_SEMITONES),
        }
    }

    fn reset(&mut self) {
        let rate = self.comb.rate;
        *self = VoiceChain::new(rate);
    }

    fn step(&mut self, voice: &str, sample: f32, mix: f32) -> f32 {
        let wet = match voice {
            ROBOT => {
                // Ring modulation: every partial a pair either side of a low tone.
                self.ring_phase += self.ring_advance;
                if self.ring_phase >= 1. {
                    self.ring_phase -= 1.;
                }
                sample * (self.ring_phase * 2. * PI).sin() as f32
            }
            VINTAGE => {
                // Fewer bits and a coarser clock, and then the top the clock folded down taken off.
                if self.crush_since == 0 {
                    self.crush_held = (sample * self.crush_levels).round() / self.crush_levels;
                }
                self.crush_since += 1;
                if self.crush_since >= self.crush_every {
                    self.crush_since = 0;
                }
                self.top_held += (self.crush_held - self.top_held) * self.top_cut;
                self.top_held
            }
            SWIRL => self.comb.step(sample),
            CHIPMUNK => self.pitch.step(sample),
            SQUEAK => self.pitch_more.step(sample),
            _ => return sample,
        };
        sample * (1. - mix) + wet * mix
    }
}

/// The sound added to a delayed copy of itself, the delay moving (Comb in Voices.kt).
struct Swirl {
    rate: u32,
    longest: usize,
    line: Vec<f32>,
    advance: f64,
    at: usize,
    phase: f64,
}

impl Swirl {
    fn new(rate: u32) -> Swirl {
        let longest = ((f64::from(rate) * SWIRL_DEPTH_MS / 1000.) as usize).max(2);
        Swirl { rate, longest, line: vec![0.; longest + 2], advance: SWIRL_SWEEP_HZ / f64::from(rate), at: 0, phase: 0. }
    }

    fn step(&mut self, sample: f32) -> f32 {
        self.phase += self.advance;
        if self.phase >= 1. {
            self.phase -= 1.;
        }
        let wanted = (self.longest as f64 * 0.5) * (1. + (self.phase * 2. * PI).sin());
        let back = (wanted as usize).min(self.longest);
        let fraction = (wanted - back as f64) as f32;
        let size = self.line.len();
        let first = self.line[(self.at + size - back) % size];
        let second = self.line[(self.at + 2 * size - back - 1) % size];
        let delayed = first * (1. - fraction) + second * fraction;
        self.line[self.at] = sample + delayed * 0.5;
        self.at = (self.at + 1) % size;
        (sample + delayed) * 0.5
    }
}

/// Everything moved up in pitch and nothing in time: two readers through a delay line faster
/// than it is written, half a window apart and faded between (PitchUp).
struct PitchUp {
    advance: f64,
    line: Vec<f32>,
    write: usize,
    read: f64,
}

impl PitchUp {
    fn new(rate: u32, semitones: f64) -> PitchUp {
        let window = ((f64::from(rate) * 0.045) as usize).max(64);
        PitchUp { advance: 2f64.powf(semitones / 12.), line: vec![0.; window * 2], write: 0, read: 0. }
    }

    fn tap(&self, at: f64) -> f32 {
        let size = self.line.len();
        let whole = at as usize % size;
        let next = (whole + 1) % size;
        let fraction = (at - at.trunc()) as f32;
        self.line[whole] * (1. - fraction) + self.line[next] * fraction
    }

    fn step(&mut self, sample: f32) -> f32 {
        let size = self.line.len();
        self.line[self.write] = sample;
        self.write = (self.write + 1) % size;
        self.read += self.advance;
        if self.read >= size as f64 {
            self.read -= size as f64;
        }
        let gap = ((self.write as f64 - self.read + size as f64) % size as f64) / size as f64;
        let fade = (gap * PI).sin() as f32;
        let other = (self.read + size as f64 / 2.) % size as f64;
        self.tap(self.read) * fade + self.tap(other) * (1. - fade)
    }
}

/// When the player began, the clock the rotation is read off: a frame count would restart with
/// every seek and the image would lurch.
fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// Every effect in one pass over the chunk, as the phone's EffectsProcessor does.
pub struct EffectsStage {
    rate: u32,
    cross_left: Vec<f32>,
    cross_right: Vec<f32>,
    cross_at: usize,
    ducked: [f32; 2],
    voices: [VoiceChain; 2],
    voice_now: String,
    room: Reverb,
    room_on: bool,
}

impl EffectsStage {
    pub fn new(rate: u32) -> EffectsStage {
        // A head is about two thirds of a millisecond across.
        let delay = ((rate as f32 * 0.00027) as usize).max(1);
        EffectsStage {
            rate,
            cross_left: vec![0.; delay],
            cross_right: vec![0.; delay],
            cross_at: 0,
            ducked: [0.; 2],
            voices: [VoiceChain::new(rate), VoiceChain::new(rate)],
            voice_now: OFF.into(),
            room: Reverb::new(rate),
            room_on: false,
        }
    }

    /// The next sample follows nothing: every line emptied.
    pub fn flush(&mut self) {
        *self = EffectsStage::new(self.rate);
    }

    /// [frames], two channels side by side, through [settings].
    pub fn process(&mut self, frames: &mut [f32], settings: &Effects) {
        if settings.voice != self.voice_now {
            self.voice_now.clone_from(&settings.voice);
            for chain in &mut self.voices {
                chain.reset();
            }
        }
        if (settings.reverb > 0.) != self.room_on {
            self.room_on = settings.reverb > 0.;
            self.room.reset();
        }
        if settings.idle() {
            return;
        }
        let gain = if settings.preamp_db == 0. { 1. } else { 10f32.powf(settings.preamp_db / 20.) };
        let rate = self.rate as f32;
        let turn = if settings.rotate > 0. {
            let period = f64::from(settings.rotate_seconds.max(1.));
            (epoch().elapsed().as_secs_f64() % period) / period
        } else {
            0.
        };
        let swing_step = if settings.rotate > 0. { 1. / f64::from(settings.rotate_seconds * rate) } else { 0. };
        let mut swing = turn;
        let wet = settings.reverb * 3.;
        let dry = 1. - settings.reverb * 0.35;
        // Only ever one side turned down: the other turned up is the same move with clipping.
        let (left_gain, right_gain) = match settings.balance {
            b if b > 0. => (1. - b, 1.),
            b if b < 0. => (1., 1. + b),
            _ => (1., 1.),
        };
        let voiced = settings.voice != OFF;
        for frame in frames.chunks_exact_mut(2) {
            let (mut left, mut right) = (frame[0], frame[1]);
            if voiced {
                left = self.voices[0].step(&settings.voice, left, settings.voice_mix);
                right = self.voices[1].step(&settings.voice, right, settings.voice_mix);
            }
            if settings.swap {
                std::mem::swap(&mut left, &mut right);
            }
            if settings.width != 1. {
                let mid = (left + right) * 0.5;
                let side = (left - right) * 0.5 * settings.width;
                left = mid + side;
                right = mid - side;
            }
            if settings.crossfeed > 0. {
                let level = settings.crossfeed * 0.5;
                let from_right = self.cross_right[self.cross_at];
                let from_left = self.cross_left[self.cross_at];
                self.cross_left[self.cross_at] = left;
                self.cross_right[self.cross_at] = right;
                self.cross_at = (self.cross_at + 1) % self.cross_left.len();
                self.ducked[1] += (from_right - self.ducked[1]) * 0.35;
                self.ducked[0] += (from_left - self.ducked[0]) * 0.35;
                let even_out = 1. / (1. + level);
                left = (left + self.ducked[1] * level) * even_out;
                right = (right + self.ducked[0] * level) * even_out;
            }
            if settings.rotate > 0. {
                // Equal power, so the sound does not sag as it passes the middle.
                let pan = (swing * 2. * PI).sin() * f64::from(settings.rotate);
                let angle = (PI / 4.) * (1. + pan);
                left *= angle.cos() as f32 * 1.414;
                right *= angle.sin() as f32 * 1.414;
                swing += swing_step;
            }
            if wet > 0. {
                let heard = self.room.step(left, right);
                left = left * dry + heard[0] * wet;
                right = right * dry + heard[1] * wet;
            }
            // Held at full scale, as the phone's sixteen bits are.
            frame[0] = (left * gain * left_gain).clamp(-1., 1.);
            frame[1] = (right * gain * right_gain).clamp(-1., 1.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(frames: usize) -> Vec<f32> {
        let mut seed = 12345u32;
        (0..frames * 2)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.5
            })
            .collect()
    }

    /// Nothing on is the samples untouched; mono makes the ears the same; the swap swaps them;
    /// balance to the right turns only the left down.
    #[test]
    fn the_stereo_image() {
        let source = noise(4_800);
        let mut stage = EffectsStage::new(48_000);
        let mut same = source.clone();
        stage.process(&mut same, &Effects::default());
        assert_eq!(same, source);

        let mut mono = source.clone();
        stage.process(&mut mono, &Effects { width: 0., ..Effects::default() });
        assert!(mono.chunks_exact(2).all(|f| f[0] == f[1]));

        let mut swapped = source.clone();
        stage.process(&mut swapped, &Effects { swap: true, ..Effects::default() });
        assert!(swapped.chunks_exact(2).zip(source.chunks_exact(2)).all(|(a, b)| a[0] == b[1] && a[1] == b[0]));

        let mut leaning = source.clone();
        stage.process(&mut leaning, &Effects { balance: 0.5, ..Effects::default() });
        assert!(leaning.chunks_exact(2).zip(source.chunks_exact(2)).all(|(a, b)| a[1] == b[1] && (a[0] - b[0] * 0.5).abs() < 1e-7));
    }

    /// Every voice and the room stay bounded and carry on over chunk boundaries as if there
    /// were none: rendered in pieces, the same as rendered whole.
    #[test]
    fn treatments_run_through_the_joins() {
        let source = noise(48_000);
        for voice in VOICES {
            let settings = Effects { voice: voice.into(), voice_mix: judged_mix(voice), reverb: 0.4, crossfeed: 0.5, ..Effects::default() };
            let mut whole = source.clone();
            EffectsStage::new(48_000).process(&mut whole, &settings);
            let mut pieces = source.clone();
            let mut stage = EffectsStage::new(48_000);
            for chunk in pieces.chunks_mut(2 * 1_000) {
                stage.process(chunk, &settings);
            }
            assert_eq!(whole, pieces, "{voice}");
            assert!(whole.iter().all(|s| s.is_finite() && s.abs() <= 1.));
        }
    }

    /// The settings read as the phone's fromMap holds them, and come back as written.
    #[test]
    fn reads_what_the_phone_sends() {
        let read = Effects::of(&json!({ "preampDb": 20, "width": -1, "voice": "vocoder", "rotateSeconds": 1, "reverb": 2 }));
        assert_eq!(read, Effects { preamp_db: 6., width: 0., rotate_seconds: 2., reverb: 1., ..Effects::default() });
        let robot = Effects::of(&json!({ "voice": "robot" }));
        assert_eq!(robot.voice_mix, 0.85);
        assert_eq!(Effects::read(&robot.json()), robot);
    }
}

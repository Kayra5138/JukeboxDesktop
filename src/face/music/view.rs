//! What is shown of what is heard from one frame to the next, as the phone's SpectrumView.kt
//! works it out at every frame (its `settle`, `toward`, `breathe`, `listen`, `closed`, `swung`
//! and the rest of `doFrame`), ported line for line and held to the phone's own code
//! (data/spectrum.json `outputs.view`).

use crate::audio::spectrum::{BANDS, Heard, WAVE};

pub const PRESENCE_IN_S: f32 = 0.45;
pub const PRESENCE_OUT_S: f32 = 0.6;
pub const RISE: f32 = 50.;
pub const FALL: f32 = 1.4;
pub const LINE_FOLLOW: f32 = 60.;
/// Sixty a second at most, on a screen that would ask for more: what moves looks no different.
pub const MIN_FRAME_NS: i64 = 14_000_000;
/// How much a line of the sound is made larger: music is seldom near full scale.
pub const SCOPE_GAIN: f32 = 1.7;
/// How many points either side of where a round line meets itself are smoothed.
pub const SEAM: usize = 6;
/// How much larger it is at the top of a breath, and its glow besides.
pub const GROW: f32 = 0.05;
pub const GLOW_GROW: f32 = 0.06;
/// How long the low end is averaged over, how much a rise over it counts, how much of the low
/// end counts anyway, and how quickly a breath comes and goes out.
pub const BREATH_BASE_S: f32 = 2.;
pub const BREATH_GAIN: f32 = 3.2;
pub const BREATH_FLOOR: f32 = 0.35;
pub const BREATH_RISE: f32 = 14.;
pub const BREATH_FALL_S: f32 = 0.35;
/// How much larger a jump on the beat makes it, and how quickly it settles back, in seconds.
pub const PUNCH_GROW: f32 = 0.06;
pub const PUNCH_FALL: f32 = 0.12;
/// The glow's blur, and a ring's line, in points (the phone's dp).
pub const GLOW_DP: f32 = 11.;
pub const RING_LINE_DP: f32 = 2.5;
pub const BASS_BANDS: usize = 7;
pub const BEAT_OVER: f32 = 0.09;
pub const BEAT_LEAST: f32 = 0.3;
pub const BEAT_GAP_NS: i64 = 260_000_000;
pub const MOST_RINGS: usize = 6;
pub const RING_NS: i64 = 650_000_000;
/// As far as Spectrum.tsx's EDGE_ROOM: the room the player leaves for the rings.
pub const RING_REACH_DP: f32 = 22.;

/// Kotlin's `exp` and `tanh` of a Float: the double's, made a float again.
fn exp(x: f32) -> f32 {
    f64::from(x).exp() as f32
}

/// Slow at either end, as a fade is: smoothstep.
pub fn eased(share: f32) -> f32 {
    share * share * (3. - 2. * share)
}

/// How far a sample of the line swings, a share of its room either way: made larger, as music
/// is seldom near full scale, and coming up to the edge of its room ever more slowly rather than
/// stopping hard against it.
pub fn swung(sample: f32) -> f32 {
    f64::from(sample * SCOPE_GAIN).tanh() as f32
}

/// What is shown, a step toward what is heard: up at once, nearly, and down slowly, as a
/// meter's needle falls.
pub fn toward(now: f32, target: f32, seconds: f32) -> f32 {
    if target > now { now + (target - now) * (seconds * RISE).min(1.) } else { target.max(now - FALL * seconds) }
}

/// What the view remembers from one frame to the next.
#[derive(Clone)]
pub struct Shown {
    pub shown: [f32; BANDS],
    pub loud: f32,
    pub line: [f32; WAVE],
    pub breath: f32,
    breath_base: f32,
    bass_average: f32,
    last_beat_ns: i64,
    /// When each ring went out, the oldest first.
    pub rings: Vec<i64>,
    /// How far into a jump on the beat it is: one at the beat, falling to nought.
    pub punched: f32,
    /// How much of the spectrogram is there, nought to one: brought up as the music starts and
    /// let go of as it stops.
    pub presence: f32,
}

impl Default for Shown {
    fn default() -> Shown {
        Shown {
            shown: [0.; BANDS],
            loud: 0.,
            line: [0.; WAVE],
            breath: 0.,
            breath_base: 0.,
            bass_average: 0.,
            last_beat_ns: 0,
            rings: Vec::new(),
            punched: 0.,
            presence: 0.,
        }
    }
}

impl Shown {
    /// What is shown, a step toward what is heard (settle).
    pub fn settle(&mut self, heard: &Heard, seconds: f32) {
        for (shown, heard) in self.shown.iter_mut().zip(&heard.bands) {
            *shown = toward(*shown, *heard, seconds);
            if *shown < 0.004 {
                *shown = 0.;
            }
        }
        self.loud = toward(self.loud, heard.level, seconds);
        if self.loud < 0.004 {
            self.loud = 0.;
        }
        let follow = (seconds * LINE_FOLLOW).min(1.);
        for (line, wave) in self.line.iter_mut().zip(&heard.wave) {
            *line += (wave - *line) * follow;
        }
        // Nothing heard, no line: left almost flat, it stayed over the cover when the music stopped.
        if self.loud == 0. {
            self.line = [0.; WAVE];
        }
    }

    fn bass(heard: &Heard) -> f32 {
        heard.bands[..BASS_BANDS].iter().sum::<f32>() / BASS_BANDS as f32
    }

    /// How far into a breath it is: how far the low end has come up over how it has been going
    /// these last two seconds, in on a beat and out again slowly (breathe).
    pub fn breathe(&mut self, heard: &Heard, seconds: f32) {
        let bass = Shown::bass(heard);
        self.breath_base += (bass - self.breath_base) * (seconds / BREATH_BASE_S).min(1.);
        let drive = if heard.level <= 0. { 0. } else { ((bass - self.breath_base) * BREATH_GAIN + BREATH_FLOOR * bass).clamp(0., 1.) };
        self.breath = if drive > self.breath {
            self.breath + (drive - self.breath) * (seconds * BREATH_RISE).min(1.)
        } else {
            drive.max(self.breath * exp(-seconds / BREATH_FALL_S))
        };
        if self.breath < 0.004 {
            self.breath = 0.;
        }
    }

    /// A beat: the low end come up well over how it has been going; a ring goes out for it
    /// where they are [ringing]. How hard it was, from a little over nought to one; nought for
    /// none (listen).
    pub fn listen(&mut self, heard: &Heard, now_ns: i64, ringing: bool) -> f32 {
        let bass = Shown::bass(heard);
        let beat = bass > self.bass_average + BEAT_OVER && bass > BEAT_LEAST && now_ns - self.last_beat_ns > BEAT_GAP_NS;
        let over = bass - self.bass_average;
        self.bass_average += (bass - self.bass_average) * 0.12;
        if !beat {
            return 0.;
        }
        self.last_beat_ns = now_ns;
        if ringing {
            if self.rings.len() == MOST_RINGS {
                self.rings.remove(0);
            }
            self.rings.push(now_ns);
        }
        (over / 0.35).clamp(0.25, 1.)
    }

    /// A jump on [beat], settling back (doFrame's `punch`).
    pub fn punch(&mut self, beat: f32, seconds: f32) {
        if beat > 0. {
            self.punched = 0.5 + beat * 0.5;
        }
        self.punched = if self.punched < 0.01 { 0. } else { self.punched * exp(-seconds / PUNCH_FALL) };
    }

    /// The spectrogram brought up while [watching], let go of otherwise (doFrame's `spectrogram`).
    pub fn present(&mut self, watching: bool, seconds: f32) {
        self.presence = if watching { (self.presence + seconds / PRESENCE_IN_S).min(1.) } else { (self.presence - seconds / PRESENCE_OUT_S).max(0.) };
    }

    /// Rings that have gone as far as they go, gone.
    pub fn let_rings_go(&mut self, now_ns: i64) {
        self.rings.retain(|went| now_ns - went < RING_NS);
    }

    /// Anything of it still to be seen, besides what the waterfall, the sparks and the clouds keep.
    pub fn showing(&self) -> bool {
        self.loud > 0. || self.breath > 0. || !self.rings.is_empty() || self.punched > 0. || self.shown.iter().any(|band| *band > 0.)
    }

    /// The line made to close on itself round the label (closed): a piece of sound does not end
    /// where it began, and the two ends met in a step; the difference is taken off a little at a
    /// time all the way round, and the few points either side of where they meet are smoothed.
    pub fn closed(&self) -> [f32; WAVE] {
        let count = WAVE;
        let line = &self.line;
        let mut closed = [0f32; WAVE];
        let apart = line[count - 1] - line[0];
        for point in 0..count {
            closed[point] = line[point] - apart * point as f32 / count as f32;
        }
        let mut seam = [0f32; SEAM * 2];
        for (step, value) in seam.iter_mut().enumerate() {
            *value = closed[(count - SEAM + step) % count];
        }
        for step in 0..SEAM * 2 {
            let mut sum = 0f32;
            for near in -2i32..=2 {
                sum += seam[(step as i32 + near).clamp(0, SEAM as i32 * 2 - 1) as usize];
            }
            // Fully smoothed at the seam, less so further from it.
            let weight = 1. - (step as f32 - SEAM as f32 + 0.5).abs() / SEAM as f32;
            closed[(count - SEAM + step) % count] = seam[step] + (sum / 5. - seam[step]) * weight;
        }
        closed
    }
}

/// The tops of the sound, against the rest: how much of [bands] is in their upper third
/// (SpectrumExtras.kt's brightOf).
pub fn bright_of(bands: &[f32]) -> f32 {
    let from = bands.len() * 2 / 3;
    let top: f32 = bands[from..].iter().sum();
    (top / (bands.len() - from) as f32).sqrt()
}

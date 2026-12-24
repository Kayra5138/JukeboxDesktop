//! The shape of every fade the player makes, and the fader that a pause, a seek or a pressed
//! button fades the whole sound with: the phone's FadeCurve.kt and FadeGainProvider.kt.

use std::f64::consts::FRAC_PI_2;
use std::sync::atomic::{AtomicU64, Ordering};

/// The gain at [index] of [length] frames into a fade, rising from silence or falling to it: the
/// phone's FadeCurve. An S, slow at both ends and quick in the middle (the fades
/// came in and went out too hard), the time along the fade eased by smoothstep first; equal
/// power then walks the quarter circle along that, so that the two sides of a crossfade always
/// add up to the same loudness, and linear is the same S in amplitude.
pub fn fade_gain(rising: bool, equal_power: bool, index: u64, length: u64) -> f32 {
    if length == 0 {
        return if rising { 1. } else { 0. };
    }
    let t = (index as f64 / length as f64).clamp(0., 1.);
    let eased = t * t * (3. - 2. * t);
    let along = if rising { eased } else { 1. - eased };
    if equal_power { (along * FRAC_PI_2).sin() as f32 } else { along as f32 }
}

/// What the fader does: nothing, a rise from silence, a fall to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Unity = 0,
    In = 1,
    Out = 2,
}

/// A fade asked for: its shape, its length in the card's frames, its curve, and whether it
/// takes over from the level the last fade had come to (a pause called off while it was still
/// fading out, which on the phone began again from silence, a drop heard as a click).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FadePlan {
    pub shape: Shape,
    pub frames: u32,
    pub equal_power: bool,
    pub from_level: bool,
}

impl FadePlan {
    pub const UNITY: FadePlan = FadePlan { shape: Shape::Unity, frames: 0, equal_power: true, from_level: false };

    /// A fade of [ms] at [rate], or none for nought.
    pub fn of(shape: Shape, ms: u64, rate: u32, equal_power: bool) -> FadePlan {
        if ms == 0 {
            return FadePlan::UNITY;
        }
        // At least a frame, as the phone's `samples`.
        let frames = (ms * u64::from(rate) / 1000).clamp(1, u64::from(u32::MAX)) as u32;
        FadePlan { shape, frames, equal_power, from_level: false }
    }
}

/// The plan handed from the player's thread to the sound card's in one word, so that a half
/// written plan can never be read (the phone's volatile plan): its generation, so that the
/// same plan asked again starts again, and the plan.
pub struct SharedFade(AtomicU64);

impl SharedFade {
    pub fn new() -> SharedFade {
        SharedFade(AtomicU64::new(pack(0, FadePlan::UNITY)))
    }

    /// Asks for [plan], from the next frame the card plays.
    pub fn set(&self, plan: FadePlan) {
        let generation = (self.0.load(Ordering::Acquire) >> 36).wrapping_add(1);
        self.0.store(pack(generation, plan), Ordering::Release);
    }

    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }
}

fn pack(generation: u64, plan: FadePlan) -> u64 {
    (generation << 36)
        | (u64::from(plan.from_level) << 35)
        | (u64::from(plan.equal_power) << 34)
        | ((plan.shape as u64) << 32)
        | u64::from(plan.frames)
}

fn unpack(word: u64) -> (u64, FadePlan) {
    let shape = match (word >> 32) & 3 {
        1 => Shape::In,
        2 => Shape::Out,
        _ => Shape::Unity,
    };
    let plan = FadePlan {
        shape,
        frames: word as u32,
        equal_power: (word >> 34) & 1 == 1,
        from_level: (word >> 35) & 1 == 1,
    };
    (word >> 36, plan)
}

/// The fader on the sound card's thread: the phone's FadeGainProvider. A new plan is anchored
/// at the first frame played after it was asked for, counted in frames of music played rather
/// than in time, so that a fade asked for while the ring was being emptied for a seek begins
/// with the first frame of the new place, not in the silence before it.
pub struct Fader {
    generation: u64,
    plan: FadePlan,
    /// Frames into the plan.
    index: u64,
    /// The gain of the last frame.
    level: f32,
}

impl Default for Fader {
    fn default() -> Fader {
        Fader { generation: 0, plan: FadePlan::UNITY, index: 0, level: 1. }
    }
}

impl Fader {
    /// Takes up the plan in [word] when it is a new one.
    pub fn take(&mut self, word: u64) {
        let (generation, plan) = unpack(word);
        if generation == self.generation {
            return;
        }
        self.generation = generation;
        self.plan = plan;
        self.index = if plan.from_level && plan.shape != Shape::Unity {
            along_to(plan, self.level)
        } else {
            0
        };
    }

    /// The gain of the next frame of music played.
    pub fn next_gain(&mut self) -> f32 {
        let plan = self.plan;
        let length = u64::from(plan.frames);
        self.level = match plan.shape {
            Shape::Unity => 1.,
            Shape::In if self.index >= length => 1.,
            Shape::Out if self.index >= length => 0.,
            shape => fade_gain(shape == Shape::In, plan.equal_power, self.index, length),
        };
        self.index = self.index.saturating_add(1);
        self.level
    }

    /// A fall to silence still under way: a pause plays it out before it is silent.
    pub fn falling(&self) -> bool {
        self.plan.shape == Shape::Out && self.index < u64::from(self.plan.frames)
    }
}

/// How far into [plan]'s curve it reaches [level]: the curve only ever climbs (or falls), so
/// halving finds it.
fn along_to(plan: FadePlan, level: f32) -> u64 {
    let rising = plan.shape == Shape::In;
    let length = u64::from(plan.frames);
    let (mut low, mut high) = (0u64, length);
    while low < high {
        let middle = (low + high) / 2;
        let gain = fade_gain(rising, plan.equal_power, middle, length);
        let short = if rising { gain < level } else { gain > level };
        if short {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The curve is the phone's: smoothstep, then the quarter circle; its ends are silence and
    /// full, its middle half way along, and the two sides of an equal power fade always add up
    /// to one in power.
    #[test]
    fn the_curve_is_the_phones() {
        assert_eq!(fade_gain(true, true, 0, 100), 0.);
        assert_eq!(fade_gain(true, true, 100, 100), 1.);
        assert_eq!(fade_gain(false, true, 0, 100), 1.);
        assert_eq!(fade_gain(false, false, 100, 100), 0.);
        assert!((fade_gain(true, false, 50, 100) - 0.5).abs() < 1e-6);
        assert!((fade_gain(true, true, 50, 100) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        // Smoothstep at a quarter: 0.15625.
        assert!((fade_gain(true, false, 25, 100) - 0.15625).abs() < 1e-6);
        for index in 0..=1000 {
            let a = fade_gain(false, true, index, 1000);
            let b = fade_gain(true, true, index, 1000);
            assert!((a * a + b * b - 1.).abs() < 1e-5, "at {index}: {a} and {b}");
        }
        assert_eq!(fade_gain(true, true, 3, 0), 1.);
        assert_eq!(fade_gain(false, true, 3, 0), 0.);
    }

    /// A fade played through the fader is the curve, frame for frame, and stays at its end.
    #[test]
    fn a_fade_is_the_curve() {
        let shared = SharedFade::new();
        let mut fader = Fader::default();
        fader.take(shared.get());
        assert_eq!(fader.next_gain(), 1.);
        let plan = FadePlan::of(Shape::Out, 10, 48_000, true);
        assert_eq!(plan.frames, 480);
        shared.set(plan);
        fader.take(shared.get());
        for index in 0..480 {
            assert!(fader.falling());
            assert_eq!(fader.next_gain(), fade_gain(false, true, index, 480));
        }
        assert!(!fader.falling());
        assert_eq!(fader.next_gain(), 0.);
        // Taking the same plan again changes nothing; asking for it again starts it again.
        fader.take(shared.get());
        assert_eq!(fader.next_gain(), 0.);
        shared.set(plan);
        fader.take(shared.get());
        assert_eq!(fader.next_gain(), 1.);
    }

    /// A pause called off half way down rises again from where it had come to, not from silence.
    #[test]
    fn a_rise_takes_over_from_the_level() {
        let shared = SharedFade::new();
        let mut fader = Fader::default();
        shared.set(FadePlan::of(Shape::Out, 100, 1000, true));
        fader.take(shared.get());
        let mut level = 1.;
        for _ in 0..30 {
            level = fader.next_gain();
        }
        shared.set(FadePlan { from_level: true, ..FadePlan::of(Shape::In, 100, 1000, true) });
        fader.take(shared.get());
        let first = fader.next_gain();
        assert!((first - level).abs() < 0.03, "{first} after {level}");
        let mut last = first;
        for _ in 0..100 {
            let gain = fader.next_gain();
            assert!(gain >= last);
            last = gain;
        }
        assert_eq!(last, 1.);
    }
}

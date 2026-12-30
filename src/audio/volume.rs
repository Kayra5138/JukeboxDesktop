//! How loud the app plays, set by pulling the bar of what is playing sideways or turning the
//! wheel over it where Settings › Mini player says the pull is for the volume. On the phone that
//! pull sets Android's volume for music, in its steps; a desktop's own volume is the system's
//! to set, so here it is the app's own, as a desktop player has one, in steps of its own:
//! twenty, a wheel's notch each, a twentieth of the way. Heard through the cube of the share,
//! as PulseAudio maps its volume to the sound (pa_sw_volume_to_linear), so that each step
//! sounds as much as the last rather than all the change being at the bottom. Kept beside the
//! database in a file of its own (the phone has nothing to share it with), and read by the
//! sound card's thread once a buffer.

use std::sync::atomic::{AtomicU32, Ordering};

/// How many steps there are above silence.
pub const STEPS: u32 = 20;

/// The step it is at, all of them until one is chosen.
static STEP: AtomicU32 = AtomicU32::new(STEPS);

fn file() -> std::path::PathBuf {
    crate::places::database().with_file_name("volume.json")
}

/// The step it was left at, read once as the app starts.
pub fn load() {
    let kept = std::fs::read_to_string(file()).ok().and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok());
    if let Some(step) = kept.and_then(|kept| kept["step"].as_u64()) {
        STEP.store((step as u32).min(STEPS), Ordering::Release);
    }
}

pub fn step() -> u32 {
    STEP.load(Ordering::Acquire)
}

/// Set to [step] (of [STEPS]), heard at once and kept.
pub fn set(step: u32) {
    let step = step.min(STEPS);
    if STEP.swap(step, Ordering::AcqRel) != step {
        let _ = crate::places::write_whole(&file(), &serde_json::json!({ "step": step }).to_string());
    }
}

/// What the sound is multiplied by at [step].
pub fn gain_at(step: u32) -> f32 {
    (step.min(STEPS) as f32 / STEPS as f32).powi(3)
}

/// What the sound is multiplied by now.
pub fn gain() -> f32 {
    gain_at(step())
}

/// Silent from here on, and not kept: for a test on the real sound card.
#[cfg(test)]
pub fn silence_for_tests() {
    STEP.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Silent at the bottom, whole at the top, each step louder than the one under it.
    #[test]
    fn every_step_is_louder() {
        assert_eq!(gain_at(0), 0.);
        assert_eq!(gain_at(STEPS), 1.);
        assert_eq!(gain_at(STEPS + 5), 1.);
        assert!((1..=STEPS).all(|step| gain_at(step) > gain_at(step - 1)));
    }
}

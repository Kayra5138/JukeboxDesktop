//! The long way down at the end of a sleep timer, the phone's WindDown.kt: not a fade like the
//! others, which each replace the last, but a ceiling the sound is multiplied by, counted on the
//! clock, so that half a minute of getting quieter survives a song ending inside it, a
//! crossfade, a seek. Set from the window's thread, read by the sound card's once a buffer: a
//! thousand small steps rather than a slope, which at this length nobody hears.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

/// The clock both sides count on: milliseconds since the app began.
static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn now_ms() -> u64 {
    BEGAN.elapsed().as_millis() as u64
}

/// How long the silence at the bottom is believed (ABANDONED_AFTER_MS): a ramp nobody paused
/// the music at the end of would otherwise be a player that plays and cannot be heard.
pub const ABANDONED_AFTER_MS: u64 = 5_000;

/// How loud the ramp from [from] to [to] leaves things at [now] (windDownGain): a straight line,
/// which is barely noticed for the first half and gone by the end.
pub fn wind_down_gain(from: u64, to: u64, now: u64) -> f32 {
    if now <= from || now >= to + ABANDONED_AFTER_MS {
        1.
    } else if now >= to {
        0.
    } else {
        (to - now) as f32 / (to - from) as f32
    }
}

/// The ramp, shared between the window's thread and the sound card's: where it begins and where
/// it is silent, on [now_ms]'s clock; none while both are nought.
#[derive(Default)]
pub struct WindDown {
    from: AtomicU64,
    to: AtomicU64,
}

impl WindDown {
    pub fn new() -> Arc<WindDown> {
        Arc::new(WindDown::default())
    }

    /// Full volume until [from], silence from [to] (over): may be booked long before it begins.
    pub fn over(&self, from: u64, to: u64) {
        if to > from {
            // The end first, so that the card never reads a start with an old end.
            self.to.store(to, Ordering::Release);
            self.from.store(from, Ordering::Release);
        } else {
            self.clear();
        }
    }

    pub fn clear(&self) {
        self.from.store(0, Ordering::Release);
        self.to.store(0, Ordering::Release);
    }

    pub fn gain(&self) -> f32 {
        let (from, to) = (self.from.load(Ordering::Acquire), self.to.load(Ordering::Acquire));
        if to == 0 { 1. } else { wind_down_gain(from, to, now_ms()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's line down, and the silence let go of after five seconds.
    #[test]
    fn winds_down_as_the_phone_does() {
        assert_eq!(wind_down_gain(1_000, 2_000, 500), 1.);
        assert_eq!(wind_down_gain(1_000, 2_000, 1_000), 1.);
        assert_eq!(wind_down_gain(1_000, 2_000, 1_250), 0.75);
        assert_eq!(wind_down_gain(1_000, 2_000, 2_000), 0.);
        assert_eq!(wind_down_gain(1_000, 2_000, 6_999), 0.);
        assert_eq!(wind_down_gain(1_000, 2_000, 7_000), 1.);
        let ramp = WindDown::default();
        assert_eq!(ramp.gain(), 1.);
        let began = now_ms();
        while now_ms() == began {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        ramp.over(0, now_ms() + 60_000);
        assert!(ramp.gain() < 1.);
        ramp.clear();
        assert_eq!(ramp.gain(), 1.);
    }
}

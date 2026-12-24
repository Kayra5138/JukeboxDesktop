//! How the queue goes on, as the phone's does: the player's shuffle (shuffle.rs) and what a
//! click on a song plays (tap.rs); when the end of the queue is seen to (plan.rs) and with
//! which songs of the library (similar.rs); the sleep timer (sleep.rs); and the pages of
//! Settings that choose them, What plays next and Mini player (crates/app, next/pages.rs). The repeat and where
//! the buttons go under it are the queue's own (queue.rs); `playing` does what all of it says.

pub mod fresh;
pub mod kept;
pub mod plan;
pub mod shuffle;
pub mod similar;
pub mod sleep;
pub mod tap;
pub mod words;

/// The phone's keys for these, in the shared database (SETTINGS in its db/index.ts).
pub const REPEAT: &str = "player:repeat";
pub const SLEEP_TIMER: &str = "player:sleepTimer";
pub const AUTOPLAY: &str = "player:autoplay";
pub const AUTOPLAY_SIZES: &str = "player:autoplay:sizes";
pub const ON_TAP: &str = "player:onTap";
pub const ON_TAP_EVERYWHERE: &str = "player:onTapEverywhere";
pub const ON_TAP_SIMILAR: &str = "player:onTap:similar";
pub const MINI_PROGRESS: &str = "mini:progress";
pub const MINI_LINE: &str = "mini:line";
pub const MINI_COVER: &str = "mini:cover";
pub const MINI_BUTTONS: &str = "mini:buttons";
pub const MINI_BUTTON_ORDER: &str = "mini:buttonOrder";

#[cfg(test)]
pub mod tests {
    /// What the phone worked out for these (scripts/export-phone.mjs).
    pub fn data() -> serde_json::Value {
        serde_json::from_str(include_str!("../../data/next.json")).expect("data/next.json reads")
    }

    /// The coin the phone's answers were tossed with: MINSTD from [seed], as export-phone.mjs's
    /// `minstd`, exact in a double as it is in JavaScript.
    pub fn minstd(seed: u64) -> impl FnMut() -> f64 {
        let mut state = seed;
        move || {
            state = (state * 48271) % 2_147_483_647;
            state as f64 / 2_147_483_647.
        }
    }
}

//! The bar of what is playing pulled sideways, as the phone's is swiped ("bring
//! what is done on the phone by swiping the mini player to the computer too"): pressed on its
//! song and dragged along, it is the phone's strip of songs (strip.rs, TrackStrip.tsx), the
//! song before or after uncovered as it goes and gone to past a share of the strip or at a
//! flick, settling on React Native's spring (spring.rs); or it goes through the song or sets
//! the volume as the phone's pull does (pull.rs, useBarSwipe.ts and barPull.ts), as Settings ›
//! Mini player chooses under the phone's key. The window's side, the pointer and the bar, is
//! crates/app's mini/bar.rs. A click is still the phone's tap and opens the player; the bar's buttons are its own.

pub mod pull;
pub mod spring;
pub mod strip;

/// The phone's key for what pulling the bar sideways does (SETTINGS.miniSwipe).
pub const MINI_SWIPE: &str = "mini:swipe";

/// What pulling the bar sideways does (MINI_SWIPES): nothing, the song before or after, through
/// the song, or the volume.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Swipe {
    Nothing,
    Track,
    Seek,
    Volume,
}

/// The desktop's own default (the phone's is another song: MINI_SWIPES' `track`).
pub const DEFAULT_SWIPE: Swipe = Swipe::Seek;

/// The choices in the phone's order, as its page lists them.
pub const SWIPES: [Swipe; 4] = [Swipe::Nothing, Swipe::Track, Swipe::Seek, Swipe::Volume];

impl Swipe {
    pub fn key(self) -> &'static str {
        match self {
            Swipe::Nothing => "none",
            Swipe::Track => "track",
            Swipe::Seek => "seek",
            Swipe::Volume => "volume",
        }
    }

    /// What is kept under the key read as the phone reads it (choiceSetting): one of the
    /// choices, or what the switch it once was meant (`true` another song, `false` nothing).
    /// With nothing kept, or something it cannot read, the desktop pulls through the song, where
    /// the phone changes the song (on a desktop the bar is wide and a mouse drags
    /// along it as along a seek bar); the key and its choices are still the phone's.
    pub fn from(stored: Option<&str>) -> Swipe {
        match stored {
            Some("true") => Swipe::Track,
            Some("false") => Swipe::Nothing,
            Some(kept) => SWIPES.iter().copied().find(|swipe| swipe.key() == kept).unwrap_or(DEFAULT_SWIPE),
            None => DEFAULT_SWIPE,
        }
    }

    /// As Slint is told it: its place among [SWIPES].
    pub fn index(self) -> i32 {
        SWIPES.iter().position(|swipe| *swipe == self).unwrap_or(1) as i32
    }

    /// As the shared settings have it now.
    pub fn chosen() -> Swipe {
        Swipe::from(crate::settings::read(MINI_SWIPE).as_deref())
    }
}

/// The phone's key for what holding the bar opens (SETTINGS.miniHold).
pub const MINI_HOLD: &str = "mini:hold";

/// What holding the song on the bar opens (MINI_HOLDS): nothing, the song's menu, the player
/// with its queue up, or the player with its words. The pointer's long press is the other
/// button, as a row's menu is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hold {
    Nothing,
    Menu,
    Queue,
    Lyrics,
}

/// The choices in the phone's order, as its page lists them.
pub const HOLDS: [Hold; 4] = [Hold::Nothing, Hold::Menu, Hold::Queue, Hold::Lyrics];

/// The desktop's own default (the phone's is nothing): the pointer's long press is the other button,
/// and the other button opens a thing's menu everywhere else on a desktop (the song's
/// menu).
pub const DEFAULT_HOLD: Hold = Hold::Menu;

impl Hold {
    pub fn key(self) -> &'static str {
        match self {
            Hold::Nothing => "none",
            Hold::Menu => "menu",
            Hold::Queue => "queue",
            Hold::Lyrics => "lyrics",
        }
    }

    /// What is kept under the key read as the phone reads it (choiceSetting): one of the
    /// choices, the default for anything else.
    pub fn from(stored: Option<&str>) -> Hold {
        stored.and_then(|kept| HOLDS.iter().copied().find(|hold| hold.key() == kept)).unwrap_or(DEFAULT_HOLD)
    }

    /// Its place among [HOLDS].
    pub fn index(self) -> usize {
        HOLDS.iter().position(|hold| *hold == self).unwrap_or(0)
    }

    /// As the shared settings have it now.
    pub fn chosen() -> Hold {
        Hold::from(crate::settings::read(MINI_HOLD).as_deref())
    }
}

/// The phone's answers (`data`), for the window's tests too (crates/app), and the tests here.
#[cfg(any(test, feature = "testing"))]
pub mod tests {
    #[cfg(test)]
    use super::*;

    /// What the phone worked out for these (scripts/export-phone.mjs).
    pub fn data() -> serde_json::Value {
        serde_json::from_str(include_str!("../../data/mini.json")).expect("data/mini.json reads")
    }

    /// The setting is the phone's: its key, its choices in their order, its default and what the
    /// switch it once was is read as.
    #[test]
    fn the_swipe_is_chosen_as_the_phone_chooses() {
        let data = data();
        let swipe = &data["swipe"];
        assert_eq!(swipe["key"], MINI_SWIPE);
        let all: Vec<&str> = SWIPES.iter().map(|one| one.key()).collect();
        assert_eq!(swipe["all"].as_array().unwrap().iter().map(|one| one.as_str().unwrap()).collect::<Vec<_>>(), all);
        // The phone's default is another song; the desktop's, by choice, through the song.
        assert_eq!(swipe["byDefault"], "track");
        assert_eq!(Swipe::from(None), Swipe::Seek);
        for (kept, meant) in swipe["before"].as_object().unwrap() {
            assert_eq!(Swipe::from(Some(kept)).key(), meant, "{kept}");
        }
        for one in SWIPES {
            assert_eq!(Swipe::from(Some(one.key())), one);
        }
        assert_eq!(Swipe::from(Some("sideways")), Swipe::Seek);
    }

    /// Holding it is the phone's setting: its key, its choices in their order, its default.
    #[test]
    fn the_hold_is_chosen_as_the_phone_chooses() {
        let data = data();
        let hold = &data["hold"];
        assert_eq!(hold["key"], MINI_HOLD);
        let all: Vec<&str> = HOLDS.iter().map(|one| one.key()).collect();
        assert_eq!(hold["all"].as_array().unwrap().iter().map(|one| one.as_str().unwrap()).collect::<Vec<_>>(), all);
        // The phone's default is nothing; the desktop's, by choice, the song's menu.
        assert_eq!(hold["byDefault"], "none");
        assert_eq!(Hold::from(None), Hold::Menu);
        for one in HOLDS {
            assert_eq!(Hold::from(Some(one.key())), one);
        }
        assert_eq!(Hold::from(Some("sideways")), Hold::Menu);
    }

    /// The running name's pace, rest and gap are the phone's RunningText's, as Sizes has them.
    #[test]
    fn the_running_text_runs_as_the_phones() {
        let data = data();
        let running = &data["running"];
        let sizes = include_str!("../../ui/sizes.slint");
        let value = |name: &str, unit: &str| -> f64 {
            let line = sizes.lines().find(|line| line.contains(&format!(" {name}: "))).unwrap_or_else(|| panic!("{name} is not in Sizes"));
            line.split(": ").nth(1).unwrap().trim_end_matches(';').trim_end_matches(unit).parse().unwrap()
        };
        assert_eq!(value("running-rest", "ms"), running["restMs"].as_f64().unwrap());
        assert_eq!(value("running-point", "ms"), 1000. / running["speed"].as_f64().unwrap());
        assert_eq!(value("running-gap", "px"), running["gap"].as_f64().unwrap());
    }
}

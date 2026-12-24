//! How far the player's jump buttons go, for what is playing: the music's one step either way
//! (Settings › Player › Jump by, player:jumpSeconds, read by sound::step_from as the phone's
//! jump.ts reads it), and a tape's two, back far enough to hear a sentence again and on past an
//! aside (the phone's tapes/settings.ts: `tapes:back` and `tapes:forward`, fifteen and thirty
//! seconds where none was chosen), which a book or a show may have been given of its own on the
//! phone (ownJumps.ts, `tapes:ownJumps`, kept by its tape key as its speed is). The same steps go
//! to the player's buttons, the mini player's and the desktop's media keys, as the phone hands
//! them to its player for a headset and the car (`syncTapeJumps`). Held to the phone's own
//! answers in data/jumps.json.

use serde_json::{Map, Value};

use crate::settings;
use crate::sound::{self, js_number};

/// How far a tape's jumps may go, in seconds: up to two minutes, for a talk that wanders
/// (TAPE_JUMP_RANGE).
pub const TAPE_JUMP_LEAST: u32 = 1;
pub const TAPE_JUMP_MOST: u32 = 120;
/// A tape's steps nobody chose (DEFAULT_TAPE_BACK, DEFAULT_TAPE_FORWARD).
pub const DEFAULT_TAPE_BACK: u32 = 15;
pub const DEFAULT_TAPE_FORWARD: u32 = 30;

/// The phone's settings a tape's steps are kept under (SETTINGS.tapeBack, tapeForward,
/// tapeOwnJumps).
const TAPE_BACK: &str = "tapes:back";
const TAPE_FORWARD: &str = "tapes:forward";
const TAPE_OWN: &str = "tapes:ownJumps";

/// How far the two buttons go, in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Steps {
    pub back: u32,
    pub forward: u32,
}

/// [value] as a whole number from [least] to [most], None where it is not one (wholeIn): a
/// number as it is, words as JavaScript's Number reads them, anything else nothing.
pub fn whole_in(value: Option<&Value>, least: u32, most: u32) -> Option<u32> {
    let number = match value? {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => js_number(text)?,
        _ => return None,
    };
    (number.fract() == 0. && number >= f64::from(least) && number <= f64::from(most)).then_some(number as u32)
}

/// A tape's step as stored, None where it is not one.
fn tape_step(stored: Option<&str>) -> Option<u32> {
    whole_in(stored.map(|text| Value::String(text.to_string())).as_ref(), TAPE_JUMP_LEAST, TAPE_JUMP_MOST)
}

/// The steps of every tape not given its own, from what is stored (tapeJumps).
pub fn tape_jumps(back: Option<&str>, forward: Option<&str>) -> Steps {
    Steps { back: tape_step(back).unwrap_or(DEFAULT_TAPE_BACK), forward: tape_step(forward).unwrap_or(DEFAULT_TAPE_FORWARD) }
}

/// The map of books' and shows' own steps as stored, empty where it is not one (ownJumpsFrom).
pub fn own_jumps_from(stored: Option<&str>) -> Map<String, Value> {
    match stored.and_then(|text| serde_json::from_str(text).ok()) {
        Some(Value::Object(own)) => own,
        _ => Map::new(),
    }
}

/// The steps for the book or show under [key]: its own where it has them, each falling back to
/// [general] where it has none or one out of range (jumpsFor).
pub fn jumps_for(own: &Map<String, Value>, key: &str, general: Steps) -> Steps {
    let mine = own.get(key);
    let step = |which: &str| whole_in(mine.and_then(|mine| mine.get(which)), TAPE_JUMP_LEAST, TAPE_JUMP_MOST);
    Steps { back: step("back").unwrap_or(general.back), forward: step("forward").unwrap_or(general.forward) }
}

/// The steps for what plays now, from the shared settings: a tape's under its key (tapeKeyOf),
/// or the music's one step both ways ([tape] None).
pub fn now(tape: Option<&str>) -> Steps {
    match tape {
        Some(key) => jumps_for(&own_jumps_from(settings::read(TAPE_OWN).as_deref()), key, tape_jumps_now()),
        None => {
            let step = sound::step_from(settings::read(settings::JUMP_SECONDS).as_deref());
            Steps { back: step, forward: step }
        }
    }
}

/// One of a tape's two steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Back,
    Forward,
}

/// The steps of every tape not given its own, as kept (tapeJumps).
pub fn tape_jumps_now() -> Steps {
    tape_jumps(settings::read(TAPE_BACK).as_deref(), settings::read(TAPE_FORWARD).as_deref())
}

/// One of every tape's steps kept, as the phone writes it (setTapeJump: the number as words).
pub fn set_tape_jump(which: Which, seconds: u32) {
    let key = if which == Which::Back { TAPE_BACK } else { TAPE_FORWARD };
    settings::write(key, &seconds.clamp(TAPE_JUMP_LEAST, TAPE_JUMP_MOST).to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone() -> Value {
        serde_json::from_str(include_str!("../data/jumps.json")).unwrap()
    }

    /// The ranges and the steps nobody chose are the phone's.
    #[test]
    fn the_ranges_and_defaults_are_the_phones() {
        let phone = phone();
        assert_eq!(phone["music"]["least"], sound::JUMP_LEAST);
        assert_eq!(phone["music"]["most"], sound::JUMP_MOST);
        assert_eq!(phone["music"]["default"], sound::DEFAULT_JUMP);
        assert_eq!(phone["tape"]["least"], TAPE_JUMP_LEAST);
        assert_eq!(phone["tape"]["most"], TAPE_JUMP_MOST);
        assert_eq!(phone["tape"]["back"], DEFAULT_TAPE_BACK);
        assert_eq!(phone["tape"]["forward"], DEFAULT_TAPE_FORWARD);
    }

    /// A tape's stored step means what it means to the phone's wholeIn, nothing where it cannot
    /// be read, and the default stands in for nothing.
    #[test]
    fn reads_a_tapes_steps_as_the_phone_does() {
        let cases = phone()["stored"].as_array().unwrap().clone();
        assert!(cases.len() > 20);
        for case in cases {
            let saved = case[0].as_str();
            let want = case[1].as_u64().map(|n| n as u32);
            assert_eq!(tape_step(saved), want, "{saved:?}");
            assert_eq!(tape_jumps(saved, saved), Steps {
                back: want.unwrap_or(DEFAULT_TAPE_BACK),
                forward: want.unwrap_or(DEFAULT_TAPE_FORWARD),
            });
        }
    }

    /// A book's own steps, as the phone's jumpsFor finds them in whatever was stored.
    #[test]
    fn finds_a_books_own_steps_as_the_phone_does() {
        let general = Steps { back: DEFAULT_TAPE_BACK, forward: DEFAULT_TAPE_FORWARD };
        for case in phone()["own"].as_array().unwrap() {
            let stored = case[0].as_str();
            let want = Steps { back: case[1]["back"].as_u64().unwrap() as u32, forward: case[1]["forward"].as_u64().unwrap() as u32 };
            assert_eq!(jumps_for(&own_jumps_from(stored), "Tapes/Book", general), want, "{stored:?}");
        }
    }
}

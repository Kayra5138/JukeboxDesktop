//! Settings › Listening's words and rules as far as the desktop's player goes: the Sound page's
//! row to Crossfade, the Crossfade page (the phone's TransitionsPage.tsx and its useTransitions),
//! and the Player page's jump (jump.ts). The words are the phone's (data/sound.json, from
//! scripts/export-phone.mjs), and so are the rules for snapping a length to its step, writing it
//! and reading a stored jump, which the tests hold to the phone's own answers in the same file
//! (crates/app, sound/tests.rs). The pages themselves are the window's (crates/app, sound.rs).

use serde::Deserialize;


#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub crossfade: String,
    pub crossfade_note: String,
    pub title: String,
    pub about: String,
    pub between_tracks: String,
    pub overlap: String,
    pub overlap_note: String,
    pub albums: String,
    pub albums_note: String,
    pub skipping: String,
    pub skipping_note: String,
    pub pausing: String,
    pub pausing_note: String,
    pub seeking: String,
    pub seeking_note: String,
    pub equal_power: String,
    pub equal_power_note: String,
    pub more: String,
    pub fewer: String,
    pub reset: String,
    pub off: String,
    pub jump: String,
    pub jump_note: String,
    /// How a length is written, `{written}` where the figure goes.
    pub seconds: String,
}

/// The Listening pages' words in the language in use (the words' `sound`).
pub fn words() -> std::sync::Arc<Words> {
    crate::words::part("sound")
}



/// JavaScript's Math.round: halves up, towards the larger, where Rust's go away from nought.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1. } else { floor }
}

/// A length snapped by an amount that suits its range, as the phone's roundTransition does: a
/// tenth of a second across eight, fifty milliseconds across the short ones of one or two
/// seconds, which a tenth would leave only ten or twenty places wide.
pub fn round_transition(ms: f64, ceiling: f64) -> f64 {
    let step = if ceiling <= 2_000. { 50. } else { 100. };
    js_round(ms / step) * step
}

/// A length as it is written beside its slider (transitionSeconds): "Off" for none, else its
/// seconds, whole as they are and otherwise to two places less a last nought, as [format]'s
/// language writes a decimal.
pub fn transition_seconds(ms: f64, words: &Words, format: &crate::words::format::Format) -> String {
    if ms < 50. {
        return words.off.clone();
    }
    let value = ms / 1000.;
    let written = if value.fract() == 0. {
        format!("{value}")
    } else {
        let fixed = format.decimal(value, 2);
        fixed.strip_suffix('0').map_or(fixed.clone(), str::to_string)
    };
    words.seconds.replace("{written}", &written)
}

/// The next value along from [from], one way or the other, on a slider from [min] to [max]
/// whose values are snapped by [snap] (useDrag's nudge in Fader.tsx): felt for in two hundredths
/// of the way at a time until the value changes or the end is reached, as a step smaller than
/// the snap would come straight back to where it was.
pub fn nudge(from: f64, direction: i32, min: f64, max: f64, snap: impl Fn(f64) -> f64) -> f64 {
    let span = max - min;
    if span == 0. {
        return from;
    }
    let at = |value: f64| (value - min) / span;
    let value_at = |fraction: f64| snap(min + fraction.clamp(0., 1.) * span);
    let mut next = from;
    let mut tried = 1;
    while tried <= 200 && next == from {
        let fraction = at(from) + f64::from(direction) * f64::from(tried) / 200.;
        next = value_at(fraction);
        if fraction <= 0. || fraction >= 1. {
            break;
        }
        tried += 1;
    }
    next
}

/// How far a press of the jump buttons may move, in seconds (JUMP_RANGE), and the step nobody
/// chose (DEFAULT_JUMP).
pub const JUMP_LEAST: u32 = 1;
pub const JUMP_MOST: u32 = 60;
pub const DEFAULT_JUMP: u32 = 10;

/// The jump a stored setting means, ten for anything else (stepFrom): a whole number of seconds
/// inside the range, read as JavaScript's Number reads it.
pub fn step_from(saved: Option<&str>) -> u32 {
    saved
        .and_then(js_number)
        .filter(|n| n.fract() == 0. && *n >= f64::from(JUMP_LEAST) && *n <= f64::from(JUMP_MOST))
        .map_or(DEFAULT_JUMP, |n| n as u32)
}

/// A string as JavaScript's Number reads it (wholeIn: nothing but space is no number): around
/// its space, in decimals with an exponent, or in hexadecimal, octal or binary after their
/// prefix. What it cannot read is None.
pub fn js_number(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = text.strip_prefix(prefix).or_else(|| text.strip_prefix(&prefix.to_uppercase())) {
            if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                return None;
            }
            return u64::from_str_radix(digits, radix).ok().map(|n| n as f64);
        }
    }
    // Rust reads "inf" and "nan" too, which JavaScript does not; neither is a whole number in
    // range, so the answer is the same.
    text.parse::<f64>().ok()
}


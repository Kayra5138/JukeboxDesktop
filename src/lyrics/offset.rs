//! A shift of a song's timings, as the phone's offset.ts reads and writes it: seconds typed in,
//! the unit the correction is heard in, milliseconds out, the unit the times are kept in; and the
//! shift written back as seconds in the language's own way.

use std::sync::LazyLock;

use regex::Regex;

use super::local::js_round;
use crate::text::trim_js;

/// Past this the file is not shifted, it is the wrong file.
pub const MAX_OFFSET_MS: i64 = 60_000;

/// Ten milliseconds is already finer than the difference can be heard.
const GRANULARITY_MS: f64 = 10.;

/// Stricter than a number in general: no `0x10`, `1e3` or `Infinity`, which nobody means by
/// "a second and a half".
static SECONDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[+-]?([0-9]+(\.[0-9]*)?|\.[0-9]+)$").expect("seconds"));

/// The shift [text] describes in milliseconds, none if it describes none (parseOffsetMs). A
/// comma is a decimal point: half the world writes `1,5`.
pub fn parse_offset_ms(text: &str) -> Option<i64> {
    let cleaned = trim_js(text).replacen(',', ".", 1);
    if cleaned.is_empty() || !SECONDS.is_match(&cleaned) {
        return None;
    }
    let seconds: f64 = cleaned.trim_start_matches('+').parse().ok()?;
    let milliseconds = js_round(seconds * 1000. / GRANULARITY_MS) * GRANULARITY_MS;
    Some((milliseconds as i64).clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS))
}

/// How a shift is written (formatOffset): [no_shift] for none, else the seconds, trailing
/// noughts dropped (`1s`, not `1.00s`), with the language's decimal mark ([decimal], told how many
/// places are left so it adds none back), put into [later] or [earlier] where `{written}` stands.
pub fn format_offset(milliseconds: i64, no_shift: &str, earlier: &str, later: &str, decimal: impl Fn(f64, usize) -> String) -> String {
    if milliseconds == 0 {
        return no_shift.to_string();
    }
    let seconds = milliseconds.unsigned_abs() as f64 / 1000.;
    // JavaScript's Number(seconds.toFixed(2)): both round the exact value the float holds.
    let digits: f64 = format!("{seconds:.2}").parse().unwrap_or(seconds);
    let places = digits.to_string().split_once('.').map_or(0, |(_, after)| after.len());
    let written = decimal(digits, places);
    let said = if milliseconds > 0 { later } else { earlier };
    said.replace("{written}", &written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_shifts_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../../data/lyrics.json")).unwrap();
        for pair in data["offsets"].as_array().unwrap() {
            let text = pair[0].as_str().unwrap();
            assert_eq!(parse_offset_ms(text), pair[1].as_i64(), "{text:?}");
        }
    }
}

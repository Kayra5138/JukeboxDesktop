//! The LRC format, lyrics with a time in front of each line: the phone's lrc.ts, rule for rule.
//!
//!   [ar:LiSA]
//!   [00:12.34]Tsuyoku nareru riyuu wo shitta
//!   [00:15.67][01:20.10]Boku wo tsurete susume
//!
//! A time is minutes and seconds; `[01:02:50]` is read as 62.5 seconds, as the phone reads it,
//! since almost every file is a song of a few minutes. Anything else in brackets at the front
//! (`[ar:…]`) is about the file, not the song.

use std::sync::LazyLock;

use regex::Regex;

use crate::text::trim_js;

/// One time in front of a line: minutes, seconds, and hundredths or thousandths.
static TIMESTAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([0-9]{1,3}):([0-9]{1,2})(?:[.:]([0-9]{1,3}))?\]").expect("a time"));

/// A line of timed lyrics: when it is sung, in seconds from the start, and its words.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricLine {
    pub at: f64,
    pub text: String,
}

/// An LRC text as its lines in playing order (parseLrc). Blank timed lines are kept: a pause
/// between verses is part of how the words read as they go by.
pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in lrc.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let mut stamps = Vec::new();
        let mut consumed = 0;
        // Only a run of times at the very start of the line counts; a bracketed time later on
        // belongs to the words.
        for found in TIMESTAMP.captures_iter(raw) {
            let whole = found.get(0).expect("the match");
            if whole.start() != consumed {
                break;
            }
            consumed = whole.end();
            let minutes: f64 = found[1].parse().unwrap_or_default();
            let seconds: f64 = found[2].parse().unwrap_or_default();
            // Two digits are hundredths, three are thousandths.
            let fraction = found.get(3).map_or(0., |digits| {
                digits.as_str().parse::<f64>().unwrap_or_default() / 10f64.powi(digits.len() as i32)
            });
            stamps.push(minutes * 60. + seconds + fraction);
        }
        if stamps.is_empty() {
            continue;
        }
        let text = trim_js(&raw[consumed..]);
        lines.extend(stamps.into_iter().map(|at| LyricLine { at, text: text.to_string() }));
    }
    // Stable, as JavaScript's sort is: lines at one time stay in the order written.
    lines.sort_by(|a, b| a.at.total_cmp(&b.at));
    lines
}

/// Which line is sung at [position] seconds, or none before the first (lineAt): the last line
/// whose time has come, found by halving, as it is asked at every step of the song.
pub fn line_at(lines: &[LyricLine], position: f64) -> Option<usize> {
    let found = lines.partition_point(|line| line.at <= position);
    found.checked_sub(1)
}

/// Whether [lrc] has times worth following rather than being a plain text (isSynced).
pub fn is_synced(lrc: Option<&str>) -> bool {
    lrc.is_some_and(|text| !parse_lrc(text).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's own reading of made-up LRC (data/lyrics.json): every line and its time, and
    /// which line is sung at moments before, on and between them.
    #[test]
    fn reads_lrc_as_the_phone_does() {
        let data: serde_json::Value = serde_json::from_str(include_str!("../../data/lyrics.json")).unwrap();
        for case in data["parsed"].as_array().unwrap() {
            let text = case["text"].as_str().unwrap();
            let lines = parse_lrc(text);
            let phone: Vec<LyricLine> = case["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|line| LyricLine { at: line["at"].as_f64().unwrap(), text: line["text"].as_str().unwrap().into() })
                .collect();
            assert_eq!(lines, phone, "{text:?}");
            assert_eq!(is_synced(Some(text)), case["synced"].as_bool().unwrap(), "{text:?}");
            for pair in case["at"].as_array().unwrap() {
                let at = pair[0].as_f64().unwrap();
                let index = pair[1].as_i64().unwrap();
                assert_eq!(line_at(&lines, at).map_or(-1, |i| i as i64), index, "{text:?} at {at}");
            }
        }
        assert!(!is_synced(None));
    }
}

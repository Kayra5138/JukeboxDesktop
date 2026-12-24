//! The same song's words in another writing, laid against the lines on screen (the phone's
//! partners.ts): romanised Japanese has no model, and the catalogue often holds the song as it was
//! written; each line on screen gets the other entry's line for the same moment, or nothing.

use crate::lyrics::lrc::LyricLine;
use crate::text::trim_js;

/// How far apart two people's timings of one line may be, in seconds (SAME_MOMENT_SEC).
const SAME_MOMENT_SEC: f64 = 1.5;

/// How much of the song has to pair up before any of it is believed (ENOUGH).
const ENOUGH: f64 = 0.6;

fn believable(lines: &[String], partners: &[String]) -> bool {
    let mut worded = 0;
    let mut paired = 0;
    for (line, partner) in lines.iter().zip(partners) {
        if trim_js(line).is_empty() {
            continue;
        }
        worded += 1;
        if !trim_js(partner).is_empty() {
            paired += 1;
        }
    }
    worded > 0 && paired as f64 / worded as f64 >= ENOUGH
}

/// For each line on screen the other entry's nearest line, if one is near enough; none when too
/// little of the song pairs up (partnersByTime).
pub fn partners_by_time(lines: &[String], times: &[f64], other: &[LyricLine]) -> Option<Vec<String>> {
    if lines.len() != times.len() {
        return None;
    }
    let worded: Vec<&LyricLine> = other.iter().filter(|line| !trim_js(&line.text).is_empty()).collect();
    let partners: Vec<String> = lines
        .iter()
        .zip(times)
        .map(|(line, at)| {
            if trim_js(line).is_empty() {
                return String::new();
            }
            let mut best = "";
            let mut nearest = SAME_MOMENT_SEC;
            for candidate in &worded {
                let apart = (candidate.at - at).abs();
                if apart <= nearest {
                    nearest = apart;
                    best = &candidate.text;
                }
            }
            best.to_string()
        })
        .collect();
    believable(lines, &partners).then_some(partners)
}

/// First line with words to first line with words, for words with no timings; only when both have
/// as many (partnersByOrder).
pub fn partners_by_order(lines: &[String], other: &[String]) -> Option<Vec<String>> {
    let theirs: Vec<&String> = other.iter().filter(|line| !trim_js(line).is_empty()).collect();
    let ours = lines.iter().filter(|line| !trim_js(line).is_empty()).count();
    if ours == 0 || ours != theirs.len() {
        return None;
    }
    let mut next = theirs.into_iter();
    Some(lines.iter().map(|line| if trim_js(line).is_empty() { String::new() } else { next.next().cloned().unwrap_or_default() }).collect())
}

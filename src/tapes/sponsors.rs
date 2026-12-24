//! The parts of a tape from YouTube passed over as it plays (the phone's Tapes.kt `lookUpSkips`,
//! `sponsorParts`, `skipsOf` and TapeKeeper's `skipper`): a sponsor's message, the channel's own
//! advertising, a request to subscribe, as SponsorBlock's listeners marked them. Asked once a
//! tape fetched from a video comes on, with the switch on (Settings › Tapes › Skip sponsors, on
//! unless turned off); kept by the tape where the phone's player keeps them, `skips` in the
//! tapes' switches (`tapes.json`, the phone's `jukebox.tapes` preferences) as `{id: [[from, to],
//! …]}` in milliseconds, none marked kept as none and not asked again.

use std::path::Path;

use serde_json::{Map, Value};

/// The kinds of part passed over (SPONSOR_CATEGORIES).
const CATEGORIES: [&str; 3] = ["sponsor", "selfpromo", "interaction"];
/// SponsorBlock's own address, and the same list at one not behind Cloudflare (SPONSOR_HOSTS).
const HOSTS: [&str; 2] = ["sponsor.ajay.app", "api.sponsor.ajay.app"];
/// Where they are kept among the tapes' switches (SKIPS), and how many tapes' at most.
const SKIPS: &str = "skips";
const MOST_KEPT: usize = 400;
/// The switch, on unless turned off (SPONSORS, FLAG_DEFAULTS).
pub const SWITCH: &str = "skipSponsors";

/// A part to pass over, from and to, in milliseconds into the tape.
pub type Skip = (i64, i64);

/// The first four characters of the SHA-256 of [video], in hex, as SponsorBlock is asked by
/// (hashPrefix): it answers with the parts of every video whose id begins the same.
pub fn hash_prefix(video: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, video.as_bytes());
    digest.as_ref()[..2].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The question asked of SponsorBlock for [video], on its path (sponsorParts' query).
pub fn query_of(video: &str) -> String {
    let categories = format!("[{}]", CATEGORIES.map(|c| format!("\"{c}\"")).join(","));
    format!("/api/skipSegments/{}?categories={}", hash_prefix(video), crate::web::encode(&categories))
}

/// Of an answer for the videos sharing a prefix, [video]'s parts to pass over (partsOf, and
/// lookUpSkips' choice of them): those to be skipped, of the kinds passed over, that end after
/// they begin.
pub fn parts_of(answer: &Value, video: &str) -> Vec<Skip> {
    let Some(segments) = answer
        .as_array()
        .and_then(|videos| videos.iter().find(|one| one["videoID"].as_str() == Some(video)))
        .and_then(|one| one["segments"].as_array())
    else {
        return Vec::new();
    };
    segments
        .iter()
        .filter(|part| part["actionType"].as_str().unwrap_or("skip") == "skip")
        .filter(|part| part["category"].as_str().is_some_and(|c| CATEGORIES.contains(&c)))
        .filter_map(|part| {
            let from = part["segment"][0].as_f64().unwrap_or(-1.);
            let to = part["segment"][1].as_f64().unwrap_or(-1.);
            (from >= 0. && to > from).then(|| ((from * 1000.) as i64, (to * 1000.) as i64))
        })
        .collect()
}

/// [video]'s parts asked of SponsorBlock: its own address first, then the other; an answer that
/// is not a list (a page put up by a network that wants signing into) is no answer. None where
/// neither answered, to be asked another time; nothing marked is an answer (404).
pub fn look_up(video: &str) -> Option<Vec<Skip>> {
    let query = query_of(video);
    for host in HOSTS {
        match crate::web::get_json(&format!("https://{host}{query}")) {
            Ok(answer) if answer.is_array() => return Some(parts_of(&answer, video)),
            Err(crate::web::Failure::Refused(404)) => return Some(Vec::new()),
            _ => {}
        }
    }
    None
}

/// The tapes' switches as kept at [path].
fn switches(path: &Path) -> Map<String, Value> {
    match std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()) {
        Some(Value::Object(all)) => all,
        _ => Map::new(),
    }
}

/// Every tape's parts as kept: a string of JSON, as the phone's preferences hold it.
fn all_kept(path: &Path) -> Map<String, Value> {
    match switches(path).get(SKIPS) {
        Some(Value::String(text)) => match serde_json::from_str(text) {
            Ok(Value::Object(all)) => all,
            _ => Map::new(),
        },
        _ => Map::new(),
    }
}

/// Whether [id]'s parts have been looked for, found or not (skipsKnown).
pub fn known(path: &Path, id: &str) -> bool {
    all_kept(path).contains_key(id)
}

/// [id]'s parts as kept, those that end after they begin (skipsOf).
pub fn skips_of(path: &Path, id: &str) -> Vec<Skip> {
    let all = all_kept(path);
    let Some(list) = all.get(id).and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter_map(|pair| {
            let from = pair[0].as_i64().unwrap_or(-1);
            let to = pair[1].as_i64().unwrap_or(-1);
            (from >= 0 && to > from).then_some((from, to))
        })
        .collect()
}

/// [id]'s parts kept, the latest last, the oldest let go past four hundred tapes (setSkips).
pub fn keep(path: &Path, id: &str, skips: &[Skip]) {
    let mut all = all_kept(path);
    let mut order: Vec<String> = all.keys().cloned().collect();
    order.retain(|key| key != id);
    all.insert(id.to_string(), Value::Array(skips.iter().map(|(from, to)| Value::from(vec![*from, *to])).collect()));
    order.push(id.to_string());
    // serde_json's map keeps its keys in order, not as they came: the order is kept beside it.
    while order.len() > MOST_KEPT {
        let oldest = order.remove(0);
        all.remove(&oldest);
    }
    let kept: Map<String, Value> = order.into_iter().filter_map(|key| all.remove(&key).map(|value| (key, value))).collect();
    let mut switches = switches(path);
    switches.insert(SKIPS.to_string(), Value::String(written_in_order(&kept)));
    let done = std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).and_then(|_| std::fs::write(path, Value::Object(switches).to_string()));
    if let Err(error) = done {
        eprintln!("the tapes' parts to pass over could not be kept: {error}");
    }
}

/// [kept] as JSON in the order given, oldest first, as the phone's JSONObject writes its keys.
fn written_in_order(kept: &Map<String, Value>) -> String {
    let parts: Vec<String> = kept.iter().map(|(key, value)| format!("{}:{}", Value::String(key.clone()), value)).collect();
    format!("{{{}}}", parts.join(","))
}

/// Where a tape playing at [at] (milliseconds) is sent on to, if anywhere (the skipper): to the
/// end of a part it has entered from its start, not one sought into on purpose part way, nor one
/// with less than half a second of it left.
pub fn skip_at(skips: &[Skip], at: i64) -> Option<i64> {
    skips.iter().find(|(from, to)| at >= *from && at < to - 500 && at - from < 1_500).map(|(_, to)| *to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// SponsorBlock asked as the phone asks it: by the first four of the id's SHA-256.
    #[test]
    fn asks_by_the_ids_hash() {
        // SHA-256("dQw4w9WgXcQ") begins 5f6b (sha256sum's answer).
        assert_eq!(hash_prefix("dQw4w9WgXcQ"), "5f6b");
        assert!(query_of("x").ends_with("?categories=%5B%22sponsor%22%2C%22selfpromo%22%2C%22interaction%22%5D"));
    }

    /// Of the videos sharing the prefix, this one's parts, as lookUpSkips keeps them.
    #[test]
    fn keeps_the_parts_the_phone_keeps() {
        let answer = json!([
            { "videoID": "other", "segments": [{ "segment": [1.0, 2.0], "category": "sponsor" }] },
            { "videoID": "mine", "segments": [
                { "segment": [10.5, 40.25], "category": "sponsor", "actionType": "skip" },
                { "segment": [50.0, 60.0], "category": "selfpromo" },
                { "segment": [70.0, 80.0], "category": "music_offtopic" },
                { "segment": [90.0, 95.0], "category": "interaction", "actionType": "mute" },
                { "segment": [99.0, 99.0], "category": "sponsor" }
            ] }
        ]);
        assert_eq!(parts_of(&answer, "mine"), [(10_500, 40_250), (50_000, 60_000)]);
        assert!(parts_of(&answer, "none").is_empty());
    }

    /// Kept by the tape among the switches, none kept as none, the oldest let go; the others'
    /// switches left as they were.
    #[test]
    fn keeps_them_by_the_tape() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("tapes.json");
        std::fs::write(&path, r#"{"smartRewind":false}"#).unwrap();
        assert!(!known(&path, "a"));
        keep(&path, "a", &[(1_000, 5_000)]);
        keep(&path, "b", &[]);
        assert!(known(&path, "a") && known(&path, "b"));
        assert_eq!(skips_of(&path, "a"), [(1_000, 5_000)]);
        assert!(skips_of(&path, "b").is_empty());
        assert!(!crate::tapes::places::smart_rewind_at(&path));
        for n in 0..MOST_KEPT {
            keep(&path, &format!("t{n}"), &[]);
        }
        assert!(!known(&path, "a") && !known(&path, "b") && known(&path, "t0"));
    }

    /// Passed over as the tape comes into a part from its start, not where it was sought into.
    #[test]
    fn passes_over_a_part_come_to() {
        let skips = [(10_000, 40_000)];
        assert_eq!(skip_at(&skips, 9_999), None);
        assert_eq!(skip_at(&skips, 10_200), Some(40_000));
        assert_eq!(skip_at(&skips, 11_499), Some(40_000));
        assert_eq!(skip_at(&skips, 11_500), None, "sought into on purpose");
        assert_eq!(skip_at(&[(10_000, 10_400)], 10_000), None, "too short to pass over");
    }
}

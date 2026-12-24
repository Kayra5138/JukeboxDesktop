//! Which songs could go to make room, and why (the phone's space/candidates.ts, and the readings
//! of the history it is handed, space/read.ts): a second copy of a song kept elsewhere, one
//! skipped far more than it is heard, one never played in half a year, one not played for half a
//! year, and the largest files left over. Tapes are left out by whoever calls. The automatic
//! deleting the phone does beside it is for songs the app downloaded itself, which the desktop
//! does not; it is not here.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::Connection;

use crate::stats::clock::Calendar;

/// What the rules read of a song (SpaceTrack).
#[derive(Debug, Clone)]
pub struct SpaceTrack {
    pub id: String,
    /// In bytes; nothing where it is not known.
    pub size: Option<f64>,
    /// When it was first seen, in milliseconds.
    pub added_at: Option<i64>,
}

/// What the history says of one song (Listening).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listening {
    /// Listens long enough to count.
    pub plays: i64,
    /// Of those, the ones heard to the end.
    pub completed: i64,
    /// Times it was passed on early, which says it is not wanted (skipKind).
    pub skips: i64,
    /// Times it was let go once most of it had been heard, counted with the listens to the end.
    pub late_skips: i64,
    /// How long it was heard before the early skips, on average, in seconds.
    pub skipped_after: Option<f64>,
    /// When it was last listened to, in milliseconds.
    pub last_played_at: Option<i64>,
}

/// Why a song is offered, which is also its group, in the order the groups are shown (REASONS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    Copy,
    Skipped,
    NeverPlayed,
    Forgotten,
    Large,
}

pub const REASONS: [Reason; 5] = [Reason::Copy, Reason::Skipped, Reason::NeverPlayed, Reason::Forgotten, Reason::Large];

impl Reason {
    /// Its name in the phone's words (space.groups).
    pub fn key(self) -> &'static str {
        match self {
            Reason::Copy => "copy",
            Reason::Skipped => "skipped",
            Reason::NeverPlayed => "neverPlayed",
            Reason::Forgotten => "forgotten",
            Reason::Large => "large",
        }
    }
}

/// One song offered (Candidate).
#[derive(Debug, Clone)]
pub struct Candidate {
    pub id: String,
    pub reason: Reason,
    /// What it would free, in bytes; nought where its size is not known.
    pub bytes: f64,
    pub listening: Listening,
    pub added_at: Option<i64>,
    /// For a copy, the copy of the same song that stays.
    pub keep: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Group {
    pub reason: Reason,
    pub candidates: Vec<Candidate>,
    /// What all of it would free, in bytes.
    pub bytes: f64,
}

/// A song the library holds more than once: the copy to keep, and every copy (CopyGroup).
pub struct CopyGroup {
    pub keep: String,
    pub ids: Vec<String>,
}

/// How long a song may go unheard before it is offered, in months (LONG_AGO_MONTHS).
pub const LONG_AGO_MONTHS: i32 = 6;
const SKIPPED_AT_LEAST: i64 = 3;
const SKIPPED_TIMES_FINISHED: i64 = 3;
const FLICKED_UNDER_SECONDS: f64 = 5.;
const EARLY_SHARE: f64 = 1. / 3.;
const EARLY_UNDER_SECONDS: f64 = 90.;
const EARLY_UNKNOWN_LENGTH_SECONDS: f64 = 60.;
/// How many of the largest files are offered (LARGEST_COUNT), and below what none is (15 MB).
const LARGEST_COUNT: usize = 20;
const LARGE_BYTES: f64 = 15. * 1024. * 1024.;

/// What a skip says, by how long the song was heard before it (skipKind).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipKind {
    Flicked,
    Early,
    Late,
}

pub fn skip_kind(seconds_played: f64, duration_sec: Option<f64>) -> SkipKind {
    if seconds_played < FLICKED_UNDER_SECONDS {
        return SkipKind::Flicked;
    }
    let early = match duration_sec {
        Some(length) if length > 0. => EARLY_UNDER_SECONDS.min(length * EARLY_SHARE),
        _ => EARLY_UNKNOWN_LENGTH_SECONDS,
    };
    if seconds_played < early { SkipKind::Early } else { SkipKind::Late }
}

/// One skip as the history keeps it.
pub struct SkipHeard {
    pub track_id: String,
    pub seconds_played: f64,
    pub duration_sec: Option<f64>,
}

/// What [skips] say of each song (tallySkips): its early skips with how long it was heard before
/// them, and its late ones; skips in passing left out.
pub fn tally_skips(skips: &[SkipHeard]) -> HashMap<String, (i64, i64, Option<f64>)> {
    let mut tally: HashMap<String, (i64, i64, f64)> = HashMap::new();
    for skip in skips {
        let kind = skip_kind(skip.seconds_played, skip.duration_sec);
        if kind == SkipKind::Flicked {
            continue;
        }
        let held = tally.entry(skip.track_id.clone()).or_default();
        if kind == SkipKind::Early {
            held.0 += 1;
            held.2 += skip.seconds_played;
        } else {
            held.1 += 1;
        }
    }
    tally.into_iter().map(|(id, (skips, late, seconds))| (id, (skips, late, (skips > 0).then(|| seconds / skips as f64)))).collect()
}

/// [months] before [now] by the calendar (monthsBefore): six months before the 31st of August is
/// the end of February, not some day in March.
pub fn months_before<Z: chrono::TimeZone>(calendar: &Calendar<Z>, now: i64, months: i32) -> i64 {
    let day = calendar.fields(now).day;
    let first = calendar.with(now, |f| f.day = 1);
    let moved = calendar.with(first, |f| f.month -= months);
    let f = calendar.fields(moved);
    let last = calendar.fields(calendar.make(f.year, f.month + 1, 0, 0, 0, 0, 0)).day;
    calendar.with(moved, |f| f.day = day.min(last))
}

/// Whether a song is skipped early far more than it is heard (skippedOften).
pub fn skipped_often(listening: &Listening) -> bool {
    listening.skips >= SKIPPED_AT_LEAST && listening.skips >= SKIPPED_TIMES_FINISHED * (listening.completed + listening.late_skips)
}

fn bytes_of(track: &SpaceTrack) -> f64 {
    track.size.filter(|&size| size > 0.).unwrap_or(0.)
}

/// Larger first; of two the same size, the lower id, so the order is the same every time.
fn largest_first(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    b.bytes.total_cmp(&a.bytes).then_with(|| a.id.cmp(&b.id))
}

/// The songs that could go, in groups, the largest first in each (freeUpCandidates): each in the
/// first group it fits; a group with nothing in it left out.
pub fn free_up_candidates<Z: chrono::TimeZone>(
    calendar: &Calendar<Z>,
    tracks: &[SpaceTrack],
    listening: &HashMap<String, Listening>,
    copies: &[CopyGroup],
    now: i64,
    months: i32,
) -> Vec<Group> {
    let before = months_before(calendar, now, months);
    let present: HashSet<&str> = tracks.iter().map(|track| track.id.as_str()).collect();
    // The copies to offer, each with the one that stays, which has to be here itself.
    let mut copy_of: HashMap<&str, &str> = HashMap::new();
    for group in copies {
        if !present.contains(group.keep.as_str()) {
            continue;
        }
        for id in &group.ids {
            if *id != group.keep && present.contains(id.as_str()) {
                copy_of.insert(id, &group.keep);
            }
        }
    }
    let none = Listening::default();
    let mut groups: HashMap<Reason, Vec<Candidate>> = HashMap::new();
    let mut rest: Vec<Candidate> = Vec::new();
    for track in tracks {
        let heard = listening.get(&track.id).unwrap_or(&none);
        let keep = copy_of.get(track.id.as_str()).map(|keep| keep.to_string());
        let reason = if keep.is_some() {
            Reason::Copy
        } else if skipped_often(heard) {
            Reason::Skipped
        } else if heard.plays == 0 && track.added_at.is_some_and(|at| at < before) {
            Reason::NeverPlayed
        } else if heard.plays > 0 && heard.last_played_at.is_some_and(|last| last.max(track.added_at.unwrap_or(0)) < before) {
            // By the later of its last listen and its coming, as the deleting by itself goes.
            Reason::Forgotten
        } else {
            Reason::Large
        };
        let candidate = Candidate { id: track.id.clone(), reason, bytes: bytes_of(track), listening: heard.clone(), added_at: track.added_at, keep };
        if reason == Reason::Large {
            if candidate.bytes >= LARGE_BYTES {
                rest.push(candidate);
            }
            continue;
        }
        groups.entry(reason).or_default().push(candidate);
    }
    rest.sort_by(largest_first);
    rest.truncate(LARGEST_COUNT);
    groups.insert(Reason::Large, rest);
    REASONS
        .iter()
        .filter_map(|reason| {
            let mut candidates = groups.remove(reason).unwrap_or_default();
            if candidates.is_empty() {
                return None;
            }
            candidates.sort_by(largest_first);
            let bytes = candidates.iter().map(|candidate| candidate.bytes).sum();
            Some(Group { reason: *reason, candidates, bytes })
        })
        .collect()
}

/// What the songs with [ids] would free between them, each counted once (bytesFreed).
pub fn bytes_freed(groups: &[Group], ids: &HashSet<String>) -> f64 {
    let mut counted = HashSet::new();
    groups
        .iter()
        .flat_map(|group| &group.candidates)
        .filter(|candidate| ids.contains(&candidate.id) && counted.insert(candidate.id.clone()))
        .map(|candidate| candidate.bytes)
        .sum()
}

/// How often each song was listened to, heard through and skipped, and when it was last listened
/// to (readListening).
pub fn read_listening(shared: &Connection) -> rusqlite::Result<HashMap<String, Listening>> {
    let mut listening: HashMap<String, Listening> = HashMap::new();
    let mut query =
        shared.prepare("SELECT track_id, COUNT(*), SUM(completed), MAX(started_at) FROM plays GROUP BY track_id")?;
    for row in query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, Option<i64>>(2)?, row.get::<_, Option<i64>>(3)?)))? {
        let (id, plays, completed, at) = row?;
        listening.insert(id, Listening { plays, completed: completed.unwrap_or(0), last_played_at: at, ..Listening::default() });
    }
    let mut query = shared.prepare("SELECT track_id, seconds_played, duration_sec FROM skips")?;
    let skips: Vec<SkipHeard> = query
        .query_map([], |row| {
            Ok(SkipHeard { track_id: row.get(0)?, seconds_played: row.get::<_, Option<f64>>(1)?.unwrap_or(0.), duration_sec: row.get(2)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (id, (skips, late, after)) in tally_skips(&skips) {
        let held = listening.entry(id).or_default();
        held.skips = skips;
        held.late_skips = late;
        held.skipped_after = after;
    }
    Ok(listening)
}

/// The lists a song is in, chosen ones only: whether Favorites is one, and the names of the
/// others, the most lately used first (ListsOf).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListsOf {
    pub favorite: bool,
    pub names: Vec<String>,
}

/// The lists each song is in (readLists): a list made from a tag holds whatever has the tag
/// today, nobody put the song in it, and it is not counted.
pub fn read_lists(shared: &Connection) -> rusqlite::Result<BTreeMap<String, ListsOf>> {
    let mut query = shared.prepare(
        "SELECT t.track_id, p.name, p.kind
         FROM playlist_tracks t JOIN playlists p ON p.id = t.playlist_id
         WHERE p.tag IS NULL
         ORDER BY COALESCE(p.used_at, p.updated_at) DESC, p.id DESC",
    )?;
    let mut lists: BTreeMap<String, ListsOf> = BTreeMap::new();
    for row in query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<String>>(2)?)))? {
        let (id, name, kind) = row?;
        let held = lists.entry(id).or_default();
        if kind.as_deref() == Some("favorites") {
            held.favorite = true;
        } else if !held.names.contains(&name) {
            held.names.push(name);
        }
    }
    Ok(lists)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn data() -> Value {
        serde_json::from_str(include_str!("../../data/upkeep.json")).expect("data/upkeep.json reads")
    }

    fn berlin() -> Calendar<chrono_tz::Tz> {
        Calendar::new(chrono_tz::Europe::Berlin)
    }

    fn heard(value: &Value) -> Listening {
        Listening {
            plays: value["plays"].as_i64().unwrap(),
            completed: value["completed"].as_i64().unwrap(),
            skips: value["skips"].as_i64().unwrap(),
            late_skips: value["lateSkips"].as_i64().unwrap(),
            skipped_after: value["skippedAfter"].as_f64(),
            last_played_at: value["lastPlayedAt"].as_i64(),
        }
    }

    /// The groups of songs that could go, as the phone makes them of made-up songs and listens at
    /// three lengths of time, what a choice of them frees, and the readings that go into them.
    #[test]
    fn finds_what_could_go_as_the_phone_does() {
        let data = data();
        let space = &data["space"];
        assert_eq!(space["zone"], "Europe/Berlin");
        let calendar = berlin();
        let tracks: Vec<SpaceTrack> = space["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| SpaceTrack { id: t["id"].as_str().unwrap().into(), size: t["size"].as_f64(), added_at: t["addedAt"].as_i64() })
            .collect();
        let listening: HashMap<String, Listening> =
            space["listening"].as_object().unwrap().iter().map(|(id, h)| (id.clone(), heard(h))).collect();
        let copies: Vec<CopyGroup> = space["copies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| CopyGroup { keep: g["keep"].as_str().unwrap().into(), ids: serde_json::from_value(g["ids"].clone()).unwrap() })
            .collect();
        let now = space["now"].as_i64().unwrap();
        for case in space["groups"].as_array().unwrap() {
            let months = case["months"].as_i64().unwrap() as i32;
            let groups = free_up_candidates(&calendar, &tracks, &listening, &copies, now, months);
            let said = case["groups"].as_array().unwrap();
            assert_eq!(groups.len(), said.len(), "{months} months");
            for (group, said) in groups.iter().zip(said) {
                assert_eq!(group.reason.key(), said["reason"].as_str().unwrap());
                assert_eq!(group.bytes, said["bytes"].as_f64().unwrap());
                let ids: Vec<&str> = group.candidates.iter().map(|c| c.id.as_str()).collect();
                let expected: Vec<&str> = said["candidates"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
                assert_eq!(ids, expected, "{months} months, {}", group.reason.key());
                for (candidate, said) in group.candidates.iter().zip(said["candidates"].as_array().unwrap()) {
                    assert_eq!(candidate.keep.as_deref(), said["keep"].as_str());
                    assert_eq!(candidate.bytes, said["bytes"].as_f64().unwrap());
                }
            }
        }
        let groups = free_up_candidates(&calendar, &tracks, &listening, &copies, now, LONG_AGO_MONTHS);
        for case in space["freed"].as_array().unwrap() {
            let chosen: HashSet<String> = serde_json::from_value(case[0].clone()).unwrap();
            assert_eq!(bytes_freed(&groups, &chosen), case[1].as_f64().unwrap());
        }
        let skips: Vec<SkipHeard> = space["skips"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| SkipHeard { track_id: s["trackId"].as_str().unwrap().into(), seconds_played: s["secondsPlayed"].as_f64().unwrap(), duration_sec: s["durationSec"].as_f64() })
            .collect();
        let tally = tally_skips(&skips);
        let said = space["tally"].as_object().unwrap();
        assert_eq!(tally.len(), said.len());
        for (id, (skips, late, after)) in &tally {
            assert_eq!(*skips, said[id]["skips"].as_i64().unwrap());
            assert_eq!(*late, said[id]["lateSkips"].as_i64().unwrap());
            assert_eq!(*after, said[id]["skippedAfter"].as_f64());
        }
        for case in space["kinds"].as_array().unwrap() {
            let kind = match skip_kind(case[0].as_f64().unwrap(), case[1].as_f64()) {
                SkipKind::Flicked => "flicked",
                SkipKind::Early => "early",
                SkipKind::Late => "late",
            };
            assert_eq!(kind, case[2].as_str().unwrap(), "{case}");
        }
        for case in space["before"].as_array().unwrap() {
            let at = months_before(&calendar, case[0].as_i64().unwrap(), case[1].as_i64().unwrap() as i32);
            assert_eq!(at, case[2].as_i64().unwrap(), "{case}");
        }
        for case in space["often"].as_array().unwrap() {
            assert_eq!(skipped_often(&heard(&case[0])), case[1].as_bool().unwrap());
        }
    }

    /// The history and the lists read as the phone reads them, from the same made-up rows.
    #[test]
    fn reads_the_history_as_the_phone_does() {
        let data = data();
        let shared = super::super::merge::tests::filled(&data["history"]);
        let listening = read_listening(&shared).unwrap();
        let said = data["history"]["listening"].as_object().unwrap();
        assert_eq!(listening.len(), said.len());
        for (id, heard_said) in said {
            assert_eq!(listening[id], heard(heard_said), "{id}");
        }
        let lists = read_lists(&shared).unwrap();
        let said = data["history"]["lists"].as_object().unwrap();
        assert_eq!(lists.len(), said.len());
        for (id, held) in said {
            let names: Vec<String> = serde_json::from_value(held["names"].clone()).unwrap();
            assert_eq!(lists[id], ListsOf { favorite: held["favorite"].as_bool().unwrap(), names }, "{id}");
        }
    }
}

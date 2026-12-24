//! A period's tapes on cards of their own at the end of the recap, out of the music's: the
//! phone's src/lib/stats/tapesRecap.ts, ported whole.

use std::collections::HashMap;

use serde::Serialize;

/// Where a tape had got to: listened to the end, so many episodes heard, or a share of the way.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Status {
    Finished,
    Episodes { count: usize },
    Progress { share: f64 },
}

/// One tape on a recap's cards of them; [sample] a part to take a cover from (TapeLine).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TapeLine {
    pub key: String,
    pub name: String,
    pub by: Option<String>,
    pub image: Option<String>,
    pub sample: String,
    pub seconds: f64,
    pub status: Option<Status>,
}

/// What a period's tapes come to (TapesRecap).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TapesRecap {
    pub seconds: f64,
    pub heard: usize,
    pub finished: usize,
    pub lines: Vec<TapeLine>,
}

/// Where a part was left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub position_sec: f64,
    pub duration_sec: f64,
    pub finished: bool,
}

/// A tape as the recap reads it: the library's group of it (TapeGroup), its parts by id.
pub struct Group<'a> {
    pub key: &'a str,
    pub show: bool,
    pub name: &'a str,
    pub by: Option<&'a str>,
    pub image: Option<&'a str>,
    pub parts: Vec<&'a str>,
}

/// A period's tapes (tapesRecapOf): [heard] each part's time listened in the period, [place_of]
/// where a part was left. Only tapes listened to in the period; nothing where there are none.
pub fn tapes_recap_of(groups: &[Group], heard: &HashMap<String, f64>, place_of: &dyn Fn(&str) -> Option<Place>) -> Option<TapesRecap> {
    let mut lines = Vec::new();
    for group in groups {
        let listened: Vec<&str> = group.parts.iter().copied().filter(|part| heard.get(*part).copied().unwrap_or(0.0) > 0.0).collect();
        let Some(first) = listened.first() else { continue };
        let seconds = listened.iter().map(|part| heard.get(*part).copied().unwrap_or(0.0)).sum();
        lines.push(TapeLine {
            key: group.key.into(),
            name: group.name.into(),
            by: group.by.map(str::to_string),
            image: group.image.map(str::to_string),
            sample: (*first).into(),
            seconds,
            status: if group.show { Some(Status::Episodes { count: listened.len() }) } else { status_of(&group.parts, place_of) },
        });
    }
    if lines.is_empty() {
        return None;
    }
    lines.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    Some(TapesRecap {
        seconds: lines.iter().map(|line| line.seconds).sum(),
        heard: lines.len(),
        finished: lines.iter().filter(|line| line.status == Some(Status::Finished)).count(),
        lines,
    })
}

/// How far through its parts a tape is: finished where every part is, else the share of their
/// length heard (statusOf).
fn status_of(parts: &[&str], place_of: &dyn Fn(&str) -> Option<Place>) -> Option<Status> {
    let places: Vec<Option<Place>> = parts.iter().map(|part| place_of(part)).collect();
    if places.iter().all(|place| place.is_some_and(|place| place.finished)) {
        return Some(Status::Finished);
    }
    let (mut length, mut got) = (0.0, 0.0);
    for place in places.into_iter().flatten() {
        if place.duration_sec <= 0.0 || place.duration_sec.is_nan() {
            continue;
        }
        length += place.duration_sec;
        got += if place.finished { place.duration_sec } else { place.position_sec.min(place.duration_sec) };
    }
    (length > 0.0 && got > 0.0).then(|| Status::Progress { share: got / length })
}

//! What the recap's later cards say: the phone's src/lib/stats/recapMore.ts, ported whole. How
//! the period began and ended, the song played most in one day, the artists heard for the first
//! time, the album, the months, and what kind of listener the period makes of somebody; all of
//! it from the period's listens as they are (`heard_in`), a local day and month the calendar's,
//! who a credit names `names_on`'s.

use std::collections::{HashMap, HashSet};

use chrono::TimeZone;
use serde::{Deserialize, Serialize};

use super::report::{Hidden, hides_song};
use crate::credit::{Verdicts, names_on};
use crate::order::compare_names;
use crate::stats::artists::{CreditListens, RankBy, tally_artists};
use crate::stats::clock::Calendar;
use crate::stats::period::{PeriodId, Range};
use crate::text::{fold_for_match, plain_title};

/// One listen of the period, as `heard_in` reads it (HeardPlay).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HeardPlay {
    pub id: String,
    pub at: i64,
    pub seconds: f64,
    pub completed: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
}

/// When a credit, with the title it was heard under, was first heard at all (CreditFirst).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CreditFirst {
    pub artist: String,
    pub title: Option<String>,
    pub first: i64,
}

/// A song as a card names it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
}

/// The record a track is on, as the library has it (AlbumOf's answer).
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub key: String,
    pub name: String,
    pub artist: Option<String>,
}

/// What a card can measure a listener by, each a share of nought to one.
pub const MEASURES: [&str; 6] = ["night", "morning", "top", "replay", "fresh", "finished"];

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Measures {
    pub night: f64,
    pub morning: f64,
    pub top: f64,
    pub replay: f64,
    /// Only where there is listening from before the period to tell a new artist by.
    pub fresh: Option<f64>,
    pub finished: f64,
    pub plays: usize,
}

impl Measures {
    fn of(&self, measure: &str) -> Option<f64> {
        match measure {
            "night" => Some(self.night),
            "morning" => Some(self.morning),
            "top" => Some(self.top),
            "replay" => Some(self.replay),
            "fresh" => self.fresh,
            _ => Some(self.finished),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct First {
    pub song: Song,
    pub at: i64,
    pub last: Option<Last>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Last {
    #[serde(flatten)]
    pub song: Song,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Obsession {
    pub song: Song,
    pub day: i64,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NewFaces {
    pub count: usize,
    pub stuck: Option<Stuck>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stuck {
    pub name: String,
    pub seconds: f64,
    pub sample: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AlbumAfter {
    pub key: String,
    pub name: String,
    pub sample: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Album {
    pub name: String,
    pub artist: Option<String>,
    pub seconds: f64,
    pub plays: i64,
    pub tracks: usize,
    /// Its track listened to longest, for its cover.
    pub sample: String,
    /// The next albums, for their covers.
    pub rest: Vec<AlbumAfter>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Month {
    pub start: i64,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Months {
    pub months: Vec<Month>,
    pub peak: usize,
    pub song: Option<Song>,
    /// The month the period is still in, whose column is not the whole of it.
    pub going: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Chip {
    pub measure: &'static str,
    pub share: f64,
}

/// A song's cover ([sample]) or an artist ([name]) with a song to fall back on for a cover.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Picture {
    pub sample: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Listener {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub chips: Vec<Chip>,
    pub pictures: Vec<Picture>,
    /// On repeat, how many times its song was played in the one day it was played most.
    pub times: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct More {
    pub first: Option<First>,
    pub obsession: Option<Obsession>,
    pub new_faces: Option<NewFaces>,
    pub album: Option<Album>,
    pub months: Option<Months>,
    pub listener: Option<Listener>,
}

/// The fewest times a song has to be played in one day to be called an obsession.
pub const OBSESSION_LEAST: i64 = 3;
/// How much of the period's time a single record must have had, where only one of its songs was
/// played, to be its album.
pub const ALBUM_SHARE: f64 = 0.1;
/// How many albums are shown small after the first.
pub const ALBUMS_AFTER: usize = 4;
/// The fewest listens a period needs before it says what kind of listener it makes.
pub const LISTENER_LEAST_PLAYS: usize = 20;
/// The hours counted as night, 22:00 to 04:00, and as morning, 05:00 to 10:00.
const NIGHT: [i32; 6] = [22, 23, 0, 1, 2, 3];
const MORNING: [i32; 5] = [5, 6, 7, 8, 9];

/// Who a listen names (NamesOn): its credit's names and the guests in its title.
fn named(artist: &str, title: Option<&str>, verdicts: &Verdicts) -> Vec<String> {
    names_on(Some(artist), title, verdicts)
}

/// Midnight of the local day [at] is in (dayOf).
pub fn day_of<Z: TimeZone>(calendar: &Calendar<Z>, at: i64) -> i64 {
    calendar.with(at, |f| (f.hour, f.minute, f.second, f.milli) = (0, 0, 0, 0))
}

/// The song a listen was of, under the name it goes by now where the library still has it.
fn song_of(play: &HeardPlay, now: &dyn Fn(&str) -> Option<(String, Option<String>)>) -> Song {
    match now(&play.id) {
        Some((title, artist)) => Song { id: play.id.clone(), title, artist: artist.or_else(|| play.artist.clone()) },
        None => Song {
            id: play.id.clone(),
            title: plain_title(play.title.as_deref().unwrap_or(""), play.artist.as_deref()),
            artist: play.artist.clone(),
        },
    }
}

/// The first listen of the period and the last, of songs not kept off the recap; the last left
/// out where it is the same song as the first (firstAndLast).
pub fn first_and_last<'a>(plays: &'a [HeardPlay], shown: &dyn Fn(&HeardPlay) -> bool) -> Option<(&'a HeardPlay, Option<&'a HeardPlay>)> {
    let mut first: Option<&HeardPlay> = None;
    let mut last: Option<&HeardPlay> = None;
    for play in plays {
        if !shown(play) {
            continue;
        }
        if first.is_none_or(|first| play.at < first.at) {
            first = Some(play);
        }
        if last.is_none_or(|last| play.at >= last.at) {
            last = Some(play);
        }
    }
    let first = first?;
    Some((first, last.filter(|last| last.id != first.id)))
}

/// The song played the most times within one local day, and that day (obsessionOf): the more
/// time listened breaking a tie, then the earlier day. Nothing under [OBSESSION_LEAST].
pub fn obsession_of<'a, Z: TimeZone>(
    calendar: &Calendar<Z>,
    plays: &'a [HeardPlay],
    shown: &dyn Fn(&HeardPlay) -> bool,
) -> Option<(&'a HeardPlay, i64, i64)> {
    // In the order first met, as a Map keeps them.
    let mut days: Vec<(&HeardPlay, i64, i64, f64)> = Vec::new();
    let mut at: HashMap<(i64, &str), usize> = HashMap::new();
    for play in plays {
        if !shown(play) {
            continue;
        }
        let day = day_of(calendar, play.at);
        let index = *at.entry((day, play.id.as_str())).or_insert_with(|| {
            days.push((play, day, 0, 0.0));
            days.len() - 1
        });
        days[index].2 += 1;
        days[index].3 += play.seconds;
    }
    let mut best: Option<(&HeardPlay, i64, i64, f64)> = None;
    for one in days {
        let better = match best {
            None => true,
            Some(b) => one.2 > b.2 || (one.2 == b.2 && (one.3 > b.3 || (one.3 == b.3 && one.1 < b.1))),
        };
        if better {
            best = Some(one);
        }
    }
    best.filter(|b| b.2 >= OBSESSION_LEAST).map(|(play, day, count, _)| (play, day, count))
}

/// When each artist was first heard, by their folded name, from when each credit was
/// (firstHeardByName): a credit of two is the first listen of both.
pub fn first_heard_by_name(firsts: &[CreditFirst], verdicts: &Verdicts) -> HashMap<String, i64> {
    let mut out: HashMap<String, i64> = HashMap::new();
    for row in firsts {
        for name in named(&row.artist, row.title.as_deref(), verdicts) {
            let key = fold_for_match(&name);
            if key.is_empty() {
                continue;
            }
            let known = out.entry(key).or_insert(row.first);
            if row.first < *known {
                *known = row.first;
            }
        }
    }
    out
}

/// The period's listens as a chart of artists wants them: one row a credit, title and track,
/// in the order first met (creditListens).
fn credit_listens(plays: &[HeardPlay]) -> Vec<CreditListens> {
    let mut rows: Vec<CreditListens> = Vec::new();
    let mut at: HashMap<(&str, &str, &str), usize> = HashMap::new();
    for play in plays {
        let Some(artist) = play.artist.as_deref() else { continue };
        let key = (artist, play.title.as_deref().unwrap_or(""), play.id.as_str());
        let index = *at.entry(key).or_insert_with(|| {
            rows.push(CreditListens { artist: artist.into(), title: play.title.clone(), track_id: play.id.clone(), plays: 0, seconds: 0.0 });
            rows.len() - 1
        });
        rows[index].plays += 1;
        rows[index].seconds += play.seconds;
    }
    rows
}

/// Whether anything was heard before [range] began.
fn has_before(firsts: &HashMap<String, i64>, range: Range) -> bool {
    firsts.values().any(|&first| first < range.since)
}

/// How many artists were heard for the first time ever in [range], and of them the one
/// listened to longest, not one kept off the recap (newFacesOf).
pub fn new_faces_of(
    plays: &[HeardPlay],
    firsts: &HashMap<String, i64>,
    range: Range,
    verdicts: &Verdicts,
    hidden_artist: &dyn Fn(&str) -> bool,
) -> Option<NewFaces> {
    if !has_before(firsts, range) {
        return None;
    }
    let is_new = |key: &str| firsts.get(key).is_some_and(|&first| first >= range.since && first < range.until);
    let tally = tally_artists(&credit_listens(plays), verdicts, usize::MAX, RankBy::Time);
    let fresh: Vec<_> = tally.iter().filter(|artist| is_new(&fold_for_match(&artist.key))).collect();
    if fresh.is_empty() {
        return None;
    }
    let stuck = fresh.iter().find(|artist| !hidden_artist(&artist.key));
    Some(NewFaces {
        count: fresh.len(),
        stuck: stuck.map(|artist| Stuck { name: artist.label.clone(), seconds: artist.total_seconds, sample: artist.sample.clone() }),
    })
}

/// The record listened to longest, with its songs that the library still has (albumOfPeriod):
/// the first only where more than one of its songs was played, or where the one had a real
/// share of the period ([ALBUM_SHARE]).
pub fn album_of_period(plays: &[HeardPlay], album_of: &dyn Fn(&str) -> Option<Record>, shown: &dyn Fn(&HeardPlay) -> bool) -> Option<Album> {
    struct Running {
        key: String,
        name: String,
        artist: Option<String>,
        seconds: f64,
        plays: i64,
        tracks: Vec<(String, f64)>,
    }
    let mut albums: Vec<Running> = Vec::new();
    let mut total = 0.0;
    for play in plays {
        total += play.seconds;
        if !shown(play) {
            continue;
        }
        let Some(album) = album_of(&play.id) else { continue };
        let index = match albums.iter().position(|running| running.key == album.key) {
            Some(index) => index,
            None => {
                albums.push(Running { key: album.key, name: album.name, artist: album.artist, seconds: 0.0, plays: 0, tracks: Vec::new() });
                albums.len() - 1
            }
        };
        let now = &mut albums[index];
        now.seconds += play.seconds;
        now.plays += 1;
        match now.tracks.iter_mut().find(|(id, _)| *id == play.id) {
            Some(track) => track.1 += play.seconds,
            None => now.tracks.push((play.id.clone(), play.seconds)),
        }
    }
    albums.sort_by(|a, b| {
        b.seconds.total_cmp(&a.seconds).then(b.plays.cmp(&a.plays)).then_with(|| compare_names(&a.name, &b.name))
    });
    let top = albums.first()?;
    if !(top.tracks.len() >= 2 || (total > 0.0 && top.seconds / total >= ALBUM_SHARE)) {
        return None;
    }
    let sample_of = |album: &Running| {
        let mut tracks = album.tracks.clone();
        tracks.sort_by(|a, b| b.1.total_cmp(&a.1));
        tracks[0].0.clone()
    };
    Some(Album {
        name: top.name.clone(),
        artist: top.artist.clone(),
        seconds: top.seconds,
        plays: top.plays,
        tracks: top.tracks.len(),
        sample: sample_of(top),
        rest: albums.iter().skip(1).take(ALBUMS_AFTER).map(|album| AlbumAfter { key: album.key.clone(), name: album.name.clone(), sample: sample_of(album) }).collect(),
    })
}

/// Twelve calendar months of time listened, ending with the month [range] ends in or that of
/// [at] where the range runs on past it, never from before the month the range begins in; the
/// busiest, and its song listened to longest (monthsOf). Nothing under two months heard.
pub fn months_of<'a, Z: TimeZone>(
    calendar: &Calendar<Z>,
    plays: &'a [HeardPlay],
    range: Range,
    at: i64,
    shown: &dyn Fn(&HeardPlay) -> bool,
) -> Option<(Vec<Month>, usize, Option<&'a HeardPlay>, Option<usize>)> {
    let month_of = |when: i64| {
        let f = calendar.fields(when);
        calendar.make(f.year, f.month, 1, 0, 0, 0, 0)
    };
    let end = calendar.fields(month_of((range.until - 1).min(at)));
    let mut start = calendar.make(end.year, end.month - 11, 1, 0, 0, 0, 0);
    let since = month_of(range.since);
    if since > start {
        start = since;
    }
    let first = calendar.fields(start);
    let mut months: Vec<Month> =
        (0..12).map(|index| Month { start: calendar.make(first.year, first.month + index, 1, 0, 0, 0, 0), seconds: 0.0 }).collect();
    let index = |when: i64| {
        let date = calendar.fields(when);
        i64::from(date.year - first.year) * 12 + i64::from(date.month - first.month)
    };
    for play in plays {
        let at = index(play.at);
        if (0..12).contains(&at) {
            months[at as usize].seconds += play.seconds;
        }
    }
    if months.iter().filter(|month| month.seconds > 0.0).count() < 2 {
        return None;
    }
    let mut peak = 0;
    for at in 1..12 {
        if months[at].seconds > months[peak].seconds {
            peak = at;
        }
    }
    let mut songs: Vec<(&HeardPlay, f64)> = Vec::new();
    for play in plays {
        if index(play.at) != peak as i64 || !shown(play) {
            continue;
        }
        match songs.iter_mut().find(|(song, _)| song.id == play.id) {
            Some(song) => song.1 += play.seconds,
            None => songs.push((play, play.seconds)),
        }
    }
    songs.sort_by(|a, b| b.1.total_cmp(&a.1));
    let going = (at < range.until).then(|| index(at)).filter(|going| (0..12).contains(going)).map(|going| going as usize);
    Some((months, peak, songs.first().map(|(play, _)| *play), going))
}

fn hour_of<Z: TimeZone>(calendar: &Calendar<Z>, at: i64) -> i32 {
    calendar.fields(at).hour
}

/// What a period's listening is like, each a share of nought to one (measuresOf).
pub fn measures_of<Z: TimeZone>(
    calendar: &Calendar<Z>,
    plays: &[HeardPlay],
    verdicts: &Verdicts,
    is_new: Option<&dyn Fn(&str) -> bool>,
) -> Measures {
    let (mut total, mut night, mut morning, mut fresh, mut replays, mut finished) = (0.0, 0.0, 0.0, 0.0, 0usize, 0usize);
    let mut seen: HashSet<(i64, &str)> = HashSet::new();
    for play in plays {
        total += play.seconds;
        let hour = hour_of(calendar, play.at);
        if NIGHT.contains(&hour) {
            night += play.seconds;
        }
        if MORNING.contains(&hour) {
            morning += play.seconds;
        }
        if !seen.insert((day_of(calendar, play.at), play.id.as_str())) {
            replays += 1;
        }
        if play.completed != 0 {
            finished += 1;
        }
        if let (Some(is_new), Some(artist)) = (is_new, play.artist.as_deref())
            && named(artist, play.title.as_deref(), verdicts).iter().any(|name| is_new(&fold_for_match(name)))
        {
            fresh += play.seconds;
        }
    }
    let top = tally_artists(&credit_listens(plays), verdicts, 1, RankBy::Time).first().map_or(0.0, |artist| artist.total_seconds);
    let share = |part: f64| if total > 0.0 { part / total } else { 0.0 };
    let count = plays.len();
    Measures {
        night: share(night),
        morning: share(morning),
        top: share(top),
        replay: if count > 0 { replays as f64 / count as f64 } else { 0.0 },
        finished: if count > 0 { finished as f64 / count as f64 } else { 0.0 },
        fresh: is_new.map(|_| share(fresh)),
        plays: count,
    }
}

/// How far [value] is from what most listeners' is ([usual]) towards the line that names a kind
/// ([line]): nought at the usual, one at the line, either side of it (beyond).
fn beyond(value: f64, usual: f64, line: f64) -> f64 {
    ((value - usual) / (line - usual)).max(0.0)
}

/// How strong the strongest kind must be to be named: half the way from the usual (NAMED_FROM).
const NAMED_FROM: f64 = 0.5;

/// Each kind of listener, the measure it is known by, and how strongly a period is that kind
/// (RULES), in the order of how much each says.
const RULES: [(&str, &str, fn(&Measures) -> f64); 7] = [
    ("night", "night", |m| beyond(m.night, 0.1, 0.3)),
    ("early", "morning", |m| beyond(m.morning, 0.1, 0.35)),
    ("devoted", "top", |m| beyond(m.top, 0.08, 0.25)),
    ("repeat", "replay", |m| beyond(m.replay, 0.1, 0.35)),
    ("explorer", "fresh", |m| m.fresh.map_or(0.0, |fresh| beyond(fresh, 0.1, 0.3))),
    ("restless", "finished", |m| beyond(m.finished, 0.82, 0.6)),
    ("whole", "finished", |m| beyond(m.finished, 0.82, 0.95)),
];

/// How telling a measure is: the strongest any kind known by it makes of it.
fn telling_of(measure: &str, m: &Measures) -> f64 {
    RULES.iter().filter(|rule| rule.1 == measure).map(|rule| rule.2(m)).fold(0.0, f64::max)
}

/// The kind of listener [m] makes, and three measures for its chips: its own first, then the two
/// that say most after it (listenerOf). Nothing under [LISTENER_LEAST_PLAYS] listens.
pub fn listener_of(m: &Measures) -> Option<(&'static str, Vec<Chip>)> {
    if m.plays < LISTENER_LEAST_PLAYS {
        return None;
    }
    let mut best: Option<&(&str, &str, fn(&Measures) -> f64)> = None;
    let mut strongest = NAMED_FROM;
    for rule in &RULES {
        let score = rule.2(m);
        // The first listed wins a tie.
        if score >= strongest && (best.is_none() || score > strongest) {
            best = Some(rule);
            strongest = score;
        }
    }
    let mut others: Vec<&'static str> =
        MEASURES.iter().copied().filter(|&measure| best.is_none_or(|best| best.1 != measure) && m.of(measure).is_some()).collect();
    others.sort_by(|a, b| telling_of(b, m).total_cmp(&telling_of(a, m)));
    let chosen: Vec<&'static str> = match best {
        Some(best) => std::iter::once(best.1).chain(others.into_iter().take(2)).collect(),
        None => others.into_iter().take(3).collect(),
    };
    Some((best.map_or("allRounder", |best| best.0), chosen.into_iter().map(|measure| Chip { measure, share: m.of(measure).unwrap_or(0.0) }).collect()))
}

/// The later cards, each switched on or off on the recap's page (MORE_CARDS).
pub const MORE_CARDS: [&str; 6] = ["first", "obsession", "newFaces", "album", "months", "listener"];

/// What the later cards are made from (recapMoreOf's input).
pub struct MoreInput<'a> {
    pub plays: &'a [HeardPlay],
    pub firsts: &'a [CreditFirst],
    pub range: Range,
    pub at: i64,
    pub period: PeriodId,
    pub verdicts: &'a Verdicts,
    pub album_of: &'a dyn Fn(&str) -> Option<Record>,
    pub now: &'a dyn Fn(&str) -> Option<(String, Option<String>)>,
    pub hidden: &'a Hidden,
}

/// Everything the later cards say (recapMoreOf): what is hidden is kept off what the cards name,
/// as off the charts, while every measure still counts it.
pub fn recap_more_of<Z: TimeZone>(calendar: &Calendar<Z>, input: &MoreInput) -> More {
    let hides = hides_song(input.hidden);
    let shown = |play: &HeardPlay| !hides(&play.id, play.artist.as_deref());
    let hidden_names: HashSet<String> = input.hidden.artists.iter().map(|name| fold_for_match(name)).collect();
    let firsts = first_heard_by_name(input.firsts, input.verdicts);
    let before = has_before(&firsts, input.range);
    let range = input.range;
    let is_new = |key: &str| firsts.get(key).is_some_and(|&first| first >= range.since && first < range.until);
    let new_test: Option<&dyn Fn(&str) -> bool> = if before { Some(&is_new) } else { None };

    let kind = listener_of(&measures_of(calendar, input.plays, input.verdicts, new_test));
    let hidden_artist = |name: &str| hidden_names.contains(&fold_for_match(name));
    let ends = first_and_last(input.plays, &shown);
    let obsession = obsession_of(calendar, input.plays, &shown);
    let months = matches!(input.period, PeriodId::Year | PeriodId::All)
        .then(|| months_of(calendar, input.plays, input.range, input.at, &shown))
        .flatten();
    More {
        first: ends.map(|(first, last)| First {
            song: song_of(first, input.now),
            at: first.at,
            last: last.map(|last| Last { song: song_of(last, input.now), at: last.at }),
        }),
        obsession: obsession.map(|(play, day, count)| Obsession { song: song_of(play, input.now), day, count }),
        new_faces: new_faces_of(input.plays, &firsts, input.range, input.verdicts, &hidden_artist),
        album: album_of_period(input.plays, input.album_of, &shown),
        months: months.map(|(months, peak, play, going)| Months { months, peak, song: play.map(|play| song_of(play, input.now)), going }),
        listener: with_pictures(calendar, kind, input.plays, &shown, input.verdicts, &hidden_artist, new_test),
    }
}

/// The [many] songs listened to longest among [plays] that pass [where_], by id (topSongs).
fn top_songs(plays: &[HeardPlay], where_: &dyn Fn(&HeardPlay) -> bool, many: usize) -> Vec<String> {
    let mut time: Vec<(&str, f64)> = Vec::new();
    for play in plays.iter().filter(|play| where_(play)) {
        match time.iter_mut().find(|(id, _)| *id == play.id) {
            Some(song) => song.1 += play.seconds,
            None => time.push((&play.id, play.seconds)),
        }
    }
    time.sort_by(|a, b| b.1.total_cmp(&a.1));
    time.into_iter().take(many).map(|(id, _)| id.to_string()).collect()
}

/// The kind of listener with the pictures its card draws, each from the period itself
/// (withPictures); the song heard longest where its own has none.
pub fn with_pictures<Z: TimeZone>(
    calendar: &Calendar<Z>,
    kind: Option<(&'static str, Vec<Chip>)>,
    plays: &[HeardPlay],
    shown: &dyn Fn(&HeardPlay) -> bool,
    verdicts: &Verdicts,
    hidden_artist: &dyn Fn(&str) -> bool,
    is_new: Option<&dyn Fn(&str) -> bool>,
) -> Option<Listener> {
    let (kind, chips) = kind?;
    let songs = |where_: &dyn Fn(&HeardPlay) -> bool, many: usize| -> Vec<Picture> {
        top_songs(plays, &|play| shown(play) && where_(play), many).into_iter().map(|sample| Picture { sample: Some(sample), name: None }).collect()
    };
    let artists = |where_: &dyn Fn(&str) -> bool, many: usize| -> Vec<Picture> {
        tally_artists(&credit_listens(plays), verdicts, usize::MAX, RankBy::Time)
            .into_iter()
            .filter(|artist| !hidden_artist(&artist.key) && where_(&fold_for_match(&artist.key)))
            .take(many)
            .map(|artist| Picture { sample: artist.sample, name: Some(artist.label) })
            .collect()
    };
    let all = |_: &HeardPlay| true;
    let in_hours = |hours: &'static [i32]| move |play: &HeardPlay| hours.contains(&hour_of(calendar, play.at));
    let mut times = None;
    let pictures = match kind {
        "night" => songs(&in_hours(&NIGHT), 1),
        "early" => songs(&in_hours(&MORNING), 1),
        "devoted" => artists(&|_| true, 1),
        "repeat" => match obsession_of(calendar, plays, shown) {
            Some((play, _, count)) => {
                times = Some(count);
                vec![Picture { sample: Some(play.id.clone()), name: None }]
            }
            None => songs(&all, 1),
        },
        "explorer" => match is_new {
            Some(is_new) => artists(is_new, 3),
            None => songs(&all, 3),
        },
        "restless" => songs(&all, 4),
        "whole" => songs(&all, 1),
        _ => songs(&all, 9),
    };
    let pictures = if pictures.is_empty() { songs(&all, 1) } else { pictures };
    Some(Listener { kind, chips, pictures, times })
}

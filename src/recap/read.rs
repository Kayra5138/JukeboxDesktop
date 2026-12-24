//! What a recap is made from, read from the database the phone and the desktop share: the
//! phone's db/recapQueries.ts (heardIn, firstHeardByCredit), tapesHeardIn, and its ReportViewer's
//! readings of the period (the music without the tapes, the tapes on their own), with the
//! recap's own choices under the phone's keys (recapSettings.ts). All of it on a thread of its
//! own, by one clock.

use std::collections::HashMap;

use chrono::TimeZone;
use rusqlite::{Connection, params_from_iter};
use rusqlite::types::Value;

use super::more::{self, CreditFirst, HeardPlay, More, MoreInput, Record};
use super::report::{self, Card, Colours, Hidden, Input, Look, Size};
use super::tapes::{self, Group, Place, TapesRecap};
use super::ground::{listening_stripes, stripe_of};
use crate::credit::Verdicts;
use crate::library::Track;
use crate::stats::artists::RankBy;
use crate::stats::clock::Calendar;
use crate::stats::history::{self, Summary, leaving_out};
#[cfg(any(test, feature = "testing"))]
use crate::stats::history::TopEntry;
use crate::stats::period::{PeriodId, Range, Which};

/// How many of each chart are read: ten shown at most, and room for some to be hidden (CHART_MOST).
const CHART_MOST: usize = 30;
/// How many of the most played are looked through for the wall of covers (WALL_LOOK).
const WALL_LOOK: i64 = 80;

/// Every listen of [range] with its track, in the order they began, [skip]'s left out (heardIn).
pub fn heard_in(database: &Connection, range: Range, skip: &[String]) -> rusqlite::Result<Vec<HeardPlay>> {
    let (out, values) = leaving_out(skip, "track_id");
    let mut query = database.prepare(&format!(
        "SELECT track_id AS id, started_at AS at, seconds_played AS seconds, completed, title, artist
         FROM plays WHERE started_at >= ? AND started_at < ?{out}
         ORDER BY started_at, id"
    ))?;
    let mut all = vec![Value::Integer(range.since), Value::Integer(range.until)];
    all.extend(values);
    query
        .query_map(params_from_iter(all), |row| {
            Ok(HeardPlay {
                id: row.get(0)?,
                at: row.get(1)?,
                seconds: row.get(2)?,
                completed: row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                title: row.get(4)?,
                artist: row.get(5)?,
            })
        })?
        .collect()
}

/// When each credit, with the title it was heard under, was first listened to at all
/// (firstHeardByCredit): one row a song, over the whole history.
pub fn first_heard_by_credit(database: &Connection, skip: &[String]) -> rusqlite::Result<Vec<CreditFirst>> {
    let (out, values) = leaving_out(skip, "track_id");
    let mut query = database.prepare(&format!(
        "SELECT artist, title, MIN(started_at) AS first
         FROM plays WHERE artist IS NOT NULL{out}
         GROUP BY artist, title"
    ))?;
    query
        .query_map(params_from_iter(values), |row| Ok(CreditFirst { artist: row.get(0)?, title: row.get(1)?, first: row.get(2)? }))?
        .collect()
}

/// Each tape part's time listened in [range] (tapesHeardIn).
pub fn tapes_heard_in(database: &Connection, range: Range) -> rusqlite::Result<HashMap<String, f64>> {
    let mut query = database.prepare(
        "SELECT track_id AS id, COUNT(*) AS plays, SUM(seconds_played) AS seconds
         FROM tape_listens WHERE started_at >= ? AND started_at < ?
         GROUP BY track_id",
    )?;
    query.query_map([range.since, range.until], |row| Ok((row.get::<_, String>(0)?, row.get::<_, f64>(2)?)))?.collect()
}

/// The recap's own choices, under the phone's keys (recapSettings.ts), each as it comes where
/// none was made.
pub struct Choices {
    pub rank: RankBy,
    pub look: Look,
    pub tapes: bool,
    /// Whether an artist is drawn by a photograph, which brings its credit with it, or by a cover.
    pub photos: bool,
    pub headings: HashMap<String, String>,
    pub hidden: Hidden,
    pub cards_on: HashMap<String, bool>,
}

/// The choices as kept in [shared]; [accent] the theme's, for a field with no colour of its own.
pub fn choices(shared: &Connection, accent: &str) -> Choices {
    let read = |key: &str| -> Option<String> {
        shared.query_row("SELECT value FROM settings WHERE key = ?1", [format!("recap:{key}")], |row| row.get(0)).ok()
    };
    let on = |key: &str, otherwise: bool| match read(key).as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => otherwise,
    };
    let wall = match read("wall").as_deref() {
        Some("off") => 0.0,
        Some("faint") => 0.1,
        Some("strong") => 0.3,
        _ => 0.18,
    };
    let colours = match read("colours").as_deref() {
        Some("palette") => Colours::Palette,
        // The theme's accent darkened toward the top, three stops white writing reads on.
        Some("theme") => Colours::Theme(super::palette::legible_stops(&[
            super::colour::mix(accent, "#000000", 0.7),
            super::colour::mix(accent, "#000000", 0.4),
            accent.to_string(),
        ])),
        _ => Colours::Cover,
    };
    let backdrop = read("backdrop").and_then(|kept| report::GROUNDS.iter().find(|ground| **ground == kept).copied()).unwrap_or("gradient");
    let look = Look {
        hours: read("time").as_deref() == Some("hours"),
        plays: on("plays", false),
        minutes: on("minutes", true),
        rows: if read("rows").as_deref() == Some("10") { 10 } else { report::RANKED },
        wall,
        name: on("name", true),
        date: on("date", true),
        home: on("home", true),
        colours,
        accent: accent.to_string(),
        backdrop,
        size: read("size").and_then(|size| Size::named(&size)).unwrap_or(Size::Story),
        totals: on("totals", false),
        compare: on("compare", false),
        daily: on("daily", true),
    };
    let headings: HashMap<String, String> = read("headings").and_then(|kept| serde_json::from_str(&kept).ok()).unwrap_or_default();
    let hidden = read("hidden")
        .and_then(|kept| serde_json::from_str::<serde_json::Value>(&kept).ok())
        .map(|kept| Hidden {
            tracks: kept["songs"].as_array().into_iter().flatten().filter_map(|song| song["id"].as_str().map(str::to_string)).collect(),
            artists: kept["artists"].as_array().into_iter().flatten().filter_map(|name| name.as_str().map(str::to_string)).collect(),
        })
        .unwrap_or_default();
    let cards_on = more::MORE_CARDS.iter().map(|card| (card.to_string(), on(card, true))).collect();
    Choices {
        rank: if read("rank").as_deref() == Some("plays") { RankBy::Plays } else { RankBy::Time },
        look,
        tapes: on("tapes", true),
        photos: on("photos", true),
        headings,
        hidden,
        cards_on,
    }
}

/// Everything a recap of one period is: its cards, and what its grounds and covers need.
pub struct Recap {
    pub cards: Vec<Card>,
    pub look: Look,
    /// The period, said once at the foot of each card.
    pub stamp: String,
    /// The seconds heard in each stripe of the period, for the stripes and the wave.
    pub stripes: Vec<f64>,
    /// What each song the cards name was last called, for a cover where its file has gone.
    pub names: HashMap<String, (String, Option<String>)>,
    /// Whether the artists are drawn by their photographs.
    pub photos: bool,
}

/// The recap of [id] read as [which] at [at], from [shared] and the library's [tracks] (the music
/// folder [root] tells the tapes apart).
pub fn recap<Z: TimeZone>(
    shared: &Connection,
    calendar: &Calendar<Z>,
    (id, which, at): (PeriodId, Which, i64),
    tracks: &[Track],
    root: &str,
    accent: &str,
) -> rusqlite::Result<Recap> {
    let choices = choices(shared, accent);
    let range = calendar.range_of(id, at, which);
    let earlier = calendar.previous_range(id, at, which);
    let verdicts = Verdicts::read(shared);
    let first = history::first_play_at(shared)?;
    // The tapes are kept out of every card but their own.
    let tape_parts: Vec<&Track> = tracks.iter().filter(|track| crate::library::is_tape(&track.folder, root)).collect();
    let skip: Vec<String> = tape_parts.iter().map(|track| track.id.clone()).collect();

    let by = choices.rank;
    let summary = history::summarize(shared, range, &verdicts, &skip)?;
    let before: Option<Summary> = earlier.map(|earlier| history::summarize(shared, earlier, &verdicts, &skip)).transpose()?;
    let heard = heard_in(shared, range, &skip)?;
    let listens: Vec<_> = heard.iter().map(|play| crate::stats::period::Listen { at: play.at, seconds: play.seconds, completed: play.completed }).collect();
    let library: HashMap<&str, &Track> = tracks.iter().map(|track| (track.id.as_str(), track)).collect();
    let now = |id: &str| library.get(id).map(|track| (track.title.clone(), track.artist.clone()));
    let tracks_read = report::named_now(history::top_tracks(shared, CHART_MOST as i64, range, by, &skip)?, &now);
    let artists = history::top_artists(shared, CHART_MOST, range, by, &verdicts, &skip)?;
    let genres = history::top_genres(shared, CHART_MOST as i64, range, by, &skip)?;
    let played = history::top_tracks(shared, WALL_LOOK, range, RankBy::Plays, &[])?;
    let firsts = if id == PeriodId::All { Vec::new() } else { first_heard_by_credit(shared, &skip)? };

    // The wall: one cover to an album, as many as a wall the shape of the cards holds.
    let album_key = |id: &str| {
        library.get(id).and_then(|track| {
            let album = track.album.as_deref()?;
            Some(format!("{}\u{1}{album}", track.album_artist.as_deref().or(track.artist.as_deref()).unwrap_or("")))
        })
    };
    let (width, height) = choices.look.size.pixels();
    let wall = report::wall_of(
        &played.iter().map(|entry| entry.sample.clone().unwrap_or_else(|| entry.key.clone())).filter(|id| !skip.contains(id)).collect::<Vec<_>>(),
        &album_key,
        3 * report::wall_rows(f64::from(height) / f64::from(width)),
    );
    let album_of = |id: &str| {
        let track = library.get(id)?;
        let name = track.album.clone()?;
        let artist = track.album_artist.clone().or_else(|| track.artist.clone());
        Some(Record { key: crate::albums::album_key(&name, artist.as_deref()), name, artist })
    };
    let more: More = more::recap_more_of(
        calendar,
        &MoreInput { plays: &heard, firsts: &firsts, range, at, period: id, verdicts: &verdicts, album_of: &album_of, now: &now, hidden: &choices.hidden },
    );
    let tapes_read: Option<TapesRecap> = if choices.tapes { tapes_of(shared, range, &tape_parts, root) } else { None };
    let buckets = calendar.buckets_of(id, at, first, which);
    let days = calendar.counted_days(&buckets, at, first);
    let cards = report::build_report(
        calendar,
        &Input {
            period: id,
            which,
            at,
            summary: &summary,
            before: before.as_ref(),
            listens: &listens,
            tracks: &tracks_read,
            artists: &artists,
            genres: &genres,
            days,
            rank_by: by,
            look: &choices.look,
            headings: &choices.headings,
            hidden: &choices.hidden,
            tapes: tapes_read.as_ref(),
            more: Some(&more),
            cards_on: &choices.cards_on,
            wall: &wall,
        },
    );
    // What the songs on the cards were called when last played, newest last.
    let mut names: HashMap<String, (String, Option<String>)> = HashMap::new();
    for play in &heard {
        names.insert(play.id.clone(), (play.title.clone().unwrap_or_default(), play.artist.clone()));
    }
    for entry in played.iter().chain(&tracks_read) {
        names.insert(entry.key.clone(), (entry.label.clone(), entry.detail.clone()));
    }
    Ok(Recap {
        cards,
        stripes: listening_stripes(calendar, &listens, range, stripe_of(id), at),
        stamp: calendar.title_of(id, at, which),
        look: choices.look,
        names,
        photos: choices.photos,
    })
}

/// The period's tapes: the library's groups of them, as the Tapes view has them, with their time
/// listened in [range] and where each part was left.
fn tapes_of(shared: &Connection, range: Range, parts: &[&Track], root: &str) -> Option<TapesRecap> {
    let heard = tapes_heard_in(shared, range).ok()?;
    if heard.is_empty() {
        return None;
    }
    let followed = crate::tapes::shows::subscriptions(shared);
    let series = crate::tapes::shows::series_by_folder(&followed, root);
    let owned: Vec<Track> = parts.iter().map(|track| (*track).clone()).collect();
    let groups = crate::tapes::tape_groups_of(&owned, |track| crate::tapes::shows::series_of(&track.folder, &series).cloned());
    let places = crate::tapes::places::Places::open(&crate::places::tape_places());
    let keys: Vec<String> = groups.iter().map(|group| format!("{:?}:{}", group.kind, group.name)).collect();
    let read: Vec<Group> = groups
        .iter()
        .zip(&keys)
        .map(|(group, key)| Group {
            key,
            show: group.kind == crate::tapes::Kind::Show,
            name: &group.name,
            by: group.by.as_deref(),
            image: None,
            parts: group.parts.iter().map(|part| part.id.as_str()).collect(),
        })
        .collect();
    let place_of = |id: &str| {
        places.get(id).map(|place| Place { position_sec: place.position_sec(), duration_sec: place.duration_sec(), finished: place.finished })
    };
    tapes::tapes_recap_of(&read, &heard, &place_of)
}

/// The chart entries as the tests read them from the phone's JSON.
#[cfg(any(test, feature = "testing"))]
pub fn entry_of(value: &serde_json::Value) -> TopEntry {
    TopEntry {
        key: value["key"].as_str().unwrap().into(),
        label: value["label"].as_str().unwrap_or("").into(),
        detail: value["detail"].as_str().map(str::to_string),
        play_count: value["playCount"].as_i64().unwrap(),
        total_seconds: value["totalSeconds"].as_f64().unwrap(),
        sample: value["sample"].as_str().map(str::to_string),
    }
}

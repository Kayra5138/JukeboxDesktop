//! The Tracks view's shelves, the phone's components/looks/Shelves.tsx carried whole: rows of
//! covers over the list to choose from without knowing what is wanted. What came in last, what is
//! usually played at this hour, what has been on repeat this month, what has not been heard in a
//! while, what has never been, and the library's biggest genres; a shelf with fewer than three
//! songs is left out. The listens they are made from are the phone's shelfListens (db/history.ts),
//! read again only when a listen has been written or taken away, or the hour or the day has
//! changed (Shelves.tsx's `listensNow`, `playsMark`). Whether the Tracks view has them is its look
//! (looks/shared.tsx: TRACK_LOOKS, under the phone's `library:tracksLook`). Held to the phone's own
//! answers in data/shelves.json (scripts/export-phone.mjs). The shelves drawn are the window's
//! (crates/app/src/shelves.rs).

use std::collections::HashMap;

use chrono::TimeZone;
use rusqlite::Connection;

use crate::next::shuffle::{artist_key, spread_shuffle};
use crate::stats::clock::Calendar;
use crate::words::ShelfWords;

/// Where the phone keeps how the Tracks view is drawn (SETTINGS.libraryTracksLook).
pub const LOOK_SETTING: &str = "library:tracksLook";

/// The ways the Tracks view can be drawn (TRACK_LOOKS): the list, or the list with shelves of
/// covers over it. Either is pinched (Ctrl and the wheel) into a wall of covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TrackLook {
    #[default]
    List,
    Shelves,
}

pub const TRACK_LOOKS: [TrackLook; 2] = [TrackLook::List, TrackLook::Shelves];

impl TrackLook {
    /// Its word, as the phone writes it under [LOOK_SETTING] and the look button is named.
    pub fn word(self) -> &'static str {
        match self {
            TrackLook::List => "list",
            TrackLook::Shelves => "shelves",
        }
    }
}

/// The look a setting says (asTrackLook): anything it does not name is the list.
pub fn as_track_look(value: Option<&str>) -> TrackLook {
    TRACK_LOOKS.into_iter().find(|look| Some(look.word()) == value).unwrap_or_default()
}

/// The look after [look], round to the first (nextTrackLook): the look button.
pub fn next_track_look(look: TrackLook) -> TrackLook {
    let at = TRACK_LOOKS.iter().position(|one| *one == look).unwrap_or(0);
    TRACK_LOOKS[(at + 1) % TRACK_LOOKS.len()]
}

/// A day, in milliseconds (DAY).
const DAY: i64 = 24 * 60 * 60 * 1000;
/// How many songs a shelf holds at most (MANY).
pub const MANY: usize = 20;
/// How many covers a shelf has up before it is first scrolled (FIRST): as many as are seen, and
/// a few. Every cover of every shelf at once was some hundred and sixty pictures for a screen
/// that shows a dozen; once a shelf is scrolled, all of its covers are up and stay.
pub const FIRST: usize = 6;
/// A shelf has at least this many songs, or is not shown (`add`).
const LEAST: usize = 3;
/// How long ago a song was last heard for it to be "not heard in a while": two months.
const A_WHILE: i64 = 60 * DAY;
/// How far back "on repeat" looks: a month (listensNow's `30 * DAY`).
const A_MONTH: i64 = 30 * DAY;
/// How many genres have a shelf: the biggest three.
const GENRES: usize = 3;

/// What the shelves know of a song: who it is by, when it came, and its genre as a lookup or
/// somebody gave it (mergeMetadata's, none where the lookup found nothing), with its tags for
/// where it has none.
#[derive(Clone, Debug, Default)]
pub struct ShelfSong {
    pub id: String,
    pub artist: Option<String>,
    pub added_at: Option<i64>,
    pub genre: Option<String>,
    pub tags: Vec<String>,
}

/// The listens the shelves are made from (shelfListens): by song, how many were begun since a
/// month ago, and how many within an hour either side of the hour of the day on any day. A song
/// with neither is in neither.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listens {
    pub recent: HashMap<String, i64>,
    pub at_hour: HashMap<String, i64>,
}

/// One shelf: its key (`new`, `hour`, `repeat`, `while`, `never`, `genre:<name>`), its name in
/// the language in use, and its songs by their places in the songs it was made from, in its order.
#[derive(Clone, Debug, PartialEq)]
pub struct Shelf {
    pub key: String,
    pub name: String,
    pub songs: Vec<usize>,
}

/// The genre a song is shelved under (genreOf): its genre, else its first tag where it has no
/// genre at all (an empty one is a genre, and is none); in small letters but the first, so that
/// `ROCK`, ` rock ` and `Rock` are one shelf.
pub fn genre_of(genre: Option<&str>, tags: &[String]) -> Option<String> {
    let raw = match genre {
        Some(genre) => genre,
        None => tags.first()?.as_str(),
    };
    let word = raw.trim().to_lowercase();
    let mut letters = word.chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

/// The songs [score] gives most to, most first, as many as a shelf holds (mostOf); ties in the
/// songs' own order, as JavaScript's sort keeps them.
fn most_of(songs: &[ShelfSong], score: &HashMap<String, i64>) -> Vec<usize> {
    let of = |at: &usize| score.get(&songs[*at].id).copied().unwrap_or(0);
    let mut most: Vec<usize> = (0..songs.len()).filter(|at| of(at) > 0).collect();
    most.sort_by_key(|at| std::cmp::Reverse(of(at)));
    most.truncate(MANY);
    most
}

/// The shelves over [songs] (the Tracks view's songs in its order, those set aside left out):
/// [counts] how many times each has been heard and [played] when last, [listens] where they
/// could be read, [now] and the [hour] of the day it is, [words] the language's. The never-heard
/// shelf and the genres' are picked at random and spread, so that playing one from its start is
/// not one artist twice running either; [random] is the coin.
#[allow(clippy::too_many_arguments)]
pub fn shelves_of(
    songs: &[ShelfSong],
    counts: &HashMap<String, i64>,
    played: &HashMap<String, i64>,
    listens: Option<&Listens>,
    now: i64,
    hour: u32,
    words: &ShelfWords,
    random: &mut dyn FnMut() -> f64,
) -> Vec<Shelf> {
    let mut out = Vec::new();
    let mut add = |key: String, name: String, held: Vec<usize>| {
        if held.len() >= LEAST {
            out.push(Shelf { key, name, songs: held });
        }
    };
    let count = |at: &usize| counts.get(&songs[*at].id).copied().unwrap_or(0);
    let spread = |held: Vec<usize>, random: &mut dyn FnMut() -> f64| {
        let mut spread = spread_shuffle(&held, |at: &usize| artist_key(songs[*at].artist.as_deref()), None, random);
        spread.truncate(MANY);
        spread
    };

    let mut added: Vec<usize> = (0..songs.len()).collect();
    added.sort_by_key(|at| std::cmp::Reverse(songs[*at].added_at.unwrap_or(0)));
    added.truncate(MANY);
    add("new".into(), words.added.clone(), added);
    if let Some(listens) = listens {
        add("hour".into(), words.around.replace("{hour}", &format!("{hour:02}:00")), most_of(songs, &listens.at_hour));
        add("repeat".into(), words.repeat.clone(), most_of(songs, &listens.recent));
    }
    let mut a_while: Vec<usize> =
        (0..songs.len()).filter(|at| played.get(&songs[*at].id).is_some_and(|last| now - last > A_WHILE)).collect();
    a_while.sort_by_key(|at| std::cmp::Reverse(count(at)));
    a_while.truncate(MANY);
    add("while".into(), words.a_while.clone(), a_while);
    let never: Vec<usize> = (0..songs.len()).filter(|at| count(at) == 0).collect();
    add("never".into(), words.never.clone(), spread(never, random));
    // In the order each genre is first met, as the phone's Map keeps them; the biggest first,
    // ties in that order.
    let mut genres: Vec<(String, Vec<usize>)> = Vec::new();
    for (at, song) in songs.iter().enumerate() {
        let Some(genre) = genre_of(song.genre.as_deref(), &song.tags) else { continue };
        match genres.iter_mut().find(|(name, _)| *name == genre) {
            Some((_, held)) => held.push(at),
            None => genres.push((genre, vec![at])),
        }
    }
    genres.sort_by_key(|(_, held)| std::cmp::Reverse(held.len()));
    for (genre, held) in genres.into_iter().take(GENRES) {
        add(format!("genre:{genre}"), genre, spread(held, random));
    }
    out
}

/// The listens begun since [since] and within an hour of [hour] o'clock, as [calendar] reads the
/// hour (shelfListens: the phone asks SQLite for the hour in its own zone; read here in Rust, so
/// that the tests can ask in Berlin's).
pub fn shelf_listens<Z: TimeZone>(database: &Connection, since: i64, hour: u32, calendar: &Calendar<Z>) -> rusqlite::Result<Listens> {
    let mut query = database.prepare("SELECT track_id, started_at FROM plays")?;
    let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?;
    let mut listens = Listens::default();
    for row in rows {
        let (track, started) = row?;
        if started >= since {
            *listens.recent.entry(track.clone()).or_default() += 1;
        }
        let off = (calendar.fields(started).hour - hour as i32).rem_euclid(24);
        if matches!(off, 0 | 1 | 23) {
            *listens.at_hour.entry(track).or_default() += 1;
        }
    }
    Ok(listens)
}

/// Something that changes whenever a listen is written down or taken away (playsMark): how many
/// there are and the newest.
pub fn plays_mark(database: &Connection) -> (i64, i64) {
    database
        .query_row("SELECT COUNT(*), COALESCE(MAX(id), 0) FROM plays", [], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap_or((0, 0))
}

/// The listens as last read and what they were read at (Shelves.tsx's `shelvesWere`): read again
/// only for a listen written or taken away since, or another hour or day. Read at every change of
/// the library, they were every listen ever made gone through again.
#[derive(Default)]
pub struct KeptListens {
    read_at: Option<((i64, i64), u32, i64)>,
    listens: Option<Listens>,
}

impl KeptListens {
    /// The listens for [now] at [hour], read again from [database] only where something changed
    /// (listensNow); none where they could not be read.
    pub fn now<Z: TimeZone>(&mut self, database: &Connection, now: i64, hour: u32, calendar: &Calendar<Z>) -> Option<&Listens> {
        let at = (plays_mark(database), hour, now.div_euclid(DAY));
        if self.read_at != Some(at) {
            self.read_at = Some(at);
            self.listens = shelf_listens(database, now - A_MONTH, hour, calendar).ok();
        }
        self.listens.as_ref()
    }
}

/// How much a shelf holds (heldIn): so many songs, and so long where their lengths are known.
pub fn held_in(songs: usize, seconds: f64) -> String {
    let count = crate::words::common().tracks.say(songs as i64);
    if seconds > 0. { format!("{count} · {}", crate::stats::period::format_duration(seconds)) } else { count }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::next::tests::minstd;
    use serde_json::Value;

    fn data() -> Value {
        serde_json::from_str(include_str!("../data/shelves.json")).expect("data/shelves.json reads")
    }

    fn map_of(value: &Value) -> HashMap<String, i64> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| (pair[0].as_str().unwrap().to_string(), pair[1].as_f64().unwrap() as i64))
            .collect()
    }

    fn songs_of(value: &Value) -> Vec<ShelfSong> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|song| ShelfSong {
                id: song["id"].as_str().unwrap().into(),
                artist: song["artist"].as_str().map(String::from),
                added_at: song["addedAt"].as_f64().map(|at| at as i64),
                genre: song["genre"].as_str().map(String::from),
                tags: song["tags"].as_array().unwrap().iter().map(|tag| tag.as_str().unwrap().to_string()).collect(),
            })
            .collect()
    }

    #[test]
    fn the_constants_are_the_phones() {
        let data = data();
        assert_eq!(data["day"].as_i64(), Some(DAY));
        assert_eq!(data["many"].as_u64(), Some(MANY as u64));
        assert_eq!(data["first"].as_u64(), Some(FIRST as u64));
        assert_eq!(data["lookKey"], LOOK_SETTING);
    }

    #[test]
    fn the_looks_are_read_and_stepped_as_the_phones() {
        let data = data();
        let words: Vec<&str> = TRACK_LOOKS.iter().map(|look| look.word()).collect();
        assert_eq!(data["looks"], serde_json::json!(words));
        for pair in data["asLook"].as_array().unwrap() {
            assert_eq!(as_track_look(pair[0].as_str()).word(), pair[1], "{pair}");
        }
        for pair in data["nextLook"].as_array().unwrap() {
            assert_eq!(next_track_look(as_track_look(pair[0].as_str())).word(), pair[1], "{pair}");
        }
    }

    #[test]
    fn genres_are_written_as_the_phones() {
        let data = data();
        for pair in data["genres"].as_array().unwrap() {
            assert_eq!(genre_of(pair[0].as_str(), &[]).as_deref(), pair[1].as_str(), "{pair}");
        }
        for case in data["tagged"].as_array().unwrap() {
            let tags: Vec<String> = case[1].as_array().unwrap().iter().map(|tag| tag.as_str().unwrap().to_string()).collect();
            assert_eq!(genre_of(case[0].as_str(), &tags).as_deref(), case[2].as_str(), "{case}");
        }
    }

    #[test]
    fn the_shelves_are_the_phones() {
        let data = data();
        let words = &crate::words::library().shelf;
        let now = data["now"].as_i64().unwrap();
        let shelves = data["shelves"].as_array().unwrap();
        assert!(shelves.iter().any(|case| case["shelves"].as_array().unwrap().len() >= 8), "every kind of shelf is tried");
        for case in shelves {
            let library = &data["libraries"][case["library"].as_str().unwrap()];
            let songs = songs_of(&library["tracks"]);
            let listens = Listens { recent: map_of(&library["recent"]), at_hour: map_of(&library["atHour"]) };
            let heard = case["listens"].as_bool().unwrap().then_some(&listens);
            let mut coin = minstd(case["seed"].as_u64().unwrap());
            let made = shelves_of(
                &songs,
                &map_of(&library["counts"]),
                &map_of(&library["played"]),
                heard,
                now,
                case["hour"].as_u64().unwrap() as u32,
                words,
                &mut coin,
            );
            let made: Vec<Value> = made
                .iter()
                .map(|shelf| {
                    let ids: Vec<&str> = shelf.songs.iter().map(|at| songs[*at].id.as_str()).collect();
                    serde_json::json!({ "key": shelf.key, "name": shelf.name, "ids": ids })
                })
                .collect();
            assert_eq!(Value::Array(made), case["shelves"], "{} at {} (seed {})", case["library"], case["hour"], case["seed"]);
        }
    }

    #[test]
    fn the_listens_are_read_as_the_phones() {
        let data = data();
        assert_eq!(data["zone"], "Europe/Berlin");
        let database = Connection::open_in_memory().unwrap();
        database.execute_batch("CREATE TABLE plays (id INTEGER PRIMARY KEY AUTOINCREMENT, track_id TEXT NOT NULL, started_at INTEGER NOT NULL)").unwrap();
        for play in data["plays"].as_array().unwrap() {
            database.execute("INSERT INTO plays (track_id, started_at) VALUES (?1, ?2)", rusqlite::params![play[0].as_str().unwrap(), play[1].as_i64().unwrap()]).unwrap();
        }
        let berlin = Calendar::new(chrono_tz::Europe::Berlin);
        let since = data["since"].as_i64().unwrap();
        for case in data["listens"].as_array().unwrap() {
            let hour = case["hour"].as_u64().unwrap() as u32;
            let read = shelf_listens(&database, since, hour, &berlin).unwrap();
            assert_eq!(read.recent, map_of(&case["recent"]), "recent at {hour}");
            assert_eq!(read.at_hour, map_of(&case["atHour"]), "at {hour}");
        }
        let plays = data["plays"].as_array().unwrap().len() as i64;
        assert_eq!(plays_mark(&database), (plays, plays));
    }

    #[test]
    fn listens_are_read_again_only_when_something_changed() {
        let database = Connection::open_in_memory().unwrap();
        database.execute_batch("CREATE TABLE plays (id INTEGER PRIMARY KEY AUTOINCREMENT, track_id TEXT NOT NULL, started_at INTEGER NOT NULL)").unwrap();
        let berlin = Calendar::new(chrono_tz::Europe::Berlin);
        let now = 1_765_000_000_000;
        let mut kept = KeptListens::default();
        assert!(kept.now(&database, now, 9, &berlin).unwrap().recent.is_empty());
        database.execute("INSERT INTO plays (track_id, started_at) VALUES ('a', ?1)", [now - DAY]).unwrap();
        assert_eq!(kept.now(&database, now + 1, 9, &berlin).unwrap().recent.get("a"), Some(&1), "a listen written");
        database.execute("UPDATE plays SET track_id = 'b'", []).unwrap();
        assert_eq!(kept.now(&database, now + 2, 9, &berlin).unwrap().recent.get("a"), Some(&1), "nothing written: as read");
        assert_eq!(kept.now(&database, now + 2, 10, &berlin).unwrap().recent.get("b"), Some(&1), "another hour");
    }
}

//! The pool, built from this computer's library and history and from the two catalogues (the
//! phone's discover/catalogue.ts).
//!
//! This is the one place where the pieces meet what they are about. What somebody plays and what
//! they said about earlier suggestions are read out of the shared database here; who to start
//! from is taste.rs's to say, what to ask and what to make of the answers is pool.rs's, and which
//! of the songs go on the list is `select_songs`'s, later. Each of those is arithmetic that runs
//! on a desk; this file is the part that cannot.
//!
//! The taste stays on the computer. What leaves is the names of artists, to MusicBrainz for their
//! ids; those ids, to ListenBrainz; and artists' names and Deezer's own ids for them, to Deezer:
//! the same as a search typed into any of the three sites (deezer.rs says it in full).

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{LazyLock, Mutex};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::Value;

use super::chance::edition_text;
use super::deezer::{self, DeezerArtist, DeezerTrack};
use super::feedback::exclusion_rows;
use super::identity::{By, IdentityStore, KeptSong, Titled, identify, identity_key, titles_by_artist};
use super::listenbrainz::{ArtistFacts, Band, ListenBrainz, Operator, RadioArtist, RadioSize, Recording, TaggedRecording};
use super::policy::{DAY, Listen, Popularity, Skip, popularity_of, tag_mix, taste_profile};
use super::pool::{
    AnswerCache, BuildFault, BuildReport, Closing, Gathered, Hooks, MEMORY_LIMIT, MemoryCache, Phase, PoolInput, Remembering,
    SideBySide, Sources, Step, TagSearch, Unbuilt, gather_pool, memory_cache,
};
use super::rank::{Candidate, owned_artists};
use super::songs::{Issued, read_issued};
use super::taste::{
    ARTIST_REASON, Amount, Feedback, Kind, Seed, SeedInput, SeedSource, by_artist, choose_seeds, feedback_from, is_early_skip,
    standings,
};
use super::variants::loose_song_key;
use crate::credit::split_credit;
use crate::details::genres::is_genre;
use crate::details::musicbrainz::MusicBrainz;
use crate::library::Track;
use crate::text::fold_for_match;
use crate::web::{Failed, encode};
use crate::words::counted::Counted;

/// What was asked about a name during this run of the app, and answered with nobody
/// (askedThisRun).
///
/// A miss is written to the database as well, and is deliberately not believed from there: the
/// catalogue gains artists and recordings, and a band that was not in it last year must not be
/// shut out for good. But asking again on every build cost a request and a second and a half for
/// each name that was never going to be there. So a miss is believed for as long as the app
/// stays open, filed with the titles it was asked with, so that a name asked about with other
/// songs is asked about again.
static ASKED_THIS_RUN: LazyLock<Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Mutex::default);

/// What the catalogues answered lately, for as long as the app stays open (answers).
static ANSWERS: LazyLock<MemoryCache> = LazyLock::new(|| memory_cache(MEMORY_LIMIT));

/// Whether ListenBrainz's radio has refused for want of a login, which it then goes on doing
/// (radioDoor).
static RADIO_DOOR: AtomicBool = AtomicBool::new(false);

/// The table of names and ids, read and written under [identity_key] (remembered): which is how
/// every id remembered before a name was settled by its songs is retired without being deleted.
///
/// Read whole before a build and written after it, where the phone reads and writes it a row at a
/// time: the build asks its questions from threads, and the shared database is the one thread's
/// that opened it. A row is one artist's name, so the whole table is small.
struct Names {
    known: HashMap<String, Option<String>>,
    written: Vec<(String, Option<String>)>,
}

impl Names {
    fn read(shared: &Connection) -> Names {
        let read = || -> rusqlite::Result<HashMap<String, Option<String>>> {
            let mut query = shared.prepare("SELECT artist, mbid FROM artist_ids")?;
            let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect()
        };
        Names { known: read().unwrap_or_default(), written: Vec::new() }
    }

    /// What was settled, kept (rememberArtistId).
    fn write(&self, shared: &Connection, now: i64) {
        for (artist, mbid) in &self.written {
            let kept = shared.execute(
                "INSERT INTO artist_ids (artist, mbid, fetched_at) VALUES (?, ?, ?)
                 ON CONFLICT(artist) DO UPDATE SET mbid = excluded.mbid, fetched_at = excluded.fetched_at",
                params![artist, mbid, now],
            );
            if let Err(error) = kept {
                eprintln!("could not keep who {artist} is: {error}");
            }
        }
    }
}

impl IdentityStore for Names {
    fn get(&self, how: By, name: &str) -> Option<Option<String>> {
        self.known.get(&identity_key(how, name)).cloned()
    }

    fn put(&mut self, how: By, name: &str, id: Option<&str>) {
        let key = identity_key(how, name);
        self.known.insert(key.clone(), id.map(String::from));
        self.written.push((key, id.map(String::from)));
    }
}

/// The three services as a build asks them: MusicBrainz through the details' own line of turns,
/// ListenBrainz and Deezer through theirs, all of it called off once [stopped] says so.
struct Services<'a> {
    brainz: &'a MusicBrainz<'a>,
    listen: ListenBrainz<'a>,
    stopped: &'a (dyn Fn() -> bool + Sync),
    names: Mutex<Names>,
}

impl Sources for Services<'_> {
    fn resolve(&self, name: &str, titles: &[String]) -> Result<Option<String>, Failed> {
        let mut names = self.names.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut session = ASKED_THIS_RUN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut ask = |path: &str| self.brainz.get_path(path).map_err(Failed::from);
        Ok(identify(name, titles, &mut ask, &mut *names, &mut session)?.id)
    }

    fn similar(&self, mbid: &str) -> Result<Vec<Candidate>, Failed> {
        self.listen.similar_artists(mbid)
    }

    fn popularity(&self, mbids: &[String]) -> Result<HashMap<String, f64>, Failed> {
        self.listen.artist_popularity(mbids)
    }

    fn facts(&self, mbids: &[String]) -> Result<HashMap<String, ArtistFacts>, Failed> {
        self.listen.artist_facts(mbids)
    }

    fn find(&self, name: &str) -> Result<Vec<DeezerArtist>, Failed> {
        Ok(deezer::search_artists(name, self.stopped)?)
    }

    fn related(&self, id: i64) -> Result<Vec<DeezerArtist>, Failed> {
        Ok(deezer::related_artists(id, self.stopped)?)
    }

    fn top(&self, id: i64, limit: usize) -> Result<Vec<DeezerTrack>, Failed> {
        Ok(deezer::top_tracks(id, limit, self.stopped)?)
    }

    fn radio(&self, mbid: &str, band: Band, size: RadioSize) -> Result<Vec<RadioArtist>, Failed> {
        self.listen.artist_radio(mbid, band, size)
    }

    fn details(&self, mbids: &[String]) -> Result<HashMap<String, Recording>, Failed> {
        self.listen.recording_details(mbids)
    }

    fn issued(&self, mbids: &[String]) -> Result<HashMap<String, Issued>, Failed> {
        issued_on(self.brainz, mbids)
    }

    fn tagged(&self, tags: &[String], operator: Operator, band: Band, count: usize) -> Result<Vec<TaggedRecording>, Failed> {
        self.listen.tag_radio(tags, operator, band, count)
    }
}

/// What each of these recordings was issued on (issuedOn): one search for many ids, the one way
/// MusicBrainz answers about several recordings in a request, through the same paced door as
/// everything else asked of it.
fn issued_on(brainz: &MusicBrainz, mbids: &[String]) -> Result<HashMap<String, Issued>, Failed> {
    if mbids.is_empty() {
        return Ok(HashMap::new());
    }
    let query = encode(&format!("rid:({})", mbids.join(" OR ")));
    Ok(read_issued(&brainz.get_path(&format!("/recording/?query={query}&limit=100&fmt=json"))?))
}

/// What a build is asked for beyond the library (BuildOptions).
#[derive(Default)]
pub struct BuildOptions<'a> {
    /// Which end of each artist's range to draw from. None, the stored setting.
    pub popularity: Option<Popularity>,
    /// What this build's chance is drawn from. None, the time of the build, so that each build is
    /// its own edition; a list's own refresh time makes a rebuild of that list gather the same.
    pub edition: Option<Value>,
    /// How many artists to start from. None, six, or eight for a list longer than twenty.
    pub seeds: Option<usize>,
    /// Somewhere else to keep the catalogues' answers; see [Remembering].
    pub cache: Option<&'a dyn AnswerCache>,
    /// How far along: so many of the artists started from have answered.
    pub on_step: Option<&'a (dyn Fn(&Step) + Sync)>,
    /// What became of the requests, said once at the end, whether or not there is a pool.
    pub on_report: Option<&'a (dyn Fn(&BuildReport) + Sync)>,
    /// The questions, for a test that is not to ask anybody anything.
    pub sources: Option<&'a dyn Sources>,
    /// Artists to start from, the first counting most, in place of the ones the listening would
    /// choose, and no searches by tag: for the player's similar songs, which wants songs around
    /// what is playing now and not around the month.
    pub around: Vec<String>,
}

/// Why a build gave no pool, in words that can be shown as they are, and which of the things a
/// caller might treat differently it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    Stopped,
    Failed { code: Option<Code>, message: String },
}

/// Nothing to start from, or one of the four faults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Taste,
    Fault(BuildFault),
}

/// The lines a build says, the phone's `t.discover.gathering` and `t.discover.engine`.
#[derive(Deserialize)]
struct Words {
    gathering: Gathering,
    engine: Engine,
}

#[derive(Deserialize)]
struct Gathering {
    around: Counted,
    naming: String,
    offline: String,
    throttled: String,
    nothing: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Engine {
    needs_taste: String,
    nothing_fetched: String,
}

/// The settings as they were stored, unjudged: only two things are read from them here.
fn stored_settings(shared: &Connection) -> Value {
    let stored: Option<String> =
        shared.query_row("SELECT value FROM settings WHERE key = 'discover:settings'", [], |row| row.get(0)).optional().ok().flatten();
    match stored.and_then(|text| serde_json::from_str::<Value>(&text).ok()) {
        Some(value @ Value::Object(_)) => value,
        _ => Value::Object(serde_json::Map::new()),
    }
}

/// The songs to choose a Discover list from (buildPool).
///
/// Fails with a sentence in the language in use and, where the failure is one a caller might
/// treat differently (no network, told to slow down, nothing found, nothing to start from), with
/// that said beside it. One artist or one request failing fails nothing; it is a smaller pool
/// and a number in the report. [now] is in milliseconds since the epoch.
pub fn build_pool(
    library: &[Track],
    shared: &Connection,
    now: i64,
    on_progress: &(dyn Fn(&str) + Sync),
    stopped: &(dyn Fn() -> bool + Sync),
    options: &BuildOptions,
) -> Result<Vec<Gathered>, BuildError> {
    let words = crate::words::part::<Words>("discover");
    let said = &words.gathering;
    let stored = stored_settings(shared);
    let popularity = options.popularity.unwrap_or_else(|| popularity_of(&stored));
    let count = stored["count"].as_f64().map_or(20, |count| count as usize);
    let limit = options.seeds.unwrap_or(if count > 20 { 8 } else { 6 });
    let edition = options.edition.clone().unwrap_or_else(|| Value::from(now));

    let tags = genre_tags(shared);
    let plays = listens(shared, now);
    let skips = skipped(shared, now);
    let ever = ever_played(shared, now);
    let rows = exclusion_rows(shared);

    let profile = taste_profile(&plays, &skips, &tags, now);
    // Nothing played lately, and the tags are the library's own instead.
    let mix = if profile.mix.tags.is_empty() {
        let items: Vec<(Vec<String>, f64)> = library.iter().map(|track| (tags.get(&track.id).cloned().unwrap_or_default(), 1.)).collect();
        tag_mix(&items)
    } else {
        profile.mix.clone()
    };

    // What was said, from three places: the table of songs kept and sent away, the skips, and the
    // plays heard to the end. The last two are every artist's and not only the library's: a
    // Discover song played from the list is in the history like any other, under an artist the
    // library does not have, and that is exactly the listening this is for.
    let mut feedback: Vec<Feedback> = feedback_from(&rows);
    feedback.extend(skips.iter().filter(|skip| is_early_skip(skip.seconds_played, skip.duration_sec)).map(|skip| Feedback {
        kind: Kind::Skipped,
        artist: skip.artist.clone().unwrap_or_default(),
        at: Some(skip.started_at),
    }));
    feedback.extend(plays.iter().filter(|play| play.completed != 0).map(|play| Feedback {
        kind: Kind::Finished,
        artist: play.artist.clone().unwrap_or_default(),
        at: Some(play.started_at),
    }));
    let standing = standings(&feedback, now);

    let split = |credit: Option<&str>| split_credit(credit, None);
    let chosen: Vec<Seed> = if !options.around.is_empty() {
        options
            .around
            .iter()
            .enumerate()
            .map(|(place, name)| Seed { name: name.clone(), weight: 1. / (1. + place as f64 * 0.5), source: SeedSource::Recent, titles: None })
            .collect()
    } else {
        let recent: Vec<Amount> = profile.artists.iter().map(|artist| Amount { name: artist.name.clone(), amount: artist.score }).collect();
        let kept: Vec<String> = feedback_from(&rows).into_iter().filter(|event| event.kind == Kind::Kept).map(|event| event.artist).collect();
        let all_time = by_artist(&ever, |row| row.0.as_deref(), |row| row.1.unwrap_or(0.), split);
        let owned = by_artist(library, |track| track.artist.as_deref(), |_| 1., split);
        let edition = edition_text(&edition);
        choose_seeds(&SeedInput {
            recent: &recent,
            kept: &kept,
            all_time: &all_time,
            library: &owned,
            standings: &standing,
            limit,
            edition: &edition,
        })
    };

    // What somebody has under each of those names, the most played first. A name is seven
    // artists to a catalogue, and these titles are the only thing that says which of them is on
    // this computer (identity.rs). The songs kept from Discover count: an artist started from for
    // a kept song has, at first, that song and no other.
    let mut heard: HashMap<String, f64> = HashMap::new();
    for play in &plays {
        *heard.entry(play.track_id.clone()).or_insert(0.) += play.seconds_played.clamp(0., 600.);
    }
    let titled: Vec<Titled> =
        library.iter().map(|track| Titled { id: &track.id, title: &track.title, artist: track.artist.as_deref() }).collect();
    let saved: Vec<KeptSong> = rows
        .iter()
        .filter(|row| row.reason == "saved" && !row.title.is_empty())
        .map(|row| KeptSong { title: &row.title, artist: &row.artist })
        .collect();
    let titles = titles_by_artist(&titled, &heard, &saved);
    let seeds: Vec<Seed> = chosen
        .into_iter()
        .map(|seed| {
            let had = titles.get(&fold_for_match(&seed.name)).map(|titles| titles.iter().take(12).cloned().collect()).unwrap_or_default();
            Seed { titles: Some(had), ..seed }
        })
        .collect();

    // Two tags at a time, the pairs that turn up together on what was played: one tag at a time
    // is asking a catalogue for "rock", and what comes back for that is the same for everybody.
    // A single tag is only fallen back on where there are not pairs enough to ask about; and with
    // nobody to start from, the tags are all there is, so a third question is asked.
    let around = !options.around.is_empty();
    let mut searches: Vec<TagSearch> = if around {
        Vec::new()
    } else {
        mix.pairs
            .iter()
            .map(|(one, other)| TagSearch { label: format!("{one} + {other}"), tags: vec![one.clone(), other.clone()], operator: Operator::And })
            .collect()
    };
    let most = if around { 0 } else if seeds.is_empty() { 3 } else { 2 };
    for tag in &mix.tags {
        if searches.len() < most {
            searches.push(TagSearch { label: tag.clone(), tags: vec![tag.clone()], operator: Operator::Or });
        }
    }
    searches.truncate(most);

    // Nobody to start from and no tags either: a library with nothing in it that can be gone on.
    if seeds.is_empty() && searches.is_empty() {
        return Err(BuildError::Failed { code: Some(Code::Taste), message: words.engine.needs_taste.clone() });
    }

    let blocked_ids = rows
        .iter()
        .filter(|row| row.reason == ARTIST_REASON)
        .filter_map(|row| row.song_key.strip_prefix("artist-mbid:").map(String::from))
        .collect();

    let mut owners: Vec<Option<&str>> = library.iter().map(|track| track.artist.as_deref()).collect();
    owners.extend(plays.iter().map(|play| play.artist.as_deref()));
    let input = PoolInput {
        seeds,
        searches,
        weights: mix.weights.clone(),
        owned: owned_artists(owners),
        owned_songs: library.iter().map(|track| loose_song_key(&track.title, track.artist.as_deref())).collect(),
        standings: standing,
        blocked_ids,
        popularity,
        edition,
        count,
    };

    let on_step = |step: &Step| {
        // Whose neighbours are being found is worth saying. Whose songs are being asked for is
        // forty names a second.
        if step.phase != Phase::Songs {
            let line = said.around.say2(step.done as i64, step.total as i64).replace("{artist}", &step.artist);
            on_progress(&line);
        }
        if let Some(more) = options.on_step {
            more(step);
        }
    };
    let on_naming = || on_progress(&said.naming);
    let on_report = |report: &BuildReport| {
        if let Some(more) = options.on_report {
            more(report);
        }
    };
    let hooks = Hooks { stopped, side_by_side: SideBySide::Threads, on_step: &on_step, on_naming: &on_naming, on_report: &on_report };

    let gathered = match options.sources {
        Some(sources) => gather_pool(&input, sources, &hooks),
        None => {
            let mut gathered = Err(Unbuilt::Stopped);
            let mut names = None;
            crate::details::catalogues_until(stopped, |brainz, _| {
                let services = Services {
                    brainz,
                    listen: ListenBrainz::on_the_network(stopped),
                    stopped,
                    names: Mutex::new(Names::read(shared)),
                };
                let door = Closing { sources: &services, closed: &RADIO_DOOR };
                let clock = || crate::discover::pool::now_ms();
                let cache: &dyn AnswerCache = options.cache.unwrap_or(&*ANSWERS);
                let remembering = Remembering { sources: &door, cache, now: &clock };
                gathered = gather_pool(&input, &remembering, &hooks);
                names = Some(services.names.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner()));
            });
            if let Some(names) = names {
                names.write(shared, now);
            }
            gathered
        }
    };
    gathered.map_err(|unbuilt| match unbuilt {
        Unbuilt::Stopped => BuildError::Stopped,
        Unbuilt::Fault(fault) => {
            let message = match fault {
                BuildFault::Unreachable => &words.engine.nothing_fetched,
                BuildFault::Offline => &said.offline,
                BuildFault::Throttled => &said.throttled,
                BuildFault::Nothing => &said.nothing,
            };
            BuildError::Failed { code: Some(Code::Fault(fault)), message: message.clone() }
        }
    })
}

/// Each song's genres, in the order they were put on it (allTags, kept to MusicBrainz's genres).
fn genre_tags(shared: &Connection) -> HashMap<String, Vec<String>> {
    let read = || -> rusqlite::Result<Vec<(String, String)>> {
        let mut query = shared.prepare("SELECT track_id, tag FROM track_tags ORDER BY track_id, position")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    };
    let mut tags: HashMap<String, Vec<String>> = HashMap::new();
    for (track, tag) in read().unwrap_or_default() {
        let list = tags.entry(track).or_default();
        if is_genre(&tag) {
            list.push(tag);
        }
    }
    tags
}

/// The last month's plays.
fn listens(shared: &Connection, now: i64) -> Vec<Listen> {
    let read = || -> rusqlite::Result<Vec<Listen>> {
        let mut query = shared.prepare(
            "SELECT track_id, artist, started_at, seconds_played, completed
               FROM plays WHERE started_at >= ? AND started_at <= ?",
        )?;
        let rows = query.query_map(params![now - 30 * DAY, now], |row| {
            Ok(Listen {
                track_id: row.get(0)?,
                artist: row.get(1)?,
                started_at: row.get(2)?,
                seconds_played: row.get(3)?,
                completed: row.get(4)?,
            })
        })?;
        rows.collect()
    };
    read().unwrap_or_default()
}

/// The last month's skips.
fn skipped(shared: &Connection, now: i64) -> Vec<Skip> {
    let read = || -> rusqlite::Result<Vec<Skip>> {
        let mut query = shared.prepare(
            "SELECT artist, started_at, seconds_played, duration_sec
               FROM skips WHERE started_at >= ? AND started_at <= ?",
        )?;
        let rows = query.query_map(params![now - 30 * DAY, now], |row| {
            Ok(Skip { artist: row.get(0)?, started_at: row.get(1)?, seconds_played: row.get(2)?, duration_sec: row.get(3)? })
        })?;
        rows.collect()
    };
    read().unwrap_or_default()
}

/// Every artist ever played and for how long, one sitting capped at ten minutes here too, for
/// the reason the profile caps it.
fn ever_played(shared: &Connection, now: i64) -> Vec<(Option<String>, Option<f64>)> {
    let read = || -> rusqlite::Result<Vec<(Option<String>, Option<f64>)>> {
        let mut query = shared.prepare(
            "SELECT artist, SUM(MIN(seconds_played, 600)) AS seconds
               FROM plays WHERE artist IS NOT NULL AND started_at <= ? GROUP BY artist",
        )?;
        let rows = query.query_map([now], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    };
    read().unwrap_or_default()
}

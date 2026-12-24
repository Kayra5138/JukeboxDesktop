//! The songs a Discover list is chosen from, gathered (the phone's discover/pool.ts).
//!
//! Given the artists to start from, this finds out who is near each of them, by two witnesses
//! (nearness.rs); shares the places for new artists out between the artists started from, so
//! that the one played most leads to most; and asks, for each artist that is to have a place,
//! which of their songs are the ones to offer (songs.rs). It does not choose the list: that is
//! `select_songs`, later, and as often as a place on the list falls empty, which is why more
//! artists are gathered than there are places.
//!
//! Nothing here knows what it is asking. The questions are handed in ([Sources]), so that in the
//! app they are three services behind their pacers and in a test they are the answers those gave
//! on the day they were tried. Any of the three may be gone: without Deezer the neighbours are
//! ListenBrainz's alone and the songs are asked of ListenBrainz an artist at a time; without
//! ListenBrainz the neighbours are Deezer's alone. What stops a build is all of them being gone.
//!
//! The phone puts its questions to the hosts side by side, as promises awaited together; here
//! each of those groups is a thread a question ([SideBySide::Threads]), or, for a test that wants
//! one order every time, one question after another ([SideBySide::InTurn]). What one of them
//! finds is put together in the order the phone started them, not the order they came back.

use std::collections::{HashMap, HashSet};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread::{Scope, ScopedJoinHandle};

use serde::Serialize;
use serde_json::Value;

use super::chance::{chance, edition_text};
use super::deezer::{DeezerArtist, DeezerTrack};
use super::identity::{NAMESAKES_LOOKED_AT, artist_by_songs, evidence, namesakes};
use super::listenbrainz::{
    ArtistFacts, Band, DETAILS_AT_ONCE, Operator, RadioArtist, RadioSize, Recording, TaggedRecording, cover_url,
};
use super::nearness::{filed_near, listened_near, share_places, together};
use super::policy::{Popularity, tag_fit};
use super::rank::Candidate;
use super::songs::{FIRST_KEPT, Issued, MORE_KEPT, Offer, Played, listened_offers, shop_offers};
use super::taste::{Seed, Standing, standing_of};
use super::variants::{
    another_take, doubtful_record, is_nobody, is_song_length, is_talk, lead_artist, loose_song_key, plain_title,
};
use super::why::{Why, WhyKind, Witness};
use crate::text::fold_for_match;
use crate::web::{Failed, Failure};

/// The questions (Sources). Each may fail, and a failure is one answer missing and not the
/// build. Whoever answers them holds the build's stop: a question called off answers
/// `Failure::Stopped`.
pub trait Sources: Sync {
    /// An artist's catalogue id, by their name and the titles somebody has under it, or none
    /// where the catalogue has nobody of that name, or several and nothing to say which is meant
    /// (identity.rs).
    fn resolve(&self, name: &str, titles: &[String]) -> Result<Option<String>, Failed>;
    /// Who is played in the same sittings as an artist, with how often.
    fn similar(&self, mbid: &str) -> Result<Vec<Candidate>, Failed>;
    /// How many people play each of these artists.
    fn popularity(&self, mbids: &[String]) -> Result<HashMap<String, f64>, Failed>;
    /// Where Deezer keeps each of these artists, and their genres.
    fn facts(&self, mbids: &[String]) -> Result<HashMap<String, ArtistFacts>, Failed>;
    /// Deezer's artists for a name, best match first.
    fn find(&self, name: &str) -> Result<Vec<DeezerArtist>, Failed>;
    fn related(&self, id: i64) -> Result<Vec<DeezerArtist>, Failed>;
    fn top(&self, id: i64, limit: usize) -> Result<Vec<DeezerTrack>, Failed>;
    /// One artist's recordings from a stretch of their range: asked with no neighbours wanted.
    fn radio(&self, mbid: &str, band: Band, size: RadioSize) -> Result<Vec<RadioArtist>, Failed>;
    fn details(&self, mbids: &[String]) -> Result<HashMap<String, Recording>, Failed>;
    /// What each recording was issued on, by MusicBrainz.
    fn issued(&self, mbids: &[String]) -> Result<HashMap<String, Issued>, Failed>;
    fn tagged(&self, tags: &[String], operator: Operator, band: Band, count: usize) -> Result<Vec<TaggedRecording>, Failed>;
}

/// Songs asked for by what they are tagged (TagSearch).
#[derive(Clone, Debug, PartialEq)]
pub struct TagSearch {
    pub label: String,
    pub tags: Vec<String>,
    pub operator: Operator,
}

/// What a build is gathered from (PoolInput).
#[derive(Clone, Debug)]
pub struct PoolInput {
    pub seeds: Vec<Seed>,
    /// Asked only where no artist led anywhere: a library with tags and nobody played.
    pub searches: Vec<TagSearch>,
    /// How much each tag is played, as a share of the most played; see `tag_mix`.
    pub weights: HashMap<String, f64>,
    /// Folded names of every artist the library has or the history has played.
    pub owned: HashSet<String>,
    /// [loose_song_key] of every track in the library.
    pub owned_songs: HashSet<String>,
    pub standings: HashMap<String, Standing>,
    /// Catalogue ids of artists blocked by id, for a name the catalogue spells otherwise.
    pub blocked_ids: HashSet<String>,
    pub popularity: Popularity,
    /// What this build's chance is drawn from, a string or a number as the phone keeps it. The
    /// same edition gathers the same pool.
    pub edition: Value,
    /// How long the list is to be (twenty where the phone's is left out).
    pub count: usize,
}

/// One song of the pool: an entry as the engine keeps it, and why it is there (Gathered).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gathered {
    /// What the song is known by everywhere after this: a MusicBrainz recording id where it came
    /// from ListenBrainz, and Deezer's number for the track written in the same shape where it
    /// came from Deezer (`shop_song_id`). A name, never looked up anywhere.
    pub recording_mbid: String,
    pub title: String,
    pub artist: String,
    /// The artist's MusicBrainz id, or `dz:artist:<id>` for one only Deezer knows.
    pub artist_mbid: String,
    pub release: Option<String>,
    pub cover_url: Option<String>,
    /// The artist somebody plays that this is on the list for, and a second where two led here;
    /// joined by ` · `.
    pub because: String,
    pub familiar: bool,
    pub score: f64,
    pub tags: Vec<String>,
    pub duration_sec: Option<f64>,
    pub why: Why,
    /// How many times anybody at all has played it, where the service said.
    pub listens: Option<f64>,
    /// The build it came from, which is what a selection's chance is drawn from.
    pub edition: Value,
    /// How hard the artist it is on the list for pulls, from nought to one; none for a song
    /// found by its tags alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
}

/// Songs looked at and left out, and why (BuildReport.dropped).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Dropped {
    pub take: u32,
    pub length: u32,
    pub owned: u32,
    pub out: u32,
    pub unknown: u32,
}

/// Which witnesses answered at all (BuildReport.heard).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Heard {
    pub listened: bool,
    pub filed: bool,
}

/// Artists whose songs came from each place, and those that had none to offer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SongsFrom {
    pub shop: u32,
    pub listened: u32,
    pub none: u32,
}

/// What became of a build's requests, for whoever wants to say so (BuildReport).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BuildReport {
    pub asked: u32,
    pub failed: u32,
    pub offline: u32,
    pub throttled: u32,
    /// Seeds that led anywhere, out of those tried.
    pub seeds: u32,
    pub artists: u32,
    /// Songs looked at, and how many were another take, too short or long, owned, or shut out.
    pub considered: u32,
    pub dropped: Dropped,
    /// Artists started from that could not be told from others of their name, and so led nowhere.
    pub unresolved: Vec<String>,
    pub heard: Heard,
    pub songs: SongsFrom,
}

/// Whose neighbours are being found, or whose songs asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Near,
    Songs,
}

/// How far along a build is (Step).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    pub done: usize,
    pub total: usize,
    pub artist: String,
    pub phase: Phase,
}

/// Why a build came to nothing (BuildFault).
///
/// `Offline` is requests that never left: no route, no name resolved; whoever can ask the
/// computer itself should. `Unreachable` is the services' side of it: requests that went out and
/// were not answered in time, or were answered by a server saying it is broken. `Throttled` is
/// being told to wait, and `Nothing` is having asked, been answered, and still having nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildFault {
    Offline,
    Unreachable,
    Throttled,
    Nothing,
}

/// A build that gave nothing: called off, or one of the four (the phone's AbortError and
/// buildFault).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unbuilt {
    Stopped,
    Fault(BuildFault),
}

/// How the questions the phone asks side by side are asked here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideBySide {
    /// A thread each, as the phone's hosts are asked at once.
    Threads,
    /// One after another, in the order the phone starts them: one order every time, for a test.
    #[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
    InTurn,
}

/// What a build says as it goes, and how it is called off (the phone's hooks and signal).
pub struct Hooks<'a> {
    pub stopped: &'a (dyn Fn() -> bool + Sync),
    pub side_by_side: SideBySide,
    pub on_step: &'a (dyn Fn(&Step) + Sync),
    /// Called once, when the neighbours are in and their songs are being asked for.
    pub on_naming: &'a (dyn Fn() + Sync),
    pub on_report: &'a (dyn Fn(&BuildReport) + Sync),
}

fn never() -> bool {
    false
}

/// The time now, in milliseconds since the epoch, as the phone's Date.now().
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as i64)
}

impl Default for Hooks<'_> {
    fn default() -> Self {
        Hooks { stopped: &never, side_by_side: SideBySide::Threads, on_step: &|_| {}, on_naming: &|| {}, on_report: &|_| {} }
    }
}

/// The stretch of an artist's range asked of ListenBrainz, by what somebody asked for (BANDS):
/// the top of the range in every case, as the order is then made here, by listens, and the
/// stretch of that order is songs.rs's to take.
pub fn band_of(popularity: Popularity) -> Band {
    match popularity {
        Popularity::Known => Band { begin: 88, end: 100 },
        Popularity::Any => Band { begin: 85, end: 100 },
        Popularity::Deep => Band { begin: 70, end: 100 },
    }
}

/// For an artist already played, where what is wanted is further down (OWN_BAND).
const OWN_BAND: Band = Band { begin: 65, end: 100 };

const TAGGED_AT_ONCE: usize = 40;
const PER_SEARCH: usize = 25;
/// What a song found by its tags alone starts from, beside an artist's own songs at one.
const TAG_WEIGHT: f64 = 0.5;

/// How many of an artist's most played are asked of Deezer: for a new artist, and for one
/// already played.
const SHOP_FIRST: usize = 15;
const SHOP_MORE: usize = 50;
/// And for an artist somebody has that was only come upon: enough to get past what the library
/// holds.
const SHOP_OWNED: usize = 30;
/// The same of ListenBrainz, which then has to be asked what each one is.
const LISTENED_FIRST: u32 = 12;
const LISTENED_MORE: u32 = 30;
/// And how many of those, the most played, are then asked about.
const NAMED_FIRST: usize = 8;
const NAMED_MORE: usize = 16;
/// How many times a seed's next neighbour is tried past what it wants, when neighbours keep
/// having no songs.
const SPARE_TRIES: usize = 4;
/// How many artists Deezer is asked for by name in one build. A search is the least sure way to
/// an artist.
const FINDS: usize = 6;
/// How many artists somebody has, that were not started from, get songs of their own for being
/// near one that was.
const OWNED_NEIGHBOURS: usize = 2;
/// A second artist led here too, if it pulled at least this much of what the first did.
pub const SECOND_PULL: f64 = 0.6;
/// Requests running that failed on one service before the build stops asking it.
const GIVE_UP_AFTER: u32 = 2;
/// How many recordings go in one question to MusicBrainz.
pub const ISSUED_AT_ONCE: usize = 50;

/// MusicBrainz's stand-in for a compilation's credit. It is near everything and is nobody.
const VARIOUS_ARTISTS: &str = "89ad4ac3-39f7-470e-963a-56509c546377";

/// How a recording's place in its artist's range moves its score (popularityTilt): kept for the
/// songs found by tags, which have a place in a band and no order of their own.
pub fn popularity_tilt(popularity: Popularity, place: f64) -> f64 {
    match popularity {
        Popularity::Known => 0.6 + 0.8 * place,
        Popularity::Deep => 1.4 - 0.8 * place,
        Popularity::Any => 1.,
    }
}

/// JavaScript's comparison of two strings, by their UTF-16 code units, as `<` sorts them.
fn js_less(left: &str, right: &str) -> std::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

/// One of several artists a search by name came back with is the artist only if nothing else
/// could be (sameArtist). For a neighbour, which ListenBrainz named and somebody has no songs by:
/// there is nothing to check the answer against but how well known each of the name is. Never
/// for an artist somebody plays: that is settled by their songs.
pub fn same_artist(found: &[DeezerArtist], name: &str) -> Option<DeezerArtist> {
    let wanted = fold_for_match(name);
    let mut same: Vec<&DeezerArtist> = found.iter().filter(|artist| fold_for_match(&artist.name) == wanted).collect();
    same.sort_by(|left, right| right.fans.unwrap_or(0.).total_cmp(&left.fans.unwrap_or(0.)));
    if same.is_empty() || wanted.is_empty() {
        return None;
    }
    // Two of one name: the one with ten times the following is who was meant, and otherwise
    // nobody can say.
    if same.len() > 1 && same[0].fans.unwrap_or(0.) < 10. * same[1].fans.unwrap_or(0.).max(1.) {
        return None;
    }
    Some(same[0].clone())
}

#[derive(Clone, Debug)]
struct Pull {
    seed: usize,
    near: f64,
    listened: f64,
    filed: f64,
    pull: f64,
}

#[derive(Clone, Debug)]
struct Neighbour {
    key: String,
    name: String,
    mbid: Option<String>,
    shop: Option<DeezerArtist>,
    /// Who led here, by the seed's name, in the order first met.
    by: Vec<(String, Led)>,
    pulls: Vec<Pull>,
    worth: f64,
    familiar: bool,
    tags: Vec<String>,
    factor: f64,
}

#[derive(Clone, Copy, Debug)]
struct Led {
    seed: usize,
    listened: f64,
    filed: f64,
}

/// How much an artist counts for (worthOf): the strongest thing that led to them in full and the
/// rest at half.
fn worth_of(pulls: &[Pull]) -> f64 {
    pulls.iter().enumerate().fold(0., |sum, (index, part)| sum + if index == 0 { part.pull } else { part.pull * 0.5 })
}

fn witness_of(pull: &Pull) -> Witness {
    if pull.listened > 0. && pull.filed > 0. {
        Witness::Both
    } else if pull.filed > 0. {
        Witness::Deezer
    } else {
        Witness::Listenbrainz
    }
}

/// The lines of questions, each judged on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Line {
    Ids,
    Labs,
    Listens,
    Shop,
    Radio,
}

/// What every question running shares (the phone's closure over its counters).
#[derive(Default)]
struct Shared {
    report: BuildReport,
    running: HashMap<Line, u32>,
    unreached: bool,
    slow: u32,
    broken: u32,
    finds: usize,
    near_done: usize,
    songs_done: usize,
    shut: bool,
    knock: Knock,
}

/// The first question put to the radio, which the rest wait on: if it is refused, none of them
/// is asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Knock {
    #[default]
    None,
    Asking,
    Answered,
}

/// Called off, which is let through everything.
struct Stop;

struct Build<'a> {
    input: &'a PoolInput,
    sources: &'a dyn Sources,
    hooks: &'a Hooks<'a>,
    edition: String,
    shared: Mutex<Shared>,
    knocked: Condvar,
}

/// A question started beside others: still running on its thread, or, in turn, already done.
enum Pending<'scope, T> {
    Done(T),
    Running(ScopedJoinHandle<'scope, T>),
}

impl<T> Pending<'_, T> {
    fn join(self) -> T {
        match self {
            Pending::Done(done) => done,
            Pending::Running(handle) => handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        }
    }
}

impl<'a> Build<'a> {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn start<'scope, 'env, T: Send + 'scope>(
        &self,
        scope: &'scope Scope<'scope, 'env>,
        task: impl FnOnce() -> T + Send + 'scope,
    ) -> Pending<'scope, T> {
        match self.hooks.side_by_side {
            SideBySide::InTurn => Pending::Done(task()),
            SideBySide::Threads => Pending::Running(scope.spawn(task)),
        }
    }

    fn open(&self, line: Line) -> bool {
        self.shared().running.get(&line).copied().unwrap_or(0) < GIVE_UP_AFTER
    }

    /// One question, asked so that its failing is an answer (attempt).
    ///
    /// A stop is the one thing let through. What ends the asking early is two requests running
    /// that failed on one service: that service is not asked again in this build. Once one has
    /// been given up for want of any answer at all, the next to go unanswered is given up at its
    /// first: with no network every service fails alike. A name whose id was already known proves
    /// nothing about the network either way, so `proves` is false for those. `closable` is for
    /// the radio, which its maintainers have said will want a login: a 401 or 403 from it is the
    /// door closing, not a failure.
    fn attempt<T>(&self, line: Line, proves: bool, closable: bool, question: impl FnOnce() -> Result<T, Failed>) -> Result<Option<T>, Stop> {
        {
            let mut shared = self.shared();
            if shared.running.get(&line).copied().unwrap_or(0) >= GIVE_UP_AFTER {
                return Ok(None);
            }
            shared.report.asked += 1;
        }
        let answer = question();
        let mut shared = self.shared();
        fn running(shared: &mut Shared, line: Line) -> &mut u32 {
            shared.running.entry(line).or_insert(0)
        }
        match answer {
            Ok(answer) => {
                if proves {
                    *running(&mut shared, line) = 0;
                }
                Ok(Some(answer))
            }
            Err(failed) => {
                if failed.failure == Failure::Stopped || (self.hooks.stopped)() {
                    return Err(Stop);
                }
                let status = failed.status_of().unwrap_or(0);
                if closable && (status == 401 || status == 403) {
                    *running(&mut shared, line) = GIVE_UP_AFTER;
                    return Ok(None);
                }
                // Nobody of that name, or no such artist: an answer, and the service is well.
                if status == 404 {
                    return Ok(None);
                }
                shared.report.failed += 1;
                *running(&mut shared, line) += 1;
                if failed.is_network() {
                    shared.report.offline += 1;
                    if failed.slow {
                        shared.slow += 1;
                    }
                    if shared.unreached {
                        *running(&mut shared, line) = GIVE_UP_AFTER;
                    } else if *running(&mut shared, line) >= GIVE_UP_AFTER {
                        shared.unreached = true;
                    }
                } else if failed.is_throttle() {
                    shared.report.throttled += 1;
                } else if status >= 500 {
                    shared.broken += 1;
                }
                Ok(None)
            }
        }
    }

    fn step(&self, artist: &str, phase: Phase, total: usize) {
        let step = {
            let mut shared = self.shared();
            let done = match phase {
                Phase::Near => {
                    shared.near_done += 1;
                    shared.near_done
                }
                Phase::Songs => {
                    shared.songs_done += 1;
                    shared.songs_done.min(total)
                }
            };
            Step { done, total, artist: artist.to_string(), phase }
        };
        (self.hooks.on_step)(&step);
    }
}


impl Build<'_> {
    /// Questions asked side by side and awaited together (the phone's Promise.all): their
    /// answers in the order they were started.
    fn all<'t, T: Send + 't>(&self, tasks: Vec<Box<dyn FnOnce() -> T + Send + 't>>) -> Vec<T> {
        match self.hooks.side_by_side {
            SideBySide::InTurn => tasks.into_iter().map(|task| task()).collect(),
            SideBySide::Threads => std::thread::scope(|scope| {
                let running: Vec<_> = tasks.into_iter().map(|task| scope.spawn(task)).collect();
                running.into_iter().map(|one| one.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
            }),
        }
    }
}

/// Every answer, or the stop one of them came to.
fn every<T>(answers: Vec<Result<T, Stop>>) -> Result<Vec<T>, Stop> {
    answers.into_iter().collect()
}

/// An artist started from, as the build learns of it.
#[derive(Clone, Debug)]
struct Start {
    seed: usize,
    mbid: Option<String>,
    shop: Option<DeezerArtist>,
    listened: Vec<Candidate>,
    filed: Vec<DeezerArtist>,
    tags: Vec<String>,
}

/// An artist whose songs are asked for: their names in both catalogues, as far as known.
#[derive(Clone, Debug)]
struct Asked {
    name: String,
    mbid: Option<String>,
    shop: Option<DeezerArtist>,
    /// An artist somebody plays, settled already, and not looked for by name again.
    settled: bool,
}

/// Who a song's entry is made as, once all the songs are in.
#[derive(Clone, Copy, Debug)]
enum Maker {
    /// More of an artist started from, by its place among the starts.
    Start(usize),
    /// A neighbour, by its place among the neighbours kept.
    Near(usize),
}

/// Offers kept for the pool, and who they are by.
struct Found {
    offers: Vec<Offer>,
    maker: Maker,
}

/// An artist's recordings from ListenBrainz, which are only ids at first, waiting in a line to be
/// named together at the end.
struct Waiting {
    name: String,
    mbid: String,
    familiar: bool,
    rows: Vec<Played>,
    /// How many of its offers the pool keeps, and whether a cover of somebody's song is left out.
    kept: usize,
    sifted: bool,
    maker: Maker,
}

/// What one artist's question for songs came to: offers now, or recordings to name later; where
/// Deezer keeps them as far as it is now known; and whether there is, or may yet be, a song.
struct Asking {
    found: Option<Found>,
    waiting: Option<Waiting>,
    shop: Option<DeezerArtist>,
    any: bool,
}

/// How an artist's songs are asked for (songsOf's arguments past the artist).
#[derive(Clone, Copy)]
struct Wanting {
    familiar: bool,
    /// A new artist is not met by their recording of a song somebody already has (notACover).
    sifted: bool,
    most: usize,
    kept: usize,
    maker: Maker,
}

/// Gathers the pool (gatherPool).
///
/// Fails only when it has nothing at all to give, and says which of four things that was, or
/// when it is stopped. Anything less is a smaller pool and a line in the report.
pub fn gather_pool(input: &PoolInput, sources: &dyn Sources, hooks: &Hooks) -> Result<Vec<Gathered>, Unbuilt> {
    let build = Build {
        input,
        sources,
        hooks,
        edition: edition_text(&input.edition),
        shared: Mutex::new(Shared::default()),
        knocked: Condvar::new(),
    };
    build.gather().unwrap_or(Err(Unbuilt::Stopped))
}

impl Build<'_> {
    fn gather(&self) -> Result<Result<Vec<Gathered>, Unbuilt>, Stop> {
        let input = self.input;
        let popularity = input.popularity;
        let seeds = &input.seeds;

        /* Who is near the artists started from. */

        let mut starts: Vec<Start> = Vec::new();
        let mut about: HashMap<String, ArtistFacts> = HashMap::new();
        std::thread::scope(|scope| -> Result<(), Stop> {
            // One seed after another: the lookups of their ids are a second and a half apart
            // whatever is done here, and it is what lets a build with no network find that out
            // from the first three. Each one's neighbours are asked for on the other host as
            // soon as its id is known.
            let mut similar = Vec::new();
            let mut seen = HashSet::new();
            for (at, seed) in seeds.iter().enumerate() {
                let titles = seed.titles.clone().unwrap_or_default();
                let mbid = self.attempt(Line::Ids, false, false, || self.sources.resolve(&seed.name, &titles))?.flatten();
                let key = mbid.clone().unwrap_or_else(|| format!("name:{}", fold_for_match(&seed.name)));
                // Two spellings of one artist are one neighbourhood, asked about once.
                if !seen.insert(key) {
                    continue;
                }
                if let Some(mbid) = mbid.clone() {
                    let place = starts.len();
                    let asking = self.start(scope, move || self.attempt(Line::Labs, true, false, || self.sources.similar(&mbid)));
                    similar.push((place, asking));
                }
                starts.push(Start { seed: at, mbid, shop: None, listened: Vec::new(), filed: Vec::new(), tags: Vec::new() });
            }

            let known: Vec<String> = starts.iter().filter_map(|start| start.mbid.clone()).collect();
            if !known.is_empty() {
                about = self.attempt(Line::Listens, true, false, || self.sources.facts(&known))?.unwrap_or_default();
            }
            for start in &mut starts {
                start.tags = start.mbid.as_ref().and_then(|mbid| about.get(mbid)).map(|facts| facts.tags.clone()).unwrap_or_default();
            }
            let total = starts.len();
            let about = &about;
            let shops: Vec<_> = starts
                .iter()
                .map(|start| {
                    let start = start.clone();
                    self.start(scope, move || -> Result<(Option<DeezerArtist>, Vec<DeezerArtist>), Stop> {
                        let shop = self.seed_shop(&start, about)?;
                        let filed = match &shop {
                            Some(shop) => self.attempt(Line::Shop, true, false, || self.sources.related(shop.id))?.unwrap_or_default(),
                            None => Vec::new(),
                        };
                        self.step(&seeds[start.seed].name, Phase::Near, total);
                        Ok((shop, filed))
                    })
                })
                .collect();
            let mut stopped = false;
            for (place, asking) in similar {
                match asking.join() {
                    Ok(listened) => starts[place].listened = listened.unwrap_or_default(),
                    Err(Stop) => stopped = true,
                }
            }
            for (start, asking) in starts.iter_mut().zip(shops) {
                match asking.join() {
                    Ok((shop, filed)) => {
                        start.shop = shop;
                        start.filed = filed;
                    }
                    Err(Stop) => stopped = true,
                }
            }
            if stopped { Err(Stop) } else { Ok(()) }
        })?;
        // Known to neither catalogue, or not to be told from others of the name: it leads
        // nowhere, and is said to have.
        self.shared().report.unresolved = starts
            .iter()
            .filter(|start| start.mbid.is_none() && start.shop.is_none())
            .map(|start| seeds[start.seed].name.clone())
            .collect();

        let mut everybody: Vec<String> = Vec::new();
        for row in starts.iter().flat_map(|start| &start.listened) {
            if !everybody.contains(&row.mbid) {
                everybody.push(row.mbid.clone());
            }
        }
        let users = if everybody.is_empty() {
            HashMap::new()
        } else {
            self.attempt(Line::Listens, true, false, || self.sources.popularity(&everybody))?.unwrap_or_default()
        };

        let own: HashSet<String> = starts
            .iter()
            .flat_map(|start| [Some(fold_for_match(&seeds[start.seed].name)), start.mbid.clone()])
            .flatten()
            .collect();
        let mut neighbours: Vec<Neighbour> = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        let neighbour = |neighbours: &mut Vec<Neighbour>, places: &mut HashMap<String, usize>, name: &str| -> usize {
            let key = fold_for_match(name);
            if let Some(at) = places.get(&key) {
                return *at;
            }
            places.insert(key.clone(), neighbours.len());
            neighbours.push(Neighbour {
                key,
                name: name.to_string(),
                mbid: None,
                shop: None,
                by: Vec::new(),
                pulls: Vec::new(),
                worth: 0.,
                familiar: false,
                tags: Vec::new(),
                factor: 1.,
            });
            neighbours.len() - 1
        };
        let led = |entry: &mut Neighbour, seed: usize| -> usize {
            let name = &seeds[seed].name;
            if let Some(at) = entry.by.iter().position(|(had, _)| had == name) {
                return at;
            }
            entry.by.push((name.clone(), Led { seed, listened: 0., filed: 0. }));
            entry.by.len() - 1
        };

        for start in &starts {
            for row in listened_near(&start.listened, &users, popularity) {
                if row.mbid == VARIOUS_ARTISTS || is_nobody(&row.name) || own.contains(&row.mbid) || own.contains(&fold_for_match(&row.name)) {
                    continue;
                }
                if fold_for_match(&row.name).is_empty() {
                    continue;
                }
                let at = neighbour(&mut neighbours, &mut places, &row.name);
                let entry = &mut neighbours[at];
                entry.mbid.get_or_insert_with(|| row.mbid.clone());
                let mark = led(entry, start.seed);
                entry.by[mark].1.listened = entry.by[mark].1.listened.max(row.near);
                self.shared().report.heard.listened = true;
            }
            for row in filed_near(&start.filed) {
                let key = fold_for_match(&row.artist.name);
                if is_nobody(&row.artist.name) || own.contains(&key) || key.is_empty() {
                    continue;
                }
                let at = neighbour(&mut neighbours, &mut places, &row.artist.name);
                let entry = &mut neighbours[at];
                entry.shop.get_or_insert_with(|| row.artist.clone());
                let mark = led(entry, start.seed);
                entry.by[mark].1.filed = entry.by[mark].1.filed.max(row.near);
                self.shared().report.heard.filed = true;
            }
        }

        let blocked = |mbid: Option<&str>, shop: Option<&DeezerArtist>| {
            mbid.is_some_and(|mbid| input.blocked_ids.contains(mbid))
                || shop.is_some_and(|shop| input.blocked_ids.contains(&format!("dz:artist:{}", shop.id)))
        };

        let mut kept: Vec<Neighbour> = Vec::new();
        for mut entry in neighbours {
            let standing = standing_of(&input.standings, &[Some(&entry.name)]);
            if standing.out || blocked(entry.mbid.as_deref(), entry.shop.as_ref()) {
                self.shared().report.dropped.out += 1;
                continue;
            }
            entry.factor = standing.factor;
            entry.familiar = input.owned.contains(&entry.key);
            let mut pulls: Vec<Pull> = entry
                .by
                .iter()
                .map(|(_, led)| {
                    let near = together(led.listened, led.filed);
                    Pull { seed: led.seed, near, listened: led.listened, filed: led.filed, pull: seeds[led.seed].weight * near }
                })
                .collect();
            pulls.sort_by(|left, right| right.pull.total_cmp(&left.pull).then_with(|| before(&seeds[left.seed].name, &seeds[right.seed].name)));
            entry.pulls = pulls;
            entry.worth = worth_of(&entry.pulls) * entry.factor;
            kept.push(entry);
        }
        let mut neighbours = kept;
        {
            let mut shared = self.shared();
            shared.report.artists = neighbours.len() as u32;
            shared.report.seeds = starts
                .iter()
                .filter(|start| !start.listened.is_empty() || !start.filed.is_empty() || start.shop.is_some() || start.mbid.is_some())
                .count() as u32;
        }

        /* Whose songs to ask for. */

        let places = input.count.div_ceil(2);
        let mine = |start: &Start| -> Vec<usize> {
            let mut drawn: Vec<(usize, f64)> = neighbours
                .iter()
                .enumerate()
                .filter(|(_, entry)| !entry.familiar && entry.pulls.first().is_some_and(|first| first.seed == start.seed))
                .map(|(at, entry)| {
                    let first = &entry.pulls[0];
                    let agreed = match entry.pulls.get(1) {
                        Some(second) if second.pull >= SECOND_PULL * first.pull => 1.15,
                        _ => 1.,
                    };
                    (at, first.near * agreed * entry.factor * (0.7 + 0.6 * chance(&self.edition, &entry.key)))
                })
                .collect();
            drawn.sort_by(|left, right| right.1.total_cmp(&left.1).then_with(|| before(&neighbours[left.0].key, &neighbours[right.0].key)));
            drawn.into_iter().map(|(at, _)| at).collect()
        };
        let leading: Vec<(usize, Vec<usize>)> =
            starts.iter().enumerate().map(|(at, start)| (at, mine(start))).filter(|(_, queue)| !queue.is_empty()).collect();
        let weights: Vec<f64> = leading.iter().map(|(at, _)| seeds[starts[*at].seed].weight).collect();
        let shares = share_places(&weights, places);
        // Half as many again as each has places, and one at least: what the list needs, and
        // something to put in a place that falls empty. With the shop gone every artist is three
        // requests and not one, so one spare is all.
        let shop_open = self.open(Line::Shop);
        let wanted = |share: usize| share + if shop_open { 1.max(share.div_ceil(2)) } else { 1 };
        let plan: Vec<(Vec<usize>, usize)> = leading.into_iter().zip(&shares).map(|((_, queue), share)| (queue, wanted(*share))).collect();

        // What is known of the ones likely to be asked about, their genres and where Deezer keeps
        // those only ListenBrainz named, asked together and once.
        let unplaced: Vec<&String> =
            plan.iter().flat_map(|(queue, want)| queue.iter().take(want + SPARE_TRIES)).filter_map(|at| neighbours[*at].mbid.as_ref()).collect();
        let mut asked_about: Vec<String> = Vec::new();
        for mbid in unplaced {
            if !asked_about.contains(mbid) {
                asked_about.push(mbid.clone());
            }
        }
        asked_about.truncate(50);
        let more = if asked_about.is_empty() {
            HashMap::new()
        } else {
            self.attempt(Line::Listens, true, false, || self.sources.facts(&asked_about))?.unwrap_or_default()
        };
        for entry in &mut neighbours {
            if let Some(mbid) = &entry.mbid {
                entry.tags = more.get(mbid).or_else(|| about.get(mbid)).map(|facts| facts.tags.clone()).unwrap_or_default();
            }
        }

        let total = plan.iter().map(|(queue, want)| (*want).min(queue.len())).sum::<usize>()
            + starts.iter().filter(|start| start.mbid.is_some() || start.shop.is_some()).count();
        if !plan.is_empty() || !starts.is_empty() {
            (self.hooks.on_naming)();
        }

        // A couple of artists somebody has but was not started from, for being near one that was.
        let mut theirs: Vec<usize> = (0..neighbours.len()).filter(|at| neighbours[*at].familiar).collect();
        theirs.sort_by(|left, right| {
            neighbours[*right].worth.total_cmp(&neighbours[*left].worth).then_with(|| before(&neighbours[*left].key, &neighbours[*right].key))
        });
        theirs.truncate(OWNED_NEIGHBOURS);

        let more = &more;
        let neighbours_then = &neighbours;
        let asked_of = |entry: &Neighbour| Asked { name: entry.name.clone(), mbid: entry.mbid.clone(), shop: entry.shop.clone(), settled: false };
        let mut fetching: Vec<Box<dyn FnOnce() -> Result<Vec<(Maker, Asking)>, Stop> + Send + '_>> = Vec::new();
        // The artists started from: more of what somebody already plays.
        for (at, start) in starts.iter().enumerate() {
            let name = &seeds[start.seed].name;
            let standing = standing_of(&input.standings, &[Some(name)]);
            if standing.out || blocked(start.mbid.as_deref(), start.shop.as_ref()) {
                continue;
            }
            // Nobody could say which artist of the name this is: none of them is offered as "more
            // from" it.
            if start.mbid.is_none() && start.shop.is_none() {
                continue;
            }
            let artist = Asked { name: name.clone(), mbid: start.mbid.clone(), shop: start.shop.clone(), settled: true };
            fetching.push(Box::new(move || {
                let wanting = Wanting { familiar: true, sifted: false, most: SHOP_MORE, kept: MORE_KEPT, maker: Maker::Start(at) };
                let asking = self.songs_of(artist, wanting, more)?;
                self.step(name, Phase::Songs, total);
                Ok(vec![(Maker::Start(at), asking)])
            }));
        }
        // The new artists, each seed filling its own places from its own nearest. One that turns
        // out to have no song to offer gives its turn to the next.
        for (queue, want) in &plan {
            fetching.push(Box::new(move || {
                let mut asked = Vec::new();
                let (mut have, mut tried) = (0, 0);
                for at in queue {
                    if have >= *want || tried >= want + SPARE_TRIES {
                        break;
                    }
                    tried += 1;
                    let entry = &neighbours_then[*at];
                    let wanting = Wanting { familiar: false, sifted: true, most: SHOP_FIRST, kept: FIRST_KEPT, maker: Maker::Near(*at) };
                    let asking = self.songs_of(asked_of(entry), wanting, more)?;
                    if asking.any {
                        have += 1;
                        self.step(&entry.name, Phase::Songs, total);
                    }
                    asked.push((Maker::Near(*at), asking));
                }
                Ok(asked)
            }));
        }
        for at in &theirs {
            let at = *at;
            let artist = asked_of(&neighbours_then[at]);
            fetching.push(Box::new(move || {
                let wanting = Wanting { familiar: true, sifted: false, most: SHOP_OWNED, kept: FIRST_KEPT, maker: Maker::Near(at) };
                Ok(vec![(Maker::Near(at), self.songs_of(artist, wanting, more)?)])
            }));
        }
        let fetched = every(self.all(fetching))?;

        let mut found: Vec<Found> = Vec::new();
        let mut waiting: Vec<Waiting> = Vec::new();
        let mut shops: Vec<(usize, Option<DeezerArtist>)> = Vec::new();
        for (maker, asking) in fetched.into_iter().flatten() {
            found.extend(asking.found);
            waiting.extend(asking.waiting);
            if let Maker::Near(at) = maker {
                shops.push((at, asking.shop));
            }
        }
        // Where a search found Deezer's name for a neighbour, its songs are filed under it.
        for (at, shop) in shops {
            neighbours[at].shop = shop;
        }

        // What ListenBrainz offered, named and checked together.
        if !waiting.is_empty() {
            for wait in &mut waiting {
                wait.rows.sort_by(|left, right| right.listens.total_cmp(&left.listens).then_with(|| before(&left.mbid, &right.mbid)));
                wait.rows.truncate(if wait.familiar { NAMED_MORE } else { NAMED_FIRST });
            }
            let mut ids: Vec<String> = Vec::new();
            for row in waiting.iter().flat_map(|wait| &wait.rows) {
                if !ids.contains(&row.mbid) {
                    ids.push(row.mbid.clone());
                }
            }
            type Answer = Result<(Option<HashMap<String, Recording>>, Option<HashMap<String, Issued>>), Stop>;
            let mut questions: Vec<Box<dyn FnOnce() -> Answer + Send + '_>> = Vec::new();
            for batch in ids.chunks(DETAILS_AT_ONCE) {
                questions.push(Box::new(move || Ok((self.attempt(Line::Listens, true, false, || self.sources.details(batch))?, None))));
            }
            for batch in ids.chunks(ISSUED_AT_ONCE) {
                questions.push(Box::new(move || Ok((None, self.attempt(Line::Ids, true, false, || self.sources.issued(batch))?))));
            }
            let mut details: HashMap<String, Recording> = HashMap::new();
            let mut issued: HashMap<String, Issued> = HashMap::new();
            for (named, checked) in every(self.all(questions))? {
                details.extend(named.unwrap_or_default());
                issued.extend(checked.unwrap_or_default());
            }
            for wait in waiting {
                let offers = listened_offers(
                    &wait.rows,
                    &details,
                    &issued,
                    &wait.mbid,
                    &wait.name,
                    &input.owned_songs,
                    wait.familiar,
                    popularity,
                    cover_url,
                );
                let offers = if wait.sifted { self.not_a_cover(offers) } else { offers };
                {
                    let mut shared = self.shared();
                    shared.report.considered += wait.rows.len() as u32;
                    if offers.is_empty() {
                        shared.report.songs.none += 1;
                    } else {
                        shared.report.songs.listened += 1;
                    }
                }
                found.push(Found { offers: drawn(offers, wait.kept, &self.edition), maker: wait.maker });
            }
        }

        let mut best = Best::default();
        for Found { offers, maker } in found {
            for offer in offers {
                let entry = match maker {
                    Maker::Start(at) => self.start_entry(offer, &starts[at]),
                    Maker::Near(at) => self.near_entry(offer, &neighbours[at]),
                };
                best.keep(entry, &input.owned_songs, &mut self.shared());
            }
        }

        /* Nobody led anywhere: what is tagged the way somebody listens. */

        let shut = self.shared().shut;
        if best.songs.is_empty() && !input.searches.is_empty() && !shut && self.open(Line::Radio) {
            let band = match popularity {
                Popularity::Known => Band { begin: 80, end: 100 },
                Popularity::Deep => Band { begin: 50, end: 85 },
                Popularity::Any => Band { begin: 50, end: 100 },
            };
            let mut questions: Vec<Box<dyn FnOnce() -> Result<Vec<TaggedRecording>, Stop> + Send + '_>> = Vec::new();
            for search in &input.searches {
                questions.push(Box::new(move || {
                    let asked = || self.sources.tagged(&search.tags, search.operator, band, TAGGED_AT_ONCE);
                    Ok(self.attempt(Line::Radio, true, true, asked)?.unwrap_or_default())
                }));
            }
            let searched = every(self.all(questions))?;
            let mut picked: Vec<(String, &TagSearch, f64)> = Vec::new();
            for (search, rows) in input.searches.iter().zip(searched) {
                let mut drawn: Vec<(f64, TaggedRecording)> = rows.into_iter().map(|row| (chance(&self.edition, &row.mbid), row)).collect();
                drawn.sort_by(|left, right| right.0.total_cmp(&left.0));
                for (_, row) in drawn.into_iter().take(PER_SEARCH) {
                    if !picked.iter().any(|(mbid, _, _)| *mbid == row.mbid) {
                        picked.push((row.mbid, search, (row.percent / 100.).clamp(0., 1.)));
                    }
                }
            }
            let ids: Vec<String> = picked.iter().map(|(mbid, _, _)| mbid.clone()).take(DETAILS_AT_ONCE).collect();
            let details = if picked.is_empty() {
                HashMap::new()
            } else {
                self.attempt(Line::Listens, true, false, || self.sources.details(&ids))?.unwrap_or_default()
            };
            for (mbid, search, place) in picked {
                let mut shared = self.shared();
                shared.report.considered += 1;
                let recording = details.get(&mbid);
                let credited = recording.and_then(|recording| recording.artists.as_ref()?.first());
                let (Some(recording), Some(credited)) = (recording, credited) else {
                    shared.report.dropped.unknown += 1;
                    continue;
                };
                if credited.mbid == VARIOUS_ARTISTS || is_nobody(&recording.artist) {
                    shared.report.dropped.unknown += 1;
                    continue;
                }
                if another_take(&recording.title).is_some()
                    || doubtful_record(recording.release.as_deref()).is_some()
                    || is_talk(&recording.tags)
                {
                    shared.report.dropped.take += 1;
                    continue;
                }
                if !is_song_length(recording.duration_sec) {
                    shared.report.dropped.length += 1;
                    continue;
                }
                let standing = standing_of(&input.standings, &[Some(&credited.name), Some(&recording.artist)]);
                let any_blocked =
                    recording.artists.iter().flatten().any(|entry| input.blocked_ids.contains(&entry.mbid));
                if standing.out || any_blocked {
                    shared.report.dropped.out += 1;
                    continue;
                }
                let familiar = [credited.name.clone(), recording.artist.clone(), lead_artist(&recording.artist)]
                    .iter()
                    .any(|name| input.owned.contains(&fold_for_match(name)));
                let score = TAG_WEIGHT
                    * standing.factor
                    * (1. + tag_fit(&recording.tags, &input.weights) * 0.3)
                    * popularity_tilt(popularity, place);
                let entry = Gathered {
                    recording_mbid: recording.mbid.clone(),
                    title: plain_title(&recording.title, Some(&recording.artist)),
                    artist: if recording.artist.is_empty() { credited.name.clone() } else { recording.artist.clone() },
                    artist_mbid: credited.mbid.clone(),
                    release: recording.release.clone(),
                    cover_url: cover_url(recording),
                    because: search.label.clone(),
                    familiar,
                    score,
                    tags: recording.tags.clone(),
                    duration_sec: recording.duration_sec,
                    why: why(WhyKind::Tags, Vec::new(), search.tags.clone(), recording.tags.clone(), None, !familiar),
                    listens: None,
                    edition: input.edition.clone(),
                    share: None,
                };
                best.keep(entry, &input.owned_songs, &mut shared);
            }
        }

        let mut pool = best.songs;
        pool.sort_by(|left, right| right.score.total_cmp(&left.score).then_with(|| before(&left.recording_mbid, &right.recording_mbid)));
        let report = self.shared().report.clone();
        (self.hooks.on_report)(&report);

        if pool.is_empty() {
            // Nothing reached is one thing, told to wait is another, and having asked and been
            // answered and still having nothing is the third.
            let shared = self.shared();
            let unanswered = report.offline + shared.broken;
            if unanswered > 0 && unanswered + report.throttled >= report.failed {
                // Offline only where something never left the computer at all. Every one of them
                // sent and unanswered is the far end's trouble.
                let fault = if report.offline > shared.slow { BuildFault::Offline } else { BuildFault::Unreachable };
                return Ok(Err(Unbuilt::Fault(fault)));
            }
            if report.throttled > 0 {
                return Ok(Err(Unbuilt::Fault(BuildFault::Throttled)));
            }
            return Ok(Err(Unbuilt::Fault(BuildFault::Nothing)));
        }
        Ok(Ok(pool))
    }

    /// Where Deezer keeps an artist somebody plays (seedShop).
    ///
    /// By MusicBrainz's link where the artist is known there: that id was settled by somebody's
    /// songs or by being the only one of its name. Otherwise by the name, believed only where one
    /// artist has it. Where several do, each one's most played are asked for and the artist is
    /// whichever has somebody's songs among them; none of them having any, or nothing to check
    /// with, is nobody.
    fn seed_shop(&self, start: &Start, about: &HashMap<String, ArtistFacts>) -> Result<Option<DeezerArtist>, Stop> {
        let seed = &self.input.seeds[start.seed];
        if let Some(id) = start.mbid.as_ref().and_then(|mbid| about.get(mbid)?.deezer_id) {
            return Ok(Some(DeezerArtist { id, name: seed.name.clone(), fans: None }));
        }
        let found = self.attempt(Line::Shop, true, false, || self.sources.find(&seed.name))?.unwrap_or_default();
        let same = namesakes(&found, &seed.name);
        if same.len() <= 1 {
            return Ok(same.into_iter().next());
        }
        let proof = evidence(seed.titles.as_deref().unwrap_or_default(), &seed.name, usize::MAX);
        if proof.is_empty() {
            return Ok(None);
        }
        let mut questions: Vec<Box<dyn FnOnce() -> Result<(DeezerArtist, Vec<DeezerTrack>), Stop> + Send + '_>> = Vec::new();
        for artist in same.into_iter().take(NAMESAKES_LOOKED_AT) {
            questions.push(Box::new(move || {
                let tracks = self.attempt(Line::Shop, true, false, || self.sources.top(artist.id, SHOP_MORE))?.unwrap_or_default();
                Ok((artist, tracks))
            }));
        }
        let looked = every(self.all(questions))?;
        Ok(artist_by_songs(&looked, &proof))
    }

    /// Where Deezer keeps a neighbour (inShop): by MusicBrainz's link, or else by a search for the
    /// name, for only so many of them.
    fn in_shop(&self, name: &str, mbid: Option<&str>, facts: &HashMap<String, ArtistFacts>) -> Result<Option<DeezerArtist>, Stop> {
        if let Some(id) = mbid.and_then(|mbid| facts.get(mbid)?.deezer_id) {
            return Ok(Some(DeezerArtist { id, name: name.to_string(), fans: None }));
        }
        {
            let mut shared = self.shared();
            shared.finds += 1;
            if shared.finds > FINDS {
                return Ok(None);
            }
        }
        let found = self.attempt(Line::Shop, true, false, || self.sources.find(name))?.unwrap_or_default();
        Ok(same_artist(&found, name))
    }

    /// An artist's songs (songsOf): Deezer's where it has the artist, and otherwise ListenBrainz's,
    /// which are only ids at first, so those wait in a line and are named together at the end.
    fn songs_of(&self, mut artist: Asked, wanting: Wanting, more: &HashMap<String, ArtistFacts>) -> Result<Asking, Stop> {
        let popularity = self.input.popularity;
        let offered = |offers: Vec<Offer>| Some(Found { offers: drawn(offers, wanting.kept, &self.edition), maker: wanting.maker });
        // A neighbour may still be looked for by name. An artist somebody plays was settled
        // already, and is not asked about again here.
        if artist.shop.is_none() && !artist.settled && self.open(Line::Shop) {
            artist.shop = self.in_shop(&artist.name, artist.mbid.as_deref(), more)?;
        }
        if let Some(shop) = artist.shop.clone()
            && self.open(Line::Shop)
        {
            let tracks = self.attempt(Line::Shop, true, false, || self.sources.top(shop.id, wanting.most))?;
            if let Some(tracks) = tracks.filter(|tracks| !tracks.is_empty()) {
                let offers = shop_offers(&tracks, &shop, &self.input.owned_songs, wanting.familiar, popularity);
                let offers = if wanting.sifted { self.not_a_cover(offers) } else { offers };
                let any = !offers.is_empty();
                {
                    let mut shared = self.shared();
                    shared.report.considered += tracks.len() as u32;
                    if any {
                        shared.report.songs.shop += 1;
                    } else {
                        shared.report.songs.none += 1;
                    }
                }
                return Ok(Asking { found: offered(offers), waiting: None, shop: artist.shop, any });
            }
        }
        if let Some(mbid) = artist.mbid.clone()
            && !self.shared().shut
            && self.open(Line::Radio)
            && self.open(Line::Listens)
        {
            let size = RadioSize { artists: 0, recordings: if wanting.familiar { LISTENED_MORE } else { LISTENED_FIRST } };
            let band = if wanting.familiar { OWN_BAND } else { band_of(popularity) };
            // The first question put to the radio is waited on by the rest: if it is refused, none
            // of them is asked.
            let knocking = {
                let mut shared = self.shared();
                while shared.knock == Knock::Asking {
                    shared = self.knocked.wait(shared).unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                let open = shared.running.get(&Line::Radio).copied().unwrap_or(0) < GIVE_UP_AFTER;
                let knocking = open && shared.knock == Knock::None;
                if knocking {
                    shared.knock = Knock::Asking;
                }
                open.then_some(knocking)
            };
            let answer = match knocking {
                Some(knocking) => {
                    let answer = self.attempt(Line::Radio, true, true, || self.sources.radio(&mbid, band, size));
                    if knocking {
                        self.shared().knock = Knock::Answered;
                        self.knocked.notify_all();
                    }
                    answer?
                }
                None => None,
            };
            if !self.open(Line::Radio) {
                self.shared().shut = true;
            }
            let rows = answer
                .and_then(|artists| artists.into_iter().find(|entry| entry.mbid == mbid))
                .map(|entry| entry.recordings)
                .unwrap_or_default();
            if !rows.is_empty() {
                let waiting = Waiting {
                    name: artist.name.clone(),
                    mbid,
                    familiar: wanting.familiar,
                    rows,
                    kept: wanting.kept,
                    sifted: wanting.sifted,
                    maker: wanting.maker,
                };
                return Ok(Asking { found: None, waiting: Some(waiting), shop: artist.shop, any: true });
            }
        }
        self.shared().report.songs.none += 1;
        Ok(Asking { found: None, waiting: None, shop: artist.shop, any: false })
    }

    /// A new artist is not met by their recording of a song somebody already has by somebody else
    /// (notACover): Deezer's most played for Motörhead includes their `Enter Sandman`, and
    /// nothing a shop says of a track tells a cover from a song.
    fn not_a_cover(&self, offers: Vec<Offer>) -> Vec<Offer> {
        let owned_titles: HashSet<&str> =
            self.input.owned_songs.iter().map(|key| key.find('|').map_or(key.as_str(), |at| &key[at + 1..])).collect();
        offers.into_iter().filter(|offer| !owned_titles.contains(&loose_song_key(&offer.title, Some(""))[1..])).collect()
    }

    /// A song as the pool keeps it (entryOf).
    fn entry_of(&self, offer: Offer, name: &str, mbid: Option<&str>, shop: Option<&DeezerArtist>, rest: Rest) -> Gathered {
        let artist_mbid = match mbid {
            Some(mbid) => mbid.to_string(),
            None => format!("dz:artist:{}", shop.map_or_else(|| fold_for_match(name), |shop| shop.id.to_string())),
        };
        Gathered {
            recording_mbid: offer.id,
            title: offer.title,
            artist: if offer.credit.is_empty() { name.to_string() } else { offer.credit },
            artist_mbid,
            release: offer.release,
            cover_url: offer.cover,
            because: rest.because,
            familiar: rest.familiar,
            score: rest.score,
            tags: offer.tags,
            duration_sec: offer.duration_sec,
            why: rest.why,
            listens: offer.listens,
            edition: self.input.edition.clone(),
            share: rest.share,
        }
    }

    /// More of an artist somebody plays: theirs, and said to be theirs whoever else they are near.
    fn start_entry(&self, mut offer: Offer, start: &Start) -> Gathered {
        let seed = &self.input.seeds[start.seed];
        let standing = standing_of(&self.input.standings, &[Some(&seed.name)]);
        if offer.tags.is_empty() {
            offer.tags = start.tags.clone();
        }
        let tags = offer.tags.clone();
        let score = seed.weight * standing.factor * (1. + tag_fit(&tags, &self.input.weights) * 0.3) * offer.weight;
        let rest = Rest {
            because: seed.name.clone(),
            familiar: true,
            share: Some(seed.weight),
            score,
            why: why(WhyKind::Yours, vec![seed.name.clone()], Vec::new(), tags, None, false),
        };
        self.entry_of(offer, &seed.name, start.mbid.as_deref(), start.shop.as_ref(), rest)
    }

    /// A song of a neighbour's, on the list for the one or two it is near (nearEntry).
    fn near_entry(&self, mut offer: Offer, entry: &Neighbour) -> Gathered {
        let seeds = &self.input.seeds;
        let first = &entry.pulls[0];
        let mut named = vec![seeds[first.seed].name.clone()];
        if let Some(second) = entry.pulls.get(1)
            && second.pull >= SECOND_PULL * first.pull
        {
            named.push(seeds[second.seed].name.clone());
        }
        if offer.tags.is_empty() {
            offer.tags = entry.tags.clone();
        }
        let tags = offer.tags.clone();
        let score = entry.worth * (1. + tag_fit(&tags, &self.input.weights) * 0.3) * offer.weight;
        let mut said = why(WhyKind::Near, named.clone(), Vec::new(), tags, Some(first.near), true);
        said.witness = Some(witness_of(first));
        if entry.familiar {
            // Somebody's own artist, come upon by way of another: theirs first, and the way here
            // kept beside it.
            said.kind = WhyKind::Yours;
            said.seeds = vec![entry.name.clone()];
            said.via = Some(named.clone());
            said.fresh = false;
        }
        let rest = Rest { because: named.join(" · "), familiar: entry.familiar, share: Some(seeds[first.seed].weight), score, why: said };
        self.entry_of(offer, &entry.name, entry.mbid.as_deref(), entry.shop.as_ref(), rest)
    }
}

/// The pool as it is kept: one place for one song, whichever catalogue it came from and however
/// it spells it, the one that scores most.
#[derive(Default)]
struct Best {
    songs: Vec<Gathered>,
    at: HashMap<String, usize>,
}

impl Best {
    fn keep(&mut self, entry: Gathered, owned: &HashSet<String>, shared: &mut Shared) {
        let key = loose_song_key(&entry.title, Some(&entry.artist));
        if owned.contains(&key) {
            shared.report.dropped.owned += 1;
            return;
        }
        match self.at.get(&key) {
            Some(at) if entry.score > self.songs[*at].score => self.songs[*at] = entry,
            Some(_) => {}
            None => {
                self.at.insert(key, self.songs.len());
                self.songs.push(entry);
            }
        }
    }
}

/// What a song's entry says beside the offer itself.
struct Rest {
    because: String,
    familiar: bool,
    share: Option<f64>,
    score: f64,
    why: Why,
}

fn why(kind: WhyKind, seeds: Vec<String>, searched: Vec<String>, tags: Vec<String>, similarity: Option<f64>, fresh: bool) -> Why {
    Why { kind, seeds, searched, tags, similarity, fresh, witness: None, via: None, extra: serde_json::Map::new() }
}

/// The order of JavaScript's `left < right ? -1 : 1`: never equal.
fn before(left: &str, right: &str) -> std::cmp::Ordering {
    if js_less(left, right).is_lt() { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater }
}

/// As many of an artist's offers as the pool keeps, drawn by this edition's chance and leaning
/// the way the offers are weighted (drawn): so that the next edition offers other songs of the
/// same artist, and the same edition the same ones.
fn drawn(offers: Vec<Offer>, most: usize, edition: &str) -> Vec<Offer> {
    let mut drawn: Vec<(f64, Offer)> =
        offers.into_iter().map(|offer| (offer.weight * (0.5 + chance(edition, &offer.id)), offer)).collect();
    drawn.sort_by(|left, right| right.0.total_cmp(&left.0).then_with(|| before(&left.1.id, &right.1.id)));
    drawn.into_iter().take(most).map(|(_, offer)| offer).collect()
}

/* ------------------------------------------------------------------------ */
/* Answers kept, so that the same thing is not asked twice in a day.        */
/* ------------------------------------------------------------------------ */

/// One answer as it is kept: whatever the question was answered with.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Candidates(Vec<Candidate>),
    /// How many people play one artist; none where the service had never counted them, kept so
    /// that they are not asked about again.
    Users(Option<f64>),
    Facts(ArtistFacts),
    Artists(Vec<DeezerArtist>),
    Tracks(Vec<DeezerTrack>),
    Radio(Vec<RadioArtist>),
    Tagged(Vec<TaggedRecording>),
    Recording(Recording),
    Issued(Issued),
}

/// An answer and when it was given, in milliseconds since the epoch.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub at: i64,
    pub value: Answer,
}

/// Somewhere to put an answer (AnswerCache): in the app a map in memory.
pub trait AnswerCache: Sync {
    fn get(&self, key: &str) -> Option<Kept>;
    fn set(&self, key: &str, entry: Kept);
}

const HOUR: i64 = 3_600_000;

/// How long each kind of answer is believed (KEPT_FOR).
///
/// What an artist is most played for, for a day: long enough that a second refresh the same
/// evening asks almost nothing, and short enough that a new single is on the list the week it
/// comes out. Who a shop files beside whom, for a week. How near two artists are, how many people
/// play them, where another catalogue keeps them and what a recording is called do not change
/// from one month to the next. What makes one list differ from the last is the edition's chance
/// and not a fresh answer, so nothing is lost by keeping.
pub mod kept_for {
    use super::HOUR;
    pub const RADIO: i64 = 24 * HOUR;
    pub const TAGGED: i64 = 24 * HOUR;
    pub const TOP: i64 = 24 * HOUR;
    pub const RELATED: i64 = 7 * 24 * HOUR;
    pub const SIMILAR: i64 = 30 * 24 * HOUR;
    pub const POPULARITY: i64 = 30 * 24 * HOUR;
    pub const FACTS: i64 = 30 * 24 * HOUR;
    pub const FIND: i64 = 30 * 24 * HOUR;
    pub const DETAILS: i64 = 30 * 24 * HOUR;
    pub const ISSUED: i64 = 30 * 24 * HOUR;
}

/// A cache in memory that forgets its oldest when it has grown past all use (memoryCache): the
/// last written is the newest.
pub struct MemoryCache {
    limit: usize,
    held: Mutex<(u64, HashMap<String, (u64, Kept)>, std::collections::BTreeMap<u64, String>)>,
}

/// The phone's limit on what is kept in memory.
pub const MEMORY_LIMIT: usize = 4_000;

pub fn memory_cache(limit: usize) -> MemoryCache {
    MemoryCache { limit, held: Mutex::new((0, HashMap::new(), std::collections::BTreeMap::new())) }
}

impl AnswerCache for MemoryCache {
    fn get(&self, key: &str) -> Option<Kept> {
        let held = self.held.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        held.1.get(key).map(|(_, kept)| kept.clone())
    }

    fn set(&self, key: &str, entry: Kept) {
        let mut held = self.held.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (next, by_key, order) = &mut *held;
        if let Some((was, _)) = by_key.remove(key) {
            order.remove(&was);
        }
        *next += 1;
        by_key.insert(key.to_string(), (*next, entry));
        order.insert(*next, key.to_string());
        while by_key.len() > self.limit {
            let Some((_, oldest)) = order.pop_first() else { break };
            by_key.remove(&oldest);
        }
    }
}

/// The same questions, answered from what was kept where that is fresh (remembering).
///
/// A failure is never kept, so it is asked again next time; an empty answer is, because "nobody
/// is near this artist" is as true an hour later. Details are kept a recording at a time, and
/// only the recordings not already known are asked about.
pub struct Remembering<'a> {
    pub sources: &'a dyn Sources,
    pub cache: &'a dyn AnswerCache,
    /// The time, in milliseconds since the epoch.
    pub now: &'a (dyn Fn() -> i64 + Sync),
}

impl Remembering<'_> {
    fn fresh(&self, key: &str, life: i64) -> Option<Answer> {
        let kept = self.cache.get(key)?;
        let now = (self.now)();
        (now - kept.at < life && now >= kept.at).then_some(kept.value)
    }

    fn through<T>(
        &self,
        key: String,
        life: i64,
        ask: impl FnOnce() -> Result<T, Failed>,
        wrap: impl Fn(T) -> Answer,
        unwrap: impl Fn(Answer) -> Option<T>,
    ) -> Result<T, Failed> {
        if let Some(value) = self.fresh(&key, life).and_then(&unwrap) {
            return Ok(value);
        }
        let value = ask()?;
        let kept = wrap(value);
        self.cache.set(&key, Kept { at: (self.now)(), value: kept.clone() });
        Ok(unwrap(kept).expect("an answer unwraps as it was wrapped"))
    }

    /// A question about many ids at once, answered an id at a time from what was kept (each).
    /// [absent] is what to keep for an id the answer left out, so that it is not asked about
    /// again; none keeps nothing.
    fn each<T: Clone>(
        &self,
        kind: &str,
        life: i64,
        ids: &[String],
        ask: impl FnOnce(&[String]) -> Result<HashMap<String, T>, Failed>,
        wrap: impl Fn(T) -> Answer,
        unwrap: impl Fn(Answer) -> Option<Option<T>>,
        absent: Option<Answer>,
    ) -> Result<HashMap<String, T>, Failed> {
        let mut found = HashMap::new();
        let mut missing = Vec::new();
        for id in ids {
            match self.fresh(&format!("{kind}|{id}"), life).and_then(&unwrap) {
                Some(value) => {
                    if let Some(value) = value {
                        found.insert(id.clone(), value);
                    }
                }
                None => missing.push(id.clone()),
            }
        }
        if !missing.is_empty() {
            let answer = ask(&missing)?;
            for id in &missing {
                let key = format!("{kind}|{id}");
                match answer.get(id) {
                    Some(value) => {
                        self.cache.set(&key, Kept { at: (self.now)(), value: wrap(value.clone()) });
                        found.insert(id.clone(), value.clone());
                    }
                    None => {
                        if let Some(absent) = &absent {
                            self.cache.set(&key, Kept { at: (self.now)(), value: absent.clone() });
                        }
                    }
                }
            }
        }
        Ok(found)
    }
}

fn band_key(band: Band) -> String {
    format!("{}-{}", band.begin, band.end)
}

impl Sources for Remembering<'_> {
    fn resolve(&self, name: &str, titles: &[String]) -> Result<Option<String>, Failed> {
        self.sources.resolve(name, titles)
    }

    fn similar(&self, mbid: &str) -> Result<Vec<Candidate>, Failed> {
        self.through(
            format!("similar|{mbid}"),
            kept_for::SIMILAR,
            || self.sources.similar(mbid),
            Answer::Candidates,
            |kept| if let Answer::Candidates(value) = kept { Some(value) } else { None },
        )
    }

    fn popularity(&self, mbids: &[String]) -> Result<HashMap<String, f64>, Failed> {
        self.each(
            "popularity",
            kept_for::POPULARITY,
            mbids,
            |missing| self.sources.popularity(missing),
            |users| Answer::Users(Some(users)),
            |kept| if let Answer::Users(value) = kept { Some(value) } else { None },
            Some(Answer::Users(None)),
        )
    }

    fn facts(&self, mbids: &[String]) -> Result<HashMap<String, ArtistFacts>, Failed> {
        self.each(
            "facts",
            kept_for::FACTS,
            mbids,
            |missing| self.sources.facts(missing),
            Answer::Facts,
            |kept| if let Answer::Facts(value) = kept { Some(Some(value)) } else { None },
            None,
        )
    }

    fn find(&self, name: &str) -> Result<Vec<DeezerArtist>, Failed> {
        self.through(
            format!("find|{}", fold_for_match(name)),
            kept_for::FIND,
            || self.sources.find(name),
            Answer::Artists,
            |kept| if let Answer::Artists(value) = kept { Some(value) } else { None },
        )
    }

    fn related(&self, id: i64) -> Result<Vec<DeezerArtist>, Failed> {
        self.through(
            format!("related|{id}"),
            kept_for::RELATED,
            || self.sources.related(id),
            Answer::Artists,
            |kept| if let Answer::Artists(value) = kept { Some(value) } else { None },
        )
    }

    fn top(&self, id: i64, limit: usize) -> Result<Vec<DeezerTrack>, Failed> {
        self.through(
            format!("top|{id}|{limit}"),
            kept_for::TOP,
            || self.sources.top(id, limit),
            Answer::Tracks,
            |kept| if let Answer::Tracks(value) = kept { Some(value) } else { None },
        )
    }

    fn radio(&self, mbid: &str, band: Band, size: RadioSize) -> Result<Vec<RadioArtist>, Failed> {
        self.through(
            format!("radio|{mbid}|{}|{}x{}", band_key(band), size.artists, size.recordings),
            kept_for::RADIO,
            || self.sources.radio(mbid, band, size),
            Answer::Radio,
            |kept| if let Answer::Radio(value) = kept { Some(value) } else { None },
        )
    }

    fn details(&self, mbids: &[String]) -> Result<HashMap<String, Recording>, Failed> {
        self.each(
            "details",
            kept_for::DETAILS,
            mbids,
            |missing| self.sources.details(missing),
            Answer::Recording,
            |kept| if let Answer::Recording(value) = kept { Some(Some(value)) } else { None },
            None,
        )
    }

    fn issued(&self, mbids: &[String]) -> Result<HashMap<String, Issued>, Failed> {
        self.each(
            "issued",
            kept_for::ISSUED,
            mbids,
            |missing| self.sources.issued(missing),
            Answer::Issued,
            |kept| if let Answer::Issued(value) = kept { Some(Some(value)) } else { None },
            None,
        )
    }

    fn tagged(&self, tags: &[String], operator: Operator, band: Band, count: usize) -> Result<Vec<TaggedRecording>, Failed> {
        self.through(
            format!("tagged|{}|{}|{}|{count}", tags.join("+"), operator.word(), band_key(band)),
            kept_for::TAGGED,
            || self.sources.tagged(tags, operator, band, count),
            Answer::Tagged,
            |kept| if let Answer::Tagged(value) = kept { Some(value) } else { None },
        )
    }
}

/// The same questions, with a door that stays closed once it has closed (closing).
///
/// ListenBrainz has said its radio is to want a login. The day it does, every question put to it
/// is a 401; and asking again on every build, for every artist, to be told so again, is traffic
/// of exactly the kind that closed it. So the first 401 or 403 is remembered for as long as the
/// app stays open ([closed]), and after it the question is answered here, with the same refusal
/// and without asking.
pub struct Closing<'a> {
    pub sources: &'a dyn Sources,
    pub closed: &'a std::sync::atomic::AtomicBool,
}

impl Closing<'_> {
    fn guard<T>(&self, ask: impl FnOnce() -> Result<T, Failed>) -> Result<T, Failed> {
        use std::sync::atomic::Ordering;
        if self.closed.load(Ordering::SeqCst) {
            return Err(Failed::refused(401, &[]));
        }
        let answer = ask();
        if let Err(failed) = &answer
            && matches!(failed.status_of(), Some(401 | 403))
        {
            self.closed.store(true, Ordering::SeqCst);
        }
        answer
    }
}

impl Sources for Closing<'_> {
    fn resolve(&self, name: &str, titles: &[String]) -> Result<Option<String>, Failed> {
        self.sources.resolve(name, titles)
    }
    fn similar(&self, mbid: &str) -> Result<Vec<Candidate>, Failed> {
        self.sources.similar(mbid)
    }
    fn popularity(&self, mbids: &[String]) -> Result<HashMap<String, f64>, Failed> {
        self.sources.popularity(mbids)
    }
    fn facts(&self, mbids: &[String]) -> Result<HashMap<String, ArtistFacts>, Failed> {
        self.sources.facts(mbids)
    }
    fn find(&self, name: &str) -> Result<Vec<DeezerArtist>, Failed> {
        self.sources.find(name)
    }
    fn related(&self, id: i64) -> Result<Vec<DeezerArtist>, Failed> {
        self.sources.related(id)
    }
    fn top(&self, id: i64, limit: usize) -> Result<Vec<DeezerTrack>, Failed> {
        self.sources.top(id, limit)
    }
    fn radio(&self, mbid: &str, band: Band, size: RadioSize) -> Result<Vec<RadioArtist>, Failed> {
        self.guard(|| self.sources.radio(mbid, band, size))
    }
    fn details(&self, mbids: &[String]) -> Result<HashMap<String, Recording>, Failed> {
        self.sources.details(mbids)
    }
    fn issued(&self, mbids: &[String]) -> Result<HashMap<String, Issued>, Failed> {
        self.sources.issued(mbids)
    }
    fn tagged(&self, tags: &[String], operator: Operator, band: Band, count: usize) -> Result<Vec<TaggedRecording>, Failed> {
        self.guard(|| self.sources.tagged(tags, operator, band, count))
    }
}

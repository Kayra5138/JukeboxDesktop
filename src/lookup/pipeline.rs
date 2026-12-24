//! A run of lookups over many songs, as the phone runs it (metadata/pipeline.ts runEnrichment):
//! what each song is, and the covers that are missing. Apple allows about twenty questions a
//! minute and MusicBrainz one a second, so a library takes a while; every result is written as it
//! arrives and songs already tried are passed over next time, which is what makes a run safe to
//! stop and start again. Nothing in it is wasted: the two services are asked side by side (one
//! half asks MusicBrainz about each song in turn, the other takes whatever is for Apple), a
//! record's cover is searched for once and not once per song, and a song with nothing left to
//! find costs nothing.
//!
//! Covers, cheapest first: the cover the rest of the record already has (`records`); the address
//! the song's own lookup came back with, fetched and not searched for; one search for the record,
//! asked about its best-described song, whose cover goes to all of it, tried with the next best
//! up to three times before the record has none (written down only for those asked about). A
//! song whose file carries its own picture takes no part in any of it. A service that cannot be
//! reached three times running is left alone for the rest of the run; with neither answering the
//! run stops and says there is no network.
//!
//! The phone's two halves are two promises on one thread; here they are two threads over one
//! state behind a lock, every question and every picture asked with the lock let go. What is
//! decided is the phone's to the letter, held to its own run on made-up answers (data/lookup.json).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use super::records::{CoverIndex, album_shown, artist_shown, by_record, held_cover, named_key, record_key, same_record_name};
use crate::covers::spread::Fill;
use crate::details::Asked;
use crate::details::genres::from_itunes_genre;
use crate::details::itunes::Match as AppleMatch;
use crate::details::musicbrainz::{Match as BrainzMatch, Release};
use crate::details::store::{Row, TagSource};
use crate::library::Track;
use crate::web::Failure;

/// Left alone this long when a service asks for a pause (RATE_LIMIT_BACKOFF_MS).
const RATE_LIMIT_BACKOFF: Duration = Duration::from_secs(60);

/// A moment between tries, so a blink of a connection is not a verdict (NETWORK_RETRY_MS).
const NETWORK_RETRY: Duration = Duration::from_secs(2);

/// Requests in a row to one service that may fail to reach it before it is given up on for the
/// run, counted for each on its own (OFFLINE_STRIKES).
const OFFLINE_STRIKES: usize = 3;

/// Songs of one record asked about before the record is taken to have no cover
/// (SEARCHES_PER_RECORD): the first is as often as not an intro.
const SEARCHES_PER_RECORD: usize = 3;

/// How far a run has got (EnrichProgress): a song is done when what it is and its cover are both
/// settled; `throttled` while one service is left alone for a minute; `offline` on the last
/// report of a run that gave up because nothing could be reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub matched: usize,
    pub covers: usize,
    pub throttled: bool,
    pub offline: bool,
}

/// The two services a run asks (Service).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Service {
    MusicBrainz,
    Apple,
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Service::MusicBrainz => "MusicBrainz",
            Service::Apple => "Apple",
        }
    }

    fn other(self) -> Service {
        match self {
            Service::MusicBrainz => Service::Apple,
            Service::Apple => Service::MusicBrainz,
        }
    }
}

/// How a run ended (EnrichResult): `offline` where nothing at all could be reached and it stopped
/// short, `unreachable` where one of the two could not be and the run went on without it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub covers_saved: usize,
    pub matched: usize,
    pub missed: usize,
    pub cancelled: bool,
    pub offline: bool,
    pub unreachable: Option<Service>,
}

/// What a run is for (RunMode): what each song is and its cover, or covers alone for songs
/// somebody chose, which looks nothing up and takes being asked as reason enough to try again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Everything,
    Covers,
}

/// Where a run reads and writes (EnrichStore with its CoverStore): passed in, so the deciding can
/// be held to the phone's on made-up answers.
pub trait Store: Send {
    fn filter_unenriched(&mut self, ids: &[String]) -> rusqlite::Result<Vec<String>>;
    fn manual_track_ids(&mut self) -> rusqlite::Result<HashSet<String>>;
    /// Answers false where the row was not written: one somebody wrote by hand meanwhile.
    fn save_metadata(&mut self, entry: &Row) -> rusqlite::Result<bool>;
    fn save_lookup_tags(&mut self, id: &str, tags: &[String], source: TagSource) -> rusqlite::Result<()>;
    fn save_credit(&mut self, credit: &str, one_artist: bool) -> rusqlite::Result<()>;
    fn read_all_metadata(&mut self) -> rusqlite::Result<HashMap<String, Row>>;
    fn read_shared_covers(&mut self) -> rusqlite::Result<HashMap<String, String>>;
    /// Puts covers on songs that have none; answers the songs that took one.
    fn fill_covers(&mut self, fills: &[Fill]) -> rusqlite::Result<Vec<String>>;
    fn mark_cover_searched(&mut self, ids: &[String]) -> rusqlite::Result<()>;
}

/// What reaches out (Catalogues, and the CoverStore's download): each blocking, each to be called
/// off when the run is.
pub trait Catalogues: Sync {
    fn musicbrainz(&self, asked: &Asked) -> Result<Option<BrainzMatch>, Failure>;
    fn itunes(&self, asked: &Asked) -> Result<Option<AppleMatch>, Failure>;
    /// Fetches a picture and answers where the app's own copy of it is, as a `file://` address.
    fn download(&self, url: &str) -> Result<String, Failure>;
    /// Waits [how_long], or less where the run is called off (the phone's pause); a test's
    /// catalogues wait not at all.
    fn pause(&self, how_long: Duration, stopped: &dyn Fn() -> bool) {
        let _ = crate::web::wait(how_long, stopped);
    }
}

/// The covers side of a run (CoverStore): left out, songs are looked up and no cover is
/// searched for, fetched or shared.
pub struct Covers<'a> {
    /// The whole library, of which the run may be covering a part: where neighbours are found.
    pub library: &'a [Track],
    /// Whether a song's file carries a picture of its own (hasOwnPicture).
    pub has_own_picture: &'a (dyn Fn(&str) -> bool + Sync),
}

/// What one of the two catalogues found, as a row is written from it (Found).
#[derive(Clone, Debug)]
struct Found {
    row: Row,
    source: TagSource,
    tags: Vec<String>,
}

fn from_musicbrainz(found: &BrainzMatch) -> Found {
    Found {
        row: Row {
            source: Some("musicbrainz".into()),
            title: Some(found.title.clone()),
            artist: Some(found.artist.clone()),
            genre: found.genres.first().cloned(),
            year: found.year,
            ..Row::default()
        },
        source: TagSource::MusicBrainz,
        tags: found.genres.clone(),
    }
}

fn from_itunes(itunes: &AppleMatch, found: Option<&Found>) -> Found {
    let tags = itunes.genre.as_deref().map(from_itunes_genre).unwrap_or_default();
    Found {
        row: Row {
            source: Some("itunes".into()),
            title: Some(itunes.title.clone()),
            artist: Some(itunes.artist.clone()),
            album: itunes.album.clone(),
            album_artist: itunes.album_artist.clone(),
            genre: tags.first().cloned(),
            // MusicBrainz dates the recording; Apple the release it sells.
            year: found.and_then(|found| found.row.year).or(itunes.year),
            artwork_url: itunes.artwork_url.clone(),
            track_number: itunes.track_number,
            disc_number: itunes.disc_number,
            latin_title: itunes.latin_title.clone(),
            latin_artist: itunes.latin_artist.clone(),
            native_title: itunes.native_title.clone(),
            native_artist: itunes.native_artist.clone(),
            ..Row::default()
        },
        source: TagSource::Itunes,
        tags,
    }
}

/// Whether a result says anything worth writing down (isUseful): a genre, or a record or a cover,
/// which nothing else supplies. What is not is a miss, which can be taken back.
fn is_useful(found: &Found) -> bool {
    !found.tags.is_empty() || found.row.album.is_some() || found.row.artwork_url.is_some()
}

fn miss(id: &str) -> Row {
    Row { track_id: id.to_string(), status: "not_found".into(), ..Row::default() }
}

/// A song the run has something to do for (Item): by its place in the run's songs.
struct Item {
    track: usize,
    release: Option<Release>,
    finished: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupState {
    Waiting,
    Answered,
    Split,
}

/// Songs waiting on a search for one cover (Group).
struct Group {
    members: Vec<usize>,
    asked: Vec<usize>,
    queued: bool,
    state: GroupState,
    answer: Option<(String, Option<String>)>,
}

/// Something for Apple, or for the host its pictures are served from (Job).
#[derive(Clone)]
enum Job {
    Details { item: usize, found: Option<Found> },
    Download { item: usize, url: String, album: Option<String> },
    Cover { key: String },
}

/// What to do about a request that failed (failed's reading of it).
enum Verdict {
    Stop,
    Network,
    Refused,
    Later,
}

/// Everything a run knows, behind one lock.
struct State<'a, S: Store> {
    tracks: &'a [Track],
    store: S,
    covers: bool,
    covers_only: bool,
    pending: HashSet<String>,
    rows: HashMap<String, Row>,
    shared: HashMap<String, String>,
    index: CoverIndex,
    groups: HashMap<String, Group>,
    reached: HashSet<String>,
    items: Vec<Item>,
    matched: usize,
    missed: usize,
    covers_saved: usize,
    done: usize,
    total: usize,
    strikes: HashMap<Service, usize>,
    answered: HashSet<Service>,
    down: Vec<Service>,
    backing_off: usize,
    own: HashSet<String>,
    looked: HashSet<String>,
    urgent: VecDeque<Job>,
    searches: VecDeque<Job>,
    lookups_over: bool,
    fault: Option<rusqlite::Error>,
    on_progress: &'a (dyn Fn(&Progress) + Sync),
}

impl<S: Store> State<'_, S> {
    fn now() -> i64 {
        crate::details::now_ms()
    }

    /// A store's failure stops the run; it is passed on once both halves have stopped.
    fn kept<T: Default>(&mut self, result: rusqlite::Result<T>) -> T {
        result.unwrap_or_else(|error| {
            self.fault.get_or_insert(error);
            T::default()
        })
    }

    fn emit(&self) {
        (self.on_progress)(&Progress {
            done: self.done,
            total: self.total,
            matched: self.matched,
            covers: self.covers_saved,
            throttled: self.backing_off > 0,
            offline: false,
        });
    }

    fn reached_service(&mut self, service: Service) {
        self.strikes.insert(service, 0);
        self.answered.insert(service);
    }

    fn id(&self, track: usize) -> &str {
        &self.tracks[track].id
    }

    /// Whether a song has a cover or is to have none: one of the app's own, or one somebody
    /// took off by hand (settled).
    fn settled(&self, id: &str, row: Option<&Row>) -> bool {
        held_cover(row, self.shared.get(id).map(String::as_str)).is_some() || row.is_some_and(|row| row.cover_removed_at.is_some())
    }

    /// A song's row as this run treats it: a run for covers alone takes one with no row as one
    /// nobody could name (known).
    fn known(&self, id: &str) -> Option<Row> {
        self.rows.get(id).cloned().or_else(|| self.covers_only.then(|| miss(id)))
    }

    fn finish(&mut self, item: usize) {
        if self.items[item].finished {
            return;
        }
        self.items[item].finished = true;
        self.done += 1;
        self.emit();
    }

    /// Leaves a job undone and unwritten, so the next run tries it again (abandon).
    fn abandon(&mut self, job: &Job) {
        match job {
            Job::Details { item, .. } | Job::Download { item, .. } => self.finish(*item),
            Job::Cover { key } => {
                let Some(group) = self.groups.get_mut(key) else { return };
                group.queued = false;
                let members = group.members.clone();
                for member in members {
                    self.finish(member);
                }
            }
        }
    }

    fn post(&mut self, job: Job, first: bool, wake: &Condvar) {
        if self.down.contains(&Service::Apple) {
            return self.abandon(&job);
        }
        match job {
            Job::Cover { .. } => self.searches.push_back(job),
            _ if first => self.urgent.push_front(job),
            _ => self.urgent.push_back(job),
        }
        wake.notify_all();
    }

    /// The songs of a record known only by name that may wear its cover (fitting).
    fn fitting(&self, members: &[usize], key: &str) -> Vec<usize> {
        members
            .iter()
            .map(|member| self.items[*member].track)
            .filter(|track| {
                let row = self.rows.get(self.id(*track));
                self.index.fits(key, Some(artist_shown(&self.tracks[*track], row).as_deref()))
            })
            .collect()
    }

    /// Puts one cover on these songs and tells whoever was waiting for it (give).
    fn give(&mut self, to: &[usize], uri: &str, album: Option<&str>) {
        if !self.covers || to.is_empty() {
            return;
        }
        let fill = Fill { track_ids: to.iter().map(|track| self.id(*track).to_string()).collect(), uri: uri.to_string(), album: album.map(String::from) };
        let filled: HashSet<String> = {
            let result = self.store.fill_covers(&[fill]);
            self.kept(result).into_iter().collect()
        };
        let mut records: Vec<String> = Vec::new();
        for &track in to {
            let id = self.id(track).to_string();
            if !filled.contains(&id) {
                continue;
            }
            let mut next = self.rows.get(&id).cloned();
            match self.rows.get(&id) {
                Some(row) if !row.not_found() => {
                    let changed = Row {
                        artwork_url: Some(uri.to_string()),
                        album: if row.manual() { row.album.clone() } else { row.album.clone().or_else(|| album.map(String::from)) },
                        ..row.clone()
                    };
                    self.rows.insert(id.clone(), changed.clone());
                    next = Some(changed);
                }
                _ => {
                    self.shared.insert(id.clone(), uri.to_string());
                }
            }
            self.covers_saved += 1;
            let Some(key) = record_key(&self.tracks[track], next.as_ref()) else { continue };
            self.index.add(&key, uri);
            if !records.contains(&key) {
                records.push(key);
            }
        }

        for key in records {
            // The rest of the record may be queued for a search this has made unnecessary.
            let waiting = self.groups.get(&format!("album:{key}")).filter(|group| group.state == GroupState::Waiting).map(|g| g.members.clone());
            if let Some(members) = waiting {
                if let Some(group) = self.groups.get_mut(&format!("album:{key}")) {
                    group.state = GroupState::Answered;
                    group.answer = Some((uri.to_string(), None));
                }
                let fitting = self.fitting(&members, &key);
                self.give(&fitting, uri, None);
                for member in members {
                    self.finish(member);
                }
            }
            // And the songs of the record this run is through with, once per record.
            if !self.reached.insert(key.clone()) {
                continue;
            }
            let others: Vec<usize> = (0..self.tracks.len())
                .filter(|&other| {
                    let id = self.id(other);
                    let Some(held) = self.known(id) else { return false };
                    !self.settled(id, Some(&held))
                        && self.looked.contains(id)
                        && !self.own.contains(id)
                        && record_key(&self.tracks[other], Some(&held)).as_deref() == Some(key.as_str())
                        && self.index.fits(&key, Some(artist_shown(&self.tracks[other], Some(&held)).as_deref()))
                })
                .collect();
            self.give(&others, uri, None);
        }
    }

    fn searched(&mut self, items: &[usize]) {
        let ids: Vec<String> = items.iter().map(|item| self.id(self.items[*item].track).to_string()).collect();
        let result = self.store.mark_cover_searched(&ids);
        self.kept(result);
        let now = Self::now();
        for id in ids {
            if let Some(row) = self.rows.get_mut(&id) {
                row.cover_searched_at = Some(now);
            }
        }
    }

    fn join(&mut self, item: usize, key: String, wake: &Condvar) {
        let track = self.items[item].track;
        match self.groups.get(&key).map(|group| group.state) {
            None => {
                self.groups.insert(
                    key.clone(),
                    Group { members: vec![item], asked: Vec::new(), queued: true, state: GroupState::Waiting, answer: None },
                );
                self.post(Job::Cover { key }, false, wake);
            }
            Some(GroupState::Waiting) => {
                let Some(group) = self.groups.get_mut(&key) else { return };
                group.members.push(item);
                // The songs before this one were tried and not recognised: another chance.
                if !group.queued {
                    group.queued = true;
                    self.post(Job::Cover { key }, false, wake);
                }
            }
            Some(GroupState::Split) => {
                let own = format!("track:{}", self.id(track));
                self.join(item, own, wake);
            }
            Some(GroupState::Answered) => {
                // Asked and answered earlier in this run: a cover is this song's too. "There is
                // none" is not written down for it: it was not itself asked about.
                if let Some((uri, album)) = self.groups.get(&key).and_then(|group| group.answer.clone()) {
                    self.give(&[track], &uri, album.as_deref());
                }
                self.finish(item);
            }
        }
    }

    /// A song whose details are settled: find it a cover, or see that it needs none (wantCover).
    fn want_cover(&mut self, item: usize, wake: &Condvar) {
        let track = self.items[item].track;
        let id = self.id(track).to_string();
        let Some(row) = self.known(&id).filter(|_| self.covers) else { return self.finish(item) };
        if self.settled(&id, Some(&row)) || self.own.contains(&id) {
            return self.finish(item);
        }
        let key = record_key(&self.tracks[track], Some(&row));
        let sibling = key.as_deref().and_then(|key| self.index.pick(key, Some(artist_shown(&self.tracks[track], Some(&row)).as_deref())));
        if let Some(sibling) = sibling {
            self.give(&[track], &sibling, None);
            return self.finish(item);
        }
        // Nobody could say what this is: unless covers were asked for, nothing to search with.
        if row.not_found() && !self.covers_only {
            return self.finish(item);
        }
        // Its own lookup came with a picture: first in line.
        if let Some(url) = row.artwork_url.clone().filter(|url| !url.is_empty()) {
            return self.post(Job::Download { item, url, album: row.album.clone() }, true, wake);
        }
        if row.cover_searched_at.is_some() && !self.covers_only {
            return self.finish(item);
        }
        let group = match (key, &self.items[item].release) {
            (Some(key), _) => format!("album:{key}"),
            (None, Some(release)) => format!("release:{}", release.group_id),
            (None, None) => format!("track:{id}"),
        };
        self.join(item, group, wake);
    }

    /// The one of [members] a catalogue is likeliest to recognise (bestDescribed).
    fn best_described(&self, members: &[usize]) -> usize {
        let score = |item: usize| {
            let track = &self.tracks[self.items[item].track];
            let row = self.rows.get(&track.id);
            let named = track.artist.clone().or_else(|| row.and_then(|row| row.artist.clone())).is_some_and(|a| !a.is_empty());
            (if named { 2 } else { 0 }) + usize::from(row.is_some_and(|row| row.status == "matched"))
        };
        let mut best = members[0];
        for &member in &members[1..] {
            if score(member) > score(best) {
                best = member;
            }
        }
        best
    }

    /// Writes down what was found for a song, or that nothing was (settle).
    fn settle(&mut self, item: usize, found: Option<Found>, wake: &Condvar) {
        let id = self.id(self.items[item].track).to_string();
        match found.filter(is_useful) {
            Some(found) => {
                let entry = Row { track_id: id.clone(), status: "matched".into(), ..found.row };
                self.matched += 1;
                let result = self.store.save_metadata(&entry);
                if self.kept(result) {
                    let result = self.store.save_lookup_tags(&id, &found.tags, found.source);
                    self.kept(result);
                    self.rows.insert(id, entry);
                }
            }
            None => {
                self.missed += 1;
                let result = self.store.save_metadata(&miss(&id));
                if self.kept(result) {
                    self.rows.insert(id.clone(), miss(&id));
                }
            }
        }
        self.want_cover(item, wake);
    }

    /// A song already looked up with something left to do for it (coverless).
    fn coverless(&self, id: &str) -> Option<Row> {
        self.known(id).filter(|row| self.covers && !self.settled(id, Some(row)))
    }

    fn searchable(&self, row: &Row) -> bool {
        self.covers_only || (!row.not_found() && (row.artwork_url.is_some() || row.cover_searched_at.is_none()))
    }

    /// How a run that was not stopped by hand fell short, if it did (shortfall).
    fn outcome(&self, cancelled: bool) -> Outcome {
        let mut outcome = Outcome { covers_saved: self.covers_saved, matched: self.matched, missed: self.missed, cancelled, ..Outcome::default() };
        if cancelled {
            return outcome;
        }
        if let Some(&only) = self.down.first() {
            if self.down.len() == 2 || !self.answered.contains(&only.other()) {
                outcome.offline = true;
            } else {
                outcome.unreachable = Some(only);
            }
        }
        outcome
    }
}

/// One run, its state and how it is stopped.
struct Run<'a, S: Store> {
    state: Mutex<State<'a, S>>,
    wake: Condvar,
    halt: AtomicBool,
    stop: &'a (dyn Fn() -> bool + Sync),
    catalogues: &'a dyn Catalogues,
}

impl<'a, S: Store> Run<'a, S> {
    fn lock(&self) -> MutexGuard<'_, State<'a, S>> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether the run is to stop: called off by whoever began it, or by one of its halves.
    fn halted(&self) -> bool {
        self.halt.load(Ordering::SeqCst) || (self.stop)()
    }

    fn pause(&self, how_long: Duration) {
        self.catalogues.pause(how_long, &|| self.halted());
    }

    /// Reads a failure as the phone reads it (failed), [abandoned] for one to try next time and
    /// [refused] for one that is an answer; answers whether that half is to carry on.
    fn failed(
        &self,
        service: Service,
        failure: Failure,
        abandoned: impl FnOnce(&mut State<'a, S>),
        refused: impl FnOnce(&mut State<'a, S>),
    ) -> bool {
        let verdict = match failure {
            _ if self.halted() => Verdict::Stop,
            Failure::Stopped => Verdict::Stop,
            Failure::Unreachable => Verdict::Network,
            Failure::Refused(status) => {
                // Apple's limit is a 403, raised as a throttle; anyone's 429 is one.
                let throttle = status == 429 || (service == Service::Apple && status == 403);
                if !throttle && (400..500).contains(&status) { Verdict::Refused } else { Verdict::Later }
            }
            // An answer that would not be read: reached, with nothing usable to say.
            Failure::Unreadable => Verdict::Refused,
        };
        match verdict {
            Verdict::Stop => false,
            Verdict::Network => {
                {
                    let mut state = self.lock();
                    abandoned(&mut state);
                    let strikes = state.strikes.entry(service).or_default();
                    *strikes += 1;
                    if *strikes >= OFFLINE_STRIKES {
                        state.down.push(service);
                        return false;
                    }
                }
                self.pause(NETWORK_RETRY);
                !self.halted()
            }
            Verdict::Refused => {
                let mut state = self.lock();
                state.reached_service(service);
                refused(&mut state);
                true
            }
            Verdict::Later => {
                {
                    let mut state = self.lock();
                    state.reached_service(service);
                    abandoned(&mut state);
                    state.backing_off += 1;
                    state.emit();
                }
                self.pause(RATE_LIMIT_BACKOFF);
                let mut state = self.lock();
                state.backing_off -= 1;
                state.emit();
                !self.halted()
            }
        }
    }

    /// Asks once whether a song's file carries a picture (askAboutPicture).
    fn ask_about_picture(&self, id: &str, covers: Option<&Covers>) {
        if !self.lock().looked.insert(id.to_string()) {
            return;
        }
        let has = covers.is_some_and(|covers| (covers.has_own_picture)(id));
        if has {
            self.lock().own.insert(id.to_string());
        }
    }

    fn asked(track: &Track) -> Asked {
        Asked { title: track.title.clone(), artist: track.artist.clone(), album: track.album.clone(), duration_sec: track.duration_sec }
    }

    /// The half that asks MusicBrainz about each song in turn (lookups).
    fn lookups(&self, queue: &[usize], covers: Option<&Covers>) {
        for &item in queue {
            if self.halted() {
                break;
            }
            let (track, pending) = {
                let state = self.lock();
                let track = &state.tracks[state.items[item].track];
                (track.clone(), state.pending.contains(&track.id))
            };
            if !pending {
                continue;
            }
            self.ask_about_picture(&track.id, covers);
            match self.catalogues.musicbrainz(&Self::asked(&track)) {
                Ok(found) => {
                    let mut state = self.lock();
                    state.reached_service(Service::MusicBrainz);
                    if self.halted() {
                        break;
                    }
                    if let Some(found) = &found {
                        if let Some(one) = found.one_artist {
                            let result = state.store.save_credit(&found.artist, one);
                            state.kept(result);
                        }
                    }
                    state.items[item].release = found.as_ref().and_then(|found| found.release.clone());
                    let found = found.as_ref().map(from_musicbrainz);
                    match found {
                        Some(found) if !found.tags.is_empty() => state.settle(item, Some(found), &self.wake),
                        found => state.post(Job::Details { item, found }, false, &self.wake),
                    }
                    if state.fault.is_some() {
                        self.halt.store(true, Ordering::SeqCst);
                    }
                }
                Err(failure) => {
                    let carry_on = self.failed(
                        Service::MusicBrainz,
                        failure,
                        |state| state.finish(item),
                        |state| state.settle(item, None, &self.wake),
                    );
                    if !carry_on {
                        break;
                    }
                }
            }
        }
        let mut state = self.lock();
        state.lookups_over = true;
        self.wake.notify_all();
    }

    fn next_job(&self) -> Option<Job> {
        let mut state = self.lock();
        loop {
            if self.halted() {
                return None;
            }
            if let Some(job) = state.urgent.pop_front().or_else(|| state.searches.pop_front()) {
                return Some(job);
            }
            if state.lookups_over {
                return None;
            }
            // Woken by a job posted, or now and then to see whether the run was called off.
            state = self.wake.wait_timeout(state, Duration::from_millis(200)).map(|(s, _)| s).unwrap_or_else(|p| p.into_inner().0);
        }
    }

    /// The half that takes whatever is for Apple (apple).
    fn apple(&self) {
        while let Some(job) = self.next_job() {
            let failure = match &job {
                Job::Details { item, found } => {
                    let track = {
                        let state = self.lock();
                        state.tracks[state.items[*item].track].clone()
                    };
                    match self.catalogues.itunes(&Self::asked(&track)) {
                        Ok(itunes) => {
                            let mut state = self.lock();
                            state.reached_service(Service::Apple);
                            if self.halted() {
                                break;
                            }
                            let found = match itunes {
                                Some(itunes) => Some(from_itunes(&itunes, found.as_ref())),
                                None => found.clone(),
                            };
                            state.settle(*item, found, &self.wake);
                            None
                        }
                        Err(failure) => Some(failure),
                    }
                }
                Job::Download { item, url, album } => {
                    let wanted = {
                        let state = self.lock();
                        let id = state.id(state.items[*item].track);
                        !state.settled(id, state.rows.get(id))
                    };
                    if wanted {
                        match self.catalogues.download(url) {
                            Ok(uri) => {
                                let mut state = self.lock();
                                if self.halted() {
                                    break;
                                }
                                let track = state.items[*item].track;
                                state.give(&[track], &uri, album.as_deref());
                            }
                            // A picture comes from another host than the searches: its failing
                            // says nothing about Apple, and is left for the next run.
                            Err(_) if self.halted() => break,
                            Err(_) => {
                                self.lock().abandon(&job);
                                continue;
                            }
                        }
                    }
                    self.lock().finish(*item);
                    None
                }
                Job::Cover { key } => self.search(key).err(),
            };
            if self.lock().fault.is_some() {
                self.halt.store(true, Ordering::SeqCst);
                break;
            }
            let Some(failure) = failure else { continue };
            let details = match &job {
                Job::Details { item, .. } => Some(*item),
                _ => None,
            };
            let carry_on = self.failed(
                Service::Apple,
                failure,
                |state| state.abandon(&job),
                |state| match details {
                    Some(item) => state.settle(item, None, &self.wake),
                    None => state.abandon(&job),
                },
            );
            if carry_on {
                continue;
            }
            let mut state = self.lock();
            if state.down.contains(&Service::Apple) {
                // Given up on: what was waiting for it is passed over.
                let mut waiting: Vec<Job> = state.urgent.drain(..).collect();
                waiting.extend(state.searches.drain(..));
                for job in waiting {
                    state.abandon(&job);
                }
            }
            break;
        }
    }

    /// One search for a record's cover, asked about its best-described song not yet tried
    /// (search).
    fn search(&self, key: &str) -> Result<(), Failure> {
        let (about, asked, release) = {
            let mut state = self.lock();
            if !state.covers {
                return Ok(());
            }
            let Some(group) = state.groups.get(key).filter(|group| group.state == GroupState::Waiting) else { return Ok(()) };
            let untried: Vec<usize> =
                group.members.iter().copied().filter(|m| !state.items[*m].finished && !group.asked.contains(m)).collect();
            if untried.is_empty() {
                if let Some(group) = state.groups.get_mut(key) {
                    group.queued = false;
                }
                return Ok(());
            }
            let about = state.best_described(&untried);
            let track = &state.tracks[state.items[about].track];
            let row = state.rows.get(&track.id);
            let asked = Asked {
                title: row.and_then(|row| row.title.clone()).unwrap_or_else(|| track.title.clone()),
                artist: row.and_then(|row| row.artist.clone()).or_else(|| track.artist.clone()),
                album: album_shown(track, row),
                duration_sec: track.duration_sec,
            };
            (about, asked, state.items[about].release.clone())
        };
        let found = self.catalogues.itunes(&asked)?;
        let picked = {
            let mut state = self.lock();
            state.reached_service(Service::Apple);
            if self.halted() {
                return Ok(());
            }
            let Some(artwork) = found.as_ref().and_then(|found| found.artwork_url.clone()) else {
                // Written down for the song that was asked about and for no other.
                let Some(group) = state.groups.get_mut(key) else { return Ok(()) };
                group.asked.push(about);
                group.queued = false;
                state.searched(&[about]);
                state.finish(about);
                let group = state.groups.get(key).expect("the group searched for");
                let (asked, members) = (group.asked.clone(), group.members.clone());
                let untried = members.iter().any(|m| !state.items[*m].finished && !asked.contains(m));
                if asked.len() >= SEARCHES_PER_RECORD {
                    if let Some(group) = state.groups.get_mut(key) {
                        group.state = GroupState::Answered;
                    }
                    for member in members {
                        state.finish(member);
                    }
                } else if untried {
                    // At the back of the line, behind the records not yet tried once.
                    if let Some(group) = state.groups.get_mut(key) {
                        group.queued = true;
                    }
                    state.post(Job::Cover { key: key.to_string() }, false, &self.wake);
                }
                return Ok(());
            };
            let named = key.starts_with("album:");
            // Only now is it known which record a song that named none is on.
            let known = found.as_ref().and_then(|found| found.album.as_deref()).and_then(named_key);
            let held = if named { None } else { known.and_then(|known| state.index.pick(&known, None)) };
            (artwork, held)
        };
        let uri = match picked.1 {
            Some(held) => held,
            // A picture that would not come is not Apple refusing: read as an answer it could
            // not give, as the phone's own download failing is.
            None => self.catalogues.download(&picked.0).map_err(|failure| if failure == Failure::Stopped { failure } else { Failure::Unreadable })?,
        };
        let mut state = self.lock();
        if self.halted() {
            return Ok(());
        }
        let album = found.as_ref().and_then(|found| found.album.clone());
        let named = key.starts_with("album:");
        let members = state.groups.get(key).map(|group| group.members.clone()).unwrap_or_default();
        if named || same_record_name(album.as_deref(), release.as_ref().and_then(|r| r.title.as_deref())) {
            if let Some(group) = state.groups.get_mut(key) {
                group.state = GroupState::Answered;
                group.answer = Some((uri.clone(), album.clone()));
            }
            let to = if named { state.fitting(&members, &key["album:".len()..]) } else { members.iter().map(|m| state.items[*m].track).collect() };
            state.give(&to, &uri, album.as_deref());
            for member in members {
                state.finish(member);
            }
            return Ok(());
        }
        // Apple answered with another record, the single most often: the cover is one song's.
        if let Some(group) = state.groups.get_mut(key) {
            group.state = GroupState::Split;
        }
        let track = state.items[about].track;
        state.give(&[track], &uri, album.as_deref());
        state.finish(about);
        for other in members {
            if other != about && !state.items[other].finished {
                let own = format!("track:{}", state.id(state.items[other].track));
                state.join(other, own, &self.wake);
            }
        }
        Ok(())
    }
}

/// Looks [tracks] up as the phone's runEnrichment does, [covers] where covers are dealt in, and
/// answers how it ended; never fails for anything a service does, only for the store failing.
pub fn run<S: Store>(
    tracks: &[Track],
    on_progress: &(dyn Fn(&Progress) + Sync),
    stop: &(dyn Fn() -> bool + Sync),
    mut store: S,
    catalogues: &dyn Catalogues,
    covers: Option<Covers>,
    mode: Mode,
) -> rusqlite::Result<Outcome> {
    let covers_only = mode == Mode::Covers;
    // Hand-written entries are left out even when chosen: an edit is an answer.
    let mut pending = HashSet::new();
    if !covers_only {
        let edited = store.manual_track_ids()?;
        let ids: Vec<String> = tracks.iter().map(|track| track.id.clone()).collect();
        pending.extend(store.filter_unenriched(&ids)?.into_iter().filter(|id| !edited.contains(id)));
    }
    let rows = if covers.is_some() { store.read_all_metadata()? } else { HashMap::new() };
    let shared = if covers.is_some() { store.read_shared_covers()? } else { HashMap::new() };
    let index = CoverIndex::of(covers.as_ref().map_or(&[][..], |covers| covers.library), &rows, &shared);
    let state = State {
        tracks,
        store,
        covers: covers.is_some(),
        covers_only,
        pending,
        rows,
        shared,
        index,
        groups: HashMap::new(),
        reached: HashSet::new(),
        items: Vec::new(),
        matched: 0,
        missed: 0,
        covers_saved: 0,
        done: 0,
        total: 0,
        strikes: HashMap::new(),
        answered: HashSet::new(),
        down: Vec::new(),
        backing_off: 0,
        own: HashSet::new(),
        looked: HashSet::new(),
        urgent: VecDeque::new(),
        searches: VecDeque::new(),
        lookups_over: false,
        fault: None,
        on_progress,
    };
    let run = Run { state: Mutex::new(state), wake: Condvar::new(), halt: AtomicBool::new(false), stop, catalogues };
    if stop() {
        return Ok(run.lock().outcome(true));
    }

    // The files are looked into first, and only those something could be done for.
    let asked: Vec<String> = {
        let state = run.lock();
        tracks
            .iter()
            .filter(|track| !state.pending.contains(&track.id))
            .filter(|track| {
                state.coverless(&track.id).is_some_and(|row| record_key(track, Some(&row)).is_some() || state.searchable(&row))
            })
            .map(|track| track.id.clone())
            .collect()
    };
    if let Some(covers) = &covers {
        use rayon::prelude::*;
        let has: Vec<(String, bool)> = asked.par_iter().map(|id| (id.clone(), (covers.has_own_picture)(id))).collect();
        let mut state = run.lock();
        for (id, has) in has {
            state.looked.insert(id.clone());
            if has {
                state.own.insert(id);
            }
        }
    }
    if stop() {
        return Ok(run.lock().outcome(true));
    }

    let queue: Vec<usize> = {
        let mut state = run.lock();
        let mut items = Vec::new();
        // Covers that can be had without asking anybody, one entry per cover, in the order met.
        let mut at_once: Vec<(String, Vec<usize>)> = Vec::new();
        for (at, track) in tracks.iter().enumerate() {
            if state.pending.contains(&track.id) {
                items.push(at);
                continue;
            }
            let Some(row) = state.coverless(&track.id) else { continue };
            if state.own.contains(&track.id) {
                continue;
            }
            let key = record_key(track, Some(&row));
            let sibling = key.as_deref().and_then(|key| state.index.pick(key, Some(artist_shown(track, Some(&row)).as_deref())));
            if let Some(sibling) = sibling {
                match at_once.iter_mut().find(|(uri, _)| *uri == sibling) {
                    Some((_, takers)) => takers.push(at),
                    None => at_once.push((sibling, vec![at])),
                }
                continue;
            }
            // What is left costs a request: only a song identified and not searched for already.
            if state.searchable(&row) {
                items.push(at);
            }
        }
        for (uri, takers) in at_once {
            state.give(&takers, &uri, None);
        }
        let ordered = by_record(items, |at| record_key(&tracks[*at], state.rows.get(&tracks[*at].id)));
        let queue: Vec<usize> = ordered
            .into_iter()
            .map(|track| {
                state.items.push(Item { track, release: None, finished: false });
                state.items.len() - 1
            })
            .collect();
        state.total = queue.len();
        state.emit();
        // Songs already looked up have only a cover left to find, and go straight to Apple's side.
        for &item in &queue {
            let id = tracks[state.items[item].track].id.clone();
            if !state.pending.contains(&id) {
                state.want_cover(item, &run.wake);
            }
        }
        queue
    };

    std::thread::scope(|scope| {
        scope.spawn(|| run.lookups(&queue, covers.as_ref()));
        run.apple();
    });

    let mut state = run.lock();
    if let Some(error) = state.fault.take() {
        return Err(error);
    }
    if stop() {
        return Ok(state.outcome(true));
    }
    let ended = state.outcome(false);
    let mut last = Progress { done: state.done, total: state.total, matched: state.matched, covers: state.covers_saved, ..Progress::default() };
    if ended.offline {
        last.offline = true;
    } else if ended.unreachable.is_none() {
        last.done = state.total;
    }
    on_progress(&last);
    Ok(ended)
}

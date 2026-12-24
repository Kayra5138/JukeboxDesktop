//! Discover's list, and everything that happens to it, with nothing done (the phone's
//! discover/core.ts, rule for rule).
//!
//! This file is the whole of what Discover decides: which songs are on the list and in what
//! order, what each of them is doing, what a tap means, when a new list takes the old one's
//! place, which songs are fetched ahead. It decides and does nothing. Every function here is
//! handed what is so and what has just happened, and answers what is so now and what is to be
//! done about it — ask the queue for a song, start the player, write down that a song is not
//! wanted. The doing is the engine's.
//!
//! It is written this way because of what it replaced on the phone: one file in which the
//! deciding was done between calls to the phone, the database and the player, so that none of
//! it could be run without all three. What went wrong there went wrong in the deciding — a tap
//! that froze every row, a list that shuffled under the finger, a song that failed and was
//! never tried again — and those are the things a test can hold to here, with a clock moved by
//! hand.
//!
//! NOTHING IS CHANGED IN PLACE, on the phone: a song on the list is an object that is never
//! written to, so that a row is drawn again only when its own song changed and the list is
//! written down only when it is a different list. Here a state is a value, handed in and handed
//! back: `reduce` takes the state as it was and answers with another, and the two are compared
//! by what they hold (`unwritten`, the view's cache). The pool, which is several hundred songs,
//! and the songs put away are shared (`Arc`) and are made anew exactly where the phone makes a
//! new object of them, so that "the pool is the one it was" is the phone's question and costs
//! nothing to ask.
//!
//! What is true of a song is kept in two places, for that reason. An `Item` holds what lasts:
//! the song, the job it was given, its file once it has one, why it failed. That is written
//! down, as the phone's own JSON, so that a list written by the phone reads here and back, and
//! changes a handful of times in a song's life. `Live` holds what is true this second —
//! waiting, being looked for, so many percent fetched — which is read off the queue of
//! downloads, changes every second while a download runs, and is not written down anywhere: the
//! queue is where it is kept.
//!
//! Download jobs are the queue's JSON objects (`serde_json::Value`), as in `crate::youtube`. A
//! Discover song's file is a [`Track`] of this file's own, in the phone's shape of a track
//! (its `LibraryTrack`): the library's `Track` is a file under the music folder, and Discover's
//! files are the queue's (`discover:<job>`), handed over by whatever fetched them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use super::js::{present, write_maybe_number};
use super::policy::{DAY, DiscoverSettings, NO_MATCH_CODE, Selection, WAITING_WIFI, previews_on, select_songs};
pub use super::song::Song;
use super::verify::found_another;

/// The key a song is known by, its credit and its title folded (the phone's songKey of a song).
pub fn song_key(song: &Song) -> String {
    super::policy::song_key(&song.title, Some(&song.artist))
}

/// A Discover song's file as the player takes it: the phone's track (`LibraryTrack`), its id
/// `discover:<job>`. Each field is kept as it came — there, null, or not there at all, a track
/// from an older build not having all of them — and whatever else a track carries travels with
/// it untouched, so that a list written by the phone is written back the same.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub artist: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub album: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub artwork_uri: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "write_maybe_number")]
    pub duration_sec: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub track_number: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub filename: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub folder: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub added_at: Option<Option<i64>>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Track {
    /// A file fetched for Discover, every field of the phone's track said.
    #[allow(clippy::too_many_arguments)]
    #[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
    pub fn of(
        id: String,
        uri: String,
        title: String,
        artist: Option<String>,
        album: Option<String>,
        artwork_uri: Option<String>,
        duration_sec: f64,
        filename: Option<String>,
        folder: Option<String>,
        added_at: Option<i64>,
    ) -> Track {
        Track {
            id,
            uri: Some(uri),
            title: Some(title),
            artist: Some(artist),
            album: Some(album),
            artwork_uri: Some(artwork_uri),
            duration_sec: Some(duration_sec),
            track_number: Some(None),
            filename: Some(filename),
            folder: Some(folder),
            added_at: Some(added_at),
            rest: Map::new(),
        }
    }

    /// Its picture, where it has one.
    pub fn artwork(&self) -> Option<&str> {
        self.artwork_uri.as_ref().and_then(|uri| uri.as_deref())
    }

    /// How long it runs, in seconds; nought where it does not say.
    #[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
    pub fn duration(&self) -> f64 {
        self.duration_sec.unwrap_or(0.)
    }
}

/// Why a song has no file, as a name for it and never as a sentence.
///
/// The codes are the phone's (`Failure.kt`, `crate::youtube::failure`) where the queue said
/// it, and the ones below where Discover did. `detail` is only ever the extractor's own last
/// line, for the one failure that has no name; it is English because the extractor is. The
/// words somebody reads are made from the code when they are read, in the language of that
/// moment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemFailure {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub detail: Option<Option<String>>,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
}

/// Somebody stopped its download from the queue's own screen. Said on the row, and not tried again behind their back.
pub const STOPPED: &str = "ERR_DISCOVER_STOPPED";
/// The file a finished job pointed at is not there.
pub const FILE_MISSING: &str = "ERR_DISCOVER_FILE_MISSING";
/// The phone's half of a build that cannot be asked for a song by name. Never so here; kept, as a list may say it.
pub const NEEDS_BUILD: &str = "ERR_DISCOVER_NEEDS_BUILD";
/// The song was in but could not be put in the library.
pub const KEEP_FAILED: &str = "ERR_DISCOVER_KEEP_FAILED";
/// The queue's name for anything it has no name for.
pub const UNSORTED: &str = "ERR_DOWNLOAD_FAILED";
/// The video chosen for it is not one that can be fetched as a song: a live stream, or hours long.
pub const NOT_A_SONG: &str = "ERR_YOUTUBE_NOT_A_SONG";

/// Failures that will be the same however often the song is asked for again, and one that is
/// not to be mended behind anybody's back: a download somebody stopped is theirs to start again.
const LASTING: &[&str] = &[
    NO_MATCH_CODE,
    NEEDS_BUILD,
    STOPPED,
    NOT_A_SONG,
    "ERR_YOUTUBE_UNAVAILABLE",
    "ERR_YOUTUBE_LIVE",
    "ERR_YOUTUBE_TOO_LONG",
    "ERR_YOUTUBE_INVALID_VIDEO",
    "ERR_YOUTUBE_OUTDATED",
    "ERR_YOUTUBE_ENGINE",
];

fn lasting(code: &str) -> bool {
    LASTING.contains(&code)
}

/// What looking for a song's video ahead has come to: see `find_ahead`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ahead {
    Seeking,
    Found,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// One row of the list: a song, and what lasts of what happened to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// The recording's id in the catalogue. What a row is known by for as long as it is on the list.
    pub id: String,
    pub song: Song,
    pub added_at: i64,
    /// The download it was last given, and when: see `GRACE_MS`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_at: Option<i64>,
    /// Its file, as the player takes it. Having one is what ready means.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<Track>,
    /// Somebody tapped it. Its download is theirs and not Discover's own.
    #[serde(default, skip_serializing_if = "is_false")]
    pub asked: bool,
    /// To be put in the library as soon as its file is in.
    #[serde(default, skip_serializing_if = "is_false")]
    pub keep: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<ItemFailure>,
    /// When the songs kept ready last tried it again after it failed. Once a day, no more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retried_at: Option<i64>,
    /// When it was first what the player was playing. A song that was heard stays away longer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard_at: Option<i64>,
    /// No recording of it could be found: the row says so until then, and then goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gone_at: Option<i64>,
    /// Its video is being looked for ahead of anybody wanting it, or has been found and is held:
    /// see `find_ahead`. Nothing is shown for either. The song has a job, and the job is doing
    /// nothing that a download does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<Ahead>,
    /// When looking for it ahead last came to nothing for a reason that may pass. Not tried again that day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sought_at: Option<i64>,
    /// It is known to be fetchable — its video has been found, or its file is here — and so it
    /// is on the screen: see WHAT IS SHOWN, by `reveal`. Once so, always so, for as long as it
    /// is on the list. A song without this is in the list and in nobody's sight.
    #[serde(default, skip_serializing_if = "is_false")]
    pub seen: bool,
    /// On the list only because the player's similar songs asked for it: it was in the pool and
    /// near what was playing. It is found and shown like any other, and is the first to give its
    /// place up once heard: see `call`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub called: bool,
    /// Whatever else a row was written with, kept as it was found.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Waiting,
    Finding,
    Fetching,
}

/// What a waiting song is waiting for: to be asked of the queue at all, to be looked for, to be fetched, to be tried again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitingFor {
    Queue,
    Find,
    Download,
    Retry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Preparing,
    Downloading,
    Converting,
    Saving,
}

impl Stage {
    fn of(status: &str) -> Option<Stage> {
        Some(match status {
            "preparing" => Stage::Preparing,
            "downloading" => Stage::Downloading,
            "converting" => Stage::Converting,
            "saving" => Stage::Saving,
            _ => return None,
        })
    }
}

/// What is true of a song this second, read off the queue and written down nowhere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub phase: Phase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_for: Option<WaitingFor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<Stage>,
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "write_maybe_number")]
    pub progress: Option<f64>,
    /// Asked of the queue, which has not yet answered with a job. What the queue says of the
    /// song meanwhile is about an older one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<bool>,
}

impl Live {
    fn waiting(waiting_for: WaitingFor) -> Live {
        Live { phase: Phase::Waiting, waiting_for: Some(waiting_for), stage: None, progress: None, pending: None }
    }

    fn bare(phase: Phase) -> Live {
        Live { phase, waiting_for: None, stage: None, progress: None, pending: None }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Staged {
    pub items: Vec<Item>,
    pub since: i64,
}

/// Why there is no list, or not a whole one: something that is so until it stops being so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProblemCode {
    /// There is no connection.
    Offline,
    /// There is a connection, and the services the songs come from did not answer.
    Unreachable,
    /// They answered, and what they said was "not so fast".
    SlowDown,
    /// They answered everything, and none of it was a song to recommend.
    Nothing,
    NoLibrary,
    NoTaste,
    Exhausted,
    TimedOut,
    /// Asked by hand again too soon after the last asking: Discover's own restraint, not the services'.
    Throttled,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub code: ProblemCode,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Building {
    pub refresh: bool,
    pub done: i64,
    pub total: Option<i64>,
    pub label: String,
}

/// The last thing done that somebody may want to know of, or take back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Notice {
    Kept {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        until: i64,
    },
    Restored {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        until: i64,
    },
    Refreshed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        until: i64,
    },
    WrongFile {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        until: i64,
    },
    Excluded {
        id: String,
        title: String,
        artist: Option<String>,
        until: i64,
    },
    KeepFailed {
        id: String,
        title: String,
        code: String,
        until: i64,
    },
}

impl Notice {
    pub fn until(&self) -> i64 {
        match self {
            Notice::Kept { until, .. }
            | Notice::Restored { until, .. }
            | Notice::Refreshed { until, .. }
            | Notice::WrongFile { until, .. }
            | Notice::Excluded { until, .. }
            | Notice::KeepFailed { until, .. } => *until,
        }
    }

    /// The song it is about, where it is about one.
    pub fn id(&self) -> Option<&str> {
        match self {
            Notice::Kept { id, .. } | Notice::Restored { id, .. } | Notice::Refreshed { id, .. } | Notice::WrongFile { id, .. } => {
                id.as_deref()
            }
            Notice::Excluded { id, .. } | Notice::KeepFailed { id, .. } => Some(id),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Network {
    pub connected: bool,
    pub wifi: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    pub current_id: Option<String>,
    pub queue: Vec<String>,
    pub key: String,
    pub playing: bool,
}

/// The song to play when it is ready, and what the player's queue was when it was tapped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Intent {
    pub id: String,
    pub queue_key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewPhase {
    Finding,
    Playing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    pub id: String,
    pub phase: PreviewPhase,
}

/// Why the songs kept ready are not being fetched, when they would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Held {
    Wifi,
    Connection,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Undo {
    pub item: Item,
    pub index: usize,
    pub artist: bool,
    pub filler: Option<String>,
    pub until: i64,
}

/// The pool and the list as they were when the pool last had nothing to add: not asked again
/// until one changes. The pool and the songs put away are the very ones they were (`Arc::ptr_eq`),
/// as the phone holds them to.
#[derive(Clone, Debug)]
pub struct Dry {
    pub pool: Arc<Vec<Song>>,
    pub away: Arc<BTreeSet<String>>,
    pub have: usize,
    pub staged: usize,
}

impl PartialEq for Dry {
    fn eq(&self, other: &Dry) -> bool {
        Arc::ptr_eq(&self.pool, &other.pool)
            && Arc::ptr_eq(&self.away, &other.away)
            && self.have == other.have
            && self.staged == other.staged
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    // Written down: see `store`.
    pub settings: DiscoverSettings,
    pub list: Vec<Item>,
    /// A new list being got ready behind the one on show.
    pub staged: Option<Staged>,
    /// Every song the catalogue came back with, to draw replacements from.
    pub pool: Arc<Vec<Song>>,
    pub refreshed_at: i64,
    /// Jobs whose files are no longer anybody's, to be removed when the player is done with them.
    pub retired: Vec<String>,
    /// When the catalogue was last asked for a pool. Kept, so that closing the app does not earn another go.
    pub attempt_at: i64,
    pub problem: Option<Problem>,
    /// When the catalogue last answered that there is not enough to make a list of, or nothing
    /// to go on. Kept apart from `problem`, which somebody can dismiss: dismissed or not, the
    /// same question has the same answer for a day, and is not asked again by itself before then.
    pub fruitless_at: i64,

    // True of this run of the app only.
    pub live: BTreeMap<String, Live>,
    /// Every song that is not to be recommended, by id and by name: what the database holds, and what was added since.
    pub away: Arc<BTreeSet<String>>,
    /// Artists nobody wants more of, by their catalogue id.
    pub hidden: BTreeSet<String>,
    pub building: Option<Building>,
    /// The song to play when it is ready, and what the player's queue was when it was tapped.
    pub intent: Option<Intent>,
    /// The song whose thirty seconds are being heard while it is fetched, or are being looked
    /// for to be: see `begin_preview`. Only ever the song that `intent` is waiting for — a
    /// preview is the sound of that song arriving, and whatever ends the waiting ends it.
    pub preview: Option<Preview>,
    pub player: Player,
    /// Files already handed to the player in this sitting, so that one taken out of its queue by hand is not put back.
    pub offered: BTreeSet<String>,
    pub network: Option<Network>,
    pub paused: bool,
    /// Why the songs kept ready are not being fetched, when they would be.
    pub held: Option<Held>,
    /// When the connection is next to be looked at, while something waits on it. A time and not
    /// "in half a minute": everything that happens sets the one timer again, and half a minute
    /// from the last thing that happened never comes while things go on happening.
    pub network_at: Option<i64>,
    /// Jobs that have been told to stop and have not yet been read as stopped, each with the
    /// song it was for. Such a song is not asked for until its job is seen to be over. The queue
    /// answers two calls in whichever order it gets to them, and a song asked for while its old
    /// job is still there is answered with that job — which is then stopped under it, and reads
    /// as a download somebody cancelled.
    pub stopping: BTreeMap<String, String>,
    pub notice: Option<Notice>,
    pub undo: Option<Undo>,
    /// Discover's own jobs as last read, and whether they have been read at all.
    pub jobs: Vec<Value>,
    /// That reading as a word, so that one which says the same as the last changes nothing and nobody is told.
    pub jobs_key: String,
    pub jobs_read: bool,
    /// Songs asked to be looked for ahead, the queue not having answered yet. What the queue says of them meanwhile is not listened to.
    pub seeking: BTreeSet<String>,
    /// Jobs whose file was read again for a sleeve that came after the song: once each.
    pub repictured: BTreeSet<String>,
    /// Jobs whose file has been asked for, and songs being put in the library: asked once, not at every reading.
    pub asking: BTreeSet<String>,
    pub keeping: BTreeSet<String>,
    /// Songs pressed keep on whose file turned out to be another song, each with the job that
    /// fetched that file: see `mend_before_keeping`. A song is looked for again once in a sitting this way.
    pub wrong: BTreeMap<String, String>,
    /// Those of them whose wrong file has been asked to be let go.
    pub mending: BTreeSet<String>,
    /// The pool and the list as they were when the pool last had nothing to add.
    pub dry: Option<Dry>,
    /// Songs the player's similar songs wants ready, by id: see `call`. Fetched as Discover's own
    /// songs are, on the connection its settings allow, whether or not any songs are kept ready.
    /// Only the latest asking counts.
    pub called: BTreeSet<String>,
    /// Files the player's similar songs put in the queue, and not a tap here. Discover does not
    /// go on with its list from one of these the way it does from a song somebody played from
    /// it: the player is choosing what follows.
    pub lent: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewState {
    Playing,
    Ended,
    None,
    Failed,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Dismissed {
    Problem,
    Notice,
}

fn arc_set<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<BTreeSet<String>>, D::Error> {
    BTreeSet::deserialize(from).map(Arc::new)
}

fn arc_set_out<S: serde::Serializer>(set: &Arc<BTreeSet<String>>, to: S) -> Result<S::Ok, S::Error> {
    set.as_ref().serialize(to)
}

/// What has just happened, as the engine tells it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    Jobs {
        jobs: Vec<Value>,
        paused: bool,
    },
    Track {
        id: String,
        job_id: String,
        track: Option<Track>,
    },
    Asked {
        id: String,
        job_id: String,
        #[serde(default)]
        hold: bool,
    },
    AskFailed {
        id: String,
        code: String,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
        detail: Option<Option<String>>,
        #[serde(default)]
        hold: bool,
    },
    Play {
        id: String,
    },
    /// What became of a preview, from whoever was playing it: `playing` once there is sound,
    /// `ended` at its thirty seconds, `none` where there was no preview of that song to be had,
    /// `failed`, or `stopped` because something else took the speaker.
    Previewed {
        id: String,
        state: PreviewState,
    },
    /// The app is no longer in front.
    Background,
    Keep {
        id: String,
    },
    Kept {
        id: String,
    },
    KeepFailed {
        id: String,
        code: String,
    },
    /// What came of letting go of a wrong file before keeping its song: whether the queue took the file away.
    Mended {
        id: String,
        job_id: String,
        removed: bool,
    },
    Exclude {
        id: String,
        #[serde(default)]
        artist: bool,
    },
    Undo,
    Allow {
        id: String,
        key: String,
    },
    Refresh,
    FindMore,
    Dismiss {
        what: Dismissed,
    },
    Maintain {
        network: Option<Network>,
        #[serde(deserialize_with = "arc_set", serialize_with = "arc_set_out")]
        away: Arc<BTreeSet<String>>,
        hidden: BTreeSet<String>,
    },
    Network {
        network: Option<Network>,
    },
    Cleaned {
        removed: Vec<String>,
    },
    BuildProgress {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        done: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<i64>,
    },
    Built {
        refresh: bool,
        pool: Vec<Song>,
    },
    BuildFailed {
        code: ProblemCode,
    },
    Settings {
        value: DiscoverSettings,
    },
    Player {
        current_id: Option<String>,
        queue: Vec<String>,
        playing: bool,
    },
    /// The player's similar songs wants these songs ready: on the list already, or brought onto it from the pool.
    Call {
        songs: Vec<Song>,
    },
    /// The player's similar songs has put these files in the queue.
    Lend {
        track_ids: Vec<String>,
    },
    /// Songs gathered around the artists the player is playing, for the pool.
    Grown {
        pool: Vec<Song>,
    },
    Tick,
}

/// Why a song is put away, which is also for how long: see `store`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AwayReason {
    Blocked,
    Saved,
    Played,
    Unplayed,
    Unmatched,
}

impl AwayReason {
    /// As the database's `discover_exclusions.reason` says it.
    pub fn name(self) -> &'static str {
        match self {
            AwayReason::Blocked => "blocked",
            AwayReason::Saved => "saved",
            AwayReason::Played => "played",
            AwayReason::Unplayed => "unplayed",
            AwayReason::Unmatched => "unmatched",
        }
    }
}

/// What is to be done, for the engine to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Effect {
    /// Ask the queue for the song. `front` is somebody's tap; otherwise it is one of Discover's
    /// own. `hold` is only to have its video looked for and kept: nothing is fetched until it is
    /// asked for again without.
    Ask { id: String, song: Song, front: bool, wifi_only: bool, hold: bool },
    /// Read the finished job's file.
    Track { id: String, job_id: String, tags: Vec<String> },
    Play { tracks: Vec<Track> },
    /// Find thirty seconds of the song and play them, apart from the player and its queue.
    Preview { id: String, song: Song },
    StopPreview,
    Append { tracks: Vec<Track> },
    /// Take these files out of the player's queue. Taking out the one that is playing moves on to the next.
    Dequeue { track_ids: Vec<String> },
    Away { song: Song, reason: AwayReason },
    Allow { id: String },
    HideArtist { song: Song },
    ShowArtist { artist_mbid: String },
    Keep { id: String, job_id: String, tags: Vec<String> },
    /// Let go of the song's file, which is another song, so that it can be looked for again: see `mend_before_keeping`.
    Mend { id: String, job_id: String },
    Cancel { job_id: String },
    Clean { ids: Vec<String> },
    Build { refresh: bool },
    Network,
}

/// How long a row says no recording was found before the next song has its place: not at all.
///
/// It said so for four seconds, in red, on a song the list itself had offered a moment before,
/// and what it said was nearly always untrue: the song was there and the search had not known it
/// for what it was. The search is looser now (`chooseVideo`), and where it still comes back with
/// nothing the song gives up its place without a word, as one looked for ahead of a tap always has.
pub const NO_MATCH_SHOWN_MS: i64 = 0;
/// How long an exclusion can be taken back, and how long any other notice stands.
pub const UNDO_MS: i64 = 10_000;
pub const NOTICE_MS: i64 = 6_000;

type Lengthen = Box<dyn Fn(i64) -> i64 + Send + Sync>;
static LENGTHENED: RwLock<Option<Lengthen>> = RwLock::new(None);

/// How long a while that goes by itself is made, from the time it would be: longer where
/// somebody has asked for more time to act (the phone's Android setting, `ui/actionTime.ts`);
/// as it is, unless told.
#[allow(dead_code)] // The phone's whole, kept as it is there; nothing of the desktop's uses it yet.
pub fn lengthen_times_with(lengthen: impl Fn(i64) -> i64 + Send + Sync + 'static) {
    *LENGTHENED.write().unwrap() = Some(Box::new(lengthen));
}

fn lengthened(ms: i64) -> i64 {
    LENGTHENED.read().unwrap().as_ref().map_or(ms, |lengthen| lengthen(ms))
}

/// How long a new list is waited for before it is shown as far as it has got.
///
/// A new list takes the old one's place when its first few songs are ready, so that the first
/// tap on it plays. But the wait has to end: on a slow connection, or behind a queue of
/// somebody's own downloads, those few songs are many minutes away, and a refresh that seems to
/// have done nothing is worse than a list whose songs take a moment each.
pub const STAGE_WAIT_MS: i64 = 4 * 60_000;
/// How often the catalogue may be asked for a pool by itself, and how soon again by somebody pressing.
pub const BUILD_EVERY_MS: i64 = 15 * 60_000;
pub const BUILD_AGAIN_MS: i64 = 60_000;
/// How long after a failure the songs kept ready leave a song before the one more try a day it gets.
pub const RETRY_AFTER_MS: i64 = 10 * 60_000;
/// How long a job just asked for may be missing from a reading of the queue without the song
/// being taken to have lost it. A reading under way when the job was made does not have it, and
/// arrives after the answer that does.
pub const GRACE_MS: i64 = 5_000;
/// How many songs are being looked for ahead at a time.
///
/// The queue makes the searches one after another with a gap between them whatever is asked of
/// it, so this is not a pace. It is how far ahead of the answers the asking runs: enough that the
/// queue always has the next one to go on with, and few enough that a list which changes — a
/// refresh, a song taken off — leaves little asked for in vain.
pub const FIND_AHEAD_AT_ONCE: usize = 3;
/// Whether songs are looked for ahead on mobile data when the songs kept ready are held to
/// Wi-Fi. They are. "Wi-Fi only" is about megabytes, and a search is a few kilobytes that
/// fetches nothing; what it buys is that a tap — which is allowed mobile data — is half as long
/// a wait. The one place this is decided: the queue only does as each job says.
pub const FIND_AHEAD_ON_MOBILE_DATA: bool = true;
/// How often the connection is looked at again while songs wait for one.
pub const NETWORK_EVERY_MS: i64 = 30_000;

/// What is written down, as it is read back: see `store`.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub list: Vec<Item>,
    pub staged: Option<Staged>,
    pub pool: Vec<Song>,
    pub refreshed_at: i64,
    pub retired: Vec<String>,
    pub attempt_at: i64,
    pub problem: Option<Problem>,
    pub fruitless_at: i64,
}

/// A list never made: what a computer Discover has never run on reads.
pub fn empty() -> Kept {
    Kept {
        list: Vec::new(),
        staged: None,
        pool: Vec::new(),
        refreshed_at: 0,
        retired: Vec::new(),
        attempt_at: 0,
        problem: None,
        fruitless_at: 0,
    }
}

/// The queue as one word: told of a play or a pause, the same queue as before is the same word.
fn queue_key_of(queue: &[String]) -> String {
    queue.join("|")
}

pub fn initial(kept: Kept, settings: DiscoverSettings, away: BTreeSet<String>, hidden: BTreeSet<String>) -> State {
    State {
        settings,
        list: kept.list,
        staged: kept.staged,
        pool: Arc::new(kept.pool),
        refreshed_at: kept.refreshed_at,
        retired: kept.retired,
        attempt_at: kept.attempt_at,
        problem: kept.problem,
        fruitless_at: kept.fruitless_at,
        live: BTreeMap::new(),
        away: Arc::new(away),
        hidden,
        building: None,
        intent: None,
        preview: None,
        player: Player { current_id: None, queue: Vec::new(), key: String::new(), playing: false },
        offered: BTreeSet::new(),
        network: None,
        paused: false,
        held: None,
        network_at: None,
        stopping: BTreeMap::new(),
        notice: None,
        undo: None,
        jobs: Vec::new(),
        jobs_key: String::new(),
        jobs_read: false,
        seeking: BTreeSet::new(),
        repictured: BTreeSet::new(),
        asking: BTreeSet::new(),
        keeping: BTreeSet::new(),
        wrong: BTreeMap::new(),
        mending: BTreeSet::new(),
        dry: None,
        called: BTreeSet::new(),
        lent: BTreeSet::new(),
    }
}

impl State {
    /// What of it is written down, as `store` writes it.
    #[cfg_attr(not(test), allow(dead_code))] // The phone's whole; its tests hold it here, and nothing of the desktop's uses it yet.
    pub fn kept(&self) -> Kept {
        Kept {
            list: self.list.clone(),
            staged: self.staged.clone(),
            pool: self.pool.as_ref().clone(),
            refreshed_at: self.refreshed_at,
            retired: self.retired.clone(),
            attempt_at: self.attempt_at,
            problem: self.problem.clone(),
            fruitless_at: self.fruitless_at,
        }
    }
}

// ---- a job's fields, as the phone reads them ----

fn job_id(job: &Value) -> &str {
    job.get("id").and_then(Value::as_str).unwrap_or("")
}
fn status(job: &Value) -> &str {
    job.get("status").and_then(Value::as_str).unwrap_or("")
}
fn truthy(value: Option<&Value>) -> bool {
    value.is_some_and(super::js::truthy)
}
fn error_code(job: &Value) -> Option<&str> {
    job.get("errorCode").and_then(Value::as_str)
}
fn discover_key(job: &Value) -> Option<&str> {
    job.get("discoverKey").and_then(Value::as_str).filter(|key| !key.is_empty())
}
fn video_find(job: &Value) -> bool {
    truthy(job.get("video").and_then(|video| video.get("find")))
}
fn video_listen(job: &Value) -> bool {
    truthy(job.get("video").and_then(|video| video.get("listen")))
}
fn video_has_id(job: &Value) -> bool {
    truthy(job.get("video").and_then(|video| video.get("id")))
}
fn artwork_uri(job: &Value) -> Option<&str> {
    job.get("artworkUri").and_then(Value::as_str)
}
/// A number as JavaScript writes it into a string: `10`, `55.5`, `undefined` for none.
fn js_number(value: Option<&Value>) -> String {
    match value {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Number(n)) => match n.as_f64() {
            Some(f) if f.fract() == 0. && f.abs() < 1e21 => format!("{}", f as i64),
            Some(f) => format!("{f}"),
            None => n.to_string(),
        },
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(other) => other.to_string(),
    }
}

/// Whether a job is still doing anything: not done, failed, cancelled or missing.
fn is_live(job: &Value) -> bool {
    !matches!(status(job), "done" | "failed" | "cancelled" | "missing")
}

/// A state being worked on: the one function's worth of it that is allowed to be put together piece by piece.
struct Draft {
    s: State,
    fx: Vec<Effect>,
    now: i64,
}

/// Every song there is a row for, the list's and then the new list's.
fn every_item(s: &State) -> Vec<Item> {
    let mut all = s.list.clone();
    if let Some(staged) = &s.staged {
        all.extend(staged.items.iter().cloned());
    }
    all
}

pub fn item_of<'a>(s: &'a State, id: &str) -> Option<&'a Item> {
    s.list
        .iter()
        .find(|item| item.id == id)
        .or_else(|| s.staged.as_ref().and_then(|staged| staged.items.iter().find(|item| item.id == id)))
}

/// Puts [next] where the item of the same id is, in whichever list that is. Nothing else in either list is touched.
fn replace(d: &mut Draft, next: Item) {
    if let Some(at) = d.s.list.iter().position(|item| item.id == next.id) {
        if d.s.list[at] != next {
            d.s.list[at] = next;
        }
        return;
    }
    if let Some(staged) = &mut d.s.staged
        && let Some(at) = staged.items.iter().position(|item| item.id == next.id)
    {
        staged.items[at] = next;
    }
}

fn same_live(a: Option<&Live>, b: Option<&Live>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.phase == b.phase
                && a.waiting_for == b.waiting_for
                && a.stage == b.stage
                && a.progress == b.progress
                && a.pending.unwrap_or(false) == b.pending.unwrap_or(false)
        }
        _ => false,
    }
}

fn set_live(d: &mut Draft, id: &str, live: Option<Live>) {
    if same_live(d.s.live.get(id), live.as_ref()) {
        return;
    }
    match live {
        Some(live) => {
            d.s.live.insert(id.to_string(), live);
        }
        None => {
            d.s.live.remove(id);
        }
    }
}

fn retire(d: &mut Draft, job_ids: &[Option<&str>]) {
    for id in job_ids.iter().flatten() {
        if !id.is_empty() && !d.s.retired.iter().any(|other| other == id) {
            d.s.retired.push(id.to_string());
        }
    }
}

/// A row that is no longer a song: no recording of it was found, and it is only there to say so before it leaves.
fn gone(item: &Item) -> bool {
    item.gone_at.is_some()
}

fn is_waiting_wifi(item: &Item) -> bool {
    item.failure.as_ref().is_some_and(|failure| failure.code == WAITING_WIFI)
}

/// Whether the songs kept ready may ask again for a song that failed.
///
/// The queue has already tried it twice by the time it says failed, so the fault is not a
/// moment's. It gets one more go a day and not at once: a song that fails every time would
/// otherwise be asked for at every pass, forever, with a search of YouTube each time. A failure
/// that will be the same tomorrow is left for somebody to tap, or to take off the list.
fn retryable(item: &Item, now: i64) -> bool {
    let Some(failure) = &item.failure else { return false };
    if lasting(&failure.code) {
        return false;
    }
    if now - failure.at < RETRY_AFTER_MS {
        return false;
    }
    item.retried_at.is_none_or(|at| now - at >= DAY)
}

/// Songs to add to [retained] to bring it up to [count], best first.
///
/// Which songs is `select_songs`'s to say, and it says it by handing back the whole list it would
/// make. Only what it added is taken from that, and where it goes is not asked of it: at the end,
/// after everything that is already on show. A row that somebody is about to tap does not move
/// because another song joined the list.
fn picks(s: &State, retained: &[Item], count: usize, others: &[Item]) -> Vec<Song> {
    if retained.len() >= count || s.pool.is_empty() {
        return Vec::new();
    }
    let mut excluded: std::collections::HashSet<String> = s.away.iter().cloned().collect();
    for item in others {
        excluded.insert(item.id.clone());
        excluded.insert(song_key(&item.song));
    }
    let have: BTreeSet<&str> = retained.iter().map(|item| item.id.as_str()).collect();
    let kept: Vec<Song> = retained.iter().map(|item| item.song.clone()).collect();
    let chosen = select_songs(&s.pool, &kept, count, &excluded, &Selection::default());
    chosen
        .into_iter()
        .filter(|song| !have.contains(song.recording_mbid.as_str()))
        .take(count - retained.len())
        .collect()
}

fn fresh(song: Song, now: i64) -> Item {
    Item {
        id: song.recording_mbid.clone(),
        song,
        added_at: now,
        job_id: None,
        job_at: None,
        track: None,
        asked: false,
        keep: false,
        failure: None,
        retried_at: None,
        heard_at: None,
        gone_at: None,
        ahead: None,
        sought_at: None,
        seen: false,
        called: false,
        rest: Map::new(),
    }
}

/// The set with [values] in it: the very set it was where they all were already.
fn added(all: &Arc<BTreeSet<String>>, values: &[&str]) -> Arc<BTreeSet<String>> {
    if values.iter().all(|value| all.contains(*value)) {
        return all.clone();
    }
    let mut next = all.as_ref().clone();
    next.extend(values.iter().map(|value| value.to_string()));
    Arc::new(next)
}

/// The set without [values]: the very set it was where none of them were in it.
fn without(all: &Arc<BTreeSet<String>>, values: &[&str]) -> Arc<BTreeSet<String>> {
    if !values.iter().any(|value| all.contains(*value)) {
        return all.clone();
    }
    let mut next = all.as_ref().clone();
    for value in values {
        next.remove(*value);
    }
    Arc::new(next)
}

/// A song is put away, here and in the database, so that nothing chosen from now on is it.
fn put_away(d: &mut Draft, song: &Song, reason: AwayReason) {
    d.fx.push(Effect::Away { song: song.clone(), reason });
    let key = song_key(song);
    d.s.away = added(&d.s.away, &[&song.recording_mbid, &key]);
}

/// Tells a job to stop, and notes that it has been told: see `stopping`.
fn stop(d: &mut Draft, job_id: &str, song_id: &str) {
    d.fx.push(Effect::Cancel { job_id: job_id.to_string() });
    d.s.stopping.insert(job_id.to_string(), song_id.to_string());
}

/// Whether the song's last job is still on its way out, so that asking for the song now would be answered with it.
fn being_stopped(s: &State, id: &str) -> bool {
    s.stopping.values().any(|song| song == id)
}

/// Stops whatever the song's job is doing, where it is doing anything, and gives its file up.
fn release(d: &mut Draft, item: &Item) {
    // Being fetched, being looked for ahead, or found and held: whichever it is, it is nobody's now.
    if let Some(job) = &item.job_id
        && (d.s.live.contains_key(&item.id) || item.ahead.is_some())
    {
        stop(d, job, &item.id);
    }
    d.s.seeking.remove(&item.id);
    retire(d, &[item.job_id.as_deref()]);
    set_live(d, &item.id, None);
    if d.s.intent.as_ref().is_some_and(|intent| intent.id == item.id) {
        d.s.intent = None;
    }
    d.s.keeping.remove(&item.id);
    d.s.mending.remove(&item.id);
    d.s.wrong.remove(&item.id);
}

/// Asks the queue for a song.
///
/// From the moment of asking the song is waiting, and says so, before the queue has answered:
/// the row somebody tapped changes under their finger and not a call later. What the queue says
/// of the song until the answer comes is about whatever job it had before, and is not listened to.
fn ask(d: &mut Draft, item: &Item, front: bool) {
    let mut next = item.clone();
    if item.failure.is_some() || item.ahead.is_some() || (front && !item.asked) {
        // Wanted in earnest now: whatever was held for it is let go by the asking, and it is no longer "ahead".
        next.failure = None;
        next.ahead = None;
        if front {
            next.asked = true;
        }
    }
    if &next != item {
        replace(d, next);
    }
    // Its old job is still being stopped. Marked as asked for, it is asked for when that is over: see `ask_tapped`.
    if being_stopped(&d.s, &item.id) {
        return;
    }
    let was = d.s.live.get(&item.id).cloned();
    let live = match was {
        Some(was) => Live { pending: Some(true), ..was },
        None => Live { pending: Some(true), ..Live::waiting(WaitingFor::Queue) },
    };
    set_live(d, &item.id, Some(live));
    d.fx.push(Effect::Ask {
        id: item.id.clone(),
        song: item.song.clone(),
        front,
        wifi_only: !front && d.s.settings.wifi_only,
        hold: false,
    });
}

/// The rows that follow [from] in the order of the list, round to the row before it: what the player is given to go on with.
fn following(list: &[Item], from: isize) -> Vec<Item> {
    let after = (from + 1).max(0) as usize;
    let mut out: Vec<Item> = list.iter().skip(after).cloned().collect();
    out.extend(list.iter().take(from.max(0) as usize).cloned());
    out
}

/// Where on the list the player is, or -1 where what it is playing is not one of the list's.
fn playing_at(s: &State) -> isize {
    let Some(current) = s.player.current_id.as_deref().filter(|id| !id.is_empty()) else { return -1 };
    if !current.starts_with("discover:") {
        return -1;
    }
    s.list
        .iter()
        .position(|item| item.track.as_ref().is_some_and(|track| track.id == current))
        .map_or(-1, |at| at as isize)
}

/// The songs that are to be ready, in the order they are wanted.
///
/// "The next few" is the next few after what is playing, when Discover is what is playing, and
/// the first few of the list when it is not. Either way it is a window of so many rows and not a
/// count of files: once the rows in it are ready nothing more is fetched, until somebody plays
/// on, or takes a song off the list and another moves into the window. That is the difference
/// from what this replaced on the phone, which went on until the whole list was fetched because
/// one song had been tapped.
///
/// A row that can never be made ready — no recording, a video that is not a song, a download
/// somebody stopped — does not use up a place: the window reaches one further. A row that failed
/// for a reason that may pass does use its place, tried again or not. Otherwise a bad quarter of
/// an hour — YouTube refusing, a connection that drops — would walk the window down the whole
/// list, each song searched for and tried twice and failed, which is the very thing being
/// refused for.
pub fn wanted(s: &State, now: i64) -> Vec<Item> {
    let count = s.settings.ready as usize;
    let window = |items: &[Item]| -> Vec<Item> {
        let mut taken = Vec::new();
        for item in items {
            if taken.len() >= count {
                break;
            }
            // Only songs that are on the screen. One not yet confirmed is looked for first, and taken up here when it is found.
            if gone(item) || !item.seen {
                continue;
            }
            if item.track.is_none()
                && !s.live.contains_key(&item.id)
                && item.failure.as_ref().is_some_and(|failure| lasting(&failure.code))
            {
                continue;
            }
            taken.push(item.clone());
        }
        taken
    };
    let askable = |item: &Item| {
        item.track.is_none()
            && !s.live.contains_key(&item.id)
            && !being_stopped(s, &item.id)
            && (item.failure.is_none() || is_waiting_wifi(item) || retryable(item, now))
    };
    let at = playing_at(s);
    // A new list in the making is what is wanted next; the one on show only while it is being
    // played from. From the moment a new one is asked for, and not only once its songs are
    // chosen: while they were being looked for, the first few of the old list went on being
    // fetched, for a list about to go.
    let renewing = s.staged.is_some() || s.building.as_ref().is_some_and(|building| building.refresh);
    let rows: Vec<Item> = if count == 0 {
        Vec::new()
    } else if renewing {
        let mut rows = s.staged.as_ref().map_or_else(Vec::new, |staged| window(&staged.items));
        if at >= 0 {
            rows.extend(window(&following(&s.list, at)));
        }
        rows
    } else if at >= 0 {
        window(&following(&s.list, at))
    } else {
        window(&s.list)
    };
    // And after them, whatever the player's similar songs asked for, seen or not: it was chosen
    // for what is playing, and asking for it is how it is found. Wanted however many songs are
    // kept ready, none included — that setting is about the list, and the player asked for these
    // by name.
    let called: Vec<Item> = if s.called.is_empty() {
        Vec::new()
    } else {
        every_item(s)
            .into_iter()
            .filter(|item| s.called.contains(&item.id) && !gone(item) && !rows.iter().any(|row| row.id == item.id))
            .collect()
    };
    rows.into_iter().chain(called).filter(askable).collect()
}

/// Whether a song can still be played: it is a song and not a row saying none was found, and it
/// has a file or has not failed for good. For the player's similar songs, which reads the list
/// from outside.
pub fn playable(item: &Item) -> bool {
    if gone(item) {
        return false;
    }
    item.track.is_some() || item.failure.as_ref().is_none_or(|failure| !lasting(&failure.code))
}

/// How many confirmed songs a new list has to have before it is worth showing in the old one's place, where none are fetched ahead.
pub const STAGE_SHOWS: usize = 5;

/// The songs of [items] that are on the screen, or would be: the confirmed ones, in their order.
pub fn seen_of(items: &[Item]) -> Vec<Item> {
    items.iter().filter(|item| item.seen && !gone(item)).cloned().collect()
}

/// How far a new list has got towards being worth showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedProgress {
    pub ready: usize,
    pub target: usize,
}

/// How far a new list has got towards being worth showing.
///
/// A list is worth showing for the songs in it that are known to be there, not for the ones that
/// were chosen. So what is counted is confirmed songs: where songs are kept ready, the first
/// so-many of them with their files in, as before; where none are, the first [STAGE_SHOWS]
/// confirmed and nothing more — never fewer than one, and no more than the list could ever have.
pub fn staged_progress(s: &State) -> Option<StagedProgress> {
    let staged = s.staged.as_ref()?;
    let all: Vec<Item> = staged.items.iter().filter(|item| !gone(item)).cloned().collect();
    let seen = seen_of(&all);
    if s.settings.ready > 0 {
        let target = (s.settings.ready as usize).min(all.len()).max(1);
        let ready = seen.iter().take(target).filter(|item| item.track.is_some()).count();
        return Some(StagedProgress { ready, target });
    }
    let target = STAGE_SHOWS.min(all.len()).max(1);
    Some(StagedProgress { ready: seen.len().min(target), target })
}

/// The new list takes the old one's place.
///
/// Every song of the old list is put away: for a season if it was heard, a fortnight if it never
/// was. One that was only ever a title in a list has not been turned down, and a season is a long
/// time to hide a song from somebody who never tried it. Their files are given up, and are
/// removed once the player has no more use for them — the old list may be what is playing, and
/// goes on playing.
fn swap(d: &mut Draft) {
    let Some(staged) = d.s.staged.clone() else { return };
    // A new list with no song left in it is no list. The old one stays, and why is said.
    if shown(&staged.items).is_empty() {
        for item in &staged.items {
            release(d, item);
        }
        d.s.staged = None;
        d.s.problem = Some(Problem { code: ProblemCode::Exhausted, at: d.now, retry_at: None });
        d.s.fruitless_at = d.now;
        return;
    }
    // A song somebody pressed keep on is not the old list's to take away with it. Still coming
    // down, or being copied into the library this moment, it goes with the new list, at the end,
    // and leaves from there when it is in.
    let carried: Vec<Item> =
        d.s.list.iter().filter(|item| !gone(item) && (item.keep || d.s.keeping.contains(&item.id))).cloned().collect();
    for item in d.s.list.clone() {
        if carried.iter().any(|other| other.id == item.id) {
            continue;
        }
        // Only what was ever on the screen is put away. A song that was never confirmed was never offered.
        if !gone(&item) && item.seen {
            put_away(d, &item.song, if item.heard_at.is_some() { AwayReason::Played } else { AwayReason::Unplayed });
        }
        release(d, &item);
    }
    // What is confirmed of the new list first, in its order, so that what follows joins at the end: see `reveal`.
    let mut list = seen_of(&staged.items);
    list.extend(carried);
    list.extend(staged.items.iter().filter(|item| !item.seen).cloned());
    d.s.list = list;
    d.s.staged = None;
    d.s.refreshed_at = d.now;
    d.s.undo = None;
    d.s.notice = Some(Notice::Refreshed { id: None, title: None, until: d.now + lengthened(NOTICE_MS) });
    d.s.dry = None;
}

/// The rows that are songs, as against rows saying a song could not be found.
fn shown(items: &[Item]) -> Vec<Item> {
    items.iter().filter(|item| !gone(item)).cloned().collect()
}

fn count_shown(items: &[Item]) -> usize {
    items.iter().filter(|item| !gone(item)).count()
}

/// Puts one song on the screen now, after every song already there. See WHAT IS SHOWN.
fn show(d: &mut Draft, id: &str) {
    fn place(items: &mut Vec<Item>, id: &str) -> bool {
        let Some(at) = items.iter().position(|other| other.id == id) else { return false };
        if items[at].seen {
            return false;
        }
        let mut item = items.remove(at);
        let after = items.iter().rposition(|other| other.seen).map_or(0, |last| last + 1);
        item.seen = true;
        items.insert(after, item);
        true
    }
    if place(&mut d.s.list, id) {
        return;
    }
    if let Some(staged) = &mut d.s.staged {
        place(&mut staged.items, id);
    }
}

/// WHAT IS SHOWN.
///
/// A song is on the screen only once it is known that it can be fetched: its video has been
/// found, or its file is here. Until then it is in the list — chosen, in its place, being looked
/// for — and drawn nowhere, counted nowhere, and reachable by nothing a person can do. The list
/// used to show every song the moment it was chosen and find out afterwards which of them YouTube
/// had; the ones it had not were a row that turned red, or vanished, under whoever was reading
/// it. A row that would have done that now never comes.
///
/// So a new list fills in, a song at a time, as each is confirmed. And since the promise of this
/// screen is that no row moves under a finger, a song is given its place when it is first seen
/// and not before: AFTER every song already on the screen. The songs are looked for in the order
/// of the list, one at a time, so that is nearly always where it stood anyway. Where it is not —
/// the third was looked for again a day later, after the fourth and fifth had been found — it is
/// the unseen song that moves, which nobody was looking at. What is on the screen only ever grows
/// at the end.
fn reveal(d: &mut Draft) {
    fn arrange(items: &mut Vec<Item>) {
        let newly = |item: &Item| !item.seen && !gone(item) && (item.track.is_some() || item.ahead == Some(Ahead::Found));
        if !items.iter().any(newly) {
            return;
        }
        let mut seen = Vec::new();
        let mut fresh = Vec::new();
        let mut unseen = Vec::new();
        for item in items.drain(..) {
            if item.seen {
                seen.push(item);
            } else if newly(&item) {
                fresh.push(Item { seen: true, ..item });
            } else {
                unseen.push(item);
            }
        }
        items.extend(seen);
        items.extend(fresh);
        items.extend(unseen);
    }
    arrange(&mut d.s.list);
    if let Some(staged) = &mut d.s.staged {
        arrange(&mut staged.items);
    }
}

/// Whether a song nobody can see yet may still come to be seen without anybody doing anything: it is being looked for, or will be today.
pub fn confirmable(s: &State, item: &Item, now: i64) -> bool {
    if item.seen || gone(item) {
        return false;
    }
    if item.job_id.is_some() || s.seeking.contains(&item.id) || s.live.contains_key(&item.id) {
        return true;
    }
    item.sought_at.is_none_or(|at| now - at >= DAY || now < at)
}

/// Everything that follows from what is now so.
///
/// Run after every event, whatever it was, and written so that running it twice does nothing the
/// second time. An event only records the fact it brings — this job finished, that row was
/// tapped — and what is to be done about the facts taken together is worked out here, in one
/// place and one order. So "the tapped song is ready, play it" is said once, and is true whether
/// the file came in after the tap or was there all along.
fn settle(d: &mut Draft) {
    let now = d.now;

    // A row that said no recording was found has said it for long enough.
    for item in every_item(&d.s) {
        if item.gone_at.is_some_and(|at| at <= now) {
            remove(d, &item.id);
        }
    }
    if d.s.notice.as_ref().is_some_and(|notice| notice.until() <= now) {
        d.s.notice = None;
    }
    if d.s.undo.as_ref().is_some_and(|undo| undo.until <= now) {
        d.s.undo = None;
    }
    if d.s.problem.as_ref().and_then(|problem| problem.retry_at).is_some_and(|at| at <= now) {
        d.s.problem = None;
    }

    fill(d);

    reveal(d);

    // The new list is shown once it is worth showing, or it has been waited for long enough —
    // and in neither case with nothing in it. A list is worth showing for its confirmed songs:
    // with none yet, the old one stays up however long that has been, because an empty screen in
    // place of a list of songs is the one thing a refresh must not do. It is given up only when
    // it has no song left that could still be confirmed.
    if let Some(staged) = d.s.staged.clone() {
        let progress = staged_progress(&d.s).expect("a new list has its progress");
        let seen = seen_of(&staged.items).len();
        let some = seen > 0;
        let waited = now - staged.since >= STAGE_WAIT_MS;
        // With the songs kept ready held for want of Wi-Fi there are no files to wait for: confirmed is as far as it gets.
        let enough =
            progress.ready >= progress.target || (d.s.held.is_some() && seen >= STAGE_SHOWS.min(count_shown(&staged.items)));
        if some && (enough || waited) {
            swap(d);
        } else if count_shown(&staged.items) == 0 {
            swap(d);
        } else if !some && waited && !staged.items.iter().any(|item| confirmable(&d.s, item, now)) {
            for item in &staged.items {
                release(d, item);
            }
            d.s.staged = None;
            d.s.problem = Some(Problem { code: ProblemCode::Exhausted, at: now, retry_at: None });
            d.s.fruitless_at = now;
        }
    }

    for item in d.s.list.clone() {
        let Some(job) = item.job_id.clone() else { continue };
        if !item.keep || item.track.is_none() || d.s.keeping.contains(&item.id) {
            continue;
        }
        if wrong_file(&d.s, &item) {
            mend_before_keeping(d, &item);
            continue;
        }
        d.s.keeping.insert(item.id.clone());
        d.fx.push(Effect::Keep { id: item.id.clone(), job_id: job, tags: item.song.tags.clone().unwrap_or_default() });
    }

    play_intended(d);
    // A preview is of the song that is being waited for. No longer waited for — failed, gone, something else put on — it is over.
    let waited_for = d.s.intent.as_ref().map(|intent| intent.id.as_str());
    if d.s.preview.as_ref().is_some_and(|preview| waited_for != Some(preview.id.as_str())) {
        end_preview(d);
    }
    append_ready(d);
    // Nothing is asked for in the same breath as something is stopped. The stopping is a call to
    // the queue and so is the asking, the queue gets to them in whichever order it likes, and the
    // reading of the queue that follows the stop is one event away: the asking is done then.
    if !d.fx.iter().any(|effect| matches!(effect, Effect::Cancel { .. })) {
        ask_tapped(d);
        keep_ready(d);
        find_ahead(d);
    }

    // The connection is looked at again, at a time that is kept, for as long as anything waits on it.
    let watching = d.s.held.is_some() || d.s.problem.as_ref().is_some_and(|problem| problem.code == ProblemCode::Offline);
    if !watching {
        d.s.network_at = None;
    } else if d.s.network_at.is_none() {
        d.s.network_at = Some(now + NETWORK_EVERY_MS);
    }
}

/// Asks for a song somebody tapped or pressed keep on while its last job was still being
/// stopped, now that it has stopped. Theirs, and so at the front.
fn ask_tapped(d: &mut Draft) {
    for item in d.s.list.clone() {
        if !item.asked || item.track.is_some() || item.job_id.is_some() || item.failure.is_some() || gone(&item) {
            continue;
        }
        if d.s.live.contains_key(&item.id) || being_stopped(&d.s, &item.id) {
            continue;
        }
        ask(d, &item, true);
    }
}

/// Whether the song's file is, by the title of the video it was fetched from, another song (see
/// `verify`). Judged by the job as last read; a job not read yet, or one whose video is still to
/// be found, says nothing, and the song is kept as it always was.
fn wrong_file(s: &State, item: &Item) -> bool {
    let Some(id) = &item.job_id else { return false };
    s.jobs.iter().find(|other| job_id(other) == id).is_some_and(found_another)
}

/// Keep was pressed on a song whose file is another song. It is not put in the library: it would
/// go in under the wrong name, as `bôa – Twilight` came to be `Frozen`, and stay there. The file
/// is let go instead, as the mending when the app comes to the front lets go of such files (the
/// engine's `mendWrongFinds`), and the song is looked for again; it stays pressed keep on, and is
/// kept when the right file is in. Somebody pressed keep in front of this before the mending had
/// come round to it, so they are told, once.
///
/// The file the player is playing is left to finish: the queue would not let it go, and taking
/// it out of the player would cut off what is being heard. It is let go when the player has
/// moved on. A song whose second file is wrong as well is not looked for a third time: the keep
/// is given up, and the mending puts the song away (the chooser cannot give a song such a file
/// now, so this is only so that it cannot go round for ever).
fn mend_before_keeping(d: &mut Draft, item: &Item) {
    let job = item.job_id.clone().expect("a song with a file has its job");
    let before = d.s.wrong.get(&item.id).cloned();
    if before.as_ref().is_some_and(|before| *before != job) {
        replace(d, Item { keep: false, ..item.clone() });
        d.s.notice = Some(Notice::KeepFailed {
            id: item.id.clone(),
            title: item.song.title.clone(),
            code: KEEP_FAILED.into(),
            until: d.now + lengthened(NOTICE_MS),
        });
        return;
    }
    let mut item = item.clone();
    if before.is_none() {
        d.s.wrong.insert(item.id.clone(), job.clone());
        d.s.notice = Some(Notice::WrongFile {
            id: Some(item.id.clone()),
            title: Some(item.song.title.clone()),
            until: d.now + lengthened(NOTICE_MS),
        });
        d.s.undo = None;
        // Asked for by somebody now, which is what has it asked for again the moment its job is gone (`ask_tapped`), whoever lets it go.
        if !item.asked {
            item = Item { asked: true, ..item };
            replace(d, item.clone());
        }
    }
    let playing = item.track.as_ref().is_some_and(|track| d.s.player.current_id.as_deref() == Some(track.id.as_str()));
    if playing || d.s.mending.contains(&item.id) {
        return;
    }
    d.s.mending.insert(item.id.clone());
    d.fx.push(Effect::Mend { id: item.id.clone(), job_id: job });
}

/// Takes a row out, and whatever was being done for it with it.
fn remove(d: &mut Draft, id: &str) {
    let Some(item) = item_of(&d.s, id).cloned() else { return };
    release(d, &item);
    if let Some(at) = d.s.list.iter().position(|other| other.id == item.id) {
        d.s.list.remove(at);
    } else if let Some(staged) = &mut d.s.staged {
        staged.items.retain(|other| other.id != item.id);
    }
}

/// Brings both lists up to their number from the pool, at the end of each.
///
/// Asked of the pool once for each state of things. A pool with nothing more to give is
/// remembered as dry for the lists as they stand, and is not gone through again at every reading
/// of the queue.
fn fill(d: &mut Draft) {
    let count = d.s.settings.count as usize;
    let have = count_shown(&d.s.list);
    let staged = d.s.staged.as_ref().map_or(count, |staged| count_shown(&staged.items));
    if have >= count && staged >= count {
        return;
    }
    let pool = d.s.pool.clone();
    let away = d.s.away.clone();
    if let Some(dry) = &d.s.dry
        && Arc::ptr_eq(&dry.pool, &pool)
        && Arc::ptr_eq(&dry.away, &away)
        && dry.have == have
        && dry.staged == staged
    {
        return;
    }

    let mut grew = false;
    if have < count {
        let others = d.s.staged.as_ref().map_or_else(Vec::new, |staged| staged.items.clone());
        let more = picks(&d.s, &shown(&d.s.list), count, &others);
        if !more.is_empty() {
            let added = more.len();
            let now = d.now;
            d.s.list.extend(more.into_iter().map(|song| fresh(song, now)));
            grew = true;
            // Short for want of songs, and no longer short.
            if d.s.problem.as_ref().is_some_and(|problem| problem.code == ProblemCode::Exhausted) && have + added >= count {
                d.s.problem = None;
            }
        }
    }
    if d.s.staged.is_some() && staged < count {
        let retained = shown(&d.s.staged.as_ref().unwrap().items);
        let more = picks(&d.s, &retained, count, &d.s.list);
        if !more.is_empty() {
            let now = d.now;
            d.s.staged.as_mut().unwrap().items.extend(more.into_iter().map(|song| fresh(song, now)));
            grew = true;
        }
    }
    if !grew {
        d.s.dry = Some(Dry { pool, away, have, staged });
    }
}

/// Plays the song somebody tapped, if it is ready and they are still waiting.
///
/// They are not, if the player has been given something else since: another queue started from
/// the library while the song was on its way is what they want to hear now, and the song
/// arriving must not take it from them. A queue of Discover's own songs is not "something else" —
/// that is this list playing, and tapping another row of it means play that one.
fn play_intended(d: &mut Draft) {
    let Some(intent) = d.s.intent.clone() else { return };
    let Some(at) = d.s.list.iter().position(|item| item.id == intent.id) else {
        d.s.intent = None;
        return;
    };
    let item = &d.s.list[at];
    if gone(item) || (item.failure.is_some() && !d.s.live.contains_key(&item.id)) {
        d.s.intent = None;
        return;
    }
    let elsewhere = d.s.player.key != intent.queue_key
        && !d.s.player.current_id.as_deref().is_some_and(|id| id.starts_with("discover:"));
    if elsewhere {
        d.s.intent = None;
        return;
    }
    if item.track.is_none() {
        return;
    }
    start(d, at);
}

/// Answers a tap on a song that is not ready with thirty seconds of it, to be heard while it is fetched.
///
/// Asked for and not waited for. Where there turns out to be no preview of the song — none that
/// is certainly the same recording — nothing is said and the tap is what it always was: a row
/// that is on its way. The preview belongs to the tap, and so to `intent`; `settle` ends it
/// whenever the intent is over, which is once for every way that can come about: the song
/// starts, the song fails, the row goes, something else is put on.
///
/// Never with no connection known: there is nothing to play it from.
fn begin_preview(d: &mut Draft, item: &Item) {
    if !previews_on(&d.s.settings) || d.s.network.is_some_and(|network| !network.connected) {
        return;
    }
    d.s.preview = Some(Preview { id: item.id.clone(), phase: PreviewPhase::Finding });
    d.fx.push(Effect::Preview { id: item.id.clone(), song: item.song.clone() });
}

/// Stops the preview there is, if there is one.
fn end_preview(d: &mut Draft) {
    if d.s.preview.is_none() {
        return;
    }
    d.s.preview = None;
    d.fx.push(Effect::StopPreview);
}

/// Hands the player the song at [at] and every ready song after it.
fn start(d: &mut Draft, at: usize) {
    // The song itself, from its start: whatever preview was playing stops first, this song's or another's.
    end_preview(d);
    let mut rows = vec![d.s.list[at].clone()];
    rows.extend(following(&d.s.list, at as isize));
    let tracks: Vec<Track> = rows.into_iter().filter_map(|item| item.track).collect();
    let ids: Vec<String> = tracks.iter().map(|track| track.id.clone()).collect();
    d.fx.push(Effect::Play { tracks });
    d.s.intent = None;
    d.s.offered = ids.iter().cloned().collect();
    // Played from here, so Discover's own again, whoever put them in the queue before.
    for id in &ids {
        d.s.lent.remove(id);
    }
    // As the player will say it is, a moment from now. Said here so that nothing decided before it answers is decided on the old queue.
    d.s.player = Player { current_id: ids.first().cloned(), key: queue_key_of(&ids), queue: ids, playing: true };
}

/// Adds songs that have become ready to the queue Discover is playing from.
///
/// In the order of the list, from the one that is playing. Each file is offered once: one
/// somebody then took out of the queue by hand stays out.
fn append_ready(d: &mut Draft) {
    let at = playing_at(&d.s);
    if at < 0 {
        return;
    }
    // Put on by the player's similar songs, which is choosing what follows it: see `lent`.
    if d.s.player.current_id.as_ref().is_some_and(|current| d.s.lent.contains(current)) {
        return;
    }
    let queued: BTreeSet<&str> = d.s.player.queue.iter().map(String::as_str).collect();
    let tracks: Vec<Track> = following(&d.s.list, at)
        .into_iter()
        .filter_map(|item| item.track)
        .filter(|track| !queued.contains(track.id.as_str()) && !d.s.offered.contains(&track.id))
        .collect();
    if tracks.is_empty() {
        return;
    }
    for track in &tracks {
        d.s.offered.insert(track.id.clone());
    }
    d.fx.push(Effect::Append { tracks });
}

/// Asks for the songs that are to be ready and are not.
///
/// As Discover's own: behind anything a person asked for, after the quiet the queue keeps between
/// its own. And only on the connection the settings allow. Where that is what stops them the
/// reason is kept, to be said once over the list and not on each row, and nothing is asked for:
/// a job that would only fail for want of Wi-Fi is a failure made on purpose.
fn keep_ready(d: &mut Draft) {
    if d.s.paused || !d.s.jobs_read {
        return;
    }
    let rows = wanted(&d.s, d.now);
    if rows.is_empty() {
        d.s.held = None;
        return;
    }
    let Some(network) = d.s.network else { return };
    let held = if !network.connected {
        Some(Held::Connection)
    } else if d.s.settings.wifi_only && !network.wifi {
        Some(Held::Wifi)
    } else {
        None
    };
    d.s.held = held;
    if held.is_some() {
        return;
    }
    for row in rows {
        // The one more try a failed song gets is noted, so that it is the one.
        if row.failure.is_some() && !is_waiting_wifi(&row) {
            replace(d, Item { retried_at: Some(d.now), ..row.clone() });
        }
        let item = item_of(&d.s, &row.id).expect("a song wanted is on a list").clone();
        ask(d, &item, false);
    }
}

/// Whether a song is one to look for ahead: nothing has been done about it, and nothing is being.
fn seekable(s: &State, item: &Item, now: i64) -> bool {
    if item.seen
        || gone(item)
        || item.track.is_some()
        || item.job_id.is_some()
        || item.failure.is_some()
        || item.ahead.is_some()
        || item.asked
        || item.keep
    {
        return false;
    }
    if s.live.contains_key(&item.id) || s.seeking.contains(&item.id) || being_stopped(s, &item.id) {
        return false;
    }
    item.sought_at.is_none_or(|at| now - at >= DAY || now < at)
}

/// Has the videos of the songs nobody has asked for looked for, ahead of anybody asking.
///
/// A tap on a song that is not ready used to begin with a search of YouTube, three seconds of the
/// ten before sound — and now and then ended with "no recording was found" after the wait.
/// Neither need happen at the tap. The search fetches nothing and can be made beforehand: every
/// song on the list that is not ready, not being fetched and not already found is looked for, in
/// the order of the list, and what is found is held. A tap then asks for a download and nothing
/// else, and a song with no recording has been off the list since before anybody tried it.
///
/// After the songs kept ready have been asked for, which are wanted more. A few at a time. The
/// list on show first and a new list in the making after it. Never a song twice: one that has a
/// job of any kind, held or finished or failed, is not looked for, and one whose search came to
/// nothing for a passing reason waits a day. So the whole of it is at most one search for each
/// song that is ever on a list — fewer than the taps it saves would have made, since a tap
/// searched too.
fn find_ahead(d: &mut Draft) {
    if d.s.paused || !d.s.jobs_read {
        return;
    }
    let Some(network) = d.s.network.filter(|network| network.connected) else { return };
    if !FIND_AHEAD_ON_MOBILE_DATA && d.s.settings.wifi_only && !network.wifi {
        return;
    }
    let rows = every_item(&d.s);
    let mut under = rows.iter().filter(|item| item.ahead == Some(Ahead::Seeking) || d.s.seeking.contains(&item.id)).count();
    for item in rows {
        if under >= FIND_AHEAD_AT_ONCE {
            return;
        }
        if !seekable(&d.s, &item, d.now) {
            continue;
        }
        d.s.seeking.insert(item.id.clone());
        // Being looked for again: that it came to nothing before is no longer what is so of it.
        if item.sought_at.is_some() {
            replace(d, Item { sought_at: None, ..item.clone() });
        }
        d.fx.push(Effect::Ask { id: item.id.clone(), song: item.song.clone(), front: false, wifi_only: false, hold: true });
        under += 1;
    }
}

/// What the queue says of a song that is being looked for ahead, or is held.
///
/// Nothing that shows. Waiting, being looked for and found are all the same row to look at: a
/// song nobody has asked for. What it comes to is noted on the song. No recording to be found
/// takes the song off the list at once, with none of the moment a tapped song is given to say so
/// — nobody asked for it, and a row that turned red and vanished by itself would be the list
/// fidgeting. A search that failed for a passing reason, or was stopped, is forgotten until
/// tomorrow, and the song is as it was: tapped, it is looked for then.
fn held_job(d: &mut Draft, item: Item, job: &Value) -> Item {
    let forgotten = |d: &mut Draft, item: Item| {
        retire(d, &[Some(job_id(job))]);
        Item { job_id: None, job_at: None, ahead: None, sought_at: Some(d.now), ..item }
    };
    match status(job) {
        "found" => {
            if item.ahead == Some(Ahead::Found) {
                item
            } else {
                Item { ahead: Some(Ahead::Found), ..item }
            }
        }
        "failed" => {
            let code = error_code(job);
            if (code == Some(NO_MATCH_CODE) || code == Some(NOT_A_SONG)) && !item.seen {
                put_away(d, &item.song, AwayReason::Unmatched);
                // No longer being looked for: its job is over, and there is nothing of it to stop.
                let failure = ItemFailure { code: code.unwrap().to_string(), detail: None, at: d.now, job: Some(job_id(job).into()) };
                return Item { ahead: None, failure: Some(failure), gone_at: Some(d.now), ..item };
            }
            // Any other failure goes the way of one that was stopped.
            forgotten(d, item)
        }
        "cancelled" | "missing" | "done" => forgotten(d, item),
        _ => {
            if item.ahead == Some(Ahead::Seeking) {
                item
            } else {
                Item { ahead: Some(Ahead::Seeking), ..item }
            }
        }
    }
}

/// What the queue says of each song.
///
/// A song's job is the one it was given, or failing that the one the queue has for its recording
/// — which is how a job asked for the moment before the app was closed is found again, never
/// having been written down here. What the job is doing is put in `live`; what it came to is put
/// on the song.
fn read_jobs(d: &mut Draft, jobs: Vec<Value>, paused: bool) {
    let mut by_key: BTreeMap<String, Value> = BTreeMap::new();
    let retired: BTreeSet<&str> = d.s.retired.iter().map(String::as_str).collect();
    let mut word: Vec<String> = Vec::new();
    for job in &jobs {
        word.push(format!(
            "{}:{}:{}:{}:{}",
            js_number(job.get("id")),
            js_number(job.get("status")),
            js_number(job.get("progress")),
            if truthy(job.get("retrying")) { 1 } else { 0 },
            error_code(job).unwrap_or("")
        ));
        let Some(key) = discover_key(job) else { continue };
        if retired.contains(job_id(job)) || !(status(job) == "done" || is_live(job)) {
            continue;
        }
        // The queue's order is oldest first; the newest job for a recording is the one that counts.
        by_key.insert(key.to_string(), job.clone());
    }
    // The last of a job's readings, as the phone's map of them keeps it.
    let by_id = |id: &str| jobs.iter().rev().find(|job| job_id(job) == id).cloned();
    // The queue is read every second while anything at all is being fetched, Discover's or not,
    // and most readings say what the last one said. Such a reading is still gone through below —
    // a job that has been missing for long enough is noticed by the time passing, not by the
    // reading changing — but it is not kept, so that if nothing comes of it the state is the
    // state it was and nobody is told there is anything new.
    let jobs_key = word.join("|");
    if jobs_key != d.s.jobs_key || paused != d.s.paused || !d.s.jobs_read {
        d.s.jobs = jobs.clone();
        d.s.jobs_key = jobs_key;
        d.s.paused = paused;
        d.s.jobs_read = true;
    }

    // A job told to stop that is no longer in the queue, or no longer doing anything, has stopped.
    if !d.s.stopping.is_empty() {
        d.s.stopping.retain(|id, _| by_id(id).is_some_and(|job| is_live(&job)));
    }

    for before in every_item(&d.s) {
        let was = d.s.live.get(&before.id).cloned();
        if was.as_ref().is_some_and(|was| was.pending == Some(true)) || d.s.seeking.contains(&before.id) {
            continue;
        }
        let mut item = before.clone();
        let mut job = item.job_id.as_deref().and_then(by_id);
        if job.is_none()
            && let Some(found) = by_key.get(&item.id)
        {
            job = Some(found.clone());
            item = Item { job_id: Some(job_id(found).to_string()), job_at: Some(d.now), ..item };
        }
        let Some(job) = job else {
            // Asked for a moment ago, and this reading was begun before the queue had made the
            // job. It says nothing about the song, and the song is left exactly as it is — still
            // waiting, to the screen and to the songs kept ready, which would otherwise ask for
            // it a second time.
            if item.job_id.is_some() && d.now - item.job_at.unwrap_or(0) <= GRACE_MS {
                continue;
            }
            // Its job is gone from the queue, and so is the file that went with it.
            if item.job_id.is_some() {
                item = Item { job_id: None, track: None, job_at: None, ..item };
            }
            if item != before {
                replace(d, item.clone());
            }
            set_live(d, &item.id, None);
            continue;
        };

        if truthy(job.get("hold")) || status(&job) == "found" {
            item = held_job(d, item, &job);
            if item != before {
                replace(d, item.clone());
            }
            set_live(d, &item.id, None);
            // Found: on the screen from now, in its turn among the songs this reading has to show.
            if item.ahead == Some(Ahead::Found) && !item.seen && !gone(&item) {
                show(d, &item.id);
            }
            continue;
        }
        // Let go since it was last read: an ordinary download from here on.
        if item.ahead.is_some() {
            item.ahead = None;
        }
        let id = job_id(&job).to_string();
        let file = format!("discover:{id}");
        // Its file is here already, told of by the queue ahead of the queue's own record of it.
        let have = item.track.as_ref().is_some_and(|track| track.id == file);
        // Past the search: its video is known, whatever becomes of the fetching. That is a song that can be shown.
        let found = !video_find(&job) && video_has_id(&job);

        let mut live: Option<Live> = None;
        match status(&job) {
            "queued" => {
                live = Some(Live::waiting(if truthy(job.get("retrying")) {
                    WaitingFor::Retry
                } else if video_find(&job) {
                    WaitingFor::Find
                } else {
                    WaitingFor::Download
                }));
            }
            "finding" => live = Some(Live::bare(Phase::Finding)),
            "preparing" | "downloading" | "converting" | "saving" => {
                if !have {
                    let downloading = status(&job) == "downloading";
                    live = Some(Live {
                        stage: Stage::of(status(&job)),
                        progress: if downloading { job.get("progress").and_then(Value::as_f64) } else { None },
                        ..Live::bare(Phase::Fetching)
                    });
                }
            }
            "cancelling" => live = was.clone(),
            "done" => {
                // Asked for once. A file that was not there is not asked for again at every reading.
                let failed_here = item.failure.as_ref().and_then(|failure| failure.job.as_deref()) == Some(id.as_str());
                if !have && !failed_here {
                    // In, and its file not yet read: the last moment of being fetched.
                    live = Some(Live { stage: Some(Stage::Saving), ..Live::bare(Phase::Fetching) });
                    if !d.s.asking.contains(&id) {
                        d.s.asking.insert(id.clone());
                        d.fx.push(Effect::Track {
                            id: item.id.clone(),
                            job_id: id.clone(),
                            tags: item.song.tags.clone().unwrap_or_default(),
                        });
                    }
                } else if have
                    && let Some(sleeve) = artwork_uri(&job).filter(|uri| uri.starts_with("file://"))
                    && item.track.as_ref().and_then(Track::artwork) != Some(sleeve)
                    && !d.s.repictured.contains(&id)
                {
                    // Its sleeve came after the song did. The track is read again, once, to have it.
                    d.s.repictured.insert(id.clone());
                    d.fx.push(Effect::Track { id: item.id.clone(), job_id: id.clone(), tags: Vec::new() });
                }
            }
            "missing" => {
                if item.failure.as_ref().and_then(|failure| failure.job.as_deref()) != Some(id.as_str()) {
                    item = Item {
                        track: None,
                        failure: Some(ItemFailure { code: FILE_MISSING.into(), detail: None, at: d.now, job: Some(id.clone()) }),
                        ..item
                    };
                }
            }
            "cancelled" => {
                // Stopped by somebody, from the queue's own screen. The row says so and waits to
                // be tapped, for as long as that takes: it is never asked for again by the songs
                // kept ready, which would put back what somebody had taken out.
                item = Item {
                    job_id: None,
                    job_at: None,
                    asked: false,
                    keep: false,
                    failure: Some(ItemFailure { code: STOPPED.into(), detail: None, at: d.now, job: None }),
                    ..item
                };
                retire(d, &[Some(&id)]);
            }
            "failed" => {
                if item.failure.as_ref().and_then(|failure| failure.job.as_deref()) != Some(id.as_str()) {
                    item = failed(d, item, &job, found);
                }
            }
            _ => {}
        }
        // Under way again, so whatever it failed of before is over.
        if live.is_some() && item.failure.is_some() {
            item.failure = None;
        }
        if item != before {
            replace(d, item.clone());
        }
        // Not for a song still being looked for and not yet seen: there is no row for it to be said on.
        set_live(d, &item.id, if item.seen || found { live } else { None });
        if found && !item.seen && !gone(&item) && item_of(&d.s, &item.id).is_some() {
            show(d, &item.id);
        }
    }
}

/// A song's job has failed, for the last time: the queue tries twice itself before it says so,
/// and a job on its second try is `queued` and is not here.
///
/// No recording to be found is not a failure of the download and is not left on the list to be
/// tapped again: the song is put away for a month, the row says so for a moment, and the next
/// best song is at the end of the list already by the time it goes. Waiting for Wi-Fi is not the
/// song's fault either, and is tried again when there is some. Anything else stays on its row, to
/// be tapped or taken off.
fn failed(d: &mut Draft, item: Item, job: &Value, found: bool) -> Item {
    let code = error_code(job).unwrap_or(UNSORTED).to_string();
    let mut failure = ItemFailure { code: code.clone(), detail: None, at: d.now, job: Some(job_id(job).to_string()) };
    if code == UNSORTED {
        // The extractor's last line, as the queue wrote it: absent, null, or the line.
        failure.detail = job.get("error").map(|error| error.as_str().map(str::to_string));
    }
    // The queue would not fetch it on mobile data, so that is what there is, whatever was read of
    // the connection a while ago. Believed at once: the song is wanted again the moment it fails,
    // and asking for it on the strength of a stale reading would fail it again, as fast as the
    // queue could answer.
    if code == WAITING_WIFI {
        d.s.network = Some(Network { connected: d.s.network.is_none_or(|network| network.connected), wifi: false });
    }
    // A song on the screen that fails stays on the screen and says so, whatever it failed of.
    // That includes the two failures that mean "this is not a recording of the song after all" —
    // its video turned out to be a live stream, or was looked for again and not found — which
    // used to take the row away: somebody tapped it, and a row that disappears under a tap is
    // worse than one that says it could not be fetched.
    if item.seen || found {
        return Item { failure: Some(failure), ..item };
    }
    // Nobody has seen it. With no recording it gives its place up, unseen, and the next song is looked for in its stead.
    if code == NO_MATCH_CODE || code == NOT_A_SONG {
        put_away(d, &item.song, AwayReason::Unmatched);
        return Item { failure: Some(failure), gone_at: Some(d.now + NO_MATCH_SHOWN_MS), ..item };
    }
    // Failed while it was still being looked for, for a reason that may pass: forgotten until tomorrow, as a search ahead is.
    retire(d, &[Some(job_id(job))]);
    Item { job_id: None, job_at: None, ahead: None, asked: false, sought_at: Some(d.now), ..item }
}

/// Forgets that looking for the unseen songs came to nothing earlier today, so that they are looked for again now. Answers whether there were any.
fn seek_again(d: &mut Draft) -> bool {
    let mut any = false;
    for item in every_item(&d.s) {
        if item.seen || item.sought_at.is_none() {
            continue;
        }
        replace(d, Item { sought_at: None, ..item });
        any = true;
    }
    any
}

/// Whether the catalogue may be asked now, and if not, what stands in the way.
fn may_build(d: &mut Draft, by_hand: bool) -> bool {
    if d.s.building.is_some() {
        return false;
    }
    if d.s.network.is_some_and(|network| !network.connected) {
        d.s.problem = Some(Problem { code: ProblemCode::Offline, at: d.now, retry_at: None });
        // What is known of the connection may be old. Asked by hand, it is looked at again now, and not in half a minute.
        if by_hand {
            d.fx.push(Effect::Network);
        }
        return false;
    }
    let since = d.now - d.s.attempt_at;
    // A clock put back does not hold it up.
    if since >= 0 && since < if by_hand { BUILD_AGAIN_MS } else { BUILD_EVERY_MS } {
        if by_hand {
            d.s.problem =
                Some(Problem { code: ProblemCode::Throttled, at: d.now, retry_at: Some(d.s.attempt_at + BUILD_AGAIN_MS) });
        }
        return false;
    }
    true
}

fn build(d: &mut Draft, refresh: bool) {
    d.s.building = Some(Building { refresh, done: 0, total: None, label: String::new() });
    d.s.attempt_at = d.now;
    d.s.problem = None;
    d.fx.push(Effect::Build { refresh });
    if refresh {
        let_old_go(d);
    }
}

/// A new list asked for: the songs of the one on show that were only being got ready ahead of
/// anybody wanting them are let go of, being about to go themselves. Not one somebody tapped, is
/// keeping, or the player asked for by name, nor what is playing; and none at all while the list
/// is being played from, whose next few are still wanted (`wanted`).
fn let_old_go(d: &mut Draft) {
    if playing_at(&d.s) >= 0 {
        return;
    }
    let current = d.s.player.current_id.clone().filter(|id| !id.is_empty());
    for item in d.s.list.clone() {
        let Some(job) = item.job_id.clone() else { continue };
        if !d.s.live.contains_key(&item.id) {
            continue;
        }
        if item.asked || item.keep || d.s.keeping.contains(&item.id) || d.s.called.contains(&item.id) {
            continue;
        }
        if current.is_some() && item.track.as_ref().map(|track| &track.id) == current.as_ref() {
            continue;
        }
        stop(d, &job, &item.id);
        retire(d, &[Some(&job)]);
        replace(d, Item { job_id: None, job_at: None, ..item.clone() });
        set_live(d, &item.id, None);
    }
}

/// Problems that asking again would only meet again, until something about the listener has changed.
///
/// Not an empty library. Finding one asks nobody anything, so there is nothing to hold back from,
/// and on a new install it is how the very first look goes: made as the app opens, while the
/// question of whether it may read the music is still on the screen. Held for a day, it told
/// somebody with hundreds of songs to add some music.
const SAME_AGAIN: &[ProblemCode] = &[ProblemCode::Exhausted, ProblemCode::Nothing, ProblemCode::NoTaste];

/// A refresh is due on its day, and only for a list there is: an empty one is filled, which is not the same thing.
fn refresh_due(s: &State, now: i64) -> bool {
    let days = s.settings.refresh_days;
    days > 0 && !s.list.is_empty() && s.staged.is_none() && now - s.refreshed_at >= i64::from(days) * DAY
}

/// What needs the catalogue, if anything does: looked at whenever the app comes to the front, and when the day comes.
fn upkeep(d: &mut Draft) {
    if d.s.building.is_some() || d.s.staged.is_some() {
        return;
    }
    let due = refresh_due(&d.s, d.now);
    let short = count_shown(&d.s.list) < d.s.settings.count as usize;
    if !due && !short {
        return;
    }
    // A catalogue that came back with too little, or with nothing to go on, is not asked again
    // that day by itself: the same question has the same answer. That holds for a refresh that is
    // due as much as for a list that is short — a due refresh that cannot be made stays due, and
    // without this was asked for every quarter of an hour for as long as the app was open, and
    // once more by every run of the task with no screen.
    let since = d.now - d.s.fruitless_at;
    if since >= 0 && since < DAY {
        return;
    }
    if may_build(d, false) {
        build(d, due);
    }
}

/// Jobs of Discover's that no song on either list answers for are stopped, and their files and
/// every other given-up file removed. The player's queue is the engine's to protect: a file still
/// in it is left until it is not.
fn tidy(d: &mut Draft) {
    if !d.s.jobs_read {
        return;
    }
    let items = every_item(&d.s);
    let mine: BTreeSet<String> = items.iter().filter_map(|item| item.job_id.clone()).collect();
    let ids: BTreeSet<String> = items.iter().map(|item| item.id.clone()).collect();
    // In the order they were given up, as the phone's Set keeps it.
    let mut retired: Vec<String> = Vec::new();
    for id in &d.s.retired {
        if !mine.contains(id) && !retired.contains(id) {
            retired.push(id.clone());
        }
    }
    for job in d.s.jobs.clone() {
        let Some(key) = discover_key(&job) else { continue };
        let id = job_id(&job);
        // A song listened to from the Search tab has a key of its own too, and is not Discover's to let go of.
        if video_listen(&job) || mine.contains(id) {
            continue;
        }
        // Asked for a moment ago and not yet answered: its song is on the list and will claim it.
        if ids.contains(key) && (status(&job) == "done" || is_live(&job)) && !retired.iter().any(|other| other == id) {
            continue;
        }
        if !retired.iter().any(|other| other == id) {
            retired.push(id.to_string());
        }
        if is_live(&job) {
            stop(d, id, key);
        }
    }
    if retired != d.s.retired {
        d.s.retired = retired.clone();
    }
    if !retired.is_empty() {
        d.fx.push(Effect::Clean { ids: retired });
    }
}

/// Drops every song that has been put away, and from what has not been shown yet — the pool, a
/// list in the making — everything by an artist nobody wants more of.
///
/// A song of such an artist that is already on show stays where it is until it is taken off or
/// the list is refreshed. Taking an artist out is said of one row, and can be taken back for that
/// row; rows vanishing from elsewhere on the list for it would be neither expected nor undone.
fn prune(d: &mut Draft) {
    let put = |s: &State, song: &Song| s.away.contains(&song.recording_mbid) || s.away.contains(&song_key(song));
    let unwanted = |s: &State, song: &Song| s.hidden.contains(&song.artist_mbid) || put(s, song);
    if d.s.pool.iter().any(|song| unwanted(&d.s, song)) {
        let pool: Vec<Song> = d.s.pool.iter().filter(|song| !unwanted(&d.s, song)).cloned().collect();
        d.s.pool = Arc::new(pool);
    }
    // A row saying its song could not be found was put away by that, and has its moment.
    for item in d.s.list.clone() {
        if !gone(&item) && put(&d.s, &item.song) {
            remove(d, &item.id);
        }
    }
    for item in d.s.staged.as_ref().map_or_else(Vec::new, |staged| staged.items.clone()) {
        if !gone(&item) && unwanted(&d.s, &item.song) {
            remove(d, &item.id);
        }
    }
}

/// A reading of the connection, just made.
///
/// This is the one place a problem of having no connection is taken down: by a reading that says
/// there is one, made after the problem was raised. It used to be taken down by whatever was last
/// known, at the end of every event — and what was last known was nearly always "connected", read
/// when the app came to the front, so the problem was erased in the same breath that raised it
/// and pressing refresh with no connection did nothing at all.
fn connection(d: &mut Draft, network: Option<Network>) {
    let Some(network) = network else { return };
    d.s.network = Some(network);
    if network.connected && d.s.problem.as_ref().is_some_and(|problem| problem.code == ProblemCode::Offline) {
        d.s.problem = None;
    }
}

fn take(d: &mut Draft, event: Event) {
    match event {
        Event::Jobs { jobs, paused } => read_jobs(d, jobs, paused),

        Event::Track { id, job_id, track } => {
            d.s.asking.remove(&job_id);
            let Some(item) = item_of(&d.s, &id).cloned() else { return };
            if item.job_id.as_deref() != Some(job_id.as_str()) {
                return;
            }
            // In, and so no longer a download of anybody's: `asked` is about a job, and this one is over.
            let rest = Item { failure: None, track: None, asked: false, ahead: None, ..item };
            let next = match track {
                Some(track) => Item { track: Some(track), ..rest },
                None => Item {
                    failure: Some(ItemFailure { code: FILE_MISSING.into(), detail: None, at: d.now, job: Some(job_id) }),
                    ..rest
                },
            };
            let id = next.id.clone();
            replace(d, next);
            set_live(d, &id, None);
        }

        Event::Asked { id, job_id, hold } => {
            let item = item_of(&d.s, &id).cloned();
            if hold {
                d.s.seeking.remove(&id);
                // Asked for in earnest while this was on its way: the answer to that asking is the one that counts.
                if let Some(item) = &item
                    && (item.asked || d.s.live.contains_key(&item.id) || item.track.is_some())
                {
                    return;
                }
            }
            let Some(item) = item else {
                // Taken off the list while the queue was being asked: the job is nobody's.
                stop(d, &job_id, &id);
                retire(d, &[Some(&job_id)]);
                return;
            };
            if let Some(old) = &item.job_id
                && *old != job_id
            {
                retire(d, &[Some(old)]);
            }
            // The same job is a song that was ready all along and is answered with what it has.
            let answered = if item.job_id.as_deref() == Some(job_id.as_str()) {
                Item { job_at: Some(d.now), ..item.clone() }
            } else {
                Item { track: None, job_id: Some(job_id), job_at: Some(d.now), ..item.clone() }
            };
            let answered = if hold { Item { ahead: Some(answered.ahead.unwrap_or(Ahead::Seeking)), ..answered } } else { answered };
            replace(d, answered);
            if let Some(live) = d.s.live.get(&item.id).cloned() {
                set_live(d, &item.id, Some(Live { pending: Some(false), ..live }));
            }
        }

        Event::AskFailed { id, code, detail, hold } => {
            let item = item_of(&d.s, &id).cloned();
            if hold {
                // Nobody asked for it, so there is nothing to say on its row. Not tried again today.
                d.s.seeking.remove(&id);
                if let Some(item) = item
                    && !item.asked
                    && !d.s.live.contains_key(&item.id)
                {
                    replace(d, Item { sought_at: Some(d.now), ..item });
                }
                return;
            }
            let Some(item) = item else { return };
            set_live(d, &item.id, None);
            replace(d, Item { failure: Some(ItemFailure { code, detail, at: d.now, job: None }), ..item });
        }

        Event::Play { id } => {
            let Some(at) = d.s.list.iter().position(|item| item.id == id) else { return };
            let item = d.s.list[at].clone();
            // Nor a song that is not on the screen: there is no row to have tapped.
            if gone(&item) || !item.seen {
                return;
            }
            // Ready: sound, and nothing asked of anybody first.
            if item.track.is_some() {
                return start(d, at);
            }
            // Tapped again while its preview is playing: that is "stop this". The preview stops;
            // the song goes on being fetched and starts when it is in, as it would have. (Tapped
            // once more, it is previewed again.)
            let had_preview = d.s.preview.clone();
            if had_preview.as_ref().is_some_and(|preview| preview.id == item.id) {
                return end_preview(d);
            }
            d.s.intent = Some(Intent { id: item.id.clone(), queue_key: d.s.player.key.clone() });
            ask(d, &item, true);
            // Another row's preview, if there was one, is replaced by this one: the queue plays one at a time.
            if had_preview.is_some() {
                end_preview(d);
            }
            let now = item_of(&d.s, &item.id).cloned().unwrap_or(item);
            begin_preview(d, &now);
        }

        Event::Previewed { id, state } => {
            // About a preview that has been stopped or replaced since: nothing to do with the one there is now.
            if d.s.preview.as_ref().map(|preview| preview.id.as_str()) != Some(id.as_str()) {
                return;
            }
            if state == PreviewState::Playing {
                d.s.preview = Some(Preview { id, phase: PreviewPhase::Playing });
            } else {
                // Over by itself, or never there. The song is still on its way and the row says so.
                d.s.preview = None;
            }
        }

        // Nothing shows a preview outside the app, so nothing could stop one there: it does not outlive the screen.
        Event::Background => end_preview(d),

        Event::Keep { id } => {
            let Some(item) = d.s.list.iter().find(|other| other.id == id).cloned() else { return };
            if gone(&item) || !item.seen || item.keep {
                return;
            }
            replace(d, Item { keep: true, ..item.clone() });
            if item.track.is_none() {
                let now = item_of(&d.s, &item.id).cloned().expect("the song kept is on the list");
                ask(d, &now, true);
            }
        }

        Event::Kept { id } => {
            let item = item_of(&d.s, &id).cloned();
            d.s.keeping.remove(&id);
            let Some(item) = item else { return };
            put_away(d, &item.song, AwayReason::Saved);
            // The file stays for as long as the player has it queued: a kept song may finish playing.
            remove(d, &item.id);
            d.s.notice = Some(Notice::Kept {
                id: Some(item.id.clone()),
                title: Some(item.song.title.clone()),
                until: d.now + lengthened(NOTICE_MS),
            });
            d.s.undo = None;
        }

        Event::KeepFailed { id, code } => {
            let item = item_of(&d.s, &id).cloned();
            d.s.keeping.remove(&id);
            let Some(item) = item else { return };
            replace(d, Item { keep: false, ..item.clone() });
            d.s.notice =
                Some(Notice::KeepFailed { id: item.id, title: item.song.title, code, until: d.now + lengthened(NOTICE_MS) });
        }

        Event::Mended { id, job_id, removed } => {
            // Let go: the song has no file and no job now, and is asked for again at once, still
            // pressed keep on (see `ask_tapped`). Not let go — the queue found it in the player's
            // queue after all — and it stays as it is; the mending when the app next comes to
            // the front lets go of it, and the song is asked for again when its job is read as gone.
            let Some(item) = item_of(&d.s, &id).cloned() else { return };
            if !removed || item.job_id.as_deref() != Some(job_id.as_str()) {
                return;
            }
            let id = item.id.clone();
            replace(d, Item { job_id: None, track: None, job_at: None, ..item });
            set_live(d, &id, None);
        }

        Event::Exclude { id, artist } => {
            let Some(index) = d.s.list.iter().position(|item| item.id == id) else { return };
            let item = d.s.list[index].clone();
            if gone(&item) || !item.seen {
                return;
            }
            put_away(d, &item.song, AwayReason::Blocked);
            if artist {
                d.fx.push(Effect::HideArtist { song: item.song.clone() });
                d.s.hidden.insert(item.song.artist_mbid.clone());
            }
            if let Some(track) = &item.track {
                d.fx.push(Effect::Dequeue { track_ids: vec![track.id.clone()] });
            }
            let before: BTreeSet<String> = d.s.list.iter().map(|other| other.id.clone()).collect();
            remove(d, &item.id);
            if artist {
                prune(d);
            }
            fill(d);
            let filler = d.s.list.iter().find(|other| !before.contains(&other.id)).map(|other| other.id.clone());
            let until = d.now + lengthened(UNDO_MS);
            d.s.notice = Some(Notice::Excluded {
                id: item.id.clone(),
                title: item.song.title.clone(),
                artist: if artist { Some(item.song.artist.clone()) } else { None },
                until,
            });
            d.s.undo = Some(Undo { item, index, artist, filler, until });
        }

        Event::Undo => {
            let Some(undo) = d.s.undo.clone() else { return };
            let song = undo.item.song.clone();
            d.fx.push(Effect::Allow { id: song.recording_mbid.clone() });
            let key = song_key(&song);
            d.s.away = without(&d.s.away, &[&song.recording_mbid, &key]);
            d.s.undo = None;
            d.s.dry = None;
            if undo.artist {
                d.fx.push(Effect::ShowArtist { artist_mbid: song.artist_mbid.clone() });
                d.s.hidden.remove(&song.artist_mbid);
            }
            // Its file is still there if nothing has been tidied since, and then it is ready as it was.
            let mut back = undo.item.clone();
            match &back.job_id {
                Some(job) if back.track.is_some() && d.s.retired.contains(job) => {
                    let job = job.clone();
                    d.s.retired.retain(|id| *id != job);
                }
                _ => back = Item { job_id: None, job_at: None, track: None, ahead: None, ..back },
            }
            let clean = Item { keep: false, failure: None, ..back };
            // Back where it was. The song that took its place gives the place up, unless something has been done with it since.
            if let Some(filler) = undo.filler.as_ref().and_then(|filler| d.s.list.iter().find(|item| item.id == *filler)).cloned()
                && filler.job_id.is_none()
                && filler.track.is_none()
                && !d.s.live.contains_key(&filler.id)
                && count_shown(&d.s.list) >= d.s.settings.count as usize
            {
                remove(d, &filler.id);
            }
            let at = undo.index.min(d.s.list.len());
            let restored = Notice::Restored {
                id: Some(clean.id.clone()),
                title: Some(song.title.clone()),
                until: d.now + lengthened(NOTICE_MS),
            };
            d.s.list.insert(at, clean);
            d.s.notice = Some(restored);
        }

        Event::Allow { id, key } => {
            // Allowed again from the list of excluded songs, long after: it may be recommended, and is not put back anywhere.
            d.fx.push(Effect::Allow { id: id.clone() });
            d.s.away = without(&d.s.away, &[&id, &key]);
            d.s.dry = None;
        }

        Event::Refresh => {
            // Pressed again while the new list is being got ready: it is wanted now, as far as it has got — if it has got anywhere.
            if let Some(staged) = d.s.staged.clone() {
                seek_again(d);
                if !seen_of(&staged.items).is_empty() {
                    swap(d);
                }
                return;
            }
            if may_build(d, true) {
                let refresh = !d.s.list.is_empty();
                build(d, refresh);
            }
        }

        Event::FindMore => {
            // Songs that are chosen and could not be confirmed are the first thing "find more"
            // means: they are looked for again now, and the catalogue is only asked where the list
            // is short of songs to look for.
            if seek_again(d) && count_shown(&d.s.list) >= d.s.settings.count as usize {
                return;
            }
            if may_build(d, true) {
                build(d, false);
            }
        }

        Event::Dismiss { what } => match what {
            Dismissed::Problem => d.s.problem = None,
            Dismissed::Notice => {
                d.s.notice = None;
                d.s.undo = None;
            }
        },

        Event::Maintain { network, away, hidden } => {
            d.s.away = away;
            d.s.hidden = hidden;
            d.s.dry = None;
            connection(d, network);
            prune(d);
            fill(d);
            upkeep(d);
            tidy(d);
        }

        Event::Network { network } => {
            connection(d, network);
            // Back, perhaps, and then whatever was waiting for it is seen to.
            fill(d);
            upkeep(d);
        }

        Event::Cleaned { removed } => {
            if d.s.retired.iter().any(|id| removed.contains(id)) {
                d.s.retired.retain(|id| !removed.contains(id));
            }
        }

        Event::BuildProgress { label, done, total } => {
            let Some(building) = &mut d.s.building else { return };
            building.label = label;
            if let Some(done) = done {
                building.done = done;
            }
            if total.is_some() {
                building.total = total;
            }
        }

        Event::Built { refresh, pool } => built(d, refresh, pool),

        Event::BuildFailed { code } => {
            d.s.building = None;
            d.s.problem = Some(Problem { code, at: d.now, retry_at: None });
            if SAME_AGAIN.contains(&code) {
                d.s.fruitless_at = d.now;
            }
            // Nor the quarter of an hour between two askings, for the same reason: the catalogue was never asked.
            if code == ProblemCode::NoLibrary {
                d.s.attempt_at = 0;
            }
            // No connection, whatever was read of it a while ago. Believed, as a download refused
            // for want of Wi-Fi is: the next asking is then answered at once and truthfully, and
            // the connection is looked at again until it is back.
            if code == ProblemCode::Offline {
                d.s.network = Some(Network { connected: false, wifi: false });
                d.s.network_at = None;
            }
        }

        Event::Settings { value } => configure(d, value),

        Event::Player { current_id, queue, playing } => {
            // The same queue as last told is the same key, not written out again.
            let key = queue_key_of(&queue);
            let same = key == d.s.player.key && current_id == d.s.player.current_id && playing == d.s.player.playing;
            // The app's own player has been started by somebody. It takes the speaker from the preview for that; this is the same said here.
            if playing && !d.s.player.playing && d.s.preview.as_ref().is_some_and(|preview| preview.phase == PreviewPhase::Playing)
            {
                end_preview(d);
            }
            if !same {
                d.s.player = Player { current_id: current_id.clone(), queue, key, playing };
            }
            let Some(current) = current_id.filter(|id| !id.is_empty()) else { return };
            if !playing {
                return;
            }
            let item = every_item(&d.s).into_iter().find(|other| other.track.as_ref().is_some_and(|track| track.id == current));
            if let Some(item) = item
                && item.heard_at.is_none()
            {
                replace(d, Item { heard_at: Some(d.now), ..item });
            }
        }

        Event::Call { songs } => call(d, &songs),

        Event::Lend { track_ids } => {
            if track_ids.is_empty() {
                return;
            }
            // Offered, as well: a file the player was given is not then added again from here.
            for id in track_ids {
                d.s.lent.insert(id.clone());
                d.s.offered.insert(id);
            }
        }

        Event::Grown { pool } => {
            // Not into a pool that is being made again this moment: the new pool will be the whole of it.
            if d.s.building.is_some() {
                return;
            }
            let mut have: BTreeSet<String> =
                d.s.pool.iter().flat_map(|song| [song.recording_mbid.clone(), song_key(song)]).collect();
            let mut more = Vec::new();
            for song in pool {
                let key = song_key(&song);
                if have.contains(&song.recording_mbid) || have.contains(&key) {
                    continue;
                }
                have.insert(song.recording_mbid.clone());
                have.insert(key.clone());
                if !d.s.hidden.contains(&song.artist_mbid) && !d.s.away.contains(&song.recording_mbid) && !d.s.away.contains(&key) {
                    more.push(song);
                }
            }
            if !more.is_empty() && d.s.pool.len() < POOL_MOST {
                let mut pool = d.s.pool.as_ref().clone();
                pool.extend(more);
                pool.truncate(POOL_MOST);
                d.s.pool = Arc::new(pool);
                d.s.dry = None;
            }
        }

        Event::Tick => {
            if d.s.network_at.is_some_and(|at| at <= d.now) {
                d.fx.push(Effect::Network);
                d.s.network_at = Some(d.now + NETWORK_EVERY_MS);
            }
            // Filled from the pool first: a list is only short if the pool cannot make it up.
            fill(d);
            upkeep(d);
        }
    }
}

/// How many rows the list may run to beyond its number to make room for songs the player's
/// similar songs brought onto it. Past this, the oldest of those that have been heard, and are no
/// longer in the queue, give their places up.
pub const CALLED_ROOM: usize = 10;

/// As large as the pool is allowed to grow by songs gathered for the player. A built pool is several hundred.
pub const POOL_MOST: usize = 1500;

/// The player's similar songs wants these songs ready.
///
/// A song on the list already is only marked as wanted, and is fetched in its turn (see
/// `wanted`). One that is still in the pool is brought onto the end of the list first, unseen, as
/// a song that is chosen and not yet confirmed: it is looked for and fetched in the one job, and
/// shown once found, like any other song on the list — so that once it plays, the player can
/// offer to keep it or exclude it as it does for every Discover song.
///
/// Such songs are the first to go when the list has run [CALLED_ROOM] past its number (see
/// `make_room`): one heard, and no longer in the queue, is put away as a song heard from a list
/// is when the list is refreshed. Songs put away or by an artist nobody wants are never brought on.
fn call(d: &mut Draft, songs: &[Song]) {
    let asked: BTreeSet<String> = songs.iter().map(|song| song.recording_mbid.clone()).collect();
    let mut ids: Vec<String> = Vec::new();
    for song in songs {
        let id = &song.recording_mbid;
        if item_of(&d.s, id).is_some() {
            ids.push(id.clone());
            continue;
        }
        if d.s.away.contains(id) || d.s.away.contains(&song_key(song)) || d.s.hidden.contains(&song.artist_mbid) {
            continue;
        }
        if !make_room(d, &asked) {
            break;
        }
        let item = Item { called: true, ..fresh(song.clone(), d.now) };
        d.s.list.push(item);
        ids.push(id.clone());
    }
    d.s.called = ids.into_iter().collect();
}

/// Makes room for one more called song, where the list has run to its limit. Answers whether there is room.
///
/// First to go is a song brought on for the player that is not asked for now, that nobody has
/// seen and nothing has been started for — it was never on the screen, so it leaves no gap there.
/// Then one that has been heard and is no longer in the queue. A song in [asked] stays, and so
/// does one somebody pressed keep on.
fn make_room(d: &mut Draft, asked: &BTreeSet<String>) -> bool {
    let limit = d.s.settings.count as usize + CALLED_ROOM;
    while d.s.list.len() >= limit {
        let queued: BTreeSet<&str> = d.s.player.queue.iter().map(String::as_str).collect();
        let spare = |item: &Item| {
            item.called
                && !asked.contains(&item.id)
                && !item.keep
                && !d.s.keeping.contains(&item.id)
                && !item.track.as_ref().is_some_and(|track| queued.contains(track.id.as_str()))
        };
        // Not one already being looked for or fetched: that would be work thrown away for a song that may yet be wanted.
        let unseen = d
            .s
            .list
            .iter()
            .find(|item| {
                spare(item) && !item.seen && item.job_id.is_none() && !d.s.live.contains_key(&item.id) && !d.s.seeking.contains(&item.id)
            })
            .map(|item| item.id.clone());
        if let Some(unseen) = unseen {
            remove(d, &unseen);
            continue;
        }
        let Some(spent) = d.s.list.iter().find(|item| spare(item) && item.heard_at.is_some()).cloned() else { return false };
        put_away(d, &spent.song, AwayReason::Played);
        remove(d, &spent.id);
    }
    true
}

/// The catalogue has come back with a pool.
///
/// For a list being filled, that is all: the pool is kept and the list takes what it lacks from
/// it. For a refresh the pool has to be able to make a new list — a whole one, or at least as long
/// as the one it would replace — or the old list stays and the reason is said. A new list that can
/// be made is shown at once where nothing is fetched ahead, or where there is no list to go on
/// showing; otherwise it is got ready behind the old one.
fn built(d: &mut Draft, refresh: bool, pool: Vec<Song>) {
    let usable: Vec<Song> = pool
        .into_iter()
        .filter(|song| {
            !d.s.hidden.contains(&song.artist_mbid) && !d.s.away.contains(&song.recording_mbid) && !d.s.away.contains(&song_key(song))
        })
        .collect();
    d.s.building = None;
    d.s.pool = Arc::new(usable);
    d.s.dry = None;
    d.s.problem = None;
    d.s.fruitless_at = 0;
    let count = d.s.settings.count as usize;
    if !refresh {
        fill(d);
        if d.s.refreshed_at == 0 && !d.s.list.is_empty() {
            d.s.refreshed_at = d.now;
        }
        if count_shown(&d.s.list) < count {
            d.s.problem = Some(Problem { code: ProblemCode::Exhausted, at: d.now, retry_at: None });
            d.s.fruitless_at = d.now;
        }
        return;
    }
    let old = count_shown(&d.s.list);
    let songs = picks(&d.s, &[], count, &d.s.list);
    if songs.len() < count.min(if old == 0 { 1 } else { old }) {
        d.s.problem = Some(Problem { code: ProblemCode::Exhausted, at: d.now, retry_at: None });
        d.s.fruitless_at = d.now;
        return;
    }
    let now = d.now;
    d.s.staged = Some(Staged { items: songs.into_iter().map(|song| fresh(song, now)).collect(), since: now });
    if old == 0 {
        swap(d);
    }
}

/// The settings were changed.
///
/// A shorter list loses its last rows and a longer one is filled, at the end either way. A change
/// to what is fetched ahead, or on what connection, stops Discover's own jobs that have not begun:
/// they were asked for under the old rule, and the next pass asks again under the new one for
/// whichever of them are still wanted. A job somebody tapped is theirs and is left.
///
/// A new list in the making is kept through all of it, trimmed or filled like the one on show.
fn configure(d: &mut Draft, value: DiscoverSettings) {
    let before = d.s.settings.clone();
    d.s.settings = value.clone();
    d.s.dry = None;
    if !previews_on(&value) {
        end_preview(d);
    }
    if value.count < before.count {
        let count = value.count as usize;
        // Not a song somebody pressed keep on: that one stays until it is in the library, wherever on the list it is.
        for item in shown(&d.s.list).into_iter().skip(count) {
            if !(item.keep || d.s.keeping.contains(&item.id)) {
                remove(d, &item.id);
            }
        }
        if let Some(staged) = d.s.staged.clone() {
            for item in shown(&staged.items).into_iter().skip(count) {
                remove(d, &item.id);
            }
        }
    }
    if value.ready != before.ready || value.wifi_only != before.wifi_only {
        for item in every_item(&d.s) {
            let Some(live) = d.s.live.get(&item.id) else { continue };
            if live.phase != Phase::Waiting || live.pending == Some(true) || item.asked {
                continue;
            }
            let Some(job) = item.job_id.clone() else { continue };
            stop(d, &job, &item.id);
            retire(d, &[Some(&job)]);
            let id = item.id.clone();
            replace(d, Item { job_id: None, job_at: None, ..item });
            set_live(d, &id, None);
        }
        // Songs that only waited for Wi-Fi wait for the new rule's answer instead.
        for item in every_item(&d.s) {
            if !is_waiting_wifi(&item) {
                continue;
            }
            replace(d, Item { failure: None, ..item });
        }
    }
    fill(d);
    upkeep(d);
}

/// Which of the three things that are written down differ between two states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unwritten {
    pub list: bool,
    pub pool: bool,
    pub settings: bool,
}

/// Which of the three things that are written down differ between two states.
///
/// So a download's percentage writes nothing, a song becoming ready writes the list and not the
/// pool, and the pool — every song the catalogue came back with — is written when the catalogue
/// is asked and at no other time: it is the very pool it was until then.
pub fn unwritten(now: &State, was: &State) -> Unwritten {
    Unwritten {
        pool: !Arc::ptr_eq(&now.pool, &was.pool),
        list: now.list != was.list
            || now.staged != was.staged
            || now.refreshed_at != was.refreshed_at
            || now.retired != was.retired
            || now.attempt_at != was.attempt_at
            || now.problem != was.problem
            || now.fruitless_at != was.fruitless_at,
        settings: now.settings != was.settings,
    }
}

/// What is so after [event], and what is to be done about it. A state nothing happened to is handed back equal to what came.
pub fn reduce(state: &State, event: Event, now: i64) -> (State, Vec<Effect>) {
    let mut d = Draft { s: state.clone(), fx: Vec::new(), now };
    take(&mut d, event);
    settle(&mut d);
    (d.s, d.fx)
}

/// When something will next be so by the clock alone: a notice to take down, a row to remove, a
/// new list to stop waiting for, a refresh that falls due, a connection to look at again. None
/// when nothing is waiting on the time.
pub fn wake_at(s: &State, now: i64) -> Option<i64> {
    let mut times: Vec<i64> = Vec::new();
    if let Some(notice) = &s.notice {
        times.push(notice.until());
    }
    if let Some(undo) = &s.undo {
        times.push(undo.until);
    }
    if let Some(at) = s.problem.as_ref().and_then(|problem| problem.retry_at) {
        times.push(at);
    }
    let items = every_item(s);
    times.extend(items.iter().filter_map(|item| item.gone_at));
    if let Some(staged) = &s.staged {
        times.push(staged.since + STAGE_WAIT_MS);
    }
    if let Some(at) = s.network_at {
        times.push(at);
    }
    if s.settings.refresh_days > 0 && !s.list.is_empty() && s.staged.is_none() && s.building.is_none() {
        times.push(
            (s.refreshed_at + i64::from(s.settings.refresh_days) * DAY).max(s.attempt_at + BUILD_EVERY_MS).max(s.fruitless_at + DAY),
        );
    }
    // A list short of what was asked for, a build having failed or come back with too few: asked
    // again when the next asking is allowed, and not left empty until the app is next brought to
    // the front. One that came back with nothing to go on waits its day, as `upkeep` has it.
    if s.staged.is_none() && s.building.is_none() && count_shown(&s.list) < s.settings.count as usize && s.attempt_at > 0 {
        times.push((s.attempt_at + BUILD_EVERY_MS).max(s.fruitless_at + DAY));
    }
    // A song whose search ahead came to nothing is looked for again a day on.
    for item in &items {
        if let Some(at) = item.sought_at
            && item.job_id.is_none()
            && item.track.is_none()
        {
            times.push(at + DAY);
        }
    }
    // A failed song's one more try, when the songs kept ready would make it.
    if s.settings.ready > 0 {
        for item in &items {
            if let Some(failure) = &item.failure
                && item.track.is_none()
                && !lasting(&failure.code)
                && item.retried_at.is_none()
            {
                times.push(failure.at + RETRY_AFTER_MS);
            }
        }
    }
    // Only what is still to come. Whatever is past was seen to when it passed, or could not be,
    // and is not asked after again and again. The one thing that may be past and still wanted is
    // the look at the connection, put off by a computer that slept through its time: that is for now.
    if s.network_at.is_some_and(|at| at <= now) {
        return Some(now);
    }
    times.into_iter().filter(|time| *time > now).min()
}

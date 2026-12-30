//! What plays on each device, and playing handed between them (docs/sync-protocol.md §7.2–§7.3,
//! phase 3): this device's playing as the window tells it (`Playing`, local song
//! ids) made into a `now` frame by sids; the other device's `now` as it came (`Now`), where its
//! song is in it now on this device's clock; and what the other device asks of this one (`do`),
//! read into a `Command`. The connection sends and hears these (session.rs); the window plays.
//! Both at once (`together`, §7.3, agreed with the phone): the phone does the clock's
//! work and puts right any drift; this device starts where and when it is told, less its own
//! output latency (`Together::begin`), joins a song it already plays only where it is more than
//! [DRIFT_MS] out, and says its output latency (`latency_frame`).

use std::collections::HashMap;

use rusqlite::Connection;
use serde_json::{Value, json};

use super::{Me, songs};
use crate::trim::Trim;

/// The most sids a `now` names, from the song playing onward (§7.2: a shuffled library of ten
/// thousand would otherwise go every five seconds).
pub const WINDOW: usize = 200;
/// How often `now` is sent again while something plays (§7.2).
pub const EVERY_MS: i64 = 5000;
/// How far from where it is told to be at the start a song already playing here may be before
/// it is moved there (§7.3, joining what plays here).
pub const DRIFT_MS: i64 = 40;
/// How far the output latency moves before it is said again (§7.1: a route changing, Bluetooth
/// on or off, moves it by a hundred ms and more; a card's own reading wavers by a few).
pub const LATENCY_STEP_MS: i64 = 15;

/// What this device plays, as the window tells it: its own song ids.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Playing {
    /// The song in the player, none where nothing is.
    pub track: Option<String>,
    /// Where it is in it, in ms, at [at] (this device's ms).
    pub pos: i64,
    pub at: i64,
    pub playing: bool,
    pub speed: f64,
    /// The queue from the song playing onward, that song first; at most [WINDOW].
    pub queue: Vec<String>,
    pub title: String,
    pub artist: Option<String>,
    /// The hash of the playing song's own picture where it has one kept (§7.2 `cover_hash`), for
    /// a device that lacks the song to show its cover.
    pub cover_hash: Option<String>,
    /// How long the song is, in ms (§7.2 `dur`): for the other side's seek bar where it lacks
    /// the song.
    pub dur: Option<i64>,
    /// The songs of the queue that are trimmed (§5.4), the one playing as it is being played.
    pub trims: HashMap<String, Trim>,
}

impl Playing {
    /// Where the song is at [now]: on from [pos] by the time since, at its speed, while it plays.
    pub fn pos_at(&self, now: i64) -> i64 {
        if self.playing { self.pos + ((now - self.at).max(0) as f64 * self.speed.max(0.)) as i64 } else { self.pos }
    }
}

/// [queue] from [at] onward, at most [WINDOW] of it (§7.2: index 0).
pub fn window_of<T: Clone>(queue: &[T], at: usize) -> Vec<T> {
    queue.iter().skip(at).take(WINDOW).cloned().collect()
}

/// The `now` frame of [playing] at [now], its songs by their sids (each given one as needed,
/// with its `song.about`, by [me]); this device named [device]. `{"t":"now","sid":null}` where
/// nothing is in the player.
pub fn frame(db: &Connection, me: &Me, playing: Option<&Playing>, device: &str, now: i64) -> rusqlite::Result<Value> {
    let Some(playing) = playing.filter(|playing| playing.track.is_some()) else {
        return Ok(json!({"t": "now", "sid": null, "device": device}));
    };
    let work = crate::db::work(db)?;
    let mut queue = Vec::new();
    let mut trims = serde_json::Map::new();
    for track in playing.queue.iter().take(WINDOW) {
        let sid = songs::sid_of(&work, me, track)?;
        if let Some(trim) = playing.trims.get(track) {
            trims.insert(sid.clone(), trim.json());
        }
        queue.push(sid);
    }
    let sid = match playing.track.as_deref() {
        Some(track) if playing.queue.first().map(String::as_str) == Some(track) => queue[0].clone(),
        Some(track) => songs::sid_of(&work, me, track)?,
        None => unreachable!(),
    };
    work.commit()?;
    // A start set ahead (playing together, §7.3) says where it will be at that moment: `at`
    // after now, which the phone reads as it reads any `at` (pos + now − at).
    let mut frame = json!({
        "t": "now",
        "sid": sid,
        "pos": playing.pos_at(now),
        "at": playing.at.max(now),
        "playing": playing.playing,
        "speed": playing.speed,
        "queue": queue,
        "index": 0,
        "title": playing.title,
        "artist": playing.artist,
        "device": device,
    });
    // Said only where there is one: optional in the frame (§7.2).
    if let Some(hash) = playing.cover_hash.as_deref().filter(|hash| super::files::is_hash(hash)) {
        frame["cover_hash"] = json!(hash);
    }
    if let Some(dur) = playing.dur.filter(|dur| *dur > 0) {
        frame["dur"] = json!(dur);
    }
    if !trims.is_empty() {
        frame["trims"] = Value::Object(trims);
    }
    Ok(frame)
}

/// What the other device plays, as its `now` said it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Now {
    /// None: nothing is in its player.
    pub sid: Option<String>,
    pub pos: i64,
    /// The other device's ms when [pos] was true; read on this device's clock (§7.2).
    pub at: i64,
    pub playing: bool,
    pub speed: f64,
    pub queue: Vec<String>,
    pub index: usize,
    pub title: String,
    pub artist: Option<String>,
    pub device: Option<String>,
    /// Its song's own picture by hash, where it has one (§7.2): fetched by it where this device
    /// lacks the song, for the strip to show.
    pub cover_hash: Option<String>,
    /// How long its song is, in ms, where it said (§7.2 `dur`).
    pub dur: Option<i64>,
    /// What it plays of the songs of its queue, by sid, where not the whole (§5.4).
    pub trims: HashMap<String, Trim>,
}

/// The `trims` of a frame (§5.4): by sid, each as it was said.
pub fn trims_of(said: &Value) -> HashMap<String, Trim> {
    said["trims"].as_object().into_iter().flatten().filter_map(|(sid, trim)| Some((sid.clone(), Trim::read(trim)?))).collect()
}

impl Now {
    pub fn read(said: &Value) -> Now {
        let text = |key: &str| said[key].as_str().filter(|text| !text.is_empty()).map(str::to_string);
        Now {
            sid: text("sid"),
            pos: said["pos"].as_f64().unwrap_or(0.).max(0.) as i64,
            at: said["at"].as_f64().unwrap_or(0.) as i64,
            playing: said["playing"].as_bool().unwrap_or(false),
            speed: said["speed"].as_f64().filter(|speed| *speed > 0.).unwrap_or(1.),
            queue: said["queue"].as_array().map(|queue| queue.iter().filter_map(|sid| sid.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            index: said["index"].as_u64().unwrap_or(0) as usize,
            title: text("title").unwrap_or_default(),
            artist: text("artist"),
            device: text("device"),
            cover_hash: text("cover_hash").filter(|hash| super::files::is_hash(hash)).map(|hash| hash.to_ascii_lowercase()),
            dur: said["dur"].as_f64().filter(|dur| *dur > 0.).map(|dur| dur as i64),
            trims: trims_of(said),
        }
    }

    /// Whether something plays there now: a song in its player, not paused.
    pub fn is_playing(&self) -> bool {
        self.playing && self.sid.is_some()
    }

    /// Where its song is at [now] on this device's clock: [pos], on by `now − at` (never below
    /// nothing) at its speed while it plays (§7.2, until the shared clock of §7.1 is built).
    pub fn pos_at(&self, now: i64) -> i64 {
        if self.playing { self.pos + ((now - self.at).max(0) as f64 * self.speed) as i64 } else { self.pos }
    }

    /// Its queue from its song onward, that song first: the window of §7.2 (index 0), or a whole
    /// queue with the index elsewhere; the song alone where the queue does not hold it.
    pub fn onward(&self) -> Vec<String> {
        let Some(sid) = &self.sid else { return Vec::new() };
        if self.queue.get(self.index) == Some(sid) {
            return self.queue[self.index..].to_vec();
        }
        vec![sid.clone()]
    }
}

/// Where a song shall be put into the queue (`queue.add`'s `where`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    Next,
    End,
}

/// What the other device asks of this one (§7.3), the songs it names found here.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    /// To [ms] into the song playing.
    Seek(i64),
    /// The volume, 0–1.
    Volume(f64),
    /// Songs into the queue; those not here are none.
    QueueAdd { tracks: Vec<Option<String>>, put: Put },
    /// "Continue on the computer": these songs played here from [index], at [pos].
    PlayThese(Handed),
    /// "Continue there": this device's final `now`, it pauses, and answers `given`.
    HandGive,
    /// Both at once (§7.3 `together`): its song played here at a moment set on this clock.
    Together(Together),
    /// Playing together ended by the other device (`apart`).
    Apart,
    /// Both devices, one control (§7.4): the phone asks to be linked, what it plays going on.
    Link,
    /// The link let go by the other device.
    Unlink,
}

/// What a `do` this device sends says (§7.3): the remote control's own, and `apart`. None for
/// what is only ever heard.
pub fn do_frame(command: &Command) -> Option<Value> {
    let what = match command {
        Command::Play => "play",
        Command::Pause => "pause",
        Command::Next => "next",
        Command::Previous => "previous",
        Command::Apart => "apart",
        Command::Seek(ms) => return Some(json!({"t": "do", "what": "seek", "pos": ms})),
        _ => return None,
    };
    Some(json!({"t": "do", "what": what}))
}

/// The `latency` frame (§7.1): how far behind what it is handed this device's sound is heard.
pub fn latency_frame(ms: i64) -> Value {
    json!({"t": "latency", "ms": ms.max(0)})
}

/// Whether a latency read now is to be said again, [said] the last said: the first known, or
/// moved by [LATENCY_STEP_MS] or more.
pub fn latency_moved(said: Option<i64>, now: Option<i64>) -> bool {
    match (said, now) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(said), Some(now)) => (now - said).abs() >= LATENCY_STEP_MS,
    }
}

/// Both at once, as the other device asked (§7.3 `together`): song [sid] (here [tracks] at
/// [index], none where not here) heard at [pos] ms into it at [start], in ms on this device's
/// clock (the phone has converted it), with its queue from it onward ([sids]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Together {
    pub peer: String,
    pub sid: String,
    pub sids: Vec<String>,
    pub tracks: Vec<Option<String>>,
    pub index: usize,
    pub pos: i64,
    pub start: i64,
}

/// When this device sets its song going, and from where (`Together::begin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Begin {
    /// How long from now, in ms: what is handed on is heard [latency] later.
    pub wait: i64,
    /// Where in the song, in ms.
    pub pos: i64,
}

impl Together {
    /// When and from where to set it going at [now], this device's output [latency] ms behind
    /// what it is handed: at `start − latency`, from [pos]. Where that has passed (the song
    /// fetched first, a slow start) at once, from as far on as the time since: the other plays
    /// from [start] meanwhile.
    pub fn begin(&self, now: i64, latency: i64) -> Begin {
        let at = self.start - latency.max(0);
        Begin { wait: (at - now).max(0), pos: self.pos + (now - at).max(0) }
    }

    /// Whether song already playing here, [here_then] ms into it at the start, stays as it is
    /// (joining it, §7.3): within [DRIFT_MS] of where it is to be.
    pub fn keeps(&self, here_then: i64) -> bool {
        (here_then - self.pos).abs() <= DRIFT_MS
    }
}

/// Playing handed to this device: by `play.these` (the other device asked) or `given` (this one
/// asked with `hand.give`). The songs by sid and as found here (none where not here), the one to
/// begin with, and where in it at [at] on this device's clock.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Handed {
    pub peer: String,
    pub sids: Vec<String>,
    pub tracks: Vec<Option<String>>,
    pub index: usize,
    pub pos: i64,
    pub at: i64,
    /// Whether the other device plays on meanwhile, so that time spent fetching the song first
    /// is time gone by in it (`play.these`: it pauses only once this one plays); a device that
    /// gave its playing has paused (`given`), and the song begins where it was left.
    pub runs: bool,
    pub title: String,
    pub artist: Option<String>,
    /// Matched once more already, after a moment (handoff::start): not waited for again.
    pub rematched: bool,
}

impl Handed {
    /// Where to begin at [now]: [pos], on by the time since [at] where the other plays on.
    pub fn pos_at(&self, now: i64) -> i64 {
        if self.runs { self.pos + (now - self.at).max(0) } else { self.pos }
    }

    /// The handed `now` of a `given` (§7.3), heard at [now]: elapsed added only where it said it
    /// was playing (the phone); a paused one is begun at its pos as given.
    pub fn given(peer: &str, now_said: &Now, tracks: Vec<Option<String>>, now: i64) -> Handed {
        let sids = now_said.onward();
        Handed {
            peer: peer.into(),
            tracks,
            index: 0,
            pos: now_said.pos_at(now),
            at: now,
            runs: false,
            title: now_said.title.clone(),
            artist: now_said.artist.clone(),
            rematched: false,
            sids,
        }
    }
}

/// The sids of a `do` (§7.3), as given: `sids` of `play.these` and `queue.add`.
pub fn sids_of(said: &Value) -> Vec<String> {
    said["sids"].as_array().map(|sids| sids.iter().filter_map(|sid| sid.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// Every sid a `do` names, to be found here before it is read: `sids_of`, and `together`'s
/// `sid` and `queue`.
pub fn sids_named(said: &Value) -> Vec<String> {
    let mut sids = sids_of(said);
    sids.extend(said["sid"].as_str().map(str::to_string));
    sids.extend(said["queue"].as_array().into_iter().flatten().filter_map(|sid| sid.as_str().map(str::to_string)));
    sids
}

/// A `do` read, its songs found here by [find] (sid → this device's song); heard at [now] from
/// [peer]. Err with why for what is not done here (`no {why}`).
pub fn command_of(said: &Value, peer: &str, now: i64, mut find: impl FnMut(&str) -> Option<String>) -> Result<Command, String> {
    let what = said["what"].as_str().unwrap_or("");
    Ok(match what {
        "play" => Command::Play,
        "pause" => Command::Pause,
        "next" => Command::Next,
        "previous" => Command::Previous,
        "seek" => Command::Seek(said["pos"].as_f64().ok_or("seek without pos")?.max(0.) as i64),
        "volume" => Command::Volume(said["level"].as_f64().ok_or("volume without level")?.clamp(0., 1.)),
        "queue.add" => {
            let put = match said["where"].as_str() {
                Some("next") => Put::Next,
                Some("end") | None => Put::End,
                Some(other) => return Err(format!("no such place: {other}")),
            };
            let tracks: Vec<Option<String>> = sids_of(said).iter().map(|sid| find(sid)).collect();
            if tracks.is_empty() {
                return Err("no songs".into());
            }
            Command::QueueAdd { tracks, put }
        }
        "play.these" => {
            let sids = sids_of(said);
            let index = said["index"].as_u64().unwrap_or(0) as usize;
            if index >= sids.len() {
                return Err("no song to play".into());
            }
            let tracks = sids.iter().map(|sid| find(sid)).collect();
            Command::PlayThese(Handed {
                peer: peer.into(),
                sids,
                tracks,
                index,
                pos: said["pos"].as_f64().unwrap_or(0.).max(0.) as i64,
                // When `pos` was true, where the asker says; else when it was asked.
                at: said["at"].as_i64().unwrap_or(now),
                runs: true,
                title: said["title"].as_str().unwrap_or("").into(),
                artist: said["artist"].as_str().map(str::to_string),
                rematched: false,
            })
        }
        "hand.give" => Command::HandGive,
        "together" => {
            let sid = said["sid"].as_str().filter(|sid| !sid.is_empty()).ok_or("together without sid")?.to_string();
            let start = said["start"].as_f64().ok_or("together without start")? as i64;
            // Its queue from the song onward, the song first (index 0 by §7.2's window); the song
            // alone where the queue does not hold it.
            let queue: Vec<String> =
                said["queue"].as_array().map(|queue| queue.iter().filter_map(|sid| sid.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let from = said["index"].as_u64().unwrap_or(0) as usize;
            let sids = if queue.get(from) == Some(&sid) { queue[from..].to_vec() } else { vec![sid.clone()] };
            let tracks = sids.iter().map(|sid| find(sid)).collect();
            Command::Together(Together {
                peer: peer.into(),
                sid,
                sids,
                tracks,
                index: 0,
                pos: said["pos"].as_f64().unwrap_or(0.).max(0.) as i64,
                start,
            })
        }
        "apart" => Command::Apart,
        "link" => Command::Link,
        "unlink" => Command::Unlink,
        "" => return Err("nothing asked".into()),
        other => return Err(format!("{other} is not done here")),
    })
}

/// The queue to play here of the songs handed over as found here ([found], by their order
/// there), from the one at [index]: the songs here, where the one to begin with is in it, and
/// how many were left out for not being here. None where the one to begin with is not here.
pub fn start_of<T: Clone>(found: &[Option<T>], index: usize) -> Option<(Vec<T>, usize, usize)> {
    found.get(index)?.as_ref()?;
    let at = found[..index].iter().filter(|track| track.is_some()).count();
    let queue: Vec<T> = found.iter().flatten().cloned().collect();
    let skipped = found.len() - queue.len();
    Some((queue, at, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_not_here_are_left_out_of_the_queue() {
        let found = [Some("a"), None, Some("c"), None, Some("e")];
        assert_eq!(start_of(&found, 2), Some((vec!["a", "c", "e"], 1, 2)));
        assert_eq!(start_of(&found, 1), None, "the one to begin with is not here");
        assert_eq!(start_of(&found, 9), None);
    }

    #[test]
    fn a_queue_goes_as_a_window_from_the_song_playing() {
        let queue: Vec<usize> = (0..1000).collect();
        let window = window_of(&queue, 300);
        assert_eq!((window.len(), window[0], window[199]), (200, 300, 499));
        assert_eq!(window_of(&queue, 990).len(), 10);
        assert!(window_of(&queue, 2000).is_empty());
    }

    #[test]
    fn elapsed_is_now_less_at_and_never_below_nothing() {
        let said = Now::read(&json!({"t": "now", "sid": "a", "pos": 10_000, "at": 50_000, "playing": true, "speed": 1.0}));
        assert_eq!(said.pos_at(52_000), 12_000);
        assert_eq!(said.pos_at(49_000), 10_000, "a clock behind gives nothing, not less");
        let paused = Now { playing: false, ..said.clone() };
        assert_eq!(paused.pos_at(90_000), 10_000);
        assert!(!Now::read(&json!({"t": "now", "sid": null})).is_playing());
        // Given while playing: the time since added; given paused: where it was.
        assert_eq!(Handed::given("p", &said, vec![], 53_000).pos_at(99_000), 13_000);
        assert_eq!(Handed::given("p", &paused, vec![], 53_000).pos, 10_000);
    }

    #[test]
    fn a_cover_hash_is_read_only_where_it_is_one() {
        let hash = "AB".repeat(32);
        assert_eq!(Now::read(&json!({"sid": "a", "cover_hash": hash})).cover_hash, Some("ab".repeat(32)));
        assert_eq!(Now::read(&json!({"sid": "a", "cover_hash": "../../etc/passwd"})).cover_hash, None);
        // How long the song is, where said (§7.2 `dur`); nothing for none or a length of nothing.
        assert_eq!(Now::read(&json!({"sid": "a", "dur": 215_000})).dur, Some(215_000));
        assert_eq!(Now::read(&json!({"sid": "a", "dur": 0})).dur, None);
        assert_eq!(Now::read(&json!({"sid": "a"})).dur, None);
        assert_eq!(Now::read(&json!({"sid": "a"})).cover_hash, None);
    }

    #[test]
    fn the_queue_onward_begins_with_the_song() {
        let said = Now::read(&json!({"sid": "b", "queue": ["a", "b", "c"], "index": 1}));
        assert_eq!(said.onward(), ["b", "c"]);
        let lost = Now::read(&json!({"sid": "x", "queue": ["a", "b"], "index": 0}));
        assert_eq!(lost.onward(), ["x"]);
    }

    #[test]
    fn commands_read_and_the_unknown_are_refused() {
        let find = |sid: &str| (sid != "gone").then(|| format!("desktop:{sid}"));
        assert_eq!(command_of(&json!({"t": "do", "what": "pause"}), "p", 0, find), Ok(Command::Pause));
        assert_eq!(command_of(&json!({"t": "do", "what": "seek", "pos": 61000}), "p", 0, find), Ok(Command::Seek(61000)));
        assert_eq!(command_of(&json!({"t": "do", "what": "volume", "level": 3}), "p", 0, find), Ok(Command::Volume(1.)));
        assert_eq!(
            command_of(&json!({"t": "do", "what": "queue.add", "sids": ["a", "gone"], "where": "next"}), "p", 0, find),
            Ok(Command::QueueAdd { tracks: vec![Some("desktop:a".into()), None], put: Put::Next })
        );
        let Ok(Command::PlayThese(handed)) =
            command_of(&json!({"t": "do", "what": "play.these", "sids": ["a", "b"], "index": 1, "pos": 5000}), "p", 7000, find)
        else {
            panic!()
        };
        assert_eq!((handed.index, handed.pos, handed.at, handed.runs), (1, 5000, 7000, true));
        assert_eq!(handed.pos_at(9000), 7000, "it plays on there until this one plays");
        assert!(command_of(&json!({"t": "do", "what": "together"}), "p", 0, find).is_err(), "no sid");
        assert_eq!(command_of(&json!({"t": "do", "what": "apart"}), "p", 0, find), Ok(Command::Apart));
        assert!(command_of(&json!({"t": "do", "what": "play.these", "sids": [], "index": 0}), "p", 0, find).is_err());
    }

    #[test]
    fn together_is_read_with_its_queue_from_the_song() {
        let find = |sid: &str| (sid != "gone").then(|| format!("desktop:{sid}"));
        let said = json!({"t": "do", "what": "together", "sid": "b", "pos": 61_000, "start": 90_000, "queue": ["b", "gone", "c"], "index": 0});
        let Ok(Command::Together(together)) = command_of(&said, "p", 0, find) else { panic!() };
        assert_eq!((together.sid.as_str(), together.pos, together.start, together.index), ("b", 61_000, 90_000, 0));
        assert_eq!(together.sids, ["b", "gone", "c"]);
        assert_eq!(together.tracks, [Some("desktop:b".into()), None, Some("desktop:c".into())]);
        assert_eq!(sids_named(&said), ["b", "b", "gone", "c"]);
        // A queue that does not hold it: the song alone.
        let lost = json!({"t": "do", "what": "together", "sid": "x", "start": 1, "queue": ["a"], "index": 0});
        let Ok(Command::Together(together)) = command_of(&lost, "p", 0, find) else { panic!() };
        assert_eq!(together.sids, ["x"]);
        assert!(command_of(&json!({"t": "do", "what": "together", "sid": "x"}), "p", 0, find).is_err(), "no start");
    }

    #[test]
    fn together_begins_at_the_start_less_the_latency() {
        let together = Together { pos: 61_000, start: 100_000, ..Default::default() };
        // 1.5 s ahead, the card 120 ms behind: handed on 120 ms early, from where it is told.
        assert_eq!(together.begin(98_500, 120), Begin { wait: 1380, pos: 61_000 });
        assert_eq!(together.begin(98_500, 0), Begin { wait: 1500, pos: 61_000 });
        // Late (fetched first): at once, as far on as the other has played since.
        assert_eq!(together.begin(103_000, 120), Begin { wait: 0, pos: 64_120 });
        assert_eq!(together.begin(99_880, 120), Begin { wait: 0, pos: 61_000 });
        // Joining: kept within 40 ms, moved beyond.
        assert!(together.keeps(61_040) && together.keeps(60_960));
        assert!(!together.keeps(61_041) && !together.keeps(59_000));
    }

    #[test]
    fn a_start_ahead_is_said_with_its_at_ahead() {
        let ahead = Playing { track: Some("t".into()), pos: 61_000, at: 100_000, playing: true, speed: 1., ..Default::default() };
        assert_eq!((ahead.pos_at(98_500), ahead.at.max(98_500)), (61_000, 100_000), "where it will be, and when");
    }

    #[test]
    fn what_is_sent_and_when_the_latency_is_said() {
        assert_eq!(do_frame(&Command::Seek(5000)), Some(json!({"t": "do", "what": "seek", "pos": 5000})));
        assert_eq!(do_frame(&Command::Apart), Some(json!({"t": "do", "what": "apart"})));
        assert_eq!(do_frame(&Command::HandGive), None);
        assert_eq!(latency_frame(42), json!({"t": "latency", "ms": 42}));
        assert!(latency_moved(None, Some(30)) && !latency_moved(Some(30), None));
        assert!(!latency_moved(Some(30), Some(44)) && latency_moved(Some(30), Some(45)) && latency_moved(Some(180), Some(30)));
    }
}

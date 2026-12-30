//! Both devices, one control (docs/sync-protocol.md §7.4 `linked`): until it is
//! let go, whatever is done on either device plays on both at the same moment. The phone owns
//! the queue: while linked this device asks for every change (`Want`, sent as a `do`) and
//! follows the phone's `linked` frames (`Linked`), each with the phone's own fades and where its
//! crossfade begins, so that a song's end is mixed alike on both. The start of a song in step,
//! the clock, the latency and the correction are `together`'s (§7.3, live.rs).

use std::collections::HashMap;

use serde_json::{Value, json};

use super::live::{Begin, Put, Together};
use crate::audio::transitions::Transitions;
use crate::trim::Trim;

/// The longest crossfade the phone books (its ceiling, transitions.rs).
const MOST_CROSSFADE_MS: u64 = 8_000;

/// The phone's fades as `linked` carries them: both devices use these while linked.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Fades {
    pub auto_ms: u64,
    pub manual_ms: u64,
    pub pause_ms: u64,
    pub seek_ms: u64,
    pub equal_power: bool,
}

/// The phone's state as its latest `linked` said it (§7.4), its songs found here (none where
/// not here).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Linked {
    pub peer: String,
    pub rev: u64,
    /// The song in its player; none where nothing is.
    pub sid: Option<String>,
    pub pos: i64,
    /// Where given, the song is (re)started at this moment, in ms on this device's clock; where
    /// not, the same song plays on and only what comes after it and the flags are taken.
    pub start: Option<i64>,
    pub playing: bool,
    /// The queue from its song onward (§7.2's window, index 0), and those songs here.
    pub sids: Vec<String>,
    pub tracks: Vec<Option<String>>,
    pub shuffle: bool,
    /// "off", "all" or "one".
    pub repeat: String,
    pub speed: f64,
    pub pitch: f64,
    /// Where in the song playing the crossfade into the next begins, in ms; none: gapless.
    pub fade_at: Option<i64>,
    pub fade: Fades,
    /// What the phone plays of the songs of its window, by this device's own ids: both play by it
    /// while linked, a song it does not name played whole (§5.4).
    pub trims: HashMap<String, Trim>,
}

impl Linked {
    /// A `linked` frame from [peer], its songs found here by [find]. None where it is not one.
    pub fn read(said: &Value, peer: &str, mut find: impl FnMut(&str) -> Option<String>) -> Option<Linked> {
        if said["t"] != "linked" {
            return None;
        }
        let number = |key: &str, or: f64| said[key].as_f64().unwrap_or(or);
        let sid = said["sid"].as_str().filter(|sid| !sid.is_empty()).map(str::to_string);
        let queue: Vec<String> =
            said["queue"].as_array().into_iter().flatten().filter_map(|sid| sid.as_str().map(str::to_string)).collect();
        let from = said["index"].as_u64().unwrap_or(0) as usize;
        let sids = match &sid {
            Some(sid) if queue.get(from) == Some(sid) => queue[from..].to_vec(),
            Some(sid) => vec![sid.clone()],
            None => Vec::new(),
        };
        let tracks: Vec<Option<String>> = sids.iter().map(|sid| find(sid)).collect();
        let said_trims = super::live::trims_of(said);
        let trims = sids.iter().zip(&tracks).filter_map(|(sid, track)| Some((track.clone()?, *said_trims.get(sid)?))).collect();
        let fade = &said["fade"];
        let ms = |key: &str| fade[key].as_f64().unwrap_or(0.).max(0.) as u64;
        Some(Linked {
            peer: peer.into(),
            rev: said["rev"].as_u64().unwrap_or(0),
            sid,
            pos: number("pos", 0.).max(0.) as i64,
            start: said["start"].as_f64().map(|start| start as i64),
            playing: said["playing"].as_bool().unwrap_or(false),
            sids,
            tracks,
            shuffle: said["shuffle"].as_bool().unwrap_or(false),
            repeat: said["repeat"].as_str().unwrap_or("off").into(),
            speed: Some(number("speed", 1.)).filter(|speed| *speed > 0.).unwrap_or(1.),
            pitch: Some(number("pitch", 1.)).filter(|pitch| *pitch > 0.).unwrap_or(1.),
            fade_at: said["fade_at"].as_f64().map(|at| at.max(0.) as i64),
            trims,
            fade: Fades {
                auto_ms: ms("auto_ms"),
                manual_ms: ms("manual_ms"),
                pause_ms: ms("pause_ms"),
                seek_ms: ms("seek_ms"),
                equal_power: fade["equal_power"].as_bool().unwrap_or(true),
            },
        })
    }

    /// What is played of [track] while linked: none where the song is not in the phone's window;
    /// in it, its trim or the whole of it.
    pub fn trim_of(&self, track: &str) -> Option<Option<Trim>> {
        self.tracks.iter().any(|here| here.as_deref() == Some(track)).then(|| self.trims.get(track).copied())
    }

    /// The phone's fades as this device's transitions (§7.4: both use the phone's while linked):
    /// every fade on its one equal-power setting, as the phone's; the crossfade's place is
    /// `fade_at`, not worked out here (`crossfade`).
    pub fn transitions(&self) -> Transitions {
        Transitions {
            enabled: true,
            auto_ms: self.fade.auto_ms,
            manual_ms: self.fade.manual_ms,
            pause_ms: self.fade.pause_ms,
            seek_ms: self.fade.seek_ms,
            skip_same_album: false,
            equal_power: self.fade.equal_power,
        }
    }

    /// The crossfade out of the song playing, as the phone books it: from `fade_at`, as long as
    /// its crossfade (at most eight seconds); in seconds. None: gapless.
    pub fn crossfade(&self) -> Option<(f64, f64)> {
        let at = self.fade_at?;
        let length = self.fade.auto_ms.min(MOST_CROSSFADE_MS);
        (length > 0).then(|| (at as f64 / 1000., length as f64 / 1000.))
    }

    /// When to set its song going at [now], this device [latency] ms behind what it hands on:
    /// as a start together (§7.3).
    pub fn begin(&self, now: i64, latency: i64) -> Option<Begin> {
        let start = self.start?;
        Some(Together { pos: self.pos, start, ..Default::default() }.begin(now, latency))
    }
}

/// What this device asks of the phone while linked (§7.4), its songs as this device's own ids.
#[derive(Debug, Clone, PartialEq)]
pub enum Want {
    /// Linked, what plays here going on: its queue from [index], at [pos] ms at [at].
    Link { tracks: Vec<String>, index: usize, pos: i64, at: i64, playing: bool },
    /// Linked, what plays on the phone going on (the strip's "Play on both devices").
    LinkThere,
    Unlink,
    Play,
    Pause,
    Seek(i64),
    Next,
    Previous,
    /// A new queue from [index], from its start.
    PlayThese { tracks: Vec<String>, index: usize },
    QueueAdd { tracks: Vec<String>, put: Put },
    /// The song at [index] in the window taken out.
    QueueRemove(usize),
    QueueMove { from: usize, to: usize },
    Shuffle(bool),
    /// "off", "all" or "one".
    Repeat(String),
    Speed { speed: f64, pitch: f64 },
}

impl Want {
    /// This device's songs it names, to be named by sid before it is sent.
    pub fn tracks(&self) -> &[String] {
        match self {
            Want::Link { tracks, .. } | Want::PlayThese { tracks, .. } | Want::QueueAdd { tracks, .. } => tracks,
            _ => &[],
        }
    }

    /// The `do` frame, its songs by [sids] (those of `tracks`, in order).
    pub fn frame(&self, sids: &[String]) -> Value {
        let sids: Vec<&String> = sids.iter().collect();
        match self {
            Want::Link { index, pos, at, playing, .. } => {
                json!({"t": "do", "what": "link", "sids": sids, "index": index, "pos": pos, "at": at, "playing": playing})
            }
            Want::LinkThere => json!({"t": "do", "what": "link"}),
            Want::Unlink => json!({"t": "do", "what": "unlink"}),
            Want::Play => json!({"t": "do", "what": "play"}),
            Want::Pause => json!({"t": "do", "what": "pause"}),
            Want::Seek(ms) => json!({"t": "do", "what": "seek", "pos": ms}),
            Want::Next => json!({"t": "do", "what": "next"}),
            Want::Previous => json!({"t": "do", "what": "previous"}),
            Want::PlayThese { index, .. } => json!({"t": "do", "what": "play.these", "sids": sids, "index": index, "pos": 0}),
            Want::QueueAdd { put, .. } => {
                json!({"t": "do", "what": "queue.add", "sids": sids, "where": if *put == Put::Next { "next" } else { "end" }})
            }
            Want::QueueRemove(index) => json!({"t": "do", "what": "queue.remove", "index": index}),
            Want::QueueMove { from, to } => json!({"t": "do", "what": "queue.move", "from": from, "to": to}),
            Want::Shuffle(on) => json!({"t": "do", "what": "shuffle", "on": on}),
            Want::Repeat(mode) => json!({"t": "do", "what": "repeat", "mode": mode}),
            Want::Speed { speed, pitch } => json!({"t": "do", "what": "speed", "value": speed, "pitch": pitch}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Value {
        json!({"t": "linked", "rev": 7, "sid": "b", "pos": 61_000, "start": 90_000, "playing": true,
            "queue": ["b", "gone", "c"], "index": 0, "shuffle": true, "repeat": "all", "speed": 1.25, "pitch": 1.2,
            "fade_at": 177_000, "fade": {"auto_ms": 9000, "manual_ms": 150, "pause_ms": 400, "seek_ms": 50, "equal_power": false}})
    }

    #[test]
    fn a_linked_frame_is_read_with_its_songs_here() {
        let find = |sid: &str| (sid != "gone").then(|| format!("desktop:{sid}"));
        let linked = Linked::read(&frame(), "p", find).unwrap();
        assert_eq!((linked.rev, linked.sid.as_deref(), linked.pos, linked.start), (7, Some("b"), 61_000, Some(90_000)));
        assert_eq!(linked.tracks, [Some("desktop:b".into()), None, Some("desktop:c".into())]);
        assert_eq!((linked.shuffle, linked.repeat.as_str(), linked.speed, linked.pitch), (true, "all", 1.25, 1.2));
        let transitions = linked.transitions();
        assert_eq!((transitions.pause(), transitions.manual(), transitions.seek(), transitions.equal_power), (400, 150, 50, false));
        assert_eq!(linked.crossfade(), Some((177., 8.)), "from fade_at, at most eight seconds");
        assert!(Linked::read(&json!({"t": "now"}), "p", find).is_none());
        // Without start: the same song plays on; gapless where fade_at is null.
        let mut said = frame();
        said["start"] = Value::Null;
        said["fade_at"] = Value::Null;
        let linked = Linked::read(&said, "p", find).unwrap();
        assert_eq!((linked.start, linked.crossfade()), (None, None));
        assert_eq!(linked.begin(0, 0), None);
    }

    #[test]
    fn the_phones_trims_are_what_both_play_by() {
        let mut said = frame();
        said["trims"] = json!({"b": {"from": 2000, "to": 170_000}, "gone": {"from": 5, "to": null}});
        let linked = Linked::read(&said, "p", |sid| (sid != "gone").then(|| sid.to_string())).unwrap();
        assert_eq!(linked.trim_of("b"), Some(Some(Trim { from: 2000, to: Some(170_000) })));
        assert_eq!(linked.trim_of("c"), Some(None), "one of its window it does not name is whole");
        assert_eq!(linked.trim_of("elsewhere"), None, "one outside it is this device's to say");
    }

    #[test]
    fn a_linked_start_begins_as_together() {
        let linked = Linked::read(&frame(), "p", |_| None).unwrap();
        assert_eq!(linked.begin(89_500, 100), Some(Begin { wait: 400, pos: 61_000 }));
        assert_eq!(linked.begin(91_000, 100), Some(Begin { wait: 0, pos: 62_100 }));
    }

    #[test]
    fn what_is_asked_is_said_by_sids() {
        let sids = ["s1".to_string(), "s2".to_string()];
        let link = Want::Link { tracks: vec!["a".into(), "b".into()], index: 1, pos: 5000, at: 77, playing: true };
        assert_eq!(link.tracks().len(), 2);
        assert_eq!(link.frame(&sids), json!({"t": "do", "what": "link", "sids": ["s1", "s2"], "index": 1, "pos": 5000, "at": 77, "playing": true}));
        assert_eq!(Want::LinkThere.frame(&[]), json!({"t": "do", "what": "link"}));
        assert_eq!(Want::QueueMove { from: 2, to: 4 }.frame(&[])["to"], 4);
        assert_eq!(Want::QueueAdd { tracks: vec!["a".into()], put: Put::Next }.frame(&sids[..1])["where"], "next");
        assert_eq!(Want::Repeat("one".into()).frame(&[])["mode"], "one");
        assert_eq!(Want::PlayThese { tracks: vec![], index: 3 }.frame(&[])["pos"], 0);
    }
}

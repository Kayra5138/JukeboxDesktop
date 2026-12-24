//! Keeps the table of gains in step with the queue (Normaliser.kt): which songs need a gain now,
//! whether the one playing is part of a record, and which files nobody has met are measured.
//! It lives on the window's thread, beside the queue; finding a file's gain is slow and is done
//! on one thread of its own, one file at a time, which says what it found through [arrived].
//!
//! What is published is small: the song playing and the one either side of it, the next so that
//! its gain is waiting when the song runs into it, the one before so that the tail of a crossfade
//! keeps the level it was playing at.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::store::{Store, fingerprint};
use super::{Applied, FileGain, Levels, Queued, album_run, decided_db, factor, measure, publish};

/// How far either side of the song playing the queue is looked at: how long a record can be and
/// still be one, and how far ahead files may be measured on the strength of it.
pub const REACH: usize = 60;

/// A file to find the gain of: the song's id and where its bytes are.
#[derive(Debug, Clone, PartialEq)]
struct Wanted {
    id: String,
    path: PathBuf,
}

/// What the worker shares with the window's thread.
struct Shared {
    /// Most urgent first; replaced whole as the queue moves, which is the cancellation.
    wanted: Mutex<Vec<Wanted>>,
    /// Ids the worker has an answer for.
    settled: Mutex<HashSet<String>>,
    working: AtomicBool,
    store: Store,
}

/// Called on the worker's thread with what it found: the song, its gain (none for a file that
/// could not be measured), and whether it had to be measured just now.
pub type Arrived = Arc<dyn Fn(String, Option<FileGain>, bool) + Send + Sync>;

pub struct Normaliser {
    shared: Arc<Shared>,
    arrived: Arrived,
    /// What is known, by song; none is an answer too: a file that would not decode.
    known: HashMap<String, Option<FileGain>>,
    /// The song whose measurement arrived while it played.
    late_for: Option<String>,
    left: Option<(String, Applied)>,
    current: Option<(String, Applied)>,
}

/// The queue around [at] in the order it will be heard, round from the end to the beginning as
/// the player goes, and where [at] is in it.
pub fn hearing_order(count: usize, at: usize) -> (Vec<usize>, usize) {
    if count == 0 {
        return (Vec::new(), 0);
    }
    let reach = REACH.min(count.saturating_sub(1) / 2);
    let before: Vec<usize> = (1..=reach).rev().map(|by| (at + count - by) % count).collect();
    let after = (1..=REACH.min(count - 1 - reach)).map(|by| (at + by) % count);
    let centre = before.len();
    (before.into_iter().chain([at]).chain(after).collect(), centre)
}

impl Normaliser {
    /// A normaliser keeping what it finds at [gains] (loudness-gains.json).
    pub fn new(gains: PathBuf, arrived: Arrived) -> Normaliser {
        let shared = Shared { wanted: Mutex::new(Vec::new()), settled: Mutex::new(HashSet::new()), working: AtomicBool::new(false), store: Store::new(gains) };
        Normaliser { shared: Arc::new(shared), arrived, known: HashMap::new(), late_for: None, left: None, current: None }
    }

    /// Works the gains out again and says what is still needed, for [order] (the queue in the
    /// order it will be heard, with where each song's file is) with the song at [centre]
    /// playing; nothing at all while [enabled] is off.
    pub fn refresh(&mut self, enabled: bool, order: &[(Queued, PathBuf)], centre: usize) {
        if !enabled || order.is_empty() {
            self.want(Vec::new());
            publish(None);
            return;
        }
        let queue: Vec<Queued> = order.iter().map(|(q, _)| q.clone()).collect();
        let lookup = |id: &str| self.known.get(id).copied().flatten();
        let mut by_id = HashMap::new();
        for place in [Some(centre), centre.checked_add(1), centre.checked_sub(1)].into_iter().flatten() {
            let Some(entry) = queue.get(place) else { continue };
            if by_id.contains_key(&entry.id) {
                continue;
            }
            let late = self.late_for.as_deref() == Some(entry.id.as_str());
            by_id.insert(entry.id.clone(), Applied { gain: factor(decided_db(&queue, place, lookup)), late });
        }
        // What was playing a moment ago keeps the gain it had, for the tail of a crossfade.
        let id = queue[centre].id.clone();
        if self.current.as_ref().map(|(c, _)| c) != Some(&id) {
            self.left = self.current.take();
            self.late_for = None;
        }
        if let Some(applied) = by_id.get(&id) {
            self.current = Some((id.clone(), *applied));
        }
        if let Some((was, level)) = &self.left
            && !by_id.contains_key(was)
        {
            by_id.insert(was.clone(), *level);
        }
        publish(Some(Levels { by_id }));

        // The song playing, the one it runs into, the rest of the record either is part of, and
        // last the one before, for somebody about to press previous.
        let run = album_run(&queue, centre);
        let places = [centre, centre + 1].into_iter().chain(run).chain(centre.checked_sub(1));
        let mut next: Vec<Wanted> = Vec::new();
        for place in places {
            let Some((entry, path)) = order.get(place) else { continue };
            if self.known.contains_key(&entry.id) || next.iter().any(|w| w.id == entry.id) {
                continue;
            }
            next.push(Wanted { id: entry.id.clone(), path: path.clone() });
        }
        self.want(next);
    }

    /// What the worker found for song [id], on the window's thread; [playing] is the song
    /// playing now, which a gain measured while it played is eased into.
    pub fn arrived(&mut self, id: String, gain: Option<FileGain>, late: bool, playing: Option<&str>) {
        if late && gain.is_some() && playing == Some(id.as_str()) {
            self.late_for = Some(id.clone());
        }
        self.known.insert(id, gain);
    }

    /// The switch was thrown: what follows is the listener's doing and is not eased in.
    pub fn switched(&mut self) {
        self.late_for = None;
    }

    fn want(&self, list: Vec<Wanted>) {
        let any = !list.is_empty();
        *self.shared.wanted.lock().unwrap_or_else(|e| e.into_inner()) = list;
        if any && !self.shared.working.swap(true, Ordering::AcqRel) {
            let shared = self.shared.clone();
            let arrived = self.arrived.clone();
            let started = std::thread::Builder::new().name("loudness".into()).spawn(move || drain(&shared, &arrived));
            if started.is_err() {
                self.shared.working.store(false, Ordering::Release);
            }
        }
    }
}

/// On the worker: answers whatever is wanted, one file at a time, until nothing is.
fn drain(shared: &Arc<Shared>, arrived: &Arrived) {
    loop {
        let next = {
            let settled = shared.settled.lock().unwrap_or_else(|e| e.into_inner());
            shared.wanted.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|w| !settled.contains(&w.id)).cloned()
        };
        let Some(next) = next else {
            shared.working.store(false, Ordering::Release);
            // Something asked for in the moment between the last look and here.
            let settled = shared.settled.lock().unwrap_or_else(|e| e.into_inner());
            let more = shared.wanted.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|w| !settled.contains(&w.id));
            drop(settled);
            if more && !shared.working.swap(true, Ordering::AcqRel) {
                continue;
            }
            return;
        };
        let still_wanted = || shared.wanted.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|w| w.id == next.id);
        let found = find(&shared.store, &next.path, &still_wanted);
        // Dropped from the list while it was worked on: not settled, so that it is done
        // properly if it is wanted again.
        if found.is_none() && !still_wanted() {
            continue;
        }
        shared.settled.lock().unwrap_or_else(|e| e.into_inner()).insert(next.id.clone());
        let (gain, late) = found.map_or((None, false), |(gain, late)| (Some(gain), late));
        arrived(next.id, gain, late);
    }
}

/// One file's gain and whether it had to be measured just now: what was written down last time,
/// then its tags, then listening to it; whatever is found written down.
fn find(store: &Store, path: &std::path::Path, still_wanted: &dyn Fn() -> bool) -> Option<(FileGain, bool)> {
    let print = fingerprint(path)?;
    if let Some(kept) = store.get(&print) {
        return Some((kept, false));
    }
    if !still_wanted() {
        return None;
    }
    if let Some(tagged) = measure::tags(path) {
        store.put(&print, tagged);
        return Some((tagged, false));
    }
    let measured = measure::file(path, || !still_wanted())?;
    eprintln!("measured {}: gain {:+.1} dB, peak {:?}", path.display(), measured.track_db, measured.track_peak);
    store.put(&print, measured);
    Some((measured, true))
}

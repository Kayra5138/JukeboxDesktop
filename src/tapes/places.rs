//! Where each tape was left, kept as the phone's player keeps it (TapeStore in Tapes.kt): out of
//! the shared database, in a small file of its own beside it, one JSON object of the tape's id
//! to `{p, d, u, f}`, how far in and out of how long in milliseconds, when, and whether it was
//! heard to the end; the newest six hundred. Written whole each time, as the phone writes its
//! preferences: a few hundred places at most for anybody.
//!
//! Beside them the tapes' own switches, as the phone's `jukebox.tapes` preferences hold them:
//! whether a tape goes back a little on being played again (smartRewind), its voice made clearer
//! (voiceClarity), SponsorBlock's parts passed over (skipSponsors, sponsors.rs, which keeps the
//! parts here too), and one the desktop does not act on but a backup carries (skipSilence).
//!
//! The rows read the places as the app's `places.ts` does (progressOf); the player writes them
//! (keeper.rs). Everything here runs on the window's thread but for a backup being brought in,
//! so the one set of them the app holds is behind a lock.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value, json};

/// Where a tape was left (TapePlace in Tapes.kt).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TapePlace {
    pub position_ms: i64,
    pub duration_ms: i64,
    /// When, in milliseconds since 1970.
    pub at: i64,
    pub finished: bool,
}

impl TapePlace {
    /// As the app reads it (getTapePlacesAsync): seconds.
    pub fn position_sec(&self) -> f64 {
        self.position_ms as f64 / 1000.
    }

    pub fn duration_sec(&self) -> f64 {
        self.duration_ms as f64 / 1000.
    }
}

/// The oldest let go past this many, so that the file cannot grow without end (TapeStore.MOST).
const MOST: usize = 600;

/// How far into a tape its place is, from nought to one; none for one not worth showing: not
/// begun (under ten seconds in), heard to the end, or of no length (progressOf).
pub fn progress_of(place: Option<&TapePlace>) -> Option<f64> {
    let place = place?;
    if place.finished || place.duration_sec() <= 0. || place.position_sec() < 10. {
        return None;
    }
    Some((place.position_sec() / place.duration_sec()).min(1.))
}

/// Whether a tape has not been begun: no place, or under ten seconds into one not heard.
pub fn fresh(place: Option<&TapePlace>) -> bool {
    place.is_none_or(|place| !place.finished && place.position_sec() < 10.)
}

/// The places as a file holds them, what cannot be read left out (TapeStore.all).
fn read(text: &str) -> HashMap<String, TapePlace> {
    let Ok(Value::Object(all)) = serde_json::from_str::<Value>(text) else { return HashMap::new() };
    all.into_iter()
        .filter_map(|(id, entry)| {
            let entry = entry.as_object()?;
            // optLong: a number, or nought for anything else.
            let long = |key: &str| entry.get(key).and_then(Value::as_f64).map_or(0, |n| n as i64);
            let finished = entry.get("f").and_then(Value::as_bool).unwrap_or(false);
            Some((id, TapePlace { position_ms: long("p"), duration_ms: long("d"), at: long("u"), finished }))
        })
        .collect()
}

/// The places as the file is written, the newest [MOST] of them.
fn written(places: &HashMap<String, TapePlace>) -> String {
    let mut newest: Vec<(&String, &TapePlace)> = places.iter().collect();
    newest.sort_by(|a, b| b.1.at.cmp(&a.1.at).then_with(|| a.0.cmp(b.0)));
    let kept: Map<String, Value> = newest
        .into_iter()
        .take(MOST)
        .map(|(id, p)| (id.clone(), json!({ "p": p.position_ms, "d": p.duration_ms, "u": p.at, "f": p.finished })))
        .collect();
    Value::Object(kept).to_string()
}

/// The places in their file.
pub struct Places {
    path: PathBuf,
    kept: HashMap<String, TapePlace>,
}

impl Places {
    /// The places kept at [path]: none where there is no file or it cannot be read.
    pub fn open(path: &Path) -> Places {
        let kept = std::fs::read_to_string(path).map(|text| read(&text)).unwrap_or_default();
        Places { path: path.to_path_buf(), kept }
    }

    pub fn get(&self, id: &str) -> Option<TapePlace> {
        self.kept.get(id).copied()
    }

    pub fn all(&self) -> &HashMap<String, TapePlace> {
        &self.kept
    }

    /// [id]'s place, or none for nothing (TapeStore.put), the paired devices told (src/sync).
    pub fn put(&mut self, id: &str, place: Option<TapePlace>) {
        self.put_unlogged(id, place);
        crate::sync::tape_place_changed(id, place.map(|p| json!({ "p": p.position_ms, "d": p.duration_ms, "u": p.at, "f": p.finished })));
    }

    /// [id]'s place kept here only: where a tape playing is, every twenty seconds (keeper.rs),
    /// which the place it is left at, paused or run out supersedes; logging each would send the
    /// phone a stream of them.
    pub fn put_unlogged(&mut self, id: &str, place: Option<TapePlace>) {
        match place {
            Some(place) => self.kept.insert(id.to_string(), place),
            None => self.kept.remove(id),
        };
        self.write();
    }

    /// [places] brought in from a backup: in place of every place there was where [replace],
    /// or else beside them, the later of two for one tape (TapeStore.bring).
    pub fn bring(&mut self, places: &HashMap<String, TapePlace>, replace: bool) {
        if replace {
            self.kept.clear();
        }
        for (id, place) in places {
            if self.kept.get(id).is_none_or(|mine| place.at > mine.at) {
                self.kept.insert(id.clone(), *place);
            }
        }
        self.write();
    }

    /// Written whole, through a file beside it so that a write cut short leaves the last one.
    fn write(&mut self) {
        let text = written(&self.kept);
        // What was let go of past the most is let go of here too.
        self.kept = read(&text);
        let beside = self.path.with_extension("json.new");
        let done = std::fs::create_dir_all(self.path.parent().unwrap_or(Path::new(".")))
            .and_then(|_| std::fs::write(&beside, text))
            .and_then(|_| std::fs::rename(&beside, &self.path));
        if let Err(error) = done {
            eprintln!("where the tapes were left could not be kept: {error}");
        }
        CHANGED.fetch_add(1, Ordering::Release);
    }
}

static SHARED: Mutex<Option<Places>> = Mutex::new(None);
/// Counted up at every write, for what shows the places to know they moved.
static CHANGED: AtomicU64 = AtomicU64::new(0);

/// The app's places (crate::places::tape_places), read the first time they are wanted.
pub fn with<T>(work: impl FnOnce(&mut Places) -> T) -> T {
    let mut shared = SHARED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let places = shared.get_or_insert_with(|| Places::open(&crate::places::tape_places()));
    work(places)
}

/// The places kept at [path]: the app's own where it is theirs (the sync, making a place it
/// received real), else that file's (a test's).
pub fn with_file<T>(path: &Path, work: impl FnOnce(&mut Places) -> T) -> T {
    if path == crate::places::tape_places() {
        return with(work);
    }
    work(&mut Places::open(path))
}

/// [id]'s place in the app's places.
pub fn place_of(id: &str) -> Option<TapePlace> {
    with(|places| places.get(id))
}

/// How many times the places have been written: a reading that has not moved has nothing new.
pub fn generation() -> u64 {
    CHANGED.load(Ordering::Acquire)
}

/// The tapes' own switches, as the phone's `jukebox.tapes` preferences hold them.
fn switches(path: &Path) -> Map<String, Value> {
    match std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()) {
        Some(Value::Object(all)) => all,
        _ => Map::new(),
    }
}

/// Whether a tape played again after a while starts a little before where it was left: on
/// unless turned off (Tapes.smartRewind).
pub fn smart_rewind_at(path: &Path) -> bool {
    switches(path).get("smartRewind").and_then(Value::as_bool).unwrap_or(true)
}

pub fn smart_rewind() -> bool {
    smart_rewind_at(&crate::places::tape_settings())
}

/// Whether a tape's voice is made clearer as it plays: off unless turned on (Tapes.flag
/// VOICE_CLARITY, the equalizer's voice bands, equalizer::tape_playing).
pub fn voice_clarity() -> bool {
    switches(&crate::places::tape_settings()).get("voiceClarity").and_then(Value::as_bool).unwrap_or(false)
}

/// The switch [name] as kept at [path], [otherwise] where it never was set (Tapes.flag with its
/// default): what a backup carries of the tapes' switches.
pub fn switch_at(path: &Path, name: &str, otherwise: bool) -> bool {
    switches(path).get(name).and_then(Value::as_bool).unwrap_or(otherwise)
}

/// A backup's switches kept as the phone keeps them (writeTapes, when it replaces).
pub fn bring_switches(path: &Path, given: &[(&str, bool)]) {
    let mut all = switches(path);
    for (name, on) in given {
        all.insert((*name).to_string(), Value::Bool(*on));
    }
    let done = std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).and_then(|_| std::fs::write(path, Value::Object(all).to_string()));
    if let Err(error) = done {
        eprintln!("the tapes' settings could not be kept: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(position_ms: i64, duration_ms: i64, at: i64, finished: bool) -> TapePlace {
        TapePlace { position_ms, duration_ms, at, finished }
    }

    /// Written as the phone writes them and read back the same, what cannot be read left out;
    /// a place brought in keeps the later of two, and replacing lets the others go.
    #[test]
    fn keeps_places_as_the_phone_does() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("tape-places.json");
        std::fs::write(&path, r#"{"a":{"p":61000,"d":3600000,"u":5,"f":false},"b":{"p":1,"d":2,"u":9,"f":true},"bad":3}"#).unwrap();
        let mut places = Places::open(&path);
        assert_eq!(places.get("a"), Some(place(61_000, 3_600_000, 5, false)));
        assert_eq!(places.get("b"), Some(place(1, 2, 9, true)));
        assert_eq!(places.all().len(), 2);
        places.put("c", Some(place(20_000, 40_000, 7, false)));
        places.put("b", None);
        let read = Places::open(&path);
        assert_eq!(read.get("c"), Some(place(20_000, 40_000, 7, false)));
        assert_eq!(read.get("b"), None);
        let written: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written["c"], json!({ "p": 20_000, "d": 40_000, "u": 7, "f": false }));

        let mut places = Places::open(&path);
        let given = HashMap::from([("a".to_string(), place(1_000, 9, 4, true)), ("d".to_string(), place(2, 3, 1, false))]);
        places.bring(&given, false);
        assert_eq!(places.get("a"), Some(place(61_000, 3_600_000, 5, false)), "the later of two");
        assert_eq!(places.get("d"), Some(place(2, 3, 1, false)));
        assert_eq!(places.get("c"), Some(place(20_000, 40_000, 7, false)));
        places.bring(&given, true);
        assert_eq!(places.all().len(), 2);
        assert_eq!(places.get("a"), Some(place(1_000, 9, 4, true)));
    }

    /// No more than the newest six hundred are kept.
    #[test]
    fn lets_the_oldest_go() {
        let folder = tempfile::tempdir().unwrap();
        let mut places = Places::open(&folder.path().join("p.json"));
        let many: HashMap<String, TapePlace> = (0..650).map(|n| (format!("t{n}"), place(20_000, 60_000, n, false))).collect();
        places.bring(&many, false);
        assert_eq!(places.all().len(), MOST);
        assert!(places.get("t49").is_none() && places.get("t50").is_some());
    }

    /// What a row shows of a place (progressOf): nothing before ten seconds, nothing once heard.
    #[test]
    fn shows_progress_as_the_phone_does() {
        assert_eq!(progress_of(None), None);
        assert_eq!(progress_of(Some(&place(9_999, 100_000, 1, false))), None);
        assert_eq!(progress_of(Some(&place(10_000, 100_000, 1, false))), Some(0.1));
        assert_eq!(progress_of(Some(&place(50_000, 100_000, 1, true))), None);
        assert_eq!(progress_of(Some(&place(50_000, 0, 1, false))), None);
        assert_eq!(progress_of(Some(&place(150_000, 100_000, 1, false))), Some(1.));
        assert!(fresh(None) && fresh(Some(&place(9_000, 1, 1, false))) && !fresh(Some(&place(9_000, 1, 1, true))));
    }

    /// The switches: smart rewind on until turned off, a backup's kept beside the others.
    #[test]
    fn keeps_the_switches() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("tapes.json");
        assert!(smart_rewind_at(&path));
        bring_switches(&path, &[("smartRewind", false), ("skipSilence", true)]);
        assert!(!smart_rewind_at(&path));
        bring_switches(&path, &[("skipSponsors", false)]);
        assert!(!smart_rewind_at(&path));
        assert_eq!(switches(&path).get("skipSilence"), Some(&Value::Bool(true)));
    }
}

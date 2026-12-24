//! Evening out loudness, as the phone does it (loudness/Gain.kt, Loudness.kt,
//! LoudnessProcessor.kt): every song brought to ReplayGain 2.0's level, -18 LUFS, by what its
//! tags say or, failing that, by measuring it (EBU R 128 integrated loudness, measure.rs); a
//! boost held to what leaves its loudest sample a decibel under full scale; the songs of a
//! record played in order kept at one gain, the record's. Off until asked for, as on the phone.
//!
//! The gains in force are one table for the whole player, by song, so that during a crossfade
//! the song going out and the one coming in each keep their own, and the change from one to
//! the other falls on the join (`level`, read by the mixer's songs, mix.rs). The setting is
//! kept where the phone keeps it (loudness.json), and what each file came to beside it
//! (loudness-gains.json, store.rs), which a backup leaves behind: it describes this computer's
//! copies of the files.

pub mod measure;
pub mod normaliser;
pub mod store;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::Value;

/// ReplayGain 2.0's level: a gain in a tag and one measured here mean the same thing.
pub const REFERENCE_LUFS: f64 = -18.;
/// How far under full scale a turned-up song's loudest sample is kept: a sample peak stands in
/// for the true peak with a decibel's allowance.
pub const HEADROOM_DB: f32 = 1.;
/// The most anything is turned up: past this it is quiet on purpose.
pub const MOST_BOOST_DB: f32 = 12.;
/// The other way, where only a nonsense tag needs guarding against.
pub const MOST_CUT_DB: f32 = -24.;

/// What is known about one file: gains to bring it to the reference, in decibels, and its peaks
/// as a share of full scale, none where nobody said (FileGain).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FileGain {
    pub track_db: f32,
    pub track_peak: Option<f32>,
    pub album_db: Option<f32>,
    pub album_peak: Option<f32>,
    /// Measured here rather than read from its tags.
    pub measured: bool,
}

/// The gain applied, given the one wanted: a cut as it stands, a boost no further than leaves
/// the loudest sample [HEADROOM_DB] under full scale; a peak nobody told is full scale
/// (appliedDb).
pub fn applied_db(wanted_db: f32, peak: Option<f32>) -> f32 {
    let wanted = wanted_db.clamp(MOST_CUT_DB, MOST_BOOST_DB);
    if wanted <= 0. {
        return wanted;
    }
    let loudest = peak.unwrap_or(1.).max(1e-5);
    let room = -HEADROOM_DB - 20. * loudest.log10();
    wanted.min(room.max(0.))
}

/// Decibels as the number samples are multiplied by.
pub fn factor(db: f32) -> f32 {
    if db == 0. { 1. } else { 10f64.powf(f64::from(db) / 20.) as f32 }
}

/// A place in the queue, as much as deciding what belongs with what needs (Queued).
#[derive(Debug, Clone, PartialEq)]
pub struct Queued {
    pub id: String,
    pub album: Option<String>,
    pub folder: Option<String>,
    /// Nought or less where it has none.
    pub track_number: i64,
    pub duration_sec: f64,
}

/// Whether [second] is the next song of the record [first] is on: the same album, in the same
/// folder where both say, numbered on where both are numbered (follows).
pub fn follows(first: &Queued, second: &Queued) -> bool {
    if first.id == second.id {
        return false;
    }
    let album = first.album.as_deref().unwrap_or("").trim();
    let other = second.album.as_deref().unwrap_or("").trim();
    if album.is_empty() || album.to_lowercase() != other.to_lowercase() {
        return false;
    }
    if let (Some(a), Some(b)) = (&first.folder, &second.folder)
        && a != b
    {
        return false;
    }
    if first.track_number <= 0 || second.track_number <= 0 {
        return true;
    }
    if second.track_number == first.track_number + 1 {
        return true;
    }
    // A second disc numbered as the media store numbers it: 2001 after 1012.
    second.track_number % 1000 == 1 && second.track_number / 1000 == first.track_number / 1000 + 1
}

/// The stretch of [order] around [at] that is one record being played through.
pub fn album_run(order: &[Queued], at: usize) -> std::ops::RangeInclusive<usize> {
    let mut first = at;
    while first > 0 && follows(&order[first - 1], &order[first]) {
        first -= 1;
    }
    let mut last = at;
    while last + 1 < order.len() && follows(&order[last], &order[last + 1]) {
        last += 1;
    }
    first..=last
}

/// One gain for a run of songs: the mean of their loudness as power, each weighed by its
/// length; none until every one is known (albumGain).
pub fn album_gain(run: &[Queued], known: impl Fn(&str) -> Option<FileGain>) -> Option<FileGain> {
    if run.len() < 2 {
        return None;
    }
    let gains: Vec<FileGain> = run.iter().map(|q| known(&q.id)).collect::<Option<_>>()?;
    let timed = run.iter().all(|q| q.duration_sec > 0.);
    let (mut power, mut total) = (0., 0.);
    for (queued, gain) in run.iter().zip(&gains) {
        let weight = if timed { queued.duration_sec } else { 1. };
        power += weight * 10f64.powf(-f64::from(gain.track_db) / 10.);
        total += weight;
    }
    let album_db = (-10. * (power / total).log10()) as f32;
    let peak = gains.iter().map(|g| g.track_peak).collect::<Option<Vec<f32>>>().map(|peaks| peaks.into_iter().fold(0., f32::max));
    Some(FileGain { track_db: album_db, track_peak: peak, album_db: None, album_peak: None, measured: true })
}

/// The gain for the song at [at], limited and ready: nought for one nothing is known of; a
/// record's where it is part of one played in order (decidedDb).
pub fn decided_db(order: &[Queued], at: usize, known: impl Fn(&str) -> Option<FileGain>) -> f32 {
    let Some(own) = known(&order[at].id) else { return 0. };
    let run = album_run(order, at);
    if run.start() != run.end() {
        if let Some(album_db) = own.album_db {
            return applied_db(album_db, own.album_peak.or(own.track_peak));
        }
        if let Some(album) = album_gain(&order[run], &known) {
            return applied_db(album.track_db, album.track_peak);
        }
    }
    applied_db(own.track_db, own.track_peak)
}

/// How much one song is turned up or down, and whether the figure came after it had begun:
/// then it is eased in over seconds rather than heard arriving (Loudness.Applied).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Applied {
    pub gain: f32,
    pub late: bool,
}

pub const UNITY: Applied = Applied { gain: 1., late: false };

/// Every gain in force, by song (Loudness.Levels).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Levels {
    pub by_id: HashMap<String, Applied>,
}

static LEVELS: Mutex<Option<Arc<Levels>>> = Mutex::new(None);

/// Held by every test that puts levels in force: the table is one for the whole program, and
/// tests run side by side would otherwise put theirs over each other's.
#[cfg(any(test, feature = "testing"))]
pub static TESTS_LEVELLING: Mutex<()> = Mutex::new(());

/// What song [id] is played at now; unity for one not in the table, and for all while off.
pub fn level(id: &str) -> Applied {
    LEVELS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|levels| levels.by_id.get(id).copied()).unwrap_or(UNITY)
}

/// Puts [levels] in force; none for "leave everything alone".
pub fn publish(levels: Option<Levels>) {
    *LEVELS.lock().unwrap_or_else(|e| e.into_inner()) = levels.map(Arc::new);
}

/// Whether songs are evened out, as the phone keeps it (loudness.json): off unless it says on.
pub fn enabled(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|body| body.get("enabled").and_then(Value::as_bool))
        .unwrap_or(false)
}

pub fn write_enabled(path: &Path, enabled: bool) -> std::io::Result<()> {
    crate::places::write_whole(path, &serde_json::json!({ "enabled": enabled }).to_string())
}

/// A gain that gets where it is going without a click: walked to over a number of frames in a
/// straight line of amplitude (GainRamp). Each frame's gain is worked out from where the walk
/// began rather than added up step by step as the phone's is: three seconds of single-precision
/// additions drift by a few thousandths, and the landing on the goal was then a step of that size.
#[derive(Debug, Clone)]
pub struct GainRamp {
    gain: f32,
    from: f32,
    goal: f32,
    done: u32,
    frames: u32,
}

impl Default for GainRamp {
    fn default() -> GainRamp {
        GainRamp { gain: 1., from: 1., goal: 1., done: 0, frames: 0 }
    }
}

impl GainRamp {
    #[cfg(any(test, feature = "testing"))]
    pub fn idle(&self) -> bool {
        self.done >= self.frames && self.gain == 1.
    }

    /// Straight there: the start of a stream, with nothing to click against.
    pub fn snap(&mut self, to: f32) {
        *self = GainRamp { gain: to, from: to, goal: to, done: 0, frames: 0 };
    }

    /// Sets off for [to], arriving [frames] from now; told what it already knows, a ramp under
    /// way goes on.
    pub fn head(&mut self, to: f32, frames: u32) {
        if to == self.goal {
            return;
        }
        *self = GainRamp { gain: self.gain, from: self.gain, goal: to, done: 0, frames: frames.max(1) };
    }

    /// The gain for the next frame.
    pub fn next(&mut self) -> f32 {
        if self.done < self.frames {
            self.done += 1;
            self.gain = if self.done == self.frames {
                self.goal
            } else {
                self.from + (self.goal - self.from) * (self.done as f32 / self.frames as f32)
            };
        }
        self.gain
    }
}

/// A change made without a click, and no slower than that.
const RAMP_MS: u32 = 20;
/// A level that turned up after its song had begun, eased in.
const GLIDE_MS: u32 = 3_000;

/// One song's levelling in the mixer (LoudnessProcessor): the table asked about it every so
/// often, snapped to at its start, walked to after.
#[derive(Debug, Clone, Default)]
pub struct Levelling {
    ramp: GainRamp,
    begun: bool,
    until_asked: u32,
}

/// How many frames go by between askings of the table: about a buffer of the phone's.
const ASK_EVERY: u32 = 512;

impl Levelling {
    /// Begins again: after a seek the next frame follows nothing.
    pub fn restart(&mut self) {
        *self = Levelling::default();
    }

    /// The gain for song [id]'s next frame at [rate].
    pub fn next(&mut self, id: &str, rate: u32) -> f32 {
        if self.until_asked == 0 {
            let applied = level(id);
            if self.begun {
                let ms = if applied.late { GLIDE_MS } else { RAMP_MS };
                self.ramp.head(applied.gain, (u64::from(rate) * u64::from(ms) / 1000) as u32);
            } else {
                self.ramp.snap(applied.gain);
                self.begun = true;
            }
            self.until_asked = ASK_EVERY;
        }
        self.until_asked -= 1;
        self.ramp.next()
    }
}

#[cfg(test)]
mod tests;

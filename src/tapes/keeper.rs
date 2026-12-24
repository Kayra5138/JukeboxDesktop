//! Keeps each tape's place as it plays and takes a tape back to it when it comes on again: the
//! phone's TapeKeeper (Tapes.kt), told by the player (playing.rs) what happens rather than
//! listening to ExoPlayer. Written down every twenty seconds while one plays, when it is paused,
//! and as it is left for another track or moved about in, from where it was at that moment;
//! heard nearly to the end, it is finished, and starts from the top next time; put back a few
//! seconds early, so that the sentence it stopped in is heard again from near its start, the
//! longer it was away the more (smart rewind, unless turned off).

use super::places::{Places, TapePlace};

/// Twenty seconds between writes while one plays (EVERY_MS): a pause and a change of track
/// write at once as well.
pub const EVERY_MS: i64 = 20_000;
/// Less than this in, and there is no place worth going back to (LEAST_KEPT_MS).
const LEAST_KEPT_MS: i64 = 10_000;
/// Less than this left, and it was heard (LEFT_AT_END_MS).
const LEFT_AT_END_MS: i64 = 30_000;
/// Paused for less than this, and it is played on from where it is (AWAY_AT_LEAST_MS).
const AWAY_AT_LEAST_MS: i64 = 60_000;

/// How far back a tape is put on coming back to it after [away_ms] (rewindMsFor): a few seconds
/// after a short break, the sentence before it; after a day, the thought before that.
pub fn rewind_ms_for(away_ms: i64) -> i64 {
    match away_ms {
        a if a < 5 * 60_000 => 3_000,
        a if a < 60 * 60_000 => 10_000,
        a if a < 24 * 60 * 60_000 => 20_000,
        _ => 30_000,
    }
}

fn ms(seconds: f64) -> i64 {
    (seconds * 1000.) as i64
}

/// The keeper of the tape playing.
#[derive(Debug, Default)]
pub struct Keeper {
    /// When the tape playing was last paused, for going back a little as it is played again.
    paused_at: i64,
    /// When the place of the tape playing was last written, for the twenty seconds between.
    kept_at: i64,
    /// Whether a tape goes back a little on being played again (Tapes.smartRewind).
    pub smart_rewind: bool,
}

impl Keeper {
    pub fn new(smart_rewind: bool) -> Keeper {
        Keeper { smart_rewind, ..Keeper::default() }
    }

    fn rewind(&self, away_ms: i64) -> i64 {
        if self.smart_rewind { rewind_ms_for(away_ms) } else { 0 }
    }

    /// Tape [id] has come on, from its top: where to send it, if anywhere (onMediaItemTransition):
    /// its place, a little before, unless it was heard, hardly begun or nearly over.
    pub fn came_on(&mut self, places: &Places, id: &str, now: i64) -> Option<f64> {
        // Another track: a pause before it is nothing to go back over in this one.
        self.paused_at = 0;
        self.kept_at = now;
        let place = places.get(id)?;
        if place.finished || place.position_ms < LEAST_KEPT_MS {
            return None;
        }
        if place.duration_ms > 0 && place.duration_ms - place.position_ms < LEFT_AT_END_MS {
            return None;
        }
        let to = (place.position_ms - self.rewind(now - place.at)).max(0);
        Some(to as f64 / 1000.)
    }

    /// Another track came on that is not a tape.
    pub fn music_came_on(&mut self) {
        self.paused_at = 0;
    }

    /// The tape playing paused at [at] seconds of [duration]: kept, and when, for coming back.
    pub fn paused(&mut self, places: &mut Places, id: &str, at: f64, duration: f64, now: i64) {
        self.paused_at = now;
        self.keep(places, id, at, duration, now);
    }

    /// The tape playing played again at [at] seconds: where to send it back to, after a while
    /// away (onPlayWhenReadyChanged).
    pub fn resumed(&mut self, at: f64, now: i64) -> Option<f64> {
        let away = if self.paused_at > 0 { now - self.paused_at } else { 0 };
        self.paused_at = 0;
        if away < AWAY_AT_LEAST_MS || ms(at) < LEAST_KEPT_MS {
            return None;
        }
        let back = self.rewind(away);
        (back > 0).then(|| (ms(at) - back).max(0) as f64 / 1000.)
    }

    /// The tape playing is at [at] seconds: kept if twenty seconds have gone since it last was.
    pub fn playing(&mut self, places: &mut Places, id: &str, at: f64, duration: f64, now: i64) {
        if now - self.kept_at >= EVERY_MS {
            self.keep_as(places, id, at, duration, now, false);
        }
    }

    /// Left for another track, moved about in, or the app closing, at [at] seconds: where it
    /// was, as it was left (onPositionDiscontinuity, saveCurrent).
    pub fn left(&mut self, places: &mut Places, id: &str, at: f64, duration: f64, now: i64) {
        self.keep(places, id, at, duration, now);
    }

    /// Run out by itself: heard to the end, whatever the clock said a moment before.
    pub fn ran_out(&mut self, places: &mut Places, id: &str, duration: f64, now: i64) {
        self.save(places, id, duration, duration, now);
    }

    /// [save], unless it would put a place back to the top: nothing heard yet, as at the moment
    /// a tape is put on and before it has been sent on to its place, is not to overwrite where
    /// it was (keep).
    fn keep(&mut self, places: &mut Places, id: &str, at: f64, duration: f64, now: i64) {
        self.keep_as(places, id, at, duration, now, true);
    }

    /// [keep], told to the paired devices where [logged] (not where a tape playing is kept
    /// every twenty seconds: the place it is paused or left at is).
    fn keep_as(&mut self, places: &mut Places, id: &str, at: f64, duration: f64, now: i64, logged: bool) {
        if ms(at) < LEAST_KEPT_MS && places.get(id).is_some_and(|before| !before.finished && before.position_ms >= LEAST_KEPT_MS) {
            return;
        }
        self.save_as(places, id, at, duration, now, logged);
    }

    fn save(&mut self, places: &mut Places, id: &str, at: f64, duration: f64, now: i64) {
        self.save_as(places, id, at, duration, now, true);
    }

    fn save_as(&mut self, places: &mut Places, id: &str, at: f64, duration: f64, now: i64, logged: bool) {
        if id.is_empty() {
            return;
        }
        self.kept_at = now;
        let (position, duration) = (ms(at).max(0), ms(duration).max(0));
        let finished = duration > 0 && (position >= duration - LEFT_AT_END_MS || position as f64 >= duration as f64 * 0.97);
        let place = Some(TapePlace { position_ms: position, duration_ms: duration, at: now, finished });
        if logged {
            places.put(id, place);
        } else {
            places.put_unlogged(id, place);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: f64 = 3600.;

    /// A tape's life, played offline: put on from the top, kept every twenty seconds and when
    /// paused, gone back over after a while away, left and taken back to its place a little
    /// before, run out and so heard; begun again, and a fresh start not writing over a place.
    #[test]
    fn keeps_and_finds_a_place_as_the_phone_does() {
        let folder = tempfile::tempdir().unwrap();
        let mut places = Places::open(&folder.path().join("tape-places.json"));
        let mut keeper = Keeper::new(true);
        let t0 = 1_000_000_000;
        assert_eq!(keeper.came_on(&places, "book", t0), None, "nothing kept yet");
        keeper.playing(&mut places, "book", 15., HOUR, t0 + 15_000);
        assert_eq!(places.get("book"), None, "not twenty seconds yet");
        keeper.playing(&mut places, "book", 20., HOUR, t0 + 20_000);
        assert_eq!(places.get("book").map(|p| p.position_ms), Some(20_000));
        keeper.paused(&mut places, "book", 600., HOUR, t0 + 600_000);
        assert_eq!(places.get("book"), Some(TapePlace { position_ms: 600_000, duration_ms: 3_600_000, at: t0 + 600_000, finished: false }));
        // Back after half a minute: on from where it is; after two minutes, three seconds back.
        assert_eq!(keeper.resumed(600., t0 + 630_000), None);
        keeper.paused(&mut places, "book", 600., HOUR, t0 + 630_000);
        assert_eq!(keeper.resumed(600., t0 + 750_000), Some(597.));
        // Left for another track at twelve minutes, and come back to a day later: thirty seconds back.
        keeper.left(&mut places, "book", 720., HOUR, t0 + 800_000);
        assert_eq!(keeper.came_on(&places, "book", t0 + 800_000 + 25 * 3_600_000), Some(690.));
        // An hour later, twenty seconds back; without smart rewind, exactly where it was.
        assert_eq!(keeper.came_on(&places, "book", t0 + 800_000 + 3_600_000), Some(700.));
        keeper.smart_rewind = false;
        assert_eq!(keeper.came_on(&places, "book", t0 + 900_000), Some(720.));
        keeper.smart_rewind = true;
        // Put on from the top, the place not written over by the first moments.
        keeper.left(&mut places, "book", 2., HOUR, t0 + 900_000);
        assert_eq!(places.get("book").map(|p| p.position_ms), Some(720_000));
        // Nearly at the end: heard, and from the top next time.
        keeper.left(&mut places, "book", HOUR - 20., HOUR, t0 + 1_000_000);
        assert!(places.get("book").unwrap().finished);
        assert_eq!(keeper.came_on(&places, "book", t0 + 1_000_001), None);
        // 97 per cent of a short one is heard too.
        keeper.left(&mut places, "short", 59., 60., t0);
        assert!(places.get("short").unwrap().finished);
        // Run out by itself.
        keeper.ran_out(&mut places, "other", 1800., t0);
        assert_eq!(places.get("other"), Some(TapePlace { position_ms: 1_800_000, duration_ms: 1_800_000, at: t0, finished: true }));
        // Begun again from the top of a heard one: a fresh place may be written.
        keeper.left(&mut places, "other", 5., 1800., t0 + 1);
        assert_eq!(places.get("other").map(|p| (p.position_ms, p.finished)), Some((5_000, false)));
        // A place with under half a minute left is not gone back to, whatever it says.
        places.put("end", Some(TapePlace { position_ms: 1_780_001, duration_ms: 1_810_000, at: t0, finished: false }));
        assert_eq!(keeper.came_on(&places, "end", t0 + 1), None);
    }

    #[test]
    fn rewinds_as_the_phone_does() {
        assert_eq!(rewind_ms_for(0), 3_000);
        assert_eq!(rewind_ms_for(5 * 60_000 - 1), 3_000);
        assert_eq!(rewind_ms_for(5 * 60_000), 10_000);
        assert_eq!(rewind_ms_for(60 * 60_000), 20_000);
        assert_eq!(rewind_ms_for(24 * 60 * 60_000), 30_000);
    }
}

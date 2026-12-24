//! A listen written down, as the phone writes its own (src/lib/player/session.ts and
//! db/history.ts recordPlay, recordSkip, recordTapeListen in the Android repo): the time actually
//! spent listening, by the wall clock while the music plays (pausing stops the count, seeking
//! does not add to it); a play once 30 seconds are heard, or half of a song under a minute, or
//! the song ran to its end; a skip only for the one gesture that means it, moving on from a song
//! while it played; a tape kept apart in `tape_listens`, a stretch of 30 seconds or more. The
//! sync reads what is written here (sync::listens), as Stats and Recap do.

use rusqlite::{Connection, params};

use crate::library::Track;

/// A listen in progress (Session).
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub track: Track,
    pub started_at: i64,
    accumulated_ms: i64,
    /// Since when it has been playing, none while paused.
    resumed_at: Option<i64>,
}

/// A listen finished, ready to be written down (Play).
#[derive(Debug, Clone, PartialEq)]
pub struct Play {
    pub track: Track,
    pub started_at: i64,
    pub seconds_played: f64,
    pub completed: bool,
}

impl Session {
    /// [track] come on at [now], playing or waiting to (beginSession).
    pub fn begin(track: Track, playing: bool, now: i64) -> Session {
        Session { track, started_at: now, accumulated_ms: 0, resumed_at: playing.then_some(now) }
    }

    /// Paused or played again at [now]: the stretch just ended folded into the total, or a new
    /// one opened (setSessionPlaying).
    pub fn set_playing(&mut self, playing: bool, now: i64) {
        match (playing, self.resumed_at) {
            (true, None) => self.resumed_at = Some(now),
            (false, Some(since)) => {
                self.accumulated_ms += (now - since).max(0);
                self.resumed_at = None;
            }
            _ => {}
        }
    }

    /// The listen as it ended at [now] (finishSession).
    pub fn finish(self, completed: bool, now: i64) -> Play {
        let pending = self.resumed_at.map_or(0, |since| (now - since).max(0));
        Play { track: self.track, started_at: self.started_at, seconds_played: (self.accumulated_ms + pending) as f64 / 1000., completed }
    }
}

/// How much of a song has to be heard to count as a play (minimumSecondsFor): 30 seconds, half
/// of one under a minute; a length of nought is not knowing it, 30 again.
pub fn minimum_seconds_for(duration_sec: f64) -> f64 {
    if duration_sec > 0. && duration_sec < 60. { duration_sec / 2. } else { 30. }
}

/// Whether [play] is one (countsAsPlay): run to its end, or heard long enough.
pub fn counts_as_play(play: &Play) -> bool {
    play.completed || play.seconds_played >= minimum_seconds_for(play.track.duration_sec)
}

/// A stretch of a tape shorter than this is a tape looked into, not listened to.
const TAPE_LISTEN_LEAST_SEC: f64 = 30.;

/// Writes down a listen that ended (flushSession): a tape's stretch apart; a song's play where
/// it counts as one, and a skip where [skipped] (moved on from while it played) even where it
/// does not. Each separately, so that failing to write one does not lose the other.
pub fn ended(db: &Connection, play: &Play, tape: bool, skipped: bool) {
    let track = &play.track;
    let started = play.started_at;
    if tape {
        if play.seconds_played >= TAPE_LISTEN_LEAST_SEC
            && let Err(error) = db.execute(
                "INSERT INTO tape_listens (track_id, started_at, seconds_played) VALUES (?1, ?2, ?3)",
                params![track.id, started, play.seconds_played],
            )
        {
            eprintln!("a stretch of a tape could not be written down: {error}");
        }
        return;
    }
    if counts_as_play(play)
        && let Err(error) = db.execute(
            "INSERT INTO plays (track_id, title, artist, filename, started_at, seconds_played, completed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![track.id, track.title, track.artist, track.filename, started, play.seconds_played, play.completed],
        )
    {
        eprintln!("a play could not be written down: {error}");
    }
    if skipped
        && let Err(error) = db.execute(
            "INSERT INTO skips (track_id, title, artist, started_at, seconds_played, duration_sec) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![track.id, track.title, track.artist, started, play.seconds_played, track.duration_sec],
        )
    {
        eprintln!("a skip could not be written down: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(seconds: f64) -> Track {
        Track { id: "desktop:1".into(), title: "Song".into(), duration_sec: seconds, ..Track::default() }
    }

    /// Paused time is not counted; a short song counts at its half; a skip is written beside a
    /// play that counts, and alone for one that does not; a tape apart, from 30 seconds.
    #[test]
    fn listens_are_written_as_the_phone_writes_them() {
        let mut session = Session::begin(track(200.), true, 1_000);
        session.set_playing(false, 11_000);
        session.set_playing(true, 60_000);
        let play = session.finish(false, 85_000);
        assert_eq!(play.seconds_played, 35.);
        assert!(counts_as_play(&play));
        assert!(!counts_as_play(&Session::begin(track(200.), true, 0).finish(false, 29_000)));
        assert!(counts_as_play(&Session::begin(track(40.), true, 0).finish(false, 20_000)));
        assert!(counts_as_play(&Session::begin(track(0.), false, 0).finish(true, 1)));
        let db = Connection::open_in_memory().unwrap();
        crate::db::migrate(&db).unwrap();
        ended(&db, &play, false, true);
        ended(&db, &Session::begin(track(200.), true, 0).finish(false, 5_000), false, true);
        ended(&db, &Session::begin(track(3600.), true, 0).finish(false, 20_000), true, false);
        ended(&db, &Session::begin(track(3600.), true, 0).finish(false, 40_000), true, false);
        let count = |table: &str| db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!((count("plays"), count("skips"), count("tape_listens")), (1, 2, 1));
    }
}

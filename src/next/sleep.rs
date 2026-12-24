//! The sleep timer: pause after a while, or when the song playing ends, the last half minute
//! getting quieter. The phone keeps it in its playback service (sleep/SleepTimer.kt, its rules
//! in SleepPlan.kt) and words and reads it in the app (player/sleep.ts); the desktop keeps it
//! beside its player, on the window's thread, and both halves are here: the rules (held to the
//! phone's own tests), the wording and the remembered choice (held to the phone's answers), and
//! the timer itself, which `playing` asks and acts on.
//!
//! As on the phone it counts on the clock, not in music heard; paused by hand, it goes on
//! counting, and if it runs out then it only clears. Nothing is written down: a timer does not
//! outlive the app, and what is remembered is only what it was last set to.

use super::words::SleepWords;

/// The durations offered, in minutes (SLEEP_PRESETS).
pub const SLEEP_PRESETS: [u32; 5] = [15, 30, 45, 60, 90];
/// What a typed duration starts with before anything was chosen (DEFAULT_SLEEP_MINUTES).
pub const DEFAULT_SLEEP_MINUTES: u32 = 30;
/// The longest a typed duration may be: twelve hours (MAX_SLEEP_MINUTES).
pub const MAX_SLEEP_MINUTES: u32 = 720;

/// How long the music takes to go quiet (FADE_MS).
pub const FADE_MS: u64 = 30_000;
/// How far ahead of the pause the fade reaches silence (SINK_LEAD_MS): the sound card holds a
/// little of it before it is heard, and a pause on music still faintly heard is a cut.
pub const SINK_LEAD_MS: u64 = 750;
/// Shorter than this is a pause button (MIN_SLEEP_MS).
pub const MIN_SLEEP_MS: u64 = 1_000;
/// A day: past it the number is a slip of the finger (MAX_SLEEP_MS).
pub const MAX_SLEEP_MS: u64 = 24 * 60 * 60 * 1000;

/// What a timer that has run out does (Expiry).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expiry {
    /// Nothing was playing: the timer goes, nothing else changes.
    Clear,
    Pause,
    /// Left playing, and paused when the song comes to its end.
    FinishTrack,
}

/// What happens when the time is up (atExpiry).
pub fn at_expiry(playing: bool, finish_track: bool) -> Expiry {
    match (playing, finish_track) {
        (false, _) => Expiry::Clear,
        (true, true) => Expiry::FinishTrack,
        (true, false) => Expiry::Pause,
    }
}

/// When the fade begins and when it reaches silence, or none (fadeWindow): none for a song let
/// finish, whose own ending is its own; a timer shorter than the fade is all fade.
pub fn fade_window(start: u64, deadline: u64, fade: bool, finish_track: bool) -> Option<(u64, u64)> {
    if !fade || finish_track {
        return None;
    }
    let silent_at = deadline.saturating_sub(SINK_LEAD_MS);
    let from = start.max(deadline.saturating_sub(FADE_MS));
    (silent_at > from).then_some((from, silent_at))
}

/// The length a timer was asked for, if it is one that can be kept (sleepLength): none under a
/// second, a day at most.
pub fn sleep_length(asked_ms: Option<i64>) -> Option<u64> {
    let asked = asked_ms?;
    if asked < MIN_SLEEP_MS as i64 {
        return None;
    }
    Some((asked as u64).min(MAX_SLEEP_MS))
}

/// The minutes a typed line means (minutesFrom): whole minutes in digits, one to twelve hours;
/// nothing rounded or held to a limit.
pub fn minutes_from(typed: &str) -> Option<u32> {
    let cleaned = crate::text::trim_js(typed);
    if cleaned.is_empty() || cleaned.len() > 4 || !cleaned.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minutes: u32 = cleaned.parse().ok()?;
    (1..=MAX_SLEEP_MINUTES).contains(&minutes).then_some(minutes)
}

/// What is remembered between one night and the next (SleepPreferences), kept under
/// `player:sleepTimer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub minutes: u32,
    pub finish_track: bool,
}

impl Preferences {
    /// As the setting was kept, a field at a time, anything unreadable its default
    /// (preferencesFrom).
    pub fn from(saved: Option<&str>) -> Preferences {
        let stored: serde_json::Value = serde_json::from_str(saved.unwrap_or("null")).unwrap_or(serde_json::Value::Null);
        // String(number) of a whole number is its digits; of anything else, something
        // minutesFrom refuses.
        let minutes = stored
            .get("minutes")
            .and_then(serde_json::Value::as_f64)
            .filter(|m| m.fract() == 0. && m.is_finite() && *m >= 0.)
            .and_then(|m| minutes_from(&format!("{m}")));
        Preferences { minutes: minutes.unwrap_or(DEFAULT_SLEEP_MINUTES), finish_track: stored.get("finishTrack") == Some(&serde_json::Value::Bool(true)) }
    }

    /// As the setting keeps them (preferencesToSetting).
    pub fn stored(self) -> String {
        format!("{{\"minutes\":{},\"finishTrack\":{}}}", self.minutes, self.finish_track)
    }
}

/// What kind of timer there is (SleepTimer's Kind; the end of a tape's chapter is the phone's,
/// whose tapes have chapters).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Off,
    Duration,
    EndOfTrack,
}

/// The timer as the screen is told of it (SleepTimer): `ends_at` on the wall clock in
/// milliseconds, none where there is no time to count.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shown {
    pub kind: Kind,
    pub ends_at: Option<f64>,
    pub finish_track: bool,
    pub fade: bool,
    pub finishing: bool,
}

/// How long a duration has left at [now], none where there is no counting (remainingMs).
pub fn remaining_ms(timer: &Shown, now: f64) -> Option<f64> {
    if timer.kind != Kind::Duration {
        return None;
    }
    timer.ends_at.map(|ends| (ends - now).max(0.))
}

/// A time left as `12:34` or `1:02:03`, rounded up to the second (formatRemaining).
pub fn format_remaining(ms: f64) -> String {
    if !ms.is_finite() || ms <= 0. {
        return "0:00".into();
    }
    let total = (ms / 1000.).ceil() as u64;
    let (hours, minutes, seconds) = (total / 3600, (total % 3600) / 60, total % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// The one line that says what the timer is doing, none with none set (describeTimer); [tape]
/// says a part where it would say a track.
pub fn describe(timer: &Shown, now: f64, words: &SleepWords, tape: bool) -> Option<String> {
    if timer.kind == Kind::Off {
        return None;
    }
    let line = &words.line;
    let left = remaining_ms(timer, now);
    let Some(left) = left else {
        return Some(if tape { line.tape.end_of_track.clone() } else { line.end_of_track.clone() });
    };
    let time = format_remaining(left);
    let said = |template: &str| template.replace("{time}", &time);
    Some(if timer.finish_track {
        said(if tape { &line.tape.then_to_the_end } else { &line.then_to_the_end })
    } else if timer.fade && left <= FADE_MS as f64 {
        said(&line.fading_out)
    } else {
        said(&line.pauses_in)
    })
}

/// The timer the desktop keeps (SleepTimer), its times on the wind-down's clock
/// (audio::wind_down::now_ms); `playing` asks it and does what it says.
#[derive(Debug, Clone, Copy, Default)]
pub struct Timer {
    pub kind: Kind,
    /// When a duration runs out.
    pub deadline: u64,
    pub finish_track: bool,
    pub fade: bool,
    /// A duration run out, letting the song play to its end.
    pub finishing: bool,
}

impl Timer {
    /// A duration of [ms] from [now] (start), or none where it is no time at all; the fade's
    /// window comes with it, for the wind-down to be booked.
    pub fn duration(asked_ms: i64, finish_track: bool, fade: bool, now: u64) -> (Timer, Option<(u64, u64)>) {
        let Some(length) = sleep_length(Some(asked_ms)) else { return (Timer::default(), None) };
        let deadline = now + length;
        let timer = Timer { kind: Kind::Duration, deadline, finish_track, fade, finishing: false };
        (timer, fade_window(now, deadline, fade, finish_track))
    }

    /// The end of the song playing (untilTrackEnds), where there is one.
    pub fn end_of_track(has_song: bool) -> Timer {
        Timer { kind: if has_song { Kind::EndOfTrack } else { Kind::Off }, ..Timer::default() }
    }

    /// Whether the song playing is the last tonight: the next is not begun, nor crossfaded into
    /// (crossfadeStartMs's stopsHere).
    pub fn stops_here(&self) -> bool {
        self.kind == Kind::EndOfTrack || self.finishing
    }

    /// How long until it runs out, for the window's timer to wake at.
    pub fn due_in(&self, now: u64) -> Option<u64> {
        (self.kind == Kind::Duration && !self.finishing).then_some(self.deadline.saturating_sub(now))
    }

    /// As the screen is told of it, [wall] being the wall clock now and [now] the timer's.
    pub fn shown(&self, now: u64, wall: f64) -> Shown {
        let ends_at = (self.kind == Kind::Duration && !self.finishing).then(|| wall + self.deadline as f64 - now as f64);
        Shown { kind: self.kind, ends_at, finish_track: self.finish_track, fade: self.fade, finishing: self.finishing }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::next::tests::data;
    use crate::next::words;

    /// The phone's SleepPlanTest, case for case.
    #[test]
    fn plans_as_the_phones_service_does() {
        assert_eq!(at_expiry(true, false), Expiry::Pause);
        assert_eq!(at_expiry(true, true), Expiry::FinishTrack);
        assert_eq!(at_expiry(false, false), Expiry::Clear);
        assert_eq!(at_expiry(false, true), Expiry::Clear);
        let start = 1_000_000;
        let deadline = start + 15 * 60_000;
        assert_eq!(fade_window(start, deadline, true, false), Some((deadline - FADE_MS, deadline - SINK_LEAD_MS)));
        assert_eq!(fade_window(start, start + 10_000, true, false), Some((start, start + 10_000 - SINK_LEAD_MS)));
        assert_eq!(fade_window(0, 15 * 60_000, true, true), None);
        assert_eq!(fade_window(0, 15 * 60_000, false, false), None);
        assert_eq!(fade_window(0, SINK_LEAD_MS, true, false), None);
        assert_eq!(fade_window(0, 500, true, false), None);
        assert_eq!(sleep_length(Some(30 * 60_000)), Some(30 * 60_000));
        assert_eq!(sleep_length(Some(MIN_SLEEP_MS as i64)), Some(MIN_SLEEP_MS));
        assert_eq!(sleep_length(None), None);
        assert_eq!(sleep_length(Some(0)), None);
        assert_eq!(sleep_length(Some(-60_000)), None);
        assert_eq!(sleep_length(Some(MIN_SLEEP_MS as i64 - 1)), None);
        assert_eq!(sleep_length(Some(MAX_SLEEP_MS as i64 + 1)), Some(MAX_SLEEP_MS));
        assert_eq!(sleep_length(Some(i64::MAX)), Some(MAX_SLEEP_MS));
    }

    /// What a typed line means, what a kept choice reads as, a time left, and the line that says
    /// it all, as the phone has them.
    #[test]
    fn reads_and_says_as_the_phone_does() {
        let sleep = &data()["sleep"];
        let presets: Vec<u32> = serde_json::from_value(sleep["presets"].clone()).unwrap();
        assert_eq!(presets, SLEEP_PRESETS);
        for case in sleep["typed"].as_array().unwrap() {
            assert_eq!(minutes_from(case[0].as_str().unwrap()).map(u64::from), case[1].as_u64(), "{case}");
        }
        for case in sleep["kept"].as_array().unwrap() {
            let read = Preferences::from(case[0].as_str());
            assert_eq!((u64::from(read.minutes), read.finish_track), (case[1]["minutes"].as_u64().unwrap(), case[1]["finishTrack"] == true), "{case}");
            assert_eq!(read.stored(), case[2].as_str().unwrap());
        }
        for case in sleep["left"].as_array().unwrap() {
            let ms = case[0].as_f64().unwrap_or_else(|| case[0].as_str().unwrap().parse().unwrap());
            assert_eq!(format_remaining(ms), case[1].as_str().unwrap(), "{case}");
        }
        let now = sleep["now"].as_f64().unwrap();
        let words = words::words().sleep;
        for case in sleep["timers"].as_array().unwrap() {
            let t = &case[0];
            let timer = Shown {
                kind: match t["kind"].as_str().unwrap() {
                    "duration" => Kind::Duration,
                    "endOfTrack" => Kind::EndOfTrack,
                    _ => Kind::Off,
                },
                ends_at: t["endsAt"].as_f64(),
                finish_track: t["finishTrack"] == true,
                fade: t["fade"] == true,
                finishing: t["finishing"] == true,
            };
            assert_eq!(remaining_ms(&timer, now), case[1].as_f64(), "{case}");
            assert_eq!(describe(&timer, now, &words, false).as_deref(), case[2].as_str(), "{case}");
            assert_eq!(describe(&timer, now, &words, true).as_deref(), case[3].as_str(), "{case}");
        }
    }

    /// The desktop's timer: its fade booked with it, the end of a song kept, the time told.
    #[test]
    fn keeps_time() {
        let (timer, fade) = Timer::duration(15 * 60_000, false, true, 1_000);
        assert_eq!(timer.deadline, 1_000 + 15 * 60_000);
        assert_eq!(fade, Some((timer.deadline - FADE_MS, timer.deadline - SINK_LEAD_MS)));
        assert_eq!(timer.due_in(2_000), Some(15 * 60_000 - 1_000));
        assert!(!timer.stops_here());
        assert_eq!(timer.shown(1_000, 5e6).ends_at, Some(5e6 + 15. * 60_000.));
        assert_eq!(Timer::duration(500, false, true, 0).0.kind, Kind::Off);
        assert_eq!(Timer::duration(60_000, true, true, 0).1, None);
        assert!(Timer::end_of_track(true).stops_here());
        assert_eq!(Timer::end_of_track(false).kind, Kind::Off);
        let finishing = Timer { finishing: true, ..timer };
        assert!(finishing.stops_here());
        assert_eq!((finishing.due_in(0), finishing.shown(0, 0.).ends_at), (None, None));
    }
}

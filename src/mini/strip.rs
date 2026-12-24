//! What is playing as one of three cards pulled sideways, the phone's TrackStrip.tsx: when a
//! pull is the strip's, where the strip sits for how far the pointer has gone, and what letting
//! go decides. Held to the phone's own handlers, lifted out of its source and run
//! (data/mini.json); nothing here knows about the window.

/// How far the pointer goes sideways before a pull is the strip's at all, smaller than a list
/// row's because nothing scrolls under the bar and the only other thing a press can be is a
/// click (CLAIM); and how much straighter than up or down it has to be (STRAIGHTNESS).
pub const CLAIM: f64 = 14.;
pub const STRAIGHTNESS: f64 = 1.6;

/// How much of a card has to be pulled past for letting go to mean go (COMMIT).
pub const COMMIT: f64 = 0.28;

/// A flick this quick counts however short it was, in points a millisecond (FLICK): without it
/// the only way through is to drag most of a card across.
pub const FLICK: f64 = 0.4;

/// How far a pull past the end of the queue moves the strip for the pointer's way: a rubber
/// band rather than a dead stop, which reads as broken (follow's 0.22).
pub const RUBBER: f64 = 0.22;

/// The place in a queue of [count] one step of [delta] from [from], round the ends where they
/// join ([round], repeat all, and more than one song); none where there is nothing (step).
pub fn step(from: Option<usize>, delta: isize, count: usize, round: bool) -> Option<usize> {
    let from = from? as isize;
    if count == 0 {
        return None;
    }
    let to = from + delta;
    let count = count as isize;
    if (0..count).contains(&to) {
        return Some(to as usize);
    }
    (round && count > 1).then(|| (to + count).rem_euclid(count) as usize)
}

/// Whether a pull [dx] across and [dy] down is the strip's: far enough sideways, and straight
/// enough; never while it has no width or is not to be pulled (onMoveShouldSetPanResponder).
pub fn claims(dx: f64, dy: f64, width: f64, swipes: bool) -> bool {
    if width <= 0. || !swipes {
        return false;
    }
    let across = dx.abs();
    across >= CLAIM && across >= dy.abs() * STRAIGHTNESS
}

/// The queue round the card in the middle, as the strip reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Queue {
    /// The card in the middle, the song the strip is on.
    pub centre: Option<usize>,
    pub count: usize,
    /// The ends of the queue join, as they do on repeat all.
    pub round: bool,
}

impl Queue {
    pub fn behind(&self) -> Option<usize> {
        step(self.centre, -1, self.count, self.round)
    }

    pub fn ahead(&self) -> Option<usize> {
        step(self.centre, 1, self.count, self.round)
    }
}

/// Where the strip sits, begun from [base] and pulled [dx], a card [width] across: with the
/// pointer, a card at most either way, or a little of the way where there is no song on that
/// side to come (follow).
pub fn follow(base: f64, dx: f64, width: f64, queue: Queue) -> f64 {
    let total = base + dx;
    let nothing_there = if total > 0. { queue.behind().is_none() } else { queue.ahead().is_none() };
    if nothing_there {
        return total * RUBBER;
    }
    total.clamp(-width, width)
}

/// What letting go of the strip decides (onPanResponderRelease).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Release {
    /// It was not moved, or has no width: nothing to do.
    Stay,
    /// Back to the song it was on, springing from where it is at [velocity] (`bounciness` 4).
    Back { velocity: f64 },
    /// On to the song at [to]: the cards move one place, the strip is put back by one card the
    /// other way ([nudge]) so that nothing seems to move, and springs home from there at
    /// [velocity] (`bounciness` 0).
    Go { to: usize, nudge: f64, velocity: f64 },
}

/// The strip let go at [total] from its middle, a card [width] across, the pointer going [vx]
/// points a millisecond: on to the song it was pulled towards where it was pulled past
/// [COMMIT] of a card or flicked that way (a flick the other way is a mind changed), back
/// otherwise and where there is no song that way.
pub fn release(total: f64, width: f64, vx: f64, queue: Queue) -> Release {
    if total == 0. || width <= 0. {
        return Release::Stay;
    }
    let forward = total < 0.;
    let moved = total.abs();
    let flicked = vx.abs() > FLICK && vx * total > 0.;
    let target = if forward { queue.ahead() } else { queue.behind() };
    match target {
        Some(to) if moved > width * COMMIT || flicked => Release::Go { to, nudge: if forward { 1. } else { -1. }, velocity: vx },
        _ => Release::Back { velocity: vx },
    }
}

/// How fast the pointer is going, in points a millisecond, from where it was over the last
/// moment: the phone is told a finger's speed by Android at each move, and a mouse's moves come
/// as fast as the mouse sends them, a single one of which says little. A pointer held still
/// before it is let go is going nowhere.
#[derive(Default)]
pub struct Pace {
    /// Where the pointer was, and when, in milliseconds; the last [WINDOW_MS] of them.
    seen: Vec<(f64, f64)>,
}

/// How far back the pointer's pace is measured over.
const WINDOW_MS: f64 = 60.;

impl Pace {
    pub fn at(&mut self, ms: f64, x: f64) {
        self.seen.push((ms, x));
        self.seen.retain(|(when, _)| ms - when <= WINDOW_MS);
    }

    /// Its pace as of [ms], where it was last seen then.
    pub fn now(&mut self, ms: f64, x: f64) -> f64 {
        self.at(ms, x);
        let (Some(first), Some(last)) = (self.seen.first(), self.seen.last()) else { return 0. };
        let took = last.0 - first.0;
        if took <= 0. { 0. } else { (last.1 - first.1) / took }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mini::tests::data;

    fn queue_of(case: &serde_json::Value, centre: &str) -> Queue {
        let count = case["count"].as_u64().unwrap() as usize;
        Queue { centre: Some(case[centre].as_u64().unwrap() as usize), count, round: case["wraps"].as_bool().unwrap() }
    }

    fn place(value: &serde_json::Value) -> Option<usize> {
        value.as_i64().filter(|at| *at >= 0).map(|at| at as usize)
    }

    /// The strip's measures are the phone's, as written there.
    #[test]
    fn its_measures_are_the_phones() {
        let data = data();
        let strip = &data["strip"];
        assert_eq!(strip["claim"].as_f64(), Some(CLAIM));
        assert_eq!(strip["straightness"].as_f64(), Some(STRAIGHTNESS));
        assert_eq!(strip["commit"].as_f64(), Some(COMMIT));
        assert_eq!(strip["flick"].as_f64(), Some(FLICK));
        let pull = &data["pull"];
        assert_eq!(pull["claim"].as_f64(), Some(CLAIM));
        assert_eq!(pull["straightness"].as_f64(), Some(STRAIGHTNESS));
    }

    /// A step either way along the queue, round its ends on repeat, as the phone's `step`.
    #[test]
    fn steps_as_the_phone() {
        for case in data()["strip"]["steps"].as_array().unwrap() {
            let from = case["from"].as_i64().unwrap();
            let from = (from >= 0).then_some(from as usize);
            let got = step(from, case["delta"].as_i64().unwrap() as isize, case["count"].as_u64().unwrap() as usize, case["wraps"].as_bool().unwrap());
            assert_eq!(got, place(&case["to"]), "{case}");
        }
    }

    /// A pull is the strip's where the phone's would be.
    #[test]
    fn claims_as_the_phone() {
        for case in data()["strip"]["claims"].as_array().unwrap() {
            let got = claims(case["dx"].as_f64().unwrap(), case["dy"].as_f64().unwrap(), case["width"].as_f64().unwrap(), case["swipes"].as_bool().unwrap());
            assert_eq!(got, case["claims"].as_bool().unwrap(), "{case}");
        }
    }

    /// The strip sits where the phone's does for a pull, rubber at the ends.
    #[test]
    fn follows_as_the_phone() {
        for case in data()["strip"]["follows"].as_array().unwrap() {
            let got = follow(case["base"].as_f64().unwrap(), case["dx"].as_f64().unwrap(), case["width"].as_f64().unwrap(), queue_of(case, "centre"));
            assert!((got - case["at"].as_f64().unwrap()).abs() < 1e-9, "{case}: {got}");
        }
    }

    /// Letting go decides what the phone's decides: the song gone to, the strip's nudge and the
    /// spring it settles on, or the spring back.
    #[test]
    fn lets_go_as_the_phone() {
        for case in data()["strip"]["releases"].as_array().unwrap() {
            let got = release(case["total"].as_f64().unwrap(), case["width"].as_f64().unwrap(), case["vx"].as_f64().unwrap(), queue_of(case, "centre"));
            match got {
                Release::Stay => {
                    assert!(case["went"].is_null() && case["spring"].is_null(), "{case}");
                }
                Release::Back { velocity } => {
                    assert!(case["went"].is_null(), "{case}");
                    let spring = &case["spring"];
                    assert_eq!(spring["toValue"].as_f64(), Some(0.), "{case}");
                    assert_eq!(spring["velocity"].as_f64(), Some(velocity), "{case}");
                    assert_eq!((spring["bounciness"].as_f64(), spring["speed"].as_f64()), (Some(4.), Some(16.)), "{case}");
                }
                Release::Go { to, nudge, velocity } => {
                    assert_eq!(place(&case["went"]), Some(to), "{case}");
                    assert_eq!(place(&case["shown"]), Some(to), "{case}");
                    assert!(case["spring"].is_null() && case["tick"].as_bool().unwrap(), "{case}");
                    assert_eq!(case["nudge"].as_f64(), Some(nudge), "{case}");
                    assert_eq!(case["fling"].as_f64(), Some(velocity), "{case}");
                }
            }
        }
    }

    /// A pointer's pace is its way over the last moment, nothing once it has stood still.
    #[test]
    fn a_pointer_held_still_has_no_pace() {
        let mut pace = Pace::default();
        for (ms, x) in [(0., 0.), (8., -10.), (16., -20.), (24., -30.)] {
            pace.at(ms, x);
        }
        assert!((pace.now(32., -40.) - -1.25).abs() < 1e-9);
        let mut still = Pace::default();
        for (ms, x) in [(0., 0.), (8., -10.), (16., -20.)] {
            still.at(ms, x);
        }
        assert_eq!(still.now(200., -20.), 0.);
    }
}

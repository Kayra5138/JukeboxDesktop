//! How a record and a cassette's reels turn (the phone's CoverFace.tsx `useSongTurn` and
//! `useTurning`), worked out apart from the window so that it can be tried on its own. The phone
//! hands each stretch of turning to its native side as one animation (`Animated.timing`): from
//! one turn to another over a while, eased, and then on at a steady speed. Here each stretch is a
//! [`Stretch`], handed to the window's `Turning` (ui/moments.slint), which moves it with a
//! `Moment`, and to nothing else: so that Hold the decoration still holds it as it holds every
//! clocked movement. Turns are whole turns; times are milliseconds of a clock of the caller's.

use super::data;

/// How a stretch is eased, by the phone's names (Easing.linear, in, out, inOut of quad; out of
/// cubic), numbered as `Curves.turning` reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ease {
    Linear = 0,
    InQuad = 1,
    OutQuad = 2,
    InOutQuad = 3,
    OutCubic = 4,
}

impl Ease {
    pub fn at(self, t: f64) -> f64 {
        let t = t.clamp(0., 1.);
        match self {
            Ease::Linear => t,
            Ease::InQuad => t * t,
            Ease::OutQuad => 1. - (1. - t) * (1. - t),
            Ease::InOutQuad => {
                if t < 0.5 {
                    2. * t * t
                } else {
                    1. - (-2. * t + 2.).powi(2) / 2.
                }
            }
            Ease::OutCubic => 1. - (1. - t).powi(3),
        }
    }
}

/// One stretch of turning: from [from] to [to] over [lead] milliseconds, eased, and then on at
/// [rate] turns a millisecond for [run] milliseconds more (none where it stops there).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    pub lead: f64,
    pub ease: Ease,
    pub rate: f64,
    pub run: f64,
}

impl Stretch {
    /// Put at [turn] and left there.
    pub fn at(turn: f64) -> Stretch {
        Stretch { from: turn, to: turn, lead: 0., ease: Ease::Linear, rate: 0., run: 0. }
    }

    /// Going round at [rate] turns a millisecond from [turn], for as long as the phone hands a
    /// steady turning over in one (RUN_S).
    pub fn steady(turn: f64, rate: f64) -> Stretch {
        Stretch { from: turn, to: turn, lead: 0., ease: Ease::Linear, rate, run: data().turning.run_s * 1000. }
    }

    /// How long it lasts.
    pub fn length(&self) -> f64 {
        self.lead + self.run
    }

    /// The turn [gone] milliseconds into it, held at its end beyond that (as `Turning` has it).
    pub fn turn_after(&self, gone: f64) -> f64 {
        let gone = gone.clamp(0., self.length());
        if gone < self.lead {
            self.from + (self.to - self.from) * self.ease.at(gone / self.lead)
        } else {
            self.to + (gone - self.lead) * self.rate
        }
    }
}

/// A stretch and when it was handed over.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Handed {
    stretch: Stretch,
    at: f64,
}

impl Handed {
    fn turn_at(&self, now: f64) -> f64 {
        self.stretch.turn_after(now - self.at)
    }

    fn over_at(&self) -> f64 {
        self.at + self.stretch.length()
    }
}

/// Turns of a record for [seconds] of the song: one every RECORD_TURN_MS of it (turnsAt).
pub fn turns_at(seconds: f64) -> f64 {
    seconds * 1000. / data().record_turn_ms
}

/// How many whole turns a record goes through to a jump of [turns]: all of them up to SPIN_ALL,
/// so that five seconds on is once round and ten twice; past that ever fewer for each further
/// one, and never more than SPIN_MOST (spunThrough).
pub fn spun_through(turns: f64) -> f64 {
    let t = &data().turning;
    if turns <= t.spin_all { turns.floor() } else { t.spin_most.min((t.spin_all + 1.5 * (turns / t.spin_all).log2()).floor()) }
}

/// What a record goes by at a reading: where the song is, whether the player is in sight, whether
/// the record is to turn (playing, and the decoration not held still), how fast the song plays,
/// which song it is, and whether the decoration is held still.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub position: f64,
    pub live: bool,
    pub turning: bool,
    pub speed: f64,
    pub track: String,
    pub still: bool,
}

/// Where the record had the song as last handed over (`held` in useSongTurn).
#[derive(Debug, Clone)]
struct Held {
    pos: f64,
    at: f64,
    turn: f64,
    running: bool,
    rate: f64,
    track: String,
    live: bool,
}

/// The song and the record when a hand took the seek bar, and where it has the song now.
#[derive(Debug, Clone, Copy)]
struct Scrub {
    pos: f64,
    turn: f64,
    at: f64,
}

/// The record's turn (useSongTurn): where the song is, at one turn every RECORD_TURN_MS of it, so
/// that a moment of the song is always the same angle of the record; faster or slower with the
/// song's speed, and still where the song is stopped. Moved on, it is spun there through the
/// turns between, or back through them (see [`spun_through`]); another song is turned on to,
/// never back; coming into sight it is put where the song has got to. Stopping, it runs down
/// through about as much of the song as the player goes on for. Followed from the position the
/// player reports four times a second, with the steady turning handed over between: only a
/// reading that is not where the record has the song moves it otherwise. And while the seek bar
/// is held, turned with the hand from the time under it. Held still, upright.
pub struct SongTurn {
    held: Held,
    scrub: Option<Scrub>,
    coasting: f64,
    aimed: Option<(f64, f64)>,
    still: bool,
    handed: Handed,
}

impl SongTurn {
    /// Begun as the record comes into being, at [reading] and [now]: put where the song is (or
    /// upright, held still), not turning yet.
    pub fn new(reading: &Reading, now: f64) -> SongTurn {
        let turn = if reading.still { 0. } else { turns_at(reading.position) };
        SongTurn {
            held: Held {
                pos: reading.position,
                at: now,
                turn: turns_at(reading.position),
                running: false,
                rate: reading.speed,
                track: reading.track.clone(),
                live: reading.live,
            },
            scrub: None,
            coasting: 0.,
            aimed: None,
            still: reading.still,
            handed: Handed { stretch: Stretch::at(turn), at: now },
        }
    }

    /// Where it is now, in turns.
    pub fn turn_at(&self, now: f64) -> f64 {
        self.handed.turn_at(now)
    }

    fn hand(&mut self, stretch: Stretch, now: f64) -> Option<Stretch> {
        self.handed = Handed { stretch, at: now };
        Some(stretch)
    }

    /// The seek bar held, the song at [under] seconds under the hand; or let go (None). What it
    /// is to be handed, if anything.
    pub fn scrubbed(&mut self, under: Option<f64>, now: f64) -> Option<Stretch> {
        if self.still {
            return None;
        }
        match under {
            Some(under) => {
                let scrub = *self.scrub.get_or_insert_with(|| {
                    // Taken by the hand: stopped where it is, and turned from there with it.
                    let was = &self.held;
                    let gone = if was.running { (now - was.at) / 1000. * was.rate } else { 0. };
                    Scrub { pos: was.pos + gone, turn: was.turn + turns_at(gone), at: was.pos + gone }
                });
                self.scrub = Some(Scrub { at: under, ..scrub });
                self.hand(Stretch::at(scrub.turn + turns_at(under - scrub.pos)), now)
            }
            None => {
                let let_go = self.scrub.take()?;
                // Let go: where the song is going, and on from there if it plays.
                let at = let_go.turn + turns_at(let_go.at - let_go.pos);
                self.held = Held { pos: let_go.at, at: now, turn: at, ..self.held.clone() };
                self.aimed = Some((let_go.at, now));
                let stretch = if self.held.running { Stretch::steady(at, turns_at(self.held.rate) / 1000.) } else { Stretch::at(at) };
                self.hand(stretch, now)
            }
        }
    }

    /// A reading of the player at [now]: what it is to be handed, if anything.
    pub fn read(&mut self, reading: &Reading, now: f64) -> Option<Stretch> {
        let t = &data().turning;
        if reading.still != self.still {
            self.still = reading.still;
            if reading.still {
                // Held still from now: whatever it was doing stopped, and the record set upright.
                self.scrub = None;
                return self.hand(Stretch::at(0.), now);
            }
            // Let go again: put where the song is, as when it came into being.
            *self = SongTurn::new(reading, now);
        }
        if self.still || self.scrub.is_some() {
            return None;
        }
        if let Some((seconds, since)) = self.aimed {
            if (reading.position - seconds).abs() > 1.5 && now - since < 1000. {
                return None;
            }
            self.aimed = None;
        }
        let was = self.held.clone();
        let gone = if was.running { (now - was.at) / 1000. * was.rate } else { 0. };
        // Where the record has the song, and the turn it shows for it.
        let expected = was.pos + gone;
        let shown = was.turn + turns_at(gone);
        let run = reading.turning && reading.live;
        let gap = reading.position - expected;
        let another = reading.track != was.track;
        let woke = reading.live && !was.live;
        let jumped = gap.abs() > t.seek_gap_s;
        let changed = run != was.running || (run && (reading.speed - was.rate).abs() > 0.005);
        // Stopped, it is put exactly where the song stopped, which the reading after a stop says
        // more truly than the one before.
        let settled = !run && gap.abs() > 0.01;
        let drifted = run && gap.abs() > t.drift_s;
        let plain = !another && !jumped && !changed && !woke;
        if plain && !settled && !drifted {
            // The steady turning handed over in one has run its length: on from where it is.
            if run && now >= self.handed.over_at() {
                let turn = self.turn_at(now);
                return self.hand(Stretch::steady(turn, turns_at(reading.speed) / 1000.), now);
            }
            return None;
        }
        if plain && now < self.coasting {
            return None;
        }

        let mut to = shown + turns_at(gap);
        let mut at = reading.position;
        let mut spin = t.spin_ms;
        // Stopped, it runs down from where it is, through about as much of the song as the player
        // goes on for once told to stop; the next reading says where the song stopped, and it
        // settles there, which is then only a few degrees.
        let stopping = was.running && !run;
        let coast = stopping && !another && !jumped;
        if coast {
            at = expected + t.coast_s * was.rate;
            to = shown + turns_at(t.coast_s * was.rate);
        }
        if another {
            // On to the angle the new song's place has, never back.
            let ahead = (turns_at(reading.position) - shown).rem_euclid(1.);
            to = shown + ahead;
        } else if jumped {
            let way = turns_at(gap);
            let whole = spun_through(way.abs());
            to = shown + way.signum() * (whole + way.abs() % 1.);
            spin = t.spin_ms + t.spin_ms_a_turn * whole;
        }
        let rate = turns_at(reading.speed) / 1000.;
        self.held = Held { pos: at, at: now, turn: to, running: run, rate: reading.speed, track: reading.track.clone(), live: reading.live };
        self.coasting = if coast { now + t.coast_s * 2000. } else { 0. };
        let stretch = if coast {
            // Running down evenly from the speed it had: as long again as that would take at full speed.
            Stretch { from: shown, to, lead: t.coast_s * 2000., ease: Ease::OutQuad, rate: 0., run: 0. }
        } else if settled && !stopping && plain {
            // A little off where the song stopped: there, gently rather than at once.
            Stretch { from: shown, to, lead: t.settle_ms, ease: Ease::InOutQuad, rate: 0., run: 0. }
        } else if drifted && plain {
            // Caught up while it goes on, to be where the song is a moment from now, and on from there.
            let end = to + turns_at(t.catch_up_ms / 1000. * reading.speed);
            Stretch { from: shown, to: end, lead: t.catch_up_ms, ease: Ease::Linear, rate, run: t.run_s * 1000. }
        } else if (another || jumped) && !woke {
            // Where the song will be by the time it has been spun there, if it is playing.
            let end = to + if run { turns_at(spin / 1000. * reading.speed) } else { 0. };
            Stretch { from: shown, to: end, lead: spin, ease: Ease::OutCubic, rate: if run { rate } else { 0. }, run: if run { t.run_s * 1000. } else { 0. } }
        } else if run {
            Stretch::steady(to, rate)
        } else {
            Stretch::at(to)
        };
        self.hand(stretch, now)
    }
}

/// A cassette's reels going round (useTurning): once every REEL_TURN_MS while [on], speeding up
/// over EASE_MS as they start and running down over as long when they stop, as a deck's do. The
/// speeding up and the running down each cover the turn the full speed would in half the time, so
/// that there is no jump between them and the speed of turning.
pub struct Reels {
    on: bool,
    handed: Handed,
}

impl Default for Reels {
    fn default() -> Reels {
        Reels { on: false, handed: Handed { stretch: Stretch::at(0.), at: 0. } }
    }
}

impl Reels {
    pub fn turn_at(&self, now: f64) -> f64 {
        self.handed.turn_at(now)
    }

    /// Whether they are to turn at [now]: what is to be handed, if anything.
    pub fn read(&mut self, on: bool, now: f64) -> Option<Stretch> {
        let d = data();
        let period = d.reel_turn_ms;
        let ease = d.turning.ease_ms;
        let eased = ease / period / 2.;
        let from = self.turn_at(now).rem_euclid(1.);
        let stretch = match (self.on, on) {
            (false, true) => Stretch { from, to: from + eased, lead: ease, ease: Ease::InQuad, rate: 1. / period, run: d.turning.run_s * 1000. },
            (true, false) => Stretch { from, to: from + eased, lead: ease, ease: Ease::OutQuad, rate: 0., run: 0. },
            // Turned for as long as a stretch lasts: on from where they are.
            (true, true) if now >= self.handed.over_at() => Stretch::steady(from, 1. / period),
            _ => return None,
        };
        self.on = on;
        self.handed = Handed { stretch, at: now };
        Some(stretch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(position: f64, turning: bool) -> Reading {
        Reading { position, live: true, turning, speed: 1., track: "a".into(), still: false }
    }

    /// Spun to a jump through as many turns as the phone's spunThrough says (data/face.json).
    #[test]
    fn spins_through_the_turns_the_phone_does() {
        for case in &data().spun_through {
            assert_eq!(spun_through(case[0]), case[1], "{case:?}");
        }
    }

    /// Playing, it goes round once in five seconds of the song, the steady turning handed over in
    /// one and left alone while the readings agree with it.
    #[test]
    fn turns_once_every_five_seconds_while_it_plays() {
        let mut turn = SongTurn::new(&reading(10., false), 0.);
        assert_eq!(turn.turn_at(0.), 2., "put where the song is");
        let stretch = turn.read(&reading(10., true), 0.).expect("set going");
        assert_eq!(stretch, Stretch::steady(2., 1. / 5000.));
        for step in 1..20 {
            let now = f64::from(step) * 250.;
            assert_eq!(turn.read(&reading(10. + now / 1000., true), now), None, "a reading where it has the song");
        }
        assert!((turn.turn_at(5000.) - 3.).abs() < 1e-9, "once round in five seconds");
    }

    /// A jump a minute on is spun through some turns, and on from there while it plays; a
    /// little back, back through the turns between; another song turned on to, never back.
    #[test]
    fn spins_to_a_jump_and_on_to_another_song() {
        let mut turn = SongTurn::new(&reading(0., false), 0.);
        turn.read(&reading(0., true), 0.);
        let on = turn.read(&reading(60., true), 1000.).expect("spun");
        assert_eq!(on.ease, Ease::OutCubic);
        assert!((on.from - 0.2).abs() < 1e-9);
        let whole = spun_through(turns_at(59.));
        assert!(on.to > on.from + whole, "on through the turns between");
        assert!(on.rate > 0., "and on from there while it plays");
        assert_eq!(on.lead, 350. + 120. * whole);

        let back = turn.read(&reading(52., true), 3000.).expect("spun back");
        assert!(back.to < back.from, "back through them");

        let next = turn.read(&Reading { track: "b".into(), ..reading(0., true) }, 4000.).expect("another song");
        assert!(next.to >= next.from && next.to < next.from + 1. + turns_at(0.35), "on to its angle, never back");
    }

    /// Paused, it runs down through about as much of the song as the player goes on for, gently,
    /// and does not turn again until it plays.
    #[test]
    fn runs_down_when_it_stops() {
        let mut turn = SongTurn::new(&reading(0., false), 0.);
        turn.read(&reading(0., true), 0.);
        let stop = turn.read(&reading(1., false), 1000.).expect("stopping");
        assert_eq!(stop.ease, Ease::OutQuad);
        assert_eq!(stop.rate, 0.);
        assert!((stop.to - stop.from - turns_at(0.15)).abs() < 1e-9);
        assert_eq!(turn.read(&reading(1.15, false), 1100.), None, "left to run down");
        assert_eq!(turn.read(&reading(1.15, false), 1400.), None, "where it stopped");
    }

    /// Held still: upright at once, and not moved by a reading or the seek bar; let go, put where
    /// the song is.
    #[test]
    fn holds_still_upright() {
        let mut turn = SongTurn::new(&reading(12., false), 0.);
        turn.read(&reading(12., true), 0.);
        let still = Reading { still: true, ..reading(13., true) };
        assert_eq!(turn.read(&still, 1000.), Some(Stretch::at(0.)));
        assert_eq!(turn.read(&Reading { still: true, ..reading(40., true) }, 2000.), None);
        assert_eq!(turn.scrubbed(Some(20.), 2100.), None);
        let back = turn.read(&reading(41., true), 3000.).expect("going again");
        assert_eq!(back, Stretch::steady(turns_at(41.), 1. / 5000.));
    }

    /// The seek bar held turns it with the hand, and let go it is where the song is going.
    #[test]
    fn turns_with_the_seek_bar() {
        let mut turn = SongTurn::new(&reading(0., false), 0.);
        turn.read(&reading(0., true), 0.);
        let held = turn.scrubbed(Some(10.), 1000.).expect("turned");
        assert!((held.to - turns_at(10.)).abs() < 1e-9);
        assert_eq!(turn.read(&reading(1.25, true), 1250.), None, "readings wait for the hand");
        let let_go = turn.scrubbed(None, 1500.).expect("let go");
        assert!((let_go.from - turns_at(10.)).abs() < 1e-9 && let_go.rate > 0.);
        assert_eq!(turn.read(&reading(1.5, true), 1600.), None, "a reading from before the seek is not taken");
    }

    /// The reels speed up as they start and run down as they stop, each over the phone's EASE_MS,
    /// with no jump in speed between that and turning once every REEL_TURN_MS.
    #[test]
    fn reels_speed_up_and_run_down() {
        let mut reels = Reels::default();
        let start = reels.read(true, 0.).expect("started");
        assert_eq!(start.ease, Ease::InQuad);
        let (a, b) = (start.turn_after(start.lead - 1.), start.turn_after(start.lead + 1.));
        assert!(((b - a) / 2. - 1. / 2400.).abs() < 1e-5, "full speed as it comes up to it");
        assert_eq!(reels.read(true, 500.), None);
        let stop = reels.read(false, 3000.).expect("stopping");
        assert_eq!(stop.ease, Ease::OutQuad);
        assert_eq!(stop.rate, 0.);
        assert!(stop.from < 1. && stop.to > stop.from);
    }
}

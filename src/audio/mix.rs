//! The songs one after the other on one output, as the phone's Crossfade 2.0 makes them
//! (Crossfader.kt, MixIn.kt, Prefix.kt): the song playing, the next one opened and
//! its opening decoded ahead, and at the booked place the next one mixed into the one going out
//! sample by sample along the fade curve. When the one going out ends, the next one carries on
//! from the frame after the last one mixed: here it is the same decoding that was mixed in, so
//! nothing is decoded twice, dropped or repeated, and with nothing booked the next song's first
//! frame follows the last one's at once (gapless). There are no clocks to agree and nothing is
//! sped up or slowed.
//!
//! The mixer renders frames into a buffer and knows nothing of a sound card: the player hands
//! what it renders on to the card, and the tests render it offline and look at every sample.

use std::collections::VecDeque;

use super::fade::fade_gain;
use super::loudness::Levelling;
use crate::trim::Part;

/// Something that gives frames, two channels side by side at the sound card's rate.
pub trait Sound {
    /// Adds the next frames to [out]; false when there are no more.
    fn next(&mut self, out: &mut Vec<f32>) -> bool;
    /// Goes to [seconds] into it; false where it cannot.
    fn seek(&mut self, seconds: f64) -> bool;
}

/// A song in the mixer: its sound, what of it is decoded and not yet played, and how far it
/// has been played.
pub struct Song {
    pub id: String,
    sound: Box<dyn Sound>,
    ahead: VecDeque<f32>,
    spent: bool,
    /// Frames of it played since [began].
    taken: u64,
    /// Where in it the playing began, in seconds: its part's start, or where a seek went.
    began: f64,
    /// The part of the file that is played, and how many frames of it are left before its end
    /// where that is before the file's.
    part: Part,
    left: Option<u64>,
    scratch: Vec<f32>,
    /// Its loudness evened out as its frames are taken, by its own gain (the phone's
    /// LoudnessProcessor, ahead of the mix-in): the song coming into a crossfade is levelled
    /// as well as the one going out, each by its own. At the mixer's rate.
    levelling: Levelling,
    rate: u32,
    /// How many of its own seconds go by in a second heard: one, or the speed it is played at
    /// (a tape's, the music's Nightcore or Slowed).
    speed: f64,
}

impl Song {
    pub fn new(id: impl Into<String>, sound: Box<dyn Sound>) -> Song {
        Song {
            id: id.into(),
            sound,
            ahead: VecDeque::new(),
            spent: false,
            taken: 0,
            began: 0.,
            part: Part::default(),
            left: None,
            scratch: Vec::new(),
            levelling: Levelling::default(),
            rate: 48_000,
            speed: 1.,
        }
    }

    /// The same song, its frames made at [speed]: where it is and how long a crossfade out of it
    /// lasts are in its own time.
    pub fn at_speed(self, speed: f64) -> Song {
        Song { speed, ..self }
    }

    /// The same song, only [part] of its file played: opened at its start, over at its end. Said
    /// after its speed and once its rate is the mixer's, which its frames are counted by.
    fn of_part(mut self, part: Part) -> Song {
        self.part = part;
        if part.from > 0. {
            self.seek(part.from);
        } else {
            self.left = self.left_from(0.);
        }
        self
    }

    /// How many frames there are from [seconds] into the file to the part's end.
    fn left_from(&self, seconds: f64) -> Option<u64> {
        self.part.to.map(|to| ((to - seconds).max(0.) * f64::from(self.rate) / self.speed).round() as u64)
    }

    /// The level of the frame about to be given at an end that was cut: a song cut where it
    /// sounds would click, so it comes up from silence at the start of its part and goes down to
    /// it at the end, over [EDGE_MS]. Nothing at the file's own ends, nor after a seek.
    fn edge(&self) -> f32 {
        let length = u64::from(self.rate) * EDGE_MS / 1000;
        let share = |frames: u64| if frames < length { (frames + 1) as f32 / (length + 1) as f32 } else { 1. };
        let rise = if self.part.from > 0. && self.began == self.part.from { share(self.taken) } else { 1. };
        rise.min(self.left.map_or(1., |left| share(left)))
    }

    fn frame(&mut self) -> Option<[f32; 2]> {
        if self.left == Some(0) {
            return None;
        }
        while self.ahead.len() < 2 {
            if self.spent {
                return None;
            }
            self.more();
        }
        let left = self.ahead.pop_front().unwrap_or(0.);
        let right = self.ahead.pop_front().unwrap_or(0.);
        self.left = self.left.map(|left| left - 1);
        let gain = self.edge() * self.levelling.next(&self.id, self.rate);
        self.taken += 1;
        Some([left * gain, right * gain])
    }

    fn more(&mut self) {
        self.scratch.clear();
        if !self.sound.next(&mut self.scratch) {
            self.spent = true;
        }
        self.ahead.extend(self.scratch.drain(..));
    }

    /// Decodes a little more of it while fewer than [frames] are waiting; true when it did.
    fn decode_ahead(&mut self, frames: usize) -> bool {
        if self.spent || self.ahead.len() >= frames * 2 {
            return false;
        }
        self.more();
        true
    }

    /// Where in it the next frame is, in seconds.
    fn at(&self, rate: u32) -> f64 {
        self.began + self.taken as f64 / f64::from(rate) * self.speed
    }

    /// Nothing of it played yet, from the beginning of what is played of it.
    fn untouched(&self) -> bool {
        self.taken == 0 && self.began == self.part.from
    }

    /// Goes to [seconds] into the file, no further out than its part's ends.
    fn seek(&mut self, seconds: f64) -> bool {
        let seconds = self.part.held(seconds);
        let done = self.sound.seek(seconds);
        self.left = self.left_from(seconds);
        self.ahead.clear();
        self.spent = false;
        self.taken = 0;
        self.began = seconds;
        self.levelling.restart();
        done
    }
}

/// A crossfade booked for the end of the song playing: from [start] seconds into song [from],
/// song [to] mixed in over [length] seconds of the first's own time (the phone's MixPlan).
#[derive(Debug, Clone, PartialEq)]
pub struct MixPlan {
    pub from: String,
    pub to: String,
    pub start: f64,
    pub length: f64,
    pub equal_power: bool,
}

impl MixPlan {
    /// The same crossfade booked again: booked afresh on anything that might change it, it
    /// mostly has not changed, and one being mixed goes on being mixed.
    fn same_as(&self, other: Option<&MixPlan>) -> bool {
        other.is_some_and(|o| o.from == self.from && o.to == self.to && o.start == self.start && o.length == self.length)
    }
}

/// What happened in a render, at which of its frames.
#[derive(Debug, Clone, PartialEq)]
pub enum Happened {
    /// The song playing ended and [id] carries on from frame [at] of the render, [from] seconds
    /// into itself (what of it was mixed in).
    Joined { at: usize, id: String, from: f64 },
    /// The song playing ended with nothing after it, at frame [at] of the render.
    Ended { at: usize },
}

/// How much of the next song's opening is decoded ahead: the longest crossfade and a second and
/// a half to spare (PREFIX_SECONDS on the phone).
pub const AHEAD_SECONDS: f64 = 9.5;
/// How far past its start a crossfade may still be begun: further, and a seek has landed in it.
const LATE_START: f64 = 0.25;
/// How long a crossfade called off in the middle takes to give the old song back its level and
/// take the new one away.
const CALLED_OFF_MS: u64 = 300;
/// How long a song cut where it sounds takes to come up from silence, or to go down to it.
const EDGE_MS: u64 = 5;
/// Where a sum starts to be bent rather than passed as it is: nine tenths of full scale.
const KNEE: f32 = 0.9;

struct Mix {
    plan: MixPlan,
    /// The overlap, in frames, and how many of the next song's frames have been mixed in.
    length: u64,
    mixed: u64,
    ran_out: bool,
}

/// A crossfade called off: the gains each side had then, the next song going on under the
/// old one's for as long as it takes them back.
struct Off {
    next: Song,
    from_a: f32,
    from_b: f32,
    length: u64,
    index: u64,
}

/// After a join where the old song ended before the overlap did: the new one's rise finished.
struct Finish {
    from: f32,
    length: u64,
    index: u64,
}

pub struct Mixer {
    rate: u32,
    current: Option<Song>,
    next: Option<Song>,
    /// The crossfade booked (Mixing.plan on the phone), the one being mixed, and the one last
    /// begun or given up, so that it is not begun twice.
    plan: Option<MixPlan>,
    mixing: Option<Mix>,
    done: Option<MixPlan>,
    off: Option<Off>,
    finish: Option<Finish>,
    /// Frames bent at the knee, all told.
    pub clipped: u64,
}

impl Mixer {
    /// A mixer of frames at [rate], the sound card's.
    pub fn new(rate: u32) -> Mixer {
        Mixer { rate, current: None, next: None, plan: None, mixing: None, done: None, off: None, finish: None, clipped: 0 }
    }

    /// Plays [part] of [song] from its start, in place of everything: nothing after it until told.
    pub fn play(&mut self, song: Song, part: Part) {
        *self = Mixer { clipped: self.clipped, ..Mixer::new(self.rate) };
        self.current = Some(Song { rate: self.rate, ..song }.of_part(part));
    }

    /// Where in its file the song playing's next frame is, in seconds.
    pub fn place(&self) -> f64 {
        self.current.as_ref().map_or(0., |song| song.at(self.rate))
    }

    /// Plays nothing.
    pub fn stop(&mut self) {
        *self = Mixer { clipped: self.clipped, ..Mixer::new(self.rate) };
    }

    pub fn current_id(&self) -> Option<&str> {
        self.current.as_ref().map(|song| song.id.as_str())
    }

    /// The song after the one playing, [part] of [id], opened by [open] only when it is not already
    /// there untouched, and the crossfade into it, if any. A crossfade booked afresh as itself
    /// goes on being mixed; one no longer booked is called off in the middle (Crossfader.reschedule).
    pub fn set_next(&mut self, id: Option<&str>, part: Part, plan: Option<MixPlan>, open: impl FnOnce() -> Option<Song>) {
        if let Some(mix) = &self.mixing {
            if id == Some(mix.plan.to.as_str()) && plan.as_ref().is_some_and(|p| p.same_as(Some(&mix.plan))) {
                self.plan = plan;
                return;
            }
            self.call_off();
        }
        self.plan = plan;
        let kept = match (&self.next, id) {
            (Some(next), Some(id)) => next.id == id && next.part == part && next.untouched(),
            _ => false,
        };
        if !kept {
            let rate = self.rate;
            self.next = id.and_then(|_| open()).map(|song| Song { rate, ..song }.of_part(part));
        }
    }

    /// Whether there is a next song ready, untouched.
    #[cfg(test)]
    fn has_next(&self) -> bool {
        self.next.as_ref().is_some_and(Song::untouched)
    }

    /// Goes to [seconds] into the song playing. A crossfade being mixed stops with it, as on
    /// the phone; the next song, if it was being mixed in, has to be opened again.
    pub fn seek(&mut self, seconds: f64) -> bool {
        let Some(current) = self.current.as_mut() else { return false };
        let done = current.seek(seconds);
        self.mixing = None;
        self.off = None;
        self.finish = None;
        // Seeking back before the overlap mixes it again; into it, it is too late (LATE_START).
        self.done = None;
        if self.next.as_ref().is_some_and(|next| !next.untouched()) {
            self.next = None;
        }
        done
    }

    /// Decodes a little more of the next song's opening, while less than [AHEAD_SECONDS] of
    /// it is ready; true when there was something to do.
    pub fn decode_ahead(&mut self) -> bool {
        let frames = (AHEAD_SECONDS * f64::from(self.rate)) as usize;
        self.next.as_mut().is_some_and(|next| next.decode_ahead(frames))
    }

    /// Renders up to [frames] frames onto [out], fewer only where the last song ends; says
    /// where songs ended and others carried on.
    pub fn render(&mut self, out: &mut Vec<f32>, frames: usize) -> Vec<Happened> {
        let mut happened = Vec::new();
        let mut at = 0;
        while at < frames {
            if self.mixing.is_none() && self.off.is_none() {
                self.begin();
            }
            let Some(current) = self.current.as_mut() else { break };
            let Some(a) = current.frame() else {
                self.ended(at, &mut happened);
                continue;
            };
            let frame = if self.off.is_some() {
                self.off_frame(a)
            } else if self.mixing.is_some() {
                self.mix_frame(a)
            } else if let Some(finish) = self.finish.as_mut() {
                let gain = finish.from + (1. - finish.from) * finish.index as f32 / finish.length as f32;
                finish.index += 1;
                if finish.index >= finish.length {
                    self.finish = None;
                }
                [self.knee(a[0] * gain), self.knee(a[1] * gain)]
            } else {
                a
            };
            out.extend_from_slice(&frame);
            at += 1;
        }
        happened
    }

    /// The song playing has ended at frame [at]: the next carries on, from the frame after the
    /// last one of it mixed in.
    fn ended(&mut self, at: usize, happened: &mut Vec<Happened>) {
        self.off = None;
        self.plan = None;
        self.done = None;
        let mix = self.mixing.take();
        match self.next.take() {
            Some(next) => {
                // Where the old song ended before the overlap did, the rise finished in what is left of it.
                self.finish = mix.map(|mix| Finish {
                    from: fade_gain(true, mix.plan.equal_power, mix.mixed, mix.length),
                    length: mix.length.saturating_sub(mix.mixed),
                    index: 0,
                });
                self.finish = self.finish.take().filter(|finish| finish.length > 0);
                happened.push(Happened::Joined { at, id: next.id.clone(), from: next.at(self.rate) });
                self.current = Some(next);
            }
            None => {
                self.finish = None;
                self.current = None;
                happened.push(Happened::Ended { at });
            }
        }
    }

    /// The booked crossfade begun, where its song is playing, its place has come and the next
    /// song is there from its beginning (MixInProcessor.begin).
    fn begin(&mut self) {
        let Some(booked) = self.plan.as_ref() else { return };
        if booked.same_as(self.done.as_ref()) {
            return;
        }
        let Some(current) = self.current.as_ref() else { return };
        let (at, speed) = (current.at(self.rate), current.speed);
        if current.id != booked.from || at < booked.start {
            return;
        }
        self.done = Some(booked.clone());
        if at > booked.start + LATE_START {
            eprintln!("not mixed: {:.0} ms past the start (a seek into the overlap)", (at - booked.start) * 1000.);
            return;
        }
        if !self.next.as_ref().is_some_and(|next| next.id == booked.to && next.untouched()) {
            eprintln!("not mixed: {} is not ready", booked.to);
            return;
        }
        // Over its length in the first song's own time, heard faster where that is played faster.
        let length = ((booked.length * f64::from(self.rate) / speed).round() as u64).max(1);
        self.mixing = Some(Mix { plan: booked.clone(), length, mixed: 0, ran_out: false });
    }

    fn mix_frame(&mut self, a: [f32; 2]) -> [f32; 2] {
        let Some(mix) = self.mixing.as_mut() else { return a };
        let out = fade_gain(false, mix.plan.equal_power, mix.mixed, mix.length);
        let gain = fade_gain(true, mix.plan.equal_power, mix.mixed, mix.length);
        let b = self.next.as_mut().and_then(Song::frame);
        if b.is_none() && !mix.ran_out {
            mix.ran_out = true;
            eprintln!("mixing: the next song ran out at frame {}; the rest of the overlap has the old song alone", mix.mixed);
        }
        // Counted while there is something to count, so that the join carries on from exactly what was heard.
        if b.is_some() {
            mix.mixed += 1;
        }
        let b = b.unwrap_or([0., 0.]);
        [self.knee(a[0] * out + b[0] * gain), self.knee(a[1] * out + b[1] * gain)]
    }

    /// The crossfade called off in the middle (the queue changed under it, the setting was
    /// turned off): the old song comes back to its level and the new one goes, over a moment,
    /// rather than at once with a click.
    fn call_off(&mut self) {
        let Some(mix) = self.mixing.take() else { return };
        let Some(next) = self.next.take() else { return };
        let length = (u64::from(self.rate) * CALLED_OFF_MS / 1000).max(1);
        self.off = Some(Off {
            next,
            from_a: fade_gain(false, mix.plan.equal_power, mix.mixed, mix.length),
            from_b: fade_gain(true, mix.plan.equal_power, mix.mixed, mix.length),
            length,
            index: 0,
        });
    }

    fn off_frame(&mut self, a: [f32; 2]) -> [f32; 2] {
        let Some(off) = self.off.as_mut() else { return a };
        let share = off.index as f32 / off.length as f32;
        let gain_a = off.from_a + (1. - off.from_a) * share;
        let gain_b = off.from_b * (1. - share);
        let b = off.next.frame().unwrap_or([0., 0.]);
        off.index += 1;
        if off.index >= off.length {
            self.off = None;
        }
        [self.knee(a[0] * gain_a + b[0] * gain_b), self.knee(a[1] * gain_a + b[1] * gain_b)]
    }

    /// Full scale kept by bending the top tenth over rather than cutting it off, and counted.
    fn knee(&mut self, value: f32) -> f32 {
        if value.abs() <= KNEE {
            return value;
        }
        self.clipped += 1;
        value.signum() * (KNEE + (1. - KNEE) * ((value.abs() - KNEE) / (1. - KNEE)).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 1_000;

    /// Frames given in pieces of an awkward length, as a decoder gives them.
    struct Signal {
        frames: Vec<[f32; 2]>,
        at: usize,
    }

    impl Sound for Signal {
        fn next(&mut self, out: &mut Vec<f32>) -> bool {
            if self.at >= self.frames.len() {
                return false;
            }
            let end = (self.at + 37).min(self.frames.len());
            out.extend(self.frames[self.at..end].iter().flatten());
            self.at = end;
            true
        }
        fn seek(&mut self, seconds: f64) -> bool {
            self.at = (seconds * f64::from(RATE)) as usize;
            true
        }
    }

    fn song(id: &str, frames: Vec<[f32; 2]>) -> Song {
        Song::new(id, Box::new(Signal { frames, at: 0 }))
    }

    /// Frames counted from [from], each saying its own number, so that a frame lost or played
    /// twice shows.
    fn counting(from: usize, count: usize) -> Vec<[f32; 2]> {
        (from..from + count).map(|n| [n as f32, -(n as f32)]).collect()
    }

    fn render_all(mixer: &mut Mixer, piece: usize) -> (Vec<[f32; 2]>, Vec<Happened>) {
        let mut out = Vec::new();
        let mut happened = Vec::new();
        for _ in 0..10_000 {
            let before = out.len() / 2;
            for event in mixer.render(&mut out, piece) {
                happened.push(match event {
                    Happened::Joined { at, id, from } => Happened::Joined { at: at + before, id, from },
                    Happened::Ended { at } => Happened::Ended { at: at + before },
                });
            }
            if mixer.current_id().is_none() {
                break;
            }
        }
        (out.chunks_exact(2).map(|f| [f[0], f[1]]).collect(), happened)
    }

    fn plan(from: &str, to: &str, start: f64, length: f64) -> MixPlan {
        MixPlan { from: from.into(), to: to.into(), start, length, equal_power: true }
    }

    /// With nothing booked, the next song's first frame follows the last one's: no frame lost,
    /// none repeated, nothing between, whatever the pieces it is rendered in.
    #[test]
    fn a_gapless_join_loses_and_repeats_nothing() {
        for piece in [1, 64, 333, 4096] {
            let mut mixer = Mixer::new(RATE);
            mixer.play(song("a", counting(0, 1_234)), Part::default());
            mixer.set_next(Some("b"), Part::default(), None, || Some(song("b", counting(1_234, 999))));
            while mixer.decode_ahead() {}
            let (out, happened) = render_all(&mut mixer, piece);
            assert_eq!(out, counting(0, 1_234 + 999), "in pieces of {piece}");
            assert_eq!(happened, vec![Happened::Joined { at: 1_234, id: "b".into(), from: 0. }, Happened::Ended { at: 2_233 }]);
        }
    }

    /// Two steady signals crossfaded, one on each side so that their powers add: before the
    /// overlap the old one alone, along it each side on the fade curve and the power the same
    /// throughout, after it the new one carrying on from the frame after the last one mixed.
    #[test]
    fn a_crossfade_keeps_equal_power_and_joins_exactly() {
        let a = vec![[0.5, 0.]; 10_000];
        let b: Vec<[f32; 2]> = (0..6_000).map(|n| [0., if n < 2_000 { 0.5 } else { n as f32 }]).collect();
        let mut mixer = Mixer::new(RATE);
        mixer.play(song("a", a), Part::default());
        // Eight seconds into a ten second song, two seconds long.
        mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 8., 2.)), || Some(song("b", b.clone())));
        let (out, happened) = render_all(&mut mixer, 256);
        assert_eq!(out.len(), 10_000 + 4_000);
        assert!(out[..8_000].iter().all(|f| *f == [0.5, 0.]));
        for k in 0..2_000u64 {
            let [left, right] = out[8_000 + k as usize];
            assert_eq!(left, 0.5 * fade_gain(false, true, k, 2_000), "frame {k}");
            assert_eq!(right, 0.5 * fade_gain(true, true, k, 2_000), "frame {k}");
            let power = left * left + right * right;
            assert!((power - 0.25).abs() < 1e-5, "power {power} at {k}");
        }
        for (k, frame) in out[10_000..].iter().enumerate() {
            assert_eq!(*frame, [0., (2_000 + k) as f32]);
        }
        assert_eq!(happened, vec![Happened::Joined { at: 10_000, id: "b".into(), from: 2. }, Happened::Ended { at: 14_000 }]);
        assert_eq!(mixer.clipped, 0);
    }

    /// Songs played faster (the music's Nightcore): the frames the mixer is given are already
    /// at the speed, so a crossfade booked eight seconds into a song, two seconds of its own
    /// long, begins 6.4 seconds of frames in and lasts 1.6, and the next song's place is told in
    /// its own time.
    #[test]
    fn a_crossfade_of_songs_played_faster_is_in_their_own_time() {
        // Ten seconds of each made at a quarter faster: eight seconds of frames apiece.
        let a = vec![[0.5, 0.]; 8_000];
        let b: Vec<[f32; 2]> = (0..8_000).map(|n| [0., if n < 1_600 { 0.5 } else { n as f32 }]).collect();
        let mut mixer = Mixer::new(RATE);
        mixer.play(song("a", a).at_speed(1.25), Part::default());
        mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 8., 2.)), || Some(song("b", b.clone()).at_speed(1.25)));
        let (out, happened) = render_all(&mut mixer, 256);
        assert_eq!(out.len(), 8_000 + 8_000 - 1_600);
        assert!(out[..6_400].iter().all(|f| *f == [0.5, 0.]));
        assert_eq!(out[6_400][1], 0.5 * fade_gain(true, true, 0, 1_600));
        for (k, frame) in out[8_000..].iter().enumerate() {
            assert_eq!(*frame, [0., (1_600 + k) as f32]);
        }
        assert_eq!(happened, vec![Happened::Joined { at: 8_000, id: "b".into(), from: 2. }, Happened::Ended { at: 14_400 }]);
    }

    /// Each song of a crossfade is played at its own level, the one coming in as well as the one
    /// going out (the phone's LoudnessProcessor ahead of its mix-in): through the overlap each
    /// side is its own gain under its own fade, and after the join the new song stays at its own.
    #[test]
    fn each_song_of_a_crossfade_is_levelled_by_its_own_gain() {
        use crate::audio::loudness::{Applied, Levels, TESTS_LEVELLING, publish};
        let _alone = TESTS_LEVELLING.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b) = ("levelled-out", "levelled-in");
        let applied = |gain| Applied { gain, late: false };
        publish(Some(Levels { by_id: [(a.to_owned(), applied(0.5)), (b.to_owned(), applied(0.25))].into() }));
        let mut mixer = Mixer::new(RATE);
        mixer.play(song(a, vec![[0.8, 0.]; 10_000]), Part::default());
        mixer.set_next(Some(b), Part::default(), Some(plan(a, b, 8., 2.)), || Some(song(b, vec![[0., 0.8]; 6_000])));
        let (out, _) = render_all(&mut mixer, 256);
        publish(None);
        assert!(out[..8_000].iter().all(|f| *f == [0.4, 0.]));
        for k in 0..2_000u64 {
            let [left, right] = out[8_000 + k as usize];
            assert_eq!(left, 0.4 * fade_gain(false, true, k, 2_000), "frame {k}");
            assert_eq!(right, 0.2 * fade_gain(true, true, k, 2_000), "frame {k}");
        }
        assert!(out[10_000..].iter().all(|f| *f == [0., 0.2]));
    }

    /// A crossfade called off in the middle gives the old song its level back and takes the new
    /// one away over 300 ms, from the gains they had, as the phone's does; the song after then
    /// comes on from its first frame when the old one ends.
    #[test]
    fn a_call_off_gives_the_old_song_back() {
        let mut mixer = Mixer::new(RATE);
        mixer.play(song("a", vec![[0.5, 0.]; 10_000]), Part::default());
        mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 6., 4.)), || Some(song("b", vec![[0., 0.5]; 9_000])));
        let mut out = Vec::new();
        mixer.render(&mut out, 7_000);
        // A thousand frames into the overlap, the queue changes: "c" comes next, with no crossfade.
        mixer.set_next(Some("c"), Part::default(), None, || Some(song("c", counting(0, 100))));
        let mut after = Vec::new();
        let happened = mixer.render(&mut after, 3_100);
        let from_a = fade_gain(false, true, 1_000, 4_000);
        let from_b = fade_gain(true, true, 1_000, 4_000);
        for k in 0..300usize {
            let share = k as f32 / 300.;
            assert!((after[k * 2] - 0.5 * (from_a + (1. - from_a) * share)).abs() < 1e-6, "frame {k}");
            assert!((after[k * 2 + 1] - 0.5 * from_b * (1. - share)).abs() < 1e-6, "frame {k}");
        }
        assert!(after[600..6_000].chunks_exact(2).all(|f| f == [0.5, 0.]));
        assert_eq!(happened, vec![Happened::Joined { at: 3_000, id: "c".into(), from: 0. }]);
        assert_eq!(after[6_000..6_200].chunks_exact(2).map(|f| [f[0], f[1]]).collect::<Vec<_>>(), counting(0, 100));
    }

    /// The same crossfade booked again goes on being mixed, untouched.
    #[test]
    fn booking_the_same_again_changes_nothing() {
        let make = |again: bool| {
            let mut mixer = Mixer::new(RATE);
            mixer.play(song("a", vec![[0.5, 0.]; 4_000]), Part::default());
            mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 2., 2.)), || Some(song("b", vec![[0., 0.5]; 4_000])));
            let mut out = Vec::new();
            mixer.render(&mut out, 3_000);
            if again {
                mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 2., 2.)), || panic!("opened again"));
            }
            mixer.render(&mut out, 5_000);
            out
        };
        assert_eq!(make(true), make(false));
    }

    /// A seek that lands in the overlap stops the crossfade and is too late to begin it again,
    /// as on the phone: the next song then follows gaplessly from its first frame. A seek back
    /// before the overlap mixes it again.
    #[test]
    fn a_seek_into_the_overlap_calls_it_off() {
        let mut mixer = Mixer::new(RATE);
        mixer.play(song("a", vec![[0.5, 0.]; 10_000]), Part::default());
        let open = || Some(song("b", counting(0, 500)));
        mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 8., 2.)), open);
        let mut out = Vec::new();
        mixer.render(&mut out, 8_500);
        mixer.seek(9.);
        assert!(!mixer.has_next());
        mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 8., 2.)), open);
        let (out, happened) = render_all(&mut mixer, 100);
        assert!(out[..1_000].iter().all(|f| *f == [0.5, 0.]));
        assert_eq!(&out[1_000..], &counting(0, 500)[..]);
        assert_eq!(happened[0], Happened::Joined { at: 1_000, id: "b".into(), from: 0. });

        mixer.play(song("a", vec![[0.5, 0.]; 10_000]), Part::default());
        mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 8., 2.)), open);
        let mut out = Vec::new();
        mixer.render(&mut out, 9_000);
        mixer.seek(5.);
        mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 8., 2.)), open);
        let mut out = Vec::new();
        mixer.render(&mut out, 3_011);
        assert_eq!(out[6_000..6_002], [0.5 * fade_gain(false, true, 0, 2_000), 0.]);
        assert!(out[6_000..].chunks_exact(2).skip(1).take(10).any(|f| f[1] != 0.));
    }

    /// An old song that ends before its overlap does: the new one carries on and its rise is
    /// finished, straight, over what was left of the overlap.
    #[test]
    fn an_early_end_finishes_the_rise() {
        let mut mixer = Mixer::new(RATE);
        mixer.play(song("a", vec![[0., 0.]; 9_000]), Part::default());
        mixer.set_next(Some("b"), Part::default(), Some(plan("a", "b", 8., 2.)), || Some(song("b", vec![[0.5, 0.5]; 5_000])));
        let (out, happened) = render_all(&mut mixer, 512);
        assert_eq!(happened[0], Happened::Joined { at: 9_000, id: "b".into(), from: 1. });
        let from = fade_gain(true, true, 1_000, 2_000);
        assert!((out[8_999][0] - 0.5 * fade_gain(true, true, 999, 2_000)).abs() < 1e-6);
        for k in 0..1_000usize {
            let gain = from + (1. - from) * k as f32 / 1_000.;
            assert!((out[9_000 + k][0] - 0.5 * gain).abs() < 1e-6, "frame {k}");
        }
        assert!(out[10_000..].iter().all(|f| *f == [0.5, 0.5]));
        assert_eq!(out.len(), 9_000 + 4_000);
    }

    /// A sum past nine tenths of full scale is bent over, never past full scale.
    #[test]
    fn a_loud_sum_is_bent() {
        let mut mixer = Mixer::new(RATE);
        assert_eq!(mixer.knee(0.5), 0.5);
        assert_eq!(mixer.knee(-0.9), -0.9);
        let bent = mixer.knee(1.4);
        assert!(bent > 0.9 && bent < 1.);
        assert_eq!(mixer.knee(-1.4), -bent);
        assert_eq!(mixer.clipped, 2);
    }

    /// Songs cut where they sound: each is heard from its start to its end and no further, the
    /// next one's first frame straight after the last one's, their places the file's; the cut
    /// ends alone come up and go down over a few frames, without a click.
    #[test]
    fn only_its_part_of_a_song_is_played() {
        let edge = (u64::from(RATE) * EDGE_MS / 1000) as usize;
        for piece in [1, 64, 4096] {
            let mut mixer = Mixer::new(RATE);
            mixer.play(song("a", counting(0, 5_000)), Part { from: 1., to: Some(3.) });
            mixer.set_next(Some("b"), Part { from: 0.5, to: None }, None, || Some(song("b", counting(10_000, 1_500))));
            while mixer.decode_ahead() {}
            let (out, happened) = render_all(&mut mixer, piece);
            assert_eq!(happened, vec![Happened::Joined { at: 2_000, id: "b".into(), from: 0.5 }, Happened::Ended { at: 3_000 }]);
            assert_eq!(out[edge..2_000 - edge], counting(1_000, 2_000)[edge..2_000 - edge], "in pieces of {piece}");
            assert_eq!(out[2_000 + edge..], counting(10_500, 1_000)[edge..], "to the file's own end, untouched");
            assert!(out[0][0] < 1_000. / 2. && out[1_999][0] < 2_999. / 2. && out[2_000][0] < 10_500. / 2., "cut ends are eased");
        }
    }

    /// The crossfade out of a trimmed song ends at its cut end, and the next one comes in from
    /// its own start; a seek goes no further out than the ends, and back again counts to the
    /// same end; the same song with another part is opened again.
    #[test]
    fn a_trimmed_song_is_crossfaded_and_sought_in_its_part() {
        let mut mixer = Mixer::new(RATE);
        mixer.play(song("a", vec![[0.5, 0.]; 10_000]), Part { from: 1., to: Some(6.) });
        let part = Part { from: 2., to: None };
        mixer.set_next(Some("b"), part, Some(plan("a", "b", 4., 2.)), || Some(song("b", vec![[0., 0.5]; 5_000])));
        assert!(mixer.has_next());
        mixer.seek(0.);
        assert_eq!(mixer.place(), 1.);
        mixer.seek(9.);
        assert_eq!(mixer.place(), 6.);
        mixer.seek(3.);
        let (out, happened) = render_all(&mut mixer, 333);
        assert_eq!(happened, vec![Happened::Joined { at: 3_000, id: "b".into(), from: 4. }, Happened::Ended { at: 4_000 }]);
        assert_eq!(out[999], [0.5, 0.]);
        assert!(out[2_000][0] > 0. && out[2_000][1] > 0., "both heard in the overlap");
        assert_eq!(out[3_500], [0., 0.5]);

        let mut mixer = Mixer::new(RATE);
        mixer.play(song("a", counting(0, 100)), Part::default());
        let mut opened = 0;
        for part in [part, part, Part::default()] {
            mixer.set_next(Some("b"), part, None, || {
                opened += 1;
                Some(song("b", counting(0, 5_000)))
            });
        }
        assert_eq!(opened, 2);
    }

    /// Played faster, a part is as much shorter, and its places are still the file's.
    #[test]
    fn a_part_at_another_speed_ends_where_it_should() {
        let mut mixer = Mixer::new(RATE);
        mixer.play(song("a", counting(0, 5_000)).at_speed(2.), Part { from: 1., to: Some(3.) });
        let (out, _) = render_all(&mut mixer, 64);
        assert_eq!(out.len(), 1_000);
    }
}

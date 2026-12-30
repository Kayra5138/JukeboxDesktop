//! What is heard while a song's ends are chosen, a frame at a time (the phone's TrimReader.kt,
//! by its own figures).
//!
//! An end being held is heard where it is. The start is heard from there on, as the song would
//! begin, and begun again as it moves; the finish is heard up to there and stops, as the song
//! would end, over and over for as long as it is held. While it moves, what is heard is a short
//! piece at each place it comes to, as editors scrub: shorter than [PIECE_MS] and it is a buzz
//! and no longer the song. The sound at the finish is what comes before it, never after: what
//! comes after is what is being taken off.

pub const PIECE_MS: f64 = 100.;
/// How much of the song leads up to its finish each time it is heard.
pub const LEAD_MS: f64 = 1_500.;
/// The quiet after the finish before it is heard again: enough that it is heard as an ending.
pub const GAP_MS: f64 = 400.;
/// One place faded into another: enough not to click.
pub const FADE_MS: f64 = 8.;

/// Which end of a song's trim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Start,
    Finish,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Doing {
    Nothing,
    Playing,
    Holding,
}

/// Places are milliseconds of the song's file.
#[derive(Debug)]
pub struct Reader {
    length: f64,
    step: f64,
    fade_step: f32,
    from: f64,
    to: f64,
    doing: Doing,
    held: End,
    /// The end has moved since what is heard was begun.
    moved: bool,
    /// What is heard is a piece from an end on the move, and not a whole lead up to the finish.
    piece: bool,
    /// Playing stops at the finish: not where it was begun past it, to hear what lies there.
    stops: bool,
    since: f64,
    quiet: f64,
    /// Where what is heard was begun, and where it has got to.
    begun: f64,
    place: Option<f64>,
    fade: f32,
    /// The place left, faded out under the one come to.
    last: f64,
    last_fade: f32,
}

impl Reader {
    /// Of a song [length] long, heard at [rate] frames a second.
    pub fn new(rate: u32, length: f64) -> Reader {
        let step = 1000. / f64::from(rate.max(1));
        Reader {
            length,
            step,
            fade_step: (step / FADE_MS) as f32,
            from: 0.,
            to: length,
            doing: Doing::Nothing,
            held: End::Start,
            moved: false,
            piece: false,
            stops: true,
            since: PIECE_MS,
            quiet: 0.,
            begun: 0.,
            place: None,
            fade: 0.,
            last: 0.,
            last_fade: 0.,
        }
    }

    /// Heard at [rate] from now on: the card's, known only once there is one.
    pub fn set_rate(&mut self, rate: u32) {
        self.step = 1000. / f64::from(rate.max(1));
        self.fade_step = (self.step / FADE_MS) as f32;
    }

    /// Where in the song what is heard was begun and has got to; none where nothing is heard.
    pub fn at(&self) -> Option<(f64, f64)> {
        self.place.map(|place| (self.begun, place))
    }

    /// Whether anything is being listened to, the quiet between one ending and the next included.
    pub fn busy(&self) -> bool {
        self.doing != Doing::Nothing
    }

    /// The two ends, moved without being held: what is playing plays on.
    pub fn ends(&mut self, from: f64, to: f64) {
        (self.from, self.to) = (from, to);
    }

    /// [end] held, and each place it is moved to.
    pub fn hold(&mut self, end: End, from: f64, to: f64) {
        let same = self.doing == Doing::Holding && self.held == end;
        if !same || from != self.from || to != self.to {
            self.moved = true;
        }
        if !same {
            self.since = PIECE_MS;
        }
        self.ends(from, to);
        self.held = end;
        self.doing = Doing::Holding;
    }

    /// The end let go of: the start plays on, and the finish is heard once more, whole.
    pub fn let_go(&mut self) {
        if self.doing != Doing::Holding {
            return;
        }
        let again = self.moved || self.place.is_none();
        match self.held {
            End::Start if again => self.jump(Some(self.from)),
            End::Finish if again || self.piece => self.jump(Some(self.lead())),
            _ => {}
        }
        self.moved = false;
        self.piece = false;
        self.stops = true;
        self.doing = Doing::Playing;
    }

    /// [end] heard once where it is: moved by a button.
    pub fn hear(&mut self, end: End, from: f64, to: f64) {
        self.ends(from, to);
        self.jump(Some(if end == End::Start { from } else { self.lead() }));
        self.stops = true;
        self.doing = Doing::Playing;
    }

    /// The song from [ms]: to its finish, or past it where that is where it was begun.
    pub fn play(&mut self, ms: f64) {
        self.jump(Some(ms.clamp(0., self.length)));
        self.stops = ms < self.to;
        self.doing = Doing::Playing;
    }

    pub fn stop(&mut self) {
        self.jump(None);
        self.doing = Doing::Nothing;
    }

    /// The next frames into [out], stereo, of a [sound] asked for by its place and channel.
    pub fn render(&mut self, sound: impl Fn(f64, usize) -> f32, out: &mut [f32]) {
        for frame in out.chunks_exact_mut(2) {
            self.decide();
            frame.fill(0.);
            if let Some(place) = self.place.as_mut() {
                self.fade = (self.fade + self.fade_step).min(1.);
                frame.iter_mut().enumerate().for_each(|(channel, out)| *out = sound(*place, channel) * self.fade);
                *place += self.step;
            }
            if self.last_fade > 0. {
                frame.iter_mut().enumerate().for_each(|(channel, out)| *out += sound(self.last, channel) * self.last_fade);
                self.last += self.step;
                self.last_fade -= self.fade_step;
            }
        }
    }

    /// Where the lead up to the finish begins.
    fn lead(&self) -> f64 {
        (self.to - LEAD_MS).max(0.)
    }

    /// Where the next frame comes from: on from the last, or somewhere else.
    fn decide(&mut self) {
        self.since += self.step;
        let holding = self.doing == Doing::Holding;
        if holding && self.moved && self.since >= PIECE_MS {
            self.moved = false;
            self.piece = true;
            self.jump(Some(if self.held == End::Start { self.from } else { (self.to - PIECE_MS).max(0.) }));
            return;
        }
        if self.place.is_some_and(|place| place >= self.length || (place >= self.to && (holding || self.stops))) {
            self.jump(None);
            self.quiet = 0.;
            if self.doing == Doing::Playing {
                self.doing = Doing::Nothing;
            }
        }
        if self.doing == Doing::Holding && self.held == End::Finish && self.place.is_none() {
            self.quiet += self.step;
            // After a piece from an end that has stopped moving, the whole ending comes sooner.
            if self.quiet >= if self.piece { PIECE_MS } else { GAP_MS } {
                self.piece = false;
                self.jump(Some(self.lead()));
            }
        }
    }

    fn jump(&mut self, to: Option<f64>) {
        if let Some(place) = self.place.filter(|_| self.fade > 0.) {
            (self.last, self.last_fade) = (place, self.fade);
        }
        self.place = to;
        self.begun = to.unwrap_or(0.);
        self.fade = 0.;
        self.since = 0.;
    }
}

/// The phone's TrimReaderTest.kt.
#[cfg(test)]
mod tests {
    use super::*;

    fn reader() -> Reader {
        Reader::new(1_000, 60_000.)
    }

    /// The next [ms] milliseconds, one frame each, of a song that is its own clock: each sample
    /// says which millisecond it is of.
    fn heard(reader: &mut Reader, ms: usize) -> Vec<f32> {
        let mut out = vec![0.; ms * 2];
        reader.render(|ms, _| ms as f32, &mut out);
        out.into_iter().step_by(2).collect()
    }

    fn near(found: Option<&f32>, meant: f32, within: f32) {
        let found = *found.unwrap();
        assert!((found - meant).abs() <= within, "{found} for {meant}");
    }

    #[test]
    fn nothing_is_heard_until_something_is_asked_for() {
        assert!(heard(&mut reader(), 50).iter().all(|&sample| sample == 0.));
    }

    #[test]
    fn the_start_is_heard_from_where_it_is_held_on_and_plays_on_when_let_go() {
        let mut reader = reader();
        reader.hold(End::Start, 5_000., 50_000.);
        near(heard(&mut reader, 101).last(), 5_100., 1.);
        reader.let_go();
        near(heard(&mut reader, 200).last(), 5_300., 1.);
    }

    #[test]
    fn a_moving_start_is_begun_again_a_piece_at_a_time_and_not_at_every_step() {
        let mut reader = reader();
        reader.hold(End::Start, 5_000., 50_000.);
        heard(&mut reader, 30);
        reader.hold(End::Start, 9_000., 50_000.);
        // Still the piece begun at five seconds.
        near(heard(&mut reader, 30).last(), 5_060., 2.);
        near(heard(&mut reader, 90).last(), 9_050., 15.);
    }

    #[test]
    fn the_finish_is_heard_up_to_where_it_is_held_and_never_past_it_again_and_again() {
        let mut reader = reader();
        reader.hold(End::Finish, 0., 20_000.);
        let all = heard(&mut reader, 6_000);
        assert!(all.iter().all(|&sample| sample <= 20_000. + FADE_MS as f32 + 1.));
        // Once from where it was taken, then three whole endings with quiet after each.
        let endings = all.windows(2).filter(|pair| pair[0] > 19_990. && pair[1] < pair[0] * 0.95).count();
        assert!((3..=5).contains(&endings), "{endings} endings");
        assert!(reader.busy());
    }

    #[test]
    fn the_finish_let_go_of_is_heard_once_more_and_that_is_all() {
        let mut reader = reader();
        reader.hold(End::Finish, 0., 20_000.);
        heard(&mut reader, 50);
        reader.let_go();
        near(heard(&mut reader, 100).last(), 18_600., 5.);
        heard(&mut reader, 1_500);
        assert!(!reader.busy());
        assert!(heard(&mut reader, 50)[40..].iter().all(|&sample| sample == 0.));
    }

    #[test]
    fn played_the_song_stops_at_its_finish_and_begun_past_it_goes_on() {
        let mut reader = reader();
        reader.ends(0., 20_000.);
        reader.play(19_900.);
        heard(&mut reader, 200);
        assert!(!reader.busy());
        reader.play(25_000.);
        near(heard(&mut reader, 501).last(), 25_500., 1.);
        assert!(reader.busy());
    }

    #[test]
    fn an_end_set_while_the_song_plays_does_not_stop_or_move_what_is_heard() {
        let mut reader = reader();
        reader.play(10_000.);
        heard(&mut reader, 100);
        reader.ends(10_100., 60_000.);
        near(heard(&mut reader, 100).last(), 10_200., 1.);
    }

    #[test]
    fn the_end_of_the_file_is_the_end() {
        let mut reader = reader();
        reader.play(59_950.);
        heard(&mut reader, 100);
        assert!(!reader.busy());
    }
}

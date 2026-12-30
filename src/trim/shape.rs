//! What the Trim card is drawn from and proposes by: how loud a song is from end to end, and where
//! the silence at its two ends stops, by the phone's own figures (SongShape.kt), so that both
//! propose the same places for the same song. The song is listened to in hundredths of a second
//! and only what each comes to is kept, a long recording being hours of sound.

/// A stretch this quiet, its root mean square against full scale, is silence: fifty decibels under.
const SILENT: f64 = 0.00316;
/// The song is listened to this much at a time.
const PIECE_MS: i64 = 10;
/// So many pieces together are sound: fewer is a click, which a song does not begin with.
const PIECES: usize = 3;
/// Kept before the first sound and after the last: a note begins softly, and dies away longer.
const BEFORE_MS: i64 = 50;
const AFTER_MS: i64 = 250;

/// One hundredth of a second of a song: its loudest sample, and whether it is sound.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    loudest: f32,
    sound: bool,
}

/// A song listened to from end to end.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pieces: Vec<Piece>,
    /// How long it is as it was decoded.
    pub duration_ms: i64,
}

impl Shape {
    /// Where the sound begins and ends, in ms, a little left at both; none for a song that is
    /// silent all through.
    pub fn sound(&self) -> Option<(i64, i64)> {
        let whole = |run: &[Piece]| run.iter().all(|piece| piece.sound);
        let first = self.pieces.windows(PIECES).position(whole)?;
        let last = self.pieces.windows(PIECES).rposition(whole)? + PIECES;
        Some(((first as i64 * PIECE_MS - BEFORE_MS).max(0), (last as i64 * PIECE_MS + AFTER_MS).min(self.duration_ms)))
    }

    /// The two ends Find the silence proposes for a song of [duration_ms] (the library's length);
    /// none where neither has silence to take off. An end with next to none, less than one
    /// [step_ms], is left where the file has it.
    pub fn ends(&self, duration_ms: i64, step_ms: i64) -> Option<(i64, i64)> {
        let (from, to) = self.sound()?;
        let from = if from < step_ms { 0 } else { from };
        let to = if self.duration_ms - to < step_ms { duration_ms } else { to.min(duration_ms) };
        (from > 0 || to < duration_ms).then_some((from, to))
    }
}

/// A song being listened to, as it is decoded.
pub(super) struct Listening {
    rate: u64,
    /// Frames heard in all, and what the piece being heard comes to so far.
    frames: u64,
    loudest: f32,
    sum: f64,
    held: u64,
    pieces: Vec<Piece>,
}

impl Listening {
    pub fn new(rate: u32) -> Listening {
        Listening { rate: u64::from(rate.max(1)), frames: 0, loudest: 0., sum: 0., held: 0, pieces: Vec::new() }
    }

    /// The next frames, two channels side by side: their silence heard as one, as the phone hears
    /// it, and the loudest the louder of the two (Deck.kt's peaks).
    pub fn hear(&mut self, frames: &[f32]) {
        for frame in frames.chunks_exact(2) {
            let sample = (frame[0] + frame[1]) / 2.;
            self.loudest = self.loudest.max(frame[0].abs()).max(frame[1].abs());
            self.sum += f64::from(sample) * f64::from(sample);
            self.held += 1;
            self.frames += 1;
            // Each piece ends at its own hundredth, so that they do not drift from the song
            // where a hundredth is no whole number of frames.
            if self.frames >= (self.pieces.len() as u64 + 1) * self.rate * PIECE_MS as u64 / 1000 {
                self.piece();
            }
        }
    }

    /// The loudest of each hundredth heard since [peaks] was last added to.
    pub fn peaks_into(&self, peaks: &mut Vec<f32>) {
        peaks.extend(self.pieces[peaks.len()..].iter().map(|piece| piece.loudest));
    }

    fn piece(&mut self) {
        let sound = (self.sum / self.held.max(1) as f64).sqrt() > SILENT;
        self.pieces.push(Piece { loudest: self.loudest, sound });
        (self.loudest, self.sum, self.held) = (0., 0., 0);
    }

    pub fn done(self) -> Shape {
        Shape { pieces: self.pieces, duration_ms: (self.frames * 1000 / self.rate) as i64 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 22_050;

    /// Silence, a tone, silence: each so many ms (the phone's SongShapeTest).
    fn song(before: usize, tone: usize, after: usize) -> Vec<f32> {
        let at = |ms: usize| ms * RATE as usize / 1000;
        (0..at(before + tone + after))
            .flat_map(|n| {
                let on = n >= at(before) && n < at(before + tone);
                let sample = if on { 0.5 * (std::f32::consts::TAU * 440. * n as f32 / RATE as f32).sin() } else { 0. };
                [sample, sample]
            })
            .collect()
    }

    fn heard(song: &[f32]) -> Shape {
        let mut listening = Listening::new(RATE);
        // As packets come, not in one piece.
        song.chunks(1152 * 2).for_each(|packet| listening.hear(packet));
        listening.done()
    }

    fn near(found: i64, meant: i64) {
        assert!((found - meant).abs() <= 15, "{found} for {meant}");
    }

    #[test]
    fn the_silence_at_both_ends_is_found_and_a_little_of_it_left() {
        let shape = heard(&song(2_000, 5_000, 3_000));
        let (from, to) = shape.sound().unwrap();
        near(from, 1_950);
        near(to, 7_250);
        assert_eq!(shape.ends(10_000, 100), Some((from, to)));
    }

    #[test]
    fn a_click_before_the_song_is_not_its_beginning() {
        let mut samples = song(2_000, 5_000, 0);
        samples[RATE as usize] = 1.;
        samples[RATE as usize + 1] = 1.;
        near(heard(&samples).sound().unwrap().0, 1_950);
    }

    #[test]
    fn a_song_with_no_silence_keeps_both_its_ends_and_one_of_nothing_else_has_none() {
        let shape = heard(&song(0, 5_000, 0));
        assert_eq!(shape.sound(), Some((0, 5_000)));
        assert_eq!(shape.ends(5_000, 100), None);
        assert_eq!(heard(&song(3_000, 0, 0)).sound(), None);
    }

    #[test]
    fn the_loudest_of_each_hundredth_is_given_as_it_is_heard() {
        let mut listening = Listening::new(RATE);
        let mut peaks = Vec::new();
        listening.hear(&song(1_000, 0, 0));
        listening.peaks_into(&mut peaks);
        assert_eq!(peaks, vec![0.; 100]);
        listening.hear(&song(0, 1_000, 0));
        listening.peaks_into(&mut peaks);
        assert!(peaks.len() == 200 && (0.45..=0.5).contains(&peaks[150]));
    }
}

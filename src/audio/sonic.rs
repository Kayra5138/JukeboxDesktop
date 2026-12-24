//! A tape played faster or slower with its voice at its own pitch: the phone's way, Media3's
//! Sonic (androidx.media3.common.audio.Sonic, after Bill Cox's Sonic library), which ExoPlayer
//! runs whenever a speed is set with the pitch left at one (Tapes.applySpeed). Sonic finds the
//! period of the voice where it is and leaves out or puts in whole periods, overlapping their
//! ends, so that speech stays clear at twice its speed: made for a voice, as a tape is.
//!
//! The music played otherwise, Nightcore and Slowed (the phone's PLAY_PRESETS), is a speed and a
//! pitch together: Sonic changes the tempo by their ratio and then the rate by the pitch, reading
//! between frames in a straight line (adjustRate), so that a song a fifth faster and a fifth
//! higher is the record played fast. The phone hands those two to the AudioTrack (FadingRenderers
//! Factory: Media3's Sonic would loop at the end of a stream in its chain), whose Sonic is the
//! platform's own and cannot be run here; Media3's is the same recipe and is what this is held to.
//!
//! Ported from Media3 1.9.0 (Apache 2.0, see THIRD_PARTY_NOTICES.md), the float samples' way,
//! with only what the phone asks of it: a speed and a pitch, the rate left as it is (the card's
//! rate is rubato's, after it). No crate does this (Signalsmith Stretch is built
//! for music and is not what the phone plays a tape with); the port is held to the phone's own
//! Sonic sample for sample on a made-up voice (data/sonic.json, from scripts/export-phone.mjs).

use super::mix::Sound;

const MINIMUM_PITCH: i32 = 65;
const MAXIMUM_PITCH: i32 = 400;
const AMDF_FREQUENCY: i32 = 4000;
const MINIMUM_SPEEDUP_RATE: f64 = 1.00001f32 as f64;
const MINIMUM_SLOWDOWN_RATE: f64 = 0.99999f32 as f64;

/// Java's `Math.round` of a double: half way rounds up, never away from nought.
fn java_round(x: f64) -> i32 {
    let floor = x.floor();
    (if x - floor >= 0.5 { floor + 1. } else { floor }) as i32
}

/// One stream's speed being changed, its frames interleaved.
pub struct Sonic {
    rate: i32,
    channels: usize,
    /// Sonic's own floats: the speed and the pitch, and what the stretch is (speed / pitch) and
    /// the resampling (rate × pitch, the rate one) come to.
    speed: f32,
    pitch: f32,
    min_period: i32,
    max_period: i32,
    max_required: i32,
    input: Vec<f32>,
    output: Vec<f32>,
    down_sampled: Vec<f32>,
    pitch_buffer: Vec<f32>,
    input_frames: i32,
    output_frames: i32,
    pitch_frames: i32,
    old_rate_position: i32,
    new_rate_position: i32,
    remaining_input_to_copy: i32,
    prev_period: i32,
    accumulated_error: f64,
    min_diff: f64,
    max_diff: f64,
    prev_min_diff: f64,
}

impl Sonic {
    /// A stream at [rate] of [channels], played at [speed] (as the phone's float is), its pitch kept.
    pub fn new(rate: u32, channels: usize, speed: f32) -> Sonic {
        Sonic::pitched(rate, channels, speed, 1.)
    }

    /// As [new], and higher or lower by [pitch], a multiplier of every frequency in it.
    pub fn pitched(rate: u32, channels: usize, speed: f32, pitch: f32) -> Sonic {
        let rate = rate as i32;
        let max_period = rate / MINIMUM_PITCH;
        let max_required = 2 * max_period;
        Sonic {
            rate,
            channels,
            speed,
            pitch,
            min_period: rate / MAXIMUM_PITCH,
            max_period,
            max_required,
            input: vec![0.; max_required as usize * channels],
            output: vec![0.; max_required as usize * channels],
            down_sampled: vec![0.; max_required as usize],
            pitch_buffer: vec![0.; max_required as usize * channels],
            input_frames: 0,
            output_frames: 0,
            pitch_frames: 0,
            old_rate_position: 0,
            new_rate_position: 0,
            remaining_input_to_copy: 0,
            prev_period: 0,
            accumulated_error: 0.,
            min_diff: 0.,
            max_diff: 0.,
            prev_min_diff: 0.,
        }
    }

    /// Whether [speed] and [pitch] change anything at all (SonicAudioProcessor's
    /// CLOSE_THRESHOLD): at one, the phone takes Sonic out of the way.
    pub fn changes(speed: f32, pitch: f32) -> bool {
        (speed - 1.).abs() >= 0.0001 || (pitch - 1.).abs() >= 0.0001
    }

    /// What the stretch is, speed over pitch, as Sonic works it out.
    fn stretch(&self) -> f64 {
        f64::from(self.speed / self.pitch)
    }

    /// [frames] (interleaved) taken in, and as much as can be made of them made (queueInput).
    pub fn queue(&mut self, frames: &[f32]) {
        let count = (frames.len() / self.channels) as i32;
        let at = self.input_frames as usize * self.channels;
        Self::make_room(&mut self.input, self.input_frames, count, self.channels);
        self.input[at..at + frames.len()].copy_from_slice(frames);
        self.input_frames += count;
        self.process();
    }

    /// Everything made so far, moved to the end of [out] (getOutput).
    pub fn take(&mut self, out: &mut Vec<f32>) {
        let samples = self.output_frames as usize * self.channels;
        out.extend_from_slice(&self.output[..samples]);
        self.output_frames = 0;
    }

    /// The end of the stream: what is left made with silence after it, and no more than the
    /// speed makes of it (queueEndOfStream).
    pub fn end(&mut self) {
        let remaining = self.input_frames;
        let s = self.stretch();
        // The rate, one, times the pitch, as Sonic's floats make it.
        let r = f64::from(1f32 * self.pitch);
        let adjusted = remaining - self.remaining_input_to_copy;
        let expected = self.output_frames
            + ((f64::from(adjusted) / s + f64::from(self.remaining_input_to_copy) + self.accumulated_error + f64::from(self.pitch_frames)) / r
                + 0.5) as i32;
        self.accumulated_error = 0.;
        let silence = 2 * self.max_required;
        Self::make_room(&mut self.input, remaining, silence, self.channels);
        let from = remaining as usize * self.channels;
        self.input[from..from + silence as usize * self.channels].fill(0.);
        self.input_frames += silence;
        self.process();
        if self.output_frames > expected {
            self.output_frames = expected.max(0);
        }
        self.input_frames = 0;
        self.remaining_input_to_copy = 0;
        self.pitch_frames = 0;
    }

    /// Everything let go of, for a stream begun again elsewhere (flush).
    pub fn flush(&mut self) {
        self.input_frames = 0;
        self.output_frames = 0;
        self.pitch_frames = 0;
        self.old_rate_position = 0;
        self.new_rate_position = 0;
        self.remaining_input_to_copy = 0;
        self.prev_period = 0;
        self.accumulated_error = 0.;
        self.prev_min_diff = 0.;
        self.min_diff = 0.;
        self.max_diff = 0.;
    }

    /// Room in [buffer] for [more] frames after its first [count] (ensureSpaceForAdditionalFrames).
    fn make_room(buffer: &mut Vec<f32>, count: i32, more: i32, channels: usize) {
        let needed = (count + more) as usize * channels;
        if buffer.len() < needed {
            let capacity = buffer.len() / channels;
            buffer.resize((3 * capacity / 2 + more as usize) * channels, 0.);
        }
    }

    fn copy_to_output(&mut self, position: i32, count: i32) {
        Self::make_room(&mut self.output, self.output_frames, count, self.channels);
        let (c, from, to) = (self.channels, position as usize * self.channels, self.output_frames as usize * self.channels);
        self.output[to..to + count as usize * c].copy_from_slice(&self.input[from..from + count as usize * c]);
        self.output_frames += count;
    }

    fn copy_input_to_output(&mut self, position: i32) -> i32 {
        let count = self.max_required.min(self.remaining_input_to_copy);
        self.copy_to_output(position, count);
        self.remaining_input_to_copy -= count;
        count
    }

    fn find_pitch_period(&mut self, position: i32) -> i32 {
        let skip = if self.rate > AMDF_FREQUENCY { self.rate / AMDF_FREQUENCY } else { 1 };
        let mut period;
        if self.channels == 1 && skip == 1 {
            period = self.period_in_range(false, position, self.min_period, self.max_period);
        } else {
            self.down_sample(position, skip);
            period = self.period_in_range(true, 0, self.min_period / skip, self.max_period / skip);
            if skip != 1 {
                period *= skip;
                let min = (period - skip * 4).max(self.min_period);
                let max = (period + skip * 4).min(self.max_period);
                if self.channels == 1 {
                    period = self.period_in_range(false, position, min, max);
                } else {
                    self.down_sample(position, 1);
                    period = self.period_in_range(true, 0, min, max);
                }
            }
        }
        let found = if self.previous_period_better() { self.prev_period } else { period };
        self.prev_min_diff = self.min_diff;
        self.prev_period = period;
        found
    }

    fn previous_period_better(&self) -> bool {
        if self.min_diff == 0. || self.prev_period == 0 {
            return false;
        }
        if self.max_diff > self.min_diff * 3. {
            return false;
        }
        if self.min_diff * 2. <= self.prev_min_diff * 3. {
            return false;
        }
        true
    }

    /// The channels mixed and [skip] frames averaged into one, from [position] (downSampleInput).
    fn down_sample(&mut self, position: i32, skip: i32) {
        let frames = (self.max_required / skip) as usize;
        let per_value = self.channels * skip as usize;
        let position = position as usize * self.channels;
        for i in 0..frames {
            let mut value = 0f64;
            for j in 0..per_value {
                value += f64::from(self.input[position + i * per_value + j]);
            }
            value /= per_value as f64;
            self.down_sampled[i] = value as f32;
        }
    }

    /// The period between [min] and [max] that best matches what follows it, of the first
    /// channel (findPitchPeriodInRange).
    fn period_in_range(&mut self, down_sampled: bool, position: i32, min: i32, max: i32) -> i32 {
        let samples = if down_sampled { &self.down_sampled } else { &self.input };
        let mut best = 0i32;
        let mut worst = 255i32;
        let mut min_diff = 1f64;
        let mut max_diff = 0f64;
        let position = position as usize * self.channels;
        for period in min..=max {
            let mut diff = 0f64;
            for i in 0..period as usize {
                let s = samples[position + i];
                let p = samples[position + period as usize + i];
                diff += f64::from((s - p).abs());
            }
            if diff * f64::from(best) < min_diff * f64::from(period) {
                min_diff = diff;
                best = period;
            }
            if diff * f64::from(worst) > max_diff * f64::from(period) {
                max_diff = diff;
                worst = period;
            }
        }
        self.min_diff = min_diff / f64::from(best);
        self.max_diff = max_diff / f64::from(worst);
        best
    }

    /// [count] frames into the output at [out], fading the input at [down] out and at [up] in.
    fn overlap_add(&mut self, count: i32, out: i32, down: i32, up: i32) {
        let c = self.channels;
        for channel in 0..c {
            let mut o = out as usize * c + channel;
            let mut u = up as usize * c + channel;
            let mut d = down as usize * c + channel;
            for t in 0..count {
                self.output[o] = (self.input[d] * (count - t) as f32 + self.input[u] * t as f32) / count as f32;
                o += c;
                d += c;
                u += c;
            }
        }
    }

    fn skip_pitch_period(&mut self, position: i32, speed: f64, period: i32) -> i32 {
        let count;
        if speed >= 2.0 {
            let expected = f64::from(period) / (speed - 1.0) + self.accumulated_error;
            count = java_round(expected);
            self.accumulated_error = expected - f64::from(count);
        } else {
            count = period;
            let expected = f64::from(period) * (2.0 - speed) / (speed - 1.0) + self.accumulated_error;
            self.remaining_input_to_copy = java_round(expected);
            self.accumulated_error = expected - f64::from(self.remaining_input_to_copy);
        }
        Self::make_room(&mut self.output, self.output_frames, count, self.channels);
        self.overlap_add(count, self.output_frames, position, position + period);
        self.output_frames += count;
        count
    }

    fn insert_pitch_period(&mut self, position: i32, speed: f64, period: i32) -> i32 {
        let count;
        if speed < 0.5 {
            let expected = f64::from(period) * speed / (1.0 - speed) + self.accumulated_error;
            count = java_round(expected);
            self.accumulated_error = expected - f64::from(count);
        } else {
            count = period;
            let expected = f64::from(period) * (2.0 * speed - 1.0) / (1.0 - speed) + self.accumulated_error;
            self.remaining_input_to_copy = java_round(expected);
            self.accumulated_error = expected - f64::from(self.remaining_input_to_copy);
        }
        Self::make_room(&mut self.output, self.output_frames, period + count, self.channels);
        let c = self.channels;
        let (from, to) = (position as usize * c, self.output_frames as usize * c);
        self.output[to..to + period as usize * c].copy_from_slice(&self.input[from..from + period as usize * c]);
        self.overlap_add(count, self.output_frames + period, position + period, position);
        self.output_frames += period + count;
        count
    }

    fn change_speed(&mut self, speed: f64) {
        if self.input_frames < self.max_required {
            return;
        }
        let count = self.input_frames;
        let mut position = 0;
        loop {
            if self.remaining_input_to_copy > 0 {
                position += self.copy_input_to_output(position);
            } else {
                let period = self.find_pitch_period(position);
                if speed > 1.0 {
                    position += period + self.skip_pitch_period(position, speed, period);
                } else {
                    position += self.insert_pitch_period(position, speed, period);
                }
            }
            if position + self.max_required > count {
                break;
            }
        }
        let c = self.channels;
        let remaining = self.input_frames - position;
        self.input.copy_within(position as usize * c..(position + remaining) as usize * c, 0);
        self.input_frames = remaining;
    }

    /// What was made since [before] frames of output moved to the pitch buffer, and read again
    /// from there at [rate] times the speed, a straight line between each two frames
    /// (adjustRate, interpolateFrame); one frame is kept back for the line to the next.
    fn adjust_rate(&mut self, rate: f32, before: i32) {
        if self.output_frames == before {
            return;
        }
        let mut new_rate = (self.rate as f32 / rate) as i64;
        let mut old_rate = i64::from(self.rate);
        while new_rate != 0 && old_rate != 0 && new_rate % 2 == 0 && old_rate % 2 == 0 {
            new_rate /= 2;
            old_rate /= 2;
        }
        // moveNewSamplesToPitchBuffer
        let c = self.channels;
        let count = self.output_frames - before;
        Self::make_room(&mut self.pitch_buffer, self.pitch_frames, count, c);
        let (from, to) = (before as usize * c, self.pitch_frames as usize * c);
        self.pitch_buffer[to..to + count as usize * c].copy_from_slice(&self.output[from..from + count as usize * c]);
        self.output_frames = before;
        self.pitch_frames += count;
        for position in 0..self.pitch_frames - 1 {
            while i64::from(self.old_rate_position + 1) * new_rate > i64::from(self.new_rate_position) * old_rate {
                Self::make_room(&mut self.output, self.output_frames, 1, c);
                // Where the new frame falls between this frame and the next, in whole steps.
                let at = i64::from(self.new_rate_position) * old_rate;
                let left = i64::from(self.old_rate_position) * new_rate;
                let right = i64::from(self.old_rate_position + 1) * new_rate;
                let (ratio, width) = (right - at, right - left);
                for channel in 0..c {
                    let index = position as usize * c + channel;
                    let (here, next) = (self.pitch_buffer[index], self.pitch_buffer[index + c]);
                    self.output[self.output_frames as usize * c + channel] =
                        (ratio as f32 * here + (width - ratio) as f32 * next) / width as f32;
                }
                self.new_rate_position += 1;
                self.output_frames += 1;
            }
            self.old_rate_position += 1;
            if i64::from(self.old_rate_position) == old_rate {
                self.old_rate_position = 0;
                self.new_rate_position = 0;
            }
        }
        // removePitchFrames
        let gone = self.pitch_frames - 1;
        if gone != 0 {
            self.pitch_buffer.copy_within(gone as usize * c..self.pitch_frames as usize * c, 0);
            self.pitch_frames -= gone;
        }
    }

    fn process(&mut self) {
        let before = self.output_frames;
        let s = self.stretch();
        let r = 1f32 * self.pitch;
        if s > MINIMUM_SPEEDUP_RATE || s < MINIMUM_SLOWDOWN_RATE {
            self.change_speed(s);
        } else {
            self.copy_to_output(0, self.input_frames);
            self.input_frames = 0;
        }
        if r != 1. {
            self.adjust_rate(r, before);
        }
    }
}

/// A sound played at [speed], its pitch kept or moved by a multiplier, through Sonic: the frames
/// of a tape, or of the music played otherwise (Nightcore, Slowed), on their way to the card's
/// rate (player.rs). Begun again from nothing at a seek, as the phone's Sonic
/// is flushed.
pub struct AtSpeed<S: Sound> {
    sound: S,
    sonic: Sonic,
    taken: Vec<f32>,
    ended: bool,
}

impl<S: Sound> AtSpeed<S> {
    /// [sound], stereo at [rate], at [speed] and [pitch].
    pub fn new(sound: S, rate: u32, speed: f32, pitch: f32) -> AtSpeed<S> {
        AtSpeed { sound, sonic: Sonic::pitched(rate, 2, speed, pitch), taken: Vec::new(), ended: false }
    }
}

impl<S: Sound> Sound for AtSpeed<S> {
    fn next(&mut self, out: &mut Vec<f32>) -> bool {
        loop {
            let before = out.len();
            self.sonic.take(out);
            if out.len() > before {
                return true;
            }
            if self.ended {
                return false;
            }
            self.taken.clear();
            if self.sound.next(&mut self.taken) {
                self.sonic.queue(&self.taken);
            } else {
                self.sonic.end();
                self.ended = true;
            }
        }
    }

    fn seek(&mut self, seconds: f64) -> bool {
        self.sonic.flush();
        self.ended = false;
        self.sound.seek(seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The made-up voice SonicOutputs.java makes, in whole numbers so that both make the same.
    fn voice(frames: usize) -> Vec<f32> {
        let mut out = vec![0f32; frames * 2];
        let mut seed: u64 = 20261204;
        let mut period: i64 = 160;
        for frame in 0..frames {
            seed = (seed * 1664525 + 1013904223) & 0xFFFF_FFFF;
            if frame % 2205 == 0 {
                period = 100 + ((seed >> 24) % 200) as i64;
            }
            let at = frame as i64;
            let value = ((at % period) * 2 - period) * 8000 / period + ((seed >> 20) % 512) as i64 - 256;
            out[frame * 2] = value as f32 / 32768f32;
            out[frame * 2 + 1] = (value * 3 / 4) as f32 / 32768f32;
        }
        out
    }

    /// The phone's Sonic and this one make the same of the same voice at every tape speed, to
    /// the last bit of every sample and the last sample, end of the stream included.
    /// What Sonic makes of the voice at [speed] and [pitch], fed in [chunk]s and ended, against
    /// the phone's answer [theirs]: its first samples to the bit, its count, and a hash of all.
    fn holds_to(voice: &[f32], rate: u32, chunk: usize, speed: f32, pitch: f32, theirs: &serde_json::Value) {
        let mut sonic = Sonic::pitched(rate, 2, speed, pitch);
        let mut made = Vec::new();
        for piece in voice.chunks(chunk * 2) {
            sonic.queue(piece);
            sonic.take(&mut made);
        }
        sonic.end();
        sonic.take(&mut made);
        let head: Vec<i64> = made.iter().take(24).map(|s| i64::from(s.to_bits() as i32)).collect();
        let theirs_head: Vec<i64> = theirs["head"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        assert_eq!(head, theirs_head, "at {speed} and {pitch}");
        assert_eq!(made.len() as u64, theirs["samples"].as_u64().unwrap(), "at {speed} and {pitch}");
        let mut hash: u64 = 0xcbf29ce484222325;
        for sample in &made {
            for byte in sample.to_bits().to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
        }
        assert_eq!(format!("{hash:x}"), theirs["fnv"].as_str().unwrap(), "at {speed} and {pitch}");
    }

    /// The music played otherwise, Nightcore's speed and pitch and Slowed's, a pitch alone and a
    /// speed alone, as the phone's Media3 Sonic makes the same voice, to the bit.
    #[test]
    fn pitches_a_voice_as_the_phone_does() {
        let phone: serde_json::Value =
            serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/sonic.json"))).unwrap();
        let rate = phone["rate"].as_u64().unwrap() as u32;
        let chunk = phone["chunk"].as_u64().unwrap() as usize;
        let voice = voice(phone["frames"].as_u64().unwrap() as usize);
        let cases = phone["pitched"].as_array().unwrap();
        assert!(cases.len() >= 2);
        for theirs in cases {
            let speed = theirs["speed"].as_f64().unwrap() as f32;
            let pitch = f32::from_bits(theirs["pitch"].as_i64().unwrap() as u32);
            holds_to(&voice, rate, chunk, speed, pitch, theirs);
        }
    }

    #[test]
    fn speeds_a_voice_as_the_phone_does() {
        let phone: serde_json::Value =
            serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/sonic.json"))).unwrap();
        let rate = phone["rate"].as_u64().unwrap() as u32;
        let frames = phone["frames"].as_u64().unwrap() as usize;
        let chunk = phone["chunk"].as_u64().unwrap() as usize;
        let voice = voice(frames);
        for theirs in phone["speeds"].as_array().unwrap() {
            holds_to(&voice, rate, chunk, theirs["speed"].as_f64().unwrap() as f32, 1., theirs);
        }
    }
}

//! The trim card's ear (the phone's TrimEar.kt): the song whole in memory, played from wherever
//! one of its ends is taken. Not the player's own machinery, nor a preview's: those open a file
//! at a place, which is far too long for an end on the move. `reader` says what is heard when.
//!
//! The sound card is asked for when something is first heard and not when the card opens, and
//! kept until the card closes. Nothing heard here is counted as a listen.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::reader::Reader;
use super::shape::{Listening, Shape};
use crate::audio::decode::Decoding;
use crate::audio::{loudness, volume};

/// The song is held in pieces of this many frames, each there to be heard once it is full.
const CHUNK: usize = 1 << 15;
/// No more than this of a song is held, a hundred megabytes for every ten minutes: past it an end
/// is still moved, unheard.
const MOST_SECONDS: usize = 3 * 60 * 60;
/// How many frames the sound card is given at a time, where it lets that be asked: few enough
/// that what is heard is not behind the pointer.
const BURST: u32 = 512;

/// A song's frames, two channels in sixteen bits, filled by one thread while another plays them.
struct Sound {
    rate: AtomicU32,
    chunks: OnceLock<Box<[OnceLock<Box<[i16]>>]>>,
    ready: AtomicUsize,
}

impl Sound {
    fn new() -> Sound {
        Sound { rate: AtomicU32::new(0), chunks: OnceLock::new(), ready: AtomicUsize::new(0) }
    }

    fn begin(&self, rate: u32) {
        self.rate.store(rate, Ordering::Release);
        let _ = self.chunks.set((0..rate as usize * MOST_SECONDS / CHUNK + 1).map(|_| OnceLock::new()).collect());
    }

    /// The next piece of the song; false once no more is held.
    fn add(&self, piece: Vec<i16>) -> bool {
        let ready = self.ready.load(Ordering::Acquire);
        let Some(slot) = self.chunks.get().and_then(|chunks| chunks.get(ready / CHUNK)) else { return false };
        let frames = piece.len() / 2;
        let _ = slot.set(piece.into_boxed_slice());
        self.ready.store(ready + frames, Ordering::Release);
        true
    }

    fn frame(&self, at: usize, channel: usize) -> f32 {
        let chunk = self.chunks.get().and_then(|chunks| chunks.get(at / CHUNK)?.get());
        chunk.and_then(|chunk| chunk.get(at % CHUNK * 2 + channel)).map_or(0., |&sample| f32::from(sample) / 32_768.)
    }

    /// One channel at [ms] of the song, on a curve through the four frames round it; silence
    /// where it is not decoded yet, or past its end.
    fn at(&self, ms: f64, channel: usize) -> f32 {
        let place = ms * f64::from(self.rate.load(Ordering::Acquire)) / 1000.;
        let ready = self.ready.load(Ordering::Acquire);
        if place < 0. || place + 1. >= ready as f64 {
            return 0.;
        }
        let whole = place as usize;
        let t = (place - whole as f64) as f32;
        let [a, b, c, d] =
            [whole.saturating_sub(1), whole, whole + 1, (whole + 2).min(ready - 1)].map(|at| self.frame(at, channel));
        let (one, two, three) = ((c - a) / 2., a - 2.5 * b + 2. * c - d / 2., (d - a) / 2. + 1.5 * (b - c));
        ((three * t + two) * t + one) * t + b
    }
}

struct Inner {
    sound: Sound,
    reader: Mutex<Reader>,
    /// The loudest of each hundredth of a second of the song, as far as it is decoded.
    peaks: Mutex<Vec<f32>>,
    running: AtomicBool,
    /// The song's loudness evened out as the player does it, an f32's bits.
    level: AtomicU32,
    /// How far behind what the card is given it is heard, in microseconds.
    latency: AtomicU64,
}

pub struct Ear {
    inner: Arc<Inner>,
    aloud: bool,
    /// Holds the sound card for as long as it is not dropped.
    speaker: OnceLock<Sender<()>>,
}

fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Ear {
    /// The song at [path], [length_ms] long where that is known, read on a thread of its own:
    /// [read] is told there of its shape once it is whole, or that it could not be read, and is
    /// not told at all once this is dropped. Not [aloud], nothing is asked of the sound card.
    pub fn open(path: PathBuf, length_ms: i64, aloud: bool, read: impl FnOnce(Option<Shape>) + Send + 'static) -> Ear {
        let length = if length_ms > 0 { length_ms as f64 } else { f64::MAX };
        let inner = Arc::new(Inner {
            sound: Sound::new(),
            reader: Mutex::new(Reader::new(48_000, length)),
            peaks: Mutex::default(),
            running: AtomicBool::new(true),
            level: AtomicU32::new(1f32.to_bits()),
            latency: AtomicU64::new(0),
        });
        let into = inner.clone();
        let _ = std::thread::Builder::new().name("jukebox-trim-read".into()).spawn(move || {
            into.level.store(level_of(&path).to_bits(), Ordering::Release);
            let shape = decode(&path, &into);
            if into.running.load(Ordering::Acquire) {
                read(shape);
            }
        });
        Ear { inner, aloud, speaker: OnceLock::new() }
    }

    /// Does [what] to what is heard, the sound card opened the first time.
    pub fn hear(&self, what: impl FnOnce(&mut Reader)) {
        what(&mut locked(&self.inner.reader));
        if self.aloud {
            self.speaker.get_or_init(|| speak(self.inner.clone()));
        }
    }

    /// The same without anything being begun: nothing is asked of the sound card.
    pub fn quietly(&self, what: impl FnOnce(&mut Reader)) {
        what(&mut locked(&self.inner.reader));
    }

    pub fn busy(&self) -> bool {
        locked(&self.inner.reader).busy()
    }

    /// Where in the song it is as it is heard, in ms: what the sound card has still to play is
    /// not counted, but for what lies before the place it was begun from.
    pub fn place(&self) -> Option<f64> {
        let (begun, at) = locked(&self.inner.reader).at()?;
        Some((at - self.inner.latency.load(Ordering::Acquire) as f64 / 1000.).max(begun))
    }

    /// The loudest of each hundredth of a second so far, given to [look].
    pub fn peaks<T>(&self, look: impl FnOnce(&[f32]) -> T) -> T {
        look(&locked(&self.inner.peaks))
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        self.inner.running.store(false, Ordering::Release);
        self.speaker.take();
    }
}

/// How the player evens out the song at [path], where that is on and the song has been measured.
fn level_of(path: &Path) -> f32 {
    if !loudness::enabled(&crate::places::loudness()) {
        return 1.;
    }
    let store = loudness::store::Store::new(crate::places::loudness_gains());
    let known = loudness::store::fingerprint(path).and_then(|print| store.get(&print)).or_else(|| loudness::measure::tags(path));
    known.map_or(1., |gain| loudness::factor(loudness::applied_db(gain.track_db, gain.track_peak)))
}

/// The song decoded into [into], and what it came to; none where it cannot be, or is no longer
/// wanted.
fn decode(path: &Path, into: &Inner) -> Option<Shape> {
    let mut song = Decoding::open(path).ok()?;
    into.sound.begin(song.rate);
    let mut listening = Listening::new(song.rate);
    let mut packet = Vec::new();
    let mut piece: Vec<i16> = Vec::with_capacity(CHUNK * 2);
    let mut held = true;
    while into.running.load(Ordering::Acquire) && song.next(&mut packet) {
        listening.hear(&packet);
        for sample in packet.drain(..).take(if held { usize::MAX } else { 0 }) {
            piece.push((sample.clamp(-1., 1.) * 32_767.) as i16);
            if piece.len() == CHUNK * 2 {
                held = into.sound.add(std::mem::replace(&mut piece, Vec::with_capacity(CHUNK * 2)));
            }
        }
        listening.peaks_into(&mut locked(&into.peaks));
    }
    if !into.running.load(Ordering::Acquire) {
        return None;
    }
    into.sound.add(piece);
    Some(listening.done()).filter(|shape| shape.duration_ms > 0)
}

/// The sound card playing what [inner]'s reader reads, on a thread that holds it until the
/// sender given back is dropped. With no card to be had the ends are still moved, unheard.
fn speak(inner: Arc<Inner>) -> Sender<()> {
    let (held, until) = channel::<()>();
    let _ = std::thread::Builder::new().name("jukebox-trim-ear".into()).spawn(move || {
        match stream(&inner) {
            Ok(stream) => {
                let _ = until.recv();
                drop(stream);
            }
            Err(error) => {
                eprintln!("the trim card is not heard: {error}");
                while until.recv_timeout(std::time::Duration::from_millis(100)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    locked(&inner.reader).stop();
                }
            }
        }
        // A song's worth of memory goes with it.
        drop(inner);
        crate::memory::give_back();
    });
    held
}

fn stream(inner: &Arc<Inner>) -> Result<cpal::Stream, String> {
    let device = cpal::default_host().default_output_device().ok_or("no sound card to play on")?;
    let supported = device.default_output_config().map_err(|error| error.to_string())?;
    let burst = match supported.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } => cpal::BufferSize::Fixed(BURST.clamp(*min, (*max).max(*min))),
        cpal::SupportedBufferSize::Unknown => cpal::BufferSize::Default,
    };
    let config = supported.config();
    locked(&inner.reader).set_rate(config.sample_rate);
    let quick = cpal::StreamConfig { buffer_size: burst, ..config.clone() };
    let stream = built(&device, quick, inner.clone()).or_else(|_| built(&device, config, inner.clone())).map_err(|error| error.to_string())?;
    stream.play().map_err(|error| error.to_string())?;
    Ok(stream)
}

fn built(device: &cpal::Device, config: cpal::StreamConfig, inner: Arc<Inner>) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels);
    let rate = f64::from(config.sample_rate);
    let mut frames: Vec<f32> = Vec::new();
    let mut loud_was = volume::gain();
    device.build_output_stream::<f32, _, _>(
        config,
        move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let count = out.len() / channels;
            let stamp = info.timestamp();
            let ahead = stamp.playback.duration_since(stamp.callback).as_secs_f64() + count as f64 / rate;
            inner.latency.store((ahead * 1e6) as u64, Ordering::Release);
            frames.resize(count * 2, 0.);
            locked(&inner.reader).render(|ms, channel| inner.sound.at(ms, channel), &mut frames);
            let level = f32::from_bits(inner.level.load(Ordering::Acquire));
            // The app's own volume, slid to across the buffer as the player does.
            let loud = volume::gain();
            let slide = (loud - loud_was) / count.max(1) as f32;
            for (nth, (heard, frame)) in frames.chunks_exact(2).zip(out.chunks_mut(channels)).enumerate() {
                let gain = level * (loud_was + slide * (nth + 1) as f32);
                frame.fill(0.);
                match frame {
                    [only] => *only = (heard[0] + heard[1]) / 2. * gain,
                    [left, right, ..] => (*left, *right) = (heard[0] * gain, heard[1] * gain),
                    [] => {}
                }
            }
            loud_was = loud;
        },
        |error| eprintln!("the sound card: {error}"),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song held in pieces is read across them as if it were one, on the curve between frames,
    /// and is silence where there is nothing yet.
    #[test]
    fn a_song_is_read_across_its_pieces_and_is_silent_past_them() {
        let sound = Sound::new();
        sound.begin(1_000);
        let ramp = |from: usize, frames: usize| (from..from + frames).flat_map(|n| [(n / 4) as i16, -((n / 4) as i16)]).collect::<Vec<_>>();
        assert_eq!(sound.at(5., 0), 0.);
        assert!(sound.add(ramp(0, CHUNK)));
        assert_eq!(sound.at(CHUNK as f64 + 10., 0), 0.);
        assert!(sound.add(ramp(CHUNK, 100)));
        for at in [100., CHUNK as f64 - 0.5, CHUNK as f64 + 0.5, CHUNK as f64 + 50.25] {
            let meant = (at / 4.) as f32 / 32_768.;
            assert!((sound.at(at, 0) - meant).abs() < 2. / 32_768., "{at}");
            assert!((sound.at(at, 1) + meant).abs() < 2. / 32_768., "{at}");
        }
        assert_eq!(sound.at(CHUNK as f64 + 100., 0), 0.);
    }

    /// On this computer's own card, with a song given by JUKEBOX_TEST_SONG and nothing to be
    /// heard of it: how long it is until it can be heard anywhere, and how far behind it is.
    #[test]
    #[ignore = "opens the sound card"]
    fn how_soon_it_is_heard() {
        let Some(song) = std::env::var_os("JUKEBOX_TEST_SONG") else { return };
        volume::silence_for_tests();
        let began = std::time::Instant::now();
        let (told, read) = channel();
        let ear = Ear::open(song.into(), 0, true, move |shape| told.send(shape.map(|shape| shape.duration_ms)).unwrap());
        ear.hear(|reader| reader.play(1_000.));
        while ear.place().is_none_or(|at| at <= 1_000.) {
            assert!(began.elapsed().as_secs() < 5, "nothing is heard");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        println!("first heard after {:?}", began.elapsed());
        println!("{:?} ms of it read after {:?}", read.recv().unwrap(), began.elapsed());
        println!("heard {} us behind", ear.inner.latency.load(Ordering::Acquire));
        let (at, then) = (ear.place().unwrap(), std::time::Instant::now());
        std::thread::sleep(std::time::Duration::from_secs(1));
        let gone = ear.place().unwrap() - at - then.elapsed().as_secs_f64() * 1000.;
        assert!(gone.abs() < 60., "{gone} ms off the clock in a second");
    }
}

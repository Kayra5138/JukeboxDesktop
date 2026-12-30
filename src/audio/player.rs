//! Playing songs: their frames decoded on a thread of their own, brought to the sound card's rate
//! where they are at another (rubato), one after the other and into each other by the mixer
//! (mix.rs), and handed through a ring a quarter of a second long to the sound card's own
//! thread (cpal), which plays what is there, through the fader of a pause, a seek or a pressed
//! button (fade.rs), and silence where nothing is. The chain is the app's own,
//! so that a crossfade is mixed into it sample by sample as the phone's is
//! (Crossfade 2.0) and nothing stands between.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::HeapRb;
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

use super::decode::Decoding;
use super::fade::{FadePlan, Fader, Shape, SharedFade};
use super::mix::{Happened, MixPlan, Mixer, Song, Sound};
use super::shaping::Shaper;
use super::sonic::{AtSpeed, Sonic};
use super::spectrum::{Clock, Hearing, Tap};
use super::wind_down::WindDown;
use crate::trim::Part;

/// A fade the player is asked for with what it is asked to do: its length, none for nought,
/// and its curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fade {
    pub ms: u64,
    pub equal_power: bool,
}

impl Fade {
    #[cfg(any(test, feature = "testing"))]
    pub const NONE: Fade = Fade { ms: 0, equal_power: true };

    fn plan(self, shape: Shape, rate: u32) -> FadePlan {
        FadePlan::of(shape, self.ms, rate, self.equal_power)
    }
}

/// A song to be opened: the part of its file that is played, and its speed and pitch: a tape's
/// own speed at its own pitch, the music's (one, or Nightcore's or Slowed's).
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub id: String,
    pub path: PathBuf,
    pub part: Part,
    pub speed: f32,
    pub pitch: f32,
}

impl Source {
    /// The whole of a file as it is.
    pub fn whole(id: impl Into<String>, path: impl Into<PathBuf>) -> Source {
        Source { id: id.into(), path: path.into(), part: Part::default(), speed: 1., pitch: 1. }
    }
}

/// The song to come after the one playing, and the crossfade into it, if any.
#[derive(Debug, Clone, PartialEq)]
pub struct Upcoming {
    pub source: Source,
    pub crossfade: Option<MixPlan>,
}

/// What the player is asked to do.
enum Command {
    /// Plays a song from [from] seconds into its file (its part's beginning, or where a tape was
    /// left), rising over [fade] (a pressed next or previous).
    /// [held]: opened and readied there, the ring filled, but silent until a `Resume` (playing
    /// together, §7.3: begun at a moment set ahead).
    Play { source: Source, fade: Fade, from: f64, held: bool },
    /// The song playing at another speed and pitch from where it is heard: a tape's, or the
    /// music played otherwise.
    Speed(f32, f32, Fade),
    /// What comes after song [after], if that is still the one playing.
    Next { after: String, next: Option<Upcoming> },
    Pause(Fade),
    Resume(Fade),
    Seek(f64, Fade),
    /// [Command] done at that moment, to the millisecond rather than when the window's timers
    /// wake; any other command asked before then (but what comes next) takes its place.
    Later(Instant, Box<Command>),
}

/// How far behind what the card is given what it plays is heard, in microseconds, as the card
/// last said it (`u64::MAX` before it has): one card for the app, so one value.
static LATENCY_US: AtomicU64 = AtomicU64::new(u64::MAX);

/// How far behind the moment it is handed on a frame is heard, in ms: what the card holds and
/// the buffer it was handed in, as it last said (docs/sync-protocol.md §7.1 `latency`). None
/// before the card has played anything.
pub fn output_latency_ms() -> Option<i64> {
    let us = LATENCY_US.load(Ordering::Acquire);
    (us != u64::MAX).then(|| (us / 1000) as i64)
}

/// What the player tells: where the song heard is (seconds), that it has gone on by itself to
/// the next song it was told of, that the last has ended with nothing after it, or that a song
/// could not be played.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    At(f64),
    Moved(String),
    Ended,
    Failed,
}

/// The player, to be asked from the window's thread.
pub struct Player {
    commands: Sender<Command>,
    /// The sleep timer's long way down, a ceiling over everything the card plays.
    pub wind_down: Arc<WindDown>,
    /// What is heard, for what moves with the music to draw (spectrum.rs): taken once.
    hearing: Option<Hearing>,
    /// Where the song heard is, as the player last looked (`Player::heard_now`).
    heard: Arc<std::sync::Mutex<Option<Heard>>>,
}

/// Where song [id] is heard, [seconds] into it, at [at] (ms since 1970), looked at every few ms
/// while it plays and carried on between the card's calls: where a phone is told it is, playing
/// together to the millisecond (§7.3); the window's own position moves on every quarter second.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub id: String,
    pub seconds: f64,
    pub at: i64,
}

/// How long the ring between the decoding and the sound card is, in seconds.
const RING_SECONDS: f64 = 0.25;
/// How many frames are rendered and their rate changed at a time.
const CHUNK: usize = 1024;
/// How often where the song is is told, in seconds.
const TELL_EVERY: f64 = 0.25;

impl Player {
    /// Starts the player on the default sound card; [told] is called, on the player's thread,
    /// with what happens.
    pub fn start(told: impl Fn(Event) + Send + 'static) -> Result<Player, String> {
        let (commands, received) = channel();
        let (ready, started) = channel();
        let wind_down = WindDown::new();
        let ceiling = wind_down.clone();
        let heard = Arc::new(std::sync::Mutex::new(None));
        let looked = heard.clone();
        std::thread::Builder::new()
            .name("player".into())
            .spawn(move || run(received, told, ready, ceiling, looked))
            .map_err(|e| e.to_string())?;
        let hearing = started.recv().map_err(|e| e.to_string())??;
        Ok(Player { commands, wind_down, hearing: Some(hearing), heard })
    }

    /// Where the song heard is now, as the player last looked (a few ms ago while it plays).
    pub fn heard_now(&self) -> Option<Heard> {
        self.heard.lock().ok()?.clone()
    }

    /// What is heard as it is heard, for the window to draw: the first to ask has it.
    pub fn take_hearing(&mut self) -> Option<Hearing> {
        self.hearing.take()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn play(&self, id: String, path: PathBuf, fade: Fade) {
        self.play_at(Source::whole(id, path), fade, 0.);
    }
    /// As `play_at`, the song readied there and silent until `resume` (or `resume_at`): begun at
    /// a moment set ahead, together with the phone (§7.3).
    pub fn play_held(&self, source: Source, from: f64) {
        let fade = Fade { ms: 0, equal_power: true };
        let _ = self.commands.send(Command::Play { source, fade, from, held: true });
    }
    /// Resumed at [at] (`Instant`), to the millisecond: a song held, begun together.
    pub fn resume_at(&self, at: Instant, fade: Fade) {
        let _ = self.commands.send(Command::Later(at, Box::new(Command::Resume(fade))));
    }
    /// Gone to [seconds] at [at]: joined at the place the phone will be then.
    pub fn seek_at(&self, at: Instant, seconds: f64, fade: Fade) {
        let _ = self.commands.send(Command::Later(at, Box::new(Command::Seek(seconds, fade))));
    }
    /// Plays [source] from [from] seconds into its file: a tape where it was left.
    pub fn play_at(&self, source: Source, fade: Fade, from: f64) {
        let _ = self.commands.send(Command::Play { source, fade, from, held: false });
    }
    /// The song playing at [speed] and [pitch] from here on.
    pub fn set_speed(&self, speed: f32, pitch: f32, fade: Fade) {
        let _ = self.commands.send(Command::Speed(speed, pitch, fade));
    }
    /// Tells the player what comes after song [after]: to be told again whenever it changes.
    pub fn next(&self, after: String, next: Option<Upcoming>) {
        let _ = self.commands.send(Command::Next { after, next });
    }
    pub fn pause(&self, fade: Fade) {
        let _ = self.commands.send(Command::Pause(fade));
    }
    pub fn resume(&self, fade: Fade) {
        let _ = self.commands.send(Command::Resume(fade));
    }
    pub fn seek(&self, seconds: f64, fade: Fade) {
        let _ = self.commands.send(Command::Seek(seconds, fade));
    }
}

/// What the sound card's thread shares with the player's.
struct Shared {
    /// Silence, whatever is in the ring, once a pause's fade has played out: paused.
    paused: AtomicBool,
    /// What is in the ring to be thrown away and the count of frames begun again: another
    /// song, or another place in it. The card's thread clears it when done.
    flush: AtomicBool,
    /// Frames of songs the sound card has been given since the ring was last emptied.
    played: AtomicU64,
    /// Frames the sound card has been given, songs and silence: its clock.
    clock: AtomicU64,
    /// How many frames are given ahead of what is heard: what the card holds before it plays
    /// it, as it says at each call. What it has been given is not yet what is heard.
    latency: AtomicU64,
    /// The fade of a pause, a seek or a pressed button.
    fade: SharedFade,
    /// The card's rate; how many times the count of frames played has been begun again, which
    /// the looks at what is heard are told apart by (spectrum.rs); and when the card last
    /// called (`spectrum::now_ns`) and how many frames of songs it played then, which the window
    /// carries the count on by between calls.
    rate: u32,
    generation: AtomicU64,
    called_at: AtomicU64,
    called_played: AtomicU64,
}

impl Clock for Shared {
    fn rate(&self) -> u32 {
        self.rate
    }

    /// The frame heard now: what the card has played, less what it holds, carried on from its
    /// last call by the time since, no further than it played then (nothing while paused).
    fn heard(&self) -> Option<(u64, f64)> {
        let generation = self.generation.load(Ordering::Acquire);
        let played = self.played.load(Ordering::Acquire);
        let latency = self.latency.load(Ordering::Acquire);
        let at = self.called_at.load(Ordering::Acquire);
        let then = self.called_played.load(Ordering::Acquire);
        if self.flush.load(Ordering::Acquire) || self.generation.load(Ordering::Acquire) != generation {
            return None;
        }
        let since = super::spectrum::now_ns().saturating_sub(at) as f64 / 1e9 * f64::from(self.rate);
        Some((generation, played.saturating_sub(latency) as f64 + since.min(then as f64)))
    }
}

/// Where in the ring a song begins to be heard: the ring's frame [at], [from] seconds into
/// song [id], whether it came on by itself after the one before, and at what [speed]: a tape
/// at one and a half goes on a second and a half for each second heard.
struct Mark {
    at: u64,
    id: String,
    from: f64,
    joined: bool,
    speed: f64,
}

fn run(commands: Receiver<Command>, told: impl Fn(Event), ready: Sender<Result<Hearing, String>>, wind_down: Arc<WindDown>, looked: Arc<std::sync::Mutex<Option<Heard>>>) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        let _ = ready.send(Err("no sound card to play on".into()));
        return;
    };
    let config = match device.default_output_config() {
        Ok(config) => config.config(),
        Err(error) => {
            let _ = ready.send(Err(error.to_string()));
            return;
        }
    };
    let rate = config.sample_rate;
    let card_channels = usize::from(config.channels);
    let ring = HeapRb::<f32>::new(((rate as f64 * RING_SECONDS) as usize) * 2);
    let (mut into, mut from) = ring.split();
    let shared = Arc::new(Shared {
        paused: AtomicBool::new(true),
        flush: AtomicBool::new(false),
        played: AtomicU64::new(0),
        clock: AtomicU64::new(0),
        latency: AtomicU64::new(0),
        fade: SharedFade::new(),
        rate,
        generation: AtomicU64::new(0),
        called_at: AtomicU64::new(0),
        called_played: AtomicU64::new(0),
    });
    let (mut tap, hearing) = Tap::new(shared.clone());
    let card = shared.clone();
    let mut fader = Fader::default();
    // The app's own volume (volume.rs) as it was at the last buffer's end: a change is slid to
    // across the next buffer rather than stepped, which would click.
    let mut loud_was = super::volume::gain();
    let stream = device.build_output_stream::<f32, _, _>(
        config,
        move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let stamp = info.timestamp();
            let ahead = stamp.playback.duration_since(stamp.callback).as_secs_f64() * f64::from(rate);
            let given = (out.len() / card_channels) as u64;
            card.latency.store(ahead as u64 + given, Ordering::Release);
            LATENCY_US.store(((ahead + given as f64) * 1e6 / f64::from(rate)) as u64, Ordering::Release);
            card.clock.fetch_add(given, Ordering::Release);
            if card.flush.load(Ordering::Acquire) {
                from.clear();
                card.played.store(0, Ordering::Release);
                card.generation.fetch_add(1, Ordering::AcqRel);
                card.flush.store(false, Ordering::Release);
            }
            fader.take(card.fade.get());
            let ceiling = wind_down.gain();
            let loud = super::volume::gain();
            let slide = (loud - loud_was) / (given.max(1) as f32);
            let paused = card.paused.load(Ordering::Acquire);
            let mut frames = 0u64;
            for (nth, frame) in out.chunks_mut(card_channels).enumerate() {
                // A pause plays its fade out before it is silent.
                let playing = from.occupied_len() >= 2 && (!paused || fader.falling());
                let (left, right) = if playing {
                    frames += 1;
                    let gain = fader.next_gain() * ceiling * (loud_was + slide * (nth + 1) as f32);
                    (from.try_pop().unwrap_or(0.) * gain, from.try_pop().unwrap_or(0.) * gain)
                } else {
                    (0., 0.)
                };
                for (at, sample) in frame.iter_mut().enumerate() {
                    *sample = match at {
                        0 => left,
                        1 => right,
                        _ => 0.,
                    };
                }
                if card_channels == 1 {
                    frame[0] = (left + right) / 2.;
                }
            }
            loud_was = loud;
            card.played.fetch_add(frames, Ordering::Release);
            card.called_played.store(frames, Ordering::Release);
            card.called_at.store(super::spectrum::now_ns(), Ordering::Release);
        },
        |error| eprintln!("the sound card: {error}"),
        None,
    );
    let stream = match stream {
        Ok(stream) => stream,
        Err(error) => {
            let _ = ready.send(Err(error.to_string()));
            return;
        }
    };
    if let Err(error) = stream.play() {
        let _ = ready.send(Err(error.to_string()));
        return;
    }
    let _ = ready.send(Ok(hearing));

    // Empties the ring and has the count of frames heard begin again, once the card has done
    // so: frames handed on before it had would be thrown away with the old ones.
    let flush = |shared: &Shared| {
        shared.flush.store(true, Ordering::Release);
        let asked = Instant::now();
        while shared.flush.load(Ordering::Acquire) && asked.elapsed() < Duration::from_millis(250) {
            std::thread::sleep(Duration::from_millis(1));
        }
    };

    let mut mixer = Mixer::new(rate);
    // The equalizer and the effects over what the mixer renders, before the ring (shaping.rs).
    let mut shaper = Shaper::new(rate);
    let mut upcoming: Option<Upcoming> = None;
    // The song playing as it was opened, for opening it again at another speed or pitch.
    let mut current: Option<Source> = None;
    // Frames handed to the ring since it was last emptied, where each song is heard from in
    // them, and whether the last one has ended in them with nothing after it.
    let mut pushed = 0u64;
    let mut marks: VecDeque<Mark> = VecDeque::new();
    let mut ended = false;
    let mut given_all_at: Option<u64> = None;
    let mut chunk = Vec::with_capacity(CHUNK * 2);
    let mut last_told = -1.0;
    // A command to be done at a moment (`Later`), and whether the song is held: readied with the
    // ring filled while paused, to be heard at once when resumed.
    let mut later: Option<(Instant, Command)> = None;
    let mut held = false;
    loop {
        // What is asked, waiting for it only when there is nothing to hand on, and no longer
        // than the moment of a command set for later.
        let paused = shared.paused.load(Ordering::Acquire);
        let busy = (mixer.current_id().is_some() || ended) && !paused;
        let due = later.as_ref().is_some_and(|(at, _)| Instant::now() >= *at);
        let asked = if due {
            later.take().map(|(_, command)| command)
        } else if busy {
            commands.try_recv().ok()
        } else {
            let wait = later.as_ref().map_or(Duration::from_millis(50), |(at, _)| at.saturating_duration_since(Instant::now()));
            match commands.recv_timeout(wait.min(Duration::from_millis(50))) {
                Ok(command) => Some(command),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        };
        // Anything else asked meanwhile replaces what was set for later: a pause before the
        // moment is not undone by it. What comes next is not a change of mind.
        let asked = match asked {
            Some(Command::Later(at, command)) => {
                later = Some((at, *command));
                None
            }
            Some(Command::Next { after, next }) => Some(Command::Next { after, next }),
            Some(command) => {
                if !due {
                    later = None;
                }
                if matches!(command, Command::Pause(_) | Command::Resume(_) | Command::Play { held: false, .. }) {
                    held = false;
                }
                Some(command)
            }
            None => None,
        };
        match asked {
            Some(Command::Later(..)) => {}
            Some(Command::Play { source, fade, from, held: holding }) => {
                flush(&shared);
                pushed = 0;
                marks.clear();
                ended = false;
                given_all_at = None;
                upcoming = None;
                last_told = -1.0;
                shaper.flush();
                tap.reset();
                match open(&source, rate) {
                    Some(song) => {
                        mixer.play(song, source.part);
                        let from = source.part.start_at(from);
                        if from > source.part.from {
                            mixer.seek(from);
                        }
                        marks.push_back(Mark { at: 0, id: source.id.clone(), from, joined: false, speed: f64::from(source.speed) });
                        current = Some(source);
                        shared.fade.set(fade.plan(Shape::In, rate));
                        // Held: silent, the ring filled meanwhile, heard from its first frame
                        // as it is resumed.
                        shared.paused.store(holding, Ordering::Release);
                        held = holding;
                    }
                    None => {
                        mixer.stop();
                        current = None;
                        told(Event::Failed);
                    }
                }
            }
            Some(Command::Speed(speed, pitch, fade)) => {
                // Opened again at the new speed from where it is heard now: what is in the ring
                // was made at the old one.
                let playing = current
                    .clone()
                    .filter(|was| mixer.current_id() == Some(was.id.as_str()) && (was.speed != speed || was.pitch != pitch))
                    .map(|was| Source { speed, pitch, ..was });
                let latency = shared.latency.load(Ordering::Acquire);
                let heard = shared.played.load(Ordering::Acquire).saturating_sub(latency);
                let here = marks.front().map(|m| m.from + heard.saturating_sub(m.at) as f64 / f64::from(rate) * m.speed);
                if let (Some(source), Some(here)) = (playing, here)
                    && let Some(song) = open(&source, rate)
                {
                    flush(&shared);
                    shaper.flush();
                    tap.reset();
                    mixer.play(song, source.part);
                    mixer.seek(here);
                    set_next(&mut mixer, upcoming.as_ref(), rate);
                    pushed = 0;
                    marks.clear();
                    marks.push_back(Mark { at: 0, id: source.id.clone(), from: mixer.place(), joined: false, speed: f64::from(speed) });
                    current = Some(source);
                    ended = false;
                    given_all_at = None;
                    last_told = -1.0;
                    shared.fade.set(fade.plan(Shape::In, rate));
                }
            }
            Some(Command::Next { after, next }) => {
                if mixer.current_id() == Some(after.as_str()) {
                    upcoming = next;
                    set_next(&mut mixer, upcoming.as_ref(), rate);
                }
            }
            Some(Command::Pause(fade)) => {
                if !shared.paused.load(Ordering::Acquire) {
                    // Faded down and then paused, the card playing on for as long as the fade does.
                    shared.fade.set(if fade.ms > 0 { fade.plan(Shape::Out, rate) } else { FadePlan::UNITY });
                    shared.paused.store(true, Ordering::Release);
                }
            }
            Some(Command::Resume(fade)) => {
                // Up from the level a pause still fading out had come to, or from silence.
                let plan = FadePlan { from_level: true, ..fade.plan(Shape::In, rate) };
                shared.fade.set(if fade.ms > 0 { plan } else { FadePlan::UNITY });
                shared.paused.store(false, Ordering::Release);
            }
            Some(Command::Seek(seconds, fade)) => {
                if let Some(id) = mixer.current_id().map(str::to_owned) {
                    // What is in the ring is of the old place: thrown away, the song read on
                    // from the new one, counted from there. A crossfade being mixed stops.
                    flush(&shared);
                    shaper.flush();
                    tap.reset();
                    mixer.seek(seconds);
                    set_next(&mut mixer, upcoming.as_ref(), rate);
                    pushed = 0;
                    marks.clear();
                    let speed = current.as_ref().map_or(1., |source| f64::from(source.speed));
                    marks.push_back(Mark { at: 0, id, from: mixer.place(), joined: false, speed });
                    ended = false;
                    given_all_at = None;
                    last_told = -1.0;
                    shared.fade.set(fade.plan(Shape::In, rate));
                }
            }
            None => {}
        }

        // Where it is, as heard: the card's frames played, less what it holds and has not
        // played yet; the song heard is the one whose mark that has passed.
        let latency = shared.latency.load(Ordering::Acquire);
        let heard = shared.played.load(Ordering::Acquire).saturating_sub(latency);
        while marks.len() >= 2 && marks[1].at <= heard {
            marks.pop_front();
            if let Some(mark) = marks.front().filter(|m| m.joined) {
                told(Event::Moved(mark.id.clone()));
                last_told = -1.0;
            }
        }
        if let Some(mark) = marks.front() {
            let at = mark.from + heard.saturating_sub(mark.at) as f64 / f64::from(rate) * mark.speed;
            if (at - last_told).abs() >= TELL_EVERY {
                last_told = at;
                told(Event::At(at));
            }
            // The same, carried on from the card's last call by the time since (Clock::heard),
            // and dated: where it is to the millisecond.
            if let Some((_, frames)) = Clock::heard(&*shared) {
                let seconds = mark.from + (frames - mark.at as f64).max(0.) / f64::from(rate) * mark.speed;
                let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                if let Ok(mut looked) = looked.lock() {
                    *looked = Some(Heard { id: mark.id.clone(), seconds, at });
                }
            }
        }

        if ended {
            // Ended once the ring has been given to the card and the card has played it out.
            let clock = shared.clock.load(Ordering::Acquire);
            if into.occupied_len() < 2 && given_all_at.is_none() {
                given_all_at = Some(clock);
            }
            if given_all_at.is_some_and(|at| clock >= at + latency) {
                // A song too short to have been told of before the end still is.
                while marks.len() >= 2 {
                    marks.pop_front();
                    if let Some(mark) = marks.front().filter(|m| m.joined) {
                        told(Event::Moved(mark.id.clone()));
                    }
                }
                marks.clear();
                ended = false;
                given_all_at = None;
                told(Event::Ended);
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
            continue;
        }
        if (shared.paused.load(Ordering::Acquire) && !held) || mixer.current_id().is_none() {
            continue;
        }
        // The ring kept full.
        while into.vacant_len() >= CHUNK * 2 {
            chunk.clear();
            for happened in mixer.render(&mut chunk, CHUNK) {
                match happened {
                    Happened::Joined { at, id, from } => {
                        current = upcoming.as_ref().map(|next| next.source.clone()).filter(|next| next.id == id);
                        let speed = current.as_ref().map_or(1., |next| next.speed);
                        marks.push_back(Mark { at: pushed + at as u64, id, from, joined: true, speed: f64::from(speed) });
                        // What comes after it is to be told anew.
                        upcoming = None;
                    }
                    Happened::Ended { .. } => ended = true,
                }
            }
            shaper.process(&mut chunk);
            // What is heard, looked at while the window watches: after the equalizer and the
            // effects, as it goes to the card, counted as the card counts it.
            tap.take(&chunk, pushed, shared.generation.load(Ordering::Acquire), rate);
            into.push_slice(&chunk);
            pushed += (chunk.len() / 2) as u64;
            if ended {
                break;
            }
        }
        // The rest of the time, the next song's opening decoded ahead, a little at a time.
        if !ended && !mixer.decode_ahead() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Opens [source] for the mixer, at the card's [rate], at its speed and pitch where either is
/// not one (a tape's speed at its own pitch, the music played otherwise; sonic.rs).
fn open(source: &Source, rate: u32) -> Option<Song> {
    let Source { id, path, speed, pitch, .. } = source;
    let (speed, pitch) = (*speed, *pitch);
    match Decoding::open(path) {
        Ok(decoding) if Sonic::changes(speed, pitch) => {
            let from = decoding.rate;
            let sound = AtRate::of(AtSpeed::new(decoding, from, speed, pitch), from, rate);
            Some(Song::new(id, Box::new(sound)).at_speed(f64::from(speed)))
        }
        Ok(decoding) => Some(Song::new(id, Box::new(AtRate::new(decoding, rate)))),
        Err(error) => {
            eprintln!("{error}");
            None
        }
    }
}

/// Tells the mixer what comes next, opening it only where it has not got it already.
fn set_next(mixer: &mut Mixer, upcoming: Option<&Upcoming>, rate: u32) {
    match upcoming {
        Some(next) => {
            mixer.set_next(Some(&next.source.id), next.source.part, next.crossfade.clone(), || open(&next.source, rate));
        }
        None => mixer.set_next(None, Part::default(), None, || None),
    }
}

impl Sound for Decoding {
    fn next(&mut self, out: &mut Vec<f32>) -> bool {
        Decoding::next(self, out)
    }
    fn seek(&mut self, seconds: f64) -> bool {
        Decoding::seek(self, seconds)
    }
}

/// A sound brought to the card's rate where it is at another, frame for frame where it lies:
/// the resampler's own delay taken off its start and its tail played out at the end, to as many
/// frames as the sound has at the new rate, so that one song's last frame meets the next one's
/// first and a place in it is where it is heard.
struct AtRate<S: Sound> {
    sound: S,
    resampler: Option<Fft<f32>>,
    ratio: f64,
    waiting: Vec<f32>,
    decoded: Vec<f32>,
    /// Frames of the resampler's delay still to drop.
    delay: usize,
    /// Frames of the sound taken in, and frames given out, since its beginning or a seek.
    fed: u64,
    given: u64,
    ended: bool,
}

impl AtRate<Decoding> {
    fn new(decoding: Decoding, rate: u32) -> AtRate<Decoding> {
        let from = decoding.rate;
        AtRate::of(decoding, from, rate)
    }
}

impl<S: Sound> AtRate<S> {
    fn of(sound: S, from: u32, to: u32) -> AtRate<S> {
        let resampler =
            (from != to).then(|| Fft::<f32>::new(from as usize, to as usize, CHUNK, 2, FixedSync::Input).ok()).flatten();
        let delay = resampler.as_ref().map_or(0, |r| r.output_delay());
        AtRate {
            sound,
            resampler,
            ratio: f64::from(to) / f64::from(from),
            waiting: Vec::new(),
            decoded: Vec::new(),
            delay,
            fed: 0,
            given: 0,
            ended: false,
        }
    }
}

impl<S: Sound> Sound for AtRate<S> {
    fn next(&mut self, out: &mut Vec<f32>) -> bool {
        let Some(resampler) = self.resampler.as_mut() else { return self.sound.next(out) };
        loop {
            let needed = resampler.input_frames_next();
            if !self.ended && self.waiting.len() < needed * 2 {
                self.decoded.clear();
                if self.sound.next(&mut self.decoded) {
                    self.fed += (self.decoded.len() / 2) as u64;
                    self.waiting.extend_from_slice(&self.decoded);
                } else {
                    self.ended = true;
                }
                continue;
            }
            let length = (self.fed as f64 * self.ratio).round() as u64;
            if self.ended && self.given >= length {
                return false;
            }
            // At the end, the last of the sound and then the resampler's tail, made whole chunks with silence.
            if self.waiting.len() < needed * 2 {
                self.waiting.resize(needed * 2, 0.);
            }
            let Ok(input) = InterleavedSlice::new(&self.waiting[..needed * 2], 2, needed) else { return false };
            let Ok(output) = resampler.process(&input, None) else { return false };
            self.waiting.drain(..needed * 2);
            let samples = output.take_data();
            let dropped = self.delay.min(samples.len() / 2);
            self.delay -= dropped;
            let mut made = &samples[dropped * 2..];
            if self.ended {
                let room = length.saturating_sub(self.given) as usize;
                made = &made[..made.len().min(room * 2)];
            }
            self.given += (made.len() / 2) as u64;
            if !made.is_empty() {
                out.extend_from_slice(made);
                return true;
            }
        }
    }

    fn seek(&mut self, seconds: f64) -> bool {
        let done = self.sound.seek(seconds);
        if let Some(resampler) = self.resampler.as_mut() {
            resampler.reset();
            self.delay = resampler.output_delay();
        }
        self.waiting.clear();
        self.fed = 0;
        self.given = 0;
        self.ended = false;
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Frames given in pieces of an awkward length, as a decoder gives them.
    struct Signal(Vec<f32>, usize);

    impl Sound for Signal {
        fn next(&mut self, out: &mut Vec<f32>) -> bool {
            if self.1 >= self.0.len() {
                return false;
            }
            let end = (self.1 + 2 * 1_152).min(self.0.len());
            out.extend_from_slice(&self.0[self.1..end]);
            self.1 = end;
            true
        }
        fn seek(&mut self, _: f64) -> bool {
            false
        }
    }

    /// A click a second into a 44.1 kHz sound is heard a second into it at 48 kHz, to the
    /// frame, and the sound is as long at the new rate as at its own: the resampler's delay is
    /// taken off and its tail played out.
    #[test]
    fn a_new_rate_keeps_time() {
        let mut samples = vec![0f32; 44_100 * 3 * 2];
        samples[44_100 * 2] = 1.;
        samples[44_100 * 2 + 1] = 1.;
        let mut at_rate = AtRate::of(Signal(samples, 0), 44_100, 48_000);
        let mut out = Vec::new();
        while at_rate.next(&mut out) {}
        assert_eq!(out.len(), 48_000 * 3 * 2);
        let loudest = out.chunks_exact(2).enumerate().max_by(|a, b| a.1[0].total_cmp(&b.1[0])).map(|(at, _)| at);
        assert_eq!(loudest, Some(48_000));
    }

    /// A tape at one and a half is two thirds as long, brought to the card's rate after: three
    /// seconds of it are two, to within what Sonic rounds a period to; at one it is untouched.
    #[test]
    fn a_tape_at_its_speed_is_as_long_as_its_speed_makes_it() {
        let samples: Vec<f32> = (0..44_100 * 3 * 2).map(|i| ((i / 2) % 200) as f32 / 400. - 0.25).collect();
        let mut tape = AtRate::of(AtSpeed::new(Signal(samples, 0), 44_100, 1.5, 1.), 44_100, 48_000);
        let mut out = Vec::new();
        while tape.next(&mut out) {}
        let frames = out.len() as i64 / 2;
        assert!((frames - 96_000).abs() < 200, "{frames} frames");
        assert!(!Sonic::changes(1., 1.) && Sonic::changes(1.2, 1.) && Sonic::changes(1., 1.06));
    }

    /// How many times a second [frames] (stereo, the left read) go up through nought, over
    /// their middle, where neither end's ramp is.
    fn rising_crossings(frames: &[f32], rate: u32) -> f64 {
        let left: Vec<f32> = frames.chunks_exact(2).map(|f| f[0]).collect();
        let (from, to) = (left.len() / 4, left.len() * 3 / 4);
        let crossings = left[from..to].windows(2).filter(|w| w[0] < 0. && w[1] >= 0.).count();
        crossings as f64 / ((to - from) as f64 / f64::from(rate))
    }

    /// The music played otherwise, rendered offline from a made tone and never heard (the
    /// phone's PLAY_PRESETS): Nightcore, a quarter faster and four semitones up, makes three
    /// seconds of 440 Hz at 44.1 kHz into 2.4 seconds of 554 Hz at the card's 48 kHz, and
    /// Slowed, a fifth slower and four down, into 3.75 seconds of 349 Hz; the pitch to a
    /// fraction of a percent, the length to within what Sonic rounds a period to.
    #[test]
    fn the_music_played_otherwise_is_higher_or_lower_and_shorter_or_longer() {
        let tone: Vec<f32> = (0..44_100 * 3)
            .flat_map(|i| {
                let v = (2. * std::f64::consts::PI * 440. * f64::from(i) / 44_100.).sin() as f32 * 0.5;
                [v, v]
            })
            .collect();
        for (speed, semitones) in [(1.25f32, 4.), (0.8, -4.)] {
            let pitch = 2f64.powf(semitones / 12.) as f32;
            let mut played = AtRate::of(AtSpeed::new(Signal(tone.clone(), 0), 44_100, speed, pitch), 44_100, 48_000);
            let mut out = Vec::new();
            while played.next(&mut out) {}
            let seconds = out.len() as f64 / 2. / 48_000.;
            assert!((seconds - 3. / f64::from(speed)).abs() < 0.01, "{seconds} s at {speed}");
            let heard = rising_crossings(&out, 48_000);
            let wanted = 440. * f64::from(pitch);
            assert!((heard / wanted - 1.).abs() < 0.003, "{heard} Hz, not {wanted}, at {speed}");
        }
    }

    /// Two songs of the library, one of another rate than the card's, crossfaded offline as
    /// the player would: up to the overlap the first is as it is alone, and after the join the
    /// second is, sample for sample, what it is alone from the frame after the last one mixed.
    /// On a machine with the library only; nothing is played.
    #[test]
    #[ignore = "the library, in a release build: cargo test --release -- --ignored"]
    fn crossfades_songs_of_the_library_exactly() {
        let root = crate::places::home().join("Music/Jukebox");
        let find = |kind: &str| {
            walkdir::WalkDir::new(&root)
                .into_iter()
                .filter_map(Result::ok)
                .map(|e| e.into_path())
                .find(|p| p.extension().and_then(|e| e.to_str()) == Some(kind))
                .unwrap()
        };
        let rate = 48_000;
        let alone = |path: &std::path::Path| {
            let mut sound = AtRate::new(Decoding::open(path).unwrap(), rate);
            let mut out = Vec::new();
            while sound.next(&mut out) {}
            out
        };
        for (first, second) in [(find("flac"), find("opus")), (find("opus"), find("mp3"))] {
            let (a, b) = (alone(&first), alone(&second));
            let a_frames = a.len() / 2;
            let length = 2.5;
            let start = a_frames as f64 / f64::from(rate) - length;
            let mut mixer = Mixer::new(rate);
            mixer.play(open(&Source::whole("a", &first), rate).unwrap(), Part::default());
            let plan = MixPlan { from: "a".into(), to: "b".into(), start, length, equal_power: true };
            mixer.set_next(Some("b"), Part::default(), Some(plan), || open(&Source::whole("b", &second), rate));
            let mut out = Vec::new();
            let mut joined = None;
            while mixer.current_id().is_some() {
                let before = out.len() / 2;
                for happened in mixer.render(&mut out, CHUNK) {
                    if let Happened::Joined { at, from, .. } = happened {
                        joined = Some((before + at, from));
                    }
                }
                mixer.decode_ahead();
            }
            let (at, from) = joined.unwrap();
            let mixed = (from * f64::from(rate)).round() as usize;
            println!("{} into {}: joined at frame {at} of {a_frames}, {mixed} frames mixed", first.display(), second.display());
            assert_eq!(at, a_frames);
            assert_eq!(mixed, (length * f64::from(rate)).round() as usize);
            let overlap = (start * f64::from(rate)).ceil() as usize;
            assert_eq!(out[..overlap * 2], a[..overlap * 2]);
            assert_eq!(out[at * 2..], b[mixed * 2..]);
            assert_eq!(out.len() / 2, a_frames + b.len() / 2 - mixed);
        }
    }

    fn silence(path: &std::path::Path, seconds: f64) {
        let rate: u32 = 44_100;
        let data = vec![0u8; (f64::from(rate) * seconds) as usize * 2];
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&data);
        std::fs::write(path, bytes).unwrap();
    }

    type Heard = Arc<Mutex<Vec<(Instant, Event)>>>;

    fn listen() -> (Player, Heard) {
        let events: Heard = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let player = Player::start(move |event| seen.lock().unwrap().push((Instant::now(), event))).unwrap();
        (player, events)
    }

    fn wait_for(events: &Heard, event: &Event, seconds: u64) {
        let began = Instant::now();
        while !events.lock().unwrap().iter().any(|(_, e)| e == event) && began.elapsed().as_secs() < seconds {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Two seconds of silence played on the sound card: where it is told as it goes, and its end.
    /// Needs a sound card: `cargo test --release -- --ignored`. Silent, so that nothing is heard.
    #[test]
    #[ignore = "a sound card, in time, in a release build: cargo test --release -- --ignored"]
    fn plays_a_song_to_its_end() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("silence.wav");
        silence(&path, 2.);
        let (player, events) = listen();
        let began = Instant::now();
        player.play("a".into(), path, Fade::NONE);
        wait_for(&events, &Event::Ended, 6);
        let took = began.elapsed().as_secs_f64();
        let events = events.lock().unwrap();
        let heard: Vec<f64> = events.iter().filter_map(|(_, e)| if let Event::At(at) = e { Some(*at) } else { None }).collect();
        assert!(events.iter().any(|(_, e)| *e == Event::Ended), "{events:?}");
        assert!(heard.windows(2).all(|w| w[1] >= w[0]) && heard.last().copied().unwrap_or(0.) > 1.5, "{heard:?}");
        assert!((1.9..3.5).contains(&took), "played for {took} s");
    }

    /// A silent tape of four seconds put on a second in at twice its speed: told from a second
    /// on, its places those of the tape and not of the time heard, and over in about a second
    /// and a half. Silent, so that nothing is heard.
    #[test]
    #[ignore = "a sound card, in time, in a release build: cargo test --release -- --ignored"]
    fn plays_a_tape_from_its_place_at_its_speed() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("tape.wav");
        silence(&path, 4.);
        let (player, events) = listen();
        let began = Instant::now();
        player.play_at(Source { speed: 2., ..Source::whole("tape", path) }, Fade::NONE, 1.);
        wait_for(&events, &Event::Ended, 8);
        let took = began.elapsed().as_secs_f64();
        let events = events.lock().unwrap();
        let heard: Vec<f64> = events.iter().filter_map(|(_, e)| if let Event::At(at) = e { Some(*at) } else { None }).collect();
        println!("over after {took:.2} s, told {heard:?}");
        assert!(heard.first().is_some_and(|at| (1.0..1.3).contains(at)), "{heard:?}");
        assert!(heard.last().is_some_and(|at| *at > 3.5), "{heard:?}");
        assert!((1.4..2.4).contains(&took), "played for {took} s");
    }

    /// Two silent songs one after the other, told of the second while the first plays: it goes
    /// on to it by itself, says so about when the first has been heard to its end, counts the
    /// second from its beginning, and ends once both have been heard. Then the same with a
    /// second's crossfade: the second comes on as the first ends, a second into itself, and all
    /// is over a second sooner. Silent, so that nothing is heard.
    #[test]
    #[ignore = "a sound card, in time, in a release build: cargo test --release -- --ignored"]
    fn goes_on_to_the_next_by_itself() {
        let folder = tempfile::tempdir().unwrap();
        let (first, second) = (folder.path().join("a.wav"), folder.path().join("b.wav"));
        silence(&first, 2.);
        silence(&second, 1.5);
        for crossfade in [None, Some(1.)] {
            let (player, events) = listen();
            let began = Instant::now();
            player.play("a".into(), first.clone(), Fade::NONE);
            let plan = crossfade.map(|length| MixPlan { from: "a".into(), to: "b".into(), start: 2. - length, length, equal_power: true });
            player.next("a".into(), Some(Upcoming { source: Source::whole("b", second.clone()), crossfade: plan }));
            wait_for(&events, &Event::Ended, 8);
            let events = events.lock().unwrap();
            let moved = events.iter().position(|(_, e)| *e == Event::Moved("b".into())).expect("moved on");
            let ended = events.iter().position(|(_, e)| *e == Event::Ended).expect("ended");
            let overlap = crossfade.unwrap_or(0.);
            let moved_after = events[moved].0.duration_since(began).as_secs_f64();
            let ended_after = events[ended].0.duration_since(began).as_secs_f64();
            let after: Vec<f64> =
                events[moved..ended].iter().filter_map(|(_, e)| if let Event::At(at) = e { Some(*at) } else { None }).collect();
            println!("{crossfade:?}: moved on after {moved_after:.3} s, ended after {ended_after:.3} s, then at {after:?}");
            assert!((1.95..2.4).contains(&moved_after), "moved on after {moved_after}");
            assert!((3.45 - overlap..4.0 - overlap).contains(&ended_after), "ended after {ended_after}");
            assert!(after.first().is_some_and(|at| (overlap..overlap + 0.2).contains(at)), "{after:?}");
            assert!(after.windows(2).all(|w| w[1] >= w[0]), "{after:?}");
        }
    }

    /// A crossfade of two real songs measured (with levelling or the
    /// room on, a smooth crossfade seemed to dip and rise): the loudness heard, a fifth of a
    /// second at a time, from before the overlap to after it, levelled or not and with the room
    /// or not, through the same mixer and effects as the player. Run by hand with two files:
    /// JUKEBOX_FADE_A=… JUKEBOX_FADE_B=… cargo test --release crossfade_heard -- --ignored --nocapture
    #[test]
    #[ignore]
    fn crossfade_heard() {
        use crate::audio::loudness::{Applied, Levels, TESTS_LEVELLING, publish};
        use crate::audio::effects::{Effects, EffectsStage};
        let (Ok(a), Ok(b)) = (std::env::var("JUKEBOX_FADE_A"), std::env::var("JUKEBOX_FADE_B")) else { return };
        let _alone = TESTS_LEVELLING.lock().unwrap_or_else(|e| e.into_inner());
        let rate = 48_000;
        let (start, length) = (60., 8.);
        let gain = |path: &str| {
            let found = crate::audio::loudness::measure::tags(std::path::Path::new(path))
                .or_else(|| crate::audio::loudness::measure::file(std::path::Path::new(path), || false));
            found.map_or(1., |g| 10f32.powf(g.track_db / 20.))
        };
        let gains = (gain(&a), gain(&b));
        println!("gains: out {:.2}, in {:.2}", gains.0, gains.1);
        let render = |levelled: bool| {
            publish(levelled.then(|| Levels {
                by_id: [("a".to_owned(), Applied { gain: gains.0, late: false }), ("b".to_owned(), Applied { gain: gains.1, late: false })].into(),
            }));
            let mut mixer = Mixer::new(rate);
            mixer.play(open(&Source::whole("a", &a), rate).expect("the first song"), Part::default());
            let b = b.clone();
            mixer.set_next(
                Some("b"),
                Part::default(),
                Some(MixPlan { from: "a".into(), to: "b".into(), start, length, equal_power: true }),
                move || open(&Source::whole("b", &b), rate),
            );
            let mut out = Vec::new();
            while out.len() < ((start + length + 6.) * f64::from(rate)) as usize * 2 {
                let before = out.len();
                mixer.render(&mut out, 4_096);
                mixer.decode_ahead();
                if out.len() == before {
                    break;
                }
            }
            publish(None);
            out
        };
        let heard = |frames: &[f32]| -> Vec<f32> {
            let window = (rate / 5) as usize * 2;
            let from = ((start - 4.) * f64::from(rate)) as usize * 2;
            frames[from.min(frames.len())..]
                .chunks(window)
                .map(|w| 10. * (w.iter().map(|x| x * x).sum::<f32>() / w.len() as f32).max(1e-10).log10())
                .collect()
        };
        for levelled in [false, true] {
            let dry = render(levelled);
            let mut room = dry.clone();
            let mut stage = EffectsStage::new(rate);
            let effects = Effects { reverb: 0.5, ..Effects::default() };
            for chunk in room.chunks_mut(4_096) {
                stage.process(chunk, &effects);
            }
            for (name, frames) in [("dry", &dry), ("room", &room)] {
                let line: Vec<String> = heard(frames).iter().map(|db| format!("{db:.0}")).collect();
                println!("levelled {levelled}, {name}: {}", line.join(" "));
            }
        }
    }
}
